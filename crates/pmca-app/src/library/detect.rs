//! Recognising a file from its own bytes, and the camera fingerprint.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use pmca_core::backup::BackupFile;
use sha2::{Digest, Sha256};

use crate::{Error, Result};

use super::*;

// ---------------------------------------------------------------------------
// Camera fingerprint
// ---------------------------------------------------------------------------

/// The per-install key of [`camera_fingerprint`], in the user's data folder.
#[cfg(not(test))]
const FINGERPRINT_KEY_FILE: &str = "library-key.bin";

/// The key, created on first use from the system's random source. `None`
/// when there is no data folder to keep it in.
fn fingerprint_key() -> Option<&'static ring::hmac::Key> {
    static KEY: std::sync::OnceLock<Option<ring::hmac::Key>> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        #[cfg(test)]
        let secret = Some(vec![7u8; 32]);
        #[cfg(not(test))]
        let secret = load_or_create_key();
        secret.map(|s| ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &s))
    })
    .as_ref()
}

#[cfg(not(test))]
fn load_or_create_key() -> Option<Vec<u8>> {
    use ring::rand::SecureRandom;
    let path = pmca_i18n::catalog::user_data_dir()?.join(FINGERPRINT_KEY_FILE);
    if let Ok(secret) = std::fs::read(&path)
        && secret.len() == 32
    {
        return Some(secret);
    }
    let mut secret = vec![0u8; 32];
    ring::rand::SystemRandom::new().fill(&mut secret).ok()?;
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, &secret).ok()?;
    Some(secret)
}

/// A short keyed fingerprint of one camera body: HMAC-SHA256 over model and
/// serial number with a key that never leaves this computer. Equal for
/// backups of the same body, and the serial number cannot be recovered from
/// it or looked up elsewhere. Computed while listing, never stored.
pub(super) fn camera_fingerprint(model: &str, serial: &str) -> Option<String> {
    if serial.is_empty() {
        return None;
    }
    let key = fingerprint_key()?;
    let message = format!("pmca-camera\0{model}\0{serial}");
    let tag = ring::hmac::sign(key, message.as_bytes());
    Some(tag.as_ref().iter().take(4).map(|b| format!("{b:02x}")).collect())
}

/// Describe one file of the library, from `cache` when it holds a result for
/// the file's size and time; otherwise the file is read and the result kept.
pub(super) fn describe(
    root: &Path,
    path: &Path,
    cache: &mut super::detect_cache::Cache,
) -> Result<LibraryFile> {
    let meta = std::fs::symlink_metadata(path)?;
    let rel = relative(root, path).ok_or_else(|| Error::Operation(path.display().to_string()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let modified = modified_nanos(path);
    let (kind, info, unrecognised) = match cache.fresh(&rel, meta.len(), modified) {
        Some(d) => (d.kind, d.meta.clone(), d.unrecognised),
        None => {
            let (kind, info, unrecognised) = inspect(path, &name, meta.len())?;
            let detected = super::detect_cache::Detected {
                size: meta.len(),
                modified,
                kind,
                meta: info.clone(),
                unrecognised,
            };
            cache.put(rel.clone(), detected);
            (kind, info, unrecognised)
        }
    };
    Ok(LibraryFile {
        id: id_of(&rel),
        name,
        path: rel,
        kind,
        tab: kind.tab(),
        size: meta.len(),
        modified: meta.modified().ok().and_then(timestamp),
        meta: info,
        sha256: None,
        integrity: None,
        format: None,
        known: None,
        unrecognised,
        added: None,
        verified: None,
        note: None,
        tags: Vec::new(),
        protected: false,
        category: None,
        suggested_category: None,
        changelog: None,
        newest: false,
        twins: Vec::new(),
        origin: None,
        memory_titles: std::collections::BTreeMap::new(),
        memory_titles_from: None,
    })
}

pub(super) fn timestamp(time: std::time::SystemTime) -> Option<String> {
    let secs = time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let t = pmca_core::usagelog::DateTime::from_unix(u32::try_from(secs).ok()?);
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    ))
}

