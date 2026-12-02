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
//! change is noticed, and the user's notes and tags. A file is read whole only
//! when it is new or its size or time changed.
//!
//! What a listing shows is only what the file itself proves. Serial numbers
//! are never part of it, and of a key file only its name, size and digest.

mod check;
mod index;
pub mod known;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use pmca_core::backup::BackupFile;
use pmca_i18n::Localizer;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{Error, ProgressEvent, ProgressSink, Result};
pub use check::FormatCheck;
pub use known::Known;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
    /// Everything else.
    Other,
}

impl Tab {
    /// Every tab, in display order.
    pub const ALL: [Tab; 9] = [
        Tab::Firmware,
        Tab::Camset,
        Tab::Backup,
        Tab::Apps,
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
    pub const ALL: [Kind; 12] = [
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
            Kind::Unknown => Tab::Other,
        }
    }
}

/// What a file says about itself; every field is optional.
///
/// There is deliberately no serial number here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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

// ---------------------------------------------------------------------------
// Location
// ---------------------------------------------------------------------------

/// Remembers the chosen folder, so the console uses the one picked in the window.
const SETTINGS_FILE: &str = "library.json";

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Settings {
    folder: Option<PathBuf>,
    /// Write-protect firmware and backups as they come in; on unless switched off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    protect: Option<bool>,
}

fn settings_path() -> Option<PathBuf> {
    Some(pmca_i18n::catalog::user_data_dir()?.join(SETTINGS_FILE))
}

fn settings() -> Settings {
    settings_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn store(settings: &Settings) -> Result<()> {
    let path = settings_path().ok_or_else(|| Error::Io(std::io::ErrorKind::NotFound.into()))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(settings)?)?;
    Ok(())
}

/// `library` in the user's data folder.
pub fn default_dir() -> Option<PathBuf> {
    Some(pmca_i18n::catalog::user_data_dir()?.join("library"))
}

/// The folder the user chose, if any.
pub fn chosen_dir() -> Option<PathBuf> {
    settings().folder
}

/// The library folder: the one chosen, else [`default_dir`].
pub fn location() -> Option<PathBuf> {
    chosen_dir().or_else(default_dir)
}

/// Remember `folder` as the library; `None` returns to [`default_dir`].
pub fn set_location(folder: Option<&Path>) -> Result<()> {
    store(&Settings { folder: folder.map(Path::to_path_buf), ..settings() })
}

/// What happens to the files of the old library folder when another is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Transfer {
    /// Move them, with their notes, tags and checksums, into the new folder.
    Move,
    /// Copy them; the old folder stays as it is.
    Copy,
    /// Leave them where they are; the library shows what the new folder holds.
    Leave,
}

/// What [`relocate`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LibraryRelocated"))]
pub struct Relocated {
    /// The library folder from now on.
    pub folder: String,
    /// Files copied or moved into it.
    pub files: usize,
    /// Files that took another name because the new folder held one of theirs.
    pub renamed: usize,
}

/// How many files the library folder holds now; what [`relocate`] would carry.
pub fn file_count(l: &Localizer) -> Result<usize> {
    let root = root(l)?;
    let mut paths = Vec::new();
    if root.is_dir() {
        walk(&root, 0, &mut paths)?;
    }
    Ok(paths.len())
}

/// Make `folder` the library (`None`: the default folder), and move, copy or
/// leave the files of the current one.
///
/// Moving and copying take each file's index entry along, so notes, tags,
/// categories and the checksum it came in with survive. A file whose name the
/// new folder already uses gets ` (2)` and so on. Moving deletes the old
/// files only once every copy has been written and has the right size.
pub fn relocate(
    l: &Localizer,
    folder: Option<&Path>,
    transfer: Transfer,
    sink: &mut dyn ProgressSink,
) -> Result<Relocated> {
    let from = root(l)?;
    let to = match folder {
        Some(folder) => folder.to_path_buf(),
        None => default_dir().ok_or_else(|| Error::Operation(l.tr("library-no-folder")))?,
    };
    let outcome = carry(l, &from, &to, transfer, sink)?;
    set_location(if folder.is_some() { Some(&to) } else { None })?;
    Ok(outcome)
}

fn carry(
    l: &Localizer,
    from: &Path,
    to: &Path,
    transfer: Transfer,
    sink: &mut dyn ProgressSink,
) -> Result<Relocated> {
    let (from, to) = (from.to_path_buf(), to.to_path_buf());
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    };
    let mut outcome = Relocated { folder: to.display().to_string(), ..Relocated::default() };
    if transfer != Transfer::Leave && !same(&from, &to) && from.is_dir() {
        let (a, b) = (std::path::absolute(&from)?, std::path::absolute(&to)?);
        if b.starts_with(&a) || a.starts_with(&b) {
            return Err(Error::Operation(l.tr("library-relocate-nested")));
        }
        let mut paths = Vec::new();
        if walk(&from, 0, &mut paths)? {
            return Err(Error::Operation(l.tr("library-relocate-too-many")));
        }
        std::fs::create_dir_all(&to)?;
        let old = index::load(&from).index;
        let mut new = index::load(&to);
        let mut written = Vec::new();
        for (done, source) in paths.iter().enumerate() {
            let percent = u8::try_from(done * 100 / paths.len().max(1)).unwrap_or(100);
            sink.emit(ProgressEvent::progress(
                l.tr_args(
                    "library-relocating",
                    &[("done", &(done + 1).to_string()), ("total", &paths.len().to_string())],
                ),
                percent,
            ));
            let Some(rel) = relative(&from, source) else { continue };
            let wanted = to.join(&rel);
            let dir = wanted.parent().unwrap_or(&to).to_path_buf();
            std::fs::create_dir_all(&dir)?;
            let name = source.file_name().map(|n| n.to_string_lossy().into_owned());
            let target = unused(&dir, &name.unwrap_or_default());
            if target != wanted {
                outcome.renamed += 1;
            }
            std::fs::copy(source, &target)?;
            if std::fs::metadata(&target)?.len() != std::fs::metadata(source)?.len() {
                return Err(Error::Operation(l.tr_arg(
                    "library-relocate-failed",
                    "path",
                    &target.display().to_string(),
                )));
            }
            if let (Some(entry), Some(new_rel)) = (old.files.get(&rel), relative(&to, &target)) {
                let entry = index::Entry { modified: modified_nanos(&target), ..entry.clone() };
                new.index.files.insert(new_rel, entry);
            }
            written.push(source.clone());
        }
        if !new.frozen {
            index::save(&to, &mut new.index)?;
        }
        outcome.files = written.len();
        if transfer == Transfer::Move {
            for source in &written {
                let _ = set_protected(source, false);
                std::fs::remove_file(source)?;
            }
            let _ = std::fs::remove_file(from.join(index::FILE));
            remove_empty_dirs(&from);
        }
    }
    Ok(outcome)
}

