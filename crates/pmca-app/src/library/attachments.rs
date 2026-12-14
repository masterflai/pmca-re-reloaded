//! Pictures attached to a library file, such as photos graded with a LUT.
//!
//! They lie in `.pmca-attachments/<sha256 prefix>/` in the library folder:
//! named by the file's content rather than its path, they stay with it when
//! it is renamed or moved, and the leading dot keeps them out of the list.

use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

use cap_std::ambient_authority;
use cap_std::fs::{Dir, Metadata, OpenOptions};
use pmca_i18n::Localizer;
use serde::{Deserialize, Serialize};

use super::{ops, scan, settings::root};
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

fn key<'a>(hash: Option<&'a str>, id: &'a str) -> io::Result<&'a str> {
    let (value, len) = hash.map_or((id, 10), |hash| (hash, 64));
    if !super::index::is_hex(value, len) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid attachment key"));
    }
    Ok(&value[..len.min(16)])
}

fn open_subdir(parent: &Dir, name: &str, create: bool) -> io::Result<Dir> {
    if create {
        match parent.create_dir(name) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    let meta = parent.symlink_metadata(name)?;
    if !meta.is_dir() || is_link(&meta) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not an attachment directory"));
    }
    parent.open_dir(name)
}

fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

fn folder(l: &Localizer, id: &str, create: bool) -> Result<(Dir, String, Dir)> {
    let path = root(l)?;
    let listing = scan::list_in(&path)?;
    let file = ops::find(&listing, id).map_err(|e| ops::lookup_error(l, id, e))?;
    let key = key(file.sha256.as_deref(), &file.id)?;
    let root = Dir::open_ambient_dir(path, ambient_authority())?;
    let parent = open_subdir(&root, FOLDER, create)?;
    let dir = open_subdir(&parent, key, create)?;
    Ok((parent, key.to_owned(), dir))
}

