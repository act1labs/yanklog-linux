//! Switching between history profiles and managing them.

use super::*;
use yanklog_core::{
    HistoryProfileError, HistoryProfiles, RecordingRules, DEFAULT_HISTORY_PROFILE_ID,
    MAX_HISTORY_PROFILE_NAME_CHARS,
};

/// The profiles as the interface shows them, the default one first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProfileList {
    pub(super) active: String,
    /// `(id, name)` of each profile.
    pub(super) items: Vec<(String, String)>,
}

impl ProfileList {
    pub(super) fn load() -> Self {
        let profiles = HistoryProfiles::load(&profile()).unwrap_or_default();
        let default = (
            DEFAULT_HISTORY_PROFILE_ID.to_string(),
            profiles
                .default_name()
                .unwrap_or_else(|| tr("Default"))
                .to_string(),
        );
        Self {
            active: profiles.active_id().to_string(),
            items: std::iter::once(default)
                .chain(
                    profiles
                        .added()
                        .iter()
                        .map(|added| (added.id.clone(), added.name.clone())),
                )
                .collect(),
        }
    }

    pub(super) fn active_index(&self) -> usize {
        self.items
            .iter()
            .position(|(id, _)| *id == self.active)
            .unwrap_or(0)
    }

    fn active_name(&self) -> &str {
        &self.items[self.active_index()].1
    }

    /// The active profile's name, when there is another one to tell it apart from.
    pub(super) fn distinct_name(&self) -> Option<&str> {
        (self.items.len() > 1).then(|| self.active_name())
    }
}

/// Doubles underscores, which menus otherwise take as access key markers.
pub(super) fn menu_label(name: &str) -> String {
    name.replace('_', "__")
}

/// The main window's profile button, and what it shows.
#[derive(Clone)]
pub(super) struct ProfileSwitcher {
    pub(super) button: gtk::MenuButton,
    label: gtk::Label,
    menu: gtk::gio::Menu,
    action: gtk::gio::SimpleAction,
    /// Shared with the tray, which lives on another thread.
    pub(super) list: Arc<Mutex<ProfileList>>,
    switching: Rc<Cell<bool>>,
}

impl ProfileSwitcher {
    pub(super) fn new() -> Self {
        let list = ProfileList::load();
        let label = gtk::Label::new(None);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars(18);
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        content.append(&gtk::Image::from_icon_name("avatar-default-symbolic"));
        content.append(&label);
        let menu = gtk::gio::Menu::new();
        let button = gtk::MenuButton::builder()
            .child(&content)
            .always_show_arrow(true)
            .menu_model(&menu)
            .build();
        let switcher = Self {
            button,
            label,
            menu,
            action: gtk::gio::SimpleAction::new_stateful(
                "switch-profile",
                Some(glib::VariantTy::STRING),
                &list.active.to_variant(),
            ),
            list: Arc::new(Mutex::new(list)),
            switching: Rc::new(Cell::new(false)),
        };
        switcher.show_list();
        switcher
    }

    /// Adds the actions behind the button's menu.
    pub(super) fn connect(&self, app: &adw::Application, state: &Rc<AppState>) {
        self.action.connect_activate({
            let state = Rc::clone(state);
            move |_, id| {
                if let Some(id) = id.and_then(|id| id.get::<String>()) {
                    switch_profile(&state, &id);
                }
            }
        });
        app.add_action(&self.action);

        let new_profile = gtk::gio::SimpleAction::new("new-profile", None);
        new_profile.connect_activate({
            let app = app.clone();
            let state = Rc::clone(state);
            move |_, _| {
                if let Some(window) = app.active_window() {
                    let state = Rc::clone(&state);
                    show_new_profile_dialog(&window, Rc::clone(&state), move |id| {
                        switch_profile(&state, id)
                    });
                }
            }
        });
        app.add_action(&new_profile);

        let manage = gtk::gio::SimpleAction::new("manage-profiles", None);
        manage.connect_activate({
            let app = app.clone();
            let state = Rc::clone(state);
            move |_, _| {
                show_preferences_window(&app, &profile(), Rc::clone(&state));
                let settings = app
                    .windows()
                    .into_iter()
                    .find_map(|window| window.downcast::<adw::PreferencesWindow>().ok());
                if let Some(settings) = settings {
                    settings.set_visible_page_name(STORAGE_PAGE_NAME);
                }
            }
        });
        app.add_action(&manage);
    }

    pub(super) fn current(&self) -> ProfileList {
        self.list
            .lock()
            .map(|list| list.clone())
            .unwrap_or_else(|_| ProfileList::load())
    }

