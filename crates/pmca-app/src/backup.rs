//! Saving the camera's whole `Backup.bin` to a file and writing one back.
//!
//! This is the raw image, not a firmware `.dat`: the same bytes the tweak and
//! analysis paths read, written out in one piece so a user can keep a copy
//! before changing anything and put it back if a change goes wrong.
//!
//! # Size
//!
//! Neither direction consults the image size. An ILCE-7CR moves 2,390,264
//! bytes both ways: read out and verified (hardware test 5.37), written back
//! unchanged (5.21) and written back with a change and reverted (5.22). The
//! cameras that cannot do this fail outright whatever their image measures,
//! and the size check that used to stand here refused working cameras without
//! helping the failing ones.
//!
//! # Safety of the write path
//!
//! Restoring reuses the tweak layer's guard: an image of another model is
//! refused, an image of another body or another region of the same model is
//! written only after the user confirmed a warning, and an image of another
//! body then carries the connected camera's own serial number; the
//! current image is saved as a safety copy first, and after the write the image
//! is read back and compared before it is persisted to flash. Until that last
//! step nothing has left the camera's memory, so a write that fails part way
//! leaves the stored settings as they were.
//!
//! The camera ignores a value sent for a property marked read-only. When the
//! image to restore differs from the camera in such a value, it is written in
//! two phases, as a tweak does: first with the read-only bit of those values
//! cleared, then as it is, which sets the bits back.

use std::path::{Path, PathBuf};

use pmca_i18n::Localizer;
use pmca_platform::BackupPatch;
use pmca_usb::nusb_backend::NusbBackend;
use pmca_usb::senser_camera::SenserCamera;
use serde::{Deserialize, Serialize};

use crate::dto::{ProgressEvent, ProgressKind};
use crate::service_mode::{leave_service_mode, open_service_camera};
use crate::{Error, ProgressSink, Result, direct, tweaks};

/// What a successful save wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct BackupSaveOutcome {
    /// Where the image was written.
    pub path: String,
    /// The image size in bytes.
    pub bytes: usize,
}

/// What a successful restore did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct BackupRestoreOutcome {
    /// The image size written back, in bytes.
    pub bytes: usize,
    /// Where the camera's previous image was saved before writing.
    pub safety_copy: Option<String>,
}

/// A service session that ends when it goes out of scope, on every path.
struct Service(SenserCamera<NusbBackend>);

impl Service {
    fn open(l: &Localizer, sink: &mut dyn ProgressSink) -> Result<Self> {
        Ok(Self(open_service_camera(l, sink)?))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        leave_service_mode(&mut self.0);
    }
}

/// Read the camera's whole backup image and write it to `path`.
///
/// No size check: a camera that hands its image over is taken at its word, and
/// one that refuses fails outright whatever the size. That failure's message
/// says how to revive the session.
///
/// Attempted twice. The cameras that refuse this transfer take the USB session
/// down with them (upstream issues #733 and #744), so a second try inside the
/// same session could only fail again; the retry opens a fresh one. Reading
/// changes nothing on the camera, so the second attempt costs a wait and
/// nothing else.
pub fn save(l: &Localizer, sink: &mut dyn ProgressSink, path: &Path) -> Result<BackupSaveOutcome> {
    // The first failure is not reported: the camera is about to be reached
    // again, and a failure the retry recovers from is not one the user has to
    // act on. If the retry fails too, its error is the one that surfaces.
    let image = match read_whole_image(l, sink) {
        Ok(image) => image,
        Err(_) => read_whole_image(l, sink)?,
    };
    std::fs::write(path, &image)?;
    sink.emit(ProgressEvent::step(ProgressKind::Done, l.tr("backup-saved")));
    Ok(BackupSaveOutcome { path: path.display().to_string(), bytes: image.len() })
}

