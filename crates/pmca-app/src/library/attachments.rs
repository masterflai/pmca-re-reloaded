//! Pictures attached to a library file, such as photos graded with a LUT.
//!
//! They lie in `.pmca-attachments/<sha256 prefix>/` in the library folder:
//! named by the file's content rather than its path, they stay with it when
//! it is renamed or moved, and the leading dot keeps them out of the list.

use std::path::{Path, PathBuf};

use pmca_i18n::Localizer;
use serde::{Deserialize, Serialize};

use super::{ops::path_of, settings::root};
use crate::{Error, Result};

/// The folder below the library root that holds every file's pictures.
const FOLDER: &str = ".pmca-attachments";

/// Pictures larger than this are refused.
const MAX_BYTES: u64 = 25 * 1024 * 1024;

/// One picture attached to a library file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Attachment {
    /// The file name, which names it in [`remove`] and [`data`].
    pub name: String,
    /// Size in bytes.
    #[cfg_attr(test, ts(type = "number"))]
    pub size: u64,
}

/// The picture type a file's first bytes show: its MIME type, or `None`.
pub fn image_type(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        Some("image/webp")
    } else if head.starts_with(b"GIF8") {
        Some("image/gif")
    } else {
        None
    }
}

fn folder(l: &Localizer, id: &str) -> Result<PathBuf> {
    let (file, _) = path_of(l, id)?;
    // The checksum when the index has one; the id until it is computed.
    let key: String = file.sha256.as_deref().unwrap_or(&file.id).chars().take(16).collect();
    Ok(root(l)?.join(FOLDER).join(key))
}

fn plain(name: &str) -> bool {
    !name.is_empty() && name != ".." && !name.contains(['/', '\\'])
}

/// The pictures attached to the library file `id`, by name.
pub fn list(l: &Localizer, id: &str) -> Result<Vec<Attachment>> {
    let dir = folder(l, id)?;
    let Ok(entries) = std::fs::read_dir(&dir) else { return Ok(Vec::new()) };
    let mut out: Vec<Attachment> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| Attachment {
            name: e.file_name().to_string_lossy().into_owned(),
            size: e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

/// Attach copies of the pictures at `sources` to the library file `id`. A
/// file that is no JPEG, PNG, WebP or GIF, or larger than 25 MB, is refused.
pub fn add(l: &Localizer, id: &str, sources: &[PathBuf]) -> Result<Vec<Attachment>> {
    let dir = folder(l, id)?;
    std::fs::create_dir_all(&dir)?;
    for source in sources {
        let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let size = std::fs::metadata(source)?.len();
        let data = std::fs::read(source)?;
        if size > MAX_BYTES || image_type(&data).is_none() {
            return Err(Error::Operation(l.tr_arg("attachment-not-image", "name", &name)));
        }
        let target = crate::lut::free_name(&dir, &name);
        crate::lut::write_verified(&target, &data)?;
    }
    list(l, id)
}

/// Remove the picture `name` from the library file `id`.
pub fn remove(l: &Localizer, id: &str, name: &str) -> Result<()> {
    if !plain(name) {
        return Err(Error::Operation(l.tr_arg("attachment-not-found", "name", name)));
    }
    let path = folder(l, id)?.join(name);
    if !path.is_file() {
        return Err(Error::Operation(l.tr_arg("attachment-not-found", "name", name)));
    }
    std::fs::remove_file(&path)?;
    // An emptied folder goes too, so the library keeps no trace of the file.
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir(dir);
    }
    Ok(())
}

/// The bytes of the picture `name` of the library file `id`.
pub fn data(l: &Localizer, id: &str, name: &str) -> Result<Vec<u8>> {
    if !plain(name) {
        return Err(Error::Operation(l.tr_arg("attachment-not-found", "name", name)));
    }
    let path: PathBuf = folder(l, id)?.join(name);
    if !Path::new(&path).is_file() {
        return Err(Error::Operation(l.tr_arg("attachment-not-found", "name", name)));
    }
    Ok(std::fs::read(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_told_by_their_first_bytes() {
        assert_eq!(image_type(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_type(b"TITLE \"x\""), None);
        assert!(!plain("../x.jpg") && plain("look.jpg"));
    }
}
