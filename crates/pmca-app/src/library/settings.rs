//! Where the library lives, its settings, and moving it to another folder.

use std::path::{Path, PathBuf};

use pmca_i18n::Localizer;
use serde::Serialize;

use crate::{Error, ProgressEvent, ProgressSink, Result};

use super::*;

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

pub(super) fn carry(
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

pub(super) fn root(l: &Localizer) -> Result<PathBuf> {
    location().ok_or_else(|| Error::Operation(l.tr("library-no-folder")))
}