    /// Reads the profiles again after a change and updates the button and its menu.
    fn reload(&self) {
        if let Ok(mut list) = self.list.lock() {
            *list = ProfileList::load();
        }
        self.show_list();
    }

    fn show_list(&self) {
        let list = self.current();
        let name = list.active_name();
        self.label.set_text(name);
        // The icon stands for the word, so spell it out on hover and for screen readers.
        let description = trf("Profile: {name}", &[("name", &name)]);
        self.button.set_tooltip_text(Some(&description));
        self.button
            .update_property(&[gtk::accessible::Property::Label(&description)]);
        self.action.set_state(&list.active.to_variant());

        let profiles = gtk::gio::Menu::new();
        for (id, name) in &list.items {
            let item = gtk::gio::MenuItem::new(Some(&menu_label(name)), None);
            item.set_action_and_target_value(Some("app.switch-profile"), Some(&id.to_variant()));
            profiles.append_item(&item);
        }
        let manage = gtk::gio::Menu::new();
        manage.append(Some(tr("New profile…")), Some("app.new-profile"));
        manage.append(Some(tr("Manage profiles…")), Some("app.manage-profiles"));
        self.menu.remove_all();
        self.menu.append_section(None, &profiles);
        self.menu.append_section(None, &manage);
    }
}

/// Opens another profile's history and makes it the one shown and recorded to.
pub(super) fn switch_profile(state: &AppState, id: &str) {
    let switcher = &state.profiles;
    if switcher.current().active == id || switcher.switching.replace(true) {
        return;
    }
    // Reading the key can wait for the keyring to be unlocked, so stay responsive.
    let id = id.to_string();
    let open = {
        let id = id.clone();
        move || open_database_with_secure_key(&profile(), &id, false)
    };
    let state = state.clone_for_callbacks();
    run_in_background(open, move |result| {
        state.profiles.switching.set(false);
        let switched = result.and_then(|database| show_profile(&state, &id, database));
        if let Err(error) = switched {
            let window = state.list.root().and_downcast::<gtk::Window>();
            show_error_dialog(
                window.as_ref(),
                &trf("Could not switch profile: {error}", &[("error", &error)]),
            );
        }
    });
}

fn show_profile(state: &AppState, id: &str, database: Database) -> Result<(), String> {
    {
        // Hold both locks, so a copy is never judged by one profile's rules and saved
        // to another's history. Recording takes them in the same order.
        let unavailable = || tr("the database is unavailable").to_string();
        let mut current_database = state.database.lock().map_err(|_| unavailable())?;
        let mut current_config = state.config.lock().map_err(|_| unavailable())?;
        HistoryProfiles::set_active(&profile(), id).map_err(|error| error_text(&error))?;
        *current_database = database;
        *current_config = HistoryProfiles::load_config(&profile());
    }

    // Other windows show, or would act on, the previous profile's history.
    for window in gtk::Window::list_toplevels() {
        if let Ok(window) = window.downcast::<gtk::Window>() {
            if ![MAIN_WINDOW_NAME, UPDATE_WINDOW_NAME].contains(&window.widget_name().as_str()) {
                window.close();
            }
        }
    }
    state.last_deleted.replace(None);
    state.undo_button.set_visible(false);
    state.page_offset.set(0);
    state.search_entry.set_text("");
    // Rows are matched by entry id, which means nothing in another database.
    while let Some(row) = state.list.row_at_index(0) {
        state.list.remove(&row);
    }
    state.row_keys.borrow_mut().clear();
    refresh_entries(state, None);

    state.profiles.reload();
    show_status(
        &state.status_label,
        &trf(
            "Switched to {name}",
            &[("name", &state.profiles.current().active_name())],
        ),
    );
    Ok(())
}

/// The Settings group that lists the profiles.
pub(super) fn profiles_group(
    parent: &gtk::Window,
    status_label: &gtk::Label,
    state: Rc<AppState>,
) -> adw::PreferencesGroup {
    let group = preference_group(tr("Profiles"));
    group.set_description(Some(tr(
        "Each profile keeps its own encrypted history and recording rules. Only the active profile records what you copy.",
    )));
    let rows = ProfileRows {
        group: group.downgrade(),
        parent: parent.downgrade(),
        status_label: status_label.clone(),
        state,
        shown: Rc::new(RefCell::new(Vec::new())),
    };
    rows.show();
    group
}

