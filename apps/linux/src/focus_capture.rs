//! Clipboard capture through GTK for desktops where arboard cannot reach the
//! clipboard: GNOME on Wayland without X11, as in the Flatpak build.
//!
//! Wayland only sends the current selection to the focused client, so a background
//! app learns of a copy in two ways. If yanklog owns the selection, another app
//! copying cancels it, which is reported even without focus. Otherwise the offer
//! yanklog last saw stops being readable once its source is replaced. Either way a
//! nearly transparent window takes focus for a moment, reads the new selection and closes.

use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use yanklog_core::{ClipboardContent, MAX_IMAGE_BYTES};

const PASSWORD_MANAGER_HINT: &str = "x-kde-passwordManagerHint";
const READ_TIMEOUT: Duration = Duration::from_secs(2);
const FOCUS_RETRY: Duration = Duration::from_millis(1500);
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(5);
/// Reads fail now and then while the source app is busy; a streak means the offer is gone.
const PROBE_FAILURES_BEFORE_CAPTURE: u32 = 2;

pub struct Hooks {
    /// Whether capture is paused.
    pub is_paused: Box<dyn Fn() -> bool>,
    pub save_images: Box<dyn Fn() -> bool>,
    /// Handles content, whether to record it, and whether GTK signaled a new offer.
    pub accept: Box<dyn Fn(ClipboardContent, bool, bool)>,
}

/// Marks the clipboard as holding nothing the user copied.
fn sentinel(process: u32, stamp: u128) -> String {
    format!("\u{200b}yanklog-{process}-{stamp}\u{200b}")
}

/// Also matches one from an earlier run, which the desktop can keep on the clipboard after
/// yanklog quits.
fn is_sentinel(text: &str) -> bool {
    text.strip_prefix("\u{200b}yanklog-")
        .and_then(|rest| rest.strip_suffix('\u{200b}'))
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(process, stamp)| {
            process.parse::<u32>().is_ok() && stamp.parse::<u128>().is_ok()
        })
}

struct Monitor {
    app: adw::Application,
    clipboard: gtk::gdk::Clipboard,
    hooks: Hooks,
    sentinel: String,
    last_formats: RefCell<String>,
    /// yanklog's own content (a copied entry or the sentinel) is on the clipboard.
    owned: Cell<bool>,
    capturing: Cell<bool>,
    probing: Cell<bool>,
    probe_failures: Cell<u32>,
    /// A capture already failed to read the current offer, so failed reads do not retrigger it.
    captured_offer: Cell<bool>,
    offer_changed: Cell<bool>,
    was_paused: Cell<bool>,
}

pub fn start(app: &adw::Application, poll_interval: Duration, hooks: Hooks) {
    let Some(display) = gtk::gdk::Display::default() else {
        eprintln!("No display; clipboard history is off.");
        return;
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let monitor = Rc::new(Monitor {
        app: app.clone(),
        clipboard: display.clipboard(),
        sentinel: sentinel(std::process::id(), stamp),
        hooks,
        last_formats: RefCell::new(String::new()),
        owned: Cell::new(false),
        capturing: Cell::new(false),
        probing: Cell::new(false),
        probe_failures: Cell::new(0),
        captured_offer: Cell::new(false),
        offer_changed: Cell::new(false),
        was_paused: Cell::new(false),
    });
    monitor.owned.set(monitor.clipboard.is_local());
    *monitor.last_formats.borrow_mut() = formats_text(&monitor.clipboard);
    monitor
        .offer_changed
        .set(has_image(monitor.clipboard.formats()));

    monitor.clipboard.connect_changed({
        let monitor = Rc::downgrade(&monitor);
        move |_| {
            if let Some(monitor) = monitor.upgrade() {
                monitor.on_changed();
            }
        }
    });
    glib::timeout_add_local(poll_interval, move || {
        monitor.tick();
        glib::ControlFlow::Continue
    });
}

/// Puts text on the clipboard through GTK. The text stays available while yanklog runs.
pub fn set_text(text: &str) -> bool {
    match gtk::gdk::Display::default() {
        Some(display) => {
            display.clipboard().set_text(text);
            true
        }
        None => false,
    }
}

pub fn set_png(png: &[u8]) -> bool {
    let Some(display) = gdk::Display::default() else {
        return false;
    };
    let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from(png)) else {
        return false;
    };
    display.clipboard().set_texture(&texture);
    true
}

