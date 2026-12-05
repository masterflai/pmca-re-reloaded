//! Settings files (`CAMSET*.DAT`) on a camera's memory card, or in a folder of
//! the user's choice.
//!
//! A camera writes them with MENU › Setup › Save/Load Settings. Sony's Help
//! Guides allow up to ten per card and load only files of the same model; a
//! file from another system software version "may fail to load". The folder is
//! not documented. Measured on an ILCE-7CR: `PRIVATE/SONY/SETTING/7CR/CAMSET/
//! CAMSET01.DAT`, one folder per model below `SETTING`. How other models name
//! their folder is not known, so files are only written into a model folder
//! the card already has: the camera creates it the first time it saves.
//!
//! The card is reached as a drive; nothing here talks to the camera itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pmca_i18n::Localizer;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::lut::{child, descend, free_name, hex, write_verified};
use crate::{Error, Result};

/// The folder that holds one folder per model, from the card's top.
const SETTING: [&str; 3] = ["PRIVATE", "SONY", "SETTING"];

/// How many settings files a camera keeps on one card (Sony Help Guides).
pub const CAMERA_KEEPS: u8 = 10;

/// Files larger than this are not settings files; they are not opened.
const MAX_CAMSET_BYTES: u64 = 4 * 1024 * 1024;

/// One settings file found on a card or in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CardCamset {
    /// The model folder below `SETTING` it lies in; `None` in a plain folder.
    pub folder: Option<String>,
    /// The file name.
    pub name: String,
    /// The number in its name (`CAMSET03.DAT` is 3), where it has one.
    pub number: Option<u8>,
    /// Size in bytes.
    #[cfg_attr(test, ts(type = "number"))]
    pub size: u64,
    /// The model that saved it, where the file says.
    pub model: Option<String>,
    /// That camera's system software, `2.00`.
    pub firmware: Option<String>,
    /// `PAL` or `NTSC`.
    pub video_system: Option<String>,
    /// When it was saved, as the camera wrote it.
    pub saved: Option<String>,
    /// SHA-256 of the content, to tell copies apart.
    pub sha256: String,
}

/// The settings files of one card or folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CamsetListing {
    /// The card's top folder, or the folder chosen.
    pub root: String,
    /// Whether `root` is a camera card (it has `PRIVATE/SONY/SETTING`).
    pub card: bool,
    /// The model folders below `SETTING`, those a file can be written to.
    pub folders: Vec<String>,
    /// The settings files, by folder and name.
    pub files: Vec<CardCamset>,
}

/// A settings file picked from a listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CamsetRef {
    /// The model folder it lies in; None in a plain folder.
    pub folder: Option<String>,
    /// The file name.
    pub name: String,
}

/// What happened to one file that was copied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CamsetCopy {
    /// Where it went.
    pub path: String,
    /// An identical file was already there; nothing was written.
    pub unchanged: bool,
}

/// Every settings file on the card or in the folder at `root`.
pub fn list(root: &Path) -> Result<CamsetListing> {
    if !root.is_dir() {
        return Err(Error::Io(std::io::ErrorKind::NotFound.into()));
    }
    let setting = descend(root, &SETTING);
    let mut folders = Vec::new();
    let mut files = Vec::new();
    match &setting {
        Some(setting) => {
            for (name, dir) in subfolders(setting) {
                if let Some(camset) = child(&dir, "CAMSET") {
                    files.extend(camsets_in(&camset, Some(&name)));
                    folders.push(name);
                }
            }
        }
        None => files.extend(camsets_in(root, None)),
    }
    folders.sort();
    files.sort_by(|a, b| {
        (&a.folder, a.name.to_lowercase()).cmp(&(&b.folder, b.name.to_lowercase()))
    });
    Ok(CamsetListing { root: root.display().to_string(), card: setting.is_some(), folders, files })
}

fn subfolders(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect()
}

fn camsets_in(dir: &Path, folder: Option<&str>) -> Vec<CardCamset> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| describe(&e.path(), folder))
        .collect()
}

