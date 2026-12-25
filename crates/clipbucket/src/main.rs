#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clipbucket_core::{
    BucketClassifier, ClipSummary, Config, DataPaths, EscapeBehavior, WorkerCommand, WorkerHandle,
    WorkerResult,
};
use clipbucket_platform::{
    AppController, ClipRepresentation, KeyCode, Locale, OverlayInputEvent, PlatformApp,
    PlatformEvent, PlatformHost, RawClip, Rgba, TrayAction,
};
use clipbucket_plugin_api::PreviewDocument;
use clipbucket_ui::{
    build_quick_help_scene, BucketPill, CopyHudView, DeckHitTarget, DeckItemRow, PasteDeckView,
};

struct DeletedTombstone {
    bucket_id: String,
    raw: RawClip,
    pinned: bool,
}

enum ActiveOverlay {
    None,
    CopyHud {
        view: CopyHudView,
        pending: RawClip,
        remaining_ms: u32,
        total_ms: u32,
    },
    PasteDeck {
        view: PasteDeckView,
        /// Index into `deck_pills` (0 = virtual `All` tab, 1.. = real buckets).
        active_tab: usize,
        selected_item: usize,
        filter: String,
        items: Vec<ClipSummary>,
        preview: Option<PreviewDocument>,
        request_id: u64,
        last_click: Option<(usize, Instant)>,
        last_deleted: Option<DeletedTombstone>,
    },
    QuickHelp {
        return_to_deck: bool,
    },
}

struct ClipBucketController {
    paths: DataPaths,
    config: Config,
    locale: Locale,
    os_locale: Locale,
    classifier: BucketClassifier,
    /// Real user-configured buckets (used by Copy HUD).
    pills: Vec<BucketPill>,
    /// Virtual `All` tab + real buckets (used by Paste Deck).
    deck_pills: Vec<BucketPill>,
    worker: Option<WorkerHandle>,
    paused: bool,
    pause_until: Option<Instant>,
    next_req_id: u64,
    overlay: ActiveOverlay,
}

impl ClipBucketController {
    fn new(paths: DataPaths, config: Config, os_locale: Locale) -> Self {
        let locale = Locale::resolve(&config.general.language, os_locale);
        let pills = build_pills(&config);
        let deck_pills = build_deck_pills(&pills, locale);
        let classifier = BucketClassifier::from_app_config(&config);
        Self {
            paths,
            config,
            locale,
            os_locale,
            classifier,
            pills,
            deck_pills,
            worker: None,
            paused: false,
            pause_until: None,
            next_req_id: 1,
            overlay: ActiveOverlay::None,
        }
    }

    fn set_worker(&mut self, worker: WorkerHandle) {
        self.worker = Some(worker);
    }

    fn next_request_id(&mut self) -> u64 {
        let id = self.next_req_id;
        self.next_req_id = self.next_req_id.wrapping_add(1);
        id
    }

    fn tab_to_bucket_id(&self, tab_idx: usize) -> Option<String> {
        if tab_idx == 0 {
            None
        } else {
            self.config.buckets.get(tab_idx - 1).map(|b| b.id.clone())
        }
    }

    fn is_capture_paused(&mut self) -> bool {
        if self.paused {
            return true;
        }
        if let Some(until) = self.pause_until {
            if Instant::now() < until {
                return true;
            }
            self.pause_until = None;
        }
        false
    }

    fn commit_clip_to_worker(&self, bucket_idx: usize, raw: RawClip) {
        let Some(bucket) = self.config.buckets.get(bucket_idx) else {
            return;
        };
        if let Some(ref w) = self.worker {
            w.send(WorkerCommand::CommitClip {
                bucket_id: bucket.id.clone(),
                max_items: bucket.max_items,
                raw,
            });
        }
    }

    fn close_overlay(&mut self, host: &mut dyn PlatformHost) {
        self.overlay = ActiveOverlay::None;
        let _ = host.set_transient_input_grab(false);
        host.hide_overlay();
        if let Some(ref w) = self.worker {
            w.send(WorkerCommand::FlushGcAndShrink);
        }
    }

