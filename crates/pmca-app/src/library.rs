//! The library: one folder for the files around a camera — firmware and
//! updaters, settings files, backups, apps, memory images, logs and key files.
//!
//! Every listing reads the folder as it is, and the kind of a file comes from
//! its own bytes, never from its name: only the first 64 KiB are read, except
//! for the small formats whose metadata needs the whole file (a backup's
//! checksum covers all of it). A firmware body of a gigabyte costs one 64 KiB
//! read.
//!
//! An index in the folder (`.pmca-index.json`) remembers each file's SHA-256, so a
//! change is noticed, and the user's notes, tags and titles for memory sets. A
//! file is read whole only when it is new or its size or time changed.
//!
//! What a listing shows is only what the file itself proves. Serial numbers
//! are never part of it, and of a key file only its name, size and digest.

pub mod attachments;
mod check;
mod detect;
mod detect_cache;
mod edit;
mod index;
pub mod known;
mod memory_titles;
mod ops;
mod scan;
mod settings;

use serde::{Deserialize, Serialize};

pub use check::FormatCheck;
pub use known::Known;

pub use detect::detect;
pub use edit::{
    BinCheck, VerifyReport, accept, bin_check, bin_check_bytes, cleanup, delete, delete_many,
    delete_many_with, document_text, duplicates, fingerprint, protect, rename, reveal,
    set_category, set_note, tag, verify,
};
pub use memory_titles::{
    MEMORY_TITLE_MAX, MemoryGroup, MemoryPlace, MemoryTitles, memory_place_label, memory_titles,
    set_memory_titles,
};
pub use ops::{
    BatchExport, FileImport, FolderImport, Lookup, ORIGIN_CAMERA, ORIGIN_CARD, PREFIX, Sidecar,
    absolute, export, export_many, find, import, import_folder, is_save_target, path_of, resolve,
    save_target, saved, saved_from,
};
pub(crate) use ops::{SAFETY_PREFIX, keep_from_camera};
pub use scan::{CATEGORIES, category_of, id_of, list, list_in, list_with, models_of};
pub use settings::{
    Relocated, Transfer, auto_protect, chosen_dir, default_dir, file_count, location, relocate,
    set_auto_protect, set_location,
};

use detect::{describe, extension, hex, inspect, timestamp};
use edit::file_sha256;
use ops::{adopt_app_backups, adopt_safety_copies, lookup_error, unused};
use scan::{
    is_protected, modified_nanos, new_entry, protected_kind, relative, set_protected, walk,
};
use settings::root;

/// The schema version of [`Listing`], for scripts reading `files list --json`.
pub const SCHEMA: u32 = 2;

/// The longest note a file can carry, in characters.
pub const NOTE_MAX: usize = 2000;

/// The longest tag, in characters.
pub const TAG_MAX: usize = 32;

/// The most tags one file can carry.
pub const TAGS_MAX: usize = 20;

/// Bytes read from every file to tell its kind.
pub const HEAD_BYTES: usize = 64 * 1024;

/// Formats read whole for their metadata, up to this size.
const WHOLE_BYTES: u64 = 16 * 1024 * 1024;

/// Files of no recognised kind are read whole up to this size (usage logs, keys).
const SMALL_BYTES: u64 = 1024 * 1024;

/// A listing stops here, so a library pointed at a huge folder stays usable.
const MAX_FILES: usize = 10_000;

/// Sub-folders deeper than this are not searched.
const MAX_DEPTH: usize = 6;

const UFU_MAGIC: [u8; 8] = [0x89, 0x55, 0x46, 0x55, 0x0d, 0x0a, 0x1a, 0x0a];

/// What a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LibraryKind"))]
pub enum Kind {
    /// A firmware image: an encrypted UFU package or a decrypted UDTRFIRM image.
    Firmware,
    /// Sony's firmware updater program for Windows or macOS.
    Updater,
    /// An app packed for the camera.
    Spk,
    /// A settings file written with the camera's Save/Load Settings.
    Camset,
    /// A whole backup image of the camera's settings memory.
    Backup,
    /// An Android app.
    Apk,
    /// A warm-boot memory image.
    Wbi,
    /// The camera's usage log.
    Usagelog,
    /// Any other log.
    Log,
    /// Key material; only name, size and digest are shown.
    Keyfile,
    /// A document: changelog, manual, service manual or any other text.
    Document,
    /// A colour look-up table (`.cube`), as Sony's cameras import them.
    Lut,
    /// Nothing recognised.
    Unknown,
}