/// What the settings file at path says about itself; None when it is none.
pub fn describe(path: &Path, folder: Option<&str>) -> Option<CardCamset> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > MAX_CAMSET_BYTES {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    if !data.starts_with(pmca_core::camset::MAGIC) && !pmca_core::camset::is_older_format(&data) {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().into_owned();
    let parsed = pmca_core::camset::parse(&data).ok();
    Some(CardCamset {
        folder: folder.map(str::to_string),
        number: number_of(&name),
        size,
        model: parsed.as_ref().map(|c| c.model.clone()),
        firmware: parsed.as_ref().map(|c| format!("{}.{:02}", c.firmware[0], c.firmware[1])),
        video_system: parsed
            .as_ref()
            .map(|c| if c.video_system == 1 { "PAL" } else { "NTSC" }.to_string()),
        saved: parsed.map(|c| c.saved),
        sha256: hex(&Sha256::digest(&data)),
        name,
    })
}

/// The two digits before `.DAT`: `CAMSET03.DAT` is 3.
fn number_of(name: &str) -> Option<u8> {
    let stem = name.get(..name.len().checked_sub(4)?)?;
    stem.get(stem.len().checked_sub(2)?..)?.parse().ok()
}

/// The file a pick names, if it is there; never outside the settings folders.
fn resolve(root: &Path, pick: &CamsetRef) -> Option<PathBuf> {
    let plain = |s: &str| !s.is_empty() && s != ".." && !s.contains(['/', '\\']);
    if !plain(&pick.name) || pick.folder.as_deref().is_some_and(|f| !plain(f)) {
        return None;
    }
    let dir = match &pick.folder {
        Some(folder) => child(&descend(root, &SETTING)?.join(folder), "CAMSET")?,
        None => root.to_path_buf(),
    };
    Some(dir.join(&pick.name)).filter(|p| p.is_file())
}

/// Copy the picked files off the card or folder at `root`: into the library,
/// marked as read from a card and named after model and date so that the
/// many `CAMSET01.DAT` stay apart, or into `target` under their own names.
pub fn backup(
    l: &Localizer,
    root: &Path,
    picks: &[CamsetRef],
    target: Option<&Path>,
) -> Result<Vec<CamsetCopy>> {
    let mut copies = Vec::with_capacity(picks.len());
    for pick in picks {
        let source = resolve(root, pick)
            .ok_or_else(|| Error::Operation(l.tr_arg("camset-not-found", "name", &pick.name)))?;
        let data = std::fs::read(&source)?;
        let (dir, name) = match target {
            Some(dir) => (dir.to_path_buf(), pick.name.clone()),
            None => {
                let name = library_name(&pick.name, &data);
                let dir = crate::library::save_target(l, crate::library::Tab::Camset, &name)?
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_default();
                (dir, name)
            }
        };
        std::fs::create_dir_all(&dir)?;
        let existing = dir.join(&name);
        let (destination, unchanged) = if existing.is_file() && std::fs::read(&existing)? == data {
            (existing, true)
        } else {
            (free_name(&dir, &name), false)
        };
        if !unchanged {
            write_verified(&destination, &data)?;
            if target.is_none() {
                crate::library::saved_from(&destination, Some(crate::library::ORIGIN_CARD))?;
            }
        }
        copies.push(CamsetCopy { path: destination.display().to_string(), unchanged });
    }
    Ok(copies)
}

/// `ILCE-7CR_CAMSET01_2026-11-10.DAT` for a file the camera called `CAMSET01.DAT`.
fn library_name(name: &str, data: &[u8]) -> String {
    let Ok(camset) = pmca_core::camset::parse(data) else { return name.to_string() };
    let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned());
    let date: String = camset
        .saved
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let parts: Vec<String> = [Some(camset.model), stem, Some(date).filter(|d| !d.is_empty())]
        .into_iter()
        .flatten()
        .collect();
    format!("{}.DAT", parts.join("_"))
}

