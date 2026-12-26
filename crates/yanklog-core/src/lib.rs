pub mod backup;
mod clipboard;
mod config;
mod database;
mod history_profile;
mod profile;
mod updater;

use std::sync::{Arc, Mutex, MutexGuard};

pub use clipboard::{
    copy_to_clipboard, system_clipboard_available, ClipboardContent, ClipboardMonitor,
    MAX_IMAGE_BYTES,
};
pub use config::{
    format_timestamp, Config, Keybindings, Privacy, Retention, ThemePreference,
    MAX_QUICK_PICK_ITEMS,
};
pub use database::{ClipboardEntry, Database};
pub use history_profile::{
    HistoryProfile, HistoryProfileError, HistoryProfiles, ProfileLook, RecordingRules,
    DEFAULT_HISTORY_PROFILE_ID, MAX_HISTORY_PROFILE_NAME_CHARS,
};
pub use profile::{Platform, Profile};
pub use updater::{
    check_for_update, install_update as install_profile_update,
    release_notes as profile_release_notes,
};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum YanklogError {
    #[error("{message}")]
    Message { message: String },
}

impl From<rusqlite::Error> for YanklogError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Message {
            message: value.to_string(),
        }
    }
}

impl From<Box<dyn std::error::Error>> for YanklogError {
    fn from(value: Box<dyn std::error::Error>) -> Self {
        Self::Message {
            message: value.to_string(),
        }
    }
}

/// An app's own code failed in a way it does not declare.
impl From<uniffi::UnexpectedUniFFICallbackError> for YanklogError {
    fn from(value: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Message {
            message: value.reason,
        }
    }
}