/// The filter group a kind is shown under, and the sub-folder an import goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LibraryTab"))]
pub enum Tab {
    /// Firmware images and updaters.
    Firmware,
    /// Settings files.
    Camset,
    /// Backup images.
    Backup,
    /// APK and SPK packages.
    Apps,
    /// Memory images.
    Memory,
    /// Usage logs and other logs.
    Logs,
    /// Key files.
    Keys,
    /// Documents.
    Documents,
    /// Colour look-up tables.
    Luts,
    /// Everything else.
    Other,
}

impl Tab {
    /// Every tab, in display order.
    pub const ALL: [Tab; 10] = [
        Tab::Firmware,
        Tab::Camset,
        Tab::Backup,
        Tab::Apps,
        Tab::Luts,
        Tab::Memory,
        Tab::Logs,
        Tab::Keys,
        Tab::Documents,
        Tab::Other,
    ];

    /// The stable identifier, also the sub-folder name.
    pub fn id(self) -> &'static str {
        match self {
            Tab::Firmware => "firmware",
            Tab::Camset => "camset",
            Tab::Backup => "backup",
            Tab::Apps => "apps",
            Tab::Memory => "memory",
            Tab::Logs => "logs",
            Tab::Keys => "keys",
            Tab::Documents => "documents",
            Tab::Luts => "luts",
            Tab::Other => "other",
        }
    }

    /// The tab with this identifier.
    pub fn from_id(id: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|tab| tab.id() == id)
    }
}

impl Kind {
    /// Every kind, in display order.
    pub const ALL: [Kind; 13] = [
        Kind::Firmware,
        Kind::Updater,
        Kind::Spk,
        Kind::Camset,
        Kind::Backup,
        Kind::Apk,
        Kind::Wbi,
        Kind::Usagelog,
        Kind::Log,
        Kind::Keyfile,
        Kind::Document,
        Kind::Lut,
        Kind::Unknown,
    ];

    /// The stable identifier, as in the JSON.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Firmware => "firmware",
            Kind::Updater => "updater",
            Kind::Spk => "spk",
            Kind::Camset => "camset",
            Kind::Backup => "backup",
            Kind::Apk => "apk",
            Kind::Wbi => "wbi",
            Kind::Usagelog => "usagelog",
            Kind::Log => "log",
            Kind::Keyfile => "keyfile",
            Kind::Document => "document",
            Kind::Lut => "lut",
            Kind::Unknown => "unknown",
        }
    }

    /// The filter group the kind belongs to.
    pub fn tab(self) -> Tab {
        match self {
            Kind::Firmware | Kind::Updater => Tab::Firmware,
            Kind::Spk | Kind::Apk => Tab::Apps,
            Kind::Camset => Tab::Camset,
            Kind::Backup => Tab::Backup,
            Kind::Wbi => Tab::Memory,
            Kind::Usagelog | Kind::Log => Tab::Logs,
            Kind::Keyfile => Tab::Keys,
            Kind::Document => Tab::Documents,
            Kind::Lut => Tab::Luts,
            Kind::Unknown => Tab::Other,
        }
    }
}

/// What a file says about itself; every field is optional.
///
/// There is deliberately no serial number here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LibraryMeta"))]
pub struct Meta {
    /// Firmware container: `UFU` (encrypted package) or `UDTRFIRM`.
    pub container: Option<String>,
    /// Model name, as the file writes it.
    pub model: Option<String>,
    /// Numeric model code from a firmware header.
    pub model_code: Option<String>,
    /// Firmware version.
    pub firmware: Option<String>,
    /// Region string or code.
    pub region: Option<String>,
    /// PAL or NTSC.
    pub video_system: Option<String>,
    /// When the camera saved the file, as it wrote it.
    pub saved: Option<String>,
    /// Firmware build of a backup.
    pub build: Option<String>,
    /// Backup format revision.
    pub revision: Option<String>,
    /// Android package name.
    pub package: Option<String>,
    /// App version.
    pub version: Option<String>,
    /// Updater platform: `windows` or `macos`.
    pub platform: Option<String>,
    /// Memory image format, e.g. `WBI1`.
    pub format: Option<String>,
    /// SHA-256 of a key file, the only content of it ever shown.
    pub sha256: Option<String>,
    /// Which camera body a backup was read from, as a keyed fingerprint of its
    /// model and serial number: the same body gives the same value on this
    /// computer, the serial number itself cannot be read back from it.
    pub camera: Option<String>,
    /// A LUT's `TITLE`.
    pub title: Option<String>,
    /// A LUT's table: `3D 33` or `1D 1024`.
    pub lut: Option<String>,
    /// The camera profile a LUT expects, where its title or name says (`S-Log3`).
    pub input: Option<String>,
    /// Whether a Sony body imports the LUT: `ok`, or the reasons it does not,
    /// comma-separated (`grid`, `name-too-long`, …).
    pub sony: Option<String>,
}

