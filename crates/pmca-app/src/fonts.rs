//! The Chinese menu fonts of Japanese-region bodies (ma1co/Sony-PMCA-RE#769).
//!
//! Newer bodies keep the two Chinese UI fonts, and an icon font, not in the
//! read-only `/usr` image but in the writable `/tmp/images`; `fontlist.dat`
//! points there. A clean-up for markets without Chinese removes them, and a
//! camera whose language list then shows a Chinese row restarts while drawing
//! it. Sony's own firmware update ships the files together with their
//! official sizes and checksums.
//!
//! Checking only reads. Restoring writes Sony's own files from the camera's
//! official firmware update, only where one is missing, never over a file that
//! is there, and reads every one back. Both go through the "Jiritsu" file
//! commands: the service-mode file access answers 128 on these bodies.
//! Reported working on an ILCE-7CM2 and an ILCE-7CR with firmware 2.01.
//!
//! Many more models keep the fonts there (listed in `fonts_table.rs`). The
//! same file name holds different bytes on different firmware, so a file counts
//! as Sony's when it is one of those, and a restore takes only the files of the
//! camera's own model.

use std::path::Path;

use pmca_i18n::Localizer;
use pmca_usb::nusb_backend::NusbBackend;
use pmca_usb::senser_camera::SenserCamera;
use serde::{Deserialize, Serialize};

use crate::dto::{ProgressEvent, ProgressKind};
use crate::service_mode::{leave_service_mode, open_service_camera};
use crate::{Error, ProgressSink, Result};

/// Where the fonts lie, as the Jiritsu commands name `/tmp/images`.
const FONT_DIR: &str = "/tmp/jiritsu/../images/";
/// `/usr/share/app/fontlist.dat`, as the Jiritsu commands name it.
const FONTLIST: &str = "/tmp/jiritsu/../../usr/share/app/fontlist.dat";

/// The files Sony's updates put into `/tmp/images`. Only the two Chinese
/// fonts are drawn from there; the icon font comes along with them.
pub const FONT_NAMES: [&str; 3] =
    ["MYingHeiC-GB18030-SJ_wIcon.ltt", "MYingHeiC-Big5-SJ_wIcon.ltt", "Sony_DI_Icons.ttf"];

/// Backup property holding the model name.
const MODEL_NAME: u32 = 0x003e_0005;
/// The two fonts the language list draws its Chinese rows in.
const CHINESE: [&str; 2] = ["MYingHeiC-GB18030-SJ_wIcon.ltt", "MYingHeiC-Big5-SJ_wIcon.ltt"];

/// What one font file on the camera is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum FontState {
    /// Not there.
    Missing,
    /// Sony's file for one of the listed models and firmware versions, byte
    /// for byte.
    Official,
    /// There, but not a file listed here; left as it is.
    Other {
        /// Size in bytes.
        size: usize,
        /// CRC-32.
        crc32: u32,
    },
}

/// One font file and its state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FontFile {
    /// File name in `/tmp/images`.
    pub name: String,
    /// What is on the camera.
    pub state: FontState,
}

/// What a check or a restore found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FontReport {
    /// The camera's `fontlist.dat` points both Chinese fonts to
    /// `/tmp/images`; without that the program neither judges nor writes.
    pub layout_known: bool,
    /// Every file of [`FONT_NAMES`], as found (after a restore: as written).
    pub files: Vec<FontFile>,
    /// The files a restore wrote.
    pub written: Vec<String>,
}

impl FontReport {
    /// Both Chinese fonts are Sony's files: enabling Chinese in the language
    /// list cannot restart the camera for want of them.
    pub fn chinese_present(&self) -> bool {
        self.layout_known
            && CHINESE.iter().all(|name| {
                self.files.iter().any(|f| f.name == *name && f.state == FontState::Official)
            })
    }
}

