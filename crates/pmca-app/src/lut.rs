//! LUT files on a camera's memory card, or in a folder of the user's choice.
//!
//! Sony's cameras import user LUTs from the card, through their own menu
//! (Manage User LUTs › Import, with the card chosen there), and from one fixed
//! folder whose place depends on the card (Sony Help Guides):
//!
//! - SD cards: `PRIVATE/SONY/PRO/LUT`
//! - CFexpress Type A cards: `SONY/PRO/LUT`
//!
//! No camera exports its sixteen user LUTs. What a card does carry besides
//! the import folder are the LUTs a camera writes next to recordings made with
//! "Embed LUT File" on: `PRIVATE/M4ROOT/GENERAL/LUT` (`XDROOT` on the larger
//! cinema bodies). Both folders are listed; writing goes to the import folder.
//!
//! The card is reached as a drive: a camera connected as mass storage, or a
//! card reader. Nothing here talks to the camera itself.

use std::path::{Path, PathBuf};

use pmca_i18n::Localizer;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Error, ProgressEvent, ProgressKind, ProgressSink, Result};

/// Where on a card a LUT lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum LutFolder {
    /// The folder the camera imports from.
    Import,
    /// Written by the camera next to recordings ("Embed LUT File").
    Embedded,
    /// Directly in a folder the user chose, which is not a card.
    Plain,
}

/// How a card lays out its folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum CardLayout {
    /// SD, SDHC, SDXC: everything under `PRIVATE`.
    Sd,
    /// CFexpress Type A: the LUT folder `SONY` sits at the top.
    Cfexpress,
}

/// The import folder for each layout, from the card's top.
const IMPORT_SD: [&str; 4] = ["PRIVATE", "SONY", "PRO", "LUT"];
const IMPORT_CFEXPRESS: [&str; 3] = ["SONY", "PRO", "LUT"];

/// The folders a camera writes embedded LUTs to.
const EMBEDDED: [[&str; 4]; 2] =
    [["PRIVATE", "M4ROOT", "GENERAL", "LUT"], ["PRIVATE", "XDROOT", "GENERAL", "LUT"]];

/// Files larger than this are not LUTs a camera reads; they are not opened.
const MAX_LUT_BYTES: u64 = 16 * 1024 * 1024;

/// One LUT found on a card or in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CardLut {
    /// The file name, which with [`CardLut::folder`] names the file.
    pub name: String,
    /// Where on the card it lies.
    pub folder: LutFolder,
    /// Size in bytes.
    #[cfg_attr(test, ts(type = "number"))]
    pub size: u64,
    /// The `TITLE` line.
    pub title: Option<String>,
    /// `3D 33` or `1D 1024`.
    pub lut: String,
    /// The camera profile it expects, where its title or name says.
    pub input: Option<String>,
    /// What keeps a Sony body from importing it; empty when nothing does.
    pub issues: Vec<String>,
    /// SHA-256 of the content, to tell copies apart.
    pub sha256: String,
}

/// The LUTs of one card or folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LutListing {
    /// The card's top folder, or the folder chosen.
    pub root: String,
    /// The card's layout, when its folders tell; `None` for a plain folder or
    /// a card whose layout is unclear.
    pub layout: Option<CardLayout>,
    /// Whether `root` looks like a camera card at all.
    pub card: bool,
    /// The LUTs, import folder first.
    pub files: Vec<CardLut>,
}

/// A LUT picked from a listing: the folder it lies in and its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LutRef {
    /// The folder it lies in.
    pub folder: LutFolder,
    /// The file name.
    pub name: String,
}

/// What happened to one file that was copied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LutCopy {
    /// The file as it is named where it went.
    pub name: String,
    /// The source's own name, when the copy on the card got another one the
    /// camera lists (plain ASCII).
    pub renamed_from: Option<String>,
    /// Where it went.
    pub path: String,
    /// An identical file was already there; nothing was written.
    pub unchanged: bool,
    /// The grid of the source, when the copy on the card was interpolated to
    /// one the camera takes (33 points).
    pub resampled_from: Option<u32>,
    /// Not written: it holds no complete 3D table, which the camera refuses
    /// and nothing here can mend.
    pub skipped: bool,
    /// What keeps a Sony body from importing it.
    pub issues: Vec<String>,
}