/// One attempt at the whole image, in a session of its own.
pub(crate) fn read_whole_image(l: &Localizer, sink: &mut dyn ProgressSink) -> Result<Vec<u8>> {
    let mut cam = Service::open(l, sink)?;
    sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr("tweaks-reading")));
    cam.0.get_backup_preset_data(true).map_err(|e| {
        Error::Operation(l.tr_arg("tweaks-full-read-failed", "detail", &e.to_string()))
    })
}

/// Write the backup image in `path` back to the connected camera.
///
/// An image of another model is refused outright. An image of another body or
/// another region of the same model is refused with [`Error::OtherCamera`]
/// unless `allow_other_camera` is set; an image of another body then gets the
/// connected camera's own serial number first, so the camera keeps its
/// identity. The current image is saved first, the written image is read back
/// and compared, and only then is it persisted to flash.
pub fn restore(
    l: &Localizer,
    sink: &mut dyn ProgressSink,
    path: &Path,
    allow_other_camera: bool,
) -> Result<BackupRestoreOutcome> {
    let mut image = std::fs::read(path)?;
    let patch = BackupPatch::new(image.clone()).map_err(|e| Error::Operation(e.to_string()))?;
    let file_key = direct::camera_key(&patch);

    let mut cam = Service::open(l, sink)?;
    sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr("tweaks-reading")));
    let current = cam.0.get_backup_preset_data(true).map_err(|e| {
        Error::Operation(l.tr_arg("tweaks-full-read-failed", "detail", &e.to_string()))
    })?;
    let current_patch = BackupPatch::new(current).map_err(|e| Error::Operation(e.to_string()))?;
    let other_body = direct::camera_key(&current_patch) != file_key;
    image = checked_image(l, &patch, &current_patch, image, other_body, allow_other_camera)?;
    let safety = restore_with_safety_copy(
        l,
        || tweaks::save_original(&current_patch),
        || write_restored_image(&mut cam.0, l, sink, current_patch.original(), &image),
    )?;
    drop(cam);

    sink.emit(ProgressEvent::step(ProgressKind::Done, l.tr("backup-restored")));
    Ok(BackupRestoreOutcome { bytes: image.len(), safety_copy: Some(safety) })
}

fn restore_with_safety_copy(
    l: &Localizer,
    save: impl FnOnce() -> std::io::Result<PathBuf>,
    write: impl FnOnce() -> Result<()>,
) -> Result<String> {
    let safety = save()
        .map_err(|e| Error::Operation(format!("{} ({e})", l.tr("tweaks-rollback-unsaved"))))?;
    write()?;
    Ok(safety.display().to_string())
}

fn write_restored_image(
    cam: &mut SenserCamera<NusbBackend>,
    l: &Localizer,
    sink: &mut dyn ProgressSink,
    current: &[u8],
    image: &[u8],
) -> Result<()> {
    sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr("tweaks-writing")));
    let unlocked = pmca_platform::unlock_read_only(current, image)
        .map_err(|e| Error::Operation(e.to_string()))?;
    let kept = match &unlocked {
        // Read-only values first, with their bit cleared; then the image as
        // asked for, which sets the bits back. Only then is anything persisted.
        Some(first) => {
            if let Err(e) = write_checked(cam, l, current, first) {
                let _ = tweaks::restore_attributes(cam, current);
                return Err(e);
            }
            let between = cam.get_backup_preset_data(true)?;
            match write_checked(cam, l, &between, image) {
                Ok(kept) => kept,
                Err(e) => {
                    let _ = tweaks::restore_attributes(cam, image);
                    return Err(e);
                }
            }
        }
        None => write_checked(cam, l, current, image)?,
    };
    if !kept.is_empty() {
        let ids: Vec<String> = kept
            .iter()
            .map(|&(n, id)| if n == 1 { format!("{id:#010x}") } else { format!("{n}:{id:#010x}") })
            .collect();
        sink.emit(ProgressEvent::step(
            ProgressKind::Info,
            l.tr_args(
                "backup-restore-camera-kept",
                &[("count", &kept.len().to_string()), ("ids", &ids.join(", "))],
            ),
        ));
    }
    cam.save_backup(0)?;
    Ok(())
}