/// Write the settings file `source` to the card at `root` as `CAMSETnn.DAT`,
/// `nn` being `number` (1 to 10), into the model folder the card has for the
/// file's model; or straight into `root` when it is not a card.
///
/// A file of that name with other content is replaced only with `overwrite`.
pub fn write(
    l: &Localizer,
    source: &Path,
    root: &Path,
    number: u8,
    overwrite: bool,
) -> Result<CamsetCopy> {
    if !(1..=CAMERA_KEEPS).contains(&number) {
        return Err(Error::Operation(l.tr("camset-number-invalid")));
    }
    let data = std::fs::read(source)?;
    let camset = pmca_core::camset::parse(&data).map_err(|_| {
        Error::Operation(l.tr_arg(
            "camset-not-camset",
            "name",
            &source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        ))
    })?;
    let listing = list(root)?;
    let dir = if listing.card {
        let folder = folder_for(&listing, &camset.model).ok_or_else(|| {
            Error::Operation(l.tr_arg("camset-no-folder", "model", &camset.model))
        })?;
        child(&descend(root, &SETTING).unwrap_or_default().join(&folder), "CAMSET")
            .unwrap_or_default()
    } else {
        root.to_path_buf()
    };
    let destination = dir.join(format!("CAMSET{number:02}.DAT"));
    if destination.is_file() {
        let present = std::fs::read(&destination)?;
        if present == data {
            return Ok(CamsetCopy { path: destination.display().to_string(), unchanged: true });
        }
        if !overwrite {
            return Err(Error::Operation(l.tr_arg(
                "camset-file-exists",
                "name",
                &format!("CAMSET{number:02}.DAT"),
            )));
        }
    }
    write_verified(&destination, &data)?;
    Ok(CamsetCopy { path: destination.display().to_string(), unchanged: false })
}

/// Read the connected camera's settings file over USB and keep it in the
/// library, marked as read from the camera, unless the library already holds
/// the same file. The camera has to be in its "PC Remote" USB mode; no card
/// is needed.
pub fn read_from_camera(l: &Localizer) -> Result<CamsetCopy> {
    let not_remote = || Error::Operation(l.tr("camset-camera-not-remote"));
    let (mut camera, info) = match pmca_usb::discovery::open_ptp_camera() {
        Ok(opened) => opened,
        Err(pmca_usb::Error::NoDevice) => return Err(not_remote()),
        Err(e) => return Err(e.into()),
    };
    if !pmca_usb::sony_remote::offers_remote(&info) {
        return Err(not_remote());
    }
    let data = match pmca_usb::sony_remote::read_settings(camera.as_mut()) {
        Ok(data) => data,
        Err(pmca_usb::Error::Unsupported) => {
            return Err(Error::Operation(l.tr_arg(
                "camset-camera-unsupported",
                "model",
                &info.model,
            )));
        }
        Err(e) => return Err(e.into()),
    };
    drop(camera);
    if pmca_core::camset::parse(&data).is_err() {
        return Err(Error::Operation(l.tr_arg("camset-not-camset", "name", &info.model)));
    }
    let name = library_name("CAMSET.DAT", &data);
    let target = crate::library::save_target(l, crate::library::Tab::Camset, &name)?;
    let dir = target.parent().map(Path::to_path_buf).unwrap_or_default();
    let (path, unchanged) = keep_once(&dir, &target, &data)?;
    if !unchanged {
        crate::library::saved(&path, true)?;
    }
    Ok(CamsetCopy { path: path.display().to_string(), unchanged })
}

/// Write `data` to `target` unless a file in `dir` already holds the same
/// settings; returns the file that holds them and whether it was there before.
///
/// The camera stamps the file with the time it prepared it, and the header
/// checksum follows from that, so two reads of unchanged settings differ in
/// those bytes only; they count as the same.
fn keep_once(dir: &Path, target: &Path, data: &[u8]) -> Result<(PathBuf, bool)> {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            let same_size =
                entry.metadata().is_ok_and(|m| m.is_file() && m.len() == data.len() as u64);
            if same_size && std::fs::read(&path).is_ok_and(|present| same_settings(&present, data))
            {
                return Ok((path, true));
            }
        }
    }
    write_verified(target, data)?;
    Ok((target.to_path_buf(), false))
}

