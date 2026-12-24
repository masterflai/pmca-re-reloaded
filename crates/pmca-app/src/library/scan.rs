//! Listing the library: walking the folder, syncing the index, relating files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use pmca_i18n::Localizer;
use sha2::{Digest, Sha256};

use crate::{ProgressEvent, ProgressSink, Result};

use super::*;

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
    adopt_app_backups(&root);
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

/// The last listing, with the root and the state it was read in. Reading a
/// listing opens every file to tell its kind, which in a large library takes
/// a second or more; every action on a file lists the library first, so it is
/// kept while nothing changed. See [`state_key`].
static LAST: std::sync::Mutex<Option<(PathBuf, [u8; 32], Listing)>> = std::sync::Mutex::new(None);

/// What a listing depends on: every file's path, size, time and protection,
/// and the index (notes, tags, hashes). Cheap: metadata only.
fn state_key(root: &Path, paths: &[PathBuf]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for path in paths {
        hasher.update(path.as_os_str().as_encoded_bytes());
        hasher.update(std::fs::metadata(path).map_or(0, |m| m.len()).to_le_bytes());
        hasher.update(modified_nanos(path).to_le_bytes());
        hasher.update([u8::from(is_protected(path))]);
    }
    let index = root.join(index::FILE);
    hasher.update(std::fs::metadata(&index).map_or(0, |m| m.len()).to_le_bytes());
    hasher.update(modified_nanos(&index).to_le_bytes());
    hasher.finalize().into()
}

/// List `root` and bring its index up to date: files that are new or whose
/// size or time changed are read whole, an entry whose file was renamed
/// outside the library follows it by content, and entries of files that are
/// gone are dropped.
fn sync(root: &Path, mut progress: Option<Hashing<'_>>) -> Result<Listing> {
    let mut paths = Vec::new();
    let truncated = if root.is_dir() { walk(root, 0, &mut paths)? } else { false };
    let key = state_key(root, &paths);
    if let Ok(last) = LAST.lock()
        && let Some((seen_root, seen_key, listing)) = last.as_ref()
        && seen_root == root
        && *seen_key == key
    {
        return Ok(Listing { index_reset: false, ..listing.clone() });
    }
    let listing = read_listing(root, &paths, truncated, progress.as_mut())?;
    // Our own index write changed its time; the key is taken afterwards. A
    // file is new to one listing only; read again, it is unchanged.
    if let Ok(mut last) = LAST.lock() {
        let mut kept = listing.clone();
        for file in &mut kept.files {
            if file.integrity == Some(Integrity::New) {
                file.integrity = Some(Integrity::Unchanged);
            }
        }
        *last = Some((root.to_path_buf(), state_key(root, &paths), kept));
    }
    Ok(listing)
}

fn read_listing(
    root: &Path,
    paths: &[PathBuf],
    truncated: bool,
    mut progress: Option<&mut Hashing<'_>>,
) -> Result<Listing> {
    let mut detected = detect_cache::load(root);
    let mut files: Vec<LibraryFile> =
        paths.iter().filter_map(|path| describe(root, path, &mut detected).ok()).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if !truncated {
        detected.keep_only(files.iter().map(|f| f.path.as_str()));
    }
    detect_cache::save(root, &detected);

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
    dirty |= memory_titles::take_over(root, &files, &mut loaded.index);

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

pub(super) fn new_entry(
    size: u64,
    modified: u64,
    sha256: String,
    format: FormatCheck,
) -> index::Entry {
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
        memory_titles: BTreeMap::new(),
        memory_titles_from: None,
        titles_checked: false,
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
    file.memory_titles = entry.memory_titles.clone();
    file.memory_titles_from = entry.memory_titles_from.clone();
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
pub(super) fn version_key(version: &str) -> Vec<u32> {
    version.split(['.', ' ']).map(|part| part.trim().parse().unwrap_or(0)).collect()
}

/// Links between the files of one listing: identical content, the newest
/// official firmware per model, and the changelog for a model.
pub(super) fn relate(files: &mut [LibraryFile]) {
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

pub(super) fn modified_nanos(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
}

/// Whether the file is write-protected on disk.
pub(super) fn is_protected(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly())
}

/// Write-protect a file, or lift the protection.
pub(super) fn set_protected(path: &Path, on: bool) -> std::io::Result<()> {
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
pub(super) fn protected_kind(kind: Kind) -> bool {
    matches!(kind, Kind::Firmware | Kind::Updater | Kind::Backup)
}

/// Collect regular files below `dir`; symbolic links are never followed.
pub(super) fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<bool> {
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

pub(super) fn relative(root: &Path, path: &Path) -> Option<String> {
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
