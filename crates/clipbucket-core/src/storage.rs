use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use clipbucket_platform::{ClipRepresentation, RawClip};
use clipbucket_plugin_api::{Badge, PreviewBlock, PreviewDocument};
use rusqlite::{params, Connection};
use thiserror::Error;

use crate::{canonical_hash, BucketConfig, Config};

const INLINE_THRESHOLD_BYTES: usize = 64 * 1024;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone)]
pub struct DataPaths {
    pub base_dir: PathBuf,
    pub db_path: PathBuf,
    pub blobs_dir: PathBuf,
    pub config_path: PathBuf,
}

impl DataPaths {
    /// Portable layout next to `clipbucket.exe`:
    /// `clipbucket.exe`, `config.toml`, `clipbucket.db`, `blobs\*`.
    pub fn resolve_portable() -> Self {
        let base_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        Self::from_base(base_dir)
    }

    /// Non-portable layout for packaged installs (e.g., Microsoft Store MSIX where the
    /// install directory under `WindowsApps` is read-only): `%LOCALAPPDATA%\ClipBucket\`.
    pub fn resolve_packaged(app_folder: &str) -> Self {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let base_dir = PathBuf::from(local_app_data).join(app_folder);
            let _ = std::fs::create_dir_all(&base_dir);
            return Self::from_base(base_dir);
        }
        Self::resolve_portable()
    }

    pub fn from_base(base_dir: PathBuf) -> Self {
        let db_path = base_dir.join("clipbucket.db");
        let blobs_dir = base_dir.join("blobs");
        let config_path = base_dir.join("config.toml");
        Self {
            base_dir,
            db_path,
            blobs_dir,
            config_path,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClipSummary {
    pub id: i64,
    pub bucket_id: String,
    pub content_hash: String,
    pub kind: String,
    pub preview: String,
    pub mime_type: String,
    pub source_app: Option<String>,
    pub pinned: bool,
    pub byte_size: usize,
    pub last_used_at: i64,
}

pub struct ClipStore {
    conn: Connection,
    blobs_dir: PathBuf,
}

impl ClipStore {
    pub fn open(paths: &DataPaths, config: &Config) -> Result<Self, StorageError> {
        std::fs::create_dir_all(&paths.blobs_dir)?;
        let conn = Connection::open(&paths.db_path)?;

        // Portable, crash-safe WAL + exclusive lock while running so the DB file cannot
        // be accidentally deleted or modified externally. Cap SQLite cache to 512 KB.
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA locking_mode = EXCLUSIVE;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -512;
             PRAGMA mmap_size = 0;",
        )?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS buckets (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                color_hex TEXT NOT NULL,
                max_items INTEGER NOT NULL DEFAULT 50
            );
            CREATE TABLE IF NOT EXISTS clips (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                bucket_id TEXT NOT NULL REFERENCES buckets(id) ON DELETE CASCADE,
                content_hash TEXT NOT NULL,
                kind TEXT NOT NULL,
                text_preview TEXT,
                text_body TEXT,
                blob_path TEXT,
                mime_type TEXT NOT NULL,
                source_app TEXT,
                pinned INTEGER NOT NULL DEFAULT 0,
                byte_size INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                last_used_at INTEGER NOT NULL,
                UNIQUE(bucket_id, content_hash)
            );
            CREATE TABLE IF NOT EXISTS clip_formats (
                clip_id INTEGER NOT NULL REFERENCES clips(id) ON DELETE CASCADE,
                mime_type TEXT NOT NULL,
                inline_bytes BLOB,
                blob_path TEXT,
                PRIMARY KEY (clip_id, mime_type)
            );
            CREATE INDEX IF NOT EXISTS idx_clips_bucket_order
                ON clips(bucket_id, pinned DESC, last_used_at DESC);
            CREATE INDEX IF NOT EXISTS idx_clips_hash
                ON clips(content_hash);",
        )?;

        let mut store = Self {
            conn,
            blobs_dir: paths.blobs_dir.clone(),
        };
        store.sync_buckets(&config.buckets)?;
        Ok(store)
    }

    pub fn sync_buckets(&mut self, buckets: &[BucketConfig]) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        for (idx, b) in buckets.iter().enumerate() {
            tx.execute(
                "INSERT INTO buckets (id, name, sort_order, color_hex, max_items)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    sort_order = excluded.sort_order,
                    color_hex = excluded.color_hex,
                    max_items = excluded.max_items",
                params![b.id, b.name, idx as i64, b.accent_color, b.max_items as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn commit_clip(
        &mut self,
        bucket_id: &str,
        max_items: usize,
        raw: &RawClip,
    ) -> Result<i64, StorageError> {
        let content_hash = canonical_hash(raw);
        let now = unix_now_ms();
        let kind = detect_kind(raw);
        let primary_mime = raw
            .representations
            .first()
            .map(|r| r.mime_type.as_str())
            .unwrap_or("application/octet-stream");
        let preview = build_preview_line(raw, kind);
        let total_bytes: usize = raw.representations.iter().map(|r| r.bytes.len()).sum();

        let text_body = raw.text_fallback.as_deref().and_then(|t| {
            if t.len() <= INLINE_THRESHOLD_BYTES {
                Some(t)
            } else {
                None
            }
        });

        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO clips (
                bucket_id, content_hash, kind, text_preview, text_body, blob_path,
                mime_type, source_app, pinned, byte_size, created_at, last_used_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, 0, ?8, ?9, ?9)
             ON CONFLICT(bucket_id, content_hash) DO UPDATE SET
                kind = excluded.kind,
                text_preview = excluded.text_preview,
                text_body = excluded.text_body,
                mime_type = excluded.mime_type,
                source_app = COALESCE(excluded.source_app, clips.source_app),
                byte_size = excluded.byte_size,
                last_used_at = excluded.last_used_at",
            params![
                bucket_id,
                content_hash,
                kind,
                preview,
                text_body,
                primary_mime,
                raw.source_app,
                total_bytes as i64,
                now,
            ],
        )?;

        let clip_id: i64 = tx.query_row(
            "SELECT id FROM clips WHERE bucket_id = ?1 AND content_hash = ?2",
            params![bucket_id, content_hash],
            |row| row.get(0),
        )?;

        tx.execute("DELETE FROM clip_formats WHERE clip_id = ?1", params![clip_id])?;
        for rep in &raw.representations {
            if rep.bytes.len() > INLINE_THRESHOLD_BYTES {
                let blob_hash = blake3::hash(&rep.bytes).to_hex().to_string();
                let rel_path = format!("{blob_hash}.bin");
                let full_path = self.blobs_dir.join(&rel_path);
                if !full_path.exists() {
                    std::fs::write(&full_path, &rep.bytes)?;
                }
                tx.execute(
                    "INSERT INTO clip_formats (clip_id, mime_type, inline_bytes, blob_path)
                     VALUES (?1, ?2, NULL, ?3)",
                    params![clip_id, rep.mime_type, rel_path],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO clip_formats (clip_id, mime_type, inline_bytes, blob_path)
                     VALUES (?1, ?2, ?3, NULL)",
                    params![clip_id, rep.mime_type, rep.bytes],
                )?;
            }
        }

        // Enforce bucket max_items (evict oldest unpinned rows).
        let evicted = tx.execute(
            "DELETE FROM clips WHERE id IN (
                SELECT id FROM clips
                WHERE bucket_id = ?1 AND pinned = 0
                ORDER BY last_used_at DESC
                LIMIT -1 OFFSET ?2
            )",
            params![bucket_id, max_items as i64],
        )?;

        tx.commit()?;
        if evicted > 0 {
            let _ = self.gc_orphaned_blobs();
        }
        Ok(clip_id)
    }

    pub fn query_bucket(
        &self,
        bucket_id: Option<&str>,
        filter: &str,
        limit: usize,
    ) -> Result<Vec<ClipSummary>, StorageError> {
        let mut out = Vec::new();
        let trimmed = filter.trim();
        match (bucket_id, trimmed.is_empty()) {
            (Some(bid), true) => {
                let mut stmt = self.conn.prepare(
                    "SELECT id, bucket_id, content_hash, kind, COALESCE(text_preview, ''),
                            mime_type, source_app, pinned, byte_size, last_used_at
                     FROM clips
                     WHERE bucket_id = ?1
                     ORDER BY pinned DESC, last_used_at DESC
                     LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![bid, limit as i64], map_summary)?;
                for row in rows {
                    out.push(row?);
                }
            }
            (Some(bid), false) => {
                let pattern = format!("%{}%", trimmed.to_ascii_lowercase());
                let mut stmt = self.conn.prepare(
                    "SELECT id, bucket_id, content_hash, kind, COALESCE(text_preview, ''),
                            mime_type, source_app, pinned, byte_size, last_used_at
                     FROM clips
                     WHERE bucket_id = ?1
                       AND (LOWER(COALESCE(text_preview, '')) LIKE ?2
                            OR LOWER(COALESCE(text_body, '')) LIKE ?2
                            OR LOWER(COALESCE(source_app, '')) LIKE ?2)
                     ORDER BY pinned DESC, last_used_at DESC
                     LIMIT ?3",
                )?;
                let rows = stmt.query_map(params![bid, pattern, limit as i64], map_summary)?;
                for row in rows {
                    out.push(row?);
                }
            }
            (None, true) => {
                let mut stmt = self.conn.prepare(
                    "SELECT id, bucket_id, content_hash, kind, COALESCE(text_preview, ''),
                            mime_type, source_app, pinned, byte_size, last_used_at
                     FROM clips
                     ORDER BY pinned DESC, last_used_at DESC
                     LIMIT ?1",
                )?;
                let rows = stmt.query_map(params![limit as i64], map_summary)?;
                for row in rows {
                    out.push(row?);
                }
            }
            (None, false) => {
                let pattern = format!("%{}%", trimmed.to_ascii_lowercase());
                let mut stmt = self.conn.prepare(
                    "SELECT id, bucket_id, content_hash, kind, COALESCE(text_preview, ''),
                            mime_type, source_app, pinned, byte_size, last_used_at
                     FROM clips
                     WHERE (LOWER(COALESCE(text_preview, '')) LIKE ?1
                            OR LOWER(COALESCE(text_body, '')) LIKE ?1
                            OR LOWER(COALESCE(source_app, '')) LIKE ?1)
                     ORDER BY pinned DESC, last_used_at DESC
                     LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![pattern, limit as i64], map_summary)?;
                for row in rows {
                    out.push(row?);
                }
            }
        }
        Ok(out)
    }

    pub fn load_clip_raw(&self, clip_id: i64) -> Result<Option<RawClip>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT text_body, text_preview, source_app FROM clips WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![clip_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let text_body: Option<String> = row.get(0)?;
        let text_preview: Option<String> = row.get(1)?;
        let source_app: Option<String> = row.get(2)?;

        let mut fmt_stmt = self.conn.prepare(
            "SELECT mime_type, inline_bytes, blob_path FROM clip_formats WHERE clip_id = ?1",
        )?;
        let fmt_rows = fmt_stmt.query_map(params![clip_id], |r| {
            let mime_type: String = r.get(0)?;
            let inline: Option<Vec<u8>> = r.get(1)?;
            let blob_path: Option<String> = r.get(2)?;
            Ok((mime_type, inline, blob_path))
        })?;

        let mut representations = Vec::new();
        for item in fmt_rows {
            let (mime_type, inline, blob_path) = item?;
            if let Some(bytes) = inline {
                representations.push(ClipRepresentation { mime_type, bytes });
            } else if let Some(rel) = blob_path {
                let full = self.blobs_dir.join(&rel);
                if let Ok(bytes) = std::fs::read(full) {
                    representations.push(ClipRepresentation { mime_type, bytes });
                }
            }
        }

        let text_fallback = text_body.or(text_preview);
        Ok(Some(RawClip {
            representations,
            text_fallback,
            source_app,
        }))
    }

    pub fn build_preview_document(&self, clip_id: i64) -> Result<Option<PreviewDocument>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT kind, mime_type, byte_size, pinned, text_body, text_preview, source_app, content_hash
             FROM clips WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![clip_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let kind: String = row.get(0)?;
        let mime_type: String = row.get(1)?;
        let byte_size: i64 = row.get(2)?;
        let pinned = row.get::<_, i64>(3)? != 0;
        let text_body: Option<String> = row.get(4)?;
        let text_preview: Option<String> = row.get(5)?;
        let source_app: Option<String> = row.get(6)?;
        let content_hash: String = row.get(7)?;
        drop(rows);
        drop(stmt);

        // Query only format metadata (avoid loading large binary blobs into RAM).
        let mut fmt_stmt = self.conn.prepare(
            "SELECT mime_type, blob_path FROM clip_formats WHERE clip_id = ?1",
        )?;
        let fmt_meta: Vec<(String, Option<String>)> = fmt_stmt
            .query_map(params![clip_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        drop(fmt_stmt);

        let format_list: Vec<String> = fmt_meta.iter().map(|(m, _)| m.clone()).collect();

        let mut badges = vec![Badge {
            text: kind.to_uppercase(),
            bg_color_rgba: [59, 130, 246, 220],
            text_color_rgba: [255, 255, 255, 255],
        }];
        if pinned {
            badges.push(Badge {
                text: "PINNED".into(),
                bg_color_rgba: [245, 158, 11, 220],
                text_color_rgba: [24, 24, 27, 255],
            });
        }
        if let Some(ref src) = source_app {
            badges.push(Badge {
                text: src.clone(),
                bg_color_rgba: [63, 63, 70, 220],
                text_color_rgba: [228, 228, 231, 255],
            });
        }
        badges.push(Badge {
            text: format_size(byte_size as usize),
            bg_color_rgba: [39, 39, 42, 220],
            text_color_rgba: [161, 161, 170, 255],
        });

        let mut blocks = Vec::new();
        let has_uri_list = fmt_meta
            .iter()
            .any(|(m, _)| m.eq_ignore_ascii_case("text/uri-list"));

        if has_uri_list {
            if let Some(uris_bytes) = self.read_single_format(clip_id, "text/uri-list")? {
                let paths = String::from_utf8_lossy(&uris_bytes);
                let first_path = paths.lines().next().unwrap_or("").trim();
                if is_image_file_path(first_path) {
                    if let Some((orig_w, orig_h, tw, th, rgba)) =
                        self.load_or_build_external_image_thumb(first_path)
                    {
                        badges.push(Badge {
                            text: format!("{orig_w}×{orig_h}"),
                            bg_color_rgba: [16, 185, 129, 220],
                            text_color_rgba: [255, 255, 255, 255],
                        });
                        blocks.push(PreviewBlock::ImagePreview {
                            width: tw,
                            height: th,
                            rgba_thumb: rgba,
                        });
                    }
                }
                let kv: Vec<(String, String)> = paths
                    .lines()
                    .enumerate()
                    .take(4)
                    .map(|(i, p)| (format!("File {}", i + 1), p.to_string()))
                    .collect();
                blocks.push(PreviewBlock::KeyValueTable(kv));
            }
        } else if let Some((orig_w, orig_h, tw, th, rgba)) =
            self.load_or_build_clip_image_thumb(clip_id, &content_hash, &fmt_meta)?
        {
            badges.push(Badge {
                text: format!("{orig_w}×{orig_h}"),
                bg_color_rgba: [16, 185, 129, 220],
                text_color_rgba: [255, 255, 255, 255],
            });
            blocks.push(PreviewBlock::ImagePreview {
                width: tw,
                height: th,
                rgba_thumb: rgba,
            });
        } else if let Some(text) = text_body.or(text_preview) {
            let clipped: String = text.chars().take(1500).collect();
            blocks.push(PreviewBlock::PlainText(clipped));
        } else {
            blocks.push(PreviewBlock::KeyValueTable(vec![
                ("Primary MIME".into(), mime_type.clone()),
                ("Formats".into(), format_list.join(", ")),
                ("Size".into(), format_size(byte_size as usize)),
            ]));
        }

        if !format_list.is_empty() {
            blocks.push(PreviewBlock::KeyValueTable(vec![(
                "Formats".into(),
                format_list.join(", "),
            )]));
        }

        Ok(Some(PreviewDocument {
            title: source_app.unwrap_or(mime_type),
            summary_badges: badges,
            blocks,
        }))
    }

    fn read_single_format(
        &self,
        clip_id: i64,
        mime: &str,
    ) -> Result<Option<Vec<u8>>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT inline_bytes, blob_path FROM clip_formats WHERE clip_id = ?1 AND LOWER(mime_type) = LOWER(?2)",
        )?;
        let mut rows = stmt.query(params![clip_id, mime])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let inline: Option<Vec<u8>> = row.get(0)?;
        let blob_path: Option<String> = row.get(1)?;
        if let Some(bytes) = inline {
            return Ok(Some(bytes));
        }
        if let Some(rel) = blob_path {
            let full = self.blobs_dir.join(rel);
            if let Ok(bytes) = std::fs::read(full) {
                return Ok(Some(bytes));
            }
        }
        Ok(None)
    }

    fn load_or_build_clip_image_thumb(
        &self,
        clip_id: i64,
        content_hash: &str,
        fmt_meta: &[(String, Option<String>)],
    ) -> Result<Option<(u32, u32, u32, u32, Vec<u8>)>, StorageError> {
        // Prefer PNG over DIBV5 over DIB so we only ever read ONE image representation.
        let preferred = ["image/png", "image/x-win-dibv5", "image/x-win-dib"];
        let chosen = preferred.iter().find_map(|target| {
            fmt_meta
                .iter()
                .find(|(m, _)| m.eq_ignore_ascii_case(target))
                .map(|(m, bp)| (m.as_str(), bp.as_deref()))
        });
        let Some((chosen_mime, blob_path)) = chosen else {
            return Ok(None);
        };

        let cache_stem = blob_path
            .and_then(|p| p.strip_suffix(".bin"))
            .unwrap_or(content_hash);
        let thumb_path = self.blobs_dir.join(format!("{cache_stem}.thumb"));
        if let Some(cached) = read_thumb_cache(&thumb_path) {
            return Ok(Some(cached));
        }

        let Some(bytes) = self.read_single_format(clip_id, chosen_mime)? else {
            return Ok(None);
        };
        let decoded = if chosen_mime.eq_ignore_ascii_case("image/png") {
            decode_image_thumb_bounded(&bytes)
        } else {
            decode_dib_thumb_bounded(&bytes)
        };
        if let Some(ref res) = decoded {
            let _ = write_thumb_cache(&thumb_path, res.0, res.1, res.2, res.3, &res.4);
        }
        Ok(decoded)
    }

    fn load_or_build_external_image_thumb(
        &self,
        path_str: &str,
    ) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
        let meta = std::fs::metadata(path_str).ok()?;
        let size = meta.len();
        if size == 0 || size > 64 * 1024 * 1024 {
            return None;
        }
        let mtime_nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);

        let mut hasher = blake3::Hasher::new();
        hasher.update(path_str.as_bytes());
        hasher.update(&size.to_le_bytes());
        hasher.update(&mtime_nanos.to_le_bytes());
        let key = hasher.finalize().to_hex().to_string();
        let thumb_path = self.blobs_dir.join(format!("ext_{key}.thumb"));

        if let Some(cached) = read_thumb_cache(&thumb_path) {
            return Some(cached);
        }

        let bytes = std::fs::read(path_str).ok()?;
        let decoded = decode_image_thumb_bounded(&bytes)?;
        let _ = write_thumb_cache(&thumb_path, decoded.0, decoded.1, decoded.2, decoded.3, &decoded.4);
        Some(decoded)
    }

    pub fn shrink_memory(&self) {
        let _ = self.conn.execute_batch("PRAGMA shrink_memory;");
    }

    pub fn gc_orphaned_blobs(&self) -> Result<(), StorageError> {
        use std::collections::HashSet;
        let mut live_stems = HashSet::<String>::new();

        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT blob_path FROM clip_formats WHERE blob_path IS NOT NULL")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for row in rows.flatten() {
            if let Some(stem) = row.strip_suffix(".bin") {
                live_stems.insert(stem.to_string());
            }
        }
        drop(stmt);

        let mut cstmt = self.conn.prepare("SELECT DISTINCT content_hash FROM clips")?;
        let crows = cstmt.query_map([], |r| r.get::<_, String>(0))?;
        for row in crows.flatten() {
            live_stems.insert(row);
        }
        drop(cstmt);

        if let Ok(entries) = std::fs::read_dir(&self.blobs_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if let Some(stem) = name.strip_suffix(".bin") {
                    if !live_stems.contains(stem) {
                        let _ = std::fs::remove_file(&path);
                    }
                } else if let Some(stem) = name.strip_suffix(".thumb") {
                    if !stem.starts_with("ext_") && !live_stems.contains(stem) {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn toggle_pin(&mut self, clip_id: i64) -> Result<bool, StorageError> {
        self.conn.execute(
            "UPDATE clips SET pinned = CASE WHEN pinned = 0 THEN 1 ELSE 0 END WHERE id = ?1",
            params![clip_id],
        )?;
        let pinned: i64 = self.conn.query_row(
            "SELECT pinned FROM clips WHERE id = ?1",
            params![clip_id],
            |r| r.get(0),
        )?;
        Ok(pinned != 0)
    }

    /// Deletes a clip row without running blob GC immediately so `Ctrl+Z` undo
    /// while the Paste Deck is open can restore large binary payloads losslessly.
    pub fn delete_clip_deferred_gc(&mut self, clip_id: i64) -> Result<Option<(String, RawClip, bool)>, StorageError> {
        let meta: Option<(String, i64)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT bucket_id, pinned FROM clips WHERE id = ?1")?;
            let mut rows = stmt.query(params![clip_id])?;
            if let Some(row) = rows.next()? {
                Some((row.get(0)?, row.get(1)?))
            } else {
                None
            }
        };
        let Some((bucket_id, pinned)) = meta else {
            return Ok(None);
        };
        let raw = self.load_clip_raw(clip_id)?;
        self.conn
            .execute("DELETE FROM clips WHERE id = ?1", params![clip_id])?;
        Ok(raw.map(|r| (bucket_id, r, pinned != 0)))
    }

    pub fn restore_clip(
        &mut self,
        bucket_id: &str,
        max_items: usize,
        raw: &RawClip,
        pinned: bool,
    ) -> Result<i64, StorageError> {
        let id = self.commit_clip(bucket_id, max_items, raw)?;
        if pinned {
            self.conn
                .execute("UPDATE clips SET pinned = 1 WHERE id = ?1", params![id])?;
        }
        Ok(id)
    }

    /// Moves a clip to another bucket. If the target bucket already contains the same
    /// canonical hash, bumps the target row's `last_used_at` and removes the duplicate source row.
    pub fn move_clip_to_bucket(
        &mut self,
        clip_id: i64,
        target_bucket_id: &str,
    ) -> Result<(), StorageError> {
        let info: Option<(String, String)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT bucket_id, content_hash FROM clips WHERE id = ?1")?;
            let mut rows = stmt.query(params![clip_id])?;
            if let Some(r) = rows.next()? {
                Some((r.get(0)?, r.get(1)?))
            } else {
                None
            }
        };
        let Some((src_bucket, content_hash)) = info else {
            return Ok(());
        };
        if src_bucket == target_bucket_id {
            return Ok(());
        }
        let existing_target: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM clips WHERE bucket_id = ?1 AND content_hash = ?2",
                params![target_bucket_id, content_hash],
                |r| r.get(0),
            )
            .ok();
        if let Some(dup_id) = existing_target {
            let now = unix_now_ms();
            self.conn.execute(
                "UPDATE clips SET last_used_at = ?1 WHERE id = ?2",
                params![now, dup_id],
            )?;
            self.conn
                .execute("DELETE FROM clips WHERE id = ?1", params![clip_id])?;
        } else {
            self.conn.execute(
                "UPDATE clips SET bucket_id = ?1 WHERE id = ?2",
                params![target_bucket_id, clip_id],
            )?;
        }
        Ok(())
    }

    pub fn delete_clip(&mut self, clip_id: i64) -> Result<(), StorageError> {
        self.conn
            .execute("DELETE FROM clips WHERE id = ?1", params![clip_id])?;
        let _ = self.gc_orphaned_blobs();
        Ok(())
    }

    pub fn clear_unpinned(&mut self) -> Result<usize, StorageError> {
        let deleted = self
            .conn
            .execute("DELETE FROM clips WHERE pinned = 0", [])?;
        let _ = self.gc_orphaned_blobs();
        if let Ok(entries) = std::fs::read_dir(&self.blobs_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if name.starts_with("ext_") && name.ends_with(".thumb") {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
        }
        self.shrink_memory();
        Ok(deleted)
    }

    pub fn blobs_dir(&self) -> &Path {
        &self.blobs_dir
    }
}