/// Remove the folders below `dir` that are empty, and `dir` itself if it is.
fn remove_empty_dirs(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                remove_empty_dirs(&entry.path());
            }
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// Whether firmware and backups are write-protected as they come in.
pub fn auto_protect() -> bool {
    settings().protect.unwrap_or(true)
}

/// Switch write-protecting firmware and backups as they come in.
pub fn set_auto_protect(on: bool) -> Result<()> {
    store(&Settings { protect: Some(on), ..settings() })
}

fn root(l: &Localizer) -> Result<PathBuf> {
    location().ok_or_else(|| Error::Operation(l.tr("library-no-folder")))
}

// ---------------------------------------------------------------------------
// Listing
// ---------------------------------------------------------------------------

/// Every file in the library folder, read as it is now.
pub fn list(l: &Localizer) -> Result<Listing> {
    list_with(l, &mut crate::NullSink)
}

/// [`list`], reporting progress while new or changed files are read whole.
pub fn list_with(l: &Localizer, sink: &mut dyn ProgressSink) -> Result<Listing> {
    let root = root(l)?;
    adopt_safety_copies(&root);
    sync(&root, Some(Hashing { l, sink }))
}

/// Every file under `root`. A missing folder is an empty library.
pub fn list_in(root: &Path) -> Result<Listing> {
    sync(root, None)
}

/// Where progress goes while files are read whole.
struct Hashing<'a> {
    l: &'a Localizer,
    sink: &'a mut dyn ProgressSink,
}

impl Hashing<'_> {
    fn emit(&mut self, done: usize, total: usize) {
        let percent = u8::try_from(done * 100 / total.max(1)).unwrap_or(100);
        let message = self.l.tr_args(
            "library-hashing",
            &[("done", &(done + 1).to_string()), ("total", &total.to_string())],
        );
        self.sink.emit(ProgressEvent::progress(message, percent));
    }
}

/// List `root` and bring its index up to date: files that are new or whose
/// size or time changed are read whole, an entry whose file was renamed
/// outside the library follows it by content, and entries of files that are
/// gone are dropped.
fn sync(root: &Path, mut progress: Option<Hashing<'_>>) -> Result<Listing> {
    let mut paths = Vec::new();
    let truncated = if root.is_dir() { walk(root, 0, &mut paths)? } else { false };
    let mut files: Vec<LibraryFile> =
        paths.iter().filter_map(|path| describe(root, path).ok()).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut loaded = index::load(root);
    let present: BTreeSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let mut orphans: Vec<String> =
        loaded.index.files.keys().filter(|p| !present.contains(p.as_str())).cloned().collect();
    let pending: Vec<usize> = (0..files.len())
        .filter(|&i| {
            let file = &files[i];
            !loaded.index.files.get(&file.path).is_some_and(|entry| {
                entry.size == file.size && entry.modified == modified_nanos(&absolute(root, file))
            })
        })
        .collect();

    let mut fresh = BTreeSet::new();
    let mut dirty = loaded.reset;
    for (done, &i) in pending.iter().enumerate() {
        if let Some(hashing) = progress.as_mut() {
            hashing.emit(done, pending.len());
        }
        let file = &files[i];
        let path = absolute(root, file);
        let Some(sha256) = file_sha256(&path) else { continue };
        let modified = modified_nanos(&path);
        let format = check::check(file.kind, &path, file.size);
        let entry = match loaded.index.files.remove(&file.path) {
            Some(entry) => index::Entry { size: file.size, modified, sha256, format, ..entry },
            None => {
                let heir = orphans.iter().position(|old| {
                    loaded
                        .index
                        .files
                        .get(old)
                        .is_some_and(|e| e.size == file.size && e.sha256 == sha256)
                });
                match heir.and_then(|k| loaded.index.files.remove(&orphans.swap_remove(k))) {
                    Some(entry) => index::Entry { modified, format, ..entry },
                    None => {
                        fresh.insert(file.path.clone());
                        new_entry(file.size, modified, sha256, format)
                    }
                }
            }
        };
        loaded.index.files.insert(file.path.clone(), entry);
        dirty = true;
    }
    if !truncated {
        for old in orphans {
            dirty |= loaded.index.files.remove(&old).is_some();
        }
    }

    for file in &mut files {
        file.protected = is_protected(&absolute(root, file));
        if let Some(entry) = loaded.index.files.get(&file.path) {
            enrich(file, entry, fresh.contains(&file.path));
        }
        if file.kind == Kind::Document {
            file.suggested_category = Some(suggest_category(file).into());
        }
    }
    relate(&mut files);
    if dirty && !loaded.frozen && root.is_dir() {
        // A library on read-only media still lists; it only cannot remember.
        let _ = index::save(root, &mut loaded.index);
    }
    Ok(Listing {
        schema: SCHEMA,
        root: root.display().to_string(),
        files,
        truncated,
        index_reset: loaded.reset,
    })
}

fn new_entry(size: u64, modified: u64, sha256: String, format: FormatCheck) -> index::Entry {
    index::Entry {
        size,
        modified,
        baseline: sha256.clone(),
        sha256,
        added: timestamp(std::time::SystemTime::now()).unwrap_or_default(),
        verified: None,
        format,
        note: None,
        tags: Vec::new(),
        category: None,
        origin: None,
    }
}

