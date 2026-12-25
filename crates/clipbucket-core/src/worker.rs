use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};

use clipbucket_platform::RawClip;
use clipbucket_plugin_api::PreviewDocument;

use crate::storage::{ClipStore, ClipSummary, DataPaths};
use crate::Config;

pub enum WorkerCommand {
    SyncBuckets(Config),
    CommitClip {
        bucket_id: String,
        max_items: usize,
        raw: RawClip,
    },
    QueryBucket {
        request_id: u64,
        /// `None` queries across all buckets (virtual `All` tab).
        bucket_id: Option<String>,
        filter: String,
        selected_clip_id: Option<i64>,
    },
    LoadPreview {
        request_id: u64,
        clip_id: i64,
    },
    LoadForPaste {
        clip_id: i64,
        plain_only: bool,
        /// When `true`, writes to clipboard and closes deck without injecting `Ctrl+V`.
        stage_only: bool,
    },
    TogglePin {
        clip_id: i64,
        bucket_id: Option<String>,
        filter: String,
        request_id: u64,
    },
    DeleteClip {
        clip_id: i64,
        bucket_id: Option<String>,
        filter: String,
        request_id: u64,
    },
    RestoreClip {
        bucket_id: String,
        max_items: usize,
        raw: RawClip,
        pinned: bool,
        query_bucket_id: Option<String>,
        filter: String,
        request_id: u64,
    },
    MoveClip {
        clip_id: i64,
        target_bucket_id: String,
        query_bucket_id: Option<String>,
        filter: String,
        request_id: u64,
    },
    ClearUnpinned,
    FlushGcAndShrink,
    Shutdown,
}

pub enum WorkerResult {
    BucketItems {
        request_id: u64,
        items: Vec<ClipSummary>,
        preview: Option<PreviewDocument>,
    },
    PreviewReady {
        request_id: u64,
        clip_id: i64,
        preview: Option<PreviewDocument>,
    },
    PasteReady {
        clip: RawClip,
        plain_only: bool,
        stage_only: bool,
    },
    ClipDeleted {
        bucket_id: String,
        raw: RawClip,
        pinned: bool,
    },
    ClearedUnpinned(usize),
}