#[derive(Clone)]
struct ProfileRows {
    group: glib::WeakRef<adw::PreferencesGroup>,
    parent: glib::WeakRef<gtk::Window>,
    status_label: gtk::Label,
    state: Rc<AppState>,
    shown: Rc<RefCell<Vec<glib::WeakRef<adw::ActionRow>>>>,
}

impl ProfileRows {
    fn show(&self) {
        let Some(group) = self.group.upgrade() else {
            return;
        };
        for row in self.shown.take().iter().filter_map(|row| row.upgrade()) {
            group.remove(&row);
        }
        let list = self.state.profiles.current();
        for (id, name) in &list.items {
            self.add(&group, self.profile_row(id, name, *id == list.active));
        }

        let create = gtk::Button::with_label(tr("New profile…"));
        create.connect_clicked({
            let rows = self.clone();
            move |_| {
                let Some(parent) = rows.parent.upgrade() else {
                    return;
                };
                let created = rows.clone();
                show_new_profile_dialog(&parent, Rc::clone(&rows.state), move |_| {
                    created.show();
                    show_status(&created.status_label, tr("Profile created"));
                });
            }
        });
        self.add(
            &group,
            preference_row(
                tr("Add a profile"),
                Some(tr(
                    "It starts empty, with the active profile's recording rules.",
                )),
                &create,
            ),
        );
    }

    fn add(&self, group: &adw::PreferencesGroup, row: adw::ActionRow) {
        group.add(&row);
        self.shown.borrow_mut().push(row.downgrade());
    }

    fn profile_row(&self, id: &str, name: &str, active: bool) -> adw::ActionRow {
        let rename = gtk::Button::with_label(tr("Rename"));
        rename.connect_clicked({
            let rows = self.clone();
            let id = id.to_string();
            let name = name.to_string();
            move |_| rows.rename(&id, &name)
        });
        let row = preference_row(
            &glib::markup_escape_text(name),
            active.then(|| tr("Active")),
            &rename,
        );
        if id != DEFAULT_HISTORY_PROFILE_ID {
            let delete = gtk::Button::with_label(tr("Delete…"));
            delete.set_valign(gtk::Align::Center);
            delete.add_css_class("destructive-action");
            delete.set_sensitive(!active);
            if active {
                delete.set_tooltip_text(Some(tr("Switch to another profile to delete this one.")));
            }
            delete.connect_clicked({
                let rows = self.clone();
                let id = id.to_string();
                let name = name.to_string();
                move |_| rows.confirm_delete(&id, &name)
            });
            row.add_suffix(&delete);
        }
        row
    }

    fn rename(&self, id: &str, name: &str) {
        let Some(parent) = self.parent.upgrade() else {
            return;
        };
        let rows = self.clone();
        let id = id.to_string();
        show_name_dialog(
            &parent,
            tr("Rename profile"),
            tr("Rename"),
            name,
            move |name| {
                HistoryProfiles::rename(&profile(), &id, name)
                    .map_err(|error| error_text(&error))?;
                rows.state.profiles.reload();
                rows.show();
                show_status(&rows.status_label, tr("Profile renamed"));
                Ok(())
            },
        );
    }

    fn confirm_delete(&self, id: &str, name: &str) {
        let Some(parent) = self.parent.upgrade() else {
            return;
        };
        let message = settings_note(&trf(
            "“{name}” and its whole history, pinned items included, will be deleted. This cannot be undone.",
            &[("name", &name)],
        ));
        message.set_max_width_chars(50);
        let delete = gtk::Button::with_label(tr("Delete profile"));
        delete.add_css_class("destructive-action");
        let (dialog, status) =
            profile_dialog(&parent, tr("Delete this profile?"), &message, &delete);
        delete.connect_clicked({
            let rows = self.clone();
            let id = id.to_string();
            let dialog = dialog.clone();
            move |_| {
                // The profile may be the one that is just being opened.
                if rows.state.profiles.switching.get() {
                    return;
                }
                if let Err(error) = HistoryProfiles::delete(&profile(), &id) {
                    show_status(&status, &error_text(&error));
                    return;
                }
                let deleted = id.clone();
                thread::spawn(move || {
                    if let Err(error) = delete_database_key(&profile(), &deleted) {
                        eprintln!("Could not remove the deleted profile's key: {error}");
                    }
                });
                rows.state.profiles.reload();
                rows.show();
                show_status(&rows.status_label, tr("Profile deleted"));
                dialog.close();
            }
        });
        dialog.present();
    }
}

