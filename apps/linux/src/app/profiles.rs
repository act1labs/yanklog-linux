//! Switching between history profiles and managing them.

use super::*;
use yanklog_core::{
    HistoryProfileError, HistoryProfiles, ProfileLook, RecordingRules, DEFAULT_HISTORY_PROFILE_ID,
    MAX_HISTORY_PROFILE_NAME_CHARS,
};

/// `(id, icon name, label)`. Every icon is in Adwaita, which GTK falls back to.
const ICONS: &[(&str, &str, &str)] = &[
    ("person", "avatar-default-symbolic", "Person"),
    ("home", "user-home-symbolic", "Home"),
    ("document", "x-office-document-symbolic", "Document"),
    ("terminal", "utilities-terminal-symbolic", "Terminal"),
    ("book", "accessories-dictionary-symbolic", "Book"),
    (
        "calculator",
        "accessories-calculator-symbolic",
        "Calculator",
    ),
    ("calendar", "x-office-calendar-symbolic", "Calendar"),
    ("web", "web-browser-symbolic", "Web"),
    ("camera", "camera-photo-symbolic", "Camera"),
    ("music", "audio-headphones-symbolic", "Music"),
    ("people", "system-users-symbolic", "People"),
    ("design", "applications-graphics-symbolic", "Design"),
    ("star", "starred-symbolic", "Star"),
    ("heart", "emote-love-symbolic", "Heart"),
    ("games", "input-gaming-symbolic", "Games"),
    ("food", "emoji-food-symbolic", "Food"),
    ("travel", "airplane-mode-symbolic", "Travel"),
    ("lock", "system-lock-screen-symbolic", "Lock"),
];

/// `(id, label, color)`.
const COLORS: &[(&str, &str, &str)] = &[
    ("blue", "Blue", "#3584e4"),
    ("teal", "Teal", "#2190a4"),
    ("green", "Green", "#3a944a"),
    ("yellow", "Yellow", "#c88800"),
    ("orange", "Orange", "#ed5b00"),
    ("red", "Red", "#e62d42"),
    ("pink", "Pink", "#d56199"),
    ("purple", "Purple", "#b05fd0"),
];

fn icon_name(look: &ProfileLook) -> &'static str {
    ICONS
        .iter()
        .find(|(id, ..)| Some(*id) == look.icon.as_deref())
        .unwrap_or(&ICONS[0])
        .1
}

fn color_id(look: &ProfileLook) -> Option<&'static str> {
    COLORS
        .iter()
        .map(|(id, ..)| *id)
        .find(|id| Some(*id) == look.color.as_deref())
}

/// A class for each color, and the active profile's one for the parts that follow it.
fn color_css(active: &ProfileLook) -> String {
    let mut css = String::new();
    for (id, _, color) in COLORS {
        css += &format!(".profile-color-{id} {{ color: {color}; }}\n");
        if Some(*id) == color_id(active) {
            // Text needs more contrast: darker on light themes, lighter on dark ones.
            css += &format!(
                "@define-color profile_color {color};\n\
                 @define-color profile_text_color mix({color}, @window_fg_color, 0.3);\n"
            );
        }
    }
    css
}

/// Colors the app's windows after the active profile.
pub(super) fn show_profile_color(list: &ProfileList) {
    thread_local! {
        static PROVIDER: gtk::CssProvider = {
            let provider = gtk::CssProvider::new();
            if let Some(display) = gtk::gdk::Display::default() {
                // Above the app's stylesheet, whose defaults this replaces.
                gtk::style_context_add_provider_for_display(
                    &display,
                    &provider,
                    gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
                );
            }
            provider
        };
    }
    PROVIDER.with(|provider| provider.load_from_data(&color_css(&list.active_item().look)));
}

fn show_look(image: &gtk::Image, look: &ProfileLook) {
    image.set_icon_name(Some(icon_name(look)));
    for (id, ..) in COLORS {
        image.remove_css_class(&format!("profile-color-{id}"));
    }
    if let Some(color) = color_id(look) {
        image.add_css_class(&format!("profile-color-{color}"));
    }
}

/// A profile as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProfileItem {
    pub(super) id: String,
    pub(super) name: String,
    look: ProfileLook,
}

/// The profiles as the interface shows them, the default one first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProfileList {
    pub(super) active: String,
    pub(super) items: Vec<ProfileItem>,
}

