use chrono::{Duration, Utc};
use image::{GenericImageView, ImageFormat};
use rand::Rng;
use rusqlite::{params, Connection, OptionalExtension, Result, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use crate::profile::Profile;

#[derive(Debug, Clone)]
pub struct ClipboardEntry {
    pub id: i64,
    pub content: String,
    pub content_type: String,
    pub timestamp: String,
    pub is_favorite: bool,
    pub image_data: Option<Arc<[u8]>>,
    pub image_thumb: Option<Arc<[u8]>>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
}

impl ClipboardEntry {
    pub fn image_dimensions(&self) -> Option<(u32, u32)> {
        self.image_width.zip(self.image_height)
    }
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn generate_encryption_key() -> String {
        let mut rng = rand::thread_rng();
        let random_bytes: [u8; 32] = rng.gen();
        hex::encode(random_bytes)
    }

    pub fn is_valid_encryption_key(key: &str) -> bool {
        key.len() == 64 && key.chars().all(|character| character.is_ascii_hexdigit())
    }

    pub fn open(profile: Profile) -> Result<Self> {
        Self::open_at(profile.data_dir())
    }

    pub fn open_at(data_dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&data_dir).ok();
        let key = Self::get_or_create_key(&data_dir)
            .expect("Failed to create or read yanklog encryption key");
        Self::open_at_with_key(data_dir, &key)
    }

    pub fn open_with_key(profile: Profile, key: &str) -> Result<Self> {
        Self::open_at_with_key(profile.data_dir(), key)
    }

    pub fn open_at_with_key(data_dir: PathBuf, key: &str) -> Result<Self> {
        std::fs::create_dir_all(&data_dir).ok();
        let db_path = data_dir.join("history.db");
        let mut conn = Connection::open(&db_path)?;
        conn.pragma_update(None, "key", key)?;

        if let Err(err) = conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(())) {
            eprintln!("Failed to unlock encrypted database: {err}");
            return Err(err);
        }

        let migration = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration.execute(
            "CREATE TABLE IF NOT EXISTS clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                content TEXT NOT NULL,
                content_type TEXT NOT NULL DEFAULT 'text',
                timestamp TEXT NOT NULL,
                is_favorite INTEGER NOT NULL DEFAULT 0,
                image_data BLOB,
                image_thumb BLOB,
                image_width INTEGER,
                image_height INTEGER,
                UNIQUE(content)
            )",
            [],
        )?;
        Self::ensure_column(
            &migration,
            "clipboard_history",
            "is_favorite",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        Self::ensure_column(&migration, "clipboard_history", "image_data", "BLOB")?;
        Self::ensure_column(&migration, "clipboard_history", "image_thumb", "BLOB")?;
        Self::ensure_column(&migration, "clipboard_history", "image_width", "INTEGER")?;
        Self::ensure_column(&migration, "clipboard_history", "image_height", "INTEGER")?;
        Self::backfill_image_metadata(&migration)?;
        migration.execute(
            "CREATE INDEX IF NOT EXISTS idx_timestamp ON clipboard_history(timestamp DESC)",
            [],
        )?;

        migration.commit()?;
        Ok(Self { conn })
    }

    fn backfill_image_metadata(conn: &Connection) -> Result<()> {
        let mut select = conn.prepare(
            "SELECT id, image_data FROM clipboard_history
             WHERE id > ?1 AND image_data IS NOT NULL AND image_thumb IS NULL
             ORDER BY id LIMIT 1",
        )?;
        let mut update = conn.prepare(
            "UPDATE clipboard_history
             SET image_thumb = ?1, image_width = ?2, image_height = ?3 WHERE id = ?4",
        )?;
        let mut last_id = i64::MIN;
        while let Some((id, png)) = select
            .query_row([last_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
            })
            .optional()?
        {
            last_id = id;
            // An unreadable image should not prevent the rest of history from opening.
            if let Ok(image) = ImageMetadata::from_png(&png) {
                update.execute(params![image.thumb, image.width, image.height, id])?;
            }
        }
        Ok(())
    }

    fn get_or_create_key(
        data_dir: &std::path::Path,
    ) -> std::result::Result<String, Box<dyn std::error::Error>> {
        let key_path = data_dir.join("secret.key");
        if key_path.exists() {
            return Ok(fs::read_to_string(&key_path)?.trim().to_string());
        }

        let key = Self::generate_encryption_key();
        fs::write(&key_path, &key)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&key_path)?.permissions();
            perms.set_mode(0o600);
            fs::set_permissions(&key_path, perms)?;
        }

        Ok(key)
    }

    pub fn insert_entry(&self, content: &str, content_type: &str) -> Result<i64> {
        self.upsert_entry(content, content_type, None, &Utc::now().to_rfc3339(), None)
    }

    pub fn insert_image(&self, png: &[u8]) -> Result<i64> {
        let content = format!("image:{}", hex::encode(Sha256::digest(png)));
        self.upsert_entry(&content, "image", Some(png), &Utc::now().to_rfc3339(), None)
    }

    pub fn restore_entry(&self, entry: &ClipboardEntry) -> Result<i64> {
        self.upsert_entry(
            &entry.content,
            &entry.content_type,
            entry.image_data.as_deref(),
            &entry.timestamp,
            Some(entry.is_favorite),
        )
    }

    fn upsert_entry(
        &self,
        content: &str,
        content_type: &str,
        image_data: Option<&[u8]>,
        timestamp: &str,
        favorite: Option<bool>,
    ) -> Result<i64> {
        let image = image_data
            .map(ImageMetadata::from_png)
            .transpose()
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        self.conn.query_row(
            "INSERT INTO clipboard_history
                 (content, content_type, timestamp, image_data, is_favorite,
                  image_thumb, image_width, image_height)
             VALUES (?1, ?2, ?3, ?4, COALESCE(?5, 0), ?6, ?7, ?8)
             ON CONFLICT(content) DO UPDATE SET
                 content_type = excluded.content_type,
                 timestamp = excluded.timestamp,
                 image_data = CASE WHEN excluded.content_type = 'image'
                     THEN COALESCE(excluded.image_data, clipboard_history.image_data) END,
                 image_thumb = CASE WHEN excluded.content_type = 'image'
                     THEN COALESCE(excluded.image_thumb, clipboard_history.image_thumb) END,
                 image_width = CASE WHEN excluded.content_type = 'image'
                     THEN COALESCE(excluded.image_width, clipboard_history.image_width) END,
                 image_height = CASE WHEN excluded.content_type = 'image'
                     THEN COALESCE(excluded.image_height, clipboard_history.image_height) END,
                 is_favorite = COALESCE(?5, clipboard_history.is_favorite)
             RETURNING id",
            params![
                content,
                content_type,
                timestamp,
                image_data,
                favorite,
                image.as_ref().map(|image| image.thumb.as_slice()),
                image.as_ref().map(|image| image.width),
                image.as_ref().map(|image| image.height),
            ],
            |row| row.get(0),
        )
    }

    pub fn get_history(&self, limit: Option<usize>) -> Result<Vec<ClipboardEntry>> {
        if let Some(limit) = limit {
            return self.get_history_page(limit, 0);
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, content, content_type, timestamp, is_favorite,
                    image_thumb, image_width, image_height
             FROM clipboard_history
             ORDER BY is_favorite DESC, timestamp DESC, id DESC",
        )?;
        let entries = stmt.query_map([], entry_from_row)?;
        entries.collect()
    }

    /// Full entries for encrypted backup export.
    pub fn get_history_for_backup(&self) -> Result<Vec<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, content, content_type, timestamp, is_favorite,
                    image_thumb, image_width, image_height, image_data
             FROM clipboard_history
             ORDER BY is_favorite DESC, timestamp DESC, id DESC",
        )?;
        let entries = stmt.query_map([], full_entry_from_row)?;
        entries.collect()
    }

    /// History for Quick Pick. Pinned entries sort first, so they are capped at half
    /// of `limit` whenever recent entries can fill the rest; otherwise enough pins
    /// could hide every recent entry.
    pub fn get_quick_pick_history(
        &self,
        limit: usize,
        pinned_only: bool,
    ) -> Result<Vec<ClipboardEntry>> {
        let limit = limit.max(1);
        let mut pinned = self.history_by_pin_state(true, limit)?;
        if pinned_only {
            return Ok(pinned);
        }
        let mut recent = self.history_by_pin_state(false, limit)?;
        let pin_slots = pinned
            .len()
            .min((limit - recent.len().min(limit)).max(limit / 2));
        pinned.truncate(pin_slots);
        recent.truncate(limit - pin_slots);
        pinned.append(&mut recent);
        Ok(pinned)
    }

    fn history_by_pin_state(&self, pinned: bool, limit: usize) -> Result<Vec<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, content, content_type, timestamp, is_favorite,
                    image_thumb, image_width, image_height
             FROM clipboard_history
             WHERE is_favorite = ?1
             ORDER BY timestamp DESC, id DESC
             LIMIT ?2",
        )?;
        let entries = stmt.query_map(params![i64::from(pinned), limit as i64], entry_from_row)?;
        entries.collect()
    }

    pub fn get_history_page(&self, limit: usize, offset: usize) -> Result<Vec<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, content, content_type, timestamp, is_favorite,
                    image_thumb, image_width, image_height
             FROM clipboard_history
             ORDER BY is_favorite DESC, timestamp DESC, id DESC
             LIMIT ?1 OFFSET ?2",
        )?;
        let entries = stmt.query_map(params![limit as i64, offset as i64], entry_from_row)?;
        entries.collect()
    }

    pub fn search_history(&self, query: &str, limit: Option<usize>) -> Result<Vec<ClipboardEntry>> {
        if let Some(limit) = limit {
            return self.search_history_page(query, limit, 0);
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, content, content_type, timestamp, is_favorite,
                    image_thumb, image_width, image_height
             FROM clipboard_history
             WHERE content_type <> 'image' AND content LIKE ?1 ESCAPE '\\'
             ORDER BY is_favorite DESC, timestamp DESC, id DESC",
        )?;
        let pattern = like_pattern(query);
        let entries = stmt.query_map([pattern], entry_from_row)?;
        entries.collect()
    }

    pub fn search_history_page(
        &self,
        query: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, content, content_type, timestamp, is_favorite,
                    image_thumb, image_width, image_height
             FROM clipboard_history
             WHERE content_type <> 'image' AND content LIKE ?1 ESCAPE '\\'
             ORDER BY is_favorite DESC, timestamp DESC, id DESC
             LIMIT ?2 OFFSET ?3",
        )?;
        let pattern = like_pattern(query);
        let entries = stmt.query_map(
            params![pattern, limit as i64, offset as i64],
            entry_from_row,
        )?;
        entries.collect()
    }

    pub fn count_search_history(&self, query: &str) -> Result<usize> {
        let pattern = like_pattern(query);
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM clipboard_history
             WHERE content_type <> 'image' AND content LIKE ?1 ESCAPE '\\'",
            [pattern],
            |row| row.get(0),
        )?;
        Ok(count as usize)
    }

    pub fn get_entry(&self, id: i64) -> Result<Option<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, content, content_type, timestamp, is_favorite,
                    image_thumb, image_width, image_height, image_data
             FROM clipboard_history
             WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map([id], full_entry_from_row)?;
        match rows.next() {
            Some(entry) => Ok(Some(entry?)),
            None => Ok(None),
        }
    }

    pub fn toggle_favorite(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE clipboard_history
             SET is_favorite = CASE is_favorite WHEN 0 THEN 1 ELSE 0 END
             WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn delete_entry(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM clipboard_history WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        self.conn.execute("DELETE FROM clipboard_history", [])?;
        Ok(())
    }

    pub fn clear_unpinned_history(&self) -> Result<usize> {
        self.conn
            .execute("DELETE FROM clipboard_history WHERE is_favorite = 0", [])
    }

    pub fn clear_older_than_days(&self, days: u32) -> Result<usize> {
        if days == 0 {
            return Ok(0);
        }
        let cutoff = Utc::now() - Duration::days(days as i64);
        let deleted = self.conn.execute(
            "DELETE FROM clipboard_history
             WHERE is_favorite = 0 AND timestamp < ?1",
            params![cutoff.to_rfc3339()],
        )?;
        Ok(deleted)
    }

    /// A counter SQLite bumps whenever another connection commits a change to the
    /// file, such as Quick Pick running in its own process.
    pub fn data_version(&self) -> Result<i64> {
        self.conn
            .query_row("PRAGMA data_version", [], |row| row.get(0))
    }

    pub fn count_entries(&self) -> Result<usize> {
        let count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM clipboard_history", [], |row| {
                    row.get(0)
                })?;
        Ok(count as usize)
    }

    pub fn count_unpinned_entries(&self) -> Result<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM clipboard_history WHERE is_favorite = 0",
            [],
            |row| row.get(0),
        )?;
        Ok(count as usize)
    }

    pub fn prune_old_entries(&self, max_entries: usize) -> Result<()> {
        self.conn.execute(
            "DELETE FROM clipboard_history
             WHERE id NOT IN (
                 SELECT id FROM clipboard_history
                 ORDER BY is_favorite DESC, timestamp DESC, id DESC
                 LIMIT ?1
             )",
            params![max_entries as i64],
        )?;
        Ok(())
    }

    fn ensure_column(conn: &Connection, table: &str, column: &str, definition: &str) -> Result<()> {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
        for existing in columns {
            if existing? == column {
                return Ok(());
            }
        }
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            [],
        )?;
        Ok(())
    }
}

