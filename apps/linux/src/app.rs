mod flatpak_update;
mod profiles;

use adw::prelude::*;
use ashpd::desktop::background::Background;
use gtk::glib;
use ksni::blocking::TrayMethods;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use yanklog_core::{
    check_for_update, copy_to_clipboard, install_profile_update, profile_release_notes,
    system_clipboard_available, ClipboardContent, ClipboardEntry, ClipboardMonitor, Config,
    Database, HistoryProfiles, Platform, Profile, ThemePreference, DEFAULT_HISTORY_PROFILE_ID,
    MAX_IMAGE_BYTES, MAX_QUICK_PICK_ITEMS,
};

use crate::i18n::{self, tr, trf};
use crate::logic::{
    content_summary, diff_rows, listen_for_signals, section_title, signal_running_instance,
    truncate_preview, PauseState, SecretHint,
};
use profiles::{
    menu_label, open_active_profile, profiles_group, show_profile_color, switch_profile,
    ProfileList, ProfileSwitcher,
};

const DIRECT_APP_ID: &str = "com.yanklog.app";
/// The id of the Flatpak, and of the snap, which shares its desktop entry.
const SANDBOXED_APP_ID: &str = "com.yanklog.YankLog";
const BUNDLED_LINUX_INSTALL_SCRIPT: &str = include_str!("../../../install.sh");
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const WEBSITE_URL: &str = "https://yanklog.com";
const SOURCE_URL: &str = "https://github.com/act1labs/yanklog-linux";
const ISSUES_URL: &str = "https://github.com/act1labs/yanklog-linux/issues";
// Wide enough for the five tabs to sit in the header bar: PreferencesWindow moves them
// to a bottom bar below 110pt per tab, which is 733px at the default text size. Tall
// enough for the longest tab to show without scrolling, screen permitting.
const SETTINGS_WINDOW_WIDTH: i32 = 744;
const SETTINGS_WINDOW_HEIGHT: i32 = 690;
/// Width of the settings column, so it fills the window with a modest margin.
const SETTINGS_CONTENT_WIDTH: i32 = 680;
const QUICK_PICKER_WIDTH: i32 = 620;
const QUICK_PICKER_HEIGHT: i32 = 460;
const QUICK_PICKER_LIST_WIDTH: i32 = 262;
const QUICK_PICKER_PREVIEW_CHARS: usize = 4_000;
/// Password managers such as KeePassXC flag secrets with this clipboard format.
const PASSWORD_MANAGER_HINT: &str = "x-kde-passwordManagerHint";
const HISTORY_PAGE_SIZE: usize = 100;

fn is_flatpak_build() -> bool {
    cfg!(feature = "flatpak")
}

fn is_snap_build() -> bool {
    cfg!(feature = "snap")
}

/// Sandboxed builds are updated by their store, keep the database key through the
/// Secret portal and register the tray icon without a D-Bus name of its own.
fn is_sandboxed_build() -> bool {
    is_flatpak_build() || is_snap_build()
}

fn app_id() -> &'static str {
    if is_sandboxed_build() {
        SANDBOXED_APP_ID
    } else {
        DIRECT_APP_ID
    }
}

fn picker_app_id() -> &'static str {
    if is_sandboxed_build() {
        "com.yanklog.YankLog.Picker"
    } else {
        "com.yanklog.app.picker"
    }
}

/// Widget name that tells the main window apart from the app's other windows.
const MAIN_WINDOW_NAME: &str = "yanklog-main-window";
/// Widget name of the update window, which stays open while profiles are switched.
const UPDATE_WINDOW_NAME: &str = "yanklog-update-window";
const STORAGE_PAGE_NAME: &str = "storage";

const YANKLOG_CSS: &str = r#"
@define-color yanklog_green #1F7A3D;

/* The selected Settings tab and the status pill. The active profile's color replaces
   these, see `show_profile_color`. */
@define-color profile_color @success_color;
@define-color profile_text_color @success_color;

/* Use yanklog's green for switches and focus rings too, not the desktop's accent.
   libadwaita 1.6 and later read the variables, older versions the named colours. */
@define-color accent_bg_color #1F7A3D;
@define-color accent_fg_color white;
@define-color accent_color @success_color;

:root {
  --accent-bg-color: #1F7A3D;
  --accent-fg-color: white;
  --accent-color: var(--success-color);
}

window {
  background: @window_bg_color;
  color: @window_fg_color;
}

headerbar {
  background: @window_bg_color;
  color: @window_fg_color;
  border-bottom: 0;
  box-shadow: none;
  min-height: 34px;
  padding: 0 6px;
}

button {
  min-height: 32px;
  padding: 0 14px;
  border-radius: 8px;
  color: @window_fg_color;
  background: @card_bg_color;
  border: 1px solid @borders;
  box-shadow: none;
}

button:hover {
  background-image: image(alpha(@window_fg_color, 0.05));
}

button:active {
  background-image: image(alpha(@window_fg_color, 0.1));
}

/* A number field is one control: a single frame with dividers before - and +. */
spinbutton {
  min-height: 32px;
  border-radius: 8px;
  background: @card_bg_color;
  border: 1px solid @borders;
  box-shadow: none;
}

spinbutton > text {
  padding-left: 10px;
}

spinbutton > button,
spinbutton > button:hover,
spinbutton > button:active {
  margin: 0;
  border: 0;
  border-left: 1px solid @borders;
  border-radius: 0;
  background-color: transparent;
}

spinbutton > button:last-child {
  border-radius: 0 7px 7px 0;
}

button.destructive-action {
  color: @error_color;
  border-color: alpha(@error_color, 0.45);
}

button.suggested-action {
  color: white;
  background: @yanklog_green;
  border-color: @yanklog_green;
}

headerbar button,
headerbar button:hover,
headerbar button:active {
  min-height: 24px;
  min-width: 24px;
  padding: 0;
  border-radius: 999px;
  background: transparent;
  border: 0;
  box-shadow: none;
}

headerbar button:hover {
  background: @card_bg_color;
}

/* libadwaita draws the round background of minimize, maximize and close on the icon
   inside the button. A background on the button too would show as a second shape. */
headerbar windowcontrols button,
headerbar windowcontrols button:hover,
headerbar windowcontrols button:active {
  background: transparent;
}

/* Settings tabs. The global button and headerbar rules above would flatten the
   view switcher, so the selected tab is drawn here in the profile's colour. */
viewswitcher button,
viewswitcher button:hover,
viewswitcher button:active,
viewswitcher button:checked,
headerbar viewswitcher button,
headerbar viewswitcher button:hover,
headerbar viewswitcher button:active,
headerbar viewswitcher button:checked {
  min-height: 0;
  min-width: 0;
  margin: 0 1px;
  padding: 0 2px;
  border-radius: 8px;
  border: 0;
  background: transparent;
  color: alpha(@window_fg_color, 0.68);
  box-shadow: none;
  font-weight: 500;
}

viewswitcher button:hover,
headerbar viewswitcher button:hover {
  background: alpha(@window_fg_color, 0.06);
  color: @window_fg_color;
}

viewswitcher button:active,
headerbar viewswitcher button:active {
  background: alpha(@window_fg_color, 0.1);
}

viewswitcher button:checked,
viewswitcher button:checked:hover,
headerbar viewswitcher button:checked,
headerbar viewswitcher button:checked:hover {
  background: alpha(@profile_color, 0.16);
  color: @profile_text_color;
  font-weight: 700;
}

/* Keep the Settings tabs clear of the window's top edge. */
window.preferences headerbar {
  padding: 8px 6px 2px;
}

/* Tighter tabs, so longer labels fit in the header without being cut off. */
headerbar viewswitcher button > stack > box.wide {
  padding: 2px 4px;
}

entry {
  min-height: 36px;
  border-radius: 9px;
  color: @window_fg_color;
  background: alpha(@window_fg_color, 0.06);
  border: 1px solid transparent;
  box-shadow: none;
}

entry:focus,
.search-entry:focus {
  border-color: @yanklog_green;
  box-shadow: none;
}

.app-root {
  background: @window_bg_color;
}

window.quick-picker-window {
  background: transparent;
  border-radius: 14px;
}

.quick-picker-root {
  background: @window_bg_color;
  border: 1px solid @borders;
  border-radius: 14px;
  animation: picker-in 120ms ease-out;
}

@keyframes picker-in {
  from { opacity: 0; }
  to { opacity: 1; }
}

@keyframes row-in {
  from { opacity: 0; }
  to { opacity: 1; }
}

.app-title {
  color: @window_fg_color;
  font-size: 20px;
  font-weight: 700;
}

.page-title {
  color: @window_fg_color;
  font-size: 22px;
  font-weight: 700;
}

.dialog-title {
  color: @window_fg_color;
  font-size: 16px;
  font-weight: 700;
}

.status-pill {
  padding: 3px 10px;
  border-radius: 999px;
  color: @profile_text_color;
  background: alpha(@profile_color, 0.14);
  font-size: 12px;
  font-weight: 600;
}

.status-pill.paused {
  color: @warning_color;
  background: alpha(@warning_color, 0.14);
}

.muted,
.footer-note {
  color: alpha(@window_fg_color, 0.68);
}

.footer-note,
.quick-picker-hint {
  font-size: 12px;
}

.quick-picker-hint {
  color: alpha(@window_fg_color, 0.68);
  padding: 8px 16px;
  border-top: 1px solid @borders;
}

.history-list {
  background: transparent;
}

.section-row,
.section-row:hover {
  background: transparent;
}

.section-title {
  color: alpha(@window_fg_color, 0.68);
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.4px;
}

.history-row {
  background: transparent;
  color: @window_fg_color;
  border-radius: 8px;
  margin: 1px 0;
  transition: background 120ms ease-out;
  animation: row-in 140ms ease-out;
}

.history-row:hover {
  background: alpha(@window_fg_color, 0.04);
}

.history-row:selected {
  background: alpha(@success_color, 0.16);
}

.row-preview {
  color: @window_fg_color;
  font-size: 14px;
}

.row-meta {
  color: alpha(@window_fg_color, 0.68);
  font-size: 12px;
}

.pin-mark {
  color: @success_color;
}

button.entry-action {
  min-height: 26px;
  min-width: 26px;
  padding: 0;
  border: 0;
  background: transparent;
}

button.entry-action:hover {
  background: alpha(@window_fg_color, 0.08);
}

.entry-actions {
  opacity: 0;
  transition: opacity 120ms ease-out;
}

.history-row:hover .entry-actions,
.history-row:selected .entry-actions {
  opacity: 1;
}

.history-footer {
  padding-top: 10px;
  border-top: 1px solid @borders;
}

.picker-header {
  padding: 8px 12px 8px 16px;
  border-bottom: 1px solid @borders;
}

.picker-list {
  padding: 6px;
}

.picker-list .history-row:selected {
  background: @yanklog_green;
}

.picker-list .history-row:selected label,
.picker-list .history-row:selected image {
  color: white;
}

.preview-pane {
  background: alpha(@window_fg_color, 0.03);
  border-left: 1px solid @borders;
}

.preview-pane textview,
.preview-pane textview text {
  background: transparent;
}

button.filter-toggle {
  min-height: 24px;
  padding: 0 10px;
  font-size: 12px;
  border: 0;
  background: transparent;
  color: alpha(@window_fg_color, 0.68);
}

button.filter-toggle:checked {
  background: @card_bg_color;
  color: @window_fg_color;
  font-weight: 600;
}

.filter-box {
  padding: 2px;
  border-radius: 7px;
  background: alpha(@window_fg_color, 0.06);
}

.empty-state {
  color: @window_fg_color;
  font-size: 16px;
  font-weight: 700;
}

.settings-card {
  border-radius: 10px;
  background: @view_bg_color;
  border: 1px solid @borders;
}

.settings-row {
  padding: 10px 14px;
}

.settings-panel {
  padding: 16px;
  border-radius: 10px;
  background: @view_bg_color;
  border: 1px solid @borders;
}

.settings-note {
  color: alpha(@window_fg_color, 0.68);
  font-size: 12px;
}

button.profile-menu-row {
  border: 0;
  background: transparent;
  font-weight: 400;
}

button.profile-menu-row:hover,
button.profile-menu-row:focus {
  background: alpha(@window_fg_color, 0.08);
}

button.profile-choice:checked {
  background: alpha(@success_color, 0.16);
  border-color: @success_color;
}

.status-toast {
  color: @success_color;
  font-size: 12px;
  font-weight: 600;
}
"#;

/// Keeps settings and history in the snap's common folder. The default folder belongs
/// to one revision: snapd copies it on every refresh, and a revert goes back to the
/// old copy, which would lose everything copied since.
fn use_common_snap_folder() {
    let Some(common) = std::env::var_os("SNAP_USER_COMMON").map(PathBuf::from) else {
        return;
    };
    std::env::set_var("XDG_DATA_HOME", common.join(".local/share"));
    std::env::set_var("XDG_CONFIG_HOME", common.join(".config"));
}

pub fn run() {
    if is_snap_build() {
        // Before anything reads the folders or starts a thread.
        use_common_snap_folder();
    }

    let start_background = std::env::args().any(|arg| arg == "--background");
    let start_hidden = std::env::args().any(|arg| arg == "--hidden") || start_background;

    if std::env::args().any(|arg| arg == "--version") {
        println!("{APP_VERSION}");
        return;
    }

    if std::env::args().any(|arg| arg == "--update") {
        run_cli_update();
        return;
    }

    i18n::init(&Config::load(&profile()).unwrap_or_default().language);

    if std::env::args().any(|arg| arg == "--pick" || arg == "-p") {
        // The running app shows Quick Pick at once; a standalone picker is the fallback.
        if !signal_running_instance(&quick_pick_socket_path(&profile())) {
            run_quick_picker();
        }
        return;
    }

    let application = adw::Application::builder().application_id(app_id()).build();
    // GApplication rejects options it does not know and exits, so register the flags
    // read above. Start at login passes --background.
    for (name, description) in [
        (
            "background",
            tr("Start hidden and wait for the keyring, as at login"),
        ),
        ("hidden", tr("Start without showing the main window")),
    ] {
        application.add_main_option(
            name,
            glib::Char::from(0u8),
            glib::OptionFlags::NONE,
            glib::OptionArg::None,
            description,
            None,
        );
    }
    let starting = Rc::new(Cell::new(false));
    let show_requested = Rc::new(Cell::new(!start_hidden));
    application.connect_activate(move |app| {
        install_css();
        apply_theme(&Config::load(&profile()).unwrap_or_default());
        // The main window may be hidden behind another one, such as Settings.
        let windows = app.windows();
        let main_window = windows
            .iter()
            .find(|window| window.widget_name() == MAIN_WINDOW_NAME);
        if let Some(window) = main_window.or(windows.first()) {
            window.present();
            return;
        }
        if starting.get() {
            // Still waiting for the database key; show the window once it opens.
            show_requested.set(true);
            return;
        }
        starting.set(true);

        // Keep the app alive while no window exists yet, so a login start that waits
        // for the keyring does not exit as soon as activation returns.
        let hold = app.hold();
        let app = app.clone();
        let starting = Rc::clone(&starting);
        let show_requested = Rc::clone(&show_requested);
        let open = move || open_active_profile(start_background);
        run_in_background(open, move |result| {
            starting.set(false);
            match result {
                Ok((database, warning)) => {
                    let window = build_main_window(&app, database, show_requested.get());
                    if let Some(warning) = warning {
                        show_error_dialog(Some(window.upcast_ref()), &warning);
                    }
                }
                Err(err) => show_error_dialog(
                    None,
                    &trf("Failed to open yanklog database: {err}", &[("err", &err)]),
                ),
            }
            drop(hold);
        });
    });
    application.run();
}

/// How long a login start keeps retrying Secret Service before giving up. At login the
/// keyring daemon may not be running or unlocked yet.
const LOGIN_KEYRING_WAIT: Duration = Duration::from_secs(90);
const LOGIN_KEYRING_RETRY: Duration = Duration::from_secs(2);

/// Runs database work off the main thread, then `on_complete` back on it.
fn run_in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    on_complete: impl FnOnce(Result<T, String>) + 'static,
) {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(work());
    });

    let mut on_complete = Some(on_complete);
    glib::timeout_add_local(Duration::from_millis(50), move || {
        match receiver.try_recv() {
            Ok(result) => {
                if let Some(on_complete) = on_complete.take() {
                    on_complete(result);
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(on_complete) = on_complete.take() {
                    on_complete(Err(
                        tr("The database worker stopped unexpectedly.").to_string()
                    ));
                }
                glib::ControlFlow::Break
            }
        }
    });
}

fn install_css() {
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };
    let provider = gtk::CssProvider::new();
    provider.load_from_data(YANKLOG_CSS);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn apply_theme(config: &Config) {
    let manager = adw::StyleManager::default();
    manager.set_color_scheme(match config.theme {
        ThemePreference::System => adw::ColorScheme::Default,
        ThemePreference::Light => adw::ColorScheme::ForceLight,
        ThemePreference::Dark => adw::ColorScheme::ForceDark,
    });
}

fn quick_pick_socket_path(profile: &Profile) -> PathBuf {
    profile.data_dir().join("quick-pick.sock")
}

fn profile() -> Profile {
    Profile::new(
        Platform::Linux,
        std::env::var("YANKLOG_DEV_MODE").as_deref() == Ok("1"),
    )
}

fn run_cli_update() {
    if is_flatpak_build() {
        println!("Updates for this installation are managed by Flatpak. Run `flatpak update com.yanklog.YankLog`.");
        return;
    }
    if is_snap_build() {
        println!(
            "Updates for this installation are managed by Snap. Run `sudo snap refresh yanklog`."
        );
        return;
    }

    let profile = profile();
    if profile.dev {
        eprintln!("Updates are disabled for yanklog dev builds.");
        std::process::exit(2);
    }

    println!("Checking for yanklog updates...");
    let latest_version = match check_for_update(&profile, APP_VERSION) {
        Ok(Some(version)) => version,
        Ok(None) => {
            println!("yanklog is already up to date ({APP_VERSION}).");
            return;
        }
        Err(err) => {
            eprintln!("Update check failed: {err}");
            std::process::exit(1);
        }
    };

    match profile_release_notes(&profile, &latest_version) {
        Ok(Some(notes)) => println!("Release notes for {latest_version}:\n\n{notes}\n"),
        Ok(None) => println!("No release notes available for {latest_version}.\n"),
        Err(err) => eprintln!("Could not load release notes: {err}"),
    }

    println!("Installing yanklog {latest_version}...");
    match install_profile_update(&profile, &latest_version, BUNDLED_LINUX_INSTALL_SCRIPT) {
        Ok(output) => {
            if !output.trim().is_empty() {
                println!("{}", output.trim());
            }
            println!("Updated yanklog to {latest_version}.");
        }
        Err(err) => {
            eprintln!("Update failed: {err}");
            std::process::exit(1);
        }
    }
}