/// Write one whole image and read it back. Returns the properties the camera
/// kept its own value in; any other difference is a failed write.
fn write_checked(
    cam: &mut SenserCamera<NusbBackend>,
    l: &Localizer,
    before: &[u8],
    image: &[u8],
) -> Result<Vec<(usize, u32)>> {
    cam.set_backup_preset_data(tweaks::BACKUP_PROTECT_MODE, image)?;
    let written = cam.get_backup_preset_data(true)?;
    if written.len() == image.len()
        && written[tweaks::VERIFY_SKIP..] == image[tweaks::VERIFY_SKIP..]
    {
        return Ok(Vec::new());
    }
    // Clocks and counters run on during the transfer; only those may differ.
    pmca_platform::camera_kept(before, image, &written, tweaks::VERIFY_SKIP)
        .map_err(|e| Error::Operation(e.to_string()))?
        .ok_or_else(|| Error::Operation(l.tr("tweaks-write-failed")))
}

/// The image to write, after checking where it came from.
///
/// Another model is never written. Another body or another region is the
/// user's decision: without `allow` the refusal carries the warning to
/// confirm. An image of another body is written with the connected camera's
/// own serial number in place of the other body's; the region is the file's.
fn checked_image(
    l: &Localizer,
    file: &BackupPatch,
    current: &BackupPatch,
    image: Vec<u8>,
    other_body: bool,
    allow: bool,
) -> Result<Vec<u8>> {
    let model = model_name(file);
    if model != model_name(current) {
        return Err(Error::Operation(l.tr_arg("backup-other-camera", "model", &model)));
    }
    let other_region = file.region() != current.region();
    if !other_body && !other_region {
        return Ok(image);
    }
    if !allow {
        let mut warning = Vec::new();
        if other_body {
            warning.push(l.tr_arg("backup-other-body", "model", &model));
        }
        if other_region {
            warning.push(l.tr_args(
                "backup-other-region",
                &[("file", file.region()), ("camera", current.region())],
            ));
        }
        if other_body {
            warning.push(l.tr("backup-other-body-warning"));
        }
        if other_region {
            warning.push(l.tr("backup-other-region-warning"));
        }
        return Err(Error::OtherCamera(warning.join("\n\n")));
    }
    if !other_body {
        return Ok(image);
    }
    let serial = current.read("serialNumber").map_err(|e| Error::Operation(e.to_string()))?;
    pmca_platform::replace_setting(&image, "serialNumber", &serial)
        .map_err(|e| Error::Operation(e.to_string()))
}

/// The model name an image names itself with, for a refusal message.
pub(crate) fn model_name(patch: &BackupPatch) -> String {
    pmca_platform::identity::list(patch)
        .iter()
        .find(|v| v.id == "modelName")
        .map(|v| v.value.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn restore_does_not_write_when_safety_copy_fails() {
        let l = Localizer::new("en-US");
        let mut wrote = false;
        let result = restore_with_safety_copy(
            &l,
            || Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "test failure")),
            || {
                wrote = true;
                Ok(())
            },
        );

        assert!(!wrote, "camera write must not start without a safety copy");
        match result {
            Err(Error::Operation(message)) => {
                assert!(message.contains(&l.tr("tweaks-rollback-unsaved")));
                assert!(message.contains("test failure"));
            }
            other => panic!("expected a safety-copy error, got {other:?}"),
        }
    }

    #[test]
    fn restore_writes_after_saving_and_reports_the_copy() {
        let l = Localizer::new("en-US");
        let saved = Cell::new(false);
        let mut writes = 0;
        let result = restore_with_safety_copy(
            &l,
            || {
                saved.set(true);
                Ok(PathBuf::from("safety-copy.bin"))
            },
            || {
                assert!(saved.get());
                writes += 1;
                Ok(())
            },
        );

        assert_eq!(writes, 1);
        assert_eq!(result.unwrap(), "safety-copy.bin");
    }
}