/// Read what is needed to tell the kind of `path`, and no more.
pub(super) fn inspect(
    path: &Path,
    name: &str,
    size: u64,
) -> Result<(Kind, Meta, Option<Unrecognised>)> {
    let mut file = File::open(path)?;
    let mut head = Vec::with_capacity(HEAD_BYTES.min(size as usize));
    (&mut file).take(HEAD_BYTES as u64).read_to_end(&mut head)?;
    let first = detect(name, size, &head, size <= head.len() as u64);
    let wanted = match first.0 {
        Kind::Camset | Kind::Backup | Kind::Apk | Kind::Lut => WHOLE_BYTES,
        Kind::Unknown | Kind::Document => SMALL_BYTES,
        _ => 0,
    };
    let (kind, meta) = if size <= head.len() as u64 || size > wanted {
        first
    } else {
        let mut whole = head.clone();
        file.take(size - whole.len() as u64).read_to_end(&mut whole)?;
        detect(name, size, &whole, true)
    };
    let unrecognised = (kind == Kind::Unknown).then(|| unrecognised(size, &head));
    Ok((kind, meta, unrecognised))
}

/// Why a file of no recognised kind was not recognised, from its first bytes.
pub(super) fn unrecognised(size: u64, head: &[u8]) -> Unrecognised {
    if size == 0 {
        Unrecognised::Empty
    } else if head.starts_with(b"PK\x03\x04") {
        Unrecognised::Archive
    } else if head.starts_with(b"MZ") {
        Unrecognised::Program
    } else if is_text(head) {
        Unrecognised::Text
    } else {
        Unrecognised::Header
    }
}