fn build_main_window(
    app: &adw::Application,
    database: Database,
    present_window: bool,
) -> gtk::ApplicationWindow {
    let profile = profile();
    let database = Arc::new(Mutex::new(database));
    let config = Arc::new(Mutex::new(HistoryProfiles::load_config(&profile)));
    let poll_interval_ms = config
        .lock()
        .map(|config| config.poll_interval_ms)
        .unwrap_or(500);
    let monitor = Arc::new(ClipboardMonitor::new(poll_interval_ms));
    let pause_state = Arc::new(PauseState::load(profile.data_dir().join("pause-state")));
    let secret_hint = Arc::new(SecretHint::default());
    let history_revision = Arc::new(AtomicU64::new(0));

    if uses_system_clipboard() {
        watch_clipboard_secret_hint(Arc::clone(&secret_hint));
        start_clipboard_monitor(
            Arc::clone(&database),
            Arc::clone(&monitor),
            Arc::clone(&config),
            Arc::clone(&pause_state),
            secret_hint,
            Arc::clone(&history_revision),
        );
    } else {
        start_focus_capture(
            app,
            poll_interval_ms,
            Arc::clone(&database),
            Arc::clone(&monitor),
            Arc::clone(&config),
            Arc::clone(&pause_state),
            Arc::clone(&history_revision),
        );
    }

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(profile.display_name())
        .default_width(780)
        .default_height(720)
        .build();
    window.set_widget_name(MAIN_WINDOW_NAME);

    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
    // Closing the window keeps yanklog running, so quitting must not depend on a tray.
    header.pack_end(&main_menu_button(app));
    let profile_switcher = ProfileSwitcher::new();
    let settings_button = gtk::Button::from_icon_name("emblem-system-symbolic");
    settings_button.set_tooltip_text(Some(tr("Settings")));
    settings_button.update_property(&[gtk::accessible::Property::Label(tr("Settings"))]);
    let pause_button = gtk::Button::new();
    let pause_options_button = gtk::MenuButton::new();
    pause_options_button.set_icon_name("pan-down-symbolic");
    pause_options_button.set_tooltip_text(Some(tr("Timed pause options")));

    let search_entry = gtk::SearchEntry::builder()
        .placeholder_text(tr("Search clipboard history"))
        .build();
    search_entry.add_css_class("search-entry");

    let title_label = gtk::Label::new(Some(profile.display_name()));
    title_label.set_xalign(0.0);
    title_label.add_css_class("app-title");

    let monitoring_label = gtk::Label::new(Some(tr("Monitoring")));
    monitoring_label.set_valign(gtk::Align::Center);
    monitoring_label.add_css_class("status-pill");

    let title_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    title_box.set_hexpand(true);
    title_box.append(&title_label);
    title_box.append(&monitoring_label);

    let action_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    action_row.set_halign(gtk::Align::End);
    action_row.append(&profile_switcher.button);
    action_row.append(&pause_button);
    action_row.append(&pause_options_button);
    action_row.append(&settings_button);

    let content_header = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    content_header.append(&title_box);
    content_header.append(&action_row);

    let action_status = gtk::Label::new(None);
    action_status.set_xalign(0.0);
    // A long profile name in the message must not widen the window.
    action_status.set_ellipsize(gtk::pango::EllipsizeMode::End);
    action_status.add_css_class("status-toast");
    let undo_button = gtk::Button::with_label(tr("Undo"));
    undo_button.set_visible(false);

    let pause_popover = build_pause_popover(
        Arc::clone(&pause_state),
        &pause_button,
        &monitoring_label,
        &action_status,
    );
    pause_options_button.set_popover(Some(&pause_popover));
    update_pause_ui(&pause_state, &pause_button, &monitoring_label);

    let result_label = gtk::Label::new(None);
    result_label.set_xalign(1.0);
    result_label.add_css_class("footer-note");
    let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    search_entry.set_hexpand(true);
    search_row.append(&search_entry);
    search_row.append(&result_label);

    let list = gtk::ListBox::new();
    list.add_css_class("history-list");
    let scroller = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();

    let privacy_note = gtk::Label::new(Some(tr("Encrypted on this device")));
    privacy_note.add_css_class("footer-note");
    let clear_button = gtk::Button::with_label(tr("Clear all…"));
    clear_button.add_css_class("destructive-action");
    let previous_button = gtk::Button::with_label(tr("Previous"));
    let next_button = gtk::Button::with_label(tr("Next"));
    let footer_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    footer_spacer.set_hexpand(true);
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    footer.add_css_class("history-footer");
    footer.append(&privacy_note);
    footer.append(&action_status);
    footer.append(&undo_button);
    footer.append(&footer_spacer);
    footer.append(&clear_button);
    footer.append(&previous_button);
    footer.append(&next_button);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.add_css_class("app-root");
    content.set_margin_top(12);
    content.set_margin_bottom(16);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.append(&content_header);
    content.append(&search_row);
    content.append(&scroller);
    content.append(&footer);

    window.set_titlebar(Some(&header));
    window.set_child(Some(&content));

    let state = Rc::new(AppState {
        database,
        config,
        monitor,
        history_revision: Arc::clone(&history_revision),
        list,
        row_keys: Rc::new(RefCell::new(Vec::new())),
        search_entry,
        status_label: action_status.clone(),
        result_label,
        previous_button: previous_button.clone(),
        next_button: next_button.clone(),
        page_offset: Rc::new(Cell::new(0)),
        search_debounce: Rc::new(Cell::new(0_u64)),
        last_deleted: Rc::new(RefCell::new(None)),
        undo_button: undo_button.clone(),
        profiles: profile_switcher,
    });
    state.profiles.connect(app, &state);
    refresh_entries(&state, None);

    {
        // `yanklog --pick` signals this process, so Quick Pick opens without starting
        // a second program.
        let shared = picker_shared(&state);
        let listening = listen_for_signals(quick_pick_socket_path(&profile), move || {
            let shared = shared.clone();
            glib::idle_add_once(move || {
                let app = gtk::gio::Application::default()
                    .and_then(|app| app.downcast::<adw::Application>().ok());
                if let Some(app) = app {
                    show_quick_picker_window(&app, Some(shared));
                }
            });
        });
        if let Err(error) = listening {
            eprintln!("Quick Pick will open as a separate process: {error}");
        }
    }

    {
        let state = Rc::clone(&state);
        let search_entry = state.search_entry.clone();
        search_entry.connect_search_changed(move |entry| {
            state.page_offset.set(0);
            let generation = state.search_debounce.get().wrapping_add(1);
            state.search_debounce.set(generation);
            let query = entry.text().to_string();
            let delayed_state = state.clone_for_callbacks();
            let debounce = Rc::clone(&state.search_debounce);
            glib::timeout_add_local_once(Duration::from_millis(220), move || {
                if debounce.get() != generation {
                    return;
                }
                refresh_entries(
                    &delayed_state,
                    if query.trim().is_empty() {
                        None
                    } else {
                        Some(query)
                    },
                );
            });
        });
    }

    {
        // Follow history changes made elsewhere: clips recorded by the monitor thread,
        // and pins or deletions made in Quick Pick, which uses its own connection.
        let state = Rc::clone(&state);
        let seen_revision = Cell::new(history_revision.load(Ordering::SeqCst));
        let seen_data_version = Cell::new(database_data_version(&state));
        glib::timeout_add_local(Duration::from_millis(500), move || {
            let revision = history_revision.load(Ordering::SeqCst);
            let data_version = database_data_version(&state);
            if revision != seen_revision.get() || data_version != seen_data_version.get() {
                seen_revision.set(revision);
                seen_data_version.set(data_version);
                refresh_with_current_query(&state);
            }
            glib::ControlFlow::Continue
        });
    }

    {
        let state = Rc::clone(&state);
        let window = window.clone();
        clear_button.connect_clicked(move |_| {
            show_clear_history_confirmation(&window, state.clone_for_callbacks());
        });
    }

    {
        let state = Rc::clone(&state);
        previous_button.connect_clicked(move |_| {
            state
                .page_offset
                .set(state.page_offset.get().saturating_sub(HISTORY_PAGE_SIZE));
            refresh_with_current_query(&state);
        });
    }

    {
        let state = Rc::clone(&state);
        next_button.connect_clicked(move |_| {
            state
                .page_offset
                .set(state.page_offset.get().saturating_add(HISTORY_PAGE_SIZE));
            refresh_with_current_query(&state);
        });
    }

    {
        let state = Rc::clone(&state);
        undo_button.connect_clicked(move |_| restore_last_deleted(&state));
    }

    {
        let pause_state = Arc::clone(&pause_state);
        let monitoring_label = monitoring_label.clone();
        let action_status = action_status.clone();
        pause_button.connect_clicked(move |button| {
            if pause_state.is_paused() {
                pause_state.resume();
                show_status(&action_status, tr("Monitoring resumed"));
            } else {
                pause_state.pause(None);
                show_status(&action_status, tr("Monitoring paused"));
            }
            update_pause_ui(&pause_state, button, &monitoring_label);
        });
    }

    {
        let pause_state = Arc::clone(&pause_state);
        let pause_button = pause_button.clone();
        let monitoring_label = monitoring_label.clone();
        glib::timeout_add_seconds_local(1, move || {
            update_pause_ui(&pause_state, &pause_button, &monitoring_label);
            glib::ControlFlow::Continue
        });
    }

    settings_button.connect_clicked({
        let state = Rc::clone(&state);
        let app = app.clone();
        let profile = profile.clone();
        move |_| show_preferences_window(&app, &profile, Rc::clone(&state))
    });

    setup_tray(
        app,
        &window,
        &pause_button,
        &monitoring_label,
        Arc::clone(&pause_state),
        Rc::clone(&state),
    );

    window.connect_close_request(|window| {
        window.hide();
        glib::Propagation::Stop
    });

    if present_window {
        window.present();
        maybe_show_onboarding(app, &window, &profile, Rc::clone(&state));
    }
    window
}

fn maybe_show_onboarding(
    app: &adw::Application,
    parent: &gtk::ApplicationWindow,
    profile: &Profile,
    state: Rc<AppState>,
) {
    let marker = profile.data_dir().join("onboarding-complete");
    if marker.exists() {
        return;
    }

    let config = state
        .config
        .lock()
        .map(|config| config.clone())
        .unwrap_or_default();
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(tr("Welcome to yanklog"))
        .modal(true)
        .transient_for(parent)
        .default_width(560)
        .default_height(430)
        .resizable(false)
        .build();
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);

    let welcome = onboarding_page(
        tr("Private clipboard history"),
        tr("yanklog keeps your clipboard history encrypted on this computer. Your clipboard content is not transmitted anywhere."),
    );
    let protections = onboarding_page(
        tr("Choose your protections"),
        tr("Sensitive-looking values can be filtered before they ever reach your history."),
    );
    let ignore_secrets = gtk::CheckButton::with_label(tr("Ignore secret-like values"));
    ignore_secrets.set_active(config.privacy.ignore_secret_like);
    let ignore_codes = gtk::CheckButton::with_label(tr("Ignore one-time codes"));
    ignore_codes.set_active(config.privacy.ignore_one_time_codes);
    protections.append(&ignore_secrets);
    protections.append(&ignore_codes);

    let ready = onboarding_page(
        tr("Ready for faster copying"),
        tr("Add the Quick Pick command to your desktop keyboard shortcuts, then copy something to try yanklog."),
    );
    ready.append(&info_row(tr("Quick Pick"), &quick_picker_command_text()));
    let copy_command = gtk::Button::with_label(tr("Copy Quick Pick Command"));
    copy_command.set_halign(gtk::Align::Start);
    let launch_at_startup = gtk::CheckButton::with_label(tr("Start yanklog when I sign in"));
    launch_at_startup.set_active(config.launch_at_startup);
    ready.append(&copy_command);
    ready.append(&launch_at_startup);

    stack.add_named(&welcome, Some("welcome"));
    stack.add_named(&protections, Some("protections"));
    stack.add_named(&ready, Some("ready"));
    stack.set_visible_child_name("welcome");

    let page = Rc::new(Cell::new(0_u8));
    let back = gtk::Button::with_label(tr("Back"));
    back.set_sensitive(false);
    let next = gtk::Button::with_label(tr("Continue"));
    next.add_css_class("suggested-action");
    let status = gtk::Label::new(None);
    status.set_xalign(0.0);
    status.add_css_class("status-toast");

    {
        let status = status.clone();
        copy_command.connect_clicked(move |_| {
            let _ = set_clipboard_text(&quick_picker_command_text());
            show_status(&status, tr("Quick Pick command copied"));
        });
    }
    {
        let page = Rc::clone(&page);
        let stack = stack.clone();
        let back_button = back.clone();
        let next_button = next.clone();
        back.connect_clicked(move |_| {
            let next_page = page.get().saturating_sub(1);
            page.set(next_page);
            stack.set_visible_child_name(match next_page {
                0 => "welcome",
                1 => "protections",
                _ => "ready",
            });
            back_button.set_sensitive(next_page > 0);
            next_button.set_label(tr("Continue"));
        });
    }
    {
        let page = Rc::clone(&page);
        let stack = stack.clone();
        let back = back.clone();
        let window = window.clone();
        let profile = profile.clone();
        let status = status.clone();
        next.connect_clicked(move |button| {
            if page.get() < 2 {
                let next_page = page.get() + 1;
                page.set(next_page);
                stack.set_visible_child_name(if next_page == 1 {
                    "protections"
                } else {
                    "ready"
                });
                back.set_sensitive(true);
                button.set_label(if next_page == 2 {
                    tr("Finish")
                } else {
                    tr("Continue")
                });
                return;
            }

            let mut next_config = HistoryProfiles::load_config(&profile);
            next_config.privacy.ignore_secret_like = ignore_secrets.is_active();
            next_config.privacy.ignore_one_time_codes = ignore_codes.is_active();
            next_config.launch_at_startup = launch_at_startup.is_active();
            if !is_flatpak_build() {
                if let Err(error) = set_launch_at_startup(&profile, next_config.launch_at_startup) {
                    show_status(&status, &error);
                    return;
                }
            }
            if is_flatpak_build() {
                let status = status.clone();
                let window = window.clone();
                let marker = marker.clone();
                let profile = profile.clone();
                let state = Rc::clone(&state);
                let button = button.clone();
                button.set_sensitive(false);
                request_flatpak_launch_at_startup(next_config.launch_at_startup, move |result| {
                    button.set_sensitive(true);
                    match result {
                        Ok(enabled) if enabled == next_config.launch_at_startup => {
                            if let Err(error) = HistoryProfiles::save_config(&profile, &next_config)
                            {
                                show_status(
                                    &status,
                                    &trf("Could not save settings: {error}", &[("error", &error)]),
                                );
                                return;
                            }
                            if let Ok(mut shared) = state.config.lock() {
                                *shared = next_config;
                            }
                            let _ = std::fs::create_dir_all(profile.data_dir());
                            if let Err(error) = std::fs::write(&marker, "completed\n") {
                                eprintln!("Could not save onboarding state: {error}");
                            }
                            window.close();
                        }
                        Ok(_) => show_status(
                            &status,
                            tr("Start at login was not enabled by the desktop portal."),
                        ),
                        Err(error) => show_status(&status, &error),
                    }
                });
                return;
            }
            if let Err(error) = HistoryProfiles::save_config(&profile, &next_config) {
                show_status(
                    &status,
                    &trf("Could not save settings: {error}", &[("error", &error)]),
                );
                return;
            }
            if let Ok(mut shared) = state.config.lock() {
                *shared = next_config;
            }
            let _ = std::fs::create_dir_all(profile.data_dir());
            if let Err(error) = std::fs::write(&marker, "completed\n") {
                eprintln!("Could not save onboarding state: {error}");
            }
            window.close();
        });
    }

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    actions.append(&back);
    actions.append(&spacer);
    actions.append(&next);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 18);
    content.add_css_class("app-root");
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(28);
    content.set_margin_end(28);
    content.append(&stack);
    content.append(&status);
    content.append(&actions);
    window.set_child(Some(&content));
    window.present();
}

fn onboarding_page(title: &str, body: &str) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let title = gtk::Label::new(Some(title));
    title.set_xalign(0.0);
    title.add_css_class("page-title");
    let body = gtk::Label::new(Some(body));
    body.set_xalign(0.0);
    body.set_wrap(true);
    body.add_css_class("muted");
    page.append(&title);
    page.append(&body);
    page
}

/// Opens the database of the history profile `id`.
fn open_database_with_secure_key(
    profile: &Profile,
    id: &str,
    wait_for_keyring: bool,
) -> Result<Database, String> {
    let data_dir = HistoryProfiles::data_dir(profile, id);
    let account = database_key_account(profile, id);
    let deadline = Instant::now()
        + if wait_for_keyring {
            LOGIN_KEYRING_WAIT
        } else {
            Duration::ZERO
        };
    let key_result = loop {
        match resolve_secure_database_key(&data_dir, &account) {
            Ok(resolved) => break Ok(resolved),
            Err(error) if Instant::now() < deadline => {
                eprintln!("Secure key storage not ready yet, retrying: {error}");
                thread::sleep(LOGIN_KEYRING_RETRY);
            }
            Err(error) => break Err(error),
        }
    };

    match key_result {
        Ok((key, legacy_key_path)) => {
            let database =
                Database::open_at_with_key(data_dir, &key).map_err(|error| error.to_string())?;
            if let Some(path) = legacy_key_path {
                if let Err(error) = std::fs::remove_file(&path) {
                    eprintln!(
                        "Database key migrated to Secret Service, but the legacy key file could not be removed: {error}"
                    );
                }
            }
            Ok(database)
        }
        Err(error) => {
            if data_dir.join("history.db").exists() && !data_dir.join("secret.key").exists() {
                // The existing history's key lives in Secret Service. Falling back would
                // create a new local key that cannot open it.
                return Err(trf("Secure key storage is unavailable ({error}). Unlock your keyring and start yanklog again.", &[("error", &error)]));
            }
            eprintln!(
                "Secure key storage unavailable; using the protected local key file: {error}"
            );
            Database::open_at(data_dir).map_err(|database_error| database_error.to_string())
        }
    }
}

/// The keyring entry holding a history profile's database key.
fn database_key_account(profile: &Profile, id: &str) -> String {
    let account = if profile.dev {
        "database-key-dev"
    } else {
        "database-key"
    };
    if id == DEFAULT_HISTORY_PROFILE_ID {
        account.to_string()
    } else {
        format!("{account}:{id}")
    }
}

#[cfg(not(any(feature = "flatpak", feature = "snap")))]
fn delete_database_key(profile: &Profile, id: &str) -> Result<(), String> {
    let deleted = keyring::Entry::new(app_id(), &database_key_account(profile, id))
        .and_then(|entry| entry.delete_credential());
    match deleted {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(any(feature = "flatpak", feature = "snap"))]
fn delete_database_key(profile: &Profile, id: &str) -> Result<(), String> {
    let account = database_key_account(profile, id);
    async_io::block_on(async {
        oo7::Keyring::new()
            .await?
            .delete(&key_attributes(&account))
            .await
    })
    .map_err(|error| error.to_string())
}

#[cfg(any(feature = "flatpak", feature = "snap"))]
fn key_attributes(account: &str) -> std::collections::HashMap<&'static str, &str> {
    std::collections::HashMap::from([("application", app_id()), ("account", account)])
}