    fn open_paste_deck(&mut self, host: &mut dyn PlatformHost) {
        let active_tab = 0; // Start on virtual `All` tab for instant cross-bucket search
        let req_id = self.next_request_id();
        let mut view = PasteDeckView::new();
        let scene = view.build_scene(&self.deck_pills, active_tab, &[], 0, "", None, self.locale);
        let anchor = host.caret_or_cursor_position();

        if host.show_overlay(anchor, &scene).is_ok() {
            let _ = host.set_transient_input_grab(true);
            self.overlay = ActiveOverlay::PasteDeck {
                view,
                active_tab,
                selected_item: 0,
                filter: String::new(),
                items: Vec::new(),
                preview: None,
                request_id: req_id,
                last_click: None,
                last_deleted: None,
            };
            self.request_bucket_query(active_tab, "", None, req_id);
        }
    }

    fn open_quick_help(&mut self, host: &mut dyn PlatformHost, return_to_deck: bool) {
        let scene = build_quick_help_scene(self.locale);
        let res = if matches!(self.overlay, ActiveOverlay::PasteDeck { .. }) {
            host.update_overlay(&scene)
        } else {
            let anchor = host.caret_or_cursor_position();
            host.show_overlay(anchor, &scene)
        };
        if res.is_ok() {
            let _ = host.set_transient_input_grab(true);
            self.overlay = ActiveOverlay::QuickHelp { return_to_deck };
        }
    }

    fn request_bucket_query(
        &self,
        tab_idx: usize,
        filter: &str,
        selected_clip_id: Option<i64>,
        request_id: u64,
    ) {
        let bucket_id = self.tab_to_bucket_id(tab_idx);
        if let Some(ref w) = self.worker {
            w.send(WorkerCommand::QueryBucket {
                request_id,
                bucket_id,
                filter: filter.to_string(),
                selected_clip_id,
            });
        }
    }

    fn request_preview_for_selected(&mut self) {
        let next_req = self.next_request_id();
        let clip_id = if let ActiveOverlay::PasteDeck {
            ref items,
            selected_item,
            ref mut request_id,
            ..
        } = self.overlay
        {
            *request_id = next_req;
            items.get(selected_item).map(|c| c.id)
        } else {
            None
        };
        if let (Some(id), Some(ref w)) = (clip_id, &self.worker) {
            w.send(WorkerCommand::LoadPreview {
                request_id: next_req,
                clip_id: id,
            });
        }
    }

    fn render_paste_deck(&mut self, host: &mut dyn PlatformHost) {
        if let ActiveOverlay::PasteDeck {
            ref mut view,
            active_tab,
            selected_item,
            ref filter,
            ref items,
            ref preview,
            ..
        } = self.overlay
        {
            let rows: Vec<DeckItemRow> = items
                .iter()
                .map(|c| DeckItemRow {
                    id: c.id,
                    preview: c.preview.clone(),
                    source_app: c.source_app.clone(),
                    pinned: c.pinned,
                })
                .collect();
            let sel = selected_item.min(rows.len().saturating_sub(1));
            let scene = view.build_scene(
                &self.deck_pills,
                active_tab,
                &rows,
                sel,
                filter,
                preview.as_ref(),
                self.locale,
            );
            let _ = host.update_overlay(&scene);
        }
    }

    fn reload_config(&mut self, host: &mut dyn PlatformHost) {
        let new_cfg = Config::load_or_create(&self.paths.config_path);
        let new_locale = Locale::resolve(&new_cfg.general.language, self.os_locale);
        self.locale = new_locale;
        host.set_locale(new_locale);
        self.pills = build_pills(&new_cfg);
        self.deck_pills = build_deck_pills(&self.pills, new_locale);
        self.classifier = BucketClassifier::from_app_config(&new_cfg);
        if let Some(ref w) = self.worker {
            w.send(WorkerCommand::SyncBuckets(new_cfg.clone()));
        }
        self.config = new_cfg;
    }

    fn move_selected_clip(&mut self, delta: isize) {
        if self.config.buckets.is_empty() {
            return;
        }
        let req_id = self.next_request_id();
        let move_info = if let ActiveOverlay::PasteDeck {
            active_tab,
            selected_item,
            ref items,
            ref filter,
            ref mut request_id,
            ..
        } = self.overlay
        {
            let Some(item) = items.get(selected_item) else {
                return;
            };
            let cur_idx = self
                .config
                .buckets
                .iter()
                .position(|b| b.id == item.bucket_id)
                .unwrap_or(0) as isize;
            let len = self.config.buckets.len() as isize;
            let next_idx = ((cur_idx + delta).rem_euclid(len)) as usize;
            let target_bucket_id = self.config.buckets[next_idx].id.clone();
            if target_bucket_id == item.bucket_id {
                return;
            }
            *request_id = req_id;
            Some((item.id, target_bucket_id, active_tab, filter.clone()))
        } else {
            None
        };
        if let (Some((clip_id, target_bucket_id, tab_idx, filter)), Some(ref w)) =
            (move_info, &self.worker)
        {
            w.send(WorkerCommand::MoveClip {
                clip_id,
                target_bucket_id,
                query_bucket_id: self.tab_to_bucket_id(tab_idx),
                filter,
                request_id: req_id,
            });
        }
    }

