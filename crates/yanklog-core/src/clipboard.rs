use arboard::{Clipboard, ImageData};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder, ImageFormat};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::sync::Mutex;

pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;

pub enum ClipboardContent {
    Text(String),
    Image(Vec<u8>),
}

#[derive(PartialEq, Eq)]
enum SeenContent {
    Text(String),
    Image([u8; 32]),
}

pub struct ClipboardMonitor {
    last_content: Mutex<Option<SeenContent>>,
    // On Linux, the clipboard owner must stay alive to serve paste requests.
    clipboard_owner: Mutex<Option<Clipboard>>,
}

impl ClipboardMonitor {
    pub fn new(_poll_interval_ms: u64) -> Self {
        Self {
            last_content: Mutex::new(None),
            clipboard_owner: Mutex::new(None),
        }
    }

    pub fn check_for_changes(&self) -> Option<String> {
        let sequence = platform::sequence();
        if platform::is_private() {
            return None;
        }
        let mut clipboard = Clipboard::new().ok()?;
        let text = clipboard.get_text().ok()?;
        if platform::sequence() != sequence {
            return None;
        }
        self.observe(&text).then_some(text)
    }

    /// Prefer text. Sample image pixels before encoding so an unchanged image
    /// does not get compressed on every poll.
    pub fn poll(&self, save_images: bool) -> Option<ClipboardContent> {
        self.read_clipboard(save_images, true)
    }

    /// Track copies made while paused without encoding or reporting them.
    pub fn mark_current_as_seen(&self, save_images: bool) {
        self.read_clipboard(save_images, false);
    }

    fn read_clipboard(&self, save_images: bool, report: bool) -> Option<ClipboardContent> {
        let sequence = platform::sequence();
        if platform::is_private() {
            self.forget_last_content();
            return None;
        }
        let mut owner = self.clipboard_owner.lock().ok()?;
        let mut temporary;
        let clipboard = match owner.as_mut() {
            Some(clipboard) => clipboard,
            None => {
                temporary = Clipboard::new().ok()?;
                &mut temporary
            }
        };
        let text = clipboard.get_text();
        // A newer copy may be private and was not checked. Its own change is read next.
        if platform::sequence() != sequence {
            return None;
        }
        match text {
            Ok(text) if !text.is_empty() => {
                let changed = self.observe(&text);
                return (changed && report).then_some(ClipboardContent::Text(text));
            }
            Ok(_) | Err(arboard::Error::ContentNotAvailable) => {}
            Err(_) => return None,
        }
        if save_images {
            let image = clipboard.get_image();
            if platform::sequence() != sequence {
                return None;
            }
            match image {
                Ok(image) => {
                    let changed =
                        self.observe_content(SeenContent::Image(pixel_fingerprint(&image)));
                    drop(owner);
                    return (changed && report)
                        .then(|| encode_png(&image))
                        .flatten()
                        .map(ClipboardContent::Image);
                }
                Err(arboard::Error::ContentNotAvailable) => {}
                Err(_) => return None,
            }
        }
        self.forget_last_content();
        None
    }

    fn forget_last_content(&self) {
        if let Ok(mut last) = self.last_content.lock() {
            *last = None;
        }
    }

    pub fn update_last_content(&self, content: &str) {
        self.observe_content(SeenContent::Text(content.to_string()));
    }

    /// Returns true when this differs from the last clipboard content seen.
    pub fn observe(&self, content: &str) -> bool {
        !content.is_empty() && self.observe_content(SeenContent::Text(content.to_string()))
    }

    pub fn observe_png(&self, png: &[u8]) -> bool {
        self.observe_content(SeenContent::Image(Sha256::digest(png).into()))
    }

    pub fn copy_png(&self, png: &[u8]) -> bool {
        let Ok(decoded) = image::load_from_memory_with_format(png, ImageFormat::Png) else {
            return false;
        };
        let rgba = decoded.into_rgba8();
        let image = ImageData {
            width: rgba.width() as usize,
            height: rgba.height() as usize,
            bytes: Cow::Owned(rgba.into_raw()),
        };
        let digest = pixel_fingerprint(&image);
        let Ok(mut owner) = self.clipboard_owner.lock() else {
            return false;
        };
        if owner.is_none() {
            *owner = Clipboard::new().ok();
        }
        let Some(clipboard) = owner.as_mut() else {
            return false;
        };
        let Ok(mut last) = self.last_content.lock() else {
            return false;
        };
        if clipboard.set_image(image).is_err() {
            return false;
        }
        *last = Some(SeenContent::Image(digest));
        true
    }