fn show_new_profile_dialog(
    parent: &gtk::Window,
    state: Rc<AppState>,
    on_created: impl Fn(&str) + 'static,
) {
    show_name_dialog(parent, tr("New profile"), tr("Create"), "", move |name| {
        let rules = RecordingRules::from(&HistoryProfiles::load_config(&profile()));
        let id =
            HistoryProfiles::create(&profile(), name, rules).map_err(|error| error_text(&error))?;
        state.profiles.reload();
        on_created(&id);
        Ok(())
    });
}

/// Asks for a profile name. Stays open and shows the error if `on_submit` fails.
fn show_name_dialog(
    parent: &gtk::Window,
    title: &str,
    confirm_label: &str,
    name: &str,
    on_submit: impl Fn(&str) -> Result<(), String> + 'static,
) {
    let entry = gtk::Entry::new();
    entry.set_text(name);
    entry.set_placeholder_text(Some(tr("Profile name")));
    entry.set_activates_default(true);
    let confirm = gtk::Button::with_label(confirm_label);
    confirm.add_css_class("suggested-action");
    let (dialog, status) = profile_dialog(parent, title, &entry, &confirm);
    dialog.set_default_widget(Some(&confirm));
    confirm.connect_clicked({
        let dialog = dialog.clone();
        let entry = entry.clone();
        move |_| match on_submit(&entry.text()) {
            Ok(()) => dialog.close(),
            Err(error) => show_status(&status, &error),
        }
    });
    dialog.present();
    entry.grab_focus();
}

/// A small dialog with a cancel button, returned with the label that shows its errors.
fn profile_dialog(
    parent: &gtk::Window,
    title: &str,
    body: &impl IsA<gtk::Widget>,
    confirm: &gtk::Button,
) -> (gtk::Window, gtk::Label) {
    let dialog = gtk::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(parent)
        .default_width(420)
        .build();
    let heading = gtk::Label::new(Some(title));
    heading.set_xalign(0.0);
    heading.add_css_class("dialog-title");
    let status = gtk::Label::new(None);
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.add_css_class("status-toast");
    let cancel = gtk::Button::with_label(tr("Cancel"));
    cancel.connect_clicked({
        let dialog = dialog.clone();
        move |_| dialog.close()
    });
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    actions.append(&cancel);
    actions.append(confirm);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.append(&heading);
    content.append(body);
    content.append(&status);
    content.append(&actions);
    dialog.set_child(Some(&content));
    (dialog, status)
}

pub(super) fn error_text(error: &HistoryProfileError) -> String {
    match error {
        HistoryProfileError::EmptyName => tr("Enter a profile name.").to_string(),
        HistoryProfileError::NameTooLong => trf(
            "Profile names can have at most {count} characters.",
            &[("count", &MAX_HISTORY_PROFILE_NAME_CHARS)],
        ),
        HistoryProfileError::DuplicateName => {
            tr("Another profile already has this name.").to_string()
        }
        HistoryProfileError::NotFound => tr("The profile no longer exists.").to_string(),
        HistoryProfileError::Active => {
            tr("Switch to another profile to delete this one.").to_string()
        }
        HistoryProfileError::Storage(error) => trf(
            "Could not read or save the profile list: {error}",
            &[("error", error)],
        ),
    }
}

/// Opens the active profile when yanklog starts. If only that profile fails, for
/// example because its key is gone, opens the default one and returns a message.
pub(super) fn open_active_profile(
    wait_for_keyring: bool,
) -> Result<(Database, Option<String>), String> {
    let profile = profile();
    let open = |id: &str, wait| open_database_with_secure_key(&profile, id, wait);
    let profiles = match HistoryProfiles::load(&profile) {
        Ok(profiles) => profiles,
        Err(error) => {
            let database = open(DEFAULT_HISTORY_PROFILE_ID, wait_for_keyring)?;
            return Ok((database, Some(error_text(&error))));
        }
    };
    let active = profiles.active_id();
    let error = match open(active, wait_for_keyring) {
        Ok(database) => return Ok((database, None)),
        Err(error) => error,
    };
    if active == DEFAULT_HISTORY_PROFILE_ID {
        return Err(error);
    }
    let Ok(database) = open(DEFAULT_HISTORY_PROFILE_ID, false) else {
        return Err(error);
    };
    HistoryProfiles::set_active(&profile, DEFAULT_HISTORY_PROFILE_ID)
        .map_err(|error| error_text(&error))?;
    let name = profiles
        .added()
        .iter()
        .find(|added| added.id == active)
        .map_or("", |added| added.name.as_str());
    Ok((
        database,
        Some(trf(
            "Could not open the profile “{name}”, so yanklog switched to the default one: {error}",
            &[("name", &name), ("error", &error)],
        )),
    ))
}