/// The pictures attached to the library file `id`, by name.
pub fn list(l: &Localizer, id: &str) -> Result<Vec<Attachment>> {
    match folder(l, id, false) {
        Ok((_, _, dir)) => Ok(list_in(&dir)?),
        Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn list_in(dir: &Dir) -> io::Result<Vec<Attachment>> {
    let mut out = Vec::new();
    for entry in dir.entries()? {
        let entry = entry?;
        let Some(name) = entry.file_name().into_string().ok() else { continue };
        if super::edit::valid_name(&name) && entry.file_type()?.is_file() {
            let meta = dir.symlink_metadata(&name)?;
            if meta.is_file() && !is_link(&meta) {
                out.push(Attachment { name, size: meta.len() });
            }
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    Ok(out)
}

fn read_image(mut file: impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut data = Vec::new();
    (&mut file).take(MAX_BYTES + 1).read_to_end(&mut data)?;
    Ok((data.len() as u64 <= MAX_BYTES && image_type(&data).is_some()).then_some(data))
}

fn write_new(dir: &Dir, name: &str, data: &[u8]) -> io::Result<()> {
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = path.extension().and_then(|e| e.to_str()).map_or(String::new(), |e| format!(".{e}"));
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    for n in 1..=u32::MAX {
        let candidate = if n == 1 { name.to_owned() } else { format!("{stem} ({n}){ext}") };
        let mut file = match dir.open_with(&candidate, &options) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let result = (|| {
            file.write_all(data)?;
            file.sync_all()?;
            file.rewind()?;
            if read_image(&mut file)?.as_deref() != Some(data) {
                return Err(io::Error::other("attachment read-back differs"));
            }
            Ok(())
        })();
        drop(file);
        if let Err(error) = result {
            return match dir.remove_file(&candidate) {
                Ok(()) => Err(error),
                Err(cleanup) => {
                    Err(io::Error::other(format!("{error}; cleanup failed: {cleanup}")))
                }
            };
        }
        return Ok(());
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "no attachment name available"))
}

/// Attach copies of the pictures at `sources` to the library file `id`. A
/// file that is no JPEG, PNG, WebP or GIF, or larger than 25 MB, is refused.
pub fn add(l: &Localizer, id: &str, sources: &[PathBuf]) -> Result<Vec<Attachment>> {
    let (_, _, dir) = folder(l, id, true)?;
    for source in sources {
        let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !super::edit::valid_name(&name) || !std::fs::metadata(source)?.is_file() {
            return Err(Error::Operation(l.tr_arg("attachment-not-image", "name", &name)));
        }
        let Some(data) = read_image(std::fs::File::open(source)?)? else {
            return Err(Error::Operation(l.tr_arg("attachment-not-image", "name", &name)));
        };
        write_new(&dir, &name, &data)?;
    }
    Ok(list_in(&dir)?)
}

/// Remove the picture `name` from the library file `id`.
pub fn remove(l: &Localizer, id: &str, name: &str) -> Result<()> {
    check_name(l, name)?;
    let (parent, key, dir) = folder(l, id, false)?;
    check_file(l, &dir, name)?;
    dir.remove_file(name)?;
    drop(dir);
    match parent.remove_dir(&key) {
        Ok(()) => {}
        Err(e)
            if matches!(e.kind(), io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound) => {}
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

/// The bytes of the picture `name` of the library file `id`.
pub fn data(l: &Localizer, id: &str, name: &str) -> Result<Vec<u8>> {
    check_name(l, name)?;
    let (_, _, dir) = folder(l, id, false)?;
    check_file(l, &dir, name)?;
    read_image(dir.open(name)?)?
        .ok_or_else(|| Error::Operation(l.tr_arg("attachment-not-image", "name", name)))
}

fn check_name(l: &Localizer, name: &str) -> Result<()> {
    if super::edit::valid_name(name) {
        Ok(())
    } else {
        Err(Error::Operation(l.tr_arg("attachment-not-found", "name", name)))
    }
}

fn check_file(l: &Localizer, dir: &Dir, name: &str) -> Result<()> {
    match dir.symlink_metadata(name) {
        Ok(meta) if meta.is_file() && !is_link(&meta) => Ok(()),
        Ok(_) => Err(Error::Operation(l.tr_arg("attachment-not-found", "name", name))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Err(Error::Operation(l.tr_arg("attachment-not-found", "name", name)))
        }
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::{SecureRandom, SystemRandom};

    fn test_dir() -> PathBuf {
        let mut nonce = [0u8; 16];
        SystemRandom::new().fill(&mut nonce).unwrap();
        let path = std::env::temp_dir()
            .join(format!("pmca-attachments-{:032x}", u128::from_ne_bytes(nonce)));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn pictures_are_told_by_their_first_bytes() {
        assert_eq!(image_type(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_type(b"TITLE \"x\""), None);
    }

    #[test]
    fn attachment_keys_preserve_existing_folders_and_refuse_invalid_metadata() {
        let hash = "abcd0123".repeat(8);
        assert_eq!(key(Some(&hash), "1234567890").unwrap(), "abcd0123abcd0123");
        assert_eq!(key(None, "1234567890").unwrap(), "1234567890");
        assert!(key(Some(&"z".repeat(64)), "1234567890").is_err());
        assert!(key(Some("abcd0123"), "1234567890").is_err());
    }

    #[test]
    fn pictures_are_rejected_at_one_byte_over_the_limit() {
        let head = b"GIF89a";
        let at_size = |size| (&head[..]).chain(io::repeat(0).take(size - head.len() as u64));
        assert_eq!(read_image(at_size(MAX_BYTES)).unwrap().unwrap().len() as u64, MAX_BYTES);
        assert!(read_image(at_size(MAX_BYTES + 1)).unwrap().is_none());
        assert!(read_image(&b"not an image"[..]).unwrap().is_none());
    }

    #[test]
    fn adding_a_duplicate_keeps_the_existing_picture() {
        let path = test_dir();
        let dir = Dir::open_ambient_dir(&path, ambient_authority()).unwrap();
        let result = (|| -> io::Result<_> {
            write_new(&dir, "look.gif", b"GIF89a original")?;
            write_new(&dir, "look.gif", b"GIF89a copy")?;
            Ok((dir.read("look.gif")?, dir.read("look (2).gif")?))
        })();
        for name in ["look.gif", "look (2).gif"] {
            let _ = dir.remove_file(name);
        }
        drop(dir);
        std::fs::remove_dir(&path).unwrap();
        let (original, copy) = result.unwrap();
        assert_eq!(original, b"GIF89a original");
        assert_eq!(copy, b"GIF89a copy");
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn attachment_directory_must_not_be_a_link() {
        let path = test_dir();
        let target = path.join("target");
        let link = path.join("link");
        std::fs::create_dir(&target).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        #[cfg(windows)]
        {
            let output = std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "New-Item -ItemType Junction -Path $env:PMCA_TEST_LINK -Target \
                     $env:PMCA_TEST_TARGET -ErrorAction Stop | Out-Null",
                ])
                .env("PMCA_TEST_LINK", &link)
                .env("PMCA_TEST_TARGET", &target)
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        }
        let dir = Dir::open_ambient_dir(&path, ambient_authority()).unwrap();
        let read = open_subdir(&dir, "link", false).is_err();
        let create = open_subdir(&dir, "link", true).is_err();
        drop(dir);
        #[cfg(windows)]
        std::fs::remove_dir(&link).unwrap();
        #[cfg(unix)]
        std::fs::remove_file(&link).unwrap();
        std::fs::remove_dir(&target).unwrap();
        std::fs::remove_dir(&path).unwrap();
        assert!(read && create);
    }
}