/// One file in the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LibraryFile"))]
pub struct LibraryFile {
    /// Short, stable id: the first ten hex digits of the SHA-256 of `path`.
    pub id: String,
    /// The file name.
    pub name: String,
    /// The path relative to the library folder, with `/` separators.
    pub path: String,
    /// What the file is.
    pub kind: Kind,
    /// The filter group.
    pub tab: Tab,
    /// Size in bytes.
    #[cfg_attr(test, ts(type = "number"))]
    pub size: u64,
    /// Last modification, `YYYY-MM-DDTHH:MM:SSZ`.
    pub modified: Option<String>,
    /// What the file says about itself.
    pub meta: Meta,
    /// SHA-256 of the content; missing only when the file could not be read whole.
    pub sha256: Option<String>,
    /// Whether the content still is what it was when the file came in.
    pub integrity: Option<Integrity>,
    /// What the format's own checksums say.
    pub format: Option<FormatCheck>,
    /// The official Sony file this is, if it is one.
    pub known: Option<Known>,
    /// Why the kind is unknown, for a file of no recognised kind.
    pub unrecognised: Option<Unrecognised>,
    /// When the file came into the library, `YYYY-MM-DDTHH:MM:SSZ`.
    pub added: Option<String>,
    /// When every byte was last read again on request.
    pub verified: Option<String>,
    /// The user's note.
    pub note: Option<String>,
    /// The user's tags.
    pub tags: Vec<String>,
    /// Write-protected on disk; the library neither renames nor deletes it.
    pub protected: bool,
    /// The label a document was given: `general`, `manual`, `service-manual`,
    /// `changelog` or the user's own word.
    pub category: Option<String>,
    /// The label a document's name or first heading suggests.
    pub suggested_category: Option<String>,
    /// The id of the changelog document for this file's model.
    pub changelog: Option<String>,
    /// The newest official firmware for its model among the library's files.
    pub newest: bool,
    /// Ids of other files with exactly the same content.
    pub twins: Vec<String>,
    /// `camera` when PMCA read the file straight from the camera; whether it is
    /// still that file says [`LibraryFile::integrity`].
    pub origin: Option<String>,
    /// The user's titles for a settings file's memory sets, by [`MemoryPlace::key`].
    pub memory_titles: std::collections::BTreeMap<String, String>,
    /// The name of the file those titles were taken over from.
    pub memory_titles_from: Option<String>,
}

/// Whether a file still is what it was when it came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LibraryIntegrity"))]
pub enum Integrity {
    /// The same bytes as when it came in, or when a change was accepted.
    Unchanged,
    /// Different bytes.
    Changed,
    /// Seen for the first time in this listing.
    New,
}

/// Why a file was not recognised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LibraryUnrecognised"))]
pub enum Unrecognised {
    /// The file is empty.
    Empty,
    /// A zip archive, but not an Android app.
    Archive,
    /// A Windows program not named `.exe`.
    Program,
    /// Plain text.
    Text,
    /// The start matches no known format.
    Header,
}

impl Meta {
    /// The value of the field named as in the JSON (`modelCode`, `videoSystem`, …).
    pub fn get(&self, field: &str) -> Option<&str> {
        let value = match field {
            "container" => &self.container,
            "model" => &self.model,
            "modelCode" => &self.model_code,
            "firmware" => &self.firmware,
            "region" => &self.region,
            "videoSystem" => &self.video_system,
            "saved" => &self.saved,
            "build" => &self.build,
            "revision" => &self.revision,
            "package" => &self.package,
            "version" => &self.version,
            "platform" => &self.platform,
            "format" => &self.format,
            "sha256" => &self.sha256,
            "camera" => &self.camera,
            "title" => &self.title,
            "lut" => &self.lut,
            "input" => &self.input,
            "sony" => &self.sony,
            _ => return None,
        };
        value.as_deref()
    }
}