/// Native builds keep the key in the host Secret Service.
#[cfg(not(any(feature = "flatpak", feature = "snap")))]
fn resolve_secure_database_key(
    data_dir: &Path,
    account: &str,
) -> Result<(String, Option<PathBuf>), String> {
    let entry = keyring::Entry::new(app_id(), account).map_err(|error| error.to_string())?;
    match entry.get_password() {
        Ok(key) if Database::is_valid_encryption_key(key.trim()) => {
            return Ok((key.trim().to_string(), None));
        }
        Ok(_) => return Err(tr("The stored database key is invalid.").to_string()),
        Err(keyring::Error::NoEntry) => {}
        Err(error) => return Err(error.to_string()),
    }

    let (key, migrated_path) = legacy_or_new_database_key(data_dir)?;
    entry
        .set_password(&key)
        .map_err(|error| error.to_string())?;
    Ok((key, migrated_path))
}

/// Sandboxed builds keep the key through the Secret portal, which works whatever
/// password manager the host uses and needs no access to the host's keyring.
#[cfg(any(feature = "flatpak", feature = "snap"))]
fn resolve_secure_database_key(
    data_dir: &Path,
    account: &str,
) -> Result<(String, Option<PathBuf>), String> {
    async_io::block_on(async {
        let attributes = key_attributes(account);
        let keyring = oo7::Keyring::new()
            .await
            .map_err(|error| error.to_string())?;
        let items = keyring
            .search_items(&attributes)
            .await
            .map_err(|error| error.to_string())?;
        if let Some(item) = items.first() {
            let secret = item.secret().await.map_err(|error| error.to_string())?;
            let key = std::str::from_utf8(secret.as_bytes())
                .map(|key| key.trim().to_string())
                .unwrap_or_default();
            return if Database::is_valid_encryption_key(&key) {
                Ok((key, None))
            } else {
                Err(tr("The stored database key is invalid.").to_string())
            };
        }

        let (key, migrated_path) = legacy_or_new_database_key(data_dir)?;
        if migrated_path.is_none() {
            set_aside_unreadable_history(data_dir);
        }
        keyring
            .create_item(tr("yanklog database key"), &attributes, key.as_str(), true)
            .await
            .map_err(|error| error.to_string())?;
        Ok((key, migrated_path))
    })
}

/// Reuses the key from the legacy key file when there is one, otherwise makes a new key.
fn legacy_or_new_database_key(data_dir: &Path) -> Result<(String, Option<PathBuf>), String> {
    let legacy_key_path = data_dir.join("secret.key");
    if !legacy_key_path.exists() {
        return Ok((Database::generate_encryption_key(), None));
    }
    let key = std::fs::read_to_string(&legacy_key_path).map_err(|error| {
        trf(
            "Could not read the existing database key: {error}",
            &[("error", &error)],
        )
    })?;
    let key = key.trim().to_string();
    if !Database::is_valid_encryption_key(&key) {
        return Err(tr("The existing database key is invalid.").to_string());
    }
    Ok((key, Some(legacy_key_path)))
}

/// Earlier Flatpak builds kept the key in the host keyring, which this build can no
/// longer read. A new key cannot open that history, so move it aside instead of
/// failing on every start; restoring the old build and file name recovers it.
#[cfg(any(feature = "flatpak", feature = "snap"))]
fn set_aside_unreadable_history(data_dir: &Path) {
    let history = data_dir.join("history.db");
    if !history.exists() {
        return;
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let aside = data_dir.join(format!("history.db.unreadable-{stamp}"));
    match std::fs::rename(&history, &aside) {
        Ok(()) => eprintln!(
            "The history database's key is not in the Secret portal; moved it to {}",
            aside.display()
        ),
        Err(error) => eprintln!("Could not move the unreadable history database aside: {error}"),
    }
}

fn build_pause_popover(
    pause_state: Arc<PauseState>,
    pause_button: &gtk::Button,
    monitoring_label: &gtk::Label,
    status_label: &gtk::Label,
) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let options = gtk::Box::new(gtk::Orientation::Vertical, 6);
    options.set_margin_top(8);
    options.set_margin_bottom(8);
    options.set_margin_start(8);
    options.set_margin_end(8);

    let choices = [
        (
            tr("Pause for 15 minutes"),
            Some(Duration::from_secs(15 * 60)),
        ),
        (tr("Pause for 1 hour"), Some(Duration::from_secs(60 * 60))),
        (tr("Pause until tomorrow"), pause_until_tomorrow_duration()),
        (tr("Pause indefinitely"), None),
    ];
    for (label, duration) in choices {
        let button = gtk::Button::with_label(label);
        let pause_state = Arc::clone(&pause_state);
        let pause_button = pause_button.clone();
        let monitoring_label = monitoring_label.clone();
        let status_label = status_label.clone();
        let popover = popover.clone();
        button.connect_clicked(move |_| {
            pause_state.pause(duration);
            update_pause_ui(&pause_state, &pause_button, &monitoring_label);
            show_status(&status_label, label);
            popover.popdown();
        });
        options.append(&button);
    }
    popover.set_child(Some(&options));
    popover
}

fn pause_until_tomorrow_duration() -> Option<Duration> {
    let now = chrono::Local::now();
    let tomorrow = now.date_naive().checked_add_days(chrono::Days::new(1))?;
    let midnight = tomorrow.and_hms_opt(0, 0, 0)?;
    let target = midnight.and_local_timezone(chrono::Local).earliest()?;
    (target - now).to_std().ok()
}

fn update_pause_ui(
    pause_state: &PauseState,
    pause_button: &gtk::Button,
    monitoring_label: &gtk::Label,
) {
    let paused = pause_state.is_paused();
    // The icon is what a click does, as in the macOS app.
    let (icon, action) = if paused {
        ("media-playback-start-symbolic", tr("Resume Monitoring"))
    } else {
        ("media-playback-pause-symbolic", tr("Pause Monitoring"))
    };
    // This runs every second; changing the tooltip each time would keep hiding it.
    if pause_button.icon_name().as_deref() != Some(icon) {
        pause_button.set_icon_name(icon);
        pause_button.set_tooltip_text(Some(action));
        pause_button.update_property(&[gtk::accessible::Property::Label(action)]);
    }
    monitoring_label.set_text(&pause_state.monitoring_label());
    if paused {
        monitoring_label.add_css_class("paused");
    } else {
        monitoring_label.remove_css_class("paused");
    }
}

fn main_menu_button(app: &adw::Application) -> gtk::MenuButton {
    let quit = gtk::gio::SimpleAction::new("quit", None);
    quit.connect_activate({
        let app = app.clone();
        move |_, _| app.quit()
    });
    app.add_action(&quit);
    app.set_accels_for_action("app.quit", &["<Control>q"]);

    let menu = gtk::gio::Menu::new();
    menu.append(Some(tr("Quit yanklog")), Some("app.quit"));
    gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text(tr("Main menu"))
        .menu_model(&menu)
        .build()
}

fn setup_tray(
    app: &adw::Application,
    window: &gtk::ApplicationWindow,
    pause_button: &gtk::Button,
    monitoring_label: &gtk::Label,
    pause_state: Arc<PauseState>,
    state: Rc<AppState>,
) {
    let (sender, receiver) = mpsc::channel();
    let tray = YanklogTray {
        sender,
        update_label: None,
        pause_state: Arc::clone(&pause_state),
        profiles: Arc::clone(&state.profiles.list),
    };
    let profile_list = Arc::clone(&state.profiles.list);
    let Ok(handle) = tray
        .assume_sni_available(true)
        .disable_dbus_name(is_sandboxed_build())
        .spawn()
    else {
        return;
    };
    let update_tray_handle = handle.clone();
    let check_updates =
        !profile().dev && std::env::var("YANKLOG_DISABLE_UPDATE_CHECK").as_deref() != Ok("1");
    if is_flatpak_build() && check_updates {
        let update_tray_handle = handle.clone();
        flatpak_update::watch(app, move |update| {
            let _ = update_tray_handle.update(|tray| {
                tray.update_label = update.map(|update| update.title().to_string());
            });
        });
    }
    thread::spawn(move || {
        if is_sandboxed_build() || !check_updates {
            return;
        }

        let profile = profile();

        if let Ok(Some(version)) = check_for_update(&profile, APP_VERSION) {
            let skipped = Config::load(&profile)
                .and_then(|config| config.skipped_update_version)
                .is_some_and(|skipped| skipped == version);
            if skipped {
                return;
            }
            let _ = update_tray_handle.update(|tray| {
                tray.update_label = Some(trf(
                    "Update available: yanklog {version}",
                    &[("version", &version)],
                ));
            });
        }
    });

    let app = app.clone();
    let window = window.clone();
    let pause_button = pause_button.clone();
    let monitoring_label = monitoring_label.clone();
    let state = Rc::clone(&state);
    let pause_tray_handle = handle.clone();
    let command_pause_state = Arc::clone(&pause_state);
    glib::timeout_add_local(Duration::from_millis(150), move || {
        while let Ok(command) = receiver.try_recv() {
            match command {
                TrayCommand::Show => {
                    window.present();
                }
                TrayCommand::QuickPick => {
                    show_quick_picker_window(&app, Some(picker_shared(&state)))
                }
                TrayCommand::SwitchProfile(id) => switch_profile(&state, &id),
                TrayCommand::CheckUpdate => show_update_status_window(&app),
                TrayCommand::Settings => {
                    show_preferences_window(&app, &profile(), Rc::clone(&state))
                }
                TrayCommand::PauseFor(seconds) => {
                    command_pause_state.pause(seconds.map(Duration::from_secs));
                    update_pause_ui(&command_pause_state, &pause_button, &monitoring_label);
                    let _ = pause_tray_handle.update(|_| {});
                }
                TrayCommand::PauseUntilTomorrow => {
                    command_pause_state.pause(pause_until_tomorrow_duration());
                    update_pause_ui(&command_pause_state, &pause_button, &monitoring_label);
                    let _ = pause_tray_handle.update(|_| {});
                }
                TrayCommand::Resume => {
                    command_pause_state.resume();
                    update_pause_ui(&command_pause_state, &pause_button, &monitoring_label);
                    let _ = pause_tray_handle.update(|_| {});
                }
                TrayCommand::Quit => app.quit(),
            }
        }
        glib::ControlFlow::Continue
    });

    let refresh_tray_handle = handle.clone();
    let tray_state = move || {
        let profiles = profile_list.lock().ok().map(|list| list.clone());
        (pause_state.is_paused(), profiles)
    };
    let shown_tray_state = RefCell::new(tray_state());
    glib::timeout_add_seconds_local(1, move || {
        let current = tray_state();
        if current != *shown_tray_state.borrow() {
            shown_tray_state.replace(current);
            let _ = refresh_tray_handle.update(|_| {});
        }
        glib::ControlFlow::Continue
    });

    std::mem::forget(handle);
}

#[derive(Debug)]
enum UpdateStatusResult {
    Available(String, Option<String>),
    Current,
    Disabled,
    Failed(String),
}

fn show_update_status_window(app: &adw::Application) {
    let update_window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(tr("Check for update"))
        .decorated(true)
        // A fixed-size window follows its content, growing only when release notes
        // and the install buttons appear.
        .resizable(false)
        .build();
    update_window.set_widget_name(UPDATE_WINDOW_NAME);

    let title = gtk::Label::new(Some(tr("Software Update")));
    title.set_xalign(0.0);
    title.add_css_class("dialog-title");

    let status = gtk::Label::new(Some(tr("Checking for update...")));
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.set_width_chars(40);
    status.set_max_width_chars(46);
    status.add_css_class("muted");

    let release_notes = gtk::Label::new(None);
    release_notes.set_xalign(0.0);
    release_notes.set_yalign(0.0);
    release_notes.set_wrap(true);
    release_notes.set_selectable(true);
    release_notes.set_width_chars(40);
    release_notes.set_max_width_chars(46);
    release_notes.set_margin_top(10);
    release_notes.set_margin_bottom(10);
    release_notes.set_margin_start(12);
    release_notes.set_margin_end(12);
    let notes_scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(130)
        .max_content_height(130)
        .child(&release_notes)
        .build();
    notes_scroller.add_css_class("settings-card");
    notes_scroller.set_visible(false);

    let install_button = gtk::Button::with_label(tr("Install update"));
    install_button.add_css_class("suggested-action");
    install_button.set_visible(false);
    let skip_button = gtk::Button::with_label(tr("Skip this version"));
    skip_button.set_visible(false);

    let close_button = gtk::Button::with_label(tr("Close"));
    {
        let update_window = update_window.clone();
        close_button.connect_clicked(move |_| update_window.close());
    }

    let button_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    button_spacer.set_hexpand(true);
    let button_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    button_row.append(&skip_button);
    button_row.append(&button_spacer);
    button_row.append(&close_button);
    button_row.append(&install_button);

    let heading = gtk::Box::new(gtk::Orientation::Vertical, 3);
    heading.append(&title);
    heading.append(&status);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 14);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.append(&heading);
    content.append(&notes_scroller);
    content.append(&button_row);

    update_window.set_child(Some(&content));
    update_window.present();

    let update_profile = profile();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let result = if is_sandboxed_build() || update_profile.dev {
            UpdateStatusResult::Disabled
        } else {
            match check_for_update(&update_profile, APP_VERSION) {
                Ok(Some(version)) => {
                    let notes = profile_release_notes(&update_profile, &version).unwrap_or(None);
                    UpdateStatusResult::Available(version, notes)
                }
                Ok(None) => UpdateStatusResult::Current,
                Err(err) => UpdateStatusResult::Failed(err),
            }
        };
        let _ = sender.send(result);
    });

    glib::timeout_add_local(Duration::from_millis(150), move || {
        match receiver.try_recv() {
            Ok(UpdateStatusResult::Available(version, notes)) => {
                status.set_text(&trf(
                    "Update available: yanklog {version}",
                    &[("version", &version)],
                ));
                install_button.set_visible(true);
                skip_button.set_visible(true);
                if let Some(notes) = notes {
                    release_notes.set_text(&notes);
                    notes_scroller.set_visible(true);
                } else {
                    release_notes.set_text(tr("Release notes are not available for this version."));
                    notes_scroller.set_visible(true);
                }
                {
                    let version = version.clone();
                    let update_window = update_window.clone();
                    skip_button.connect_clicked(move |_| {
                        let profile = profile();
                        let mut config = Config::load(&profile).unwrap_or_default();
                        config.skipped_update_version = Some(version.clone());
                        let _ = config.save_linux_app(&profile);
                        update_window.close();
                    });
                }
                let install_version = version.clone();
                install_button.connect_clicked({
                    let close_button = close_button.clone();
                    let install_button = install_button.clone();
                    let status = status.clone();
                    let update_window = update_window.clone();
                    move |_| {
                        close_button.set_sensitive(false);
                        install_button.set_sensitive(false);
                        status.set_text(&trf(
                            "Installing yanklog {install_version}...",
                            &[("install_version", &install_version)],
                        ));

                        let profile = profile();
                        let version = install_version.clone();
                        let (sender, receiver) = mpsc::channel();
                        thread::spawn(move || {
                            let result = install_profile_update(
                                &profile,
                                &version,
                                BUNDLED_LINUX_INSTALL_SCRIPT,
                            );
                            let _ = sender.send(result);
                        });

                        glib::timeout_add_local(Duration::from_millis(150), {
                            let close_button = close_button.clone();
                            let install_button = install_button.clone();
                            let status = status.clone();
                            let update_window = update_window.clone();
                            move || match receiver.try_recv() {
                                Ok(Ok(_)) => {
                                    if let Err(err) = relaunch_after_update(&update_window) {
                                        status.set_text(&trf(
                                            "Update installed, but restart failed:\n\n{err}",
                                            &[("err", &err)],
                                        ));
                                        close_button.set_sensitive(true);
                                        glib::ControlFlow::Break
                                    } else {
                                        glib::ControlFlow::Break
                                    }
                                }
                                Ok(Err(err)) => {
                                    status.set_text(&trf(
                                        "Update failed:\n\n{err}",
                                        &[("err", &err)],
                                    ));
                                    close_button.set_sensitive(true);
                                    install_button.set_sensitive(true);
                                    glib::ControlFlow::Break
                                }
                                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                                Err(mpsc::TryRecvError::Disconnected) => {
                                    status.set_text(tr("Update failed."));
                                    close_button.set_sensitive(true);
                                    install_button.set_sensitive(true);
                                    glib::ControlFlow::Break
                                }
                            }
                        });
                    }
                });
                glib::ControlFlow::Break
            }
            Ok(UpdateStatusResult::Current) => {
                status.set_text(&trf(
                    "yanklog is already up to date ({APP_VERSION}).",
                    &[("APP_VERSION", &APP_VERSION)],
                ));
                glib::ControlFlow::Break
            }
            Ok(UpdateStatusResult::Disabled) => {
                if is_flatpak_build() {
                    flatpak_update::show_status(&update_window, &status, &install_button);
                } else if is_snap_build() {
                    status.set_text(tr("Updates are managed by Snap."));
                } else {
                    status.set_text(tr("Updates are disabled for yanklog dev builds."));
                }
                glib::ControlFlow::Break
            }
            Ok(UpdateStatusResult::Failed(err)) => {
                status.set_text(&trf("Update check failed:\n\n{err}", &[("err", &err)]));
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                status.set_text(tr("Update check failed."));
                glib::ControlFlow::Break
            }
        }
    });
}

fn relaunch_after_update(window: &gtk::ApplicationWindow) -> Result<(), String> {
    let launcher =
        linux_launcher_path().ok_or_else(|| tr("Could not resolve app path").to_string())?;
    let current_pid = std::process::id().to_string();
    Command::new("sh")
        .arg("-c")
        .arg("while kill -0 \"$2\" 2>/dev/null; do sleep 0.1; done; exec \"$1\"")
        .arg("yanklog-relaunch")
        .arg(&launcher)
        .arg(current_pid)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| trf("Failed to relaunch yanklog: {err}", &[("err", &err)]))?;

    if let Some(app) = window.application() {
        app.quit();
    } else {
        window.close();
    }
    std::process::exit(0);
}

fn linux_launcher_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
}

