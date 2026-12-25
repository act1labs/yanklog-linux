use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Linux,
    MacOS,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub platform: Platform,
    pub dev: bool,
}

impl Profile {
    pub fn new(platform: Platform, dev: bool) -> Self {
        Self { platform, dev }
    }

    pub fn platform_name(&self) -> &'static str {
        match self.platform {
            Platform::Linux => "linux",
            Platform::MacOS => "macos",
            Platform::Windows => "windows",
        }
    }

    pub fn display_name(&self) -> &'static str {
        if self.dev {
            "yanklog dev"
        } else {
            "yanklog"
        }
    }

    pub fn app_dir_name(&self) -> &'static str {
        match (self.platform, self.dev) {
            (Platform::Linux, false) => "yanklog",
            (Platform::Linux, true) => "yanklog-dev",
            (Platform::MacOS | Platform::Windows, false) => "YankLog",
            (Platform::MacOS | Platform::Windows, true) => "YankLog Dev",
        }
    }

    pub fn config_path(&self) -> PathBuf {
        self.config_base_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(self.app_dir_name())
            .join("config.toml")
    }

    pub fn data_dir(&self) -> PathBuf {
        data_base_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(self.app_dir_name())
    }

    fn config_base_dir(&self) -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(home) = test_home::current() {
            return Some(home.join("config"));
        }
        match self.platform {
            // Not the roaming folder: the profile list must stay with the histories it
            // names, and those are local.
            Platform::Windows => dirs::data_local_dir(),
            Platform::Linux | Platform::MacOS => dirs::config_dir(),
        }
    }

    pub fn lock_file_name(&self) -> &'static str {
        if self.dev {
            "yanklog-dev.lock"
        } else {
            "yanklog.lock"
        }
    }
}

fn data_base_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(home) = test_home::current() {
        return Some(home.join("data"));
    }
    dirs::data_local_dir()
}

/// Keeps tests away from the real settings and history. Windows has no environment
/// variable that moves its application folders, so the override lives here.
#[cfg(test)]
pub(crate) mod test_home {
    use super::{Platform, Profile};
    use std::cell::RefCell;
    use std::path::PathBuf;

    thread_local! {
        static HOME: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    pub(super) fn current() -> Option<PathBuf> {
        HOME.with(|home| home.borrow().clone())
    }

    /// Points this thread's config and data folders at a fresh temporary home.
    pub(crate) struct TestHome {
        dir: PathBuf,
        pub(crate) profile: Profile,
    }

    impl TestHome {
        pub(crate) fn new(platform: Platform) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("yanklog-profiles-{:016x}", rand::random::<u64>()));
            std::fs::create_dir_all(&dir).unwrap();
            HOME.with(|home| *home.borrow_mut() = Some(dir.clone()));
            let profile = Profile::new(platform, false);
            assert!(profile.data_dir().starts_with(&dir));
            assert!(profile.config_path().starts_with(&dir));
            Self { dir, profile }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            HOME.with(|home| *home.borrow_mut() = None);
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}