fn map_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<ClipSummary> {
    Ok(ClipSummary {
        id: row.get(0)?,
        bucket_id: row.get(1)?,
        content_hash: row.get(2)?,
        kind: row.get(3)?,
        preview: row.get(4)?,
        mime_type: row.get(5)?,
        source_app: row.get(6)?,
        pinned: row.get::<_, i64>(7)? != 0,
        byte_size: row.get::<_, i64>(8)? as usize,
        last_used_at: row.get(9)?,
    })
}

fn detect_kind(raw: &RawClip) -> &'static str {
    if raw.find_mime("text/uri-list").is_some() {
        "file_list"
    } else if raw
        .representations
        .iter()
        .any(|r| r.mime_type.starts_with("image/"))
    {
        "image"
    } else if raw.representations.len() > 1 {
        "rich"
    } else {
        "text"
    }
}

fn build_preview_line(raw: &RawClip, kind: &str) -> String {
    if let Some(ref t) = raw.text_fallback {
        let mut collapsed = String::with_capacity(80);
        for word in t.split_whitespace() {
            if !collapsed.is_empty() {
                collapsed.push(' ');
            }
            for ch in word.chars() {
                if collapsed.chars().count() >= 80 {
                    break;
                }
                collapsed.push(ch);
            }
            if collapsed.chars().count() >= 80 {
                break;
            }
        }
        if !collapsed.is_empty() {
            return collapsed;
        }
    }
    match kind {
        "image" => "[Image]".to_string(),
        "file_list" => "[Files]".to_string(),
        _ => "[Binary Clip]".to_string(),
    }
}

