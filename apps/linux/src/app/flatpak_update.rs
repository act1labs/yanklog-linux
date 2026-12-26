//! Tells the user when a newer Flatpak of yanklog is out, or already installed.
//!
//! Flatpak's own portal looks for updates, every 30 minutes, so the app needs no network
//! access. It reports commits rather than version numbers.

use std::sync::Mutex;

use adw::prelude::*;
use ashpd::flatpak::Flatpak;
use futures_util::StreamExt;
use gtk::{gio, glib};

use super::{show_update_status_window, SANDBOXED_APP_ID};
use crate::i18n::{tr, trf};

const NOTIFICATION_ID: &str = "update";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FlatpakUpdate {
    /// The remote has a version that is not installed yet.
    Available,
    /// A newer version is installed, but this process still runs the old one.
    Installed,
}

static PENDING: Mutex<Option<FlatpakUpdate>> = Mutex::new(None);

impl FlatpakUpdate {
    fn from_commits(running: &str, local: &str, remote: &str) -> Option<Self> {
        if remote != local {
            Some(Self::Available)
        } else if local != running {
            Some(Self::Installed)
        } else {
            None
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Available => tr("Update available"),
            Self::Installed => tr("Update installed"),
        }
    }

    fn instructions(self) -> String {
        match self {
            Self::Available => trf(
                "Install the new version from your software center, or run this command:\n\n{command}",
                &[(
                    "command",
                    &format!("flatpak update {SANDBOXED_APP_ID}"),
                )],
            ),
            Self::Installed => tr("Quit and reopen yanklog to use the new version.").to_string(),
        }
    }
}

/// What the update window says in the Flatpak.
pub(super) fn status_text() -> String {
    match PENDING.lock().ok().and_then(|pending| *pending) {
        Some(update) => update.instructions(),
        None => tr("Updates are managed by Flatpak.").to_string(),
    }
}

/// Shows a notification for each update Flatpak reports, and passes it to `on_change`.
pub(super) fn watch(app: &adw::Application, on_change: impl Fn(Option<FlatpakUpdate>) + 'static) {
    let show_update = gio::SimpleAction::new("show-update", None);
    show_update.connect_activate({
        let app = app.clone();
        move |_, _| show_update_status_window(&app)
    });
    app.add_action(&show_update);

    // The last run may have left one asking for the restart that just happened.
    app.withdraw_notification(NOTIFICATION_ID);

    let app = app.clone();
    glib::spawn_future_local(async move {
        if let Err(error) = follow_updates(&app, on_change).await {
            eprintln!("Could not watch for Flatpak updates: {error}");
        }
    });
}

async fn follow_updates(
    app: &adw::Application,
    on_change: impl Fn(Option<FlatpakUpdate>),
) -> ashpd::Result<()> {
    let monitor = Flatpak::new()
        .await?
        .create_update_monitor(Default::default())
        .await?;
    let mut updates = monitor.receive_update_available().await?;
    while let Some(info) = updates.next().await {
        let update = FlatpakUpdate::from_commits(
            info.running_commit(),
            info.local_commit(),
            info.remote_commit(),
        );
        if let Ok(mut pending) = PENDING.lock() {
            *pending = update;
        }
        notify(app, update);
        on_change(update);
    }
    Ok(())
}

fn notify(app: &adw::Application, update: Option<FlatpakUpdate>) {
    let Some(update) = update else {
        app.withdraw_notification(NOTIFICATION_ID);
        return;
    };
    let notification = gio::Notification::new(update.title());
    notification.set_body(Some(&update.instructions()));
    notification.set_default_action("app.show-update");
    app.send_notification(Some(NOTIFICATION_ID), &notification);
}

#[cfg(test)]
mod tests {
    use super::FlatpakUpdate;

    #[test]
    fn commits_tell_available_and_installed_updates_apart() {
        let update = FlatpakUpdate::from_commits;
        assert_eq!(update("a", "a", "a"), None);
        assert_eq!(update("a", "a", "b"), Some(FlatpakUpdate::Available));
        assert_eq!(update("a", "b", "b"), Some(FlatpakUpdate::Installed));
        assert_eq!(update("a", "b", "c"), Some(FlatpakUpdate::Available));
    }
}