/// `(model, firmware, file name, size, CRC-32)`, as in [`crate::fonts_table`].
type Table = [(&'static str, &'static str, &'static str, usize, u32)];

/// Whether `data` is file `name` of one of Sony's updates in `table`, of
/// `model` when one is given.
fn is_sonys(table: &Table, name: &str, data: &[u8], model: Option<&str>) -> bool {
    let crc = pmca_core::fdat::crc32(data);
    table.iter().any(|&(m, _, n, size, c)| {
        n == name && size == data.len() && c == crc && model.is_none_or(|model| m == model)
    })
}

/// What `data`, read from the camera as `name`, is.
fn state_of(table: &Table, name: &str, data: Option<&[u8]>) -> FontState {
    match data {
        None => FontState::Missing,
        Some(d) if is_sonys(table, name, d, None) => FontState::Official,
        Some(d) => FontState::Other { size: d.len(), crc32: pmca_core::fdat::crc32(d) },
    }
}
/// Whether `fontlist.dat` sends both Chinese fonts to `/tmp/images`.
fn layout_known(fontlist: &[u8]) -> bool {
    let text = String::from_utf8_lossy(fontlist);
    CHINESE.iter().all(|name| text.contains(&format!("/tmp/images/{name}")))
}

/// A service session that ends when it goes out of scope.
struct Service(SenserCamera<NusbBackend>);

impl Drop for Service {
    fn drop(&mut self) {
        leave_service_mode(&mut self.0);
    }
}

/// Read `fontlist.dat` and every file of [`FONT_NAMES`]; changes nothing.
fn read_state(cam: &mut SenserCamera<NusbBackend>) -> Result<FontReport> {
    let fontlist = cam.jiritsu_read_file(FONTLIST)?;
    let mut files = Vec::new();
    for name in FONT_NAMES {
        let data = cam.jiritsu_read_file(&format!("{FONT_DIR}{name}"))?;
        let state = state_of(crate::fonts_table::FONTS, name, data.as_deref());
        files.push(FontFile { name: name.to_string(), state });
    }
    Ok(FontReport {
        layout_known: fontlist.as_deref().is_some_and(layout_known),
        files,
        written: Vec::new(),
    })
}

/// Whether both Chinese fonts are Sony's files on the camera of an open
/// session. Any failure to tell counts as "no".
///
/// First through the Jiritsu commands. Where they do not answer, through the
/// service-mode file access, which still works on some bodies; there the
/// layout cannot be read, so only the two files are judged.
pub(crate) fn chinese_present(cam: &mut SenserCamera<NusbBackend>) -> bool {
    match read_state(cam) {
        Ok(report) => report.chinese_present(),
        Err(_) => CHINESE.iter().all(|name| {
            cam.read_file_buffered(&format!("/tmp/images/{name}"))
                .is_ok_and(|data| is_sonys(crate::fonts_table::FONTS, name, &data, None))
        }),
    }
}

/// Check the fonts on the connected camera. Only reads.
pub fn inspect(l: &Localizer, sink: &mut dyn ProgressSink) -> Result<FontReport> {
    let mut cam = Service(open_service_camera(l, sink)?);
    sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr("fonts-checking")));
    read_state(&mut cam.0)
}

/// The files to write: every missing one, from `dir`, each checked to be
/// Sony's file for `model` first.
fn files_to_write(
    l: &Localizer,
    report: &FontReport,
    dir: &Path,
    model: &str,
    table: &Table,
) -> Result<Vec<(&'static str, Vec<u8>)>> {
    let mut out = Vec::new();
    for name in FONT_NAMES {
        if !report.files.iter().any(|f| f.name == name && f.state == FontState::Missing) {
            continue;
        }
        let dir_text = dir.display().to_string();
        let args = [("name", name), ("dir", dir_text.as_str()), ("model", model)];
        let data = std::fs::read(dir.join(name))
            .map_err(|_| Error::Operation(l.tr_args("fonts-source-missing", &args)))?;
        if !is_sonys(table, name, &data, Some(model)) {
            return Err(Error::Operation(l.tr_args("fonts-source-wrong", &args)));
        }
        out.push((name, data));
    }
    Ok(out)
}