/// The columns a tab shows beyond kind, name, size, date and id, as [`Meta`]
/// field names. Window and console use the same list.
pub fn columns(tab: Tab) -> &'static [&'static str] {
    match tab {
        Tab::Firmware => &["model", "firmware"],
        Tab::Camset => &["model", "firmware", "videoSystem", "saved"],
        Tab::Backup => &["model", "camera", "build", "region"],
        Tab::Apps => &["package", "version"],
        Tab::Memory => &["format"],
        Tab::Keys => &["sha256"],
        Tab::Documents => &["model"],
        Tab::Luts => &["title", "lut", "input", "sony"],
        Tab::Logs | Tab::Other => &[],
    }
}

/// The most telling details of a file, for the "All" view.
pub fn details(file: &LibraryFile) -> String {
    columns(file.tab)
        .iter()
        .filter_map(|field| file.meta.get(field))
        .take(2)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Now as `YYYYMMDD-HHMMSS` (UTC), for names of files saved into the library.
pub fn stamp() -> String {
    timestamp(std::time::SystemTime::now())
        .map(|t| t.replace(['-', ':', 'Z'], "").replace('T', "-"))
        .unwrap_or_default()
}

/// A whole listing, as `files list --json` prints it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LibraryListing"))]
pub struct Listing {
    /// [`SCHEMA`].
    pub schema: u32,
    /// The library folder.
    pub root: String,
    /// Every file found, sorted by path.
    pub files: Vec<LibraryFile>,
    /// Whether the listing stopped at its limit.
    pub truncated: bool,
    /// The index could not be read; it was moved aside and started afresh.
    pub index_reset: bool,
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::path::PathBuf;

    use pmca_i18n::Localizer;

    use super::detect::{camera_fingerprint, unrecognised};
    use super::edit::valid_name;
    use super::ops::{keep_in, sidecar_state, write_sidecar};
    use super::scan::{relate, version_key};
    use super::settings::carry;
    use super::*;

    #[test]
    fn a_new_name_is_one_plain_file_name() {
        assert!(valid_name("Backup vor Tweak.bin"));
        for bad in
            ["", " a.bin", "a.bin ", "..", "a/b.bin", "a\\b.bin", "c:x", "a?.bin", "a.", "x\u{1}"]
        {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "pmca-library-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The smallest valid backup image: no properties, one data byte.
    fn backup() -> Vec<u8> {
        let mut buf = vec![0u8; 0x101];
        buf[12..16].copy_from_slice(b"BK4\0");
        buf[24..28].copy_from_slice(&0x100u32.to_le_bytes());
        buf[28..32].copy_from_slice(&1u32.to_le_bytes());
        buf[0x40..0x46].copy_from_slice(b"34135_");
        buf[0xc0..0xc3].copy_from_slice(b"EU_");
        let sum = buf
            .iter()
            .enumerate()
            .filter(|(i, _)| !(0x20..0x24).contains(i))
            .fold(0u32, |acc, (_, &b)| acc.wrapping_add(u32::from(b)));
        buf[0x20..0x24].copy_from_slice(&sum.to_le_bytes());
        buf
    }

    #[test]
    fn a_backup_is_recognised_with_its_build_and_region() {
        let data = backup();
        let (kind, meta) = detect("whatever.bin", data.len() as u64, &data, true);
        assert_eq!(kind, Kind::Backup);
        assert_eq!(meta.build.as_deref(), Some("34135_"));
        assert_eq!(meta.region.as_deref(), Some("EU_"));
        assert_eq!(meta.revision.as_deref(), Some("4"));
    }

    #[test]
    fn an_image_kept_from_the_camera_is_marked_and_named_without_a_serial() {
        let dir = TempDir::new("keep");
        let path =
            keep_in(&dir.0, SAFETY_PREFIX, "ILCE-7M4", "20261202-120000", &backup()).unwrap();
        let _ = set_protected(&path, false);
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some("Before-change_ILCE-7M4_20261202-120000.bin")
        );
        let listing = list_in(&dir.0).unwrap();
        let file = &listing.files[0];
        assert_eq!(file.origin.as_deref(), Some(ORIGIN_CAMERA));
        assert_eq!(file.integrity, Some(Integrity::Unchanged));
    }

    /// A library with one backup carrying a note, and a target holding a file of the same name.
    fn two_libraries(tag: &str) -> (TempDir, TempDir) {
        let from = TempDir::new(&format!("{tag}-from"));
        let to = TempDir::new(&format!("{tag}-to"));
        std::fs::create_dir_all(from.0.join("backup")).unwrap();
        std::fs::write(from.0.join("backup/a.bin"), backup()).unwrap();
        list_in(&from.0).unwrap();
        let mut loaded = index::load(&from.0);
        loaded.index.files.get_mut("backup/a.bin").unwrap().note = Some("mine".into());
        index::save(&from.0, &mut loaded.index).unwrap();
        std::fs::create_dir_all(to.0.join("backup")).unwrap();
        std::fs::write(to.0.join("backup/a.bin"), b"other").unwrap();
        (from, to)
    }

    #[test]
    fn copying_the_library_keeps_notes_and_renames_clashes() {
        let (from, to) = two_libraries("copy");
        let l = Localizer::new("en-US");
        let done = carry(&l, &from.0, &to.0, Transfer::Copy, &mut crate::NullSink).unwrap();
        assert_eq!((done.files, done.renamed), (1, 1));
        assert!(from.0.join("backup/a.bin").exists());
        let listing = list_in(&to.0).unwrap();
        let copy = listing.files.iter().find(|f| f.name == "a (2).bin").unwrap();
        assert_eq!(copy.note.as_deref(), Some("mine"));
        assert_eq!(copy.integrity, Some(Integrity::Unchanged));
    }

    #[test]
    fn moving_the_library_empties_the_old_folder() {
        let (from, to) = two_libraries("move");
        let l = Localizer::new("en-US");
        carry(&l, &from.0, &to.0, Transfer::Move, &mut crate::NullSink).unwrap();
        assert!(!from.0.exists());
        assert_eq!(list_in(&to.0).unwrap().files.len(), 2);
    }

    #[test]
    fn leaving_the_files_touches_neither_folder() {
        let (from, to) = two_libraries("leave");
        let l = Localizer::new("en-US");
        let done = carry(&l, &from.0, &to.0, Transfer::Leave, &mut crate::NullSink).unwrap();
        assert_eq!(done.files, 0);
        assert!(from.0.join("backup/a.bin").exists());
        assert_eq!(list_in(&to.0).unwrap().files.len(), 1);
    }

    #[test]
    fn a_library_is_not_moved_into_itself() {
        let (from, _to) = two_libraries("nested");
        let l = Localizer::new("en-US");
        let inner = from.0.join("inner");
        assert!(carry(&l, &from.0, &inner, Transfer::Copy, &mut crate::NullSink).is_err());
    }

    #[test]
    fn the_camera_fingerprint_hides_the_serial() {
        let a = camera_fingerprint("ILCE-7M4", "01234567").unwrap();
        assert_eq!(a.len(), 8);
        assert_eq!(camera_fingerprint("ILCE-7M4", "01234567").as_deref(), Some(a.as_str()));
        assert_ne!(camera_fingerprint("ILCE-7M4", "01234568").as_deref(), Some(a.as_str()));
        assert!(!a.contains("01234567"));
        assert_eq!(camera_fingerprint("ILCE-7M4", ""), None);
    }

    #[test]
    fn the_name_is_not_trusted() {
        let (kind, _) = detect("Backup.bin", 4, b"junk", true);
        assert_eq!(kind, Kind::Unknown);
        let (kind, _) = detect("CAMSET01.DAT", 4, b"junk", true);
        assert_eq!(kind, Kind::Unknown);
    }

    #[test]
    fn a_large_firmware_body_is_read_only_at_its_head() {
        let dir = TempDir::new("big");
        let path = dir.0.join("BODYDATA.DAT");
        let file = File::create(&path).unwrap();
        std::io::Write::write_all(&mut &file, &UFU_MAGIC).unwrap();
        file.set_len(WHOLE_BYTES * 4).unwrap();
        drop(file);
        let listing = list_in(&dir.0).unwrap();
        assert_eq!(listing.files.len(), 1);
        let entry = &listing.files[0];
        assert_eq!(entry.kind, Kind::Firmware);
        assert_eq!(entry.meta.container.as_deref(), Some("UFU"));
        assert_eq!(entry.meta.firmware, None);
    }

    #[test]
    fn ids_are_short_and_stable() {
        assert_eq!(id_of("camset/CAMSET01.DAT").len(), 10);
        assert_eq!(id_of("a/b"), id_of("a/b"));
        assert_ne!(id_of("a/b"), id_of("a/c"));
    }

    #[test]
    fn lookups_go_by_id_or_a_unique_name_only() {
        let dir = TempDir::new("find");
        std::fs::create_dir_all(dir.0.join("a")).unwrap();
        std::fs::create_dir_all(dir.0.join("b")).unwrap();
        std::fs::write(dir.0.join("a/x.bin"), b"1").unwrap();
        std::fs::write(dir.0.join("b/x.bin"), b"2").unwrap();
        std::fs::write(dir.0.join("b/y.bin"), b"3").unwrap();
        let listing = list_in(&dir.0).unwrap();
        assert!(matches!(find(&listing, "x.bin"), Err(Lookup::Ambiguous(ids)) if ids.len() == 2));
        assert_eq!(find(&listing, "y.bin").unwrap().path, "b/y.bin");
        assert_eq!(find(&listing, "a/x.bin").unwrap().path, "a/x.bin");
        let id = id_of("b/y.bin");
        assert_eq!(find(&listing, &id).unwrap().name, "y.bin");
        assert_eq!(find(&listing, "../outside.bin"), Err(Lookup::NotFound));
        assert_eq!(find(&listing, "/etc/passwd"), Err(Lookup::NotFound));
    }

    #[test]
    fn the_json_never_carries_a_serial_number() {
        let dir = TempDir::new("json");
        std::fs::write(dir.0.join("Backup.bin"), backup()).unwrap();
        let json = serde_json::to_string(&list_in(&dir.0).unwrap()).unwrap();
        assert!(json.contains("\"schema\":2"));
        assert!(!json.to_lowercase().contains("serial"));
    }

    #[test]
    fn the_index_holds_checksums_but_nothing_the_content_says() {
        let dir = TempDir::new("index");
        std::fs::write(dir.0.join("Backup.bin"), backup()).unwrap();
        let listing = list_in(&dir.0).unwrap();
        assert!(listing.files.iter().all(|f| f.path != index::FILE));
        let text = std::fs::read_to_string(dir.0.join(index::FILE)).unwrap();
        assert!(text.contains("\"sha256\""));
        for leaked in ["serial", "34135_", "EU_"] {
            assert!(!text.to_lowercase().contains(&leaked.to_lowercase()), "{leaked}");
        }
        let names: Vec<_> =
            std::fs::read_dir(&dir.0).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names.len(), 2);
    }

    #[test]
    fn an_unchanged_file_is_described_without_reading_it() {
        let dir = TempDir::new("detect-cache");
        let path = dir.0.join("a.bin");
        std::fs::write(&path, b"first").unwrap();
        let mut cache = detect_cache::Cache::default();
        let first = detect::describe(&dir.0, &path, &mut cache).unwrap();
        assert!(cache.dirty);
        // A kept result that the content would never give: seen again, so the file was not read.
        cache.files.get_mut("a.bin").unwrap().kind = Kind::Lut;
        assert_eq!(detect::describe(&dir.0, &path, &mut cache).unwrap().kind, Kind::Lut);
        // A changed file is read again.
        std::fs::write(&path, b"second, longer").unwrap();
        assert_eq!(detect::describe(&dir.0, &path, &mut cache).unwrap().kind, first.kind);
    }

    #[test]
    fn a_change_is_noticed_against_the_first_content() {
        let dir = TempDir::new("change");
        let path = dir.0.join("a.bin");
        std::fs::write(&path, b"first").unwrap();
        let first = list_in(&dir.0).unwrap().files.remove(0);
        assert_eq!(first.integrity, Some(Integrity::New));
        assert_eq!(list_in(&dir.0).unwrap().files[0].integrity, Some(Integrity::Unchanged));
        std::fs::write(&path, b"other content").unwrap();
        let changed = list_in(&dir.0).unwrap().files.remove(0);
        assert_eq!(changed.integrity, Some(Integrity::Changed));
        assert_ne!(changed.sha256, first.sha256);
    }

    #[test]
    fn a_note_follows_a_file_renamed_outside_the_library() {
        let dir = TempDir::new("heir");
        std::fs::write(dir.0.join("a.bin"), b"content").unwrap();
        list_in(&dir.0).unwrap();
        let mut loaded = index::load(&dir.0);
        loaded.index.files.get_mut("a.bin").unwrap().note = Some("keep".into());
        index::save(&dir.0, &mut loaded.index).unwrap();
        std::fs::rename(dir.0.join("a.bin"), dir.0.join("b.bin")).unwrap();
        let file = list_in(&dir.0).unwrap().files.remove(0);
        assert_eq!(file.path, "b.bin");
        assert_eq!(file.note.as_deref(), Some("keep"));
        assert_eq!(file.integrity, Some(Integrity::Unchanged));
        assert_eq!(index::load(&dir.0).index.files.len(), 1);
    }

    #[test]
    fn a_broken_index_is_moved_aside_and_rebuilt() {
        let dir = TempDir::new("broken");
        std::fs::write(dir.0.join("a.bin"), b"1").unwrap();
        std::fs::write(dir.0.join(index::FILE), b"{ not json").unwrap();
        let listing = list_in(&dir.0).unwrap();
        assert!(listing.index_reset);
        assert!(dir.0.join(".pmca-index.json.broken").exists());
        assert!(listing.files[0].sha256.is_some());
        assert!(!list_in(&dir.0).unwrap().index_reset);
    }

    #[test]
    fn a_sidecar_confirms_or_contradicts_its_file() {
        let dir = TempDir::new("sidecar");
        let path = dir.0.join("fw.bin");
        std::fs::write(&path, b"firmware").unwrap();
        let sha256 = file_sha256(&path).unwrap();
        assert_eq!(sidecar_state(&path, "fw.bin", &sha256), Sidecar::None);
        write_sidecar(&path, &sha256).unwrap();
        let text = std::fs::read_to_string(dir.0.join("fw.bin.sha256")).unwrap();
        assert_eq!(text, format!("{sha256} *fw.bin\n"));
        assert_eq!(sidecar_state(&path, "fw.bin", &sha256), Sidecar::Match);
        std::fs::write(dir.0.join("fw.bin.sha256"), format!("{}  fw.bin\n", "0".repeat(64)))
            .unwrap();
        assert_eq!(sidecar_state(&path, "fw.bin", &sha256), Sidecar::Mismatch);
        std::fs::write(dir.0.join("fw.bin.sha256"), format!("{}  other.bin\n", "0".repeat(64)))
            .unwrap();
        assert_eq!(sidecar_state(&path, "fw.bin", &sha256), Sidecar::None);
    }

    #[test]
    fn protection_is_the_read_only_flag() {
        let dir = TempDir::new("protect");
        let path = dir.0.join("a.bin");
        std::fs::write(&path, b"1").unwrap();
        assert!(!is_protected(&path));
        set_protected(&path, true).unwrap();
        assert!(list_in(&dir.0).unwrap().files[0].protected);
        set_protected(&path, false).unwrap();
        assert!(!is_protected(&path));
    }

    #[test]
    fn a_clean_up_keeps_the_newest_backups_and_those_with_notes() {
        let dir = TempDir::new("cleanup");
        for name in ["1.bin", "2.bin", "3.bin", "4.bin"] {
            std::fs::write(dir.0.join(name), backup()).unwrap();
        }
        let mut listing = list_in(&dir.0).unwrap();
        for (i, file) in listing.files.iter_mut().enumerate() {
            file.modified = Some(format!("2026-01-0{}T00:00:00Z", i + 1));
        }
        assert_eq!(cleanup(&listing, 2), vec![id_of("2.bin"), id_of("1.bin")]);
        listing.files[0].note = Some("factory state".into());
        assert_eq!(cleanup(&listing, 2), vec![id_of("2.bin")]);
        assert!(cleanup(&listing, 4).is_empty());
    }

    #[test]
    fn an_unrecognised_file_says_why() {
        assert_eq!(unrecognised(0, b""), Unrecognised::Empty);
        assert_eq!(unrecognised(4, b"PK\x03\x04"), Unrecognised::Archive);
        assert_eq!(unrecognised(2, b"MZ"), Unrecognised::Program);
        assert_eq!(unrecognised(9, "Grüße\n\t!".as_bytes()), Unrecognised::Text);
        assert_eq!(unrecognised(3, b"\x00\x01\x02"), Unrecognised::Header);
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = TempDir::new("unused");
        std::fs::write(dir.0.join("a.bin"), b"1").unwrap();
        assert_eq!(unused(&dir.0, "a.bin"), dir.0.join("a (2).bin"));
        assert_eq!(unused(&dir.0, "b.bin"), dir.0.join("b.bin"));
    }

    #[test]
    fn a_folder_is_walked_with_its_subfolders() {
        let source = TempDir::new("src");
        std::fs::create_dir_all(source.0.join("deep/er")).unwrap();
        std::fs::write(source.0.join("a.log"), b"1").unwrap();
        std::fs::write(source.0.join("deep/er/Backup.bin"), backup()).unwrap();
        let mut paths = Vec::new();
        walk(&source.0, 0, &mut paths).unwrap();
        assert_eq!(paths.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_not_followed() {
        let dir = TempDir::new("link");
        let outside = TempDir::new("outside");
        std::fs::write(outside.0.join("secret.bin"), b"1").unwrap();
        std::os::unix::fs::symlink(outside.0.join("secret.bin"), dir.0.join("link.bin")).unwrap();
        std::os::unix::fs::symlink(&outside.0, dir.0.join("linkdir")).unwrap();
        assert!(list_in(&dir.0).unwrap().files.is_empty());
    }

    #[test]
    fn a_changelog_is_a_document_for_its_model_and_linked_to_its_firmware() {
        let dir = TempDir::new("docs");
        std::fs::write(
            dir.0.join("ILCE-6000_changelog.md"),
            "# ILCE-6000 - Firmware-Changelog\n\nText\n",
        )
        .unwrap();
        std::fs::write(dir.0.join("notes.txt"), "plain words\n").unwrap();
        std::fs::write(dir.0.join("fake.pdf"), b"not a pdf").unwrap();
        let listing = list_in(&dir.0).unwrap();
        let log = listing.files.iter().find(|f| f.name.ends_with(".md")).unwrap();
        assert_eq!(log.kind, Kind::Document);
        assert_eq!(log.meta.model.as_deref(), Some("ILCE-6000"));
        assert_eq!(category_of(log), Some("changelog"));
        let notes = listing.files.iter().find(|f| f.name == "notes.txt").unwrap();
        assert_eq!((notes.kind, category_of(notes)), (Kind::Document, Some("general")));
        let fake = listing.files.iter().find(|f| f.name == "fake.pdf").unwrap();
        assert_eq!(fake.kind, Kind::Unknown);

        let mut files = listing.files.clone();
        let mut firmware = files[0].clone();
        firmware.id = "fw".into();
        firmware.kind = Kind::Updater;
        firmware.meta.model = Some("ILCE-6000".into());
        firmware.sha256 = Some("x".into());
        let mut twin = firmware.clone();
        twin.id = "twin".into();
        files.extend([firmware, twin]);
        relate(&mut files);
        let fw = files.iter().find(|f| f.id == "fw").unwrap();
        assert_eq!(fw.changelog.as_deref(), Some(log.id.as_str()));
        assert_eq!(fw.twins, vec!["twin".to_string()]);
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert!(version_key("2.00") > version_key("1.10"));
        assert!(version_key("05") > version_key("04"));
        assert!(version_key("1.10") > version_key("1.05"));
    }

    #[test]
    fn a_document_name_suggests_a_label() {
        let dir = TempDir::new("labels");
        for name in ["A7_Service_Manual_Level2.pdf", "Bedienungsanleitung.txt", "x.txt"] {
            std::fs::write(dir.0.join(name), "text\n").unwrap();
        }
        let listing = list_in(&dir.0).unwrap();
        let label = |name: &str| {
            category_of(listing.files.iter().find(|f| f.name == name).unwrap()).map(str::to_string)
        };
        assert_eq!(label("Bedienungsanleitung.txt").as_deref(), Some("manual"));
        assert_eq!(label("x.txt").as_deref(), Some("general"));
        // Text named .pdf is no PDF.
        assert!(listing.files.iter().any(|f| f.name.ends_with(".pdf") && f.kind == Kind::Unknown));
    }

    #[test]
    fn every_kind_has_a_tab_and_an_id() {
        for kind in Kind::ALL {
            assert!(Tab::from_id(kind.tab().id()).is_some());
            assert_eq!(serde_json::to_string(&kind).unwrap(), format!("\"{}\"", kind.id()));
        }
    }
}