    fn observe_content(&self, content: SeenContent) -> bool {
        let Ok(mut last) = self.last_content.lock() else {
            return false;
        };
        if last.as_ref() == Some(&content) {
            return false;
        }
        *last = Some(content);
        true
    }
}

fn pixel_fingerprint(image: &ImageData<'_>) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update((image.width as u64).to_le_bytes());
    digest.update((image.height as u64).to_le_bytes());
    const EDGE_BYTES: usize = 64 * 1024;
    let bytes = image.bytes.as_ref();
    digest.update((bytes.len() as u64).to_le_bytes());
    if bytes.len() <= 2 * EDGE_BYTES {
        digest.update(bytes);
    } else {
        digest.update(&bytes[..EDGE_BYTES]);
        for &byte in bytes[EDGE_BYTES..bytes.len() - EDGE_BYTES]
            .iter()
            .step_by(4096)
        {
            digest.update([byte]);
        }
        digest.update(&bytes[bytes.len() - EDGE_BYTES..]);
    }
    digest.finalize().into()
}

fn encode_png(image: &ImageData<'_>) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            &image.bytes,
            image.width.try_into().ok()?,
            image.height.try_into().ok()?,
            ExtendedColorType::Rgba8,
        )
        .ok()?;
    (png.len() <= MAX_IMAGE_BYTES).then_some(png)
}

/// Windows apps mark copies that clipboard managers must not keep, such as passwords,
/// with extra clipboard formats.
/// https://learn.microsoft.com/windows/win32/dataxchg/clipboard-formats#cloud-clipboard-and-clipboard-history-formats
#[cfg(windows)]
mod platform {
    use clipboard_win::{is_format_avail, raw, register_format, seq_num, Clipboard};

    /// Changes with every copy, which tells whether two reads saw the same one.
    pub fn sequence() -> Option<u32> {
        seq_num().map(Into::into)
    }

    pub fn is_private() -> bool {
        let available = |name| {
            register_format(name)
                .map(u32::from)
                .filter(|&format| is_format_avail(format))
        };
        if available("ExcludeClipboardContentFromMonitorProcessing").is_some()
            || available("Clipboard Viewer Ignore").is_some()
        {
            return true;
        }
        // This one holds a number: zero keeps the copy out of clipboard histories.
        available("CanIncludeInClipboardHistory").is_some_and(|format| !allows_history(format))
    }

    /// An unreadable answer counts as a refusal.
    fn allows_history(format: u32) -> bool {
        let Ok(_open) = Clipboard::new_attempts(10) else {
            return false;
        };
        let mut value = Vec::new();
        raw::get_vec(format, &mut value).is_ok() && value.iter().take(4).any(|&byte| byte != 0)
    }
}

/// The macOS and Linux apps check their own password-manager hints.
#[cfg(not(windows))]
mod platform {
    pub fn sequence() -> Option<u32> {
        None
    }

    pub fn is_private() -> bool {
        false
    }
}

/// Whether arboard can reach the system clipboard. On GNOME Wayland without X11
/// (as in a Flatpak with fallback-x11) there is neither data-control nor X11.
pub fn system_clipboard_available() -> bool {
    Clipboard::new().is_ok()
}

pub fn copy_to_clipboard(text: &str) -> Result<(), arboard::Error> {
    let mut clipboard = Clipboard::new()?;
    clipboard.set_text(text)
}

#[cfg(test)]
pub(crate) fn test_png() -> Vec<u8> {
    encode_png(&ImageData {
        width: 2,
        height: 1,
        bytes: Cow::Borrowed(&[0, 0, 0, 255, 255, 0, 0, 128]),
    })
    .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_fingerprint_samples_edges_and_middle() {
        let mut image = ImageData {
            width: 512,
            height: 512,
            bytes: Cow::Owned(vec![0; 512 * 512 * 4]),
        };
        let original = pixel_fingerprint(&image);
        for offset in [0, 64 * 1024 + 4096, image.bytes.len() - 1] {
            image.bytes.to_mut()[offset] = 1;
            assert_ne!(pixel_fingerprint(&image), original);
            image.bytes.to_mut()[offset] = 0;
        }
        image.bytes.to_mut()[64 * 1024 + 1] = 1;
        assert_eq!(pixel_fingerprint(&image), original);
        image.width += 1;
        assert_ne!(pixel_fingerprint(&image), original);
    }

    #[test]
    fn observe_reports_only_new_text() {
        let monitor = ClipboardMonitor::new(500);
        assert!(monitor.observe("a"));
        assert!(!monitor.observe("a"));
        assert!(!monitor.observe(""));
        monitor.update_last_content("b");
        assert!(!monitor.observe("b"));
        assert!(monitor.observe("c"));
    }
}