fn is_text(head: &[u8]) -> bool {
    let sample = &head[..head.len().min(4096)];
    let text = match std::str::from_utf8(sample) {
        Ok(text) => text,
        // A character cut off by the sample's end does not make it binary.
        Err(e) if e.error_len().is_none() => {
            std::str::from_utf8(&sample[..e.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return false,
    };
    !text.is_empty() && text.chars().all(|c| !c.is_control() || c.is_whitespace())
}

pub(super) fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Tell the kind of a file from its bytes; `whole` says `data` is all of it.
///
/// The name only decides between kinds that share their bytes: an `.exe` is
/// an updater, an `.apk` is an app rather than any zip, a `.log` a log.
pub fn detect(name: &str, size: u64, data: &[u8], whole: bool) -> (Kind, Meta) {
    let ext = extension(name);
    let mut meta = Meta::default();

    if data.starts_with(&UFU_MAGIC) {
        meta.container = Some("UFU".into());
        return (Kind::Firmware, meta);
    }
    if data.starts_with(b"UDTRFIRM") {
        meta.container = Some("UDTRFIRM".into());
        if let Ok(header) = pmca_core::fdat::read_header(data) {
            meta.model_code = Some(format!("0x{:08x}", header.model));
            meta.region = Some(format!("0x{:x}", header.region));
            meta.firmware =
                Some(format!("{:x}.{:02x}", header.version_major, header.version_minor));
        }
        return (Kind::Firmware, meta);
    }
    if data.starts_with(b"MZ") && ext == "exe" {
        meta.platform = Some("windows".into());
        return (Kind::Updater, meta);
    }
    if ext == "dmg" {
        meta.platform = Some("macos".into());
        return (Kind::Updater, meta);
    }
    if pmca_core::spk::is_spk(data) {
        return (Kind::Spk, meta);
    }
    if data.starts_with(pmca_core::camset::MAGIC) || pmca_core::camset::is_older_format(data) {
        if whole && let Ok(camset) = pmca_core::camset::parse(data) {
            meta.model = Some(camset.model);
            meta.firmware = Some(format!("{}.{:02}", camset.firmware[0], camset.firmware[1]));
            meta.video_system = Some(if camset.video_system == 1 { "PAL" } else { "NTSC" }.into());
            meta.saved = Some(camset.saved);
        }
        return (Kind::Camset, meta);
    }
    if data.len() >= 16 && &data[12..14] == b"BK" && data[15] == 0 {
        if whole && let Ok(backup) = BackupFile::new(data) {
            meta.build = Some(backup.build()).filter(|s| !s.is_empty());
            meta.region = Some(backup.region()).filter(|s| !s.is_empty());
            meta.revision = Some(backup.revision().to_string());
        }
        if whole && let Ok(patch) = pmca_platform::BackupPatch::new(data.to_vec()) {
            let ids = pmca_platform::identity::list(&patch);
            let get = |id: &str| ids.iter().find(|v| v.id == id).map(|v| v.value.clone());
            meta.model = get("modelName").filter(|s| !s.is_empty());
            if let (Some(model), Some(serial)) = (&meta.model, get("serialNumber")) {
                meta.camera = camera_fingerprint(model, &serial);
            }
        }
        return (Kind::Backup, meta);
    }
    if data.starts_with(b"PK\x03\x04") && ext == "apk" {
        if whole && let Ok(apk) = pmca_apk::read(data) {
            meta.package = Some(apk.package);
            meta.version = apk.version_name;
        }
        return (Kind::Apk, meta);
    }
    if data.starts_with(b"WBI") && data.len() >= 4 {
        meta.format = Some(String::from_utf8_lossy(&data[..4]).into_owned());
        return (Kind::Wbi, meta);
    }
    if (whole && pmca_core::keystore::identify(data).is_some()) || ext == "key" {
        if whole {
            meta.sha256 = Some(hex(&Sha256::digest(data)));
        }
        return (Kind::Keyfile, meta);
    }
    if whole && is_usage_log(data, size) {
        return (Kind::Usagelog, meta);
    }
    if ext == "log" {
        return (Kind::Log, meta);
    }
    if pmca_core::cube::looks_like_cube(data) {
        if whole && let Ok(cube) = pmca_core::cube::parse(data) {
            let issues = pmca_core::cube::sony_issues(&cube, name);
            meta.input = cube.input(name).map(str::to_string);
            meta.lut = Some(cube.shape());
            meta.title = cube.title;
            meta.sony = Some(if issues.is_empty() {
                "ok".into()
            } else {
                issues.iter().map(|issue| issue.id()).collect::<Vec<_>>().join(",")
            });
        }
        return (Kind::Lut, meta);
    }
    if data.starts_with(b"%PDF")
        || (DOCUMENT_EXTENSIONS.contains(&ext.as_str()) && is_document(&ext, data))
    {
        meta.model = heading_model(data);
        return (Kind::Document, meta);
    }
    (Kind::Unknown, meta)
}

/// Extensions a document carries; the content still has to agree.
const DOCUMENT_EXTENSIONS: &[&str] =
    &["md", "markdown", "txt", "pdf", "htm", "html", "rtf", "doc", "docx", "odt"];

/// Whether the bytes fit a document with this extension.
fn is_document(ext: &str, data: &[u8]) -> bool {
    match ext {
        "pdf" => data.starts_with(b"%PDF"),
        "rtf" => data.starts_with(b"{\\rtf"),
        "docx" | "odt" => data.starts_with(b"PK\x03\x04"),
        "doc" => data.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]),
        _ => data.is_empty() || is_text(data),
    }
}

/// The model a Markdown document names in its first heading, such as
/// `# ILCE-6000 - Firmware-Changelog`.
fn heading_model(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(&data[..data.len().min(4096)]).ok()?;
    let heading = text.lines().find(|l| !l.trim().is_empty())?.trim().strip_prefix('#')?;
    let word = heading.trim_start_matches('#').split_whitespace().next()?;
    let looks_like_model = word.len() >= 4
        && word.contains('-')
        && word.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-');
    looks_like_model.then(|| word.to_string())
}

/// A usage log accounts for its file exactly: header, entries, spare region.
fn is_usage_log(data: &[u8], size: u64) -> bool {
    pmca_core::usagelog::parse(data)
        .is_ok_and(|log| 24 + u64::from(log.log_size()) + u64::from(log.spare_size()) == size)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
