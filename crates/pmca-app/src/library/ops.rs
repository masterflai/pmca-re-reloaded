//! Finding, importing, saving, keeping and exporting library files.

use std::path::{Path, PathBuf};

use pmca_i18n::Localizer;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{Error, Result};

use super::*;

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

pub(super) fn lookup_error(l: &Localizer, query: &str, lookup: Lookup) -> Error {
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
pub(super) fn unused(dir: &Path, name: &str) -> PathBuf {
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
pub(super) fn sidecar_state(source: &Path, name: &str, sha256: &str) -> Sidecar {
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
pub(super) fn write_sidecar(target: &Path, sha256: &str) -> Result<()> {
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
    saved_from(path, from_camera.then_some(ORIGIN_CAMERA))
}

/// [`saved`], with the origin named: [`ORIGIN_CAMERA`], [`ORIGIN_CARD`] or none.
pub fn saved_from(path: &Path, origin: Option<&str>) -> Result<()> {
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
        entry.origin = origin.map(str::to_string);
        record(&root, vec![(rel, entry)]);
    }
    Ok(())
}

/// [`LibraryFile::origin`] of a file PMCA read straight from the camera.
pub const ORIGIN_CAMERA: &str = "camera";

/// [`LibraryFile::origin`] of a file PMCA copied off a camera's memory card.
pub const ORIGIN_CARD: &str = "card";

/// Keep an image just read from the camera in the library's backup folder as
/// `<prefix>_<model>_<stamp>.bin`, marked as read from the camera.
///
/// `None` when the library folder cannot be written; the caller then keeps
/// the image where it did before.
pub(crate) fn keep_from_camera(prefix: &str, model: &str, image: &[u8]) -> Option<PathBuf> {
    keep_in(&location()?, prefix, model, &stamp(), image)
}

pub(super) fn keep_in(
    root: &Path,
    prefix: &str,
    model: &str,
    stamp: &str,
    image: &[u8],
) -> Option<PathBuf> {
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
pub(super) fn adopt_safety_copies(root: &Path) {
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

/// Move the app backups older versions kept in `app-backups` into the
/// library's app folder, once, each camera's folder as it was. A file whose
/// `.sha256` confirms it is marked as read from the camera; the checksum file
/// itself is dropped, because the library's index holds the checksum now.
pub(super) fn adopt_app_backups(root: &Path) {
    let Some(old) = crate::app_backup::default_dir() else { return };
    // A user who chose this very folder keeps backing up into it.
    if crate::app_backup::chosen_dir().as_deref() == Some(old.as_path()) {
        return;
    }
    let Ok(cameras) = std::fs::read_dir(&old) else { return };
    let apps = root.join(Tab::Apps.id());
    for camera in cameras.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()) {
        let Some(folder) = camera.file_name() else { continue };
        let target = apps.join(folder);
        let Ok(files) = std::fs::read_dir(&camera) else { continue };
        for path in files.filter_map(|e| e.ok().map(|e| e.path())) {
            let is_apk = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("apk"));
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            if !is_apk || std::fs::create_dir_all(&target).is_err() {
                continue;
            }
            let sidecar = camera.join(format!("{name}.sha256"));
            let confirmed = std::fs::read_to_string(&sidecar).ok().is_some_and(|text| {
                let wanted = text.split_whitespace().next().unwrap_or_default().to_lowercase();
                file_sha256(&path).is_some_and(|actual| actual == wanted)
            });
            let dest = unused(&target, &name);
            let moved = std::fs::rename(&path, &dest).is_ok()
                || (std::fs::copy(&path, &dest).is_ok() && std::fs::remove_file(&path).is_ok());
            if moved {
                let _ = std::fs::remove_file(&sidecar);
                let _ = saved(&dest, confirmed);
            }
        }
        let _ = std::fs::remove_dir(&camera);
    }
    let _ = std::fs::remove_dir(&old);
}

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