/// Builds a substring LIKE pattern that matches `query` literally.
fn like_pattern(query: &str) -> String {
    let mut pattern = String::with_capacity(query.len() + 2);
    pattern.push('%');
    for character in query.chars() {
        if matches!(character, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('%');
    pattern
}

fn entry_from_row(row: &rusqlite::Row<'_>) -> Result<ClipboardEntry> {
    Ok(ClipboardEntry {
        id: row.get(0)?,
        content: row.get(1)?,
        content_type: row.get(2)?,
        timestamp: row.get(3)?,
        is_favorite: row.get::<_, i64>(4)? != 0,
        image_data: None,
        image_thumb: row.get::<_, Option<Vec<u8>>>(5)?.map(Arc::from),
        image_width: row.get(6)?,
        image_height: row.get(7)?,
    })
}

fn full_entry_from_row(row: &rusqlite::Row<'_>) -> Result<ClipboardEntry> {
    let mut entry = entry_from_row(row)?;
    entry.image_data = row.get::<_, Option<Vec<u8>>>(8)?.map(Arc::from);
    Ok(entry)
}

struct ImageMetadata {
    thumb: Vec<u8>,
    width: u32,
    height: u32,
}

impl ImageMetadata {
    fn from_png(png: &[u8]) -> image::ImageResult<Self> {
        const THUMB_SIZE: u32 = 256;
        let image = image::load_from_memory_with_format(png, ImageFormat::Png)?;
        let (width, height) = image.dimensions();
        let thumbnail = if width > THUMB_SIZE || height > THUMB_SIZE {
            image.thumbnail(THUMB_SIZE, THUMB_SIZE)
        } else {
            image
        };
        let mut thumb = Cursor::new(Vec::new());
        thumbnail.write_to(&mut thumb, ImageFormat::Png)?;
        Ok(Self {
            thumb: thumb.into_inner(),
            width,
            height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_encrypted_history_migrates_on_reopen() {
        let dir =
            std::env::temp_dir().join(format!("yanklog-migration-test-{}", rand::random::<u64>()));
        fs::create_dir_all(&dir).unwrap();
        let key = Database::generate_encryption_key();
        {
            let conn = Connection::open(dir.join("history.db")).unwrap();
            conn.pragma_update(None, "key", &key).unwrap();
            conn.execute_batch(
                "CREATE TABLE clipboard_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    content TEXT NOT NULL UNIQUE,
                    content_type TEXT NOT NULL DEFAULT 'text',
                    timestamp TEXT NOT NULL,
                    is_favorite INTEGER NOT NULL DEFAULT 0
                );
                INSERT INTO clipboard_history (content, timestamp, is_favorite)
                VALUES ('old clip', '2025-01-01T00:00:00Z', 1);",
            )
            .unwrap();
        }

        let db = Database::open_at_with_key(dir.clone(), &key).unwrap();
        let old = db.get_entry(1).unwrap().unwrap();
        assert_eq!(old.content, "old clip");
        assert!(old.is_favorite);
        assert!(old.image_data.is_none());
        let png = crate::clipboard::test_png();
        let id = db.insert_image(&png).unwrap();
        drop(db);

        let db = Database::open_at_with_key(dir.clone(), &key).unwrap();
        assert_eq!(db.count_entries().unwrap(), 2);
        let saved = db.get_entry(id).unwrap().unwrap();
        assert_eq!(saved.image_data.as_deref(), Some(png.as_slice()));
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn image_history_migration_backfills_scaled_thumbnail() {
        let dir =
            std::env::temp_dir().join(format!("yanklog-thumbnail-test-{}", rand::random::<u64>()));
        let key = Database::generate_encryption_key();
        let db = Database::open_at_with_key(dir.clone(), &key).unwrap();
        db.conn
            .execute_batch(
                "ALTER TABLE clipboard_history DROP COLUMN image_thumb;
                 ALTER TABLE clipboard_history DROP COLUMN image_width;
                 ALTER TABLE clipboard_history DROP COLUMN image_height;",
            )
            .unwrap();
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(512, 192)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();
        db.conn
            .execute(
                "INSERT INTO clipboard_history (content, content_type, timestamp, image_data)
                 VALUES ('image:legacy', 'image', '2025-01-01T00:00:00Z', ?1)",
                [&png],
            )
            .unwrap();
        drop(db);

        for _ in 0..2 {
            let db = Database::open_at_with_key(dir.clone(), &key).unwrap();
            let list = db.get_history(None).unwrap();
            let page = db.get_history_page(10, 0).unwrap();
            let picker = db.get_quick_pick_history(10, false).unwrap();
            for entry in [&list[0], &page[0], &picker[0]] {
                assert!(entry.image_data.is_none());
                assert_eq!(entry.image_dimensions(), Some((512, 192)));
                let thumbnail = image::load_from_memory_with_format(
                    entry.image_thumb.as_deref().unwrap(),
                    ImageFormat::Png,
                )
                .unwrap();
                assert_eq!(thumbnail.dimensions(), (256, 96));
            }
            let entry = db.get_entry(list[0].id).unwrap().unwrap();
            assert_eq!(entry.image_data.as_deref(), Some(png.as_slice()));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn identical_png_updates_timestamp_and_keeps_pin() {
        let dir =
            std::env::temp_dir().join(format!("yanklog-image-test-{}", rand::random::<u64>()));
        let db =
            Database::open_at_with_key(dir.clone(), &Database::generate_encryption_key()).unwrap();
        let png = crate::clipboard::test_png();
        let id = db.insert_image(&png).unwrap();
        db.toggle_favorite(id).unwrap();
        let mut original = db.get_entry(id).unwrap().unwrap();
        original.timestamp = "2020-01-01T00:00:00Z".to_string();
        db.restore_entry(&original).unwrap();

        assert_eq!(db.insert_image(&png).unwrap(), id);
        assert_eq!(db.count_entries().unwrap(), 1);
        let saved = db.get_entry(id).unwrap().unwrap();
        assert_eq!(saved.content_type, "image");
        assert!(saved.content.starts_with("image:"));
        assert_ne!(saved.timestamp, original.timestamp);
        assert!(saved.is_favorite);
        assert_eq!(saved.image_data.as_deref(), Some(png.as_slice()));
        assert_eq!(saved.image_dimensions(), Some((2, 1)));
        assert!(db.search_history("image:", None).unwrap().is_empty());
        assert!(db.search_history_page("image:", 10, 0).unwrap().is_empty());
        assert_eq!(db.count_search_history("image:").unwrap(), 0);

        db.delete_entry(id).unwrap();
        let restored = db.restore_entry(&saved).unwrap();
        assert_eq!(db.clear_unpinned_history().unwrap(), 0);
        assert_eq!(
            db.get_entry(restored).unwrap().unwrap().image_data,
            saved.image_data
        );
        original.is_favorite = false;
        db.restore_entry(&original).unwrap();
        assert_eq!(db.clear_older_than_days(1).unwrap(), 1);

        db.insert_image(&png).unwrap();
        let newest = db.insert_entry("new text", "text").unwrap();
        db.prune_old_entries(1).unwrap();
        assert_eq!(db.get_history(None).unwrap()[0].id, newest);
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn database_operations_use_encrypted_file() {
        let dir = std::env::temp_dir().join(format!("yanklog-core-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let db = Database::open_at(dir.clone()).unwrap();
        let id = db.insert_entry("test content", "text").unwrap();
        assert!(id > 0);
        assert_eq!(db.count_entries().unwrap(), 1);
        assert!(dir.join("history.db").exists());
        assert!(dir.join("secret.key").exists());

        let entries = db.search_history("test", None).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].content, "test content");

        db.toggle_favorite(entries[0].id).unwrap();
        assert!(db.get_entry(entries[0].id).unwrap().unwrap().is_favorite);

        db.clear_history().unwrap();
        assert_eq!(db.count_entries().unwrap(), 0);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn clear_unpinned_and_restore_preserve_entry_metadata() {
        let dir =
            std::env::temp_dir().join(format!("yanklog-core-recovery-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let key = "ab".repeat(32);
        let db = Database::open_at_with_key(dir.clone(), &key).unwrap();
        let pinned_id = db.insert_entry("keep me", "text").unwrap();
        db.toggle_favorite(pinned_id).unwrap();
        let deleted_id = db.insert_entry("restore me", "text").unwrap();
        let deleted = db.get_entry(deleted_id).unwrap().unwrap();

        assert_eq!(db.count_unpinned_entries().unwrap(), 1);
        assert_eq!(db.clear_unpinned_history().unwrap(), 1);
        assert_eq!(db.count_unpinned_entries().unwrap(), 0);
        assert_eq!(db.count_entries().unwrap(), 1);
        assert!(db.get_entry(pinned_id).unwrap().unwrap().is_favorite);

        db.restore_entry(&deleted).unwrap();
        let restored = db
            .search_history("restore me", None)
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(restored.timestamp, deleted.timestamp);
        assert_eq!(restored.is_favorite, deleted.is_favorite);
        assert!(!dir.join("secret.key").exists());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn quick_pick_history_keeps_recent_entries_reachable() {
        let dir =
            std::env::temp_dir().join(format!("yanklog-core-pick-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = Database::open_at(dir.clone()).unwrap();
        for index in 0..6 {
            let id = db.insert_entry(&format!("pinned {index}"), "text").unwrap();
            db.toggle_favorite(id).unwrap();
        }
        for index in 0..6 {
            db.insert_entry(&format!("recent {index}"), "text").unwrap();
        }

        let mixed = db.get_quick_pick_history(4, false).unwrap();
        assert_eq!(mixed.len(), 4);
        assert_eq!(mixed.iter().filter(|entry| entry.is_favorite).count(), 2);

        let pinned = db.get_quick_pick_history(4, true).unwrap();
        assert_eq!(pinned.len(), 4);
        assert!(pinned.iter().all(|entry| entry.is_favorite));

        db.clear_unpinned_history().unwrap();
        let only_pins = db.get_quick_pick_history(4, false).unwrap();
        assert_eq!(only_pins.len(), 4);

        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn data_version_reports_changes_from_other_connections() {
        let dir =
            std::env::temp_dir().join(format!("yanklog-core-version-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let main = Database::open_at(dir.clone()).unwrap();
        let other = Database::open_at(dir.clone()).unwrap();

        let before = main.data_version().unwrap();
        main.insert_entry("from this connection", "text").unwrap();
        assert_eq!(main.data_version().unwrap(), before);

        other
            .insert_entry("from another connection", "text")
            .unwrap();
        assert_ne!(main.data_version().unwrap(), before);

        drop(main);
        drop(other);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn search_matches_like_wildcards_literally() {
        let dir =
            std::env::temp_dir().join(format!("yanklog-core-like-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = Database::open_at(dir.clone()).unwrap();
        db.insert_entry("100% done", "text").unwrap();
        db.insert_entry("snake_case", "text").unwrap();
        db.insert_entry("plain words", "text").unwrap();

        assert_eq!(db.search_history("%", None).unwrap().len(), 1);
        assert_eq!(db.count_search_history("_").unwrap(), 1);
        assert_eq!(db.search_history_page("0% d", 10, 0).unwrap().len(), 1);

        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn paged_search_returns_complete_non_overlapping_results() {
        let dir =
            std::env::temp_dir().join(format!("yanklog-core-paging-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = Database::open_at_with_key(dir.clone(), &"cd".repeat(32)).unwrap();

        for index in 0..130 {
            db.insert_entry(&format!("needle item {index:03}"), "text")
                .unwrap();
        }
        for index in 0..7 {
            db.insert_entry(&format!("unrelated item {index:03}"), "text")
                .unwrap();
        }

        assert_eq!(db.count_search_history("needle").unwrap(), 130);
        let first = db.search_history_page("needle", 75, 0).unwrap();
        let second = db.search_history_page("needle", 75, 75).unwrap();
        assert_eq!(first.len(), 75);
        assert_eq!(second.len(), 55);
        let first_ids = first
            .iter()
            .map(|entry| entry.id)
            .collect::<std::collections::HashSet<_>>();
        assert!(second.iter().all(|entry| !first_ids.contains(&entry.id)));

        let _ = std::fs::remove_dir_all(dir);
    }
}