fn set_launch_at_startup(profile: &Profile, enabled: bool) -> Result<(), String> {
    if is_flatpak_build() {
        return Err(tr("Startup registration is managed outside the Flatpak sandbox.").to_string());
    }

    let config_home = if is_snap_build() {
        // snapd starts the entry it finds here at login, matched by the `autostart` name
        // in snapcraft.yaml. The snap cannot write to the real autostart folder.
        std::env::var_os("SNAP_USER_DATA").map(|data| PathBuf::from(data).join(".config"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
    };
    let config_home =
        config_home.ok_or_else(|| tr("Could not resolve config directory").to_string())?;
    let autostart_dir = config_home.join("autostart");
    let desktop_file = autostart_dir.join(if profile.dev {
        "com.yanklog.dev.autostart.desktop"
    } else {
        "com.yanklog.app.autostart.desktop"
    });

    if !enabled {
        if desktop_file.exists() {
            std::fs::remove_file(&desktop_file)
                .map_err(|err| trf("Could not remove startup entry: {err}", &[("err", &err)]))?;
        }
        return Ok(());
    }

    let launcher =
        linux_launcher_path().ok_or_else(|| tr("Could not resolve app path").to_string())?;
    std::fs::create_dir_all(&autostart_dir).map_err(|err| {
        trf(
            "Could not create startup directory: {err}",
            &[("err", &err)],
        )
    })?;
    let name = profile.display_name();
    let exec = desktop_exec_quote(&launcher);
    let content = format!(
        "[Desktop Entry]\nType=Application\nName={name}\nName[vi]={name}\nComment=Start {name} at login\nComment[vi]=Khởi động {name} cùng hệ thống\nExec={exec} --background\nIcon=com.yanklog.app\nTerminal=false\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n"
    );
    std::fs::write(&desktop_file, content)
        .map_err(|err| trf("Could not write startup entry: {err}", &[("err", &err)]))?;
    Ok(())
}

fn request_flatpak_launch_at_startup(
    enabled: bool,
    on_complete: impl FnOnce(Result<bool, String>) + 'static,
) {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let result = async_io::block_on(async move {
            let request = Background::request()
                .reason(tr("Start yanklog at login to monitor your clipboard."))
                .auto_start(enabled)
                .command(["yanklog", "--background"])
                .send()
                .await
                .map_err(|error| {
                    trf(
                        "Could not request startup permission: {error}",
                        &[("error", &error)],
                    )
                })?;
            let response = request.response().map_err(|error| {
                trf(
                    "Startup permission request failed: {error}",
                    &[("error", &error)],
                )
            })?;
            Ok(response.auto_start())
        });
        let _ = sender.send(result);
    });

    let mut on_complete = Some(on_complete);
    glib::timeout_add_local(Duration::from_millis(100), move || {
        match receiver.try_recv() {
            Ok(result) => {
                if let Some(on_complete) = on_complete.take() {
                    on_complete(result);
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(on_complete) = on_complete.take() {
                    on_complete(Err(
                        tr("Startup permission request stopped unexpectedly.").to_string()
                    ));
                }
                glib::ControlFlow::Break
            }
        }
    });
}

fn desktop_exec_quote(path: &Path) -> String {
    let escaped = path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{escaped}\"")
}

#[derive(Debug, Clone)]
enum TrayCommand {
    Show,
    QuickPick,
    SwitchProfile(String),
    CheckUpdate,
    Settings,
    PauseFor(Option<u64>),
    PauseUntilTomorrow,
    Resume,
    Quit,
}

#[derive(Debug)]
struct YanklogTray {
    sender: mpsc::Sender<TrayCommand>,
    /// The menu entry for an update, if there is one.
    update_label: Option<String>,
    pause_state: Arc<PauseState>,
    profiles: Arc<Mutex<ProfileList>>,
}

impl ksni::Tray for YanklogTray {
    fn id(&self) -> String {
        "yanklog".to_string()
    }

    fn title(&self) -> String {
        if self.pause_state.is_paused() {
            tr("yanklog · monitoring paused").to_string()
        } else {
            "yanklog".to_string()
        }
    }