    fn drain_worker(&mut self, host: &mut dyn PlatformHost) {
        let mut results = Vec::new();
        if let Some(ref w) = self.worker {
            while let Some(res) = w.try_recv() {
                results.push(res);
            }
        }

        for res in results {
            match res {
                WorkerResult::BucketItems {
                    request_id,
                    items,
                    preview,
                } => {
                    let mut updated = false;
                    if let ActiveOverlay::PasteDeck {
                        request_id: active_req,
                        items: ref mut cur_items,
                        selected_item: ref mut sel,
                        preview: ref mut cur_preview,
                        ..
                    } = self.overlay
                    {
                        if request_id == active_req {
                            *cur_items = items;
                            *sel = (*sel).min(cur_items.len().saturating_sub(1));
                            *cur_preview = preview;
                            updated = true;
                        }
                    }
                    if updated {
                        self.render_paste_deck(host);
                    }
                }
                WorkerResult::PreviewReady {
                    request_id,
                    preview,
                    ..
                } => {
                    let mut updated = false;
                    if let ActiveOverlay::PasteDeck {
                        request_id: active_req,
                        preview: ref mut cur_preview,
                        ..
                    } = self.overlay
                    {
                        if request_id == active_req {
                            *cur_preview = preview;
                            updated = true;
                        }
                    }
                    if updated {
                        self.render_paste_deck(host);
                    }
                }
                WorkerResult::PasteReady {
                    clip,
                    plain_only,
                    stage_only,
                } => {
                    let to_write = if plain_only {
                        RawClip {
                            representations: clip
                                .text_fallback
                                .as_ref()
                                .map(|t| {
                                    vec![ClipRepresentation {
                                        mime_type: "text/plain".into(),
                                        bytes: t.as_bytes().to_vec(),
                                    }]
                                })
                                .unwrap_or(clip.representations),
                            text_fallback: clip.text_fallback,
                            source_app: clip.source_app,
                        }
                    } else {
                        clip
                    };
                    if host.write_clipboard(&to_write, 0).is_ok() && !stage_only {
                        let _ = host.inject_paste();
                    }
                }
                WorkerResult::ClipDeleted {
                    bucket_id,
                    raw,
                    pinned,
                } => {
                    if let ActiveOverlay::PasteDeck {
                        ref mut last_deleted, ..
                    } = self.overlay
                    {
                        *last_deleted = Some(DeletedTombstone {
                            bucket_id,
                            raw,
                            pinned,
                        });
                    }
                }
                WorkerResult::ClearedUnpinned(_) => {
                    let req_info = if let ActiveOverlay::PasteDeck {
                        active_tab,
                        ref filter,
                        ..
                    } = self.overlay
                    {
                        Some((active_tab, filter.clone()))
                    } else {
                        None
                    };
                    if let Some((tab_idx, f)) = req_info {
                        let req_id = self.next_request_id();
                        if let ActiveOverlay::PasteDeck {
                            ref mut request_id, ..
                        } = self.overlay
                        {
                            *request_id = req_id;
                        }
                        self.request_bucket_query(tab_idx, &f, None, req_id);
                    }
                }
            }
        }
    }
}

fn build_pills(config: &Config) -> Vec<BucketPill> {
    config
        .buckets
        .iter()
        .map(|b| BucketPill {
            id: b.id.clone(),
            name: b.name.clone(),
            accent: Rgba::from_hex(&b.accent_color, 255),
        })
        .collect()
}

fn build_deck_pills(real_pills: &[BucketPill], locale: Locale) -> Vec<BucketPill> {
    let mut out = Vec::with_capacity(real_pills.len() + 1);
    out.push(BucketPill {
        id: "__all__".into(),
        name: locale.strings().deck_all_tab.into(),
        accent: Rgba::new(99, 102, 241, 255),
    });
    out.extend_from_slice(real_pills);
    out
}

