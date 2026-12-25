use clipbucket_platform::{DrawCommand, DrawScene, Locale, Rect, Rgba, TextAlign};
use clipbucket_plugin_api::{PreviewBlock, PreviewDocument};

#[derive(Debug, Clone)]
pub struct BucketPill {
    pub id: String,
    pub name: String,
    pub accent: Rgba,
}

#[derive(Debug, Clone)]
pub struct DeckItemRow {
    pub id: i64,
    pub preview: String,
    pub source_app: Option<String>,
    pub pinned: bool,
}

#[derive(Debug, Clone)]
pub struct CopyHudView {
    pub pills: Vec<BucketPill>,
    pub active_idx: usize,
    /// 0.0..=1.0 remaining auto-commit progress.
    pub progress: f32,
    pub pill_rects: Vec<Rect>,
}

impl CopyHudView {
    pub fn new(pills: Vec<BucketPill>, active_idx: usize) -> Self {
        Self {
            pills,
            active_idx,
            progress: 1.0,
            pill_rects: Vec::new(),
        }
    }

    pub fn select_next(&mut self) {
        if !self.pills.is_empty() {
            self.active_idx = (self.active_idx + 1) % self.pills.len();
            self.progress = 1.0;
        }
    }

    pub fn select_prev(&mut self) {
        if !self.pills.is_empty() {
            self.active_idx = (self.active_idx + self.pills.len() - 1) % self.pills.len();
            self.progress = 1.0;
        }
    }

    pub fn hit_test_pill(&self, x: f32, y: f32) -> Option<usize> {
        self.pill_rects
            .iter()
            .position(|rect| rect.contains(x, y))
    }

    pub fn build_scene(&mut self) -> DrawScene {
        const PAD_X: f32 = 8.0;
        const PAD_Y: f32 = 7.0;
        const GAP: f32 = 6.0;
        const PILL_H: f32 = 24.0;
        const PROGRESS_H: f32 = 3.0;
        const PROGRESS_GAP: f32 = 5.0;

        self.pill_rects.clear();
        let mut cursor_x = PAD_X;
        for pill in &self.pills {
            let width = (pill.name.chars().count() as f32 * 7.5 + 20.0).max(52.0);
            self.pill_rects
                .push(Rect::new(cursor_x, PAD_Y, width, PILL_H));
            cursor_x += width + GAP;
        }

        let total_w = (cursor_x - GAP + PAD_X).max(120.0);
        let total_h = PAD_Y + PILL_H + PROGRESS_GAP + PROGRESS_H + 5.0;

        let mut commands = Vec::with_capacity(self.pills.len() * 3 + 4);

        commands.push(DrawCommand::FillRoundedRect {
            rect: Rect::new(0.0, 0.0, total_w, total_h),
            radius: 10.0,
            color: Rgba::new(24, 24, 27, 242),
        });
        commands.push(DrawCommand::StrokeRoundedRect {
            rect: Rect::new(0.5, 0.5, total_w - 1.0, total_h - 1.0),
            radius: 10.0,
            color: Rgba::new(63, 63, 70, 220),
            stroke_width: 1.0,
        });

        for (idx, (pill, rect)) in self.pills.iter().zip(self.pill_rects.iter()).enumerate() {
            let is_active = idx == self.active_idx;
            let bg = if is_active {
                pill.accent
            } else {
                Rgba::new(39, 39, 42, 220)
            };
            let fg = if is_active {
                Rgba::new(255, 255, 255, 255)
            } else {
                Rgba::new(212, 212, 216, 255)
            };

            commands.push(DrawCommand::FillRoundedRect {
                rect: *rect,
                radius: 6.0,
                color: bg,
            });
            commands.push(DrawCommand::DrawText {
                rect: *rect,
                text: pill.name.clone(),
                font_size: 12.0,
                color: fg,
                bold: is_active,
                align: TextAlign::Center,
            });
        }

        let track_w = total_w - PAD_X * 2.0;
        let track_y = PAD_Y + PILL_H + PROGRESS_GAP;
        commands.push(DrawCommand::FillRoundedRect {
            rect: Rect::new(PAD_X, track_y, track_w, PROGRESS_H),
            radius: 1.5,
            color: Rgba::new(63, 63, 70, 180),
        });

        let bar_w = (track_w * self.progress.clamp(0.0, 1.0)).max(0.0);
        if bar_w > 0.5 {
            let accent = self
                .pills
                .get(self.active_idx)
                .map(|p| p.accent)
                .unwrap_or(Rgba::new(59, 130, 246, 255));
            commands.push(DrawCommand::FillRoundedRect {
                rect: Rect::new(PAD_X, track_y, bar_w, PROGRESS_H),
                radius: 1.5,
                color: accent,
            });
        }

        DrawScene {
            width: total_w,
            height: total_h,
            commands,
        }
    }
}