/// The layout a card's folders show: an `SD` card keeps everything under
/// `PRIVATE`, a CFexpress Type A card has `SONY` at its top. `None` when the
/// folders say neither or both.
pub fn layout(root: &Path) -> Option<CardLayout> {
    let private = child(root, "PRIVATE").is_some();
    let sony = child(root, "SONY").is_some();
    match (private, sony) {
        (true, false) => Some(CardLayout::Sd),
        (false, true) => Some(CardLayout::Cfexpress),
        _ => None,
    }
}

/// The import folder of a card with `layout`, below `root`.
pub fn import_dir(root: &Path, layout: CardLayout) -> PathBuf {
    let parts: &[&str] = match layout {
        CardLayout::Sd => &IMPORT_SD,
        CardLayout::Cfexpress => &IMPORT_CFEXPRESS,
    };
    parts.iter().fold(root.to_path_buf(), |path, part| path.join(part))
}

/// Every LUT on the card or in the folder at `root`.
pub fn list(root: &Path) -> Result<LutListing> {
    if !root.is_dir() {
        return Err(Error::Io(std::io::ErrorKind::NotFound.into()));
    }
    let layout = layout(root);
    let mut files = Vec::new();
    let mut card = false;
    for (folder, dir) in folders(root) {
        if let Some(dir) = dir {
            card = true;
            files.extend(luts_in(&dir, folder));
        }
    }
    if !card {
        files.extend(luts_in(root, LutFolder::Plain));
    }
    mark_duplicates(&mut files);
    Ok(LutListing {
        root: root.display().to_string(),
        layout,
        card: card || layout.is_some(),
        files,
    })
}

/// The LUT folders of `root` that exist, each with what it is.
fn folders(root: &Path) -> Vec<(LutFolder, Option<PathBuf>)> {
    let mut found = vec![
        (LutFolder::Import, descend(root, &IMPORT_SD)),
        (LutFolder::Import, descend(root, &IMPORT_CFEXPRESS)),
    ];
    found.extend(EMBEDDED.iter().map(|parts| (LutFolder::Embedded, descend(root, parts))));
    found
}

/// The folder `ref` points into, below `root`.
fn folder_of(root: &Path, folder: LutFolder) -> Vec<PathBuf> {
    match folder {
        LutFolder::Plain => vec![root.to_path_buf()],
        _ => {
            folders(root).into_iter().filter(|(f, _)| *f == folder).filter_map(|(_, d)| d).collect()
        }
    }
}

/// The file a pick names, if it is there; never outside the LUT folders.
fn resolve(root: &Path, pick: &LutRef) -> Option<PathBuf> {
    if pick.name.contains(['/', '\\']) || pick.name == ".." || pick.name.is_empty() {
        return None;
    }
    folder_of(root, pick.folder).into_iter().map(|dir| dir.join(&pick.name)).find(|p| p.is_file())
}

fn luts_in(dir: &Path, folder: LutFolder) -> Vec<CardLut> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .collect();
    let unlisted = unlisted(&paths);
    let mut found: Vec<CardLut> = paths
        .iter()
        .filter_map(|path| {
            let mut lut = describe(path, folder)?;
            if folder == LutFolder::Import && unlisted.contains(path) {
                lut.issues.push(NOT_LISTED.to_string());
            }
            Some(lut)
        })
        .collect();
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    found
}

/// The issue id of a LUT whose content another one of its folder has too.
pub const DUPLICATE: &str = "duplicate";

/// Mark LUTs of the import folder (or a plain folder) that hold the same
/// table as another one there: each takes one of the camera's 64 places.
fn mark_duplicates(files: &mut [CardLut]) {
    let counted = |f: &CardLut| f.folder != LutFolder::Embedded;
    let shared: Vec<String> = files
        .iter()
        .filter(|f| counted(f))
        .map(|f| f.sha256.clone())
        .filter(|sha| files.iter().filter(|f| counted(f) && &f.sha256 == sha).count() > 1)
        .collect();
    for file in files.iter_mut().filter(|f| counted(f) && shared.contains(&f.sha256)) {
        file.issues.push(DUPLICATE.to_string());
    }
}

/// How many `.cube` files of the import folder a camera lists: an ILCE-7CR
/// reads the first 64 in the folder's own order and shows them sorted by
/// name; the rest it leaves out without a word.
pub const CAMERA_LISTS: usize = 64;

/// The issue id of an import-folder LUT beyond [`CAMERA_LISTS`].
pub const NOT_LISTED: &str = "not-listed";

/// The `.cube` files among `paths` (in the folder's own order, as the file
/// system hands them out) that come after the first [`CAMERA_LISTS`].
fn unlisted(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cube")))
        .skip(CAMERA_LISTS)
        .cloned()
        .collect()
}