/// Add what the index knows to a described file.
fn enrich(file: &mut LibraryFile, entry: &index::Entry, fresh: bool) {
    file.integrity = Some(if fresh {
        Integrity::New
    } else if entry.sha256 == entry.baseline {
        Integrity::Unchanged
    } else {
        Integrity::Changed
    });
    file.sha256 = Some(entry.sha256.clone());
    file.format = Some(entry.format);
    file.added = Some(entry.added.clone());
    file.verified = entry.verified.clone();
    file.note = entry.note.clone();
    file.tags = entry.tags.clone();
    file.category = entry.category.clone();
    file.origin = entry.origin.clone();
    file.known = known::lookup(&entry.sha256, file.size).cloned();
    if let Some(known) = &file.known {
        // The hash proves what the head alone could not: an updater archive, the version.
        if file.kind == Kind::Unknown {
            file.kind = if known.package == "dat" { Kind::Firmware } else { Kind::Updater };
            file.tab = file.kind.tab();
            file.unrecognised = None;
        }
        file.meta.model.get_or_insert_with(|| known.models.join(", "));
        file.meta.firmware.get_or_insert_with(|| known.version.clone());
        file.meta.platform = Some(known.platform.clone());
    }
}

/// The labels offered for documents; any other word is allowed too.
pub const CATEGORIES: [&str; 4] = ["general", "manual", "service-manual", "changelog"];

/// The label a document's name suggests: changelog, service manual, manual,
/// else general. Only a suggestion; the user's label wins.
fn suggest_category(file: &LibraryFile) -> &'static str {
    let name = file.name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["changelog", "release-notes", "release_notes", "releasenotes", "änderung"]) {
        "changelog"
    } else if has(&["service", "repair", "level2", "level3", "level_2", "level_3", "reparatur"]) {
        "service-manual"
    } else if has(&[
        "manual",
        "handbuch",
        "anleitung",
        "helpguide",
        "help_guide",
        "help-guide",
        "guide",
    ]) {
        "manual"
    } else {
        "general"
    }
}

/// The label that counts for a document: the user's, else the suggested one.
pub fn category_of(file: &LibraryFile) -> Option<&str> {
    file.category.as_deref().or(file.suggested_category.as_deref())
}

/// The models a file is for: those of the official file it is, else the one it names.
pub fn models_of(file: &LibraryFile) -> Vec<String> {
    match (&file.known, &file.meta.model) {
        (Some(known), _) => known.models.clone(),
        (None, Some(model)) => model.split(", ").map(str::to_string).collect(),
        (None, None) => Vec::new(),
    }
}

/// A version as numbers, for comparing `1.10` with `2.00` or `05` with `04`.
fn version_key(version: &str) -> Vec<u32> {
    version.split(['.', ' ']).map(|part| part.trim().parse().unwrap_or(0)).collect()
}

/// Links between the files of one listing: identical content, the newest
/// official firmware per model, and the changelog for a model.
fn relate(files: &mut [LibraryFile]) {
    let mut by_content: BTreeMap<(u64, String), Vec<String>> = BTreeMap::new();
    for file in files.iter() {
        if let Some(sha256) = &file.sha256 {
            by_content.entry((file.size, sha256.clone())).or_default().push(file.id.clone());
        }
    }
    let mut newest: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let mut changelogs: BTreeMap<String, String> = BTreeMap::new();
    for file in files.iter() {
        if let Some(known) = file.known.as_ref().filter(|k| !k.step) {
            for model in &known.models {
                let best = newest.entry(model.clone()).or_default();
                *best = std::cmp::max(best.clone(), version_key(&known.version));
            }
        }
        if file.kind == Kind::Document && category_of(file) == Some("changelog") {
            for model in models_of(file) {
                changelogs.entry(model).or_insert_with(|| file.id.clone());
            }
        }
    }
    for file in files.iter_mut() {
        if let Some(sha256) = &file.sha256
            && let Some(ids) = by_content.get(&(file.size, sha256.clone()))
        {
            file.twins = ids.iter().filter(|id| **id != file.id).cloned().collect();
        }
        file.newest = file.known.as_ref().is_some_and(|known| {
            !known.step
                && known.models.iter().any(|m| newest.get(m) == Some(&version_key(&known.version)))
        });
        if file.kind != Kind::Document {
            file.changelog = models_of(file).iter().find_map(|m| changelogs.get(m).cloned());
        }
    }
}

fn modified_nanos(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
}

/// Whether the file is write-protected on disk.
fn is_protected(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly())
}

/// Write-protect a file, or lift the protection.
fn set_protected(path: &Path, on: bool) -> std::io::Result<()> {
    let mut permissions = std::fs::metadata(path)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = permissions.mode();
        permissions.set_mode(if on { mode & !0o222 } else { mode | 0o200 });
    }
    #[cfg(not(unix))]
    permissions.set_readonly(on);
    std::fs::set_permissions(path, permissions)
}

/// The kinds protected as they come in, when that is switched on.
fn protected_kind(kind: Kind) -> bool {
    matches!(kind, Kind::Firmware | Kind::Updater | Kind::Backup)
}

/// Collect regular files below `dir`; symbolic links are never followed.
fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<bool> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.ends_with(".part") {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if depth < MAX_DEPTH && walk(&entry.path(), depth + 1, out)? {
                return Ok(true);
            }
        } else if kind.is_file() {
            if out.len() >= MAX_FILES {
                return Ok(true);
            }
            out.push(entry.path());
        }
    }
    Ok(false)
}

/// The id of a relative path.
pub fn id_of(relative: &str) -> String {
    let digest = Sha256::digest(relative.as_bytes());
    digest.iter().take(5).map(|b| format!("{b:02x}")).collect()
}

fn relative(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rest
        .components()
        .map(|c| match c {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    Some(parts.join("/"))
}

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
fn camera_fingerprint(model: &str, serial: &str) -> Option<String> {
    if serial.is_empty() {
        return None;
    }
    let key = fingerprint_key()?;
    let message = format!("pmca-camera\0{model}\0{serial}");
    let tag = ring::hmac::sign(key, message.as_bytes());
    Some(tag.as_ref().iter().take(4).map(|b| format!("{b:02x}")).collect())
}

/// Describe one file of the library.
fn describe(root: &Path, path: &Path) -> Result<LibraryFile> {
    let meta = std::fs::symlink_metadata(path)?;
    let rel = relative(root, path).ok_or_else(|| Error::Operation(path.display().to_string()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (kind, info, unrecognised) = inspect(path, &name, meta.len())?;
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
    })
}

fn timestamp(time: std::time::SystemTime) -> Option<String> {
    let secs = time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let t = pmca_core::usagelog::DateTime::from_unix(u32::try_from(secs).ok()?);
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    ))
}