#[derive(Debug, Clone)]
pub enum DeckHitTarget {
    BucketTab(usize),
    ItemRow(usize),
}

pub struct PasteDeckView {
    pub bucket_rects: Vec<Rect>,
    pub item_rects: Vec<(usize, Rect)>,
}

impl Default for PasteDeckView {
    fn default() -> Self {
        Self::new()
    }
}

impl PasteDeckView {
    pub const WIDTH: f32 = 720.0;
    pub const HEIGHT: f32 = 360.0;

    pub fn new() -> Self {
        Self {
            bucket_rects: Vec::new(),
            item_rects: Vec::new(),
        }
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<DeckHitTarget> {
        if let Some(idx) = self.bucket_rects.iter().position(|r| r.contains(x, y)) {
            return Some(DeckHitTarget::BucketTab(idx));
        }
        if let Some((real_idx, _)) = self.item_rects.iter().find(|(_, r)| r.contains(x, y)) {
            return Some(DeckHitTarget::ItemRow(*real_idx));
        }
        None
    }

    pub fn build_scene(
        &mut self,
        buckets: &[BucketPill],
        active_bucket: usize,
        items: &[DeckItemRow],
        selected_item: usize,
        filter: &str,
        preview: Option<&PreviewDocument>,
        locale: Locale,
    ) -> DrawScene {
        let s = locale.strings();
        const W: f32 = PasteDeckView::WIDTH;
        const H: f32 = PasteDeckView::HEIGHT;
        const LEFT_W: f32 = 370.0;
        const RIGHT_X: f32 = LEFT_W + 10.0;
        const RIGHT_W: f32 = W - RIGHT_X - 12.0;

        self.bucket_rects.clear();
        self.item_rects.clear();

        let mut commands = Vec::new();

        // Outer window shell
        commands.push(DrawCommand::FillRoundedRect {
            rect: Rect::new(0.0, 0.0, W, H),
            radius: 12.0,
            color: Rgba::new(24, 24, 27, 246),
        });
        commands.push(DrawCommand::StrokeRoundedRect {
            rect: Rect::new(0.5, 0.5, W - 1.0, H - 1.0),
            radius: 12.0,
            color: Rgba::new(63, 63, 70, 230),
            stroke_width: 1.0,
        });

        // Bucket strip
        let mut x = 12.0;
        for (idx, b) in buckets.iter().enumerate() {
            let bw = (b.name.chars().count() as f32 * 7.5 + 22.0).max(58.0);
            let rect = Rect::new(x, 12.0, bw, 26.0);
            self.bucket_rects.push(rect);
            let active = idx == active_bucket;
            commands.push(DrawCommand::FillRoundedRect {
                rect,
                radius: 6.0,
                color: if active {
                    b.accent
                } else {
                    Rgba::new(39, 39, 42, 220)
                },
            });
            commands.push(DrawCommand::DrawText {
                rect,
                text: b.name.clone(),
                font_size: 12.0,
                color: Rgba::new(250, 250, 250, 255),
                bold: active,
                align: TextAlign::Center,
            });
            x += bw + 6.0;
        }

        // Filter bar (left pane)
        let filter_rect = Rect::new(12.0, 46.0, LEFT_W - 16.0, 26.0);
        commands.push(DrawCommand::FillRoundedRect {
            rect: filter_rect,
            radius: 6.0,
            color: Rgba::new(39, 39, 42, 210),
        });
        let filter_label = if filter.is_empty() {
            s.deck_filter_placeholder.to_string()
        } else {
            format!("{}{filter}", s.deck_filter_prefix)
        };
        commands.push(DrawCommand::DrawText {
            rect: Rect::new(20.0, 46.0, LEFT_W - 32.0, 26.0),
            text: filter_label,
            font_size: 11.5,
            color: if filter.is_empty() {
                Rgba::new(161, 161, 170, 255)
            } else {
                Rgba::new(244, 244, 245, 255)
            },
            bold: false,
            align: TextAlign::Left,
        });

        // Item list (up to 8 visible rows around selected_item)
        const VISIBLE_ROWS: usize = 8;
        const ROW_H: f32 = 30.0;
        let scroll_offset = if selected_item >= VISIBLE_ROWS {
            selected_item - VISIBLE_ROWS + 1
        } else {
            0
        };

        let mut y = 80.0;
        if items.is_empty() {
            commands.push(DrawCommand::DrawText {
                rect: Rect::new(16.0, y, LEFT_W - 24.0, 28.0),
                text: s.deck_empty.into(),
                font_size: 12.0,
                color: Rgba::new(161, 161, 170, 255),
                bold: false,
                align: TextAlign::Left,
            });
        } else {
            for (vis_idx, item) in items
                .iter()
                .skip(scroll_offset)
                .take(VISIBLE_ROWS)
                .enumerate()
            {
                let real_idx = scroll_offset + vis_idx;
                let selected = real_idx == selected_item;
                let row_rect = Rect::new(12.0, y, LEFT_W - 16.0, ROW_H - 2.0);
                self.item_rects.push((real_idx, row_rect));

                if selected {
                    commands.push(DrawCommand::FillRoundedRect {
                        rect: row_rect,
                        radius: 6.0,
                        color: Rgba::new(59, 130, 246, 95),
                    });
                }

                let label = if item.pinned {
                    format!("★ {}", item.preview)
                } else {
                    item.preview.clone()
                };

                commands.push(DrawCommand::PushClip { rect: row_rect });
                commands.push(DrawCommand::DrawText {
                    rect: Rect::new(20.0, y, LEFT_W - 32.0, ROW_H - 2.0),
                    text: label,
                    font_size: 12.0,
                    color: Rgba::new(244, 244, 245, 255),
                    bold: selected,
                    align: TextAlign::Left,
                });
                commands.push(DrawCommand::PopClip);

                y += ROW_H;
            }
        }

        // Right-side PreviewDocument pane
        let preview_pane = Rect::new(RIGHT_X, 46.0, RIGHT_W, H - 82.0);
        commands.push(DrawCommand::FillRoundedRect {
            rect: preview_pane,
            radius: 8.0,
            color: Rgba::new(31, 31, 36, 230),
        });
        commands.push(DrawCommand::StrokeRoundedRect {
            rect: preview_pane,
            radius: 8.0,
            color: Rgba::new(63, 63, 70, 160),
            stroke_width: 1.0,
        });

        commands.push(DrawCommand::PushClip { rect: preview_pane });
        if let Some(doc) = preview {
            let mut py = preview_pane.y + 8.0;

            // Badges row
            let mut bx = preview_pane.x + 10.0;
            for badge in &doc.summary_badges {
                let bw = (badge.text.chars().count() as f32 * 6.5 + 14.0).min(120.0);
                if bx + bw > preview_pane.x + preview_pane.width - 8.0 {
                    break;
                }
                let brect = Rect::new(bx, py, bw, 20.0);
                commands.push(DrawCommand::FillRoundedRect {
                    rect: brect,
                    radius: 4.0,
                    color: Rgba::new(
                        badge.bg_color_rgba[0],
                        badge.bg_color_rgba[1],
                        badge.bg_color_rgba[2],
                        badge.bg_color_rgba[3],
                    ),
                });
                commands.push(DrawCommand::DrawText {
                    rect: brect,
                    text: badge.text.clone(),
                    font_size: 10.5,
                    color: Rgba::new(
                        badge.text_color_rgba[0],
                        badge.text_color_rgba[1],
                        badge.text_color_rgba[2],
                        badge.text_color_rgba[3],
                    ),
                    bold: true,
                    align: TextAlign::Center,
                });
                bx += bw + 6.0;
            }
            py += 28.0;

            for block in &doc.blocks {
                match block {
                    PreviewBlock::PlainText(text) => {
                        const MAX_COLS: usize = 48;
                        for raw_line in text.lines() {
                            let chars: Vec<char> = raw_line.chars().collect();
                            if chars.is_empty() {
                                py += 16.0;
                                continue;
                            }
                            for chunk in chars.chunks(MAX_COLS) {
                                if py + 17.0 > preview_pane.y + preview_pane.height - 6.0 {
                                    break;
                                }
                                let seg: String = chunk.iter().collect();
                                commands.push(DrawCommand::DrawText {
                                    rect: Rect::new(
                                        preview_pane.x + 10.0,
                                        py,
                                        preview_pane.width - 20.0,
                                        17.0,
                                    ),
                                    text: seg,
                                    font_size: 11.5,
                                    color: Rgba::new(228, 228, 231, 255),
                                    bold: false,
                                    align: TextAlign::Left,
                                });
                                py += 17.0;
                            }
                            if py + 17.0 > preview_pane.y + preview_pane.height - 6.0 {
                                break;
                            }
                        }
                    }
                    PreviewBlock::ImagePreview {
                        width,
                        height,
                        rgba_thumb,
                    } => {
                        let max_w = preview_pane.width - 20.0;
                        let max_h = (preview_pane.y + preview_pane.height - 46.0 - py).max(60.0);
                        let fw = (*width as f32).max(1.0);
                        let fh = (*height as f32).max(1.0);
                        let scale = (max_w / fw).min(max_h / fh).min(1.0);
                        let dw = fw * scale;
                        let dh = fh * scale;
                        let dx = preview_pane.x + 10.0 + (max_w - dw) * 0.5;
                        commands.push(DrawCommand::DrawRgbaBitmap {
                            rect: Rect::new(dx, py, dw, dh),
                            width: *width,
                            height: *height,
                            rgba: rgba_thumb.clone(),
                        });
                        py += dh + 8.0;
                    }
                    PreviewBlock::KeyValueTable(rows) => {
                        for (k, v) in rows.iter().take(6) {
                            if py + 18.0 > preview_pane.y + preview_pane.height - 6.0 {
                                break;
                            }
                            commands.push(DrawCommand::DrawText {
                                rect: Rect::new(
                                    preview_pane.x + 10.0,
                                    py,
                                    preview_pane.width - 20.0,
                                    18.0,
                                ),
                                text: format!("{k}: {v}"),
                                font_size: 11.0,
                                color: Rgba::new(161, 161, 170, 255),
                                bold: false,
                                align: TextAlign::Left,
                            });
                            py += 18.0;
                        }
                    }
                    _ => {}
                }
            }
        } else {
            commands.push(DrawCommand::DrawText {
                rect: Rect::new(
                    preview_pane.x + 12.0,
                    preview_pane.y + 12.0,
                    preview_pane.width - 24.0,
                    22.0,
                ),
                text: s.deck_select_preview.into(),
                font_size: 11.5,
                color: Rgba::new(161, 161, 170, 255),
                bold: false,
                align: TextAlign::Left,
            });
        }
        commands.push(DrawCommand::PopClip);

        // Footer shortcut bar
        commands.push(DrawCommand::DrawText {
            rect: Rect::new(14.0, H - 28.0, W - 28.0, 20.0),
            text: s.deck_footer.into(),
            font_size: 10.0,
            color: Rgba::new(161, 161, 170, 255),
            bold: false,
            align: TextAlign::Left,
        });

        DrawScene {
            width: W,
            height: H,
            commands,
        }
    }
}

/// Platform-agnostic single-page Quick Help overlay (opened via `F1` or tray menu).
pub fn build_quick_help_scene(locale: Locale) -> DrawScene {
    let s = locale.strings();
    const W: f32 = PasteDeckView::WIDTH;
    const H: f32 = PasteDeckView::HEIGHT;
    let mut commands = Vec::new();

    commands.push(DrawCommand::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, W, H),
        radius: 12.0,
        color: Rgba::new(24, 24, 27, 248),
    });
    commands.push(DrawCommand::StrokeRoundedRect {
        rect: Rect::new(0.5, 0.5, W - 1.0, H - 1.0),
        radius: 12.0,
        color: Rgba::new(63, 63, 70, 230),
        stroke_width: 1.0,
    });

    // Header
    commands.push(DrawCommand::DrawText {
        rect: Rect::new(20.0, 14.0, W - 40.0, 24.0),
        text: s.help_title.into(),
        font_size: 14.0,
        color: Rgba::new(250, 250, 250, 255),
        bold: true,
        align: TextAlign::Left,
    });
    commands.push(DrawCommand::FillRect {
        rect: Rect::new(20.0, 42.0, W - 40.0, 1.0),
        color: Rgba::new(63, 63, 70, 200),
    });

    let left_col: [(&str, &str); 10] = [
        (s.help_hdr_copy, ""),
        ("Wheel / Left / Right", s.help_copy_cycle),
        ("Enter / Click", s.help_copy_commit),
        ("Esc", s.help_copy_cancel),
        ("", ""),
        (s.help_hdr_deck, ""),
        ("Left / Right / Tab", s.help_deck_tabs),
        ("Up / Down / Click", s.help_deck_select),
        ("Type / Backspace", s.help_deck_filter),
        ("Esc / Click outside", s.help_deck_close),
    ];

    let right_col: [(&str, &str); 10] = [
        (s.help_hdr_actions, ""),
        ("Enter / Double-click", s.help_act_paste),
        ("Shift+Enter", s.help_act_plain),
        ("Ctrl+C", s.help_act_copy),
        ("Ctrl+Left / Ctrl+Right", s.help_act_move),
        ("Ctrl+P", s.help_act_pin),
        ("Delete / Ctrl+Z", s.help_act_del_undo),
        ("", ""),
        (s.help_hdr_privacy, ""),
        ("Tray Menu", s.help_priv_tray),
    ];

    let draw_col = |cmds: &mut Vec<DrawCommand>, base_x: f32, rows: &[(&str, &str)]| {
        let mut y = 54.0;
        for (key, desc) in rows {
            if key.is_empty() && desc.is_empty() {
                y += 10.0;
                continue;
            }
            if desc.is_empty() {
                cmds.push(DrawCommand::DrawText {
                    rect: Rect::new(base_x, y, 320.0, 20.0),
                    text: (*key).to_string(),
                    font_size: 11.0,
                    color: Rgba::new(96, 165, 250, 255),
                    bold: true,
                    align: TextAlign::Left,
                });
                y += 22.0;
            } else {
                cmds.push(DrawCommand::DrawText {
                    rect: Rect::new(base_x, y, 148.0, 20.0),
                    text: (*key).to_string(),
                    font_size: 11.0,
                    color: Rgba::new(244, 244, 245, 255),
                    bold: true,
                    align: TextAlign::Left,
                });
                cmds.push(DrawCommand::DrawText {
                    rect: Rect::new(base_x + 150.0, y, 185.0, 20.0),
                    text: (*desc).to_string(),
                    font_size: 11.0,
                    color: Rgba::new(161, 161, 170, 255),
                    bold: false,
                    align: TextAlign::Left,
                });
                y += 22.0;
            }
        }
    };

    draw_col(&mut commands, 20.0, &left_col);
    draw_col(&mut commands, 368.0, &right_col);

    // Privacy & offline note
    commands.push(DrawCommand::FillRoundedRect {
        rect: Rect::new(20.0, H - 68.0, W - 40.0, 30.0),
        radius: 6.0,
        color: Rgba::new(39, 39, 42, 200),
    });
    commands.push(DrawCommand::DrawText {
        rect: Rect::new(30.0, H - 68.0, W - 60.0, 30.0),
        text: s.help_priv_note.into(),
        font_size: 10.5,
        color: Rgba::new(212, 212, 216, 255),
        bold: false,
        align: TextAlign::Left,
    });

    // Footer
    commands.push(DrawCommand::DrawText {
        rect: Rect::new(20.0, H - 28.0, W - 40.0, 20.0),
        text: s.help_footer.into(),
        font_size: 10.0,
        color: Rgba::new(161, 161, 170, 255),
        bold: false,
        align: TextAlign::Left,
    });

    DrawScene {
        width: W,
        height: H,
        commands,
    }
}
