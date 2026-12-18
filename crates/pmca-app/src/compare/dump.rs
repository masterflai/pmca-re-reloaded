//! Writing dumps: from a camera or an image on disk, and reading them back.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use pmca_core::backup::BackupFile;
use pmca_i18n::Localizer;
use pmca_platform::BackupPatch;
use pmca_platform::compare::Dump;
use serde::Serialize;

use crate::analysis::report::timestamp;
use crate::dto::{ProgressEvent, ProgressKind};
use crate::names::{self, NameTable, NameView};
use crate::{Error, ProgressSink, Result};

use super::*;

/// Turn a backup image on disk into a dump in `folder`.
///
/// Named the way a camera read names its own, so a folder of dumps reads the
/// same however each of them was made — and so one cannot quietly overwrite
/// another that happens to share a file name.
pub fn dump_image_file(
    l: &Localizer,
    input: &Path,
    folder: &Path,
    privacy: Privacy,
) -> Result<DumpSummary> {
    let image = std::fs::read(input)?;
    // No camera to ask: a file does not carry the firmware version.
    let dump = dump_image(l, &image, privacy, None)?;
    std::fs::create_dir_all(folder)?;
    let path = folder.join(format!("{}.json", unique_stem(folder, &dump.stem())));
    save(&dump, &path)?;
    Ok(dump.summary(&path, None))
}

/// The last camera read in full, with the dump written for it.
///
/// The memory view opens that dump, which has the sensitive values replaced
/// unless asked otherwise; kept here, they can still be shown on request
/// without a second read of the camera, and without ever being on disk.
static LAST_READ: Mutex<Option<(PathBuf, DumpFile)>> = Mutex::new(None);

fn remember(path: &Path, full: DumpFile) {
    if let Ok(mut slot) = LAST_READ.lock() {
        *slot = Some((path.to_path_buf(), full));
    }
}

fn remembered(path: &Path) -> Option<DumpFile> {
    let slot = LAST_READ.lock().ok()?;
    slot.as_ref().filter(|(p, _)| p == path).map(|(_, d)| d.clone())
}

/// Read the connected camera and write a dump of it into `folder`.
///
/// The image is written out before it is parsed, because reading it costs a
/// service-mode session of a minute or two and a parse failure should not
/// throw that away. When `keep_image` is false the file is removed once the
/// dump exists — but not if the dump could not be made, since then it is the
/// only thing left of the read.
pub fn dump_camera(
    l: &Localizer,
    sink: &mut dyn ProgressSink,
    folder: &Path,
    privacy: Privacy,
    keep_image: bool,
) -> Result<DumpSummary> {
    // Asked before service mode starts, as the reference check does: the
    // version is reported by the ordinary connection, not by the backup.
    let firmware = crate::camera_info().ok().and_then(|c| c.firmware);
    let image = crate::backup::read_whole_image(l, sink)?;

    let scratch = if keep_image { folder.to_path_buf() } else { scratch_dir(folder) };
    std::fs::create_dir_all(&scratch)?;
    let provisional = scratch.join(format!("camera-backup-{}.bin", stamp()));
    std::fs::write(&provisional, &image)?;

    let full = dump_image(l, &image, Privacy::Full, firmware).inspect_err(|_| {
        sink.emit(ProgressEvent::step(
            ProgressKind::Info,
            l.tr_arg("compare-image-kept", "path", &provisional.display().to_string()),
        ));
    })?;
    let mut dump = full.clone();
    dump.apply(privacy);

    std::fs::create_dir_all(folder)?;
    let stem = unique_stem(folder, &dump.stem());
    let json_path = folder.join(format!("{stem}.json"));
    save(&dump, &json_path)?;
    remember(&json_path, full);

    let image_path = if keep_image {
        let kept = folder.join(format!("{stem}.bin"));
        move_file(&provisional, &kept)?;
        Some(kept)
    } else {
        let _ = std::fs::remove_file(&provisional);
        None
    };

    sink.emit(ProgressEvent::step(ProgressKind::Done, l.tr("backup-saved")));
    Ok(dump.summary(&json_path, image_path.as_deref()))
}

/// Where dumps go unless the user names somewhere else. `None` when this
/// machine has no per-user data folder, which leaves the choice to them.
pub fn default_folder() -> Option<PathBuf> {
    pmca_i18n::catalog::user_data_dir().map(|dir| dir.join("dumps"))
}

/// Where a backup image waits while it is turned into a dump, when the user
/// does not want to keep it. Beside the other per-user records, not in the
/// folder they chose: a file they did not ask for should not appear there.
fn scratch_dir(fallback: &Path) -> PathBuf {
    default_folder().unwrap_or_else(|| fallback.to_path_buf())
}

pub(super) fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// `stem`, or `stem-2`, `stem-3`… if a dump of that name is already there.
fn unique_stem(folder: &Path, stem: &str) -> String {
    if !folder.join(format!("{stem}.json")).exists() {
        return stem.to_string();
    }
    (2..1000)
        .map(|n| format!("{stem}-{n}"))
        .find(|candidate| !folder.join(format!("{candidate}.json")).exists())
        .unwrap_or_else(|| format!("{stem}-{}", stamp()))
}