    fn icon_name(&self) -> String {
        String::new()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let paused = self.pause_state.is_paused();
        vec![yanklog_tray_icon(32, paused), yanklog_tray_icon(64, paused)]
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let mut items: Vec<ksni::MenuItem<Self>> = vec![
            StandardItem {
                label: tr("Show yanklog").into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.sender.send(TrayCommand::Show);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: tr("Quick Pick").into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.sender.send(TrayCommand::QuickPick);
                }),
                ..Default::default()
            }
            .into(),
        ];

        let profiles = self.profiles.lock().ok().map(|list| list.clone());
        if let Some(profiles) = profiles.filter(|profiles| profiles.items.len() > 1) {
            let selected = profiles.active_index();
            let (ids, names): (Vec<_>, Vec<_>) = profiles
                .items
                .into_iter()
                .map(|item| (item.id, item.name))
                .unzip();
            items.push(
                SubMenu {
                    label: tr("Profile").into(),
                    submenu: vec![RadioGroup {
                        selected,
                        select: Box::new(move |tray: &mut Self, index| {
                            if let Some(id) = ids.get(index) {
                                let _ = tray.sender.send(TrayCommand::SwitchProfile(id.clone()));
                            }
                        }),
                        options: names
                            .iter()
                            .map(|name| RadioItem {
                                label: menu_label(name),
                                ..Default::default()
                            })
                            .collect(),
                    }
                    .into()],
                    ..Default::default()
                }
                .into(),
            );
        }

        if self.pause_state.is_paused() {
            items.push(
                StandardItem {
                    label: tr("Resume Monitoring").into(),
                    activate: Box::new(|tray: &mut Self| {
                        let _ = tray.sender.send(TrayCommand::Resume);
                    }),
                    ..Default::default()
                }
                .into(),
            );
        } else {
            items.push(
                SubMenu {
                    label: tr("Pause Monitoring").into(),
                    submenu: vec![
                        StandardItem {
                            label: tr("15 minutes").into(),
                            activate: Box::new(|tray: &mut Self| {
                                let _ = tray.sender.send(TrayCommand::PauseFor(Some(15 * 60)));
                            }),
                            ..Default::default()
                        }
                        .into(),
                        StandardItem {
                            label: tr("1 hour").into(),
                            activate: Box::new(|tray: &mut Self| {
                                let _ = tray.sender.send(TrayCommand::PauseFor(Some(60 * 60)));
                            }),
                            ..Default::default()
                        }
                        .into(),
                        StandardItem {
                            label: tr("Until tomorrow").into(),
                            activate: Box::new(|tray: &mut Self| {
                                let _ = tray.sender.send(TrayCommand::PauseUntilTomorrow);
                            }),
                            ..Default::default()
                        }
                        .into(),
                        StandardItem {
                            label: tr("Indefinitely").into(),
                            activate: Box::new(|tray: &mut Self| {
                                let _ = tray.sender.send(TrayCommand::PauseFor(None));
                            }),
                            ..Default::default()
                        }
                        .into(),
                    ],
                    ..Default::default()
                }
                .into(),
            );
        }

        if let Some(label) = &self.update_label {
            items.push(
                StandardItem {
                    label: label.clone(),
                    activate: Box::new(|tray: &mut Self| {
                        let _ = tray.sender.send(TrayCommand::CheckUpdate);
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }

        if !is_sandboxed_build() {
            items.push(
                StandardItem {
                    label: tr("Check for update").into(),
                    activate: Box::new(|tray: &mut Self| {
                        let _ = tray.sender.send(TrayCommand::CheckUpdate);
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }

        items.extend([
            StandardItem {
                label: tr("Settings").into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.sender.send(TrayCommand::Settings);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: tr("Quit").into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.sender.send(TrayCommand::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]);
        items
    }
}

fn yanklog_tray_icon(size: i32, paused: bool) -> ksni::Icon {
    let size = size.max(16);
    let mut data = vec![0_u8; (size * size * 4) as usize];
    let scale = size as f32 / 64.0;

    fill_rounded_rect(
        &mut data,
        size,
        rect(22.0, 13.0, 36.0, 44.0, scale),
        if paused {
            (110, 110, 110, 100)
        } else {
            (102, 102, 241, 100)
        },
        radius(5.0, scale),
    );
    fill_rounded_rect(
        &mut data,
        size,
        rect(14.0, 8.0, 36.0, 44.0, scale),
        if paused {
            (130, 130, 130, 180)
        } else {
            (102, 102, 241, 180)
        },
        radius(5.0, scale),
    );
    fill_rounded_rect(
        &mut data,
        size,
        rect(6.0, 3.0, 36.0, 44.0, scale),
        (255, 255, 255, 255),
        radius(5.0, scale),
    );
    stroke_rounded_rect(
        &mut data,
        size,
        rect(6.0, 3.0, 36.0, 44.0, scale),
        if paused {
            (120, 120, 120, 255)
        } else {
            (102, 102, 241, 255)
        },
        radius(5.0, scale),
        line_width(3.0, scale),
    );
    fill_rounded_rect(
        &mut data,
        size,
        rect(12.0, 15.0, 24.0, 4.0, scale),
        if paused {
            (120, 120, 120, 255)
        } else {
            (102, 102, 241, 255)
        },
        radius(2.0, scale),
    );
    fill_rounded_rect(
        &mut data,
        size,
        rect(12.0, 24.0, 24.0, 4.0, scale),
        if paused {
            (170, 170, 170, 255)
        } else {
            (165, 180, 252, 255)
        },
        radius(2.0, scale),
    );
    fill_rounded_rect(
        &mut data,
        size,
        rect(12.0, 33.0, 17.0, 4.0, scale),
        if paused {
            (170, 170, 170, 255)
        } else {
            (165, 180, 252, 255)
        },
        radius(2.0, scale),
    );

    ksni::Icon {
        width: size,
        height: size,
        data,
    }
}

#[derive(Clone, Copy)]
struct IconRect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

fn rect(x: f32, y: f32, width: f32, height: f32, scale: f32) -> IconRect {
    IconRect {
        x: (x * scale).round() as i32,
        y: (y * scale).round() as i32,
        width: (width * scale).round().max(1.0) as i32,
        height: (height * scale).round().max(1.0) as i32,
    }
}

fn radius(value: f32, scale: f32) -> i32 {
    (value * scale).round().max(1.0) as i32
}

fn line_width(value: f32, scale: f32) -> i32 {
    (value * scale).round().max(1.0) as i32
}

fn fill_rounded_rect(
    data: &mut [u8],
    size: i32,
    rect: IconRect,
    color: (u8, u8, u8, u8),
    radius: i32,
) {
    for y in rect.y..(rect.y + rect.height) {
        for x in rect.x..(rect.x + rect.width) {
            if is_inside_rounded_rect(x, y, rect, radius) {
                blend_icon_pixel(data, size, x, y, color);
            }
        }
    }
}

fn stroke_rounded_rect(
    data: &mut [u8],
    size: i32,
    rect: IconRect,
    color: (u8, u8, u8, u8),
    radius: i32,
    width: i32,
) {
    let inner = IconRect {
        x: rect.x + width,
        y: rect.y + width,
        width: rect.width - (width * 2),
        height: rect.height - (width * 2),
    };
    for y in rect.y..(rect.y + rect.height) {
        for x in rect.x..(rect.x + rect.width) {
            if !is_inside_rounded_rect(x, y, rect, radius) {
                continue;
            }
            let inside_inner = inner.width > 0
                && inner.height > 0
                && is_inside_rounded_rect(x, y, inner, radius - width);
            if !inside_inner {
                blend_icon_pixel(data, size, x, y, color);
            }
        }
    }
}

fn is_inside_rounded_rect(x: i32, y: i32, rect: IconRect, radius: i32) -> bool {
    if x < rect.x || y < rect.y || x >= rect.x + rect.width || y >= rect.y + rect.height {
        return false;
    }
    if rect.width <= 0 || rect.height <= 0 {
        return false;
    }

    let radius = radius
        .max(0)
        .min((rect.width.saturating_sub(1)) / 2)
        .min((rect.height.saturating_sub(1)) / 2);
    if radius == 0 {
        return true;
    }
    let left = rect.x + radius;
    let right = rect.x + rect.width - radius - 1;
    let top = rect.y + radius;
    let bottom = rect.y + rect.height - radius - 1;

    let corner_x = x.clamp(left, right);
    let corner_y = y.clamp(top, bottom);
    let dx = x - corner_x;
    let dy = y - corner_y;
    dx * dx + dy * dy <= radius * radius
}

fn blend_icon_pixel(data: &mut [u8], size: i32, x: i32, y: i32, color: (u8, u8, u8, u8)) {
    if x < 0 || y < 0 || x >= size || y >= size {
        return;
    }
    let index = ((y * size + x) * 4) as usize;
    let (red, green, blue, alpha) = color;
    let source_alpha = alpha as f32 / 255.0;
    let dest_alpha = data[index] as f32 / 255.0;
    let out_alpha = source_alpha + dest_alpha * (1.0 - source_alpha);
    if out_alpha <= f32::EPSILON {
        return;
    }

    data[index] = (out_alpha * 255.0).round() as u8;
    data[index + 1] = ((red as f32 * source_alpha
        + data[index + 1] as f32 * dest_alpha * (1.0 - source_alpha))
        / out_alpha)
        .round() as u8;
    data[index + 2] = ((green as f32 * source_alpha
        + data[index + 2] as f32 * dest_alpha * (1.0 - source_alpha))
        / out_alpha)
        .round() as u8;
    data[index + 3] = ((blue as f32 * source_alpha
        + data[index + 3] as f32 * dest_alpha * (1.0 - source_alpha))
        / out_alpha)
        .round() as u8;
}

struct AppState {
    database: Arc<Mutex<Database>>,
    config: Arc<Mutex<Config>>,
    monitor: Arc<ClipboardMonitor>,
    history_revision: Arc<AtomicU64>,
    list: gtk::ListBox,
    row_keys: Rc<RefCell<Vec<String>>>,
    search_entry: gtk::SearchEntry,
    status_label: gtk::Label,
    result_label: gtk::Label,
    previous_button: gtk::Button,
    next_button: gtk::Button,
    page_offset: Rc<Cell<usize>>,
    search_debounce: Rc<Cell<u64>>,
    last_deleted: Rc<RefCell<Option<yanklog_core::ClipboardEntry>>>,
    undo_button: gtk::Button,
    profiles: ProfileSwitcher,
}

type HistoryPage = (Vec<yanklog_core::ClipboardEntry>, usize, usize);

/// One page of history as `(entries, total, offset)`, with the offset clamped to the last page.
fn load_history_page(state: &AppState, query: &str) -> Result<HistoryPage, String> {
    let database = state
        .database
        .lock()
        .map_err(|_| tr("the database is unavailable").to_string())?;
    let total = if query.is_empty() {
        database.count_entries()
    } else {
        database.count_search_history(query)
    }
    .map_err(|error| error.to_string())?;
    let offset = if total == 0 {
        0
    } else {
        state
            .page_offset
            .get()
            .min(((total - 1) / HISTORY_PAGE_SIZE) * HISTORY_PAGE_SIZE)
    };
    state.page_offset.set(offset);
    let entries = if query.is_empty() {
        database.get_history_page(HISTORY_PAGE_SIZE, offset)
    } else {
        database.search_history_page(query, HISTORY_PAGE_SIZE, offset)
    }
    .map_err(|error| error.to_string())?;
    Ok((entries, total, offset))
}

/// What one row of the history list shows.
enum RowSpec {
    Header(&'static str),
    Entry(yanklog_core::ClipboardEntry),
    Message(String),
}

impl RowSpec {
    /// Changes whenever the row would look different, so unchanged rows are kept.
    fn key(&self, preview_limit: usize) -> String {
        match self {
            RowSpec::Header(title) => format!("header:{title}"),
            RowSpec::Message(message) => format!("message:{message}"),
            RowSpec::Entry(entry) => format!(
                "entry:{}:{}:{}:{}:{preview_limit}",
                entry.id,
                entry.is_favorite,
                entry.timestamp,
                i18n::format_timestamp(&entry.timestamp)
            ),
        }
    }
}

fn refresh_entries(state: &AppState, query: Option<String>) {
    let query = query.unwrap_or_default();
    let query = query.trim();
    let preview_limit = state
        .config
        .lock()
        .map(|config| config.max_preview_length)
        .unwrap_or(160);

    let specs: Vec<RowSpec> = match load_history_page(state, query) {
        Ok((entries, total, offset)) => {
            state.previous_button.set_sensitive(offset > 0);
            state
                .next_button
                .set_sensitive(offset.saturating_add(entries.len()) < total);
            let result_text = if total <= HISTORY_PAGE_SIZE {
                trf(
                    if total == 1 {
                        "{count} item"
                    } else {
                        "{count} items"
                    },
                    &[("count", &total)],
                )
            } else {
                trf(
                    "{first}–{last} of {total}",
                    &[
                        ("first", &(offset + 1)),
                        ("last", &offset.saturating_add(entries.len())),
                        ("total", &total),
                    ],
                )
            };
            state.result_label.set_text(&result_text);

            if entries.is_empty() {
                vec![RowSpec::Message(
                    if query.is_empty() {
                        tr("No clipboard history yet")
                    } else {
                        tr("No matching clipboard items")
                    }
                    .to_string(),
                )]
            } else {
                let today = chrono::Local::now().date_naive();
                let mut specs = Vec::with_capacity(entries.len() + 4);
                let mut current_section = "";
                for entry in entries {
                    let section = section_title(entry.is_favorite, &entry.timestamp, today);
                    if section != current_section {
                        current_section = section;
                        specs.push(RowSpec::Header(section));
                    }
                    specs.push(RowSpec::Entry(entry));
                }
                specs
            }
        }
        Err(error) => {
            state.previous_button.set_sensitive(false);
            state.next_button.set_sensitive(false);
            state.result_label.set_text("");
            show_status(
                &state.status_label,
                &trf("Could not read history: {error}", &[("error", &error)]),
            );
            vec![RowSpec::Message(
                tr("Clipboard history is unavailable").to_string(),
            )]
        }
    };

    // Replace only the rows that changed; the rest keep their place and selection.
    let new_keys: Vec<String> = specs.iter().map(|spec| spec.key(preview_limit)).collect();
    let (prefix, removed, inserted) = diff_rows(&state.row_keys.borrow(), &new_keys);
    for _ in 0..removed {
        if let Some(row) = state.list.row_at_index(prefix as i32) {
            state.list.remove(&row);
        }
    }
    for (offset, spec) in specs.iter().skip(prefix).take(inserted).enumerate() {
        let row = match spec {
            RowSpec::Header(title) => section_header_row(title),
            RowSpec::Message(message) => message_row(message),
            RowSpec::Entry(entry) => history_row(state, entry, preview_limit),
        };
        state.list.insert(&row, (prefix + offset) as i32);
    }
    state.row_keys.replace(new_keys);
}

fn message_row(message: &str) -> gtk::ListBoxRow {
    let label = gtk::Label::new(Some(message));
    label.add_css_class("empty-state");
    label.set_margin_top(120);
    label.set_margin_bottom(120);
    let row = gtk::ListBoxRow::new();
    row.add_css_class("section-row");
    row.set_selectable(false);
    row.set_activatable(false);
    row.set_child(Some(&label));
    row
}

fn database_data_version(state: &AppState) -> Option<i64> {
    state
        .database
        .lock()
        .ok()
        .and_then(|database| database.data_version().ok())
}

fn section_header_row(title: &str) -> gtk::ListBoxRow {
    let label = gtk::Label::new(Some(&title.to_uppercase()));
    label.set_xalign(0.0);
    label.set_margin_top(12);
    label.set_margin_bottom(4);
    label.set_margin_start(10);
    label.add_css_class("section-title");
    let row = gtk::ListBoxRow::new();
    row.add_css_class("section-row");
    row.set_selectable(false);
    row.set_activatable(false);
    row.set_child(Some(&label));
    row
}

fn icon_action_button(icon_name: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon_name);
    button.set_tooltip_text(Some(tooltip));
    button.add_css_class("entry-action");
    button
}

/// Copies an entry and tells the monitor, which would otherwise record the app's
/// own copy as a new clipboard change.
fn copy_entry(monitor: Option<&ClipboardMonitor>, entry: &ClipboardEntry) -> bool {
    if entry.content_type == "image" {
        let Some(png) = entry.image_data.as_deref() else {
            return false;
        };
        if uses_system_clipboard() {
            if let Some(monitor) = monitor {
                return monitor.copy_png(png);
            }
        }
        return crate::focus_capture::set_png(png);
    }

    if !set_clipboard_text(&entry.content) {
        return false;
    }
    if let Some(monitor) = monitor {
        monitor.update_last_content(&entry.content);
    }
    true
}

fn image_summary(entry: &ClipboardEntry) -> String {
    match entry.image_dimensions() {
        Some((width, height)) => trf(
            "Image · {width}×{height}",
            &[("width", &width), ("height", &height)],
        ),
        None => tr("Image").to_string(),
    }
}

fn entry_summary(entry: &ClipboardEntry) -> String {
    if entry.content_type == "image" {
        image_summary(entry)
    } else {
        content_summary(&entry.content)
    }
}

fn entry_preview(entry: &ClipboardEntry, limit: usize) -> String {
    if entry.content_type == "image" {
        image_summary(entry)
    } else {
        truncate_preview(&entry.content, limit)
    }
}

fn entry_thumbnail_texture(entry: &ClipboardEntry) -> Option<gtk::gdk::Texture> {
    let png = glib::Bytes::from_owned(entry.image_thumb.clone()?);
    let stream = gtk::gio::MemoryInputStream::from_bytes(&png);
    let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        40,
        32,
        true,
        gtk::gio::Cancellable::NONE,
    )
    .ok()?;
    Some(gtk::gdk::Texture::for_pixbuf(&pixbuf))
}

fn entry_thumbnail(entry: &ClipboardEntry) -> Option<gtk::Image> {
    let thumbnail = gtk::Image::from_paintable(Some(&entry_thumbnail_texture(entry)?));
    thumbnail.set_pixel_size(32);
    Some(thumbnail)
}

fn png_texture(png: Arc<[u8]>) -> Option<gtk::gdk::Texture> {
    gtk::gdk::Texture::from_bytes(&glib::Bytes::from_owned(png)).ok()
}

fn history_row(
    state: &AppState,
    entry: &yanklog_core::ClipboardEntry,
    preview_limit: usize,
) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    row.add_css_class("history-row");
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row_box.set_margin_top(6);
    row_box.set_margin_bottom(6);
    row_box.set_margin_start(10);
    row_box.set_margin_end(8);

    let pin_mark = gtk::Image::from_icon_name("view-pin-symbolic");
    pin_mark.add_css_class("pin-mark");
    pin_mark.set_opacity(if entry.is_favorite { 1.0 } else { 0.0 });

    let preview = gtk::Label::new(Some(&entry_preview(entry, preview_limit)));
    preview.set_xalign(0.0);
    preview.set_hexpand(true);
    preview.set_single_line_mode(true);
    preview.set_ellipsize(gtk::pango::EllipsizeMode::End);
    preview.add_css_class("row-preview");

    let time = gtk::Label::new(Some(&i18n::format_timestamp(&entry.timestamp)));
    time.add_css_class("row-meta");

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    actions.add_css_class("entry-actions");
    actions.set_valign(gtk::Align::Center);
    let pin_button = icon_action_button(
        "view-pin-symbolic",
        if entry.is_favorite {
            tr("Unpin")
        } else {
            tr("Pin")
        },
    );
    let detail_button = icon_action_button("view-reveal-symbolic", tr("Preview"));
    let delete_button = icon_action_button("user-trash-symbolic", tr("Delete"));

    {
        let action_state = state.clone_for_callbacks();
        let entry_id = entry.id;
        let was_favorite = entry.is_favorite;
        pin_button.connect_clicked(move |_| {
            if let Ok(database) = action_state.database.lock() {
                let _ = database.toggle_favorite(entry_id);
            }
            refresh_with_current_query(&action_state);
            show_status(
                &action_state.status_label,
                if was_favorite {
                    tr("Entry unpinned")
                } else {
                    tr("Entry pinned")
                },
            );
        });
    }

    {
        let action_state = state.clone_for_callbacks();
        let entry_id = entry.id;
        detail_button.connect_clicked(move |_| {
            if let Some(entry) = action_state.history_entry(entry_id) {
                show_entry_detail_window(&entry, action_state.clone_for_callbacks());
            }
        });
    }

    {
        let action_state = state.clone_for_callbacks();
        let entry_id = entry.id;
        delete_button.connect_clicked(move |_| {
            if let Some(entry) = action_state.history_entry(entry_id) {
                delete_entry_with_undo(&action_state, entry);
            }
        });
    }

    let preview_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    preview_box.set_hexpand(true);
    if let Some(thumbnail) = entry_thumbnail(entry) {
        preview_box.append(&thumbnail);
    }
    preview_box.append(&preview);

    {
        let action_state = state.clone_for_callbacks();
        let entry_id = entry.id;
        let gesture = gtk::GestureClick::new();
        gesture.connect_released(move |_, _, _, _| {
            if let Some(entry) = action_state.history_entry(entry_id) {
                if copy_entry(Some(&action_state.monitor), &entry) {
                    show_status(&action_state.status_label, tr("Copied to clipboard"));
                }
            }
        });
        preview_box.add_controller(gesture);
    }

    actions.append(&pin_button);
    actions.append(&detail_button);
    actions.append(&delete_button);
    row_box.append(&pin_mark);
    row_box.append(&preview_box);
    row_box.append(&time);
    row_box.append(&actions);
    row.set_child(Some(&row_box));
    row
}

impl AppState {
    fn history_entry(&self, id: i64) -> Option<ClipboardEntry> {
        self.database.lock().ok()?.get_entry(id).ok().flatten()
    }

    fn clone_for_callbacks(&self) -> Self {
        Self {
            database: Arc::clone(&self.database),
            config: Arc::clone(&self.config),
            monitor: Arc::clone(&self.monitor),
            history_revision: Arc::clone(&self.history_revision),
            list: self.list.clone(),
            row_keys: Rc::clone(&self.row_keys),
            search_entry: self.search_entry.clone(),
            status_label: self.status_label.clone(),
            result_label: self.result_label.clone(),
            previous_button: self.previous_button.clone(),
            next_button: self.next_button.clone(),
            page_offset: Rc::clone(&self.page_offset),
            search_debounce: Rc::clone(&self.search_debounce),
            last_deleted: Rc::clone(&self.last_deleted),
            undo_button: self.undo_button.clone(),
            profiles: self.profiles.clone(),
        }
    }
}

fn delete_entry_with_undo(state: &AppState, entry: yanklog_core::ClipboardEntry) {
    let deleted = state
        .database
        .lock()
        .map(|database| database.delete_entry(entry.id).is_ok())
        .unwrap_or(false);
    if !deleted {
        show_status(&state.status_label, tr("Could not delete entry"));
        return;
    }

    state.last_deleted.replace(Some(entry));
    state.undo_button.set_visible(true);
    refresh_with_current_query(state);
    show_status(&state.status_label, tr("Entry deleted"));
}

fn restore_last_deleted(state: &AppState) {
    let Some(entry) = state.last_deleted.borrow_mut().take() else {
        state.undo_button.set_visible(false);
        return;
    };
    let restored = state
        .database
        .lock()
        .map(|database| database.restore_entry(&entry).is_ok())
        .unwrap_or(false);
    if restored {
        state.undo_button.set_visible(false);
        state.page_offset.set(0);
        refresh_with_current_query(state);
        show_status(&state.status_label, tr("Entry restored"));
    } else {
        state.last_deleted.replace(Some(entry));
        show_status(&state.status_label, tr("Could not restore entry"));
    }
}

fn show_clear_history_confirmation(parent: &gtk::ApplicationWindow, state: AppState) {
    let (total, unpinned) = state
        .database
        .lock()
        .map(|database| {
            (
                database.count_entries().unwrap_or_default(),
                database.count_unpinned_entries().unwrap_or_default(),
            )
        })
        .unwrap_or_default();
    if total == 0 {
        show_status(
            &state.status_label,
            tr("Clipboard history is already empty"),
        );
        return;
    }

    let dialog = gtk::Window::builder()
        .title(tr("Clear clipboard history?"))
        .modal(true)
        .transient_for(parent)
        .default_width(440)
        .build();
    let title = gtk::Label::new(Some(tr("Clear clipboard history?")));
    title.set_xalign(0.0);
    title.add_css_class("dialog-title");
    let message = gtk::Label::new(Some(&trf(
        if total == 1 {
            "This affects {total} saved item. You can keep pinned items, but clearing cannot be undone."
        } else {
            "This affects {total} saved items. You can keep pinned items, but clearing cannot be undone."
        },
        &[("total", &total)],
    )));
    message.set_xalign(0.0);
    message.set_wrap(true);
    message.add_css_class("settings-note");

    let cancel_button = gtk::Button::with_label(tr("Cancel"));
    let keep_pinned_button = gtk::Button::with_label(&trf(
        "Clear {unpinned} unpinned",
        &[("unpinned", &unpinned)],
    ));
    keep_pinned_button.set_sensitive(unpinned > 0);
    let clear_all_button = gtk::Button::with_label(&trf("Clear all {total}", &[("total", &total)]));
    clear_all_button.add_css_class("destructive-action");

    {
        let dialog = dialog.clone();
        cancel_button.connect_clicked(move |_| dialog.close());
    }
    {
        let dialog = dialog.clone();
        let state = state.clone_for_callbacks();
        keep_pinned_button.connect_clicked(move |_| {
            let deleted = state
                .database
                .lock()
                .ok()
                .and_then(|database| database.clear_unpinned_history().ok())
                .unwrap_or_default();
            state.page_offset.set(0);
            refresh_with_current_query(&state);
            show_status(
                &state.status_label,
                &trf("Cleared {deleted} unpinned items", &[("deleted", &deleted)]),
            );
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        let state = state.clone_for_callbacks();
        clear_all_button.connect_clicked(move |_| {
            if let Ok(database) = state.database.lock() {
                let _ = database.clear_history();
            }
            state.page_offset.set(0);
            refresh_with_current_query(&state);
            show_status(&state.status_label, tr("Clipboard history cleared"));
            dialog.close();
        });
    }

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    actions.append(&cancel_button);
    actions.append(&keep_pinned_button);
    actions.append(&clear_all_button);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.append(&title);
    content.append(&message);
    content.append(&actions);
    dialog.set_child(Some(&content));
    dialog.present();
}

fn show_status(label: &gtk::Label, message: &str) {
    label.set_text(message);
    let label = label.clone();
    let message = message.to_string();
    glib::timeout_add_seconds_local(2, move || {
        if label.text().as_str() == message {
            label.set_text("");
        }
        glib::ControlFlow::Break
    });
}

fn refresh_with_current_query(state: &AppState) {
    let query = state.search_entry.text().to_string();
    refresh_entries(state, if query.is_empty() { None } else { Some(query) });
}

fn show_entry_detail_window(entry: &yanklog_core::ClipboardEntry, state: AppState) {
    let window = gtk::Window::builder()
        .title(tr("Preview"))
        .default_width(620)
        .default_height(500)
        .decorated(true)
        .build();

    let title = gtk::Label::new(Some(tr("Preview")));
    title.set_xalign(0.0);
    title.add_css_class("dialog-title");

    let meta = gtk::Label::new(Some(&format!(
        "{} · {}{}",
        i18n::format_timestamp(&entry.timestamp),
        entry_summary(entry),
        if entry.is_favorite {
            tr(" · Pinned")
        } else {
            ""
        }
    )));
    meta.set_xalign(0.0);
    meta.add_css_class("row-meta");

    let text = gtk::TextView::new();
    text.set_editable(false);
    text.set_monospace(true);
    text.set_wrap_mode(gtk::WrapMode::WordChar);
    text.set_top_margin(12);
    text.set_bottom_margin(12);
    text.set_left_margin(14);
    text.set_right_margin(14);
    let scroller = gtk::ScrolledWindow::builder().vexpand(true).build();
    if entry.content_type == "image" {
        let picture = gtk::Picture::new();
        let texture = entry.image_data.clone().and_then(png_texture);
        picture.set_paintable(texture.as_ref());
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Never);
        scroller.set_child(Some(&picture));
    } else {
        text.buffer().set_text(&entry.content);
        scroller.set_child(Some(&text));
    }
    scroller.add_css_class("settings-card");

    let copy_button = gtk::Button::with_label(tr("Copy"));
    copy_button.add_css_class("suggested-action");
    let pin_button = gtk::Button::with_label(if entry.is_favorite {
        tr("Unpin")
    } else {
        tr("Pin")
    });
    let delete_button = gtk::Button::with_label(tr("Delete"));
    delete_button.add_css_class("destructive-action");
    let close_button = gtk::Button::with_label(tr("Done"));

    {
        let state = state.clone_for_callbacks();
        let entry = entry.clone();
        let window = window.clone();
        copy_button.connect_clicked(move |_| {
            if copy_entry(Some(&state.monitor), &entry) {
                show_status(&state.status_label, tr("Copied to clipboard"));
            }
            window.close();
        });
    }

    {
        let state = state.clone_for_callbacks();
        let entry_id = entry.id;
        let was_favorite = entry.is_favorite;
        let window = window.clone();
        pin_button.connect_clicked(move |_| {
            if let Ok(database) = state.database.lock() {
                let _ = database.toggle_favorite(entry_id);
            }
            refresh_with_current_query(&state);
            show_status(
                &state.status_label,
                if was_favorite {
                    tr("Entry unpinned")
                } else {
                    tr("Entry pinned")
                },
            );
            window.close();
        });
    }

    {
        let state = state.clone_for_callbacks();
        let deleted_entry = entry.clone();
        let window = window.clone();
        delete_button.connect_clicked(move |_| {
            delete_entry_with_undo(&state, deleted_entry.clone());
            window.close();
        });
    }

    {
        let window = window.clone();
        close_button.connect_clicked(move |_| window.close());
    }

    let action_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    action_row.append(&pin_button);
    action_row.append(&delete_button);
    action_row.append(&spacer);
    action_row.append(&close_button);
    action_row.append(&copy_button);

    let heading = gtk::Box::new(gtk::Orientation::Vertical, 3);
    heading.append(&title);
    heading.append(&meta);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 14);
    content.add_css_class("app-root");
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.append(&heading);
    content.append(&scroller);
    content.append(&action_row);

    window.set_child(Some(&content));
    window.present();
}

/// Notes when the clipboard's owner marks its content as a secret. GDK reports
/// clipboard changes on the main thread, so the capture thread reads the result.
fn watch_clipboard_secret_hint(secret_hint: Arc<SecretHint>) {
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };
    let clipboard = display.clipboard();
    let update_hint = move |clipboard: &gtk::gdk::Clipboard| {
        if clipboard.formats().contain_mime_type(PASSWORD_MANAGER_HINT) {
            secret_hint.mark();
        }
    };
    update_hint(&clipboard);
    clipboard.connect_changed(update_hint);
}

fn start_clipboard_monitor(
    database: Arc<Mutex<Database>>,
    monitor: Arc<ClipboardMonitor>,
    config: Arc<Mutex<Config>>,
    pause_state: Arc<PauseState>,
    secret_hint: Arc<SecretHint>,
    history_revision: Arc<AtomicU64>,
) {
    thread::spawn(move || loop {
        // Read the settings on every pass so changes apply without a restart.
        let (poll_interval, save_images) = config
            .lock()
            .map(|config| (config.poll_interval_ms, config.save_images))
            .unwrap_or((500, true));
        let poll_interval = Duration::from_millis(poll_interval.max(100));

        let poll_started = Instant::now();
        if pause_state.is_paused() || secret_hint.is_recent() {
            // Track skipped copies without encoding them or saving them later.
            monitor.mark_current_as_seen(save_images);
            thread::sleep(poll_interval);
            continue;
        }

        if let Some(content) = monitor.poll(save_images) {
            // Give the main thread a moment to report a password-manager hint for this change.
            thread::sleep(Duration::from_millis(300));
            if !pause_state.is_paused() && !secret_hint.seen_since(poll_started) {
                record_clipboard(&database, &config, &history_revision, &content);
            }
        }
        thread::sleep(poll_interval);
    });
}

/// Saves a clipboard change if allowed, then applies the history limits.
fn record_clipboard(
    database: &Mutex<Database>,
    config: &Mutex<Config>,
    history_revision: &AtomicU64,
    content: &ClipboardContent,
) {
    // Lock the database before reading the settings: switching profiles replaces both.
    let Ok(database) = database.lock() else {
        return;
    };
    let config = config
        .lock()
        .map(|config| config.clone())
        .unwrap_or_default();
    let should_save = match content {
        ClipboardContent::Text(text) => !config.should_ignore_clipboard(text),
        ClipboardContent::Image(png) => config.save_images && png.len() <= MAX_IMAGE_BYTES,
    };
    if !should_save {
        return;
    }
    let result = match content {
        ClipboardContent::Text(text) => database.insert_entry(text, "text"),
        ClipboardContent::Image(png) => database.insert_image(png),
    };
    if result.is_ok() {
        if config.max_history_size > 0 {
            let _ = database.prune_old_entries(config.max_history_size);
        }
        let _ = database.clear_older_than_days(config.retention.max_age_days);
        history_revision.fetch_add(1, Ordering::SeqCst);
    }
}

/// Whether arboard can reach the clipboard here. When it cannot (GNOME Wayland
/// without X11), capture and copying go through GTK instead.
fn uses_system_clipboard() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(system_clipboard_available)
}

/// Puts text on the clipboard with whichever backend this session supports.
fn set_clipboard_text(text: &str) -> bool {
    if uses_system_clipboard() {
        copy_to_clipboard(text).is_ok()
    } else {
        crate::focus_capture::set_text(text)
    }
}

fn start_focus_capture(
    app: &adw::Application,
    poll_interval_ms: u64,
    database: Arc<Mutex<Database>>,
    monitor: Arc<ClipboardMonitor>,
    config: Arc<Mutex<Config>>,
    pause_state: Arc<PauseState>,
    history_revision: Arc<AtomicU64>,
) {
    let hooks = crate::focus_capture::Hooks {
        is_paused: Box::new(move || pause_state.is_paused()),
        save_images: Box::new({
            let config = Arc::clone(&config);
            move || {
                config
                    .lock()
                    .map(|config| config.save_images)
                    .unwrap_or(true)
            }
        }),
        accept: Box::new(move |content, record, new_offer| {
            let changed = match &content {
                ClipboardContent::Text(text) => monitor.observe(text),
                ClipboardContent::Image(png) => monitor.observe_png(png) || new_offer,
            };
            if changed && record {
                record_clipboard(&database, &config, &history_revision, &content);
            }
        }),
    };
    crate::focus_capture::start(app, Duration::from_millis(poll_interval_ms.max(250)), hooks);
}

/// What Quick Pick borrows from the running app, so it opens without unlocking the
/// database again and its changes show in the main window straight away.
#[derive(Clone)]
struct PickerShared {
    database: Arc<Mutex<Database>>,
    config: Arc<Mutex<Config>>,
    monitor: Arc<ClipboardMonitor>,
    history_revision: Arc<AtomicU64>,
}

fn picker_shared(state: &AppState) -> PickerShared {
    PickerShared {
        database: Arc::clone(&state.database),
        config: Arc::clone(&state.config),
        monitor: Arc::clone(&state.monitor),
        history_revision: Arc::clone(&state.history_revision),
    }
}

fn copy_picker_entry(
    window: &gtk::ApplicationWindow,
    monitor: Option<&ClipboardMonitor>,
    database: &Mutex<Database>,
    entry: &ClipboardEntry,
) {
    if entry.content_type != "image" {
        copy_entry(monitor, entry);
        return;
    }
    let full_entry = database
        .lock()
        .ok()
        .and_then(|database| database.get_entry(entry.id).ok().flatten());
    if full_entry.is_some_and(|entry| copy_entry(monitor, &entry)) && monitor.is_none() {
        if let Some(app) = window.application() {
            crate::focus_capture::keep_selection_alive(&app);
        }
    }
}

fn run_quick_picker() {
    let application = adw::Application::builder()
        .application_id(picker_app_id())
        // A snap must declare every name it owns, and the store reviews each by hand.
        // The picker closes on losing focus, so it does not need to be unique.
        .flags(if is_snap_build() {
            gtk::gio::ApplicationFlags::NON_UNIQUE
        } else {
            gtk::gio::ApplicationFlags::empty()
        })
        .build();
    application.connect_activate(|app| {
        show_quick_picker_window(app, None);
    });
    application.run_with_args(&["yanklog-picker"]);
}

fn show_quick_picker_window(app: &adw::Application, shared: Option<PickerShared>) {
    install_css();
    let (database, config, monitor, history_revision) = match shared {
        Some(shared) => {
            let config = shared
                .config
                .lock()
                .map(|config| config.clone())
                .unwrap_or_default();
            (
                shared.database,
                config,
                Some(shared.monitor),
                Some(shared.history_revision),
            )
        }
        None => {
            let profile = profile();
            let config = HistoryProfiles::load_config(&profile);
            apply_theme(&config);
            let id = ProfileList::load().active;
            let database =
                match thread::spawn(move || open_database_with_secure_key(&profile, &id, false))
                    .join()
                    .unwrap_or_else(|_| {
                        Err(tr("The database worker stopped unexpectedly.").to_string())
                    }) {
                    Ok(database) => Arc::new(Mutex::new(database)),
                    Err(err) => {
                        show_error_dialog(
                            None,
                            &trf("Failed to open yanklog database: {err}", &[("err", &err)]),
                        );
                        return;
                    }
                };
            (database, config, None, None)
        }
    };
    let config = Rc::new(config);
    let pinned_only = Rc::new(Cell::new(false));

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(tr("Quick Pick"))
        .default_width(QUICK_PICKER_WIDTH)
        .default_height(QUICK_PICKER_HEIGHT)
        .build();
    // An invisible title bar hides the window controls but keeps GTK's window shadow,
    // which an undecorated window would not get.
    let no_titlebar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    no_titlebar.set_visible(false);
    window.set_titlebar(Some(&no_titlebar));
    window.add_css_class("quick-picker-window");
    window.set_resizable(false);
    window.set_size_request(QUICK_PICKER_WIDTH, QUICK_PICKER_HEIGHT);
    window.set_opacity(config.keybindings.quick_pick_opacity.clamp(0.4, 1.0));

    let search_entry = gtk::SearchEntry::builder()
        .placeholder_text(tr("Search clipboard history"))
        .build();
    search_entry.set_hexpand(true);
    let all_toggle = gtk::ToggleButton::with_label(tr("All"));
    all_toggle.add_css_class("filter-toggle");
    all_toggle.set_focus_on_click(false);
    all_toggle.set_active(true);
    let pinned_toggle = gtk::ToggleButton::with_label(tr("Pinned"));
    pinned_toggle.add_css_class("filter-toggle");
    pinned_toggle.set_focus_on_click(false);
    pinned_toggle.set_group(Some(&all_toggle));
    let filter_box = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    filter_box.add_css_class("filter-box");
    filter_box.set_valign(gtk::Align::Center);
    filter_box.append(&all_toggle);
    filter_box.append(&pinned_toggle);
    let shortcut_help_button = gtk::Button::with_label("?");
    shortcut_help_button.set_tooltip_text(Some(tr("Quick picker shortcut setup")));
    shortcut_help_button.set_focus_on_click(false);
    shortcut_help_button.set_valign(gtk::Align::Center);

    let list = gtk::ListBox::new();
    list.add_css_class("history-list");
    list.add_css_class("picker-list");
    list.set_selection_mode(gtk::SelectionMode::Single);
    let empty = gtk::Label::new(None);
    empty.add_css_class("empty-state");
    empty.set_margin_top(80);
    empty.set_margin_bottom(80);
    list.set_placeholder(Some(&empty));
    let entries = Rc::new(RefCell::new(QuickPickerRows {
        empty,
        items: Vec::new(),
        rows: Vec::new(),
    }));
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .child(&list)
        .build();
    scroller.set_size_request(QUICK_PICKER_LIST_WIDTH, -1);

    let preview_text = gtk::TextView::new();
    preview_text.set_editable(false);
    preview_text.set_cursor_visible(false);
    preview_text.set_focusable(false);
    preview_text.set_monospace(true);
    preview_text.set_wrap_mode(gtk::WrapMode::WordChar);
    preview_text.set_top_margin(14);
    preview_text.set_bottom_margin(8);
    preview_text.set_left_margin(16);
    preview_text.set_right_margin(16);
    let preview_scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .hexpand(true)
        .child(&preview_text)
        .build();
    let preview_image = gtk::Picture::new();
    preview_image.set_vexpand(true);
    preview_image.set_visible(false);
    let preview_meta = gtk::Label::new(None);
    preview_meta.set_xalign(0.0);
    preview_meta.set_ellipsize(gtk::pango::EllipsizeMode::End);
    preview_meta.set_margin_start(16);
    preview_meta.set_margin_end(16);
    preview_meta.set_margin_bottom(10);
    preview_meta.add_css_class("row-meta");
    let preview_pane = gtk::Box::new(gtk::Orientation::Vertical, 4);
    preview_pane.add_css_class("preview-pane");
    preview_pane.set_hexpand(true);
    preview_pane.append(&preview_scroller);
    preview_pane.append(&preview_image);
    preview_pane.append(&preview_meta);

    {
        let app = app.clone();
        shortcut_help_button.connect_clicked(move |_| show_quick_picker_shortcut_help(&app));
    }

    {
        // Only the highlighted entry needs a preview.
        let entries = Rc::clone(&entries);
        let preview_text = preview_text.clone();
        let preview_meta = preview_meta.clone();
        let preview_image = preview_image.clone();
        let preview_scroller = preview_scroller.clone();
        list.connect_row_selected(move |_, row| {
            let entries = entries.borrow();
            let entry: Option<&yanklog_core::ClipboardEntry> =
                row.and_then(|row| entries.items.get(row.index() as usize));
            let is_image = entry.is_some_and(|entry| entry.content_type == "image");
            let texture = entry
                .and_then(|entry| entry.image_thumb.clone())
                .and_then(png_texture);
            preview_image.set_paintable(texture.as_ref());
            preview_image.set_visible(is_image);
            preview_scroller.set_visible(!is_image);
            match entry {
                Some(entry) => {
                    let excerpt: String = if is_image {
                        String::new()
                    } else {
                        entry
                            .content
                            .chars()
                            .take(QUICK_PICKER_PREVIEW_CHARS)
                            .collect()
                    };
                    preview_text.buffer().set_text(&excerpt);
                    preview_meta.set_text(&format!(
                        "{} · {}",
                        i18n::format_timestamp(&entry.timestamp),
                        entry_summary(entry)
                    ));
                }
                None => {
                    preview_text.buffer().set_text("");
                    preview_meta.set_text("");
                }
            }
        });
    }

    populate_quick_picker_rows(&list, &database, &config, &entries, "", false);
    set_quick_picker_selection(&list, &scroller, 0);

    {
        let list = list.clone();
        let scroller = scroller.clone();
        let database = Arc::clone(&database);
        let config = Rc::clone(&config);
        let entries = Rc::clone(&entries);
        let pinned_only = Rc::clone(&pinned_only);
        let debounce = Rc::new(Cell::new(0_u64));
        search_entry.connect_search_changed(move |entry| {
            let generation = debounce.get().wrapping_add(1);
            debounce.set(generation);
            let query = entry.text().to_string();
            let list = list.clone();
            let scroller = scroller.clone();
            let database = Arc::clone(&database);
            let config = Rc::clone(&config);
            let entries = Rc::clone(&entries);
            let pinned_only = Rc::clone(&pinned_only);
            let delayed_debounce = Rc::clone(&debounce);
            glib::timeout_add_local_once(Duration::from_millis(160), move || {
                if delayed_debounce.get() != generation {
                    return;
                }
                populate_quick_picker_rows(
                    &list,
                    &database,
                    &config,
                    &entries,
                    &query,
                    pinned_only.get(),
                );
                set_quick_picker_selection(&list, &scroller, 0);
            });
        });
    }

    {
        let list = list.clone();
        let scroller = scroller.clone();
        let database = Arc::clone(&database);
        let config = Rc::clone(&config);
        let entries = Rc::clone(&entries);
        let pinned_only = Rc::clone(&pinned_only);
        let search_entry = search_entry.clone();
        pinned_toggle.connect_toggled(move |toggle| {
            pinned_only.set(toggle.is_active());
            populate_quick_picker_rows(
                &list,
                &database,
                &config,
                &entries,
                &search_entry.text(),
                pinned_only.get(),
            );
            set_quick_picker_selection(&list, &scroller, 0);
        });
    }

    {
        let entries = Rc::clone(&entries);
        let window = window.clone();
        let monitor = monitor.clone();
        let database = Arc::clone(&database);
        list.connect_row_activated(move |_, row| {
            if let Some(entry) = entries.borrow().items.get(row.index() as usize) {
                copy_picker_entry(&window, monitor.as_deref(), &database, entry);
            }
            window.close();
        });
    }

    let key_controller = gtk::EventControllerKey::new();
    key_controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let list = list.clone();
        let scroller = scroller.clone();
        let entries = Rc::clone(&entries);
        let window = window.clone();
        let database = Arc::clone(&database);
        let config = Rc::clone(&config);
        let search_entry = search_entry.clone();
        let pinned_only = Rc::clone(&pinned_only);
        let all_toggle = all_toggle.clone();
        let pinned_toggle = pinned_toggle.clone();
        let monitor = monitor.clone();
        let history_revision = history_revision.clone();
        key_controller.connect_key_pressed(move |_, key, _, modifiers| {
            if modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                if let Some(index) = key
                    .to_unicode()
                    .and_then(|character| character.to_digit(10))
                    .and_then(|digit| digit.checked_sub(1))
                    .map(|index| index as usize)
                {
                    if index < 9 {
                        if let Some(entry) = entries.borrow().items.get(index) {
                            copy_picker_entry(&window, monitor.as_deref(), &database, entry);
                            window.close();
                        }
                        return glib::Propagation::Stop;
                    }
                }

                if key == gtk::gdk::Key::p {
                    if let Some(row) = list.selected_row() {
                        let selected = row.index();
                        let selected_id = entries
                            .borrow()
                            .items
                            .get(selected as usize)
                            .map(|entry| entry.id);
                        if let (Some(id), Ok(database)) = (selected_id, database.lock()) {
                            let _ = database.toggle_favorite(id);
                        }
                        if let Some(revision) = &history_revision {
                            revision.fetch_add(1, Ordering::SeqCst);
                        }
                        populate_quick_picker_rows(
                            &list,
                            &database,
                            &config,
                            &entries,
                            &search_entry.text(),
                            pinned_only.get(),
                        );
                        // Pinning re-sorts the list; keep the highlight on the same entry.
                        let moved_to = entries
                            .borrow()
                            .items
                            .iter()
                            .position(|entry| Some(entry.id) == selected_id)
                            .map(|index| index as i32);
                        let last = entries.borrow().items.len().saturating_sub(1) as i32;
                        set_quick_picker_selection(
                            &list,
                            &scroller,
                            moved_to.unwrap_or(selected.min(last)),
                        );
                    }
                    return glib::Propagation::Stop;
                }

                if key == gtk::gdk::Key::Delete || key == gtk::gdk::Key::BackSpace {
                    if let Some(row) = list.selected_row() {
                        let selected = row.index();
                        let selected_id = entries
                            .borrow()
                            .items
                            .get(selected as usize)
                            .map(|entry| entry.id);
                        if let (Some(id), Ok(database)) = (selected_id, database.lock()) {
                            let _ = database.delete_entry(id);
                        }
                        if let Some(revision) = &history_revision {
                            revision.fetch_add(1, Ordering::SeqCst);
                        }
                        populate_quick_picker_rows(
                            &list,
                            &database,
                            &config,
                            &entries,
                            &search_entry.text(),
                            pinned_only.get(),
                        );
                        let last = entries.borrow().items.len().saturating_sub(1) as i32;
                        set_quick_picker_selection(&list, &scroller, selected.min(last));
                    }
                    return glib::Propagation::Stop;
                }

                // Vim-style movement needs Ctrl, so j and k can be typed in the search field.
                if key == gtk::gdk::Key::j {
                    let count = entries.borrow().items.len();
                    move_quick_picker_selection(&list, &scroller, count, 1);
                    return glib::Propagation::Stop;
                }
                if key == gtk::gdk::Key::k {
                    let count = entries.borrow().items.len();
                    move_quick_picker_selection(&list, &scroller, count, -1);
                    return glib::Propagation::Stop;
                }
            }

            match key {
                gtk::gdk::Key::Escape => {
                    window.close();
                    glib::Propagation::Stop
                }
                gtk::gdk::Key::Tab => {
                    if pinned_toggle.is_active() {
                        all_toggle.set_active(true);
                    } else {
                        pinned_toggle.set_active(true);
                    }
                    glib::Propagation::Stop
                }
                gtk::gdk::Key::Down => {
                    let count = entries.borrow().items.len();
                    move_quick_picker_selection(&list, &scroller, count, 1);
                    glib::Propagation::Stop
                }
                gtk::gdk::Key::Up => {
                    let count = entries.borrow().items.len();
                    move_quick_picker_selection(&list, &scroller, count, -1);
                    glib::Propagation::Stop
                }
                gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter => {
                    if let Some(row) = list.selected_row() {
                        if let Some(entry) = entries.borrow().items.get(row.index() as usize) {
                            copy_picker_entry(&window, monitor.as_deref(), &database, entry);
                        }
                    }
                    window.close();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
    }
    window.add_controller(key_controller);

    let header_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header_row.add_css_class("picker-header");
    header_row.append(&search_entry);
    header_row.append(&filter_box);
    let profiles = ProfileList::load();
    show_profile_color(&profiles);
    if let Some(name) = profiles.distinct_name() {
        let profile_label = gtk::Label::new(Some(name));
        profile_label.set_tooltip_text(Some(tr("Active profile")));
        profile_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        profile_label.set_max_width_chars(14);
        profile_label.set_valign(gtk::Align::Center);
        profile_label.add_css_class("status-pill");
        header_row.append(&profile_label);
    }
    header_row.append(&shortcut_help_button);
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.set_vexpand(true);
    body.append(&scroller);
    body.append(&preview_pane);
    let hint = gtk::Label::new(Some(
        tr("Enter Copy   Ctrl+1–9 Copy directly   Ctrl+P Pin   Ctrl+Delete Remove   Tab All / Pinned   Esc Close"),
    ));
    hint.set_xalign(0.0);
    hint.set_ellipsize(gtk::pango::EllipsizeMode::End);
    hint.add_css_class("quick-picker-hint");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("app-root");
    content.add_css_class("quick-picker-root");
    content.set_overflow(gtk::Overflow::Hidden);
    content.append(&header_row);
    content.append(&body);
    content.append(&hint);
    window.set_child(Some(&content));
    let has_been_active = Rc::new(std::cell::Cell::new(false));
    {
        let has_been_active = Rc::clone(&has_been_active);
        window.connect_is_active_notify(move |window| {
            if window.is_active() {
                has_been_active.set(true);
                return;
            }

            if has_been_active.get() {
                window.close();
            }
        });
    }
    glib::timeout_add_seconds_local_once(1, {
        let window = window.clone();
        let has_been_active = Rc::clone(&has_been_active);
        move || {
            if !window.is_active() && !has_been_active.get() {
                window.close();
            }
        }
    });
    window.present();
    glib::idle_add_local_once(move || {
        search_entry.grab_focus();
    });
}

fn move_quick_picker_selection(
    list: &gtk::ListBox,
    scroller: &gtk::ScrolledWindow,
    item_count: usize,
    delta: i32,
) {
    if item_count == 0 {
        return;
    }
    let current = list
        .selected_row()
        .map(|row| row.index())
        .unwrap_or(0)
        .clamp(0, item_count.saturating_sub(1) as i32);
    let next = (current + delta).clamp(0, item_count.saturating_sub(1) as i32);
    set_quick_picker_selection(list, scroller, next);
}

fn set_quick_picker_selection(list: &gtk::ListBox, scroller: &gtk::ScrolledWindow, index: i32) {
    if let Some(row) = list.row_at_index(index).filter(|row| row.is_visible()) {
        list.select_row(Some(&row));
        scroll_quick_picker_row_into_view(scroller, &row);
    } else {
        list.unselect_all();
    }
}

fn scroll_quick_picker_row_into_view(scroller: &gtk::ScrolledWindow, row: &gtk::ListBoxRow) {
    let adjustment = scroller.vadjustment();
    let allocation = row.allocation();
    let row_top = f64::from(allocation.y());
    let row_bottom = row_top + f64::from(allocation.height());
    let visible_top = adjustment.value();
    let visible_bottom = visible_top + adjustment.page_size();

    if row_top < visible_top {
        adjustment.set_value(row_top.max(adjustment.lower()));
    } else if row_bottom > visible_bottom {
        let max_value = (adjustment.upper() - adjustment.page_size()).max(adjustment.lower());
        adjustment.set_value((row_bottom - adjustment.page_size()).min(max_value));
    }
}

struct QuickPickerRows {
    empty: gtk::Label,
    items: Vec<yanklog_core::ClipboardEntry>,
    rows: Vec<QuickPickerRow>,
}

struct QuickPickerRow {
    row: gtk::ListBoxRow,
    pin: gtk::Image,
    thumbnail: gtk::Image,
    label: gtk::Label,
    entry_id: Option<i64>,
}

impl QuickPickerRow {
    fn new(index: usize) -> Self {
        let row = gtk::ListBoxRow::new();
        row.add_css_class("history-row");
        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row_box.set_margin_top(7);
        row_box.set_margin_bottom(7);
        row_box.set_margin_start(10);
        row_box.set_margin_end(10);

        let pin = gtk::Image::from_icon_name("view-pin-symbolic");
        pin.add_css_class("pin-mark");
        row_box.append(&pin);

        let thumbnail = gtk::Image::new();
        thumbnail.set_pixel_size(32);
        thumbnail.set_visible(false);
        row_box.append(&thumbnail);

        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.set_single_line_mode(true);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.add_css_class("row-preview");
        row_box.append(&label);
        if index < 9 {
            let shortcut = gtk::Label::new(Some(&format!("Ctrl+{}", index + 1)));
            shortcut.add_css_class("row-meta");
            row_box.append(&shortcut);
        }
        row.set_child(Some(&row_box));
        Self {
            row,
            pin,
            thumbnail,
            label,
            entry_id: None,
        }
    }
}

fn populate_quick_picker_rows(
    list: &gtk::ListBox,
    database: &Mutex<Database>,
    config: &Config,
    entries: &RefCell<QuickPickerRows>,
    query: &str,
    pinned_only: bool,
) {
    let limit = config
        .keybindings
        .quick_pick_items
        .clamp(1, MAX_QUICK_PICK_ITEMS);
    let searching = !query.trim().is_empty();
    let mut next_entries = {
        let Ok(database) = database.lock() else {
            return;
        };
        if searching {
            database.search_history(query, Some(limit))
        } else {
            database.get_quick_pick_history(limit, pinned_only)
        }
        .unwrap_or_default()
    };
    if searching && pinned_only {
        // Search results are ordered with pinned entries first.
        let pinned_count = next_entries
            .iter()
            .take_while(|entry| entry.is_favorite)
            .count();
        next_entries.truncate(pinned_count);
    }

    // Selection signals read the entries, so clear selection before updating the rows.
    list.unselect_all();
    let mut entries = entries.borrow_mut();
    let QuickPickerRows { empty, items, rows } = &mut *entries;
    for (index, entry) in next_entries.iter().enumerate() {
        if index == rows.len() {
            let row = QuickPickerRow::new(index);
            list.append(&row.row);
            rows.push(row);
        }
        let row = &mut rows[index];
        if row.entry_id != Some(entry.id) {
            row.label
                .set_text(&entry_preview(entry, config.max_preview_length));
            let texture = entry_thumbnail_texture(entry);
            row.thumbnail.set_paintable(texture.as_ref());
            row.thumbnail.set_visible(texture.is_some());
            row.entry_id = Some(entry.id);
        }
        row.pin.set_visible(entry.is_favorite);
        row.row.set_visible(true);
    }
    // Keep spare rows for the next search, with visible rows always at the front.
    for row in &rows[next_entries.len()..] {
        row.row.set_visible(false);
    }
    *items = next_entries;
    empty.set_text(if searching {
        tr("No matching clips")
    } else if pinned_only {
        tr("No pinned clips")
    } else {
        tr("No clipboard history yet")
    });
}

/// The first widget of type `T` at or below `widget`.
fn find_descendant<T: IsA<gtk::Widget>>(widget: &gtk::Widget) -> Option<T> {
    if let Some(found) = widget.downcast_ref::<T>() {
        return Some(found.clone());
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        if let Some(found) = find_descendant(&widget) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

/// The settings height, reduced on small screens to leave room for the desktop's panels.
fn settings_window_height() -> i32 {
    const PANEL_ALLOWANCE: i32 = 80;
    let smallest_screen = gtk::gdk::Display::default().and_then(|display| {
        display
            .monitors()
            .iter::<gtk::gdk::Monitor>()
            .flatten()
            .map(|monitor| monitor.geometry().height())
            .min()
    });
    smallest_screen.map_or(SETTINGS_WINDOW_HEIGHT, |height| {
        SETTINGS_WINDOW_HEIGHT.min(height - PANEL_ALLOWANCE)
    })
}

/// Leaves only the close button in the window's header, on the side the desktop puts it.
/// Minimize and maximize would take the room the Settings tabs need.
fn show_only_close_button(window: &adw::PreferencesWindow) {
    let Some(header) = find_descendant::<adw::HeaderBar>(window.upcast_ref()) else {
        return;
    };
    let close_on_left = gtk::Settings::default()
        .and_then(|settings| settings.gtk_decoration_layout())
        .is_some_and(|layout| layout.split(':').next().unwrap_or("").contains("close"));
    header.set_decoration_layout(Some(if close_on_left { "close:" } else { ":close" }));
}

fn show_preferences_window(app: &adw::Application, profile: &Profile, state: Rc<AppState>) {
    if let Some(window) = app
        .windows()
        .into_iter()
        .find(|window| window.is::<adw::PreferencesWindow>())
    {
        window.present();
        return;
    }

    let window = adw::PreferencesWindow::new();
    // PreferencesWindow is modal by default, which blocks input to the main window,
    // its close button included.
    window.set_modal(false);
    show_only_close_button(&window);
    window.set_application(Some(app));
    window.set_title(Some(tr("Settings")));
    window.set_default_size(SETTINGS_WINDOW_WIDTH, settings_window_height());
    window.set_search_enabled(false);
    let shared_config = Arc::clone(&state.config);
    let config = shared_config
        .lock()
        .map(|config| config.clone())
        .unwrap_or_else(|_| HistoryProfiles::load_config(profile));

    let history_limit = spin_control(1.0, 100_000.0, 100.0, config.max_history_size as f64);
    let preview_length = spin_control(40.0, 2_000.0, 10.0, config.max_preview_length as f64);
    let quick_pick_items = spin_control(
        1.0,
        MAX_QUICK_PICK_ITEMS as f64,
        1.0,
        config.keybindings.quick_pick_items as f64,
    );
    let quick_pick_opacity = spin_control(
        0.4,
        1.0,
        0.05,
        config.keybindings.quick_pick_opacity.clamp(0.4, 1.0),
    );
    quick_pick_opacity.set_digits(2);
    let theme_mode = gtk::DropDown::from_strings(&[tr("System"), tr("Light"), tr("Dark")]);
    theme_mode.set_selected(theme_index(config.theme));
    let language = gtk::DropDown::from_strings(&[tr("System"), "English", "Tiếng Việt"]);
    language.set_selected(match config.language.as_str() {
        "en" => 1,
        "vi" => 2,
        _ => 0,
    });
    // Line the two dropdowns up whatever they currently show.
    let dropdown_widths = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    dropdown_widths.add_widget(&theme_mode);
    dropdown_widths.add_widget(&language);
    let retention_days = spin_control(0.0, 3650.0, 1.0, config.retention.max_age_days as f64);
    let min_text_length = spin_control(0.0, 10_000.0, 1.0, config.privacy.min_text_length as f64);
    let max_text_length = spin_control(
        0.0,
        1_000_000.0,
        1_000.0,
        config.privacy.max_text_length as f64,
    );
    let ignored_patterns = gtk::Entry::new();
    ignored_patterns.set_text(&config.ignored_patterns_text());
    ignored_patterns.set_placeholder_text(Some(tr("bank, private, scratch")));
    let save_images = gtk::Switch::new();
    save_images.set_active(config.save_images);
    let ignore_secret_like = gtk::Switch::new();
    ignore_secret_like.set_active(config.privacy.ignore_secret_like);
    let ignore_one_time_codes = gtk::Switch::new();
    ignore_one_time_codes.set_active(config.privacy.ignore_one_time_codes);
    let launch_at_startup = gtk::Switch::new();
    launch_at_startup.set_active(config.launch_at_startup);
    let shortcut_help_button = gtk::Button::with_label(tr("Shortcut setup"));

    let general_page = preference_page(tr("General"), "preferences-system-symbolic");
    let startup_group = preference_group(tr("Startup"));
    startup_group.set_description(Some(tr("Changes on every tab save automatically.")));
    startup_group.add(&preference_row(
        &trf(
            "Start {name} at login",
            &[("name", &profile.display_name())],
        ),
        Some(tr("Starts quietly in the tray when you sign in.")),
        &launch_at_startup,
    ));
    let appearance_group = preference_group(tr("Appearance"));
    appearance_group.add(&preference_row(tr("Theme"), None, &theme_mode));
    appearance_group.add(&preference_row(
        tr("Language"),
        Some(tr("Restart yanklog to apply the language change.")),
        &language,
    ));
    appearance_group.add(&preference_row(
        tr("Preview length"),
        Some(tr("Characters kept for each row.")),
        &preview_length,
    ));
    // Which settings belong to the active profile only matters once there are several.
    let applies_to = state.profiles.current().distinct_name().map(|name| {
        trf(
            "These settings apply only to the profile “{name}”.",
            &[("name", &glib::markup_escape_text(name))],
        )
    });
    let history_group = preference_group(tr("History"));
    history_group.set_description(applies_to.as_deref());
    history_group.add(&preference_row(
        tr("History limit"),
        Some(tr("Older unpinned items are removed first.")),
        &history_limit,
    ));
    history_group.add(&preference_row(
        tr("Keep history"),
        Some(tr("Days to keep unpinned items. 0 keeps them forever.")),
        &retention_days,
    ));
    history_group.add(&preference_row(
        tr("Save images"),
        Some(tr("Save clipboard images up to 10 MiB as PNG.")),
        &save_images,
    ));
    general_page.add(&startup_group);
    general_page.add(&appearance_group);
    general_page.add(&history_group);

    let quick_pick_page = preference_page(tr("Quick Pick"), "edit-find-symbolic");
    let shortcut_group = preference_group(tr("Keyboard shortcut"));
    shortcut_group.set_description(Some(
        tr("Bind this command in your desktop keyboard settings. Shortcut registration is handled by the desktop environment, so GNOME, KDE, Xfce and others expose it in different places."),
    ));
    shortcut_group.add(&preference_row(
        tr("Command"),
        Some(glib::markup_escape_text(&quick_picker_command_text()).as_str()),
        &shortcut_help_button,
    ));
    let picker_group = preference_group(tr("Window"));
    picker_group.add(&preference_row(
        tr("Visible items"),
        Some(&trf("1–{MAX_QUICK_PICK_ITEMS} clips. With enough recent clips, pins take up to half of unfiltered history.", &[("MAX_QUICK_PICK_ITEMS", &MAX_QUICK_PICK_ITEMS)])),
        &quick_pick_items,
    ));
    picker_group.add(&preference_row(tr("Opacity"), None, &quick_pick_opacity));
    quick_pick_page.add(&shortcut_group);
    quick_pick_page.add(&picker_group);

    let privacy_page = preference_page(tr("Privacy"), "channel-secure-symbolic");
    let never_group = preference_group(tr("Never record"));
    never_group.set_description(applies_to.as_deref());
    never_group.add(&preference_row(
        tr("Secret-like values"),
        Some(tr("Passwords, API keys and private tokens.")),
        &ignore_secret_like,
    ));
    never_group.add(&preference_row(
        tr("One-time codes"),
        Some(tr("Short numeric verification codes.")),
        &ignore_one_time_codes,
    ));
    let rules_group = preference_group(tr("Text rules"));
    rules_group.add(&preference_row(
        tr("Minimum length"),
        Some(tr("Characters.")),
        &min_text_length,
    ));
    rules_group.add(&preference_row(
        tr("Maximum length"),
        Some(tr("Characters. 0 means no limit.")),
        &max_text_length,
    ));
    let ignored_group = preference_group(tr("Ignored words"));
    ignored_group.set_description(Some(tr(
        "Separate words with commas. Anything you copy that contains one of them is skipped.",
    )));
    ignored_group.add(&ignored_patterns);
    privacy_page.add(&never_group);
    privacy_page.add(&rules_group);
    privacy_page.add(&ignored_group);

    // Sub-dialogs report through this label; the window shows what it says as a toast.
    let preferences_status = gtk::Label::new(None);
    {
        let window = window.downgrade();
        preferences_status.connect_label_notify(move |label| {
            let text = label.text();
            if text.is_empty() || text.as_str() == tr("Saved automatically") {
                return;
            }
            if let Some(window) = window.upgrade() {
                window.add_toast(adw::Toast::new(text.as_str()));
            }
        });
    }
    let storage = storage_page(
        window.upcast_ref::<gtk::Window>(),
        profile,
        &preferences_status,
        Rc::clone(&state),
    );

    let about_page = preference_page(tr("About"), "help-about-symbolic");
    let about_group = preference_group(tr("About"));
    about_group.set_description(Some(tr(
        "yanklog keeps clipboard content on this device and does not transmit your history.",
    )));
    about_group.add(&preference_row(
        tr("Version"),
        None,
        &gtk::Label::new(Some(APP_VERSION)),
    ));
    about_group.add(&preference_row(
        tr("Distribution"),
        None,
        &gtk::Label::new(Some(if is_flatpak_build() {
            "Flatpak"
        } else if is_snap_build() {
            "Snap"
        } else {
            tr("Linux direct install / AppImage")
        })),
    ));
    about_group.add(&preference_row(
        tr("License"),
        None,
        &gtk::Label::new(Some("MIT")),
    ));
    let links_group = preference_group(tr("Links"));
    links_group.add(&link_row(tr("Website"), WEBSITE_URL));
    links_group.add(&link_row(tr("Source code"), SOURCE_URL));
    links_group.add(&link_row(tr("Report a problem"), ISSUES_URL));
    about_page.add(&about_group);
    about_page.add(&links_group);

    window.add(&general_page);
    window.add(&quick_pick_page);
    window.add(&privacy_page);
    window.add(&storage);
    window.add(&about_page);

    {
        let app = app.clone();
        shortcut_help_button.connect_clicked(move |_| show_quick_picker_shortcut_help(&app));
    }

    let controls = SettingsControls {
        history_limit,
        preview_length,
        quick_pick_items,
        quick_pick_opacity,
        theme_mode,
        language,
        retention_days,
        min_text_length,
        max_text_length,
        ignored_patterns,
        save_images,
        ignore_secret_like,
        ignore_one_time_codes,
        launch_at_startup,
    };
    connect_auto_save_controls(&controls, profile, &shared_config, &preferences_status);

    window.present();
}

fn preference_page(title: &str, icon_name: &str) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.set_title(title);
    page.set_icon_name(Some(icon_name));
    if let Some(clamp) = find_descendant::<adw::Clamp>(page.upcast_ref()) {
        clamp.set_maximum_size(SETTINGS_CONTENT_WIDTH);
        clamp.set_tightening_threshold(SETTINGS_CONTENT_WIDTH);
    }
    page
}

fn preference_group(title: &str) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title(title);
    group
}

/// One setting: its name and optional explanation, with its control at the end of the row.
fn preference_row(
    title: &str,
    subtitle: Option<&str>,
    control: &impl glib::object::IsA<gtk::Widget>,
) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    control.set_valign(gtk::Align::Center);
    row.add_suffix(control);
    row
}

/// A row that opens `url` in the default browser when activated.
fn link_row(title: &str, url: &'static str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(url);
    row.set_activatable(true);
    let icon = gtk::Image::from_icon_name("adw-external-link-symbolic");
    icon.set_valign(gtk::Align::Center);
    row.add_suffix(&icon);
    row.connect_activated(move |_| {
        if let Err(error) =
            gtk::gio::AppInfo::launch_default_for_uri(url, None::<&gtk::gio::AppLaunchContext>)
        {
            eprintln!("Could not open {url}: {error}");
        }
    });
    row
}

#[derive(Clone)]
struct SettingsControls {
    history_limit: gtk::SpinButton,
    preview_length: gtk::SpinButton,
    quick_pick_items: gtk::SpinButton,
    quick_pick_opacity: gtk::SpinButton,
    theme_mode: gtk::DropDown,
    language: gtk::DropDown,
    retention_days: gtk::SpinButton,
    min_text_length: gtk::SpinButton,
    max_text_length: gtk::SpinButton,
    ignored_patterns: gtk::Entry,
    save_images: gtk::Switch,
    ignore_secret_like: gtk::Switch,
    ignore_one_time_codes: gtk::Switch,
    launch_at_startup: gtk::Switch,
}

fn connect_auto_save_controls(
    controls: &SettingsControls,
    profile: &Profile,
    shared_config: &Arc<Mutex<Config>>,
    status_label: &gtk::Label,
) {
    macro_rules! connect_save {
        ($widget:expr, $signal:ident) => {{
            let widget = $widget.clone();
            let controls = controls.clone();
            let profile = profile.clone();
            let shared_config = Arc::clone(shared_config);
            let status_label = status_label.clone();
            widget.$signal(move |_| {
                save_preferences(&controls, &profile, &shared_config, &status_label)
            });
        }};
    }

    connect_save!(controls.history_limit, connect_value_changed);
    connect_save!(controls.preview_length, connect_value_changed);
    connect_save!(controls.quick_pick_items, connect_value_changed);
    connect_save!(controls.quick_pick_opacity, connect_value_changed);
    connect_save!(controls.theme_mode, connect_selected_notify);
    connect_save!(controls.language, connect_selected_notify);
    connect_save!(controls.retention_days, connect_value_changed);
    connect_save!(controls.min_text_length, connect_value_changed);
    connect_save!(controls.max_text_length, connect_value_changed);
    connect_save!(controls.ignored_patterns, connect_changed);
    connect_save!(controls.save_images, connect_active_notify);
    connect_save!(controls.ignore_secret_like, connect_active_notify);
    connect_save!(controls.ignore_one_time_codes, connect_active_notify);
    connect_save!(controls.launch_at_startup, connect_active_notify);
}

fn save_preferences(
    controls: &SettingsControls,
    profile: &Profile,
    shared_config: &Arc<Mutex<Config>>,
    status_label: &gtk::Label,
) {
    let previous = HistoryProfiles::load_config(profile);
    let mut next = previous.clone();
    next.max_history_size = controls.history_limit.value().round() as usize;
    next.max_preview_length = controls.preview_length.value().round() as usize;
    next.keybindings.quick_pick_items = controls.quick_pick_items.value().round() as usize;
    next.keybindings.quick_pick_opacity = controls.quick_pick_opacity.value().clamp(0.4, 1.0);
    next.theme = theme_from_index(controls.theme_mode.selected());
    next.language = match controls.language.selected() {
        1 => "en",
        2 => "vi",
        _ => "system",
    }
    .to_string();
    next.retention.max_age_days = controls.retention_days.value().round() as u32;
    next.privacy.min_text_length = controls.min_text_length.value().round() as usize;
    next.privacy.max_text_length = controls.max_text_length.value().round() as usize;
    next.save_images = controls.save_images.is_active();
    next.privacy.ignore_secret_like = controls.ignore_secret_like.is_active();
    next.privacy.ignore_one_time_codes = controls.ignore_one_time_codes.is_active();
    next.launch_at_startup = controls.launch_at_startup.is_active();
    next.set_ignored_patterns_text(&controls.ignored_patterns.text());

    if is_flatpak_build() && previous.launch_at_startup != next.launch_at_startup {
        let launch_at_startup = controls.launch_at_startup.clone();
        let profile = profile.clone();
        let shared_config = Arc::clone(shared_config);
        let status_label = status_label.clone();
        launch_at_startup.set_sensitive(false);
        request_flatpak_launch_at_startup(next.launch_at_startup, move |result| {
            launch_at_startup.set_sensitive(true);
            match result {
                Ok(enabled) if enabled == next.launch_at_startup => {
                    // The profile may have been switched while the desktop was asking.
                    let mut next = HistoryProfiles::load_config(&profile);
                    next.launch_at_startup = enabled;
                    save_preferences_result(next, &profile, &shared_config, &status_label);
                }
                Ok(_) => {
                    launch_at_startup.set_active(previous.launch_at_startup);
                    show_status(
                        &status_label,
                        tr("Start at login was not enabled by the desktop portal."),
                    );
                }
                Err(error) => {
                    launch_at_startup.set_active(previous.launch_at_startup);
                    show_status(&status_label, &error);
                }
            }
        });
        return;
    }

    if !is_flatpak_build() && previous.launch_at_startup != next.launch_at_startup {
        if let Err(error) = set_launch_at_startup(profile, next.launch_at_startup) {
            show_status(status_label, &error);
            return;
        }
    }

    save_preferences_result(next, profile, shared_config, status_label);
}

fn save_preferences_result(
    next: Config,
    profile: &Profile,
    shared_config: &Arc<Mutex<Config>>,
    status_label: &gtk::Label,
) {
    match HistoryProfiles::save_config(profile, &next) {
        Ok(()) => {
            if let Ok(mut config) = shared_config.lock() {
                *config = next.clone();
            }
            apply_theme(&next);
            show_status(status_label, tr("Saved automatically"));
        }
        Err(error) => show_status(
            status_label,
            &trf("Could not save settings: {error}", &[("error", &error)]),
        ),
    }
}

fn settings_row_label(label: &str) -> gtk::Label {
    let label_widget = gtk::Label::new(Some(label));
    label_widget.set_xalign(0.0);
    label_widget.set_width_chars(18);
    label_widget.add_css_class("muted");
    label_widget
}

fn spin_control(min: f64, max: f64, step: f64, value: f64) -> gtk::SpinButton {
    let input = gtk::SpinButton::with_range(min, max, step);
    input.set_value(value);
    input.set_width_chars(8);
    input
}

fn theme_index(value: ThemePreference) -> u32 {
    match value {
        ThemePreference::System => 0,
        ThemePreference::Light => 1,
        ThemePreference::Dark => 2,
    }
}

fn theme_from_index(index: u32) -> ThemePreference {
    match index {
        1 => ThemePreference::Light,
        2 => ThemePreference::Dark,
        _ => ThemePreference::System,
    }
}

fn info_row(label: &str, value: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.set_valign(gtk::Align::Start);
    let row_label = settings_row_label(label);
    row_label.set_valign(gtk::Align::Start);
    let value_label = gtk::Label::new(Some(value));
    value_label.set_xalign(0.0);
    value_label.set_wrap(true);
    value_label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    value_label.set_max_width_chars(64);
    value_label.set_selectable(true);
    value_label.set_hexpand(true);
    value_label.add_css_class("row-preview");
    row.append(&row_label);
    row.append(&value_label);
    row
}

fn storage_page(
    parent: &gtk::Window,
    profile: &Profile,
    status_label: &gtk::Label,
    state: Rc<AppState>,
) -> adw::PreferencesPage {
    let profiles = state.profiles.current();
    let data_dir = HistoryProfiles::data_dir(profile, &profiles.active);
    let database_path = data_dir.join("history.db");
    let database_path_text = database_path.to_string_lossy().to_string();

    let key_storage = if data_dir.join("secret.key").exists() {
        tr("Protected local file (Secret Service unavailable)")
    } else {
        tr("Linux Secret Service")
    };
    let copy_button = gtk::Button::with_label(tr("Copy Path"));
    let reveal_button = gtk::Button::with_label(tr("Reveal in Files"));
    let export_button = gtk::Button::with_label(tr("Export Backup"));
    let import_button = gtk::Button::with_label(tr("Restore Backup"));

    {
        let database_path_text = database_path_text.clone();
        let status_label = status_label.clone();
        copy_button.connect_clicked(move |_| {
            let _ = set_clipboard_text(&database_path_text);
            show_status(&status_label, tr("Database path copied"));
        });
    }

    {
        let status_label = status_label.clone();
        reveal_button.connect_clicked(move |_| {
            let reveal_path = database_path
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| database_path.clone());
            let _ = std::process::Command::new("xdg-open")
                .arg(reveal_path)
                .spawn();
            show_status(&status_label, tr("Opening database location"));
        });
    }

    {
        let parent = parent.clone();
        let profile = profile.clone();
        let state = Rc::clone(&state);
        let status_label = status_label.clone();
        export_button.connect_clicked(move |_| {
            let chooser = gtk::FileChooserNative::new(
                Some(tr("Export encrypted yanklog backup")),
                Some(&parent),
                gtk::FileChooserAction::Save,
                Some(tr("Export")),
                Some(tr("Cancel")),
            );
            let _ = chooser.set_current_name("yanklog-backup.yanklog");
            let parent = parent.clone();
            let profile = profile.clone();
            let state = Rc::clone(&state);
            let status_label = status_label.clone();
            chooser.run_async(move |chooser, response| {
                // Switching profiles closes Settings; do not act on the new profile then.
                if response == gtk::ResponseType::Accept && parent.is_visible() {
                    if let Some(path) = chooser.file().and_then(|file| file.path()) {
                        show_export_backup_dialog(
                            &parent,
                            &profile,
                            Rc::clone(&state),
                            path,
                            &status_label,
                        );
                    }
                }
                chooser.destroy();
            });
        });
    }

    {
        let parent = parent.clone();
        let profile = profile.clone();
        let state = Rc::clone(&state);
        let status_label = status_label.clone();
        import_button.connect_clicked(move |_| {
            let chooser = gtk::FileChooserNative::new(
                Some(tr("Restore encrypted yanklog backup")),
                Some(&parent),
                gtk::FileChooserAction::Open,
                Some(tr("Restore")),
                Some(tr("Cancel")),
            );
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(tr("yanklog backups")));
            filter.add_pattern("*.yanklog");
            chooser.set_filter(&filter);
            let parent = parent.clone();
            let profile = profile.clone();
            let state = Rc::clone(&state);
            let status_label = status_label.clone();
            chooser.run_async(move |chooser, response| {
                // Switching profiles closes Settings; do not act on the new profile then.
                if response == gtk::ResponseType::Accept && parent.is_visible() {
                    if let Some(path) = chooser.file().and_then(|file| file.path()) {
                        show_import_backup_dialog(
                            &parent,
                            &profile,
                            Rc::clone(&state),
                            path,
                            &status_label,
                        );
                    }
                }
                chooser.destroy();
            });
        });
    }

    let history_group = preference_group(tr("Encrypted history"));
    let database_row = preference_row(
        tr("Database"),
        Some(glib::markup_escape_text(&database_path_text).as_str()),
        &copy_button,
    );
    reveal_button.set_valign(gtk::Align::Center);
    database_row.add_suffix(&reveal_button);
    history_group.add(&database_row);
    history_group.add(&preference_row(
        tr("Database key"),
        None,
        &gtk::Label::new(Some(key_storage)),
    ));

    let backup_group = preference_group(tr("Portable backup"));
    backup_group.set_description(Some(
        tr("Clipboard history is stored locally. Backups use password-based XChaCha20-Poly1305 encryption."),
    ));
    let backup_row = preference_row(
        tr("Encrypted backup"),
        profiles
            .distinct_name()
            .map(|name| {
                trf(
                    "Saves and restores only the profile “{name}”.",
                    &[("name", &glib::markup_escape_text(name))],
                )
            })
            .as_deref(),
        &export_button,
    );
    import_button.set_valign(gtk::Align::Center);
    backup_row.add_suffix(&import_button);
    backup_group.add(&backup_row);

    let page = preference_page(tr("Storage"), "drive-harddisk-symbolic");
    page.set_name(Some(STORAGE_PAGE_NAME));
    page.add(&profiles_group(parent, status_label, Rc::clone(&state)));
    page.add(&history_group);
    page.add(&backup_group);
    page
}

fn show_export_backup_dialog(
    parent: &gtk::Window,
    profile: &Profile,
    state: Rc<AppState>,
    path: PathBuf,
    status_label: &gtk::Label,
) {
    let dialog = gtk::Window::builder()
        .title(tr("Encrypt backup"))
        .modal(true)
        .transient_for(parent)
        .default_width(460)
        .build();
    let title = gtk::Label::new(Some(tr("Protect your backup")));
    title.set_xalign(0.0);
    title.add_css_class("dialog-title");
    let scope = gtk::DropDown::from_strings(&[tr("All history"), tr("Pinned only")]);
    let password = gtk::PasswordEntry::new();
    password.set_placeholder_text(Some(tr("Password (at least 8 characters)")));
    password.set_show_peek_icon(true);
    let confirmation = gtk::PasswordEntry::new();
    confirmation.set_placeholder_text(Some(tr("Confirm password")));
    confirmation.set_show_peek_icon(true);
    let include_settings = gtk::CheckButton::with_label(tr("Include settings"));
    include_settings.set_active(true);
    let dialog_status = gtk::Label::new(None);
    dialog_status.set_xalign(0.0);
    dialog_status.add_css_class("status-toast");
    let cancel = gtk::Button::with_label(tr("Cancel"));
    let export = gtk::Button::with_label(tr("Export Encrypted Backup"));
    export.add_css_class("suggested-action");

    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    {
        let dialog = dialog.clone();
        let profile = profile.clone();
        let status_label = status_label.clone();
        let scope = scope.clone();
        let password = password.clone();
        let confirmation = confirmation.clone();
        let include_settings = include_settings.clone();
        let dialog_status = dialog_status.clone();
        export.connect_clicked(move |_| {
            let password_text = password.text().to_string();
            if password_text != confirmation.text() {
                show_status(&dialog_status, tr("Passwords do not match"));
                return;
            }
            let mut entries = state
                .database
                .lock()
                .ok()
                .and_then(|database| database.get_history_for_backup().ok())
                .unwrap_or_default();
            if scope.selected() == 1 {
                entries.retain(|entry| entry.is_favorite);
            }
            if entries.is_empty() {
                show_status(
                    &dialog_status,
                    tr("There are no items in this backup scope"),
                );
                return;
            }
            let count = entries.len();
            let settings = include_settings
                .is_active()
                .then(|| HistoryProfiles::load_config(&profile));
            match yanklog_core::backup::write_encrypted(&path, &password_text, entries, settings) {
                Ok(()) => {
                    show_status(
                        &status_label,
                        &trf("Exported {count} encrypted items", &[("count", &count)]),
                    );
                    dialog.close();
                }
                Err(error) => show_status(
                    &dialog_status,
                    &i18n::backup_error(&error, "Could not export backup: {error}"),
                ),
            }
        });
    }

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    actions.append(&cancel);
    actions.append(&export);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.append(&title);
    content.append(&scope);
    content.append(&password);
    content.append(&confirmation);
    content.append(&include_settings);
    content.append(&dialog_status);
    content.append(&actions);
    dialog.set_child(Some(&content));
    dialog.present();
}

fn show_import_backup_dialog(
    parent: &gtk::Window,
    profile: &Profile,
    state: Rc<AppState>,
    path: PathBuf,
    status_label: &gtk::Label,
) {
    let dialog = gtk::Window::builder()
        .title(tr("Restore backup"))
        .modal(true)
        .transient_for(parent)
        .default_width(460)
        .build();
    let title = gtk::Label::new(Some(tr("Restore encrypted backup")));
    title.set_xalign(0.0);
    title.add_css_class("dialog-title");
    let note = settings_note(
        tr("Existing matching items are updated; other history remains untouched. Pinned state and timestamps are preserved."),
    );
    let password = gtk::PasswordEntry::new();
    password.set_placeholder_text(Some(tr("Backup password")));
    password.set_show_peek_icon(true);
    let include_settings = gtk::CheckButton::with_label(tr("Restore included settings"));
    include_settings.set_active(true);
    let dialog_status = gtk::Label::new(None);
    dialog_status.set_xalign(0.0);
    dialog_status.add_css_class("status-toast");
    let cancel = gtk::Button::with_label(tr("Cancel"));
    let restore = gtk::Button::with_label(tr("Restore Backup"));
    restore.add_css_class("suggested-action");

    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    {
        let dialog = dialog.clone();
        let profile = profile.clone();
        let status_label = status_label.clone();
        let password = password.clone();
        let include_settings = include_settings.clone();
        let dialog_status = dialog_status.clone();
        restore.connect_clicked(move |_| {
            let backup = match yanklog_core::backup::read_encrypted(&path, &password.text()) {
                Ok(backup) => backup,
                Err(error) => {
                    show_status(
                        &dialog_status,
                        &i18n::backup_error(&error, "Could not restore backup: {error}"),
                    );
                    return;
                }
            };
            let count = backup.entries.len();
            let restored = state
                .database
                .lock()
                .map(|database| {
                    backup
                        .entries
                        .iter()
                        .all(|entry| database.restore_entry(entry).is_ok())
                })
                .unwrap_or(false);
            if !restored {
                show_status(&dialog_status, tr("Could not restore every backup item"));
                return;
            }
            if include_settings.is_active() {
                if let Some(config) = backup.config {
                    if let Err(error) = HistoryProfiles::save_config(&profile, &config) {
                        show_status(
                            &dialog_status,
                            &trf(
                                "Items restored, but settings failed: {error}",
                                &[("error", &error)],
                            ),
                        );
                        return;
                    }
                    if let Ok(mut shared) = state.config.lock() {
                        *shared = config.clone();
                    }
                    apply_theme(&config);
                }
            }
            state.page_offset.set(0);
            refresh_with_current_query(&state);
            show_status(
                &status_label,
                &trf("Restored {count} encrypted items", &[("count", &count)]),
            );
            dialog.close();
        });
    }

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    actions.append(&cancel);
    actions.append(&restore);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.append(&title);
    content.append(&note);
    content.append(&password);
    content.append(&include_settings);
    content.append(&dialog_status);
    content.append(&actions);
    dialog.set_child(Some(&content));
    dialog.present();
}

fn settings_note(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_margin_start(0);
    label.add_css_class("settings-note");
    label
}

fn quick_picker_command_path() -> String {
    find_appimage_path()
        .or_else(find_current_exe_path)
        .or_else(find_yanklog_in_path)
        .or_else(find_known_yanklog_launcher)
        .unwrap_or_else(|| "yanklog".to_string())
}

fn quick_picker_command_text() -> String {
    if is_flatpak_build() {
        return format!("flatpak run {SANDBOXED_APP_ID} --pick");
    }
    if is_snap_build() {
        return "snap run yanklog --pick".to_string();
    }

    let command = format!(
        "{} --pick",
        shell_quote_for_display(&quick_picker_command_path())
    );

    if profile().dev {
        format!("env YANKLOG_DEV_MODE=1 YANKLOG_DISABLE_UPDATE_CHECK=1 {command}")
    } else {
        command
    }
}

fn find_yanklog_in_path() -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join("yanklog");
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().to_string());
        }
    }
    None
}

