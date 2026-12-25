//! Named histories the user can switch between, such as "Work" and "Personal".
//!
//! Not to be confused with [`Profile`], which describes the platform and dev or
//! release mode. The default profile is the history yanklog always had: its database
//! and recording rules stay where they were, so older versions keep opening it. Only
//! the profiles added to it are listed in `profiles.toml`.

use std::fs;
use std::path::PathBuf;

use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};

use crate::config::{Config, Privacy, Retention};
use crate::profile::Profile;

pub const DEFAULT_HISTORY_PROFILE_ID: &str = "default";
pub const MAX_HISTORY_PROFILE_NAME_CHARS: usize = 40;

#[derive(Debug, thiserror::Error)]
pub enum HistoryProfileError {
    #[error("Enter a profile name.")]
    EmptyName,
    #[error("Profile names can have at most {MAX_HISTORY_PROFILE_NAME_CHARS} characters.")]
    NameTooLong,
    #[error("Another profile already has this name.")]
    DuplicateName,
    #[error("The profile no longer exists.")]
    NotFound,
    #[error("The active profile cannot be deleted.")]
    Active,
    #[error("{0}")]
    Storage(String),
}

impl From<std::io::Error> for HistoryProfileError {
    fn from(error: std::io::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

/// The settings each profile keeps for itself: what is recorded and for how long.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordingRules {
    pub save_images: bool,
    pub max_history_size: usize,
    pub retention: Retention,
    pub privacy: Privacy,
}

impl From<&Config> for RecordingRules {
    fn from(config: &Config) -> Self {
        Self {
            save_images: config.save_images,
            max_history_size: config.max_history_size,
            retention: config.retention.clone(),
            privacy: config.privacy.clone(),
        }
    }
}

impl RecordingRules {
    fn apply_to(self, config: &mut Config) {
        config.save_images = self.save_images;
        config.max_history_size = self.max_history_size;
        config.retention = self.retention;
        config.privacy = self.privacy;
    }
}

/// How a profile is told apart at a glance. The app decides which icons and colors
/// exist, and shows its usual ones for a value it does not know.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileLook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl ProfileLook {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryProfile {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "ProfileLook::is_default")]
    pub look: ProfileLook,
    pub rules: RecordingRules,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryProfiles {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default_name: Option<String>,
    #[serde(default, skip_serializing_if = "ProfileLook::is_default")]
    default_look: ProfileLook,
    #[serde(default, rename = "profile")]
    added: Vec<HistoryProfile>,
}

impl HistoryProfiles {
    fn path(profile: &Profile) -> PathBuf {
        profile.config_path().with_file_name("profiles.toml")
    }