/// Whether two settings files hold the same settings, whenever they were saved.
fn same_settings(a: &[u8], b: &[u8]) -> bool {
    match (pmca_core::camset::parse(a), pmca_core::camset::parse(b)) {
        (Ok(mut a), Ok(mut b)) => {
            a.saved.clear();
            b.saved.clear();
            a == b
        }
        _ => a == b,
    }
}

/// The model folder of the card that holds files of `model`; with a single
/// folder and no file telling otherwise, that one when its name ends the model
/// name (`7CR` for `ILCE-7CR`).
pub fn folder_for(listing: &CamsetListing, model: &str) -> Option<String> {
    let by_file = listing
        .files
        .iter()
        .find(|f| f.model.as_deref() == Some(model))
        .and_then(|f| f.folder.clone());
    by_file.or_else(|| {
        listing
            .folders
            .iter()
            .find(|folder| model.to_ascii_uppercase().ends_with(&folder.to_ascii_uppercase()))
            .cloned()
    })
}

/// The number under which the card or folder already holds a file with the
/// same content as `source`, in the place a file of its model goes to.
pub fn same_on_card(listing: &CamsetListing, source: &Path) -> Option<u8> {
    let seen = describe(source, None)?;
    let folder = if listing.card { folder_for(listing, seen.model.as_deref()?) } else { None };
    listing
        .files
        .iter()
        .find(|f| f.folder == folder && f.sha256 == seen.sha256)
        .and_then(|f| f.number)
}

/// The numbers 1 to 10 that hold no file in the folder a file of `model`
/// would go to.
pub fn free_numbers(listing: &CamsetListing, model: &str) -> Vec<u8> {
    let folder = if listing.card { folder_for(listing, model) } else { None };
    (1..=CAMERA_KEEPS)
        .filter(|n| !listing.files.iter().any(|f| f.number == Some(*n) && f.folder == folder))
        .collect()
}

/// One record of a settings file, as [`contents`] lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CamsetEntry {
    /// 0 for the live settings, 1 and up for the memory sets.
    pub section: usize,
    /// The record number.
    pub id: u16,
    /// The backup property it is, `0x02cfNNNN`, for the live settings.
    pub property: Option<String>,
    /// The firmware's name for it, where an installed name table has one.
    pub name: Option<crate::names::FwName>,
    /// The value: numbers, or the bytes in hex.
    pub value: String,
    /// The value in the file compared against, when there is one.
    pub other: Option<String>,
    /// The two files hold different values (or only one holds the record).
    pub differs: bool,
}

/// What a settings file holds, record by record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CamsetContents {
    /// The model that saved it.
    pub model: String,
    /// Its system software, `2.00`.
    pub firmware: String,
    /// When it was saved.
    pub saved: String,
    /// How many memory sets it carries beside the live settings.
    pub memory_sets: usize,
    /// How many records an installed name table names.
    pub named: usize,
    /// Every record, live settings first.
    pub entries: Vec<CamsetEntry>,
}

fn shown(record: &pmca_core::camset::Record) -> String {
    match record.values() {
        Some(values) => values.iter().map(i64::to_string).collect::<Vec<_>>().join(", "),
        None => record.data.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "),
    }
}

