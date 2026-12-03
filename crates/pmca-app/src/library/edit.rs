//! Changing library files: delete, rename, notes, tags, protection, verify and cleanup.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use pmca_i18n::Localizer;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{Error, ProgressEvent, ProgressSink, Result};

use super::*;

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
pub(super) fn valid_name(name: &str) -> bool {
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

pub(super) fn file_sha256(path: &Path) -> Option<String> {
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