/// Read what is needed to tell the kind of `path`, and no more.
fn inspect(path: &Path, name: &str, size: u64) -> Result<(Kind, Meta, Option<Unrecognised>)> {
    let mut file = File::open(path)?;
    let mut head = Vec::with_capacity(HEAD_BYTES.min(size as usize));
    (&mut file).take(HEAD_BYTES as u64).read_to_end(&mut head)?;
    let first = detect(name, size, &head, size <= head.len() as u64);
    let wanted = match first.0 {
        Kind::Camset | Kind::Backup | Kind::Apk => WHOLE_BYTES,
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
fn unrecognised(size: u64, head: &[u8]) -> Unrecognised {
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

fn extension(name: &str) -> String {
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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------------------
// Finding, resolving, changing
// ---------------------------------------------------------------------------

/// The prefix that names a library file instead of a path.
pub const PREFIX: &str = "library:";

/// Why a query matched no single file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// Nothing matched.
    NotFound,
    /// Several files matched; their ids.
    Ambiguous(Vec<String>),
}

/// The file with this id, or the one file with this name or relative path.
pub fn find<'a>(listing: &'a Listing, query: &str) -> std::result::Result<&'a LibraryFile, Lookup> {
    let query = query.trim();
    if let Some(file) = listing.files.iter().find(|f| f.id == query) {
        return Ok(file);
    }
    let matches: Vec<&LibraryFile> =
        listing.files.iter().filter(|f| f.name == query || f.path == query).collect();
    match matches.as_slice() {
        [one] => Ok(one),
        [] => Err(Lookup::NotFound),
        many => Err(Lookup::Ambiguous(many.iter().map(|f| f.id.clone()).collect())),
    }
}

fn lookup_error(l: &Localizer, query: &str, lookup: Lookup) -> Error {
    match lookup {
        Lookup::NotFound => Error::Operation(l.tr_arg("library-not-found", "query", query)),
        Lookup::Ambiguous(ids) => Error::Operation(
            l.tr_args("library-ambiguous", &[("query", query), ("ids", &ids.join(", "))]),
        ),
    }
}

/// The absolute path of the library file `query` names.
pub fn path_of(l: &Localizer, query: &str) -> Result<(LibraryFile, PathBuf)> {
    let root = root(l)?;
    let listing = list_in(&root)?;
    let file = find(&listing, query).map_err(|e| lookup_error(l, query, e))?.clone();
    let path = absolute(&root, &file);
    Ok((file, path))
}

/// The absolute path of a listed file under `root`.
pub fn absolute(root: &Path, file: &LibraryFile) -> PathBuf {
    file.path.split('/').fold(root.to_path_buf(), |path, part| path.join(part))
}

/// A path as given, or the library file it names with `library:<id|name>`.
pub fn resolve(l: &Localizer, spec: &Path) -> Result<PathBuf> {
    match spec.to_str().and_then(|s| s.strip_prefix(PREFIX)) {
        Some(query) => Ok(path_of(l, query)?.1),
        None => Ok(spec.to_path_buf()),
    }
}

/// Whether `spec` asks for a new file in the library (`library:`).
pub fn is_save_target(spec: &Path) -> bool {
    spec.to_str() == Some(PREFIX)
}

/// A new, unused path in the library's `tab` folder for a file called `name`.
pub fn save_target(l: &Localizer, tab: Tab, name: &str) -> Result<PathBuf> {
    let dir = root(l)?.join(tab.id());
    std::fs::create_dir_all(&dir)?;
    Ok(unused(&dir, name))
}

/// `dir/name`, or `dir/stem (2).ext` and so on when that is taken.
fn unused(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|candidate| !candidate.exists())
        .unwrap_or(first)
}

/// Whether a `.sha256` file next to an imported file confirmed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sidecar {
    /// There is none, or it names another file.
    None,
    /// It holds this file's SHA-256.
    Match,
    /// It holds another SHA-256: the file is not what was published.
    Mismatch,
}

/// What importing one file did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileImport {
    /// The file as it is now in the library; `None` when a mismatch stopped it.
    pub file: Option<LibraryFile>,
    /// What a `.sha256` file next to the source said.
    pub sidecar: Sidecar,
    /// The source, so a stopped import can be repeated on purpose.
    pub source: String,
}

/// Copy `source` into the folder of its kind. The original stays where it is.
///
/// A `.sha256` file next to it is checked; when it disagrees, nothing is
/// copied unless `force` says the user wants the file anyway.
pub fn import(l: &Localizer, source: &Path, force: bool) -> Result<FileImport> {
    let meta = std::fs::metadata(source)?;
    if !meta.is_file() {
        return Err(Error::Operation(l.tr("library-not-a-file")));
    }
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| Error::Operation(l.tr("library-not-a-file")))?;
    let root = root(l)?;
    let sha256 = file_sha256(source).ok_or_else(|| Error::Operation(l.tr("library-not-a-file")))?;
    let sidecar = sidecar_state(source, &name, &sha256);
    let shown = source.display().to_string();
    if sidecar == Sidecar::Mismatch && !force {
        return Ok(FileImport { file: None, sidecar, source: shown });
    }
    let kind = kind_of(source, &name, meta.len(), &sha256)?;
    let (rel, entry) = copy_into(&root, kind, source, &name, meta.len(), sha256)?;
    record(&root, vec![(rel.clone(), entry)]);
    let file = list_in(&root)?.files.into_iter().find(|f| f.path == rel);
    Ok(FileImport { file, sidecar, source: shown })
}