/// The `.cube` files of `dir` a camera leaves out, by [`unlisted`].
fn unlisted_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .collect();
    unlisted(&paths)
}

fn describe(path: &Path, folder: LutFolder) -> Option<CardLut> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > MAX_LUT_BYTES {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    if !pmca_core::cube::looks_like_cube(&data) {
        return None;
    }
    let cube = pmca_core::cube::parse(&data).ok()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    let issues = pmca_core::cube::sony_issues(&cube, &name);
    Some(CardLut {
        input: cube.input(&name).map(str::to_string),
        lut: cube.shape(),
        title: cube.title,
        issues: issues.iter().map(|i| i.id().to_string()).collect(),
        sha256: hex(&Sha256::digest(&data)),
        name,
        folder,
        size,
    })
}

/// One file [`write`] is about to copy.
struct Planned {
    name: String,
    renamed_from: Option<String>,
    resampled_from: Option<u32>,
    skipped: bool,
    data: Vec<u8>,
    issues: Vec<pmca_core::cube::SonyIssue>,
    destination: PathBuf,
}

/// A camera-ready form of the LUT `original` (its bytes `data`): the name
/// and the bytes, interpolated to 33 points when its grid is another, and
/// the grid it had when it was interpolated. `None` when there is no
/// complete 3D table to work with.
fn camera_ready(original: &str, data: &[u8]) -> Option<(String, Vec<u8>, Option<u32>)> {
    let cube = pmca_core::cube::parse(data).ok()?;
    if cube.dimensions != 3 || !cube.complete {
        return None;
    }
    let to_size = pmca_core::cube::sony_grid(cube.size);
    if to_size == cube.size {
        return Some((pmca_core::cube::sony_name(original), data.to_vec(), None));
    }
    let table = pmca_core::cube::table(data)?;
    let stem = Path::new(original).file_stem().map(|s| s.to_string_lossy().into_owned());
    let name = pmca_core::cube::sony_name(&format!(
        "{}_{to_size}.cube",
        stem.unwrap_or_else(|| "LUT".into())
    ));
    let note = format!(
        "Resampled from {} to {to_size} points from {}",
        table.size,
        pmca_core::cube::sony_name(original)
    );
    let mut comments = cube.comments.clone();
    comments.push(note);
    let text = pmca_core::cube::write(
        cube.title.as_deref(),
        (cube.domain_min.as_deref(), cube.domain_max.as_deref()),
        &comments,
        &table.resampled(to_size),
    );
    Some((name, text.into_bytes(), Some(table.size)))
}

/// Put `data` into the library's LUT folder as `name`, unless a file of that
/// name and content is there already.
fn keep_in_library(l: &Localizer, name: &str, data: &[u8]) -> Result<()> {
    let dir = crate::library::save_target(l, crate::library::Tab::Luts, name)?
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    std::fs::create_dir_all(&dir)?;
    let existing = dir.join(name);
    if existing.is_file() && std::fs::read(&existing)? == data {
        return Ok(());
    }
    write_verified(&free_name(&dir, name), data)?;
    Ok(())
}