impl AppController for ClipBucketController {
    fn on_event(&mut self, event: PlatformEvent, host: &mut dyn PlatformHost) {
        match event {
            PlatformEvent::ClipboardChanged => {
                if self.is_capture_paused() || host.is_sensitive_clipboard() {
                    return;
                }
                let Ok(Some(raw)) = host.read_clipboard() else {
                    return;
                };
                if self.classifier.should_ignore(&raw) {
                    return;
                }

                // Rapid back-to-back copy: auto-commit pending HUD clip first.
                if let ActiveOverlay::CopyHud { view, pending, .. } =
                    std::mem::replace(&mut self.overlay, ActiveOverlay::None)
                {
                    self.commit_clip_to_worker(view.active_idx, pending);
                }

                let matched_idx = self
                    .classifier
                    .classify(&raw)
                    .min(self.pills.len().saturating_sub(1));
                let mut view = CopyHudView::new(self.pills.clone(), matched_idx);
                let scene = view.build_scene();
                let anchor = host.cursor_position();
                if host.show_overlay(anchor, &scene).is_ok() {
                    let _ = host.set_transient_input_grab(true);
                    let total_ms = self.config.general.auto_commit_timeout_ms;
                    self.overlay = ActiveOverlay::CopyHud {
                        view,
                        pending: raw,
                        remaining_ms: total_ms,
                        total_ms,
                    };
                }
            }
            PlatformEvent::HotkeyTriggered => {
                if matches!(self.overlay, ActiveOverlay::PasteDeck { .. }) {
                    self.close_overlay(host);
                } else {
                    self.open_paste_deck(host);
                }
            }
            PlatformEvent::OverlayTick { elapsed_ms } => {
                let mut should_commit = false;
                if let ActiveOverlay::CopyHud {
                    ref mut view,
                    ref mut remaining_ms,
                    total_ms,
                    ..
                } = self.overlay
                {
                    *remaining_ms = remaining_ms.saturating_sub(elapsed_ms);
                    view.progress = *remaining_ms as f32 / (total_ms.max(1) as f32);
                    if *remaining_ms == 0 {
                        should_commit = true;
                    } else {
                        let scene = view.build_scene();
                        let _ = host.update_overlay(&scene);
                    }
                }
                if should_commit {
                    if let ActiveOverlay::CopyHud { view, pending, .. } =
                        std::mem::replace(&mut self.overlay, ActiveOverlay::None)
                    {
                        self.commit_clip_to_worker(view.active_idx, pending);
                    }
                    self.close_overlay(host);
                }
            }
            PlatformEvent::WorkerReady => self.drain_worker(host),
            PlatformEvent::ConfigReload => self.reload_config(host),
            PlatformEvent::OverlayInput(input) => match self.overlay {
                ActiveOverlay::None => {}
                ActiveOverlay::CopyHud { .. } => match input {
                    OverlayInputEvent::KeyDown { key, .. } => match key {
                        KeyCode::Right => {
                            if let ActiveOverlay::CopyHud {
                                ref mut view,
                                ref mut remaining_ms,
                                total_ms,
                                ..
                            } = self.overlay
                            {
                                view.select_next();
                                *remaining_ms = total_ms;
                                let scene = view.build_scene();
                                let _ = host.update_overlay(&scene);
                            }
                        }
                        KeyCode::Left => {
                            if let ActiveOverlay::CopyHud {
                                ref mut view,
                                ref mut remaining_ms,
                                total_ms,
                                ..
                            } = self.overlay
                            {
                                view.select_prev();
                                *remaining_ms = total_ms;
                                let scene = view.build_scene();
                                let _ = host.update_overlay(&scene);
                            }
                        }
                        KeyCode::Enter => {
                            if let ActiveOverlay::CopyHud { view, pending, .. } =
                                std::mem::replace(&mut self.overlay, ActiveOverlay::None)
                            {
                                self.commit_clip_to_worker(view.active_idx, pending);
                            }
                            self.close_overlay(host);
                        }
                        KeyCode::Escape => {
                            if let ActiveOverlay::CopyHud { pending, .. } =
                                std::mem::replace(&mut self.overlay, ActiveOverlay::None)
                            {
                                if self.config.general.escape_behavior
                                    == EscapeBehavior::SilentGeneral
                                {
                                    self.commit_clip_to_worker(0, pending);
                                }
                            }
                            self.close_overlay(host);
                        }
                        _ => {}
                    },
                    OverlayInputEvent::MouseWheel { delta } => {
                        if let ActiveOverlay::CopyHud {
                            ref mut view,
                            ref mut remaining_ms,
                            total_ms,
                            ..
                        } = self.overlay
                        {
                            if delta > 0 {
                                view.select_prev();
                            } else {
                                view.select_next();
                            }
                            *remaining_ms = total_ms;
                            let scene = view.build_scene();
                            let _ = host.update_overlay(&scene);
                        }
                    }
                    OverlayInputEvent::PointerClick { x, y } => {
                        let clicked = if let ActiveOverlay::CopyHud { ref view, .. } = self.overlay
                        {
                            view.hit_test_pill(x as f32, y as f32)
                        } else {
                            None
                        };
                        if let Some(idx) = clicked {
                            if let ActiveOverlay::CopyHud { pending, .. } =
                                std::mem::replace(&mut self.overlay, ActiveOverlay::None)
                            {
                                self.commit_clip_to_worker(idx, pending);
                            }
                            self.close_overlay(host);
                        }
                    }
                    OverlayInputEvent::ClickOutside => {
                        if let ActiveOverlay::CopyHud { view, pending, .. } =
                            std::mem::replace(&mut self.overlay, ActiveOverlay::None)
                        {
                            self.commit_clip_to_worker(view.active_idx, pending);
                        }
                        self.close_overlay(host);
                    }
                },
                ActiveOverlay::PasteDeck { .. } => match input {
                    OverlayInputEvent::KeyDown { key, modifiers } => match key {
                        KeyCode::Escape => self.close_overlay(host),
                        KeyCode::F1 => self.open_quick_help(host, true),
                        KeyCode::Left if modifiers.ctrl => self.move_selected_clip(-1),
                        KeyCode::Right if modifiers.ctrl => self.move_selected_clip(1),
                        KeyCode::Left => {
                            let req_id = self.next_request_id();
                            let (tab_idx, filter) = if let ActiveOverlay::PasteDeck {
                                ref mut active_tab,
                                ref mut selected_item,
                                ref mut request_id,
                                ref mut last_click,
                                ref filter,
                                ..
                            } = self.overlay
                            {
                                *active_tab =
                                    (*active_tab + self.deck_pills.len() - 1) % self.deck_pills.len();
                                *selected_item = 0;
                                *last_click = None;
                                *request_id = req_id;
                                (*active_tab, filter.clone())
                            } else {
                                return;
                            };
                            self.render_paste_deck(host);
                            self.request_bucket_query(tab_idx, &filter, None, req_id);
                        }
                        KeyCode::Right => {
                            let req_id = self.next_request_id();
                            let (tab_idx, filter) = if let ActiveOverlay::PasteDeck {
                                ref mut active_tab,
                                ref mut selected_item,
                                ref mut request_id,
                                ref mut last_click,
                                ref filter,
                                ..
                            } = self.overlay
                            {
                                *active_tab = (*active_tab + 1) % self.deck_pills.len();
                                *selected_item = 0;
                                *last_click = None;
                                *request_id = req_id;
                                (*active_tab, filter.clone())
                            } else {
                                return;
                            };
                            self.render_paste_deck(host);
                            self.request_bucket_query(tab_idx, &filter, None, req_id);
                        }
                        KeyCode::Tab => {
                            let req_id = self.next_request_id();
                            let (tab_idx, filter) = if let ActiveOverlay::PasteDeck {
                                ref mut active_tab,
                                ref mut selected_item,
                                ref mut request_id,
                                ref mut last_click,
                                ref filter,
                                ..
                            } = self.overlay
                            {
                                if modifiers.shift {
                                    *active_tab = (*active_tab + self.deck_pills.len() - 1)
                                        % self.deck_pills.len();
                                } else {
                                    *active_tab = (*active_tab + 1) % self.deck_pills.len();
                                }
                                *selected_item = 0;
                                *last_click = None;
                                *request_id = req_id;
                                (*active_tab, filter.clone())
                            } else {
                                return;
                            };
                            self.render_paste_deck(host);
                            self.request_bucket_query(tab_idx, &filter, None, req_id);
                        }
                        KeyCode::Up => {
                            let mut changed = false;
                            if let ActiveOverlay::PasteDeck {
                                ref mut selected_item,
                                ..
                            } = self.overlay
                            {
                                if *selected_item > 0 {
                                    *selected_item -= 1;
                                    changed = true;
                                }
                            }
                            if changed {
                                self.render_paste_deck(host);
                                self.request_preview_for_selected();
                            }
                        }
                        KeyCode::Down => {
                            let mut changed = false;
                            if let ActiveOverlay::PasteDeck {
                                ref mut selected_item,
                                ref items,
                                ..
                            } = self.overlay
                            {
                                let max_idx = items.len().saturating_sub(1);
                                if *selected_item < max_idx {
                                    *selected_item += 1;
                                    changed = true;
                                }
                            }
                            if changed {
                                self.render_paste_deck(host);
                                self.request_preview_for_selected();
                            }
                        }
                        KeyCode::Backspace => {
                            let req_id = self.next_request_id();
                            let (tab_idx, filter) = if let ActiveOverlay::PasteDeck {
                                active_tab,
                                ref mut filter,
                                ref mut selected_item,
                                ref mut request_id,
                                ..
                            } = self.overlay
                            {
                                filter.pop();
                                *selected_item = 0;
                                *request_id = req_id;
                                (active_tab, filter.clone())
                            } else {
                                return;
                            };
                            self.render_paste_deck(host);
                            self.request_bucket_query(tab_idx, &filter, None, req_id);
                        }
                        KeyCode::Char('c') if modifiers.ctrl => {
                            let clip_id = if let ActiveOverlay::PasteDeck {
                                selected_item,
                                ref items,
                                ..
                            } = self.overlay
                            {
                                items.get(selected_item).map(|c| c.id)
                            } else {
                                None
                            };
                            self.close_overlay(host);
                            if let (Some(id), Some(ref w)) = (clip_id, &self.worker) {
                                w.send(WorkerCommand::LoadForPaste {
                                    clip_id: id,
                                    plain_only: modifiers.shift,
                                    stage_only: true,
                                });
                            }
                        }
                        KeyCode::Char('z') if modifiers.ctrl => {
                            let req_id = self.next_request_id();
                            let undo_info = if let ActiveOverlay::PasteDeck {
                                active_tab,
                                ref filter,
                                ref mut last_deleted,
                                ref mut request_id,
                                ..
                            } = self.overlay
                            {
                                last_deleted.take().map(|t| {
                                    *request_id = req_id;
                                    (t, active_tab, filter.clone())
                                })
                            } else {
                                None
                            };
                            if let (Some((tomb, tab_idx, f)), Some(ref w)) =
                                (undo_info, &self.worker)
                            {
                                let max_items = self
                                    .config
                                    .buckets
                                    .iter()
                                    .find(|b| b.id == tomb.bucket_id)
                                    .map(|b| b.max_items)
                                    .unwrap_or(50);
                                w.send(WorkerCommand::RestoreClip {
                                    bucket_id: tomb.bucket_id,
                                    max_items,
                                    raw: tomb.raw,
                                    pinned: tomb.pinned,
                                    query_bucket_id: self.tab_to_bucket_id(tab_idx),
                                    filter: f,
                                    request_id: req_id,
                                });
                            }
                        }
                        KeyCode::Char('p') if modifiers.ctrl => {
                            let req_id = self.next_request_id();
                            let info = if let ActiveOverlay::PasteDeck {
                                active_tab,
                                selected_item,
                                ref items,
                                ref filter,
                                ref mut request_id,
                                ..
                            } = self.overlay
                            {
                                *request_id = req_id;
                                items
                                    .get(selected_item)
                                    .map(|c| (c.id, active_tab, filter.clone()))
                            } else {
                                None
                            };
                            if let (Some((clip_id, tab_idx, f)), Some(ref w)) = (info, &self.worker)
                            {
                                w.send(WorkerCommand::TogglePin {
                                    clip_id,
                                    bucket_id: self.tab_to_bucket_id(tab_idx),
                                    filter: f,
                                    request_id: req_id,
                                });
                            }
                        }
                        KeyCode::Delete => {
                            let req_id = self.next_request_id();
                            let info = if let ActiveOverlay::PasteDeck {
                                active_tab,
                                selected_item,
                                ref items,
                                ref filter,
                                ref mut request_id,
                                ..
                            } = self.overlay
                            {
                                *request_id = req_id;
                                items
                                    .get(selected_item)
                                    .map(|c| (c.id, active_tab, filter.clone()))
                            } else {
                                None
                            };
                            if let (Some((clip_id, tab_idx, f)), Some(ref w)) = (info, &self.worker)
                            {
                                w.send(WorkerCommand::DeleteClip {
                                    clip_id,
                                    bucket_id: self.tab_to_bucket_id(tab_idx),
                                    filter: f,
                                    request_id: req_id,
                                });
                            }
                        }
                        KeyCode::Char(ch) if !modifiers.ctrl && !modifiers.alt => {
                            let req_id = self.next_request_id();
                            let (tab_idx, filter) = if let ActiveOverlay::PasteDeck {
                                active_tab,
                                ref mut filter,
                                ref mut selected_item,
                                ref mut request_id,
                                ..
                            } = self.overlay
                            {
                                filter.push(ch);
                                *selected_item = 0;
                                *request_id = req_id;
                                (active_tab, filter.clone())
                            } else {
                                return;
                            };
                            self.render_paste_deck(host);
                            self.request_bucket_query(tab_idx, &filter, None, req_id);
                        }
                        KeyCode::Enter => {
                            let clip_id = if let ActiveOverlay::PasteDeck {
                                selected_item,
                                ref items,
                                ..
                            } = self.overlay
                            {
                                items.get(selected_item).map(|c| c.id)
                            } else {
                                None
                            };
                            self.close_overlay(host);
                            if let (Some(id), Some(ref w)) = (clip_id, &self.worker) {
                                w.send(WorkerCommand::LoadForPaste {
                                    clip_id: id,
                                    plain_only: modifiers.shift,
                                    stage_only: false,
                                });
                            }
                        }
                        _ => {}
                    },
                    OverlayInputEvent::PointerClick { x, y } => {
                        let hit = if let ActiveOverlay::PasteDeck { ref view, .. } = self.overlay {
                            view.hit_test(x as f32, y as f32)
                        } else {
                            None
                        };
                        match hit {
                            Some(DeckHitTarget::BucketTab(idx)) => {
                                let req_id = self.next_request_id();
                                let filter = if let ActiveOverlay::PasteDeck {
                                    ref mut active_tab,
                                    ref mut selected_item,
                                    ref mut request_id,
                                    ref mut last_click,
                                    ref filter,
                                    ..
                                } = self.overlay
                                {
                                    *active_tab = idx;
                                    *selected_item = 0;
                                    *request_id = req_id;
                                    *last_click = None;
                                    filter.clone()
                                } else {
                                    return;
                                };
                                self.render_paste_deck(host);
                                self.request_bucket_query(idx, &filter, None, req_id);
                            }
                            Some(DeckHitTarget::ItemRow(idx)) => {
                                const DBL_CLICK_MS: u64 = 450;
                                let now = Instant::now();
                                let mut paste_clip_id = None;
                                let mut selection_changed = false;

                                if let ActiveOverlay::PasteDeck {
                                    ref mut selected_item,
                                    ref mut last_click,
                                    ref items,
                                    ..
                                } = self.overlay
                                {
                                    if idx < items.len() {
                                        let is_double = matches!(
                                            *last_click,
                                            Some((prev_idx, prev_time))
                                                if prev_idx == idx
                                                    && now.duration_since(prev_time)
                                                        <= Duration::from_millis(DBL_CLICK_MS)
                                        );
                                        if is_double {
                                            *last_click = None;
                                            paste_clip_id = Some(items[idx].id);
                                        } else {
                                            *last_click = Some((idx, now));
                                            if *selected_item != idx {
                                                *selected_item = idx;
                                                selection_changed = true;
                                            }
                                        }
                                    }
                                }

                                if let Some(id) = paste_clip_id {
                                    self.close_overlay(host);
                                    if let Some(ref w) = self.worker {
                                        w.send(WorkerCommand::LoadForPaste {
                                            clip_id: id,
                                            plain_only: false,
                                            stage_only: false,
                                        });
                                    }
                                } else if selection_changed {
                                    self.render_paste_deck(host);
                                    self.request_preview_for_selected();
                                }
                            }
                            None => {}
                        }
                    }
                    OverlayInputEvent::ClickOutside => self.close_overlay(host),
                    _ => {}
                },
                ActiveOverlay::QuickHelp { return_to_deck } => {
                    let close = match input {
                        OverlayInputEvent::KeyDown { key, .. } => {
                            matches!(key, KeyCode::Escape | KeyCode::F1 | KeyCode::Enter)
                        }
                        OverlayInputEvent::PointerClick { .. } | OverlayInputEvent::ClickOutside => {
                            true
                        }
                        _ => false,
                    };
                    if close {
                        if return_to_deck {
                            self.open_paste_deck(host);
                        } else {
                            self.close_overlay(host);
                        }
                    }
                }
            },
            PlatformEvent::TrayAction(action) => match action {
                TrayAction::OpenPasteDeck => self.open_paste_deck(host),
                TrayAction::TogglePause => {
                    if self.paused || self.pause_until.is_some() {
                        self.paused = false;
                        self.pause_until = None;
                    } else {
                        self.paused = true;
                    }
                    host.set_tray_paused(self.paused);
                }
                TrayAction::PauseFor5Min => {
                    self.paused = false;
                    self.pause_until = Some(Instant::now() + Duration::from_secs(5 * 60));
                    host.set_tray_paused(true);
                }
                TrayAction::ToggleAutostart => host.toggle_autostart(),
                TrayAction::OpenConfig => host.open_config_file(),
                TrayAction::ClearUnpinned => {
                    if let Some(ref w) = self.worker {
                        w.send(WorkerCommand::ClearUnpinned);
                    }
                }
                TrayAction::About => host.show_about(),
                TrayAction::QuickHelp => self.open_quick_help(host, false),
                TrayAction::Quit => host.request_quit(),
            },
            PlatformEvent::Quit => host.request_quit(),
        }
    }
}