/// Rename, falling back to copy-and-delete when the two sit on different
/// volumes, which `rename` refuses.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    let _ = std::fs::remove_file(from);
    Ok(())
}

/// Turn a `Backup.bin` image into a dump.
///
/// `firmware` comes from the connected camera when there is one; a file alone
/// does not carry the version.
pub fn dump_image(
    l: &Localizer,
    image: &[u8],
    privacy: Privacy,
    firmware: Option<String>,
) -> Result<DumpFile> {
    dump_with_names(l, image, privacy, firmware, names::tables())
}

/// [`dump_image`] with the name tables given rather than the installed ones.
pub(super) fn dump_with_names(
    l: &Localizer,
    image: &[u8],
    privacy: Privacy,
    firmware: Option<String>,
    tables: &[NameTable],
) -> Result<DumpFile> {
    let file = BackupFile::new(image).map_err(|e| invalid(l, &e))?;
    let dump = Dump::from_image(&file).map_err(|e| Error::Operation(e.to_string()))?;
    let further_images = file
        .further_images()
        .iter()
        .map(|(offset, further)| {
            let dump = Dump::from_image(further).map_err(|e| Error::Operation(e.to_string()))?;
            Ok(FurtherImageView {
                offset: format!("{offset:#010x}"),
                layout: layout_view(&dump),
                properties: dump
                    .entries
                    .iter()
                    .map(|e| PropertyView { writable: false, ..property_view(e) })
                    .collect(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let patch = BackupPatch::new(image.to_vec()).map_err(|e| invalid(l, &e))?;
    let identity = pmca_platform::identity::list(&patch);
    let value = |id: &str| identity.iter().find(|v| v.id == id).map(|v| v.value.clone());

    // Only the first image: the tables name the ids of the image that is written.
    let camera = names::camera_key(&file, firmware.as_deref());
    let fw_names = NameView::new(tables, &camera);
    let properties = dump
        .entries
        .iter()
        .map(|e| PropertyView {
            fw_name: names::lookup(&fw_names, e.id),
            ..property_view_at(e, &camera)
        })
        .collect();
    let build = Some(file.build()).filter(|b| !b.is_empty());
    let mut dump_file = DumpFile {
        schema: DUMP_SCHEMA.to_string(),
        tool: format!("PMCA-RE RELOADED {}", env!("CARGO_PKG_VERSION")),
        taken: timestamp(),
        camera: DumpCamera {
            model: value("modelName"),
            region: dump.region.clone(),
            firmware,
            build,
            android_platform_version: value("androidPlatformVersion"),
            camera_id: camera_id(&patch),
        },
        layout: layout_view(&dump),
        properties,
        further_images,
        privacy: String::new(),
    };
    dump_file.apply(privacy);
    Ok(dump_file)
}

/// Read a dump from a file, which may be either a saved JSON dump or a raw
/// `Backup.bin` image.
///
/// Accepting both means the comparison can be run straight away on images that
/// were saved before this feature existed. Either way the installed name
/// tables name what the file left unnamed before `privacy` is applied, so a
/// value a table calls sensitive is caught however the file was made.
pub fn read_dump(l: &Localizer, path: &Path, privacy: Privacy) -> Result<DumpFile> {
    if privacy == Privacy::Full
        && let Some(full) = remembered(path)
    {
        return Ok(full);
    }
    let data = std::fs::read(path)?;
    if looks_like_json(&data) {
        let mut file: DumpFile = serde_json::from_slice(&data).map_err(|e| {
            Error::Operation(l.tr_arg("compare-invalid-dump", "detail", &e.to_string()))
        })?;
        if file.schema != DUMP_SCHEMA {
            return Err(Error::Operation(l.tr_arg("compare-wrong-schema", "schema", &file.schema)));
        }
        fill_names(&mut file, names::tables());
        file.apply(privacy);
        Ok(file)
    } else {
        // A raw image on its own: no camera was asked, so no firmware version.
        dump_image(l, &data, privacy, None)
    }
}

/// Name the properties of the first image a dump made without the installed
/// tables left unnamed, and name every setting as today's catalogue places it
/// on the dump's camera, so a dump saved before the catalogue grew reads the
/// same as a new one.
pub(crate) fn fill_names(dump: &mut DumpFile, tables: &[NameTable]) {
    let camera = &dump.camera;
    let key = names::camera_key_of(
        camera.model.as_deref(),
        camera.firmware.as_deref(),
        camera.build.as_deref(),
    );
    let view = NameView::new(tables, &key);
    for p in &mut dump.properties {
        let id = parse_hex_u32(&p.id);
        if let Some(id) = id {
            p.name = name_at(id, p.size, &key);
        }
        if p.fw_name.is_none() {
            p.fw_name = id.and_then(|id| names::lookup(&view, id));
        }
    }
}

/// Write a dump or a report out as pretty-printed JSON.
pub fn save<T: Serialize>(value: &T, path: &Path) -> Result<()> {
    std::fs::write(path, serde_json::to_string_pretty(value)?)?;
    Ok(())
}