fn is_image_file_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".bmp")
        || lower.ends_with(".gif")
        || lower.ends_with(".webp")
}

fn decode_dib_thumb_bounded(dib: &[u8]) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]);
    let file_size = (14 + dib.len()) as u32;
    let pixel_offset = 14 + header_size;
    let mut bmp = Vec::with_capacity(14 + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size.to_le_bytes());
    bmp.extend_from_slice(&[0u8; 4]);
    bmp.extend_from_slice(&pixel_offset.to_le_bytes());
    bmp.extend_from_slice(dib);
    decode_image_thumb_bounded(&bmp)
}

fn decode_image_thumb_bounded(bytes: &[u8]) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);

    let img = reader.decode().ok()?;
    let orig_w = img.width();
    let orig_h = img.height();
    let thumb = img.thumbnail(300, 180).to_rgba8();
    let tw = thumb.width();
    let th = thumb.height();
    Some((orig_w, orig_h, tw, th, thumb.into_raw()))
}

fn read_thumb_cache(path: &Path) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    let data = std::fs::read(path).ok()?;
    if data.len() < 16 {
        return None;
    }
    let orig_w = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let orig_h = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    let tw = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
    let th = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);
    let expected = (tw as usize).checked_mul(th as usize)?.checked_mul(4)?;
    if data.len() != 16 + expected {
        return None;
    }
    Some((orig_w, orig_h, tw, th, data[16..].to_vec()))
}