    /// Fails when the list exists but cannot be read, so that a damaged file is never
    /// taken for an empty list and overwritten.
    pub fn load(profile: &Profile) -> Result<Self, HistoryProfileError> {
        let content = match fs::read_to_string(Self::path(profile)) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default())
            }
            Err(error) => return Err(error.into()),
        };
        Self::parse(&content)
    }

    fn parse(content: &str) -> Result<Self, HistoryProfileError> {
        let profiles: Self = toml::from_str(content)
            .map_err(|error| HistoryProfileError::Storage(error.to_string()))?;
        // The id becomes a folder name that deleting a profile removes.
        if let Some(added) = profiles.added.iter().find(|added| !is_valid_id(&added.id)) {
            return Err(HistoryProfileError::Storage(format!(
                "invalid profile id: {:?}",
                added.id
            )));
        }
        Ok(profiles)
    }

    fn save(&self, profile: &Profile) -> Result<(), HistoryProfileError> {
        let path = Self::path(profile);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self)
            .map_err(|error| HistoryProfileError::Storage(error.to_string()))?;
        // Replace the file in one step; losing the list would hide whole histories.
        let temporary = path.with_extension("toml.tmp");
        fs::write(&temporary, content)?;
        fs::rename(temporary, path)?;
        Ok(())
    }

    /// The active profile's id. Falls back to the default if the saved one is gone.
    pub fn active_id(&self) -> &str {
        self.active
            .as_deref()
            .filter(|id| self.find(id).is_some())
            .unwrap_or(DEFAULT_HISTORY_PROFILE_ID)
    }

    /// The name given to the default profile, if the user renamed it.
    pub fn default_name(&self) -> Option<&str> {
        self.default_name.as_deref()
    }

    pub fn default_look(&self) -> &ProfileLook {
        &self.default_look
    }

    /// Every profile except the default one, in the order they were added.
    pub fn added(&self) -> &[HistoryProfile] {
        &self.added
    }

    fn find(&self, id: &str) -> Option<&HistoryProfile> {
        self.added.iter().find(|added| added.id == id)
    }

    pub fn contains(&self, id: &str) -> bool {
        id == DEFAULT_HISTORY_PROFILE_ID || self.find(id).is_some()
    }

    pub fn set_active(profile: &Profile, id: &str) -> Result<(), HistoryProfileError> {
        let mut profiles = Self::load(profile)?;
        if !profiles.contains(id) {
            return Err(HistoryProfileError::NotFound);
        }
        profiles.active = (id != DEFAULT_HISTORY_PROFILE_ID).then(|| id.to_string());
        profiles.save(profile)
    }

    /// Adds a profile that starts with the given recording rules, and returns its id.
    pub fn create(
        profile: &Profile,
        name: &str,
        look: ProfileLook,
        rules: RecordingRules,
    ) -> Result<String, HistoryProfileError> {
        let mut profiles = Self::load(profile)?;
        let name = profiles.checked_name(name, None)?;
        let mut random = [0_u8; 8];
        OsRng.fill_bytes(&mut random);
        let id = hex::encode(random);
        profiles.added.push(HistoryProfile {
            id: id.clone(),
            name,
            look,
            rules,
        });
        profiles.save(profile)?;
        Ok(id)
    }

    /// Changes a profile's look, and its name if one is given.
    pub fn edit(
        profile: &Profile,
        id: &str,
        name: Option<&str>,
        look: ProfileLook,
    ) -> Result<(), HistoryProfileError> {
        let mut profiles = Self::load(profile)?;
        let name = name
            .map(|name| profiles.checked_name(name, Some(id)))
            .transpose()?;
        if id == DEFAULT_HISTORY_PROFILE_ID {
            profiles.default_name = name.or(profiles.default_name);
            profiles.default_look = look;
        } else {
            let added = profiles
                .added
                .iter_mut()
                .find(|added| added.id == id)
                .ok_or(HistoryProfileError::NotFound)?;
            if let Some(name) = name {
                added.name = name;
            }
            added.look = look;
        }
        profiles.save(profile)
    }

    /// Deletes an added profile together with its history.
    pub fn delete(profile: &Profile, id: &str) -> Result<(), HistoryProfileError> {
        let mut profiles = Self::load(profile)?;
        if profiles.active_id() == id {
            return Err(HistoryProfileError::Active);
        }
        // Also covers the default profile, which is never in the list.
        if profiles.find(id).is_none() {
            return Err(HistoryProfileError::NotFound);
        }
        // Remove the history first: if that fails, the profile stays listed.
        match fs::remove_dir_all(Self::data_dir(profile, id)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        profiles.added.retain(|added| added.id != id);
        profiles.save(profile)
    }

    /// The folder holding a profile's database.
    pub fn data_dir(profile: &Profile, id: &str) -> PathBuf {
        let data_dir = profile.data_dir();
        if id == DEFAULT_HISTORY_PROFILE_ID {
            data_dir
        } else {
            data_dir.join("profiles").join(id)
        }
    }

    /// The shared settings combined with the active profile's recording rules.
    pub fn load_config(profile: &Profile) -> Config {
        let mut config = Config::load(profile).unwrap_or_default();
        match Self::load(profile) {
            Ok(profiles) => {
                if let Some(active) = profiles.find(profiles.active_id()) {
                    active.rules.clone().apply_to(&mut config);
                }
            }
            Err(error) => eprintln!("Could not read the profile list: {error}"),
        }
        config
    }

    /// Saves settings from [`Self::load_config`], each to where it belongs: recording
    /// rules to the active profile, everything else to the shared settings.
    pub fn save_config(
        profile: &Profile,
        config: &Config,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut profiles = Self::load(profile)?;
        let active = profiles.active_id().to_string();
        let Some(added) = profiles.added.iter_mut().find(|added| added.id == active) else {
            return config.save_linux_app(profile);
        };
        added.rules = RecordingRules::from(config);

        let mut shared = config.clone();
        RecordingRules::from(&Config::load(profile).unwrap_or_default()).apply_to(&mut shared);
        shared.save_linux_app(profile)?;
        profiles.save(profile)?;
        Ok(())
    }

    fn checked_name(
        &self,
        name: &str,
        renaming: Option<&str>,
    ) -> Result<String, HistoryProfileError> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(HistoryProfileError::EmptyName);
        }
        if name.chars().count() > MAX_HISTORY_PROFILE_NAME_CHARS {
            return Err(HistoryProfileError::NameTooLong);
        }
        let default = (
            DEFAULT_HISTORY_PROFILE_ID,
            self.default_name().unwrap_or("Default"),
        );
        let taken = std::iter::once(default)
            .chain(
                self.added
                    .iter()
                    .map(|added| (added.id.as_str(), added.name.as_str())),
            )
            .any(|(id, other)| Some(id) != renaming && other.to_lowercase() == name.to_lowercase());
        if taken {
            return Err(HistoryProfileError::DuplicateName);
        }
        Ok(name)
    }
}

