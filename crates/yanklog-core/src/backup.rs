use std::fs;
use std::path::Path;

use argon2::Argon2;
use base64ct::{Base64, Encoding};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use chrono::Utc;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};

use crate::{config::Config, database::ClipboardEntry};

const MAGIC: &[u8; 8] = b"YNKLOGB1";
const SALT_LENGTH: usize = 16;
const NONCE_LENGTH: usize = 24;

#[derive(Debug, Serialize, Deserialize)]
struct BackupDocument {
    format_version: u8,
    created_at: String,
    entries: Vec<BackupEntry>,
    #[serde(default)]
    config: Option<Config>,
}

pub struct BackupContents {
    pub entries: Vec<ClipboardEntry>,
    pub config: Option<Config>,
}

#[derive(Debug, Serialize, Deserialize)]
struct BackupEntry {
    content: String,
    content_type: String,
    timestamp: String,
    is_favorite: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image_data: Option<String>,
}

impl From<ClipboardEntry> for BackupEntry {
    fn from(entry: ClipboardEntry) -> Self {
        Self {
            content: entry.content,
            content_type: entry.content_type,
            timestamp: entry.timestamp,
            is_favorite: entry.is_favorite,
            image_data: entry.image_data.as_deref().map(Base64::encode_string),
        }
    }
}

impl TryFrom<BackupEntry> for ClipboardEntry {
    type Error = String;

    fn try_from(entry: BackupEntry) -> Result<Self, Self::Error> {
        let image_data = entry
            .image_data
            .as_deref()
            .map(Base64::decode_vec)
            .transpose()
            .map_err(|_| "The backup image data is invalid.".to_string())?;
        Ok(Self {
            image_data: image_data.map(Into::into),
            image_thumb: None,
            image_width: None,
            image_height: None,
            id: 0,
            content: entry.content,
            content_type: entry.content_type,
            timestamp: entry.timestamp,
            is_favorite: entry.is_favorite,
        })
    }
}

pub fn write_encrypted(
    path: &Path,
    password: &str,
    entries: Vec<ClipboardEntry>,
    config: Option<Config>,
) -> Result<(), String> {
    validate_password(password)?;
    let document = BackupDocument {
        format_version: 1,
        created_at: Utc::now().to_rfc3339(),
        entries: entries.into_iter().map(BackupEntry::from).collect(),
        config,
    };
    let plaintext = serde_json::to_vec(&document).map_err(|error| error.to_string())?;

    let mut salt = [0_u8; SALT_LENGTH];
    let mut nonce = [0_u8; NONCE_LENGTH];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);
    let key = derive_key(password, &salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let ciphertext = cipher
        .encrypt(XNonce::from_slice(&nonce), plaintext.as_ref())
        .map_err(|_| "Could not encrypt the backup.".to_string())?;

    let mut encoded =
        Vec::with_capacity(MAGIC.len() + SALT_LENGTH + NONCE_LENGTH + ciphertext.len());
    encoded.extend_from_slice(MAGIC);
    encoded.extend_from_slice(&salt);
    encoded.extend_from_slice(&nonce);
    encoded.extend_from_slice(&ciphertext);
    fs::write(path, encoded).map_err(|error| error.to_string())
}

pub fn read_encrypted(path: &Path, password: &str) -> Result<BackupContents, String> {
    validate_password(password)?;
    let encoded = fs::read(path).map_err(|error| error.to_string())?;
    let header_length = MAGIC.len() + SALT_LENGTH + NONCE_LENGTH;
    if encoded.len() <= header_length || &encoded[..MAGIC.len()] != MAGIC {
        return Err("This is not a supported yanklog backup.".to_string());
    }

    let salt_start = MAGIC.len();
    let nonce_start = salt_start + SALT_LENGTH;
    let ciphertext_start = nonce_start + NONCE_LENGTH;
    let key = derive_key(password, &encoded[salt_start..nonce_start])?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let plaintext = cipher
        .decrypt(
            XNonce::from_slice(&encoded[nonce_start..ciphertext_start]),
            &encoded[ciphertext_start..],
        )
        .map_err(|_| "The password is incorrect or the backup is damaged.".to_string())?;
    let document: BackupDocument = serde_json::from_slice(&plaintext)
        .map_err(|_| "The backup data is invalid.".to_string())?;
    if document.format_version != 1 {
        return Err("This backup was created by an unsupported yanklog version.".to_string());
    }
    Ok(BackupContents {
        entries: document
            .entries
            .into_iter()
            .map(ClipboardEntry::try_from)
            .collect::<Result<_, _>>()?,
        config: document.config,
    })
}

fn validate_password(password: &str) -> Result<(), String> {
    if password.chars().count() < 8 {
        return Err("Backup passwords must contain at least 8 characters.".to_string());
    }
    Ok(())
}

fn derive_key(password: &str, salt: &[u8]) -> Result<[u8; 32], String> {
    let mut key = [0_u8; 32];
    Argon2::default()
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|_| "Could not derive the backup encryption key.".to_string())?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_backup_preserves_images() {
        use crate::Database;

        let dir =
            std::env::temp_dir().join(format!("yanklog-image-backup-{}", rand::random::<u64>()));
        let path = dir.join("backup.yanklog");
        let db =
            Database::open_at_with_key(dir.clone(), &Database::generate_encryption_key()).unwrap();
        let png = crate::clipboard::test_png();
        let id = db.insert_image(&png).unwrap();
        db.toggle_favorite(id).unwrap();
        let original = db.get_entry(id).unwrap().unwrap();

        write_encrypted(
            &path,
            "correct horse",
            db.get_history_for_backup().unwrap(),
            None,
        )
        .unwrap();
        db.clear_history().unwrap();
        let backup = read_encrypted(&path, "correct horse").unwrap();
        let restored = db.restore_entry(&backup.entries[0]).unwrap();
        let saved = db.get_entry(restored).unwrap().unwrap();
        assert_eq!(saved.content, original.content);
        assert_eq!(saved.content_type, "image");
        assert_eq!(saved.timestamp, original.timestamp);
        assert_eq!(saved.image_data.as_deref(), Some(png.as_slice()));
        assert!(saved.is_favorite);
        assert!(saved.image_thumb.is_some());
        assert_eq!(saved.image_dimensions(), Some((2, 1)));

        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn encrypted_backup_round_trip_and_wrong_password() {
        let path =
            std::env::temp_dir().join(format!("yanklog-backup-{}.yanklog", std::process::id()));
        let entry = ClipboardEntry {
            id: 1,
            content: "private text".to_string(),
            content_type: "text".to_string(),
            timestamp: "2026-01-01T00:00:00Z".to_string(),
            is_favorite: true,
            image_data: None,
            image_thumb: None,
            image_width: None,
            image_height: None,
        };
        write_encrypted(&path, "correct horse", vec![entry], Some(Config::default())).unwrap();
        assert!(!fs::read(&path)
            .unwrap()
            .windows(12)
            .any(|bytes| bytes == b"private text"));
        let backup = read_encrypted(&path, "correct horse").unwrap();
        assert_eq!(backup.entries[0].content, "private text");
        assert!(backup.entries[0].image_data.is_none());
        assert!(read_encrypted(&path, "wrong password").is_err());
        assert!(read_encrypted(&path, "correct horse")
            .unwrap()
            .config
            .is_some());
        let _ = fs::remove_file(path);
    }
}