fn write_thumb_cache(
    path: &Path,
    orig_w: u32,
    orig_h: u32,
    tw: u32,
    th: u32,
    rgba: &[u8],
) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(16 + rgba.len());
    buf.extend_from_slice(&orig_w.to_le_bytes());
    buf.extend_from_slice(&orig_h.to_le_bytes());
    buf.extend_from_slice(&tw.to_le_bytes());
    buf.extend_from_slice(&th.to_le_bytes());
    buf.extend_from_slice(rgba);
    std::fs::write(path, buf)
}

fn format_size(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn unix_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths(name: &str) -> DataPaths {
        let dir = std::env::temp_dir().join(format!("clipbucket_test_{name}_{}", unix_now_ms()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        DataPaths::from_base(dir)
    }

    #[test]
    fn initializes_db_deduplicates_and_offloads_blobs() {
        let paths = temp_paths("dedup_blob");
        let cfg = Config::default();
        let mut store = ClipStore::open(&paths, &cfg).unwrap();
        assert!(paths.db_path.exists());
        assert!(paths.blobs_dir.exists());

        let small_plain = RawClip {
            representations: vec![ClipRepresentation {
                mime_type: "text/plain".into(),
                bytes: b"hello world".to_vec(),
            }],
            text_fallback: Some("hello world".into()),
            source_app: Some("notepad.exe".into()),
        };
        let id1 = store.commit_clip("general", 50, &small_plain).unwrap();

        // Same canonical text + extra HTML format -> deduplicates and updates formats
        let small_rich = RawClip {
            representations: vec![
                ClipRepresentation {
                    mime_type: "text/plain".into(),
                    bytes: b"hello world".to_vec(),
                },
                ClipRepresentation {
                    mime_type: "text/html".into(),
                    bytes: b"<b>hello world</b>".to_vec(),
                },
            ],
            text_fallback: Some("hello world".into()),
            source_app: Some("chrome.exe".into()),
        };
        let id2 = store.commit_clip("general", 50, &small_rich).unwrap();
        assert_eq!(id1, id2);

        // Large payload (>64 KB) offloads to blobs/
        let big_bytes = vec![0xABu8; 80 * 1024];
        let big_clip = RawClip {
            representations: vec![ClipRepresentation {
                mime_type: "image/png".into(),
                bytes: big_bytes.clone(),
            }],
            text_fallback: None,
            source_app: Some("mspaint.exe".into()),
        };
        let big_id = store.commit_clip("images", 30, &big_clip).unwrap();
        let loaded = store.load_clip_raw(big_id).unwrap().unwrap();
        assert_eq!(loaded.find_mime("image/png").unwrap(), big_bytes.as_slice());
        assert!(std::fs::read_dir(&paths.blobs_dir).unwrap().count() >= 1);

        // Cleanup
        drop(store);
        let _ = std::fs::remove_dir_all(&paths.base_dir);
    }
}