/// The kind of a file about to come in; the list of official files can tell
/// an updater archive the head alone cannot.
fn kind_of(source: &Path, name: &str, size: u64, sha256: &str) -> Result<Kind> {
    let (kind, _, _) = inspect(source, name, size)?;
    Ok(match known::lookup(sha256, size) {
        Some(known) if kind == Kind::Unknown => {
            if known.package == "dat" {
                Kind::Firmware
            } else {
                Kind::Updater
            }
        }
        _ => kind,
    })
}

/// Copy a file into the folder of `kind`, protect it if wanted, and return
/// its relative path with the index entry it starts with.
fn copy_into(
    root: &Path,
    kind: Kind,
    source: &Path,
    name: &str,
    size: u64,
    sha256: String,
) -> Result<(String, index::Entry)> {
    let dir = root.join(kind.tab().id());
    std::fs::create_dir_all(&dir)?;
    let target = unused(&dir, name);
    std::fs::copy(source, &target)?;
    // A copy keeps the source's read-only flag; what counts is the library's setting.
    let _ = set_protected(&target, auto_protect() && protected_kind(kind));
    let rel = relative(root, &target).unwrap_or_default();
    let format = check::check(kind, &target, size);
    Ok((rel, new_entry(size, modified_nanos(&target), sha256, format)))
}

/// Add entries to the index of `root` in one write.
fn record(root: &Path, entries: Vec<(String, index::Entry)>) {
    if entries.is_empty() {
        return;
    }
    let mut loaded = index::load(root);
    if loaded.frozen {
        return;
    }
    loaded.index.files.extend(entries);
    let _ = index::save(root, &mut loaded.index);
}

/// What a `.sha256` file next to `source` says about it.
fn sidecar_state(source: &Path, name: &str, sha256: &str) -> Sidecar {
    let mut side = source.as_os_str().to_owned();
    side.push(".sha256");
    let side = PathBuf::from(side);
    let small = std::fs::metadata(&side).is_ok_and(|m| m.len() <= 64 * 1024);
    let Some(text) = small.then(|| std::fs::read_to_string(&side).ok()).flatten() else {
        return Sidecar::None;
    };
    let expected = text.lines().find_map(|line| {
        let (hash, rest) = line.trim().split_once(char::is_whitespace).unwrap_or((line.trim(), ""));
        let file = rest.trim_start().trim_start_matches('*');
        let valid = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (valid && (file.is_empty() || file == name)).then(|| hash.to_ascii_lowercase())
    });
    match expected {
        None => Sidecar::None,
        Some(hash) if hash == sha256 => Sidecar::Match,
        Some(_) => Sidecar::Mismatch,
    }
}

/// Write `<file>.sha256` next to `target`, in the format of `sha256sum`.
fn write_sidecar(target: &Path, sha256: &str) -> Result<()> {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut side = target.as_os_str().to_owned();
    side.push(".sha256");
    std::fs::write(PathBuf::from(side), format!("{sha256} *{name}\n"))?;
    Ok(())
}

/// What importing a folder did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderImport {
    /// Files copied into the library.
    pub imported: usize,
    /// Files the library already held with the same name and content.
    pub skipped: usize,
    /// Files a `.sha256` next to them confirmed.
    pub verified: usize,
    /// Files a `.sha256` next to them contradicted; not copied.
    pub mismatched: Vec<String>,
}

/// Copy every file of `folder` and its sub-folders into the folders of their
/// kinds. A file already there with the same name and content is skipped, so
/// importing the same folder twice adds nothing; `.sha256` files are checked
/// against their file and not copied themselves. Progress goes to `sink`.
pub fn import_folder(
    l: &Localizer,
    folder: &Path,
    sink: &mut dyn crate::ProgressSink,
) -> Result<FolderImport> {
    let root = root(l)?;
    let mut sources = Vec::new();
    walk(folder, 0, &mut sources)?;
    let total = sources.len();
    let mut outcome = FolderImport::default();
    let mut entries = Vec::new();
    for (done, source) in sources.into_iter().enumerate() {
        let percent = u8::try_from(done * 100 / total.max(1)).unwrap_or(100);
        sink.emit(crate::ProgressEvent::progress(
            l.tr_args(
                "library-importing",
                &[("done", &(done + 1).to_string()), ("total", &total.to_string())],
            ),
            percent,
        ));
        // A library inside the folder being imported is not imported into itself.
        if source.starts_with(&root) {
            continue;
        }
        let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if name.to_ascii_lowercase().ends_with(".sha256") {
            continue;
        }
        let size = std::fs::metadata(&source)?.len();
        let Some(sha256) = file_sha256(&source) else { continue };
        match sidecar_state(&source, &name, &sha256) {
            Sidecar::Mismatch => {
                outcome.mismatched.push(name);
                continue;
            }
            Sidecar::Match => outcome.verified += 1,
            Sidecar::None => {}
        }
        let kind = kind_of(&source, &name, size, &sha256)?;
        let existing = root.join(kind.tab().id()).join(&name);
        if std::fs::metadata(&existing).is_ok_and(|m| m.len() == size)
            && file_sha256(&existing).as_deref() == Some(sha256.as_str())
        {
            outcome.skipped += 1;
            continue;
        }
        entries.push(copy_into(&root, kind, &source, &name, size, sha256)?);
        outcome.imported += 1;
    }
    record(&root, entries);
    Ok(outcome)
}

/// Record a file PMCA just saved into the library: remember that it was read
/// straight from the camera when `from_camera`, and write-protect it if that
/// is switched on for its kind. A file outside the library is only protected.
pub fn saved(path: &Path, from_camera: bool) -> Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = std::fs::metadata(path)?.len();
    let (kind, _, _) = inspect(path, &name, size)?;
    if auto_protect() && protected_kind(kind) {
        set_protected(path, true)?;
    }
    if let Some(root) = location()
        && let Some(rel) = relative(&root, path)
        && let Some(sha256) = file_sha256(path)
    {
        let format = check::check(kind, path, size);
        let mut entry = new_entry(size, modified_nanos(path), sha256, format);
        if from_camera {
            entry.origin = Some(ORIGIN_CAMERA.into());
        }
        record(&root, vec![(rel, entry)]);
    }
    Ok(())
}