impl ProfileList {
    pub(super) fn load() -> Self {
        let profiles = HistoryProfiles::load(&profile()).unwrap_or_default();
        let default = ProfileItem {
            id: DEFAULT_HISTORY_PROFILE_ID.to_string(),
            name: profiles
                .default_name()
                .unwrap_or_else(|| tr("Default"))
                .to_string(),
            look: profiles.default_look().clone(),
        };
        Self {
            active: profiles.active_id().to_string(),
            items: std::iter::once(default)
                .chain(profiles.added().iter().map(|added| ProfileItem {
                    id: added.id.clone(),
                    name: added.name.clone(),
                    look: added.look.clone(),
                }))
                .collect(),
        }
    }

    pub(super) fn active_index(&self) -> usize {
        self.items
            .iter()
            .position(|item| item.id == self.active)
            .unwrap_or(0)
    }

    fn active_item(&self) -> &ProfileItem {
        &self.items[self.active_index()]
    }

    /// The active profile's name, when there is another one to tell it apart from.
    pub(super) fn distinct_name(&self) -> Option<&str> {
        (self.items.len() > 1).then(|| self.active_item().name.as_str())
    }
}

/// Doubles underscores, which the tray menu otherwise takes as access key markers.
pub(super) fn menu_label(name: &str) -> String {
    name.replace('_', "__")
}

/// The main window's profile button, and what it shows.
#[derive(Clone)]
pub(super) struct ProfileSwitcher {
    pub(super) button: gtk::MenuButton,
    icon: gtk::Image,
    label: gtk::Label,
    menu: gtk::Popover,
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
        let icon = gtk::Image::new();
        content.append(&icon);
        content.append(&label);
        let menu = gtk::Popover::new();
        let button = gtk::MenuButton::builder()
            .child(&content)
            .always_show_arrow(true)
            .popover(&menu)
            .build();
        // The tooltip would cover the open menu.
        menu.connect_visible_notify({
            let button = button.downgrade();
            move |menu| {
                if let Some(button) = button.upgrade() {
                    button.set_has_tooltip(!menu.is_visible());
                }
            }
        });
        let switcher = Self {
            button,
            icon,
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
        let active = list.active_item();
        show_profile_color(&list);
        show_look(&self.icon, &active.look);
        self.label.set_text(&active.name);
        // The icon stands for the word, so spell it out on hover and for screen readers.
        let description = trf("Profile: {name}", &[("name", &active.name)]);
        self.button.set_tooltip_text(Some(&description));
        self.button
            .update_property(&[gtk::accessible::Property::Label(&description)]);
        self.action.set_state(&list.active.to_variant());

        // Menu models cannot show an icon next to a choice, so build the rows here.
        let rows = gtk::Box::new(gtk::Orientation::Vertical, 2);
        for item in &list.items {
            let row = self.menu_row(&item.name, "app.switch-profile", Some(item));
            if item.id == list.active {
                let check = gtk::Image::from_icon_name("object-select-symbolic");
                if let Some(content) = row.child().and_downcast::<gtk::Box>() {
                    content.append(&check);
                }
                row.update_state(&[gtk::accessible::State::Selected(Some(true))]);
            }
            rows.append(&row);
        }
        rows.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        rows.append(&self.menu_row(tr("New profile…"), "app.new-profile", None));
        rows.append(&self.menu_row(tr("Manage profiles…"), "app.manage-profiles", None));
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(420)
            .child(&rows)
            .build();
        self.menu.set_child(Some(&scroll));
    }

