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

use std::path::Path;

use pmca_i18n::Localizer;
use pmca_usb::nusb_backend::NusbBackend;
use pmca_usb::senser_camera::SenserCamera;
use serde::Serialize;

use crate::dto::{ProgressEvent, ProgressKind};
use crate::service_mode::{leave_service_mode, open_service_camera};
use crate::{Error, ProgressSink, Result};

/// Where the fonts lie, as the Jiritsu commands name `/tmp/images`.
const FONT_DIR: &str = "/tmp/jiritsu/../images/";
/// `/usr/share/app/fontlist.dat`, as the Jiritsu commands name it.
const FONTLIST: &str = "/tmp/jiritsu/../../usr/share/app/fontlist.dat";

/// One of Sony's font files, as the firmware update lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfficialFont {
    /// File name in `/tmp/images`.
    pub name: &'static str,
    /// Size in bytes.
    pub size: usize,
    /// CRC-32 as Sony's update gives it.
    pub crc32: u32,
}

/// The files of firmware 2.01 of the ILCE-7CM2 and ILCE-7CR, which are the
/// same on both bodies.
pub const OFFICIAL: &[OfficialFont] = &[
    OfficialFont { name: "MYingHeiC-GB18030-SJ_wIcon.ltt", size: 2_054_740, crc32: 0xdf49_8135 },
    OfficialFont { name: "MYingHeiC-Big5-SJ_wIcon.ltt", size: 1_150_740, crc32: 0x4f5e_5327 },
    OfficialFont { name: "Sony_DI_Icons.ttf", size: 622_344, crc32: 0x603c_124b },
];

/// The two fonts the language list draws its Chinese rows in.
const CHINESE: [&str; 2] = ["MYingHeiC-GB18030-SJ_wIcon.ltt", "MYingHeiC-Big5-SJ_wIcon.ltt"];

/// What one font file on the camera is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum FontState {
    /// Not there.
    Missing,
    /// Sony's file, byte for byte as the update lists it.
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FontFile {
    /// File name in `/tmp/images`.
    pub name: String,
    /// What is on the camera.
    pub state: FontState,
}

/// What a check or a restore found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FontReport {
    /// The camera's `fontlist.dat` points both Chinese fonts to
    /// `/tmp/images`; without that the program neither judges nor writes.
    pub layout_known: bool,
    /// Every file of [`OFFICIAL`], as found (after a restore: as written).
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

/// What `data`, read from the camera as `name`, is.
fn state_of(font: &OfficialFont, data: Option<&[u8]>) -> FontState {
    match data {
        None => FontState::Missing,
        Some(d) if d.len() == font.size && pmca_core::fdat::crc32(d) == font.crc32 => {
            FontState::Official
        }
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

/// Read `fontlist.dat` and every file of [`OFFICIAL`]; changes nothing.
fn read_state(cam: &mut SenserCamera<NusbBackend>) -> Result<FontReport> {
    let fontlist = cam.jiritsu_read_file(FONTLIST)?;
    let mut files = Vec::new();
    for font in OFFICIAL {
        let data = cam.jiritsu_read_file(&format!("{FONT_DIR}{}", font.name))?;
        files
            .push(FontFile { name: font.name.to_string(), state: state_of(font, data.as_deref()) });
    }
    Ok(FontReport {
        layout_known: fontlist.as_deref().is_some_and(layout_known),
        files,
        written: Vec::new(),
    })
}

/// Whether both Chinese fonts are Sony's files on the camera of an open
/// session. Any failure to tell counts as "no".
pub(crate) fn chinese_present(cam: &mut SenserCamera<NusbBackend>) -> bool {
    read_state(cam).is_ok_and(|r| r.chinese_present())
}

/// Check the fonts on the connected camera. Only reads.
pub fn inspect(l: &Localizer, sink: &mut dyn ProgressSink) -> Result<FontReport> {
    let mut cam = Service(open_service_camera(l, sink)?);
    sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr("fonts-checking")));
    read_state(&mut cam.0)
}

/// The files to write: every missing one, from `dir`, each checked against
/// [`OFFICIAL`] first.
fn files_to_write(
    l: &Localizer,
    report: &FontReport,
    dir: &Path,
) -> Result<Vec<(&'static str, Vec<u8>)>> {
    let mut out = Vec::new();
    for font in OFFICIAL {
        if !report.files.iter().any(|f| f.name == font.name && f.state == FontState::Missing) {
            continue;
        }
        let path = dir.join(font.name);
        let dir_text = dir.display().to_string();
        let data = std::fs::read(&path).map_err(|_| {
            Error::Operation(
                l.tr_args("fonts-source-missing", &[("name", font.name), ("dir", &dir_text)]),
            )
        })?;
        if state_of(font, Some(&data)) != FontState::Official {
            return Err(Error::Operation(
                l.tr_args("fonts-source-wrong", &[("name", font.name), ("dir", &dir_text)]),
            ));
        }
        out.push((font.name, data));
    }
    Ok(out)
}

/// Write every missing font from `dir` to the connected camera.
///
/// Refused when `fontlist.dat` does not send the Chinese fonts to
/// `/tmp/images`. A file that is there is never written over, whatever it
/// holds. Each file from `dir` must be Sony's, by size and CRC-32, and each one
/// written is read back whole.
pub fn restore(l: &Localizer, sink: &mut dyn ProgressSink, dir: &Path) -> Result<FontReport> {
    let mut cam = Service(open_service_camera(l, sink)?);
    sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr("fonts-checking")));
    let mut report = read_state(&mut cam.0)?;
    if !report.layout_known {
        return Err(Error::Operation(l.tr("fonts-layout-unknown")));
    }
    for (name, data) in files_to_write(l, &report, dir)? {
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

    fn font(name: &str, state: FontState) -> FontFile {
        FontFile { name: name.to_string(), state }
    }

    #[test]
    fn a_file_is_sonys_only_with_its_size_and_checksum() {
        let f = OfficialFont { name: "x", size: 3, crc32: pmca_core::fdat::crc32(b"abc") };
        assert_eq!(state_of(&f, None), FontState::Missing);
        assert_eq!(state_of(&f, Some(b"abc")), FontState::Official);
        assert_eq!(
            state_of(&f, Some(b"abd")),
            FontState::Other { size: 3, crc32: pmca_core::fdat::crc32(b"abd") }
        );
        // The CRC-32 is zlib's (CRC-32/ISO-HDLC): the well-known check value for "123456789".
        assert_eq!(pmca_core::fdat::crc32(b"123456789"), 0xcbf4_3926);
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
    fn only_missing_files_are_taken_and_only_sonys() {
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
        // The one missing file is not in the folder.
        let dir_text = dir.display().to_string();
        let expect = |key| l.tr_args(key, &[("name", CHINESE[0]), ("dir", &dir_text)]);
        let err = files_to_write(&l, &report, &dir).unwrap_err().to_string();
        assert_eq!(err, expect("fonts-source-missing"));
        // It is there, but not Sony's.
        std::fs::write(dir.join(CHINESE[0]), b"not a font").unwrap();
        let err = files_to_write(&l, &report, &dir).unwrap_err().to_string();
        assert_eq!(err, expect("fonts-source-wrong"));
        // Nothing missing, nothing to take: the folder is not even looked at.
        let none = FontReport { files: vec![font(CHINESE[0], FontState::Official)], ..report };
        assert!(files_to_write(&l, &none, &dir).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