/// [`LibraryFile::origin`] of a file PMCA read straight from the camera.
pub const ORIGIN_CAMERA: &str = "camera";

/// Keep an image just read from the camera in the library's backup folder as
/// `<prefix>_<model>_<stamp>.bin`, marked as read from the camera.
///
/// `None` when the library folder cannot be written; the caller then keeps
/// the image where it did before.
pub(crate) fn keep_from_camera(prefix: &str, model: &str, image: &[u8]) -> Option<PathBuf> {
    keep_in(&location()?, prefix, model, &stamp(), image)
}

fn keep_in(root: &Path, prefix: &str, model: &str, stamp: &str, image: &[u8]) -> Option<PathBuf> {
    let dir = root.join(Tab::Backup.id());
    std::fs::create_dir_all(&dir).ok()?;
    let model: String = model
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    let name = if model.is_empty() {
        format!("{prefix}_{stamp}.bin")
    } else {
        format!("{prefix}_{model}_{stamp}.bin")
    };
    let path = unused(&dir, &name);
    std::fs::write(&path, image).ok()?;
    let size = image.len() as u64;
    let _ = set_protected(&path, auto_protect() && protected_kind(Kind::Backup));
    let rel = relative(root, &path)?;
    let format = check::check(Kind::Backup, &path, size);
    let mut entry = new_entry(size, modified_nanos(&path), hex(&Sha256::digest(image)), format);
    entry.origin = Some(ORIGIN_CAMERA.into());
    record(root, vec![(rel, entry)]);
    Some(path)
}

/// Move the safety copies older versions kept in the user's data folder into
/// the library, once. Their names carried the serial number; the library's
/// names carry only the model and the time.
fn adopt_safety_copies(root: &Path) {
    let Some(dir) = crate::direct::rollback_dir() else { return };
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
        if path.extension().and_then(|e| e.to_str()) != Some("bin") {
            continue;
        }
        let Ok(image) = std::fs::read(&path) else { continue };
        let Ok(patch) = pmca_platform::BackupPatch::new(image.clone()) else { continue };
        let model = crate::backup::model_name(&patch);
        // Old names end in `-<seconds since 1970>.bin`.
        let seconds = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit('-').next())
            .and_then(|s| s.parse::<u64>().ok());
        let when = seconds.map_or_else(std::time::SystemTime::now, |s| {
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(s)
        });
        let stamp = timestamp(when)
            .map(|t| t.replace(['-', ':', 'Z'], "").replace('T', "-"))
            .unwrap_or_default();
        if keep_in(root, SAFETY_PREFIX, &model, &stamp, &image).is_some() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// The name prefix of the image kept before PMCA writes to the camera.
pub(crate) const SAFETY_PREFIX: &str = "Before-change";

/// Copy the library file `query` names into `folder`; key files are refused.
/// With `sha256`, a `<name>.sha256` in the format of `sha256sum` goes with it.
pub fn export(l: &Localizer, query: &str, folder: &Path, sha256: bool) -> Result<PathBuf> {
    let (file, path) = path_of(l, query)?;
    if file.kind == Kind::Keyfile {
        return Err(Error::Operation(l.tr("library-key-export-refused")));
    }
    copy_out(&file, &path, folder, sha256)
}

fn copy_out(file: &LibraryFile, path: &Path, folder: &Path, sha256: bool) -> Result<PathBuf> {
    let target = unused(folder, &file.name);
    std::fs::copy(path, &target)?;
    // The protection belongs to the library's copy, not to the one handed out.
    let _ = set_protected(&target, false);
    if sha256 && let Some(hash) = file.sha256.clone().or_else(|| file_sha256(&target)) {
        write_sidecar(&target, &hash)?;
    }
    Ok(target)
}

/// What a batch export did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchExport {
    /// Files copied.
    pub exported: usize,
    /// Key files left out.
    pub keys_skipped: usize,
}

/// Copy the library files with these ids into `folder`; key files are left out.
pub fn export_many(
    l: &Localizer,
    ids: &[String],
    folder: &Path,
    sha256: bool,
) -> Result<BatchExport> {
    let root = root(l)?;
    let listing = list_in(&root)?;
    let mut outcome = BatchExport::default();
    for id in ids {
        let file = find(&listing, id).map_err(|e| lookup_error(l, id, e))?;
        if file.kind == Kind::Keyfile {
            outcome.keys_skipped += 1;
            continue;
        }
        copy_out(file, &absolute(&root, file), folder, sha256)?;
        outcome.exported += 1;
    }
    Ok(outcome)
}

/// The path of a listed file, checked to still lie inside the library.
fn checked_path(l: &Localizer, root: &Path, file: &LibraryFile) -> Result<PathBuf> {
    let path = absolute(root, file);
    // The listing never follows links, but the file could have been swapped since.
    let inside = std::fs::canonicalize(&path)?.starts_with(std::fs::canonicalize(root)?);
    if !inside || std::fs::symlink_metadata(&path)?.file_type().is_symlink() {
        return Err(lookup_error(l, &file.id, Lookup::NotFound));
    }
    Ok(path)
}

fn trash_error(e: trash::Error) -> Error {
    Error::Io(std::io::Error::other(e.to_string()))
}

/// Move the library file `query` names to the system's recycle bin. Only ever
/// a file on this computer; it can be restored from there. A protected file
/// is refused unless `unprotect` lifts its protection first.
pub fn delete(l: &Localizer, query: &str, unprotect: bool) -> Result<LibraryFile> {
    let root = root(l)?;
    let (file, _) = path_of(l, query)?;
    let path = unprotected(l, &root, &file, unprotect)?;
    trash::delete(path).map_err(trash_error)?;
    Ok(file)
}

/// The checked path of a file about to change; its protection is lifted only when allowed.
fn unprotected(l: &Localizer, root: &Path, file: &LibraryFile, unprotect: bool) -> Result<PathBuf> {
    let path = checked_path(l, root, file)?;
    if file.protected {
        if !unprotect {
            return Err(Error::Operation(l.tr_arg("library-protected", "name", &file.name)));
        }
        set_protected(&path, false)?;
    }
    Ok(path)
}