/// Copy `sources` into the import folder of the card at `root`, or straight
/// into `root` when `layout` is `None` (a plain folder).
///
/// Each file must be a LUT. On a card every file goes in a form the camera
/// imports: a grid other than 17 or 33 is interpolated to 33 points (and,
/// with `keep_copy`, that form is kept in the library too), a name the camera
/// would not list gets one it does; a file without a complete 3D table is
/// skipped. The source stays as it is. A file of the same name and content is
/// left as it is; one with other content is replaced only with `overwrite`.
/// Every copy is written under a temporary name, renamed and read back.
pub fn write(
    l: &Localizer,
    sources: &[PathBuf],
    root: &Path,
    layout: Option<CardLayout>,
    overwrite: bool,
    keep_copy: bool,
    sink: &mut dyn ProgressSink,
) -> Result<Vec<LutCopy>> {
    if !root.is_dir() {
        return Err(Error::Operation(l.tr_arg(
            "card-no-folder",
            "path",
            &root.display().to_string(),
        )));
    }
    let target = match layout {
        Some(layout) => import_dir(root, layout),
        None => root.to_path_buf(),
    };
    let mut planned: Vec<Planned> = Vec::with_capacity(sources.len());
    for source in sources {
        let data = std::fs::read(source)?;
        let original =
            source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let cube = pmca_core::cube::parse(&data)
            .map_err(|_| Error::Operation(l.tr_arg("lut-not-lut", "name", &original)))?;
        // On a card: the form the camera imports, or nothing at all.
        let (wanted, data, resampled_from, skipped) = match layout {
            None => (original.clone(), data, None, false),
            Some(_) => match camera_ready(&original, &data) {
                Some((name, bytes, from)) => (name, bytes, from, false),
                None => (pmca_core::cube::sony_name(&original), data, None, true),
            },
        };
        let mut name = wanted.clone();
        // Two sources that end up with one name on the card keep apart.
        let mut n = 2;
        while planned.iter().any(|p| !p.skipped && p.name.eq_ignore_ascii_case(&name)) {
            let (stem, ext) = wanted.rsplit_once('.').unwrap_or((&wanted, "cube"));
            name = format!("{stem}_{n}.{ext}");
            n += 1;
        }
        let renamed_from = (name != original).then_some(original);
        let issues = match pmca_core::cube::parse(&data) {
            Ok(written) => pmca_core::cube::sony_issues(&written, &name),
            Err(_) => pmca_core::cube::sony_issues(&cube, &name),
        };
        let destination = target.join(&name);
        if !skipped && destination.is_file() && !overwrite && std::fs::read(&destination)? != data {
            return Err(Error::Operation(l.tr_arg("lut-file-exists", "name", &name)));
        }
        planned.push(Planned {
            name,
            renamed_from,
            resampled_from,
            skipped,
            data,
            issues,
            destination,
        });
    }
    std::fs::create_dir_all(&target)?;
    let total = planned.len().to_string();
    let mut copies = Vec::with_capacity(planned.len());
    for (i, plan) in planned.into_iter().enumerate() {
        let Planned { name, renamed_from, resampled_from, skipped, data, issues, destination } =
            plan;
        let issues: Vec<String> = issues.iter().map(|i| i.id().to_string()).collect();
        if skipped {
            copies.push(LutCopy {
                path: String::new(),
                name,
                renamed_from,
                unchanged: false,
                resampled_from: None,
                skipped: true,
                issues,
            });
            continue;
        }
        sink.emit(ProgressEvent::step(
            ProgressKind::Progress,
            l.tr_args(
                "lut-writing",
                &[("name", &name), ("current", &(i + 1).to_string()), ("total", &total)],
            ),
        ));
        let unchanged = destination.is_file() && std::fs::read(&destination)? == data;
        if !unchanged {
            write_verified(&destination, &data).map_err(|e| {
                Error::Operation(
                    l.tr_args("lut-write-failed", &[("name", &name), ("detail", &e.to_string())]),
                )
            })?;
        }
        if keep_copy && resampled_from.is_some() {
            keep_in_library(l, &name, &data)?;
        }
        copies.push(LutCopy {
            path: destination.display().to_string(),
            name,
            renamed_from,
            unchanged,
            resampled_from,
            skipped: false,
            issues,
        });
    }
    if layout.is_some() {
        let unlisted: Vec<String> = unlisted_in(&target)
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
            .collect();
        for copy in &mut copies {
            if unlisted.contains(&copy.name.to_lowercase()) {
                copy.issues.push(NOT_LISTED.to_string());
            }
        }
    }
    Ok(copies)
}

/// Copy the picked LUTs off the card or folder at `root`: into the library's
/// LUT folder, marked as read from a card, or into `target`.
///
/// A file whose exact content is already where it would go is not copied
/// again; one whose name is taken gets a free name.
pub fn backup(
    l: &Localizer,
    root: &Path,
    picks: &[LutRef],
    target: Option<&Path>,
) -> Result<Vec<LutCopy>> {
    let mut copies = Vec::with_capacity(picks.len());
    for pick in picks {
        let source = resolve(root, pick)
            .ok_or_else(|| Error::Operation(l.tr_arg("lut-not-found", "name", &pick.name)))?;
        let data = std::fs::read(&source)?;
        let dir = match target {
            Some(dir) => dir.to_path_buf(),
            None => crate::library::save_target(l, crate::library::Tab::Luts, &pick.name)?
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default(),
        };
        std::fs::create_dir_all(&dir)?;
        let existing = dir.join(&pick.name);
        let (destination, unchanged) = if existing.is_file() && std::fs::read(&existing)? == data {
            (existing, true)
        } else {
            (free_name(&dir, &pick.name), false)
        };
        if !unchanged {
            write_verified(&destination, &data)?;
            if target.is_none() {
                crate::library::saved_from(&destination, Some(crate::library::ORIGIN_CARD))?;
            }
        }
        let name =
            destination.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let issues = pmca_core::cube::parse(&data)
            .map(|cube| pmca_core::cube::sony_issues(&cube, &name))
            .unwrap_or_default();
        copies.push(LutCopy {
            path: destination.display().to_string(),
            name,
            renamed_from: None,
            unchanged,
            resampled_from: None,
            skipped: false,
            issues: issues.iter().map(|i| i.id().to_string()).collect(),
        });
    }
    Ok(copies)
}