impl From<HistoryProfileError> for YanklogError {
    fn from(value: HistoryProfileError) -> Self {
        Self::Message {
            message: value.to_string(),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ClipboardEntryRecord {
    pub id: i64,
    pub content: String,
    pub content_type: String,
    pub timestamp: String,
    pub relative_timestamp: String,
    pub is_favorite: bool,
    #[uniffi(default = None)]
    pub image_data: Option<Vec<u8>>,
    #[uniffi(default = None)]
    pub image_thumb: Option<Vec<u8>>,
    #[uniffi(default = None)]
    pub image_width: Option<u32>,
    #[uniffi(default = None)]
    pub image_height: Option<u32>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ClipboardPageRecord {
    pub entries: Vec<ClipboardEntryRecord>,
    pub total: u64,
}

impl From<ClipboardEntry> for ClipboardEntryRecord {
    fn from(entry: ClipboardEntry) -> Self {
        Self {
            relative_timestamp: format_timestamp(&entry.timestamp),
            id: entry.id,
            content: entry.content,
            content_type: entry.content_type,
            timestamp: entry.timestamp,
            is_favorite: entry.is_favorite,
            image_data: entry.image_data.map(|png| png.to_vec()),
            image_thumb: entry.image_thumb.map(|png| png.to_vec()),
            image_width: entry.image_width,
            image_height: entry.image_height,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ConfigRecord {
    pub max_history_size: u64,
    pub max_preview_length: u64,
    pub poll_interval_ms: u64,
    pub quick_pick_shortcut: String,
    pub quick_pick_items: u64,
    pub quick_pick_opacity: f64,
    pub retention_days: u32,
    pub ignore_secret_like: bool,
    pub ignore_one_time_codes: bool,
    pub min_text_length: u64,
    pub max_text_length: u64,
    pub ignored_patterns: Vec<String>,
    pub theme: String,
    pub launch_at_startup: bool,
    /// `None` leaves the saved value as it is.
    #[uniffi(default = None)]
    pub save_images: Option<bool>,
    /// `None` leaves the saved value as it is.
    #[uniffi(default = None)]
    pub language: Option<String>,
}

/// A history the user can switch to. See [`HistoryProfiles`].
#[derive(Debug, Clone, uniffi::Record)]
pub struct HistoryProfileRecord {
    pub id: String,
    /// `None` for the default profile until the user renames it.
    pub name: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub is_active: bool,
}

impl From<Config> for ConfigRecord {
    fn from(config: Config) -> Self {
        Self {
            max_history_size: config.max_history_size as u64,
            max_preview_length: config.max_preview_length as u64,
            poll_interval_ms: config.poll_interval_ms,
            quick_pick_shortcut: config.keybindings.quick_pick,
            quick_pick_items: config.keybindings.quick_pick_items as u64,
            quick_pick_opacity: config.keybindings.quick_pick_opacity,
            retention_days: config.retention.max_age_days,
            ignore_secret_like: config.privacy.ignore_secret_like,
            ignore_one_time_codes: config.privacy.ignore_one_time_codes,
            min_text_length: config.privacy.min_text_length as u64,
            max_text_length: config.privacy.max_text_length as u64,
            ignored_patterns: config.privacy.ignored_patterns,
            theme: config.theme.as_str().to_string(),
            launch_at_startup: config.launch_at_startup,
            save_images: Some(config.save_images),
            language: Some(config.language),
        }
    }
}

impl ConfigRecord {
    fn into_config(self, profile: &Profile) -> Config {
        let mut config = HistoryProfiles::load_config(profile);
        config.max_history_size = self.max_history_size as usize;
        config.max_preview_length = self.max_preview_length as usize;
        config.poll_interval_ms = self.poll_interval_ms;
        config.keybindings.quick_pick = self.quick_pick_shortcut;
        config.keybindings.quick_pick_items = self.quick_pick_items as usize;
        config.keybindings.quick_pick_opacity = self.quick_pick_opacity;
        config.retention.max_age_days = self.retention_days;
        config.privacy.ignore_secret_like = self.ignore_secret_like;
        config.privacy.ignore_one_time_codes = self.ignore_one_time_codes;
        config.privacy.min_text_length = self.min_text_length as usize;
        config.privacy.max_text_length = self.max_text_length as usize;
        config.privacy.ignored_patterns = self.ignored_patterns;
        config.theme = ThemePreference::from(self.theme.as_str());
        config.launch_at_startup = self.launch_at_startup;
        if let Some(save_images) = self.save_images {
            config.save_images = save_images;
        }
        if let Some(language) = self.language {
            config.language = language;
        }
        config
    }
}

/// Supplies the encryption key of each history profile, so an app can keep one key per
/// profile in the system's secure storage.
#[uniffi::export(with_foreign)]
pub trait DatabaseKeys: Send + Sync {
    /// The profile's key, created and saved first if it has none yet. The store is locked
    /// during this call, so do not call back into it.
    fn key_for_profile(&self, profile_id: String) -> Result<String, YanklogError>;
}

enum KeySource {
    /// Each history keeps its key in a file next to it.
    File,
    /// Every history uses the same key.
    Shared(String),
    PerProfile(Arc<dyn DatabaseKeys>),
}

#[derive(uniffi::Object)]
pub struct YanklogStore {
    profile: Profile,
    keys: KeySource,
    // Lock this before reading the settings: switching profiles replaces both.
    database: Mutex<Database>,
    monitor: ClipboardMonitor,
    startup_problem: Option<String>,
}

impl YanklogStore {
    /// Opens the active history profile. If only that one fails, opens the default
    /// profile and keeps the reason in `startup_problem`.
    fn open(profile: Profile, keys: KeySource) -> Result<Arc<Self>, YanklogError> {
        let open = |id: &str| open_history(&profile, id, &keys);
        let (database, startup_problem) = match HistoryProfiles::load(&profile) {
            Err(error) => (open(DEFAULT_HISTORY_PROFILE_ID)?, Some(error.to_string())),
            Ok(profiles) => match (open(profiles.active_id()), profiles.active_id()) {
                (Ok(database), _) => (database, None),
                (Err(error), DEFAULT_HISTORY_PROFILE_ID) => return Err(error),
                (Err(error), _) => {
                    let database = open(DEFAULT_HISTORY_PROFILE_ID)?;
                    HistoryProfiles::set_active(&profile, DEFAULT_HISTORY_PROFILE_ID)?;
                    (database, Some(error.to_string()))
                }
            },
        };
        let config = HistoryProfiles::load_config(&profile);
        Ok(Arc::new(Self {
            profile,
            keys,
            database: Mutex::new(database),
            monitor: ClipboardMonitor::new(config.poll_interval_ms),
            startup_problem,
        }))
    }

    fn database(&self) -> Result<MutexGuard<'_, Database>, YanklogError> {
        self.database.lock().map_err(|_| YanklogError::Message {
            message: "Database lock was poisoned.".to_string(),
        })
    }

    /// Stores a copy unless the settings reject it, then applies the history limits.
    fn capture(&self, content: ClipboardContent) -> Result<bool, YanklogError> {
        let database = self.database()?;
        let config = HistoryProfiles::load_config(&self.profile);
        match content {
            ClipboardContent::Text(text) if !config.should_ignore_clipboard(&text) => {
                database.insert_entry(&text, "text")?
            }
            ClipboardContent::Image(png) if config.save_images && png.len() <= MAX_IMAGE_BYTES => {
                database.insert_image(&png)?
            }
            _ => return Ok(false),
        };
        if config.max_history_size > 0 {
            database.prune_old_entries(config.max_history_size)?;
        }
        database.clear_older_than_days(config.retention.max_age_days)?;
        Ok(true)
    }
}

fn open_history(profile: &Profile, id: &str, keys: &KeySource) -> Result<Database, YanklogError> {
    let data_dir = HistoryProfiles::data_dir(profile, id);
    Ok(match keys {
        KeySource::File => Database::open_at(data_dir)?,
        KeySource::Shared(key) => Database::open_at_with_key(data_dir, key)?,
        KeySource::PerProfile(keys) => {
            let key = keys.key_for_profile(id.to_string())?;
            check_key(&key)?;
            Database::open_at_with_key(data_dir, &key)?
        }
    })
}

fn check_key(key: &str) -> Result<(), YanklogError> {
    if Database::is_valid_encryption_key(key) {
        return Ok(());
    }
    Err(YanklogError::Message {
        message: "The database encryption key is invalid.".to_string(),
    })
}

#[uniffi::export]
impl YanklogStore {
    #[uniffi::constructor]
    pub fn new(platform: String, dev: bool) -> Result<Arc<Self>, YanklogError> {
        Self::open(profile_from_parts(&platform, dev)?, KeySource::File)
    }

    #[uniffi::constructor]
    pub fn new_with_database_key(
        platform: String,
        dev: bool,
        database_key: String,
    ) -> Result<Arc<Self>, YanklogError> {
        check_key(&database_key)?;
        let profile = profile_from_parts(&platform, dev)?;
        Self::open(profile, KeySource::Shared(database_key))
    }

    /// Opens each history profile with its own key. After deleting a profile, the app
    /// should delete its key too.
    #[uniffi::constructor]
    pub fn new_with_profile_keys(
        platform: String,
        dev: bool,
        keys: Arc<dyn DatabaseKeys>,
    ) -> Result<Arc<Self>, YanklogError> {
        let profile = profile_from_parts(&platform, dev)?;
        Self::open(profile, KeySource::PerProfile(keys))
    }

    /// Why the active history profile could not be opened at startup, if the default
    /// one was opened instead.
    pub fn startup_problem(&self) -> Option<String> {
        self.startup_problem.clone()
    }

    /// Every history profile, the default one first.
    pub fn list_history_profiles(&self) -> Result<Vec<HistoryProfileRecord>, YanklogError> {
        let profiles = HistoryProfiles::load(&self.profile)?;
        let record = |id: &str, name: Option<&str>, look: &ProfileLook| HistoryProfileRecord {
            id: id.to_string(),
            name: name.map(str::to_string),
            icon: look.icon.clone(),
            color: look.color.clone(),
            is_active: id == profiles.active_id(),
        };
        let default = record(
            DEFAULT_HISTORY_PROFILE_ID,
            profiles.default_name(),
            profiles.default_look(),
        );
        let added = profiles
            .added()
            .iter()
            .map(|added| record(&added.id, Some(&added.name), &added.look));
        Ok(std::iter::once(default).chain(added).collect())
    }

    /// Adds a profile that starts with the current recording rules, and returns its id.
    pub fn create_history_profile(
        &self,
        name: String,
        icon: Option<String>,
        color: Option<String>,
    ) -> Result<String, YanklogError> {
        let _database = self.database()?;
        let rules = RecordingRules::from(&HistoryProfiles::load_config(&self.profile));
        let look = ProfileLook { icon, color };
        Ok(HistoryProfiles::create(&self.profile, &name, look, rules)?)
    }

    /// Changes a profile's look, and its name if one is given.
    pub fn edit_history_profile(
        &self,
        id: String,
        name: Option<String>,
        icon: Option<String>,
        color: Option<String>,
    ) -> Result<(), YanklogError> {
        let _database = self.database()?;
        let look = ProfileLook { icon, color };
        Ok(HistoryProfiles::edit(
            &self.profile,
            &id,
            name.as_deref(),
            look,
        )?)
    }

    /// Deletes an added profile together with its history. The active one is refused.
    pub fn delete_history_profile(&self, id: String) -> Result<(), YanklogError> {
        let _database = self.database()?;
        Ok(HistoryProfiles::delete(&self.profile, &id)?)
    }

    /// Switches to another history. Reload the settings afterwards, since each profile
    /// has its own recording rules.
    pub fn switch_history_profile(&self, id: String) -> Result<(), YanklogError> {
        let mut database = self.database()?;
        if !HistoryProfiles::load(&self.profile)?.contains(&id) {
            return Err(HistoryProfileError::NotFound.into());
        }
        let next = open_history(&self.profile, &id, &self.keys)?;
        HistoryProfiles::set_active(&self.profile, &id)?;
        *database = next;
        Ok(())
    }

    /// Reads the clipboard and stores a new copy, text or image, if the settings allow
    /// it. Returns whether something was stored.
    pub fn capture_clipboard(&self) -> Result<bool, YanklogError> {
        let save_images = HistoryProfiles::load_config(&self.profile).save_images;
        match self.monitor.poll(save_images) {
            Some(content) => self.capture(content),
            None => Ok(false),
        }
    }

    /// Notes the current clipboard content without storing it, so that a copy made
    /// while monitoring is paused is not picked up later.
    pub fn skip_clipboard(&self) {
        let save_images = HistoryProfiles::load_config(&self.profile).save_images;
        self.monitor.mark_current_as_seen(save_images);
    }

    /// Stores a copied PNG unless images are turned off or it is too large.
    pub fn capture_image(&self, png: Vec<u8>) -> Result<bool, YanklogError> {
        self.capture(ClipboardContent::Image(png))
    }

    /// Puts a stored image back on the clipboard.
    pub fn copy_image(&self, id: i64) -> Result<(), YanklogError> {
        let png = self
            .database()?
            .get_entry(id)?
            .and_then(|entry| entry.image_data)
            .ok_or_else(|| YanklogError::Message {
                message: "The image is no longer in the history.".to_string(),
            })?;
        if !self.monitor.copy_png(&png) {
            return Err(YanklogError::Message {
                message: "Could not copy the image.".to_string(),
            });
        }
        // The clipboard may hand the pixels back slightly changed.
        self.monitor.mark_current_as_seen(true);
        Ok(())
    }

    /// History for the quick picker, where pins never hide every recent entry.
    pub fn quick_pick_entries(
        &self,
        limit: u64,
        pinned_only: bool,
    ) -> Result<Vec<ClipboardEntryRecord>, YanklogError> {
        let entries = self
            .database()?
            .get_quick_pick_history(limit as usize, pinned_only)?;
        Ok(entries
            .into_iter()
            .map(ClipboardEntryRecord::from)
            .collect())
    }

    pub fn list_entries(
        &self,
        limit: Option<u64>,
    ) -> Result<Vec<ClipboardEntryRecord>, YanklogError> {
        let limit = limit.map(|value| value as usize);
        let entries = self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .get_history(limit)?;
        Ok(entries
            .into_iter()
            .map(ClipboardEntryRecord::from)
            .collect())
    }

    pub fn search_entries(
        &self,
        query: String,
        limit: Option<u64>,
    ) -> Result<Vec<ClipboardEntryRecord>, YanklogError> {
        let limit = limit.map(|value| value as usize);
        let entries = self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .search_history(&query, limit)?;
        Ok(entries
            .into_iter()
            .map(ClipboardEntryRecord::from)
            .collect())
    }

    pub fn query_entries(
        &self,
        query: String,
        limit: u64,
        offset: u64,
    ) -> Result<ClipboardPageRecord, YanklogError> {
        let database = self.database.lock().map_err(|_| YanklogError::Message {
            message: "Database lock was poisoned.".to_string(),
        })?;
        let trimmed = query.trim();
        let entries = if trimmed.is_empty() {
            database.get_history_page(limit.max(1) as usize, offset as usize)?
        } else {
            database.search_history_page(trimmed, limit.max(1) as usize, offset as usize)?
        };
        let total = if trimmed.is_empty() {
            database.count_entries()?
        } else {
            database.count_search_history(trimmed)?
        };
        Ok(ClipboardPageRecord {
            entries: entries
                .into_iter()
                .map(ClipboardEntryRecord::from)
                .collect(),
            total: total as u64,
        })
    }

    pub fn get_entry(&self, id: i64) -> Result<Option<ClipboardEntryRecord>, YanklogError> {
        Ok(self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .get_entry(id)?
            .map(ClipboardEntryRecord::from))
    }

    pub fn insert_entry(&self, content: String, content_type: String) -> Result<i64, YanklogError> {
        Ok(self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .insert_entry(&content, &content_type)?)
    }

    /// Stores copied text unless the privacy rules reject it, then applies the
    /// history limit and retention settings. Returns whether the text was stored.
    pub fn capture_text(&self, content: String) -> Result<bool, YanklogError> {
        self.capture(ClipboardContent::Text(content))
    }

    pub fn delete_entry(&self, id: i64) -> Result<(), YanklogError> {
        self.database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .delete_entry(id)?;
        Ok(())
    }

    pub fn restore_entry(&self, entry: ClipboardEntryRecord) -> Result<i64, YanklogError> {
        let entry = ClipboardEntry {
            image_data: entry.image_data.map(Arc::from),
            image_thumb: entry.image_thumb.map(Arc::from),
            image_width: entry.image_width,
            image_height: entry.image_height,
            id: entry.id,
            content: entry.content,
            content_type: entry.content_type,
            timestamp: entry.timestamp,
            is_favorite: entry.is_favorite,
        };
        Ok(self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .restore_entry(&entry)?)
    }

    pub fn clear_history(&self) -> Result<(), YanklogError> {
        self.database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .clear_history()?;
        Ok(())
    }

    pub fn clear_unpinned_history(&self) -> Result<u64, YanklogError> {
        Ok(self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .clear_unpinned_history()? as u64)
    }

    pub fn export_encrypted_backup(
        &self,
        path: String,
        password: String,
    ) -> Result<u64, YanklogError> {
        let entries = self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .get_history_for_backup()?;
        let count = entries.len() as u64;
        backup::write_encrypted(std::path::Path::new(&path), &password, entries, None)
            .map_err(|message| YanklogError::Message { message })?;
        Ok(count)
    }

    pub fn export_encrypted_backup_options(
        &self,
        path: String,
        password: String,
        scope: String,
        selected_ids: Vec<i64>,
        include_settings: bool,
    ) -> Result<u64, YanklogError> {
        let mut entries = self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .get_history_for_backup()?;
        match scope.as_str() {
            "all" => {}
            "pinned" => entries.retain(|entry| entry.is_favorite),
            "selected" => {
                let selected: std::collections::HashSet<i64> = selected_ids.into_iter().collect();
                entries.retain(|entry| selected.contains(&entry.id));
            }
            _ => {
                return Err(YanklogError::Message {
                    message: "Unsupported backup scope.".to_string(),
                })
            }
        }
        if entries.is_empty() {
            return Err(YanklogError::Message {
                message: "There are no clipboard items in the selected backup scope.".to_string(),
            });
        }
        let count = entries.len() as u64;
        let config = include_settings.then(|| HistoryProfiles::load_config(&self.profile));
        backup::write_encrypted(std::path::Path::new(&path), &password, entries, config)
            .map_err(|message| YanklogError::Message { message })?;
        Ok(count)
    }

    pub fn import_encrypted_backup(
        &self,
        path: String,
        password: String,
    ) -> Result<u64, YanklogError> {
        let backup = backup::read_encrypted(std::path::Path::new(&path), &password)
            .map_err(|message| YanklogError::Message { message })?;
        let count = backup.entries.len() as u64;
        let database = self.database.lock().map_err(|_| YanklogError::Message {
            message: "Database lock was poisoned.".to_string(),
        })?;
        for entry in backup.entries {
            database.restore_entry(&entry)?;
        }
        Ok(count)
    }

    pub fn import_encrypted_backup_options(
        &self,
        path: String,
        password: String,
        include_settings: bool,
    ) -> Result<u64, YanklogError> {
        let backup = backup::read_encrypted(std::path::Path::new(&path), &password)
            .map_err(|message| YanklogError::Message { message })?;
        let count = backup.entries.len() as u64;
        {
            let database = self.database.lock().map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?;
            for entry in backup.entries {
                database.restore_entry(&entry)?;
            }
        }
        if include_settings {
            if let Some(config) = backup.config {
                HistoryProfiles::save_config(&self.profile, &config)?;
            }
        }
        Ok(count)
    }

    pub fn toggle_favorite(&self, id: i64) -> Result<(), YanklogError> {
        self.database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .toggle_favorite(id)?;
        Ok(())
    }

    pub fn copy_text(&self, content: String) -> Result<(), YanklogError> {
        copy_to_clipboard(&content).map_err(|err| YanklogError::Message {
            message: err.to_string(),
        })?;
        self.monitor.update_last_content(&content);
        Ok(())
    }

    pub fn check_clipboard_once(&self) -> Result<Option<String>, YanklogError> {
        Ok(self.monitor.check_for_changes())
    }

    pub fn load_config(&self) -> ConfigRecord {
        HistoryProfiles::load_config(&self.profile).into()
    }

    pub fn save_config(&self, config: ConfigRecord) -> Result<(), YanklogError> {
        let _database = self.database()?;
        HistoryProfiles::save_config(&self.profile, &config.into_config(&self.profile))?;
        Ok(())
    }

    pub fn count_entries(&self) -> Result<u64, YanklogError> {
        Ok(self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .count_entries()? as u64)
    }

    pub fn count_unpinned_entries(&self) -> Result<u64, YanklogError> {
        Ok(self
            .database
            .lock()
            .map_err(|_| YanklogError::Message {
                message: "Database lock was poisoned.".to_string(),
            })?
            .count_unpinned_entries()? as u64)
    }

    pub fn data_dir(&self) -> String {
        self.profile.data_dir().to_string_lossy().to_string()
    }

    pub fn config_path(&self) -> String {
        self.profile.config_path().to_string_lossy().to_string()
    }
}

#[uniffi::export]
pub fn check_update(
    platform: String,
    current_version: String,
) -> Result<Option<String>, YanklogError> {
    let profile = profile_from_parts(&platform, false)?;
    updater::check_for_update(&profile, &current_version)
        .map_err(|message| YanklogError::Message { message })
}

#[uniffi::export]
pub fn install_update(
    platform: String,
    version: String,
    installer_script: String,
) -> Result<String, YanklogError> {
    let profile = profile_from_parts(&platform, false)?;
    updater::install_update(&profile, &version, &installer_script)
        .map_err(|message| YanklogError::Message { message })
}

#[uniffi::export]
pub fn update_release_notes(
    platform: String,
    version: String,
) -> Result<Option<String>, YanklogError> {
    let profile = profile_from_parts(&platform, false)?;
    updater::release_notes(&profile, &version).map_err(|message| YanklogError::Message { message })
}

fn profile_from_parts(platform: &str, dev: bool) -> Result<Profile, YanklogError> {
    let platform = match platform {
        "linux" => Platform::Linux,
        "macos" => Platform::MacOS,
        "windows" => Platform::Windows,
        other => {
            return Err(YanklogError::Message {
                message: format!("Unsupported platform: {other}"),
            })
        }
    };
    Ok(Profile::new(platform, dev))
}

uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::test_home::TestHome;

    fn open(platform: &str) -> Arc<YanklogStore> {
        YanklogStore::new_with_database_key(platform.to_string(), false, "ab".repeat(32)).unwrap()
    }

    fn contents(store: &YanklogStore) -> Vec<String> {
        let entries = store.list_entries(None).unwrap();
        entries.into_iter().map(|entry| entry.content).collect()
    }

    #[test]
    fn windows_store_keeps_the_shortcut_and_unsent_settings() {
        let _home = TestHome::new(Platform::Windows);
        let store = open("windows");
        let mut config = store.load_config();
        config.quick_pick_shortcut = "Ctrl+Alt+Y".to_string();
        config.save_images = Some(false);
        config.language = Some("de".to_string());
        store.save_config(config.clone()).unwrap();

        // A frontend that does not know the newer settings must not reset them.
        config.save_images = None;
        config.language = None;
        store.save_config(config).unwrap();

        let saved = open("windows").load_config();
        assert_eq!(saved.quick_pick_shortcut, "Ctrl+Alt+Y");
        assert_eq!(saved.save_images, Some(false));
        assert_eq!(saved.language.as_deref(), Some("de"));
    }

    #[test]
    fn store_switches_between_separate_histories() {
        let _home = TestHome::new(Platform::Windows);
        let store = open("windows");
        store.capture_text("personal".to_string()).unwrap();
        let work = store
            .create_history_profile("Work".to_string(), Some("terminal".to_string()), None)
            .unwrap();

        store.switch_history_profile(work.clone()).unwrap();
        assert!(contents(&store).is_empty());
        store.capture_text("meeting".to_string()).unwrap();
        let mut config = store.load_config();
        config.max_text_length = 3;
        store.save_config(config).unwrap();
        assert!(!store.capture_text("too long".to_string()).unwrap());

        let reopened = open("windows");
        assert_eq!(contents(&reopened), ["meeting"]);
        assert_eq!(reopened.startup_problem(), None);
        assert!(reopened.delete_history_profile(work.clone()).is_err());

        reopened
            .switch_history_profile(DEFAULT_HISTORY_PROFILE_ID.to_string())
            .unwrap();
        assert_eq!(contents(&reopened), ["personal"]);
        assert_eq!(reopened.load_config().max_text_length, 0);
        let profiles = reopened.list_history_profiles().unwrap();
        assert_eq!(profiles[1].icon.as_deref(), Some("terminal"));
        assert!(profiles[0].is_active && !profiles[1].is_active);

        drop(store);
        reopened.delete_history_profile(work.clone()).unwrap();
        assert!(reopened.switch_history_profile(work).is_err());
        assert_eq!(contents(&reopened), ["personal"]);
    }

    #[derive(Default)]
    struct TestKeys(Mutex<std::collections::HashMap<String, String>>);

    impl DatabaseKeys for TestKeys {
        fn key_for_profile(&self, profile_id: String) -> Result<String, YanklogError> {
            let mut keys = self.0.lock().unwrap();
            let key = keys
                .entry(profile_id)
                .or_insert_with(Database::generate_encryption_key);
            if key == "locked" {
                return Err(YanklogError::Message {
                    message: "Keychain locked".to_string(),
                });
            }
            Ok(key.clone())
        }
    }

    #[test]
    fn each_profile_opens_with_its_own_key() {
        let home = TestHome::new(Platform::MacOS);
        let keys = Arc::new(TestKeys::default());
        let open = || {
            YanklogStore::new_with_profile_keys("macos".to_string(), false, keys.clone()).unwrap()
        };
        let store = open();
        store.capture_text("personal".to_string()).unwrap();
        let work = store
            .create_history_profile("Work".to_string(), None, None)
            .unwrap();
        store.switch_history_profile(work.clone()).unwrap();
        store.capture_text("meeting".to_string()).unwrap();
        drop(store);
        assert_eq!(contents(&open()), ["meeting"]);

        let saved = keys.0.lock().unwrap().clone();
        let work_dir = HistoryProfiles::data_dir(&home.profile, &work);
        assert_ne!(saved[&work], saved[DEFAULT_HISTORY_PROFILE_ID]);
        assert!(
            Database::open_at_with_key(work_dir.clone(), &saved[DEFAULT_HISTORY_PROFILE_ID])
                .is_err()
        );
        assert!(Database::open_at_with_key(work_dir, &saved[&work]).is_ok());

        // Without its key a profile stays closed, and the current one stays in use.
        let set_key = |key: &str| keys.0.lock().unwrap().insert(work.clone(), key.to_string());
        set_key("locked");
        let store = open();
        assert!(store.startup_problem().unwrap().contains("Keychain locked"));
        assert_eq!(contents(&store), ["personal"]);
        set_key("not a key");
        assert!(store.switch_history_profile(work.clone()).is_err());
        assert_eq!(contents(&store), ["personal"]);
        set_key(&saved[&work]);
        store.switch_history_profile(work.clone()).unwrap();
        assert_eq!(contents(&store), ["meeting"]);
    }

    #[test]
    fn an_unreadable_profile_opens_the_default_history() {
        let home = TestHome::new(Platform::Windows);
        let store = open("windows");
        store.capture_text("personal".to_string()).unwrap();
        let work = store
            .create_history_profile("Work".to_string(), None, None)
            .unwrap();
        store.switch_history_profile(work.clone()).unwrap();
        drop(store);
        let database = HistoryProfiles::data_dir(&home.profile, &work).join("history.db");
        std::fs::write(database, vec![7_u8; 8192]).unwrap();

        let store = open("windows");
        assert!(store.startup_problem().is_some());
        assert_eq!(contents(&store), ["personal"]);
        assert!(store.list_history_profiles().unwrap()[0].is_active);
    }

    #[test]
    fn images_are_stored_only_when_enabled() {
        let _home = TestHome::new(Platform::Windows);
        let store = open("windows");
        let png = clipboard::test_png();
        assert!(store.capture_image(png.clone()).unwrap());
        let entry = &store.quick_pick_entries(5, false).unwrap()[0];
        assert_eq!((entry.image_width, entry.image_height), (Some(2), Some(1)));
        let full = store.get_entry(entry.id).unwrap().unwrap();
        assert_eq!(full.image_data, Some(png.clone()));

        let mut config = store.load_config();
        config.save_images = Some(false);
        store.save_config(config).unwrap();
        assert!(!store.capture_image(png).unwrap());
    }
}