/// The records of the settings file at `path`, named where an installed
/// name table for its model and firmware knows them, and compared with the
/// file at `against` when one is given.
///
/// Names come by the rule measured on an ILCE-7CR: record `N` of the live
/// settings is backup property `0x02cf000N`. Memory-set records are not
/// named; their place in the backup is another.
pub fn contents(l: &Localizer, path: &Path, against: Option<&Path>) -> Result<CamsetContents> {
    let read = |p: &Path| -> Result<pmca_core::camset::Camset> {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        pmca_core::camset::parse(&std::fs::read(p)?)
            .map_err(|_| Error::Operation(l.tr_arg("camset-not-camset", "name", &name)))
    };
    let file = read(path)?;
    let other = against.map(read).transpose()?;
    let firmware = format!("{}.{:02}", file.firmware[0], file.firmware[1]);
    let key = crate::names::camera_key_of_model(&file.model, Some(&firmware));
    let view = pmca_platform::names::for_camera(&key);
    let mut entries = Vec::new();
    let sections = file.sections.len().max(other.as_ref().map_or(0, |o| o.sections.len()));
    for section in 0..sections {
        let mine: BTreeMap<u16, &pmca_core::camset::Record> =
            file.sections.get(section).into_iter().flatten().map(|r| (r.id, r)).collect();
        let theirs: BTreeMap<u16, &pmca_core::camset::Record> = other
            .as_ref()
            .and_then(|o| o.sections.get(section))
            .into_iter()
            .flatten()
            .map(|r| (r.id, r))
            .collect();
        let mut ids: Vec<u16> = mine.keys().chain(theirs.keys()).copied().collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let (a, b) = (mine.get(&id), theirs.get(&id));
            let property = (pmca_core::camset::BACKUP_SUBSYSTEM << 16) | u32::from(id);
            let live = section == 0;
            entries.push(CamsetEntry {
                section,
                id,
                property: live.then(|| format!("0x{property:08x}")),
                name: if live { crate::names::lookup(&view, property) } else { None },
                value: a.map(|r| shown(r)).unwrap_or_default(),
                other: other.as_ref().map(|_| b.map(|r| shown(r)).unwrap_or_default()),
                differs: other.is_some()
                    && a.map(|r| (&r.data, r.elem_size)) != b.map(|r| (&r.data, r.elem_size)),
            });
        }
    }
    Ok(CamsetContents {
        named: entries.iter().filter(|e| e.name.is_some()).count(),
        memory_sets: file.sections.len().saturating_sub(1),
        model: file.model,
        firmware,
        saved: file.saved,
        entries,
    })
}