pub struct WorkerHandle {
    tx: Sender<WorkerCommand>,
    rx: Receiver<WorkerResult>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn spawn(
        paths: DataPaths,
        config: Config,
        notify_ui: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, crate::storage::StorageError> {
        let mut store = ClipStore::open(&paths, &config)?;
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<WorkerCommand>();
        let (res_tx, res_rx) = crossbeam_channel::unbounded::<WorkerResult>();

        let join = std::thread::Builder::new()
            .name("clipbucket-worker".into())
            .spawn(move || {
                while let Ok(cmd) = cmd_rx.recv() {
                    match cmd {
                        WorkerCommand::SyncBuckets(cfg) => {
                            let _ = store.sync_buckets(&cfg.buckets);
                        }
                        WorkerCommand::CommitClip {
                            bucket_id,
                            max_items,
                            raw,
                        } => {
                            let _ = store.commit_clip(&bucket_id, max_items, &raw);
                        }
                        WorkerCommand::QueryBucket {
                            request_id,
                            bucket_id,
                            filter,
                            selected_clip_id,
                        } => {
                            let items = store
                                .query_bucket(bucket_id.as_deref(), &filter, 50)
                                .unwrap_or_default();
                            let target_id = selected_clip_id
                                .filter(|id| items.iter().any(|it| it.id == *id))
                                .or_else(|| items.first().map(|it| it.id));
                            let preview = target_id
                                .and_then(|id| store.build_preview_document(id).ok().flatten());
                            let _ = res_tx.send(WorkerResult::BucketItems {
                                request_id,
                                items,
                                preview,
                            });
                            notify_ui();
                        }
                        WorkerCommand::LoadPreview {
                            request_id,
                            clip_id,
                        } => {
                            let preview = store.build_preview_document(clip_id).ok().flatten();
                            let _ = res_tx.send(WorkerResult::PreviewReady {
                                request_id,
                                clip_id,
                                preview,
                            });
                            notify_ui();
                        }
                        WorkerCommand::LoadForPaste {
                            clip_id,
                            plain_only,
                            stage_only,
                        } => {
                            if let Ok(Some(clip)) = store.load_clip_raw(clip_id) {
                                let _ = res_tx.send(WorkerResult::PasteReady {
                                    clip,
                                    plain_only,
                                    stage_only,
                                });
                                notify_ui();
                            }
                        }
                        WorkerCommand::TogglePin {
                            clip_id,
                            bucket_id,
                            filter,
                            request_id,
                        } => {
                            let _ = store.toggle_pin(clip_id);
                            let items = store
                                .query_bucket(bucket_id.as_deref(), &filter, 50)
                                .unwrap_or_default();
                            let preview = store.build_preview_document(clip_id).ok().flatten();
                            let _ = res_tx.send(WorkerResult::BucketItems {
                                request_id,
                                items,
                                preview,
                            });
                            notify_ui();
                        }
                        WorkerCommand::DeleteClip {
                            clip_id,
                            bucket_id,
                            filter,
                            request_id,
                        } => {
                            if let Ok(Some((orig_bucket, raw, pinned))) =
                                store.delete_clip_deferred_gc(clip_id)
                            {
                                let _ = res_tx.send(WorkerResult::ClipDeleted {
                                    bucket_id: orig_bucket,
                                    raw,
                                    pinned,
                                });
                            }
                            let items = store
                                .query_bucket(bucket_id.as_deref(), &filter, 50)
                                .unwrap_or_default();
                            let preview = items
                                .first()
                                .and_then(|it| store.build_preview_document(it.id).ok().flatten());
                            let _ = res_tx.send(WorkerResult::BucketItems {
                                request_id,
                                items,
                                preview,
                            });
                            notify_ui();
                        }
                        WorkerCommand::RestoreClip {
                            bucket_id,
                            max_items,
                            raw,
                            pinned,
                            query_bucket_id,
                            filter,
                            request_id,
                        } => {
                            let restored_id = store
                                .restore_clip(&bucket_id, max_items, &raw, pinned)
                                .ok();
                            let items = store
                                .query_bucket(query_bucket_id.as_deref(), &filter, 50)
                                .unwrap_or_default();
                            let preview = restored_id
                                .or_else(|| items.first().map(|it| it.id))
                                .and_then(|id| store.build_preview_document(id).ok().flatten());
                            let _ = res_tx.send(WorkerResult::BucketItems {
                                request_id,
                                items,
                                preview,
                            });
                            notify_ui();
                        }
                        WorkerCommand::MoveClip {
                            clip_id,
                            target_bucket_id,
                            query_bucket_id,
                            filter,
                            request_id,
                        } => {
                            let _ = store.move_clip_to_bucket(clip_id, &target_bucket_id);
                            let items = store
                                .query_bucket(query_bucket_id.as_deref(), &filter, 50)
                                .unwrap_or_default();
                            let preview = items
                                .first()
                                .and_then(|it| store.build_preview_document(it.id).ok().flatten());
                            let _ = res_tx.send(WorkerResult::BucketItems {
                                request_id,
                                items,
                                preview,
                            });
                            notify_ui();
                        }
                        WorkerCommand::ClearUnpinned => {
                            if let Ok(count) = store.clear_unpinned() {
                                let _ = res_tx.send(WorkerResult::ClearedUnpinned(count));
                                notify_ui();
                            }
                        }
                        WorkerCommand::FlushGcAndShrink => {
                            let _ = store.gc_orphaned_blobs();
                            store.shrink_memory();
                        }
                        WorkerCommand::Shutdown => break,
                    }
                }
            })
            .expect("spawn clipbucket-worker thread");

        Ok(Self {
            tx: cmd_tx,
            rx: res_rx,
            join: Some(join),
        })
    }

    pub fn send(&self, cmd: WorkerCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn try_recv(&self) -> Option<WorkerResult> {
        self.rx.try_recv().ok()
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