    fn menu_row(&self, text: &str, action: &str, item: Option<&ProfileItem>) -> gtk::Button {
        let label = gtk::Label::new(Some(text));
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars(MAX_HISTORY_PROFILE_NAME_CHARS as i32);
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        if let Some(item) = item {
            let icon = gtk::Image::new();
            show_look(&icon, &item.look);
            content.append(&icon);
        }
        content.append(&label);
        let row = gtk::Button::builder().child(&content).build();
        row.add_css_class("profile-menu-row");
        row.update_property(&[gtk::accessible::Property::Label(text)]);
        let target = item.map(|item| item.id.to_variant());
        let action = action.to_string();
        let menu = self.menu.downgrade();
        row.connect_clicked(move |row| {
            if let Some(menu) = menu.upgrade() {
                menu.popdown();
            }
            // Running the action may rebuild this menu, which has to close first.
            if let Err(error) = row.activate_action(&action, target.as_ref()) {
                eprintln!("Could not run {action}: {error}");
            }
        });
        row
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
            &[("name", &state.profiles.current().active_item().name)],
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
        for item in &list.items {
            self.add(&group, self.profile_row(item, item.id == list.active));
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
                Some(tr("It starts with an empty history.")),
                &create,
            ),
        );
    }

    fn add(&self, group: &adw::PreferencesGroup, row: adw::ActionRow) {
        group.add(&row);
        self.shown.borrow_mut().push(row.downgrade());
    }

    fn profile_row(&self, item: &ProfileItem, active: bool) -> adw::ActionRow {
        let ProfileItem { id, name, look } = item;
        let edit = gtk::Button::with_label(tr("Edit…"));
        edit.connect_clicked({
            let rows = self.clone();
            let item = item.clone();
            move |_| rows.edit(&item)
        });
        let row = preference_row(
            &glib::markup_escape_text(name),
            active.then(|| tr("Active")),
            &edit,
        );
        let icon = gtk::Image::new();
        show_look(&icon, look);
        row.add_prefix(&icon);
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

    fn edit(&self, item: &ProfileItem) {
        let Some(parent) = self.parent.upgrade() else {
            return;
        };
        let rows = self.clone();
        let ProfileItem { id, name, look } = item.clone();
        let form = ProfileForm::new(&name, &look);
        show_profile_form(&parent, tr("Edit profile"), tr("Save"), form, move |form| {
            // Saving an unchanged "Default" would keep it from following the language.
            let text = form.name.text();
            let new_name = (text != name).then_some(text.as_str());
            HistoryProfiles::edit(&profile(), &id, new_name, form.look())
                .map_err(|error| error_text(&error))?;
            rows.state.profiles.reload();
            rows.show();
            show_status(&rows.status_label, tr("Profile updated"));
            Ok(())
        });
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
    let form = ProfileForm::new("", &ProfileLook::default());
    let rules =
        gtk::DropDown::from_strings(&[tr("Same as the active profile"), tr("Standard settings")]);
    form.add(tr("Recording rules"), &rules);
    form.content.append(&settings_note(tr(
        "What to save, for how long and what to ignore. You can change them later in Settings.",
    )));
    show_profile_form(parent, tr("New profile"), tr("Create"), form, move |form| {
        let config = if rules.selected() == 0 {
            HistoryProfiles::load_config(&profile())
        } else {
            Config::default()
        };
        let rules = RecordingRules::from(&config);
        let id = HistoryProfiles::create(&profile(), &form.name.text(), form.look(), rules)
            .map_err(|error| error_text(&error))?;
        state.profiles.reload();
        on_created(&id);
        Ok(())
    });
}

/// The fields for a profile's name and look.
struct ProfileForm {
    content: gtk::Box,
    name: gtk::Entry,
    icons: Vec<gtk::ToggleButton>,
    /// "No color" comes first, then one for each of [`COLORS`].
    colors: Vec<gtk::ToggleButton>,
}

impl ProfileForm {
    fn new(name: &str, look: &ProfileLook) -> Self {
        let entry = gtk::Entry::new();
        entry.set_text(name);
        entry.set_placeholder_text(Some(tr("Profile name")));
        entry.set_activates_default(true);

        let shown_icon = icon_name(look);
        let icons = choices(ICONS.iter().map(|(_, icon, label)| {
            let image = gtk::Image::from_icon_name(icon);
            (image, tr(label), *icon == shown_icon)
        }));
        let shown_color = color_id(look);
        let none = gtk::Image::from_icon_name("action-unavailable-symbolic");
        let colors = choices(
            std::iter::once((none, tr("No color"), shown_color.is_none())).chain(
                COLORS.iter().map(|(id, label, _)| {
                    let swatch = gtk::Image::from_icon_name("media-record-symbolic");
                    swatch.add_css_class(&format!("profile-color-{id}"));
                    (swatch, tr(label), Some(*id) == shown_color)
                }),
            ),
        );

        let form = Self {
            content: gtk::Box::new(gtk::Orientation::Vertical, 6),
            name: entry,
            icons,
            colors,
        };
        form.content.append(&form.name);
        form.add(tr("Icon"), &choice_grid(&form.icons));
        form.add(tr("Color"), &choice_grid(&form.colors));
        form
    }

    fn add(&self, title: &str, field: &(impl IsA<gtk::Widget> + IsA<gtk::Accessible>)) {
        let label = gtk::Label::new(Some(title));
        label.set_xalign(0.0);
        label.set_margin_top(6);
        label.add_css_class("section-title");
        self.content.append(&label);
        self.content.append(field);
        field.update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
    }

    fn look(&self) -> ProfileLook {
        let chosen =
            |buttons: &[gtk::ToggleButton]| buttons.iter().position(|button| button.is_active());
        ProfileLook {
            // The first of each is what a profile without a look shows.
            icon: chosen(&self.icons)
                .filter(|index| *index > 0)
                .map(|index| ICONS[index].0.to_string()),
            color: chosen(&self.colors)
                .filter(|index| *index > 0)
                .map(|index| COLORS[index - 1].0.to_string()),
        }
    }
}

/// Toggle buttons of which one is always chosen, from `(image, label, chosen)`.
fn choices(
    options: impl Iterator<Item = (gtk::Image, &'static str, bool)>,
) -> Vec<gtk::ToggleButton> {
    let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
    for (image, label, chosen) in options {
        let button = gtk::ToggleButton::builder().child(&image).build();
        button.add_css_class("profile-choice");
        button.set_tooltip_text(Some(label));
        button.update_property(&[gtk::accessible::Property::Label(label)]);
        button.set_group(buttons.first());
        button.set_active(chosen);
        buttons.push(button);
    }
    buttons
}

/// Rows of nine, which both the icons and the colors fill.
fn choice_grid(buttons: &[gtk::ToggleButton]) -> gtk::Grid {
    const COLUMNS: usize = 9;
    let grid = gtk::Grid::new();
    grid.set_row_spacing(4);
    grid.set_column_spacing(4);
    for (index, button) in buttons.iter().enumerate() {
        grid.attach(
            button,
            (index % COLUMNS) as i32,
            (index / COLUMNS) as i32,
            1,
            1,
        );
    }
    grid
}

/// Shows a profile form. Stays open and shows the error if `on_submit` fails.
fn show_profile_form(
    parent: &gtk::Window,
    title: &str,
    confirm_label: &str,
    form: ProfileForm,
    on_submit: impl Fn(&ProfileForm) -> Result<(), String> + 'static,
) {
    let confirm = gtk::Button::with_label(confirm_label);
    confirm.add_css_class("suggested-action");
    let (dialog, status) = profile_dialog(parent, title, &form.content, &confirm);
    dialog.set_default_widget(Some(&confirm));
    let name = form.name.clone();
    confirm.connect_clicked({
        let dialog = dialog.clone();
        move |_| match on_submit(&form) {
            Ok(()) => dialog.close(),
            Err(error) => show_status(&status, &error),
        }
    });
    dialog.present();
    name.grab_focus();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_looks_fall_back_to_the_usual_one() {
        let look = |icon: &str, color: &str| ProfileLook {
            icon: Some(icon.to_string()),
            color: Some(color.to_string()),
        };
        assert_eq!(icon_name(&look("home", "red")), "user-home-symbolic");
        assert_eq!(color_id(&look("home", "red")), Some("red"));
        for unknown in [look("newer", "newer"), ProfileLook::default()] {
            assert_eq!(icon_name(&unknown), ICONS[0].1);
            assert_eq!(color_id(&unknown), None);
        }
    }

    #[test]
    fn every_look_has_a_translation() {
        let labels = ICONS.iter().map(|icon| icon.2);
        for label in labels.chain(COLORS.iter().map(|color| color.1)) {
            assert!(i18n::has_translation(label), "{label}");
        }
    }

    #[test]
    fn only_a_chosen_color_replaces_the_usual_green() {
        let css = |color: Option<&str>| {
            color_css(&ProfileLook {
                icon: None,
                color: color.map(str::to_string),
            })
        };
        assert!(css(Some("red")).contains("profile_color #e62d42;"));
        assert!(!css(None).contains("@define-color"));
        assert!(!css(Some("newer")).contains("@define-color"));
    }
}