/// What [`prepare`] made of a LUT.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PreparedLut {
    /// The new file's name.
    pub name: String,
    /// Where it went.
    pub path: String,
    /// The grid before and after, equal when only the name changed.
    pub from_size: u32,
    /// The grid it has now.
    pub to_size: u32,
}

/// A copy of the LUT at `source` that a Sony body imports: a grid other than
/// 17 or 33 interpolated to 33 points, a name the camera lists. It goes into
/// the library's LUT folder, or into `target`; the source stays as it is.
pub fn prepare(l: &Localizer, source: &Path, target: Option<&Path>) -> Result<PreparedLut> {
    let original = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let data = std::fs::read(source)?;
    let cube = pmca_core::cube::parse(&data)
        .map_err(|_| Error::Operation(l.tr_arg("lut-not-lut", "name", &original)))?;
    let (name, out, resampled_from) = camera_ready(&original, &data)
        .ok_or_else(|| Error::Operation(l.tr_arg("lut-cannot-prepare", "name", &original)))?;
    if resampled_from.is_none() && name == original {
        return Err(Error::Operation(l.tr_arg("lut-nothing-to-prepare", "name", &original)));
    }
    let to_size = pmca_core::cube::sony_grid(cube.size);
    let dir = match target {
        Some(dir) => dir.to_path_buf(),
        None => crate::library::save_target(l, crate::library::Tab::Luts, &name)?
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default(),
    };
    std::fs::create_dir_all(&dir)?;
    let destination = free_name(&dir, &name);
    write_verified(&destination, &out)?;
    Ok(PreparedLut {
        name: destination.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name),
        path: destination.display().to_string(),
        from_size: cube.size,
        to_size,
    })
}

/// What [`reorder`] left on the card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LutOrder {
    /// The files of the import folder in the order the folder now hands them out.
    pub order: Vec<String>,
    /// That order is the one asked for. A file system that sorts by itself
    /// (NTFS, for a folder on the computer) does not keep it.
    pub kept: bool,
}

/// The folder files wait in while [`reorder`] rebuilds the import folder.
const ORDER_TEMP: &str = "LUT.pmca-order";

/// Rebuild the import folder of the card at `root` so that `first` (file
/// names, those not there are skipped) come first, the rest after them in
/// their present order. The camera reads the first [`CAMERA_LISTS`] files in
/// the folder's own order, and a file system appends to a new folder in the
/// order files arrive: every file moves to a folder beside it, the import
/// folder is made anew, and the files move back in the order wanted. Nothing
/// is copied; a run cut short is finished by the next one.
pub fn reorder(l: &Localizer, root: &Path, first: &[String]) -> Result<LutOrder> {
    let import = [IMPORT_SD.as_slice(), IMPORT_CFEXPRESS.as_slice()]
        .iter()
        .find_map(|parts| descend(root, parts))
        .ok_or_else(|| Error::Operation(l.tr("lut-no-import-folder")))?;
    let parent = import.parent().map(Path::to_path_buf).unwrap_or_default();
    let temp = parent.join(ORDER_TEMP);
    // A run cut short left files beside the folder: they go back first.
    if temp.is_dir() {
        for entry in std::fs::read_dir(&temp)?.filter_map(|e| e.ok()) {
            std::fs::rename(entry.path(), import.join(entry.file_name()))?;
        }
        std::fs::remove_dir(&temp)?;
    }
    let mut present = Vec::new();
    for entry in std::fs::read_dir(&import)?.filter_map(|e| e.ok()) {
        if !entry.file_type()?.is_file() {
            return Err(Error::Operation(l.tr("lut-order-subfolder")));
        }
        present.push(entry.file_name().to_string_lossy().into_owned());
    }
    let mut wanted: Vec<String> = Vec::with_capacity(present.len());
    for name in first {
        if let Some(found) = present.iter().find(|p| p.eq_ignore_ascii_case(name))
            && !wanted.contains(found)
        {
            wanted.push(found.clone());
        }
    }
    wanted.extend(present.iter().filter(|p| !wanted.contains(p)).cloned().collect::<Vec<_>>());

    std::fs::create_dir(&temp)?;
    for name in &present {
        std::fs::rename(import.join(name), temp.join(name))?;
    }
    std::fs::remove_dir(&import)?;
    std::fs::create_dir(&import)?;
    for name in &wanted {
        std::fs::rename(temp.join(name), import.join(name))?;
    }
    std::fs::remove_dir(&temp)?;

    let order: Vec<String> = std::fs::read_dir(&import)?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    Ok(LutOrder { kept: order == wanted, order })
}