/// A standalone Quick Pick has to keep serving the selection after its window closes.
pub fn keep_selection_alive(app: &gtk::Application) {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let clipboard = display.clipboard();
    let hold = app.hold();
    glib::timeout_add_seconds_local(1, move || {
        let _hold = &hold;
        if clipboard.is_local() {
            glib::ControlFlow::Continue
        } else {
            glib::ControlFlow::Break
        }
    });
}

fn has_image(formats: gdk::ContentFormats) -> bool {
    formats
        .union_deserialize_types()
        .contains_type(gdk::Texture::static_type())
}

fn formats_text(clipboard: &gtk::gdk::Clipboard) -> String {
    clipboard.formats().to_str().to_string()
}

impl Monitor {
    fn on_changed(self: &Rc<Self>) {
        if self.capturing.get() {
            return;
        }
        if self.clipboard.is_local() {
            self.owned.set(true);
            self.offer_changed.set(false);
        } else {
            self.offer_changed.set(true);
            if self.owned.replace(false) && !(self.hooks.is_paused)() && !self.was_paused.get() {
                // Another app took the selection from yanklog.
                self.capture(true);
            }
        }
    }

    fn tick(self: &Rc<Self>) {
        if self.capturing.get() || self.probing.get() {
            return;
        }
        if (self.hooks.is_paused)() {
            self.was_paused.set(true);
            return;
        }
        if self.was_paused.replace(false) {
            // Note what was copied while paused without saving it.
            self.capture(false);
            return;
        }

        if self.clipboard.is_local() {
            self.owned.set(true);
            return;
        }
        if self.owned.replace(false) {
            self.capture(true);
            return;
        }

        let formats = formats_text(&self.clipboard);
        if self.offer_changed.get() || formats != *self.last_formats.borrow() {
            self.capture(true);
            return;
        }
        if formats.is_empty() {
            // Nothing to watch; own the clipboard so the next copy cancels it.
            self.clipboard.set_text(&self.sentinel);
            self.owned.set(true);
            return;
        }
        self.probe();
    }

    /// Reads the offer yanklog last saw. A read that keeps failing means it was replaced.
    fn probe(self: &Rc<Self>) {
        self.probing.set(true);
        let monitor = Rc::clone(self);
        glib::spawn_future_local(async move {
            let readable = monitor.read_offer(false).await;
            monitor.probing.set(false);
            match readable {
                Some(content) => {
                    monitor.probe_failures.set(0);
                    monitor.captured_offer.set(false);
                    // Text that was already there when yanklog started, for example.
                    if let Some(content) = content {
                        monitor.accept(content, true, false);
                    }
                }
                None => {
                    let failures = monitor.probe_failures.get() + 1;
                    monitor.probe_failures.set(failures);
                    if failures >= PROBE_FAILURES_BEFORE_CAPTURE && !monitor.captured_offer.get() {
                        monitor.capture(true);
                    }
                }
            }
        });
    }

    /// Returns whether the offer was readable and any content worth observing.
    async fn read_offer(&self, capture: bool) -> Option<Option<ClipboardContent>> {
        let formats = self.clipboard.formats();
        let secret = formats.contain_mime_type(PASSWORD_MANAGER_HINT);
        if !secret {
            if formats.contain_mime_type("text/plain;charset=utf-8")
                || formats.contain_mime_type("text/plain")
                || formats.contain_mime_type("UTF8_STRING")
                || formats
                    .clone()
                    .union_deserialize_types()
                    .contains_type(String::static_type())
            {
                let read =
                    glib::future_with_timeout(READ_TIMEOUT, self.clipboard.read_text_future());
                match read.await {
                    Ok(Ok(Some(text))) if !text.is_empty() => {
                        return Some(Some(ClipboardContent::Text(text.to_string())));
                    }
                    Ok(Ok(_)) => {}
                    _ => return None,
                }
            }
            if capture && (self.hooks.save_images)() && has_image(formats.clone()) {
                let read =
                    glib::future_with_timeout(READ_TIMEOUT, self.clipboard.read_texture_future());
                if let Ok(Ok(Some(texture))) = read.await {
                    let png = texture.save_to_png_bytes();
                    return Some(
                        (png.len() <= MAX_IMAGE_BYTES)
                            .then(|| ClipboardContent::Image(png.to_vec())),
                    );
                }
            }
        }
        let mime_types = formats.mime_types();
        let first = mime_types.first()?;
        let read = glib::future_with_timeout(READ_TIMEOUT, async {
            let (stream, _) = self
                .clipboard
                .read_future(&[first.as_str()], glib::Priority::DEFAULT)
                .await?;
            // Opening the pipe alone can succeed for an offer whose owner has gone away.
            let result = stream.read_bytes_future(1, glib::Priority::DEFAULT).await;
            let _ = stream.close(gtk::gio::Cancellable::NONE);
            result
        });
        match read.await {
            Ok(Ok(bytes)) if !bytes.is_empty() => Some(None),
            _ => None,
        }
    }