fn is_valid_id(id: &str) -> bool {
    id.len() == 16 && id.chars().all(|character| character.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Database, Platform};
    use std::sync::{Mutex, MutexGuard};

    /// Points the config and data folders at a fresh temporary home. Tests share the
    /// process environment, so they take turns.
    struct TestHome {
        dir: PathBuf,
        profile: Profile,
        _turn: MutexGuard<'static, ()>,
    }

    impl TestHome {
        fn new() -> Self {
            static TURN: Mutex<()> = Mutex::new(());
            let turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
            let dir = std::env::temp_dir()
                .join(format!("yanklog-profiles-{:016x}", rand::random::<u64>()));
            fs::create_dir_all(&dir).unwrap();
            // macOS derives both folders from HOME, Linux prefers the XDG variables.
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            let profile = Profile::new(Platform::Linux, false);
            assert!(profile.data_dir().starts_with(&dir));
            assert!(profile.config_path().starts_with(&dir));
            Self {
                dir,
                profile,
                _turn: turn,
            }
        }

        fn load(&self) -> HistoryProfiles {
            HistoryProfiles::load(&self.profile).unwrap()
        }

        fn create(&self, name: &str) -> String {
            let config = HistoryProfiles::load_config(&self.profile);
            HistoryProfiles::create(&self.profile, name, Default::default(), (&config).into())
                .unwrap()
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn an_existing_install_becomes_the_default_profile_unchanged() {
        let home = TestHome::new();
        let mut config = Config::default();
        config.max_history_size = 42;
        config.save_linux_app(&home.profile).unwrap();
        let key = Database::generate_encryption_key();
        Database::open_with_key(home.profile.clone(), &key)
            .unwrap()
            .insert_entry("kept", "text")
            .unwrap();
        let settings = fs::read(home.profile.config_path()).unwrap();

        let profiles = home.load();
        assert_eq!(profiles.active_id(), DEFAULT_HISTORY_PROFILE_ID);
        assert!(profiles.added().is_empty());
        assert_eq!(
            HistoryProfiles::load_config(&home.profile).max_history_size,
            42
        );
        let dir = HistoryProfiles::data_dir(&home.profile, profiles.active_id());
        assert_eq!(dir, home.profile.data_dir());
        let history = Database::open_at_with_key(dir, &key).unwrap();
        assert_eq!(history.get_history(None).unwrap()[0].content, "kept");
        assert_eq!(fs::read(home.profile.config_path()).unwrap(), settings);
        assert!(!HistoryProfiles::path(&home.profile).exists());
    }

    #[test]
    fn recording_rules_are_separate_and_other_settings_shared() {
        let home = TestHome::new();
        let mut config = HistoryProfiles::load_config(&home.profile);
        config.max_history_size = 500;
        config.privacy.ignored_patterns = vec!["bank".to_string()];
        HistoryProfiles::save_config(&home.profile, &config).unwrap();

        let work = home.create("Work");
        HistoryProfiles::set_active(&home.profile, &work).unwrap();
        let mut config = HistoryProfiles::load_config(&home.profile);
        // A new profile starts from the rules it was given.
        assert_eq!(config.max_history_size, 500);
        assert_eq!(config.privacy.ignored_patterns, ["bank"]);

        config.max_history_size = 20;
        config.save_images = false;
        config.retention.max_age_days = 7;
        config.privacy.ignored_patterns.clear();
        config.language = "vi".to_string();
        HistoryProfiles::save_config(&home.profile, &config).unwrap();
        let work_config = HistoryProfiles::load_config(&home.profile);
        assert_eq!(work_config.max_history_size, 20);
        assert_eq!(work_config.retention.max_age_days, 7);
        assert!(!work_config.save_images);

        HistoryProfiles::set_active(&home.profile, DEFAULT_HISTORY_PROFILE_ID).unwrap();
        let default_config = HistoryProfiles::load_config(&home.profile);
        assert_eq!(default_config.max_history_size, 500);
        assert_eq!(default_config.retention.max_age_days, 0);
        assert_eq!(default_config.privacy.ignored_patterns, ["bank"]);
        assert!(default_config.save_images);
        assert_eq!(default_config.language, "vi");
    }

    #[test]
    fn deleting_removes_only_that_profile() {
        let home = TestHome::new();
        let key = Database::generate_encryption_key();
        let work = home.create("Work");
        let personal = home.create("Personal");
        for id in [DEFAULT_HISTORY_PROFILE_ID, &work, &personal] {
            let dir = HistoryProfiles::data_dir(&home.profile, id);
            let history = Database::open_at_with_key(dir, &key).unwrap();
            assert_eq!(history.count_entries().unwrap(), 0);
            history.insert_entry(id, "text").unwrap();
        }

        HistoryProfiles::set_active(&home.profile, &work).unwrap();
        assert!(matches!(
            HistoryProfiles::delete(&home.profile, &work),
            Err(HistoryProfileError::Active)
        ));
        assert!(matches!(
            HistoryProfiles::delete(&home.profile, DEFAULT_HISTORY_PROFILE_ID),
            Err(HistoryProfileError::NotFound)
        ));
        HistoryProfiles::delete(&home.profile, &personal).unwrap();

        assert!(!HistoryProfiles::data_dir(&home.profile, &personal).exists());
        let profiles = home.load();
        assert_eq!(profiles.added().len(), 1);
        assert_eq!(profiles.active_id(), work);
        for id in [DEFAULT_HISTORY_PROFILE_ID, &work] {
            let dir = HistoryProfiles::data_dir(&home.profile, id);
            let history = Database::open_at_with_key(dir, &key).unwrap();
            assert_eq!(history.get_history(None).unwrap()[0].content, id);
        }
    }

    #[test]
    fn names_are_tidied_and_must_be_unique() {
        let home = TestHome::new();
        let work = home.create("  Client\n work ");
        assert_eq!(home.load().added()[0].name, "Client work");
        let rename = |id: &str, name: &str| {
            HistoryProfiles::edit(&home.profile, id, Some(name), Default::default())
        };
        assert!(matches!(
            rename(&work, " "),
            Err(HistoryProfileError::EmptyName)
        ));
        assert!(matches!(
            rename(&work, &"x".repeat(MAX_HISTORY_PROFILE_NAME_CHARS + 1)),
            Err(HistoryProfileError::NameTooLong)
        ));
        assert!(matches!(
            rename(&work, "default"),
            Err(HistoryProfileError::DuplicateName)
        ));
        assert!(matches!(
            rename(DEFAULT_HISTORY_PROFILE_ID, "CLIENT WORK"),
            Err(HistoryProfileError::DuplicateName)
        ));
        rename(&work, "client work").unwrap();
        rename(DEFAULT_HISTORY_PROFILE_ID, "Home").unwrap();
        assert_eq!(home.load().default_name(), Some("Home"));
        rename(&work, "Default").unwrap();
    }

    #[test]
    fn looks_are_kept_and_optional() {
        let home = TestHome::new();
        let look = |icon: &str, color: &str| ProfileLook {
            icon: Some(icon.to_string()),
            color: Some(color.to_string()),
        };
        let work = home.create("Work");
        // Lists saved before profiles had looks have no trace of them.
        let saved = fs::read_to_string(HistoryProfiles::path(&home.profile)).unwrap();
        assert!(!saved.contains("look"));
        assert_eq!(home.load().added()[0].look, ProfileLook::default());

        let edit = |id: &str, look| HistoryProfiles::edit(&home.profile, id, None, look).unwrap();
        edit(&work, look("terminal", "blue"));
        edit(DEFAULT_HISTORY_PROFILE_ID, look("home", "green"));
        HistoryProfiles::set_active(&home.profile, &work).unwrap();
        let config = HistoryProfiles::load_config(&home.profile);
        HistoryProfiles::save_config(&home.profile, &config).unwrap();

        let profiles = home.load();
        assert_eq!(profiles.added()[0].look, look("terminal", "blue"));
        assert_eq!(profiles.added()[0].name, "Work");
        assert_eq!(profiles.default_look(), &look("home", "green"));
        assert_eq!(profiles.default_name(), None);
        assert_eq!(profiles.active_id(), work);
    }

    #[test]
    fn a_damaged_list_is_never_overwritten() {
        let home = TestHome::new();
        let path = HistoryProfiles::path(&home.profile);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for damaged in [
            "not toml [",
            "[[profile]]\nid = \"../../escape\"\nname = \"x\"\n[profile.rules]\nsave_images = true\nmax_history_size = 1\nretention = {}\nprivacy = {}\n",
        ] {
            fs::write(&path, damaged).unwrap();
            assert!(HistoryProfiles::load(&home.profile).is_err());
            let config = HistoryProfiles::load_config(&home.profile);
            assert!(HistoryProfiles::save_config(&home.profile, &config).is_err());
            assert!(HistoryProfiles::create(
                &home.profile,
                "Work",
                Default::default(),
                (&config).into()
            )
            .is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), damaged);
        }
    }

    #[test]
    fn a_missing_active_profile_falls_back_to_the_default() {
        let profiles = HistoryProfiles::parse("active = \"0123456789abcdef\"").unwrap();
        assert_eq!(profiles.active_id(), DEFAULT_HISTORY_PROFILE_ID);
    }
}