/// The camera's model name, from its backup.
fn model_of(cam: &mut SenserCamera<NusbBackend>) -> Result<String> {
    let raw = cam.read_backup(MODEL_NAME)?;
    Ok(String::from_utf8_lossy(&raw).trim_end_matches('\0').trim().to_string())
}
/// Write every missing font from `dir` to the connected camera.
///
/// Refused when `fontlist.dat` does not send the Chinese fonts to
/// `/tmp/images`, or when no update of the camera's model is known. A file
/// that is there is never written over, whatever it holds. Each file from `dir`
/// must be Sony's file for this model, by size and CRC-32, and each one written
/// is read back whole.
pub fn restore(l: &Localizer, sink: &mut dyn ProgressSink, dir: &Path) -> Result<FontReport> {
    let mut cam = Service(open_service_camera(l, sink)?);
    sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr("fonts-checking")));
    let mut report = read_state(&mut cam.0)?;
    if !report.layout_known {
        return Err(Error::Operation(l.tr("fonts-layout-unknown")));
    }
    let model = model_of(&mut cam.0)?;
    if !crate::fonts_table::FONTS.iter().any(|&(m, ..)| m == model) {
        return Err(Error::Operation(l.tr_arg("fonts-model-unknown", "model", &model)));
    }
    for (name, data) in files_to_write(l, &report, dir, &model, crate::fonts_table::FONTS)? {
        sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr_arg("fonts-writing", "name", name)));
        let path = format!("{FONT_DIR}{name}");
        cam.0.jiritsu_write_file(&path, &data)?;
        if cam.0.jiritsu_read_file(&path)?.as_deref() != Some(&data[..]) {
            return Err(Error::Operation(l.tr_arg("fonts-verify-failed", "name", name)));
        }
        if let Some(f) = report.files.iter_mut().find(|f| f.name == name) {
            f.state = FontState::Official;
        }
        report.written.push(name.to_string());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: u32 = 0x3524_41c2;

    /// A table holding "abc" as both Chinese fonts of a "TEST-1".
    const TABLE: &Table =
        &[("TEST-1", "1.00", CHINESE[0], 3, ABC), ("TEST-1", "1.00", CHINESE[1], 3, ABC)];

    fn font(name: &str, state: FontState) -> FontFile {
        FontFile { name: name.to_string(), state }
    }

    #[test]
    fn a_file_is_sonys_only_with_its_size_and_checksum() {
        assert_eq!(pmca_core::fdat::crc32(b"abc"), ABC);
        assert_eq!(state_of(TABLE, CHINESE[0], None), FontState::Missing);
        assert_eq!(state_of(TABLE, CHINESE[0], Some(b"abc")), FontState::Official);
        assert_eq!(
            state_of(TABLE, CHINESE[0], Some(b"abd")),
            FontState::Other { size: 3, crc32: pmca_core::fdat::crc32(b"abd") }
        );
        // Another model's file is still Sony's, but not this model's.
        assert!(is_sonys(TABLE, CHINESE[0], b"abc", Some("TEST-1")));
        assert!(!is_sonys(TABLE, CHINESE[0], b"abc", Some("TEST-2")));
        // The CRC-32 is zlib's (CRC-32/ISO-HDLC): the well-known check value for "123456789".
        assert_eq!(pmca_core::fdat::crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn the_table_holds_both_chinese_fonts_for_every_firmware() {
        let table = crate::fonts_table::FONTS;
        assert!(table.windows(2).all(|w| (w[0].0, w[0].1, w[0].2) < (w[1].0, w[1].1, w[1].2)));
        for &(model, fw, ..) in table {
            for name in CHINESE {
                assert!(
                    table.iter().any(|&(m, f, n, ..)| (m, f, n) == (model, fw, name)),
                    "{model} {fw} {name}"
                );
            }
        }
        // The values ma1co/Sony-PMCA-RE#769 quotes for firmware 2.01.
        for model in ["ILCE-7CM2", "ILCE-7CR"] {
            let crc =
                |name| table.iter().find(|&&(m, f, n, ..)| (m, f, n) == (model, "2.01", name));
            assert_eq!(crc(CHINESE[0]).map(|e| (e.3, e.4)), Some((2_054_740, 0xdf49_8135)));
            assert_eq!(crc(CHINESE[1]).map(|e| (e.3, e.4)), Some((1_150_740, 0x4f5e_5327)));
        }
    }

    #[test]
    fn a_report_survives_the_trip_through_the_broker() {
        let report = FontReport {
            layout_known: true,
            files: vec![font(CHINESE[0], FontState::Other { size: 3, crc32: ABC })],
            written: vec![CHINESE[0].to_string()],
        };
        let back: FontReport =
            serde_json::from_value(serde_json::to_value(&report).unwrap()).unwrap();
        assert_eq!(back, report);
    }

    #[test]
    fn the_layout_is_known_only_when_both_chinese_fonts_point_to_tmp_images() {
        let both = b"FONT_S_CHINESE /tmp/images/MYingHeiC-GB18030-SJ_wIcon.ltt\n\
                     FONT_T_CHINESE /tmp/images/MYingHeiC-Big5-SJ_wIcon.ltt\n";
        assert!(layout_known(both));
        assert!(!layout_known(b"FONT_S_CHINESE /usr/share/MYingHeiC-GB18030-SJ_wIcon.ltt\n"));
    }

    #[test]
    fn chinese_counts_as_present_only_with_both_official_files() {
        let mut r = FontReport {
            layout_known: true,
            files: vec![
                font(CHINESE[0], FontState::Official),
                font(CHINESE[1], FontState::Official),
                font("Sony_DI_Icons.ttf", FontState::Missing),
            ],
            written: Vec::new(),
        };
        assert!(r.chinese_present());
        r.files[1].state = FontState::Other { size: 1, crc32: 0 };
        assert!(!r.chinese_present());
        r.files[1].state = FontState::Official;
        r.layout_known = false;
        assert!(!r.chinese_present());
    }

    #[test]
    fn only_missing_files_are_taken_and_only_this_models() {
        let l = Localizer::new("en-US");
        let dir = std::env::temp_dir().join(format!("pmca-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let report = FontReport {
            layout_known: true,
            files: vec![
                font(CHINESE[0], FontState::Missing),
                font(CHINESE[1], FontState::Official),
                font("Sony_DI_Icons.ttf", FontState::Other { size: 1, crc32: 0 }),
            ],
            written: Vec::new(),
        };
        let dir_text = dir.display().to_string();
        let expect = |key, model| {
            l.tr_args(key, &[("name", CHINESE[0]), ("dir", &dir_text), ("model", model)])
        };
        // The one missing file is not in the folder.
        let err = files_to_write(&l, &report, &dir, "TEST-1", TABLE).unwrap_err().to_string();
        assert_eq!(err, expect("fonts-source-missing", "TEST-1"));
        // It is there, but not Sony's.
        std::fs::write(dir.join(CHINESE[0]), b"not a font").unwrap();
        let err = files_to_write(&l, &report, &dir, "TEST-1", TABLE).unwrap_err().to_string();
        assert_eq!(err, expect("fonts-source-wrong", "TEST-1"));
        // Sony's, but another model's.
        std::fs::write(dir.join(CHINESE[0]), b"abc").unwrap();
        let err = files_to_write(&l, &report, &dir, "TEST-2", TABLE).unwrap_err().to_string();
        assert_eq!(err, expect("fonts-source-wrong", "TEST-2"));
        // This model's: taken, and only the missing one.
        let taken = files_to_write(&l, &report, &dir, "TEST-1", TABLE).unwrap();
        assert_eq!(taken, vec![(CHINESE[0], b"abc".to_vec())]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