/// Move the library files with these ids to the recycle bin; their number.
pub fn delete_many(l: &Localizer, ids: &[String], unprotect: bool) -> Result<usize> {
    let root = root(l)?;
    let listing = list_in(&root)?;
    let files = ids
        .iter()
        .map(|id| find(&listing, id).map_err(|e| lookup_error(l, id, e)))
        .collect::<Result<Vec<_>>>()?;
    if !unprotect && let Some(file) = files.iter().find(|f| f.protected) {
        return Err(Error::Operation(l.tr_arg("library-protected", "name", &file.name)));
    }
    let paths = files
        .iter()
        .map(|file| unprotected(l, &root, file, unprotect))
        .collect::<Result<Vec<_>>>()?;
    trash::delete_all(&paths).map_err(trash_error)?;
    Ok(paths.len())
}

/// Whether `name` can be a file name in the library: one plain component.
fn valid_name(name: &str) -> bool {
    const FORBIDDEN: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed == name
        && name.len() <= 255
        && !matches!(name, "." | "..")
        && !name.ends_with('.')
        && !name.chars().any(|c| c.is_control() || FORBIDDEN.contains(&c))
}

/// Give the library file `query` names a new name in the same folder. The id
/// changes with it, because it is made from the path.
pub fn rename(l: &Localizer, query: &str, name: &str) -> Result<LibraryFile> {
    if !valid_name(name) {
        return Err(Error::Operation(l.tr("library-rename-invalid")));
    }
    let root = root(l)?;
    let (file, _) = path_of(l, query)?;
    let path = unprotected(l, &root, &file, false)?;
    let target = path.with_file_name(name);
    if target.exists() && !same_entry(&path, &target) {
        return Err(Error::Operation(l.tr_arg("library-rename-taken", "name", name)));
    }
    std::fs::rename(&path, &target)?;
    let rel = relative(&root, &target).unwrap_or_default();
    // The note and tags go with the file.
    let mut loaded = index::load(&root);
    if !loaded.frozen
        && let Some(entry) = loaded.index.files.remove(&file.path)
    {
        loaded.index.files.insert(rel.clone(), entry);
        let _ = index::save(&root, &mut loaded.index);
    }
    refreshed(l, &root, &rel)
}

/// The same directory entry, as a rename that only changes letter case is on Windows.
fn same_entry(a: &Path, b: &Path) -> bool {
    matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// The file at `rel`, listed afresh.
fn refreshed(l: &Localizer, root: &Path, rel: &str) -> Result<LibraryFile> {
    list_in(root)?
        .files
        .into_iter()
        .find(|f| f.path == rel)
        .ok_or_else(|| lookup_error(l, rel, Lookup::NotFound))
}

/// Groups of files with identical content, each group oldest first.
pub fn duplicates(l: &Localizer) -> Result<Vec<Vec<String>>> {
    let listing = list(l)?;
    let mut by_content: BTreeMap<(u64, &str), Vec<&LibraryFile>> = BTreeMap::new();
    for file in &listing.files {
        if let Some(sha256) = &file.sha256 {
            by_content.entry((file.size, sha256)).or_default().push(file);
        }
    }
    Ok(by_content
        .into_values()
        .filter(|files| files.len() > 1)
        .map(|mut group| {
            group.sort_by(|a, b| a.modified.cmp(&b.modified).then(a.path.cmp(&b.path)));
            group.iter().map(|f| f.id.clone()).collect()
        })
        .collect())
}

/// Change the index entry of the file `query` names, and list it afresh.
fn update_entry(
    l: &Localizer,
    query: &str,
    change: impl FnOnce(&mut index::Entry) -> Result<()>,
) -> Result<LibraryFile> {
    let root = root(l)?;
    let listing = list_in(&root)?;
    let file = find(&listing, query).map_err(|e| lookup_error(l, query, e))?;
    let mut loaded = index::load(&root);
    if loaded.frozen {
        return Err(Error::Operation(l.tr("library-index-newer")));
    }
    let entry = loaded
        .index
        .files
        .get_mut(&file.path)
        .ok_or_else(|| Error::Operation(l.tr("library-not-indexed")))?;
    change(entry)?;
    index::save(&root, &mut loaded.index)?;
    refreshed(l, &root, &file.path)
}

/// Set or clear the note of the file `query` names.
pub fn set_note(l: &Localizer, query: &str, note: Option<&str>) -> Result<LibraryFile> {
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > NOTE_MAX) {
        return Err(Error::Operation(l.tr_arg(
            "library-note-too-long",
            "max",
            &NOTE_MAX.to_string(),
        )));
    }
    update_entry(l, query, |entry| {
        entry.note = note.map(str::to_string);
        Ok(())
    })
}

/// Give the document `query` names a label, or clear it to fall back to the suggestion.
pub fn set_category(l: &Localizer, query: &str, category: Option<&str>) -> Result<LibraryFile> {
    let category = category.map(str::trim).filter(|c| !c.is_empty());
    if category.is_some_and(|c| c.chars().count() > TAG_MAX || c.chars().any(char::is_control)) {
        return Err(Error::Operation(l.tr_arg("library-tag-invalid", "max", &TAG_MAX.to_string())));
    }
    update_entry(l, query, |entry| {
        entry.category = category.map(str::to_string);
        Ok(())
    })
}