fn main() {
    #[cfg(target_os = "windows")]
    let _instance_guard = match clipbucket_win::acquire_single_instance() {
        Some(g) => g,
        None => return, // Existing instance signaled to open Paste Deck
    };

    #[cfg(target_os = "windows")]
    let is_packaged = clipbucket_win::is_msix_packaged();
    #[cfg(not(target_os = "windows"))]
    let is_packaged = false;

    let paths = if is_packaged {
        DataPaths::resolve_packaged("ClipBucket")
    } else {
        DataPaths::resolve_portable()
    };
    #[cfg(target_os = "windows")]
    let os_locale = clipbucket_win::detect_os_locale();
    #[cfg(not(target_os = "windows"))]
    let os_locale = Locale::En;

    let first_run = !paths.db_path.exists();
    let config = Config::load_or_create(&paths.config_path);
    let initial_locale = Locale::resolve(&config.general.language, os_locale);
    let controller = ClipBucketController::new(paths.clone(), config.clone(), os_locale);

    #[cfg(target_os = "windows")]
    {
        let worker_slot: Arc<Mutex<Option<WorkerHandle>>> = Arc::new(Mutex::new(None));
        let worker_slot_clone = Arc::clone(&worker_slot);
        let paths_clone = paths.clone();
        let cfg_clone = config.clone();

        let app = clipbucket_win::WinPlatformApp::new(paths.config_path)
            .with_locale(initial_locale)
            .with_show_on_startup(is_packaged || first_run)
            .with_worker_notifier(move |notify| {
                match WorkerHandle::spawn(paths_clone, cfg_clone, notify) {
                    Ok(handle) => {
                        *worker_slot_clone.lock().unwrap() = Some(handle);
                    }
                    Err(err) => {
                        eprintln!("Failed to initialize ClipBucket DB: {err}");
                        std::process::exit(1);
                    }
                }
            });

        struct BootController {
            inner: ClipBucketController,
            worker_slot: Arc<Mutex<Option<WorkerHandle>>>,
        }
        impl AppController for BootController {
            fn on_event(&mut self, event: PlatformEvent, host: &mut dyn PlatformHost) {
                if self.inner.worker.is_none() {
                    if let Some(w) = self.worker_slot.lock().unwrap().take() {
                        self.inner.set_worker(w);
                    }
                }
                self.inner.on_event(event, host);
            }
        }

        let mut boot = BootController {
            inner: controller,
            worker_slot,
        };

        if let Err(err) = app.run(&mut boot) {
            eprintln!("ClipBucket fatal error: {err}");
            std::process::exit(1);
        }
    }
}