fn find_appimage_path() -> Option<String> {
    let path = std::env::var_os("APPIMAGE")?;
    let path = std::path::PathBuf::from(path);
    path.is_file().then(|| path.to_string_lossy().to_string())
}

fn find_current_exe_path() -> Option<String> {
    std::env::current_exe()
        .ok()
        .filter(|path| path.is_file())
        .map(|path| path.to_string_lossy().to_string())
}

fn find_known_yanklog_launcher() -> Option<String> {
    let mut candidates = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(std::path::PathBuf::from(home).join(".local/bin/yanklog"));
    }
    candidates.push(std::path::PathBuf::from("/usr/local/bin/yanklog"));
    candidates.push(std::path::PathBuf::from("/usr/bin/yanklog"));

    candidates
        .into_iter()
        .find(|path| path.is_file())
        .map(|path| path.to_string_lossy().to_string())
}

fn shell_quote_for_display(value: &str) -> String {
    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '_' | '-'))
    {
        return value.to_string();
    }

    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn show_quick_picker_shortcut_help(app: &adw::Application) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(tr("Quick picker shortcut"))
        .default_width(600)
        .default_height(520)
        .decorated(true)
        .build();

    let title = gtk::Label::new(Some(tr("Quick picker shortcut")));
    title.set_xalign(0.0);
    title.add_css_class("app-title");

    let shortcut_command = quick_picker_command_text();
    let intro = settings_note(
        tr("yanklog exposes the quick picker as a command. Bind this exact command in your Linux desktop keyboard settings:"),
    );
    let command = info_row(tr("Command"), &shortcut_command);
    let path_note = settings_note(
        tr("If a shortcut works in Terminal but not from the desktop, use the full path above. Desktop shortcuts often run with a smaller PATH than your shell."),
    );

    let instructions = [
        (
            "GNOME",
            tr("Settings > Keyboard > View and Customize Shortcuts > Custom Shortcuts > Add. Use the command above and choose your preferred shortcut."),
        ),
        (
            "KDE Plasma",
            tr("System Settings > Keyboard > Shortcuts > Add Command. Enter the command above, then assign the shortcut."),
        ),
        (
            "Xfce",
            tr("Settings > Keyboard > Application Shortcuts > Add. Enter the command above, then press the shortcut."),
        ),
        (
            "Cinnamon",
            tr("System Settings > Keyboard > Shortcuts > Custom Shortcuts > Add custom shortcut. Enter the command above and assign a binding."),
        ),
        (
            "LXQt",
            tr("Preferences > LXQt settings > Shortcut Keys > Add. Set the command above and choose the shortcut."),
        ),
    ];

    let panel = gtk::Box::new(gtk::Orientation::Vertical, 12);
    panel.add_css_class("settings-panel");
    panel.append(&intro);
    panel.append(&command);
    panel.append(&path_note);
    for (name, body) in instructions {
        panel.append(&instruction_section(name, body));
    }

    let status_label = gtk::Label::new(None);
    status_label.set_xalign(0.0);
    status_label.add_css_class("status-toast");

    let copy_button = gtk::Button::with_label(tr("Copy Command"));
    {
        let shortcut_command = shortcut_command.clone();
        let status_label = status_label.clone();
        copy_button.connect_clicked(move |_| {
            let _ = set_clipboard_text(&shortcut_command);
            show_status(&status_label, tr("Shortcut command copied"));
        });
    }

    let close_button = gtk::Button::with_label(tr("Close"));
    {
        let window = window.clone();
        close_button.connect_clicked(move |_| window.close());
    }

    let action_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    action_row.append(&copy_button);
    action_row.append(&spacer);
    action_row.append(&close_button);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.add_css_class("app-root");
    content.set_margin_top(16);
    content.set_margin_bottom(24);
    content.set_margin_start(24);
    content.set_margin_end(24);
    content.append(&title);
    content.append(&panel);
    content.append(&status_label);
    content.append(&action_row);

    window.set_child(Some(&content));
    window.present();
}

fn instruction_section(name: &str, body: &str) -> gtk::Box {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let title = gtk::Label::new(Some(name));
    title.set_xalign(0.0);
    title.add_css_class("dialog-title");
    let copy = settings_note(body);
    section.append(&title);
    section.append(&copy);
    section
}

fn show_error_dialog(parent: Option<&gtk::Window>, message: &str) {
    let Some(parent) = parent else {
        eprintln!("yanklog: {message}");
        return;
    };

    let dialog = gtk::Window::builder()
        .title("yanklog")
        .modal(true)
        .transient_for(parent)
        .default_width(360)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(18);
    content.set_margin_end(18);

    let label = gtk::Label::new(Some(message));
    label.set_wrap(true);
    label.set_xalign(0.0);
    let ok_button = gtk::Button::with_label(tr("OK"));
    ok_button.add_css_class("suggested-action");

    {
        let dialog = dialog.clone();
        ok_button.connect_clicked(move |_| dialog.close());
    }

    content.append(&label);
    content.append(&ok_button);
    dialog.set_child(Some(&content));
    dialog.present();
}