    /// Takes focus long enough to receive the current selection, then reads it.
    fn capture(self: &Rc<Self>, record: bool) {
        if self.capturing.replace(true) {
            return;
        }

        let new_offer = self.offer_changed.replace(false);

        // A yanklog window that already has focus receives the selection directly.
        if self
            .app
            .active_window()
            .is_some_and(|window| window.is_active())
        {
            self.read_and_finish(None, record, new_offer);
            return;
        }

        let window = gtk::Window::builder()
            .application(&self.app)
            .title("yanklog")
            .decorated(false)
            .resizable(false)
            .default_width(1)
            .default_height(1)
            .build();
        window.set_opacity(0.01);

        let started = Rc::new(Cell::new(false));
        window.connect_is_active_notify({
            let monitor = Rc::clone(self);
            let started = Rc::clone(&started);
            move |window| {
                if window.is_active() && !started.replace(true) {
                    monitor.read_and_finish(Some(window.clone()), record, new_offer);
                }
            }
        });
        glib::timeout_add_local_once(FOCUS_RETRY, {
            let window = window.downgrade();
            let started = Rc::clone(&started);
            move || {
                if let Some(window) = window.upgrade() {
                    if !started.get() {
                        window.present();
                    }
                }
            }
        });
        glib::timeout_add_local_once(CAPTURE_TIMEOUT, {
            let monitor = Rc::clone(self);
            let window = window.downgrade();
            let started = Rc::clone(&started);
            move || {
                if !started.get() {
                    eprintln!("Clipboard capture did not get focus; skipped this copy.");
                    if let Some(window) = window.upgrade() {
                        window.close();
                    }
                    monitor.finish(false);
                }
            }
        });
        window.present();
    }

    fn read_and_finish(
        self: &Rc<Self>,
        window: Option<gtk::Window>,
        record: bool,
        new_offer: bool,
    ) {
        let monitor = Rc::clone(self);
        glib::spawn_future_local(async move {
            let read = monitor.read_offer(true).await;
            let read_ok = read.is_some();
            if let Some(Some(content)) = read {
                monitor.accept(content, record, new_offer);
            }
            if let Some(window) = window {
                window.close();
            }
            monitor.finish(read_ok);
        });
    }

    fn accept(&self, content: ClipboardContent, record: bool, new_offer: bool) {
        if self.clipboard.is_local()
            || self
                .clipboard
                .formats()
                .contain_mime_type(PASSWORD_MANAGER_HINT)
            || matches!(&content, ClipboardContent::Text(text) if is_sentinel(text))
        {
            return;
        }
        (self.hooks.accept)(content, record && !(self.hooks.is_paused)(), new_offer);
    }

    /// `read_ok` is false when the selection could not be read even with focus, for
    /// example because its owner quit; failed reads then do not trigger it again.
    fn finish(&self, read_ok: bool) {
        *self.last_formats.borrow_mut() = formats_text(&self.clipboard);
        self.probe_failures.set(0);
        self.captured_offer.set(!read_ok);
        self.owned.set(self.clipboard.is_local());
        self.capturing.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::{is_sentinel, sentinel};

    #[test]
    fn a_sentinel_from_any_run_is_recognized() {
        assert!(is_sentinel(&sentinel(2, 1_798_368_470_268_994_094)));
        assert!(!is_sentinel("yanklog-2-1798368470268994094"));
        assert!(!is_sentinel("\u{200b}yanklog-notes-1\u{200b}"));
        assert!(!is_sentinel(""));
    }
}