/// The text of a document of the library, up to 1 MiB, for showing it.
pub fn document_text(l: &Localizer, query: &str) -> Result<String> {
    let root = root(l)?;
    let (file, _) = path_of(l, query)?;
    if file.kind != Kind::Document || !is_plain_text(&file.name) {
        return Err(Error::Operation(l.tr("library-not-text")));
    }
    let mut data = Vec::new();
    File::open(checked_path(l, &root, &file)?)?.take(SMALL_BYTES).read_to_end(&mut data)?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn is_plain_text(name: &str) -> bool {
    matches!(extension(name).as_str(), "md" | "markdown" | "txt")
}

/// Add a tag to the file `query` names, or remove it.
pub fn tag(l: &Localizer, query: &str, tag: &str, add: bool) -> Result<LibraryFile> {
    let tag = tag.trim();
    let valid = !tag.is_empty()
        && tag.chars().count() <= TAG_MAX
        && !tag.chars().any(|c| c.is_control() || c == ',');
    if add && !valid {
        return Err(Error::Operation(l.tr_arg("library-tag-invalid", "max", &TAG_MAX.to_string())));
    }
    update_entry(l, query, |entry| {
        let held = entry.tags.iter().position(|t| t.to_lowercase() == tag.to_lowercase());
        match (add, held) {
            (true, None) if entry.tags.len() >= TAGS_MAX => {
                return Err(Error::Operation(l.tr_arg(
                    "library-tags-full",
                    "max",
                    &TAGS_MAX.to_string(),
                )));
            }
            (true, None) => entry.tags.push(tag.to_string()),
            (false, Some(i)) => {
                entry.tags.remove(i);
            }
            _ => {}
        }
        Ok(())
    })
}

/// Take the current content of the file `query` names as its new baseline.
pub fn accept(l: &Localizer, query: &str) -> Result<LibraryFile> {
    update_entry(l, query, |entry| {
        entry.baseline = entry.sha256.clone();
        Ok(())
    })
}

/// Write-protect the library files with these ids, or lift it; their number.
pub fn protect(l: &Localizer, ids: &[String], on: bool) -> Result<usize> {
    let root = root(l)?;
    let listing = list_in(&root)?;
    for id in ids {
        let file = find(&listing, id).map_err(|e| lookup_error(l, id, e))?;
        set_protected(&checked_path(l, &root, file)?, on)?;
    }
    Ok(ids.len())
}

/// What reading files again found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    /// Files read whole.
    pub checked: usize,
    /// Of those, files whose content differs from their baseline.
    pub changed: usize,
    /// Of those, files whose format checksums fail.
    pub damaged: usize,
    /// Files that could not be read.
    pub unreadable: usize,
}

/// Read the files with these ids again, every byte, whatever their size and
/// time say; all files when `ids` is empty. Catches a change that kept both.
pub fn verify(l: &Localizer, ids: &[String], sink: &mut dyn ProgressSink) -> Result<VerifyReport> {
    let root = root(l)?;
    let listing = list_in(&root)?;
    let files: Vec<&LibraryFile> = if ids.is_empty() {
        listing.files.iter().collect()
    } else {
        ids.iter()
            .map(|id| find(&listing, id).map_err(|e| lookup_error(l, id, e)))
            .collect::<Result<_>>()?
    };
    let mut loaded = index::load(&root);
    if loaded.frozen {
        return Err(Error::Operation(l.tr("library-index-newer")));
    }
    let now = timestamp(std::time::SystemTime::now());
    let mut report = VerifyReport::default();
    for (done, file) in files.iter().enumerate() {
        let percent = u8::try_from(done * 100 / files.len().max(1)).unwrap_or(100);
        let message = l.tr_args(
            "library-verifying",
            &[("done", &(done + 1).to_string()), ("total", &files.len().to_string())],
        );
        sink.emit(ProgressEvent::progress(message, percent));
        let path = absolute(&root, file);
        let Some(sha256) = file_sha256(&path) else {
            report.unreadable += 1;
            continue;
        };
        let format = check::check(file.kind, &path, file.size);
        let modified = modified_nanos(&path);
        let entry = match loaded.index.files.remove(&file.path) {
            Some(entry) => index::Entry { size: file.size, modified, sha256, format, ..entry },
            None => new_entry(file.size, modified, sha256, format),
        };
        report.checked += 1;
        report.changed += usize::from(entry.sha256 != entry.baseline);
        report.damaged += usize::from(format == FormatCheck::Damaged);
        loaded
            .index
            .files
            .insert(file.path.clone(), index::Entry { verified: now.clone(), ..entry });
    }
    index::save(&root, &mut loaded.index)?;
    Ok(report)
}

/// The backups a clean-up would remove: per camera (model, else firmware build
/// and region) all but the newest `keep`. Files with a note or tags are kept.
pub fn cleanup(listing: &Listing, keep: usize) -> Vec<String> {
    let mut groups: BTreeMap<String, Vec<&LibraryFile>> = BTreeMap::new();
    for file in listing.files.iter().filter(|f| f.kind == Kind::Backup) {
        let key = file.meta.model.clone().unwrap_or_else(|| {
            format!(
                "{} {}",
                file.meta.build.as_deref().unwrap_or_default(),
                file.meta.region.as_deref().unwrap_or_default()
            )
        });
        groups.entry(key).or_default().push(file);
    }
    let mut ids = Vec::new();
    for mut group in groups.into_values() {
        group.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.path.cmp(&b.path)));
        ids.extend(
            group
                .into_iter()
                .skip(keep)
                .filter(|f| f.note.is_none() && f.tags.is_empty())
                .map(|f| f.id.clone()),
        );
    }
    ids
}

/// A short value that changes whenever a file is added, removed, renamed or
/// written; cheap enough to ask for every few seconds.
pub fn fingerprint(l: &Localizer) -> Result<String> {
    let root = root(l)?;
    let mut paths = Vec::new();
    if root.is_dir() {
        walk(&root, 0, &mut paths)?;
    }
    let mut hasher = Sha256::new();
    for path in &paths {
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        hasher.update(path.as_os_str().as_encoded_bytes());
        hasher.update(size.to_le_bytes());
        hasher.update(modified_nanos(path).to_le_bytes());
        hasher.update([u8::from(is_protected(path))]);
    }
    Ok(hex(&hasher.finalize()[..8]))
}

/// Show the file `query` names in the system's file manager.
pub fn reveal(l: &Localizer, query: &str) -> Result<()> {
    let root = root(l)?;
    let (file, _) = path_of(l, query)?;
    let path = checked_path(l, &root, &file)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer wants the quotes around the path only; no Windows path holds a quote.
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    std::process::Command::new("open").arg("-R").arg(&path).spawn()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(&root)).spawn()?;
    Ok(())
}

fn file_sha256(path: &Path) -> Option<String> {
    file_digest(path).map(|digest| hex(&digest))
}

fn file_digest(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            return Some(hasher.finalize().to_vec());
        }
        hasher.update(&buf[..n]);
    }
}

#[cfg(test)]
mod tests {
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