/// The test picture of [`pmca_core::cube::test_scene`] before and after the
/// LUT at `path`, as 8-bit RGB, `width × height` each. `input` names the
/// encoding the LUT expects (`S-Log3`, `S-Log2`, `HLG`; anything else sRGB).
pub fn preview(
    l: &Localizer,
    path: &Path,
    input: Option<&str>,
    width: usize,
    height: usize,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let table = pmca_core::cube::table(&std::fs::read(path)?)
        .ok_or_else(|| Error::Operation(l.tr_arg("lut-cannot-prepare", "name", &name)))?;
    let encoding = pmca_core::cube::Encoding::from_input(input);
    Ok(pmca_core::cube::preview(&table, encoding, width, height))
}

/// Delete the picked LUTs from the card or folder at `root`.
pub fn delete(l: &Localizer, root: &Path, picks: &[LutRef]) -> Result<usize> {
    let mut paths = Vec::with_capacity(picks.len());
    for pick in picks {
        paths.push(
            resolve(root, pick)
                .ok_or_else(|| Error::Operation(l.tr_arg("lut-not-found", "name", &pick.name)))?,
        );
    }
    for path in &paths {
        std::fs::remove_file(path)?;
    }
    Ok(paths.len())
}

/// Write via a temporary name, then read back: a card pulled half way leaves
/// no partial LUT under the real name.
pub(crate) fn write_verified(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    {
        let mut file = std::fs::File::create(&part)?;
        file.write_all(data)?;
        file.sync_all()?;
    }
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    std::fs::rename(&part, path)?;
    if std::fs::read(path)? != data {
        return Err(std::io::Error::other("read-back differs"));
    }
    Ok(())
}

