//! Tells the user when a newer Flatpak of yanklog is out, or already installed.
//!
//! Flatpak's own portal looks for updates, every 30 minutes, so the app needs no network
//! access. It reports commits rather than version numbers.

use std::collections::HashMap;
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use adw::prelude::*;
use ashpd::flatpak::update_monitor::{UpdateMonitor, UpdateProgress, UpdateStatus};
use ashpd::flatpak::{Flatpak, SpawnFlags};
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
static INSTALLING: AtomicBool = AtomicBool::new(false);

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

    fn description(self) -> &'static str {
        match self {
            Self::Available => tr("A new version of yanklog is ready to install."),
            Self::Installed => tr("Quit and reopen yanklog to use the new version."),
        }
    }
}

/// Fills the update window in the Flatpak, with an install button if there is an update.
pub(super) fn show_status(
    window: &gtk::ApplicationWindow,
    status: &gtk::Label,
    install_button: &gtk::Button,
) {
    if INSTALLING.load(Ordering::Relaxed) {
        status.set_text(tr("Installing the update..."));
        return;
    }
    let pending = PENDING.lock().ok().and_then(|pending| *pending);
    status.set_text(match pending {
        Some(update) => update.description(),
        None => tr("Updates are managed by Flatpak."),
    });
    install_button.set_visible(pending == Some(FlatpakUpdate::Available));

    let window = window.clone();
    let status = status.clone();
    install_button.connect_clicked(move |install_button| {
        if INSTALLING.swap(true, Ordering::Relaxed) {
            return;
        }
        install_button.set_sensitive(false);
        status.set_text(&installing_text(0));

        let window = window.clone();
        let status = status.clone();
        let install_button = install_button.clone();
        glib::spawn_future_local(async move {
            let result = install(|percent| status.set_text(&installing_text(percent))).await;
            INSTALLING.store(false, Ordering::Relaxed);
            match result {
                // Closing the window keeps the install going, but nobody is waiting for a
                // restart then. The notification asks for it instead.
                Ok(()) if !window.is_visible() => {}
                Ok(()) => {
                    if let Err(error) = restart(&window).await {
                        install_button.set_visible(false);
                        status.set_text(&trf(
                            "Update installed, but restart failed:\n\n{err}",
                            &[("err", &error)],
                        ));
                    }
                }
                Err(error) => {
                    install_button.set_sensitive(true);
                    // Selectable, so the command can be copied.
                    status.set_selectable(true);
                    status.set_text(&failure_text(&error));
                }
            }
        });
    });
}

fn installing_text(percent: u32) -> String {
    trf(
        "Installing the update... {percent}%",
        &[("percent", &percent)],
    )
}

/// Flatpak refuses if the user once denied it, or if the new version needs new permissions.
/// Updating outside the app works in both cases.
fn failure_text(error: &str) -> String {
    let failed = trf("Update failed:\n\n{err}", &[("err", &error)]);
    let instructions = trf(
        "Install the new version from your software center, or run this command:\n\n{command}",
        &[("command", &format!("flatpak update {SANDBOXED_APP_ID}"))],
    );
    format!("{failed}\n\n{instructions}")
}

/// Has Flatpak install the update. It asks the user for permission the first time.
async fn install(on_progress: impl Fn(u32)) -> Result<(), String> {
    let monitor = create_monitor().await.map_err(|error| error.to_string())?;
    let result = follow_install(&monitor, on_progress).await;
    let _ = monitor.close().await;
    result
}

async fn follow_install(monitor: &UpdateMonitor, on_progress: impl Fn(u32)) -> Result<(), String> {
    let mut progress = monitor
        .receive_progress()
        .await
        .map_err(|error| error.to_string())?;
    monitor
        .update(None, Default::default())
        .await
        .map_err(|error| error.to_string())?;
    while let Some(step) = progress.next().await {
        match step.status() {
            // Empty means that something else installed the update in the meantime.
            Some(UpdateStatus::Done | UpdateStatus::Empty) => return Ok(()),
            Some(UpdateStatus::Failed) => {
                return Err(step.error_message().unwrap_or_default().to_string())
            }
            Some(UpdateStatus::Running) | None => on_progress(percent_of(&step)),
        }
    }
    Err(tr("Update failed.").to_string())
}

fn percent_of(step: &UpdateProgress) -> u32 {
    overall_percent(
        step.op().unwrap_or(0),
        step.n_ops().unwrap_or(1),
        step.progress().unwrap_or(0),
    )
}

/// An update can take several operations, such as the app and its translations.
fn overall_percent(operation: u32, operations: u32, progress: u32) -> u32 {
    ((operation * 100 + progress) / operations.max(1)).min(100)
}

/// Starts the installed version outside this sandbox, which still holds the old one, and quits.
async fn restart(window: &gtk::ApplicationWindow) -> Result<(), String> {
    // The wait lets this process give up the app's D-Bus name first. Otherwise the new one
    // would hand over to it and exit.
    let command = ["sh", "-c", "sleep 1; exec yanklog"];
    // Flatpak 1.16 fails to pass on environment variables, such as the user's overrides for
    // this app, unless it also gets file descriptors.
    let null = File::options()
        .read(true)
        .write(true)
        .open("/dev/null")
        .map_err(|error| error.to_string())?;
    let stdio = HashMap::from([(0, &null), (1, &null), (2, &null)]);
    let portal = Flatpak::new().await.map_err(|error| error.to_string())?;
    portal
        .spawn(
            "/",
            &command,
            stdio,
            HashMap::new(),
            SpawnFlags::LatestVersion.into(),
            Default::default(),
        )
        .await
        .map_err(|error| error.to_string())?;
    if let Some(app) = window.application() {
        app.quit();
    }
    std::process::exit(0);
}

async fn create_monitor() -> ashpd::Result<UpdateMonitor> {
    Flatpak::new()
        .await?
        .create_update_monitor(Default::default())
        .await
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
    let monitor = create_monitor().await?;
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
    notification.set_body(Some(update.description()));
    notification.set_default_action("app.show-update");
    app.send_notification(Some(NOTIFICATION_ID), &notification);
}

#[cfg(test)]
mod tests {
    use super::{overall_percent, FlatpakUpdate};

    #[test]
    fn commits_tell_available_and_installed_updates_apart() {
        let update = FlatpakUpdate::from_commits;
        assert_eq!(update("a", "a", "a"), None);
        assert_eq!(update("a", "a", "b"), Some(FlatpakUpdate::Available));
        assert_eq!(update("a", "b", "b"), Some(FlatpakUpdate::Installed));
        assert_eq!(update("a", "b", "c"), Some(FlatpakUpdate::Available));
    }

    #[test]
    fn install_progress_covers_every_operation() {
        assert_eq!(overall_percent(0, 1, 40), 40);
        assert_eq!(overall_percent(0, 2, 50), 25);
        assert_eq!(overall_percent(1, 2, 50), 75);
        assert_eq!(overall_percent(1, 1, 100), 100);
        assert_eq!(overall_percent(0, 0, 0), 0);
    }
}