/// Delete the picked files from the card or folder at `root`.
pub fn delete(l: &Localizer, root: &Path, picks: &[CamsetRef]) -> Result<usize> {
    let mut paths = Vec::with_capacity(picks.len());
    for pick in picks {
        paths.push(
            resolve(root, pick).ok_or_else(|| {
                Error::Operation(l.tr_arg("camset-not-found", "name", &pick.name))
            })?,
        );
    }
    for path in &paths {
        std::fs::remove_file(path)?;
    }
    Ok(paths.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_from_names() {
        assert_eq!(number_of("CAMSET03.DAT"), Some(3));
        assert_eq!(number_of("A9M2MG10.DAT"), Some(10));
        assert_eq!(number_of("notes.DAT"), None);
    }

    #[test]
    fn a_file_from_the_camera_is_kept_once() {
        let dir = std::env::temp_dir().join(format!("pmca-camset-once-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = pmca_core::camset::sample("ILCE-7CR", "20261206_001537");
        assert_eq!(
            keep_once(&dir, &dir.join("a.DAT"), &first).unwrap(),
            (dir.join("a.DAT"), false)
        );
        // Read again five seconds later: only the time stamp and its checksum differ.
        let again = pmca_core::camset::sample("ILCE-7CR", "20261206_001542");
        assert_ne!(first, again);
        assert_eq!(keep_once(&dir, &dir.join("b.DAT"), &again).unwrap(), (dir.join("a.DAT"), true));
        assert!(!dir.join("b.DAT").exists());
        // Other settings make a new file.
        let other = pmca_core::camset::sample("ILCE-1M2", "20261206_001542");
        assert_eq!(
            keep_once(&dir, &dir.join("b.DAT"), &other).unwrap(),
            (dir.join("b.DAT"), false)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_model_finds_its_folder() {
        let file = |folder: &str, model: &str| CardCamset {
            folder: Some(folder.into()),
            name: "CAMSET01.DAT".into(),
            number: Some(1),
            size: 1,
            model: Some(model.into()),
            firmware: None,
            video_system: None,
            saved: None,
            sha256: String::new(),
        };
        let listing = CamsetListing {
            root: String::new(),
            card: true,
            folders: vec!["7CR".into(), "XYZ".into()],
            files: vec![file("XYZ", "ILCE-1M2")],
        };
        assert_eq!(folder_for(&listing, "ILCE-1M2").as_deref(), Some("XYZ"));
        assert_eq!(folder_for(&listing, "ILCE-7CR").as_deref(), Some("7CR"));
        assert_eq!(folder_for(&listing, "ILCE-7M4"), None);
        assert_eq!(free_numbers(&listing, "ILCE-1M2"), (2..=10).collect::<Vec<u8>>());
        assert_eq!(free_numbers(&listing, "ILCE-7CR").len(), 10);
    }

    #[test]
    fn a_file_is_written_into_its_model_folder_and_listed_back() {
        let l = Localizer::new("en-US");
        let base = std::env::temp_dir().join(format!("pmca-camset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let card = base.join("card");
        let folder = card.join("PRIVATE/SONY/SETTING/7CR/CAMSET");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("CAMSET01.DAT"),
            pmca_core::camset::sample("ILCE-7CR", "20261110_120000"),
        )
        .unwrap();
        let source = base.join("mine.DAT");
        std::fs::write(&source, pmca_core::camset::sample("ILCE-7CR", "20261205_101500")).unwrap();

        let listing = list(&card).unwrap();
        assert!(listing.card);
        assert_eq!(listing.folders, ["7CR"]);
        assert_eq!(listing.files[0].number, Some(1));
        assert_eq!(listing.files[0].model.as_deref(), Some("ILCE-7CR"));

        let copy = write(&l, &source, &card, 2, false).unwrap();
        assert!(!copy.unchanged && folder.join("CAMSET02.DAT").is_file());
        assert_eq!(same_on_card(&list(&card).unwrap(), &source), Some(2));
        assert_eq!(same_on_card(&listing, &source), None);
        assert!(write(&l, &source, &card, 2, false).unwrap().unchanged);
        assert!(write(&l, &source, &card, 1, false).is_err());
        assert!(write(&l, &source, &card, 1, true).is_ok());
        assert!(write(&l, &source, &card, 11, true).is_err());

        let other = base.join("other.DAT");
        std::fs::write(&other, pmca_core::camset::sample("ILCE-1M2", "20261205_101500")).unwrap();
        assert!(write(&l, &other, &card, 3, false).is_err());

        let pick = CamsetRef { folder: Some("7CR".into()), name: "CAMSET02.DAT".into() };
        let out = base.join("out");
        let saved = backup(&l, &card, std::slice::from_ref(&pick), Some(&out)).unwrap();
        assert!(out.join("CAMSET02.DAT").is_file() && !saved[0].unchanged);
        assert_eq!(delete(&l, &card, &[pick]).unwrap(), 1);
        assert_eq!(list(&card).unwrap().files.len(), 1);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn contents_list_records_and_their_differences() {
        let l = Localizer::new("en-US");
        let base =
            std::env::temp_dir().join(format!("pmca-camset-contents-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let a = base.join("a.DAT");
        let b = base.join("b.DAT");
        std::fs::write(&a, pmca_core::camset::sample("ILCE-7CR", "20261110_120000")).unwrap();
        std::fs::write(&b, pmca_core::camset::sample("ILCE-7CR", "20261205_101500")).unwrap();
        let seen = contents(&l, &a, Some(&b)).unwrap();
        assert_eq!((seen.model.as_str(), seen.firmware.as_str()), ("ILCE-7CR", "2.00"));
        assert_eq!(seen.entries.len(), 1);
        let entry = &seen.entries[0];
        assert_eq!(
            (entry.id, entry.value.as_str(), entry.property.as_deref()),
            (0x18, "1", Some("0x02cf0018"))
        );
        assert!(!entry.differs && entry.other.as_deref() == Some("1"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn library_names_keep_files_apart() {
        let data = pmca_core::camset::sample("ILCE-7CR", "20261205_101500");
        assert_eq!(library_name("CAMSET01.DAT", &data), "ILCE-7CR_CAMSET01_20261205-101500.DAT");
        assert_eq!(library_name("CAMSET01.DAT", b"junk"), "CAMSET01.DAT");
    }

    #[test]
    fn picks_stay_inside_the_settings_folders() {
        let root = std::env::temp_dir();
        let escape = CamsetRef { folder: Some("..".into()), name: "x.DAT".into() };
        assert!(resolve(&root, &escape).is_none());
        let slash = CamsetRef { folder: None, name: "../x.DAT".into() };
        assert!(resolve(&root, &slash).is_none());
    }
}