/// `dir/name`, or `dir/stem (2).ext` and so on when that is taken.
pub(crate) fn free_name(dir: &Path, name: &str) -> PathBuf {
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

/// `parts` below `root`, each found whatever its case: a card written on one
/// system and read on another may spell `PRIVATE` either way.
pub(crate) fn descend(root: &Path, parts: &[&str]) -> Option<PathBuf> {
    parts.iter().try_fold(root.to_path_buf(), |dir, part| child(&dir, part))
}

pub(crate) fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .find(|e| {
            e.file_type().is_ok_and(|t| t.is_dir())
                && e.file_name().to_string_lossy().eq_ignore_ascii_case(name)
        })
        .map(|e| e.path())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(title: &str) -> Vec<u8> {
        let mut text = format!("TITLE \"{title}\"\nLUT_3D_SIZE 17\n");
        for _ in 0..17 * 17 * 17 {
            text.push_str("0 0.5 1\n");
        }
        text.into_bytes()
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pmca-lut-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_card_s_layout_is_read_from_its_folders() {
        let sd = temp("sd");
        std::fs::create_dir_all(sd.join("private").join("M4ROOT")).unwrap();
        assert_eq!(layout(&sd), Some(CardLayout::Sd));
        let cf = temp("cf");
        std::fs::create_dir_all(cf.join("SONY")).unwrap();
        assert_eq!(layout(&cf), Some(CardLayout::Cfexpress));
        let empty = temp("empty");
        assert_eq!(layout(&empty), None);
        for dir in [sd, cf, empty] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn luts_are_written_to_the_import_folder_and_listed_back() {
        let l = Localizer::new("en-US");
        let card = temp("write");
        std::fs::create_dir_all(card.join("PRIVATE")).unwrap();
        let source_dir = temp("source");
        let source = source_dir.join("Look_A.cube");
        std::fs::write(&source, cube("Look A")).unwrap();

        let copies = write(
            &l,
            std::slice::from_ref(&source),
            &card,
            layout(&card),
            false,
            false,
            &mut crate::NullSink,
        )
        .unwrap();
        assert_eq!(copies.len(), 1);
        assert!(!copies[0].unchanged && copies[0].issues.is_empty());
        assert!(card.join("PRIVATE/SONY/PRO/LUT/Look_A.cube").is_file());
        let again = write(
            &l,
            std::slice::from_ref(&source),
            &card,
            layout(&card),
            false,
            false,
            &mut crate::NullSink,
        )
        .unwrap();
        assert!(again[0].unchanged);

        std::fs::write(&source, cube("Other")).unwrap();
        assert!(
            write(
                &l,
                std::slice::from_ref(&source),
                &card,
                layout(&card),
                false,
                false,
                &mut crate::NullSink
            )
            .is_err()
        );
        assert!(
            write(&l, &[source], &card, layout(&card), true, false, &mut crate::NullSink).is_ok()
        );

        let embedded = card.join("PRIVATE/M4ROOT/GENERAL/LUT");
        std::fs::create_dir_all(&embedded).unwrap();
        std::fs::write(embedded.join("C0001.cube"), cube("Rec")).unwrap();
        std::fs::write(embedded.join("notes.txt"), b"not a lut").unwrap();
        let listing = list(&card).unwrap();
        assert!(listing.card);
        let found: Vec<_> = listing.files.iter().map(|f| (f.folder, f.name.as_str())).collect();
        assert_eq!(
            found,
            [(LutFolder::Import, "Look_A.cube"), (LutFolder::Embedded, "C0001.cube")]
        );
        assert_eq!(listing.files[0].title.as_deref(), Some("Other"));

        let pick = LutRef { folder: LutFolder::Embedded, name: "C0001.cube".into() };
        let target = temp("target");
        let saved = backup(&l, &card, std::slice::from_ref(&pick), Some(&target)).unwrap();
        assert!(target.join("C0001.cube").is_file() && !saved[0].unchanged);
        assert!(
            backup(&l, &card, std::slice::from_ref(&pick), Some(&target)).unwrap()[0].unchanged
        );

        assert_eq!(delete(&l, &card, &[pick]).unwrap(), 1);
        assert!(!embedded.join("C0001.cube").exists());
        let escape = LutRef { folder: LutFolder::Import, name: "../x.cube".into() };
        assert!(delete(&l, &card, &[escape]).is_err());
        for dir in [card, source_dir, target] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_name_the_camera_skips_is_changed_on_the_card_only() {
        let l = Localizer::new("en-US");
        let card = temp("rename");
        std::fs::create_dir_all(card.join("PRIVATE")).unwrap();
        let source_dir = temp("rename-source");
        let plain = source_dir.join("My_Lo_k.cube");
        let spaced = source_dir.join("My_LoΩk.cube");
        std::fs::write(&plain, cube("A")).unwrap();
        std::fs::write(&spaced, cube("B")).unwrap();

        let copies = write(
            &l,
            &[plain, spaced.clone()],
            &card,
            layout(&card),
            false,
            false,
            &mut crate::NullSink,
        )
        .unwrap();
        assert_eq!(copies[0].name, "My_Lo_k.cube");
        assert_eq!(copies[0].renamed_from, None);
        assert_eq!(copies[1].name, "My_Lo_k_2.cube");
        assert_eq!(copies[1].renamed_from.as_deref(), Some("My_LoΩk.cube"));
        assert!(copies[1].issues.is_empty());
        assert!(card.join("PRIVATE/SONY/PRO/LUT/My_Lo_k_2.cube").is_file());
        assert!(spaced.is_file());

        let folder = temp("rename-folder");
        let kept = write(&l, &[spaced], &folder, None, false, false, &mut crate::NullSink).unwrap();
        assert_eq!(kept[0].name, "My_LoΩk.cube");
        for dir in [card, source_dir, folder] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn luts_past_the_64th_are_marked_as_not_listed() {
        let l = Localizer::new("en-US");
        let card = temp("limit");
        std::fs::create_dir_all(card.join("PRIVATE")).unwrap();
        let source_dir = temp("limit-source");
        let sources: Vec<PathBuf> = (0..CAMERA_LISTS + 2)
            .map(|i| {
                let path = source_dir.join(format!("L{i:03}.cube"));
                std::fs::write(&path, cube(&format!("L{i}"))).unwrap();
                path
            })
            .collect();
        let copies =
            write(&l, &sources, &card, layout(&card), false, false, &mut crate::NullSink).unwrap();
        let flagged = |issues: &[String]| issues.iter().any(|i| i == NOT_LISTED);
        assert_eq!(copies.iter().filter(|c| flagged(&c.issues)).count(), 2);
        let listing = list(&card).unwrap();
        assert_eq!(listing.files.iter().filter(|f| flagged(&f.issues)).count(), 2);
        assert!(listing.files.iter().all(|f| !f.issues.iter().any(|i| i == DUPLICATE)));
        let import = card.join("PRIVATE/SONY/PRO/LUT");
        std::fs::copy(import.join("L000.cube"), import.join("Copy.cube")).unwrap();
        let listing = list(&card).unwrap();
        let dupes =
            listing.files.iter().filter(|f| f.issues.iter().any(|i| i == DUPLICATE)).count();
        assert_eq!(dupes, 2);

        // Reordering keeps every file and leaves no folder behind.
        let order = reorder(&l, &card, &["L065.cube".into(), "nope.cube".into()]).unwrap();
        assert_eq!(order.order.len(), CAMERA_LISTS + 3);
        assert!(!card.join("PRIVATE/SONY/PRO").join(ORDER_TEMP).exists());
        // A run cut short is finished by the next one.
        let temp = card.join("PRIVATE/SONY/PRO").join(ORDER_TEMP);
        std::fs::create_dir(&temp).unwrap();
        std::fs::rename(import.join("Copy.cube"), temp.join("Copy.cube")).unwrap();
        let again = reorder(&l, &card, &[]).unwrap();
        assert!(again.order.iter().any(|n| n == "Copy.cube"));
        assert!(!temp.exists());
        for dir in [card, source_dir] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_card_gets_the_form_the_camera_imports() {
        let l = Localizer::new("en-US");
        let card = temp("ready");
        std::fs::create_dir_all(card.join("PRIVATE")).unwrap();
        let source_dir = temp("ready-source");
        let wide = source_dir.join("Wide.cube");
        let mut text = String::from("LUT_3D_SIZE 5\n");
        for _ in 0..125 {
            text.push_str("0.25 0.5 0.75\n");
        }
        std::fs::write(&wide, &text).unwrap();
        let flat = source_dir.join("Flat.cube");
        std::fs::write(&flat, "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n").unwrap();

        let copies = write(
            &l,
            &[wide.clone(), flat],
            &card,
            layout(&card),
            false,
            false,
            &mut crate::NullSink,
        )
        .unwrap();
        assert_eq!((copies[0].name.as_str(), copies[0].resampled_from), ("Wide_33.cube", Some(5)));
        assert!(copies[0].issues.is_empty());
        let written = std::fs::read(card.join("PRIVATE/SONY/PRO/LUT/Wide_33.cube")).unwrap();
        assert_eq!(pmca_core::cube::parse(&written).unwrap().size, 33);
        assert!(copies[1].skipped && copies[1].path.is_empty());
        assert!(!card.join("PRIVATE/SONY/PRO/LUT/Flat.cube").exists());
        // A plain folder takes files as they are.
        let folder = temp("ready-folder");
        let kept = write(&l, &[wide], &folder, None, false, false, &mut crate::NullSink).unwrap();
        assert_eq!((kept[0].name.as_str(), kept[0].resampled_from), ("Wide.cube", None));
        for dir in [card, source_dir, folder] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_lut_is_prepared_for_the_camera() {
        let l = Localizer::new("en-US");
        let dir = temp("prepare");
        let mut text = String::from("TITLE \"Wide\"\nLUT_3D_SIZE 5\n");
        for _ in 0..125 {
            text.push_str("0.25 0.5 0.75\n");
        }
        let source = dir.join("Wide Ä.cube");
        std::fs::write(&source, &text).unwrap();
        let out = dir.join("out");
        let done = prepare(&l, &source, Some(&out)).unwrap();
        assert_eq!((done.from_size, done.to_size, done.name.as_str()), (5, 33, "Wide Ae_33.cube"));
        let written = std::fs::read(out.join("Wide Ae_33.cube")).unwrap();
        let cube = pmca_core::cube::parse(&written).unwrap();
        assert!(cube.complete && cube.size == 33);
        assert!(pmca_core::cube::sony_issues(&cube, &done.name).is_empty());

        let fine = dir.join("Fine.cube");
        std::fs::write(&fine, cube_text(17)).unwrap();
        assert!(prepare(&l, &fine, Some(&out)).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn cube_text(size: u32) -> String {
        let mut text = format!("LUT_3D_SIZE {size}\n");
        for _ in 0..size * size * size {
            text.push_str("0 0 0\n");
        }
        text
    }

    #[test]
    fn a_plain_folder_lists_its_own_luts() {
        let dir = temp("plain");
        std::fs::write(dir.join("a.cube"), cube("A")).unwrap();
        let listing = list(&dir).unwrap();
        assert!(!listing.card);
        assert_eq!(listing.files.len(), 1);
        assert_eq!(listing.files[0].folder, LutFolder::Plain);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
