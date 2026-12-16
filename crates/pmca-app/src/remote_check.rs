//! Checking the catalogue through the camera's remote interface (check level 2).
//!
//! A newer body in its "PC Remote" USB mode takes settings over Sony's PTP
//! extension and hands out its settings file, whose record `N` is property
//! `0x02cf000N` of its settings memory. Changing one setting through the
//! remote interface and reading the file again shows which record holds it;
//! the setting is set back right after, and the file read once more to make
//! sure it was. Where the record is a place the catalogue knows, the
//! catalogue's entry is confirmed by what the camera itself did.
//!
//! Only settings that change pictures, never the connection, the storage or
//! the lens, are touched by default; `extended` tries every enumerated setting
//! the camera offers except those.

use std::collections::BTreeMap;
use std::time::Duration;

use pmca_i18n::Localizer;
use pmca_platform::catalog::{self, CameraKey};
use pmca_usb::sony_remote::{self, PropInfo};
use serde::{Deserialize, Serialize};

use crate::{Error, ProgressEvent, ProgressKind, ProgressSink, Result};

/// The remote-interface settings tried by default, with our own names.
const CHECKED: &[(u16, &str)] = &[
    (0x5005, "White balance"),
    (0x500A, "Focus mode"),
    (0x500B, "Metering mode"),
    (0x5010, "Exposure compensation"),
    (0xD007, "Focus mode (AF/MF)"),
    (0xD0DB, "Silent shooting"),
    (0xD203, "Image size"),
    (0xD21E, "ISO"),
    (0xD22C, "Focus area"),
    (0xD23F, "Picture profile"),
    (0xD241, "Movie file format"),
    (0xD242, "Movie recording setting"),
];

/// Never touched: where pictures are stored, who controls the camera, the
/// remote live view, the zoom, and the settings-file handshake itself.
const NEVER: &[u16] = &[0xD222, 0xD25A, 0xD25F, 0xD268, 0xD26A, 0xD271, 0xD272, 0xD273, 0xD274];

/// How long the camera is given to apply a setting before the file is read.
const SETTLE: Duration = Duration::from_millis(400);

/// The subsystem the settings file's records live in.
const RECORD_SUBSYSTEM: u32 = 0x02cf_0000;

/// One record of the settings file that changed with a setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RemoteChangedPlace"))]
pub struct ChangedPlace {
    /// The property id, as hex.
    pub id: String,
    /// The catalogue's setting there on this camera, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub key: Option<String>,
    /// Its English label, where it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub label: Option<String>,
}

/// One setting changed through the remote interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RemoteCheckRow"))]
pub struct RemoteRow {
    /// The remote-interface code, as hex.
    pub code: String,
    /// Our name for it, where it is one of the default settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub name: Option<String>,
    /// The value before, as hex.
    pub from: String,
    /// The value it was set to, as hex.
    pub to: String,
    /// The records that changed.
    pub changed: Vec<ChangedPlace>,
    /// Whether the camera holds the old value again.
    pub restored: bool,
    /// Why it could not be tried, if it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub error: Option<String>,
}

/// The result of one run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RemoteCheck"))]
pub struct RemoteCheck {
    /// The camera's model.
    pub model: String,
    /// The camera's firmware version, as it reports it over USB.
    pub firmware: String,
    /// One row per setting tried.
    pub rows: Vec<RemoteRow>,
}

impl RemoteCheck {
    /// Settings whose change landed on a place the catalogue knows.
    #[must_use]
    pub fn confirmed(&self) -> usize {
        self.rows.iter().filter(|r| r.changed.iter().any(|c| c.key.is_some())).count()
    }

    /// Settings that changed only places the catalogue does not know.
    #[must_use]
    pub fn unknown(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| !r.changed.is_empty() && r.changed.iter().all(|c| c.key.is_none()))
            .count()
    }

    /// Settings that were tried and changed no record.
    #[must_use]
    pub fn silent(&self) -> usize {
        self.rows.iter().filter(|r| r.error.is_none() && r.changed.is_empty()).count()
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut v = [0u8; 8];
    let n = bytes.len().min(8);
    v[..n].copy_from_slice(&bytes[..n]);
    format!("{:#x}", u64::from_le_bytes(v))
}

fn number(bytes: &[u8]) -> u64 {
    let mut v = [0u8; 8];
    let n = bytes.len().min(8);
    v[..n].copy_from_slice(&bytes[..n]);
    u64::from_le_bytes(v)
}

/// The live records of a settings file, by record number.
fn records(file: &[u8]) -> Result<BTreeMap<u16, Vec<u8>>> {
    let parsed = pmca_core::camset::parse(file).map_err(|e| Error::Operation(e.to_string()))?;
    Ok(parsed
        .sections
        .first()
        .map(|s| s.iter().map(|r| (r.id, r.data.clone())).collect())
        .unwrap_or_default())
}

/// The record numbers whose value differs.
fn differing(a: &BTreeMap<u16, Vec<u8>>, b: &BTreeMap<u16, Vec<u8>>) -> Vec<u16> {
    a.iter().filter(|(id, v)| b.get(id) != Some(v)).map(|(id, _)| *id).collect()
}

/// The value to try instead of the current one: the next the camera offers.
fn other_value(p: &PropInfo) -> Option<&[u8]> {
    if p.values.len() < 2 {
        return None;
    }
    let at = p.values.iter().position(|v| *v == p.current);
    Some(&p.values[at.map_or(0, |i| (i + 1) % p.values.len())])
}

/// Set `p` back to the value it had and read it back through the remote
/// interface; tried twice, as a camera busy with the change may refuse once.
fn restore_value<D: pmca_usb::mtp::PtpCommands + ?Sized>(dev: &mut D, p: &PropInfo) -> bool {
    for _ in 0..2 {
        let _ = sony_remote::set_prop(dev, p.code, p.data_type, number(&p.current));
        std::thread::sleep(SETTLE);
        let now = sony_remote::all_prop_info_raw(dev)
            .ok()
            .and_then(|raw| sony_remote::parse_all_prop_info(&raw).ok())
            .and_then(|props| props.into_iter().find(|q| q.code == p.code));
        if now.is_some_and(|q| q.current == p.current) {
            return true;
        }
    }
    false
}

/// Which settings a run tries.
fn chosen(props: &[PropInfo], extended: bool) -> Vec<(&PropInfo, Option<&'static str>)> {
    let name = |code: u16| CHECKED.iter().find(|(c, _)| *c == code).map(|(_, n)| *n);
    props
        .iter()
        .filter(|p| p.get_set == 1 && p.enabled == 1 && p.values.len() >= 2)
        .filter(|p| p.current.len() <= 8 && !NEVER.contains(&p.code))
        .filter(|p| extended || name(p.code).is_some())
        .map(|p| (p, name(p.code)))
        .collect()
}

/// Run the check on the camera connected in "PC Remote" mode.
pub fn run(l: &Localizer, sink: &mut dyn ProgressSink, extended: bool) -> Result<RemoteCheck> {
    let not_remote = || Error::Operation(l.tr("camset-camera-not-remote"));
    let (mut camera, info) = match pmca_usb::discovery::open_ptp_camera() {
        Ok(opened) => opened,
        Err(pmca_usb::Error::NoDevice) => return Err(not_remote()),
        Err(e) => return Err(e.into()),
    };
    if !sony_remote::offers_remote(&info) {
        return Err(not_remote());
    }
    let dev = camera.as_mut();
    sony_remote::open_remote(dev)?;
    let props = sony_remote::parse_all_prop_info(&sony_remote::all_prop_info_raw(dev)?)?;
    let save_type = props
        .iter()
        .find(|p| p.code == sony_remote::prop::SETTINGS_SAVE_ENABLE)
        .map_or(0x0002, |p| p.data_type);
    let file = sony_remote::fetch_settings(dev, save_type)?;
    let parsed = pmca_core::camset::parse(&file).map_err(|e| Error::Operation(e.to_string()))?;
    // The device info names the version exactly (an ILCE-7CR on 2.01 writes
    // 2.00 into its settings file); the file's own field is the fallback.
    let firmware = Some(info.device_version.trim())
        .filter(|v| catalog::Version::parse(v).is_some())
        .map_or_else(
            || format!("{}.{:02}", parsed.firmware[0], parsed.firmware[1]),
            str::to_string,
        );
    let camera_key = CameraKey {
        model: Some(parsed.model.clone()),
        firmware: Some(firmware.clone()),
        build: None,
        platform: crate::devices::arch_of(&parsed.model).map(String::from),
    };
    let mut base = records(&file)?;
    let c = catalog::catalog();
    let place = |n: u16| -> ChangedPlace {
        let id = RECORD_SUBSYSTEM | u32::from(n);
        let r = c.at(id, &camera_key);
        ChangedPlace {
            id: format!("{id:#010x}"),
            key: r.map(|r| r.location.key.clone()),
            label: r.and_then(|r| c.setting(&r.location.key)).and_then(|s| s.label.clone()),
        }
    };

    let mut rows = Vec::new();
    for (p, name) in chosen(&props, extended) {
        let Some(target) = other_value(p) else { continue };
        let label = name.map_or_else(|| format!("{:#06x}", p.code), str::to_string);
        sink.emit(ProgressEvent::step(
            ProgressKind::Info,
            l.tr_args(
                "remote-check-property",
                &[("name", &label), ("from", &hex(&p.current)), ("to", &hex(target))],
            ),
        ));
        let mut row = RemoteRow {
            code: format!("{:#06x}", p.code),
            name: name.map(str::to_string),
            from: hex(&p.current),
            to: hex(target),
            changed: Vec::new(),
            restored: true,
            error: None,
        };
        if let Err(e) = sony_remote::set_prop(dev, p.code, p.data_type, number(target)) {
            row.error = Some(e.to_string());
            rows.push(row);
            continue;
        }
        std::thread::sleep(SETTLE);
        let after = match sony_remote::fetch_settings(dev, save_type) {
            Ok(f) => records(&f),
            Err(e) => Err(e.into()),
        };
        row.restored = restore_value(dev, p);
        match after {
            Ok(after) => {
                row.changed = differing(&base, &after).into_iter().map(place).collect();
                // Some records keep a trace of the change (a history, a last
                // value), so the file is not expected to be what it was; the
                // next setting is compared with it as it is now.
                if let Ok(now) = sony_remote::fetch_settings(dev, save_type)
                    .map_err(Error::from)
                    .and_then(|f| records(&f))
                {
                    base = now;
                }
            }
            Err(e) => row.error = Some(e.to_string()),
        }
        if !row.restored {
            sink.emit(ProgressEvent::step(
                ProgressKind::Notice,
                l.tr_args("remote-check-not-restored", &[("name", &label), ("value", &row.from)]),
            ));
        }
        rows.push(row);
    }
    Ok(RemoteCheck { model: parsed.model, firmware, rows })
}

/// The places the camera showed, in the catalogue's formats, ready to
/// contribute (see `contribution.rs`), dated today.
#[must_use]
pub fn contribution(report: &RemoteCheck) -> String {
    let camera = pmca_platform::catalog::CameraKey {
        model: Some(report.model.clone()),
        firmware: Some(report.firmware.clone()).filter(|f| !f.is_empty() && f != "?"),
        build: None,
        platform: crate::devices::arch_of(&report.model).map(String::from),
    };
    // Only places the catalogue names: the others change with many settings.
    let ids: Vec<u32> = report
        .rows
        .iter()
        .flat_map(|r| r.changed.iter().filter(|c| c.key.is_some()))
        .filter_map(|c| u32::from_str_radix(c.id.trim_start_matches("0x"), 16).ok())
        .collect();
    crate::contribution::render(&crate::contribution::Finding {
        kind: "remote",
        camera: &camera,
        source: "catalogue check over the remote interface",
        text: "Changing the setting through the camera's remote interface changed this value; it was set back afterwards.",
        ids: &ids,
        notes: &[],
    })
}
/// The report as text.
#[must_use]
pub fn report_text(l: &Localizer, report: &RemoteCheck) -> String {
    use std::fmt::Write as _;
    let mut out = format!("{} FW {}\n", report.model, report.firmware);
    for r in &report.rows {
        let name = r.name.clone().unwrap_or_else(|| r.code.clone());
        let result = if let Some(e) = &r.error {
            format!("{} ({e})", l.tr("remote-check-rejected"))
        } else if r.changed.is_empty() {
            l.tr("remote-check-nothing")
        } else {
            r.changed
                .iter()
                .map(|c| match (&c.label, &c.key) {
                    (Some(label), _) => format!("{} {label}", c.id),
                    (None, Some(key)) => format!("{} {key}", c.id),
                    (None, None) => format!("{} ?", c.id),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let restored = if r.restored { "" } else { " !" };
        let _ = writeln!(out, "  {name:<26} {} -> {}: {result}{restored}", r.from, r.to);
    }
    let args = [
        ("tried", report.rows.len().to_string()),
        ("confirmed", report.confirmed().to_string()),
        ("other", report.unknown().to_string()),
        ("none", report.silent().to_string()),
    ];
    let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let _ = writeln!(out, "{}", l.tr_args("remote-check-summary", &args));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prop(code: u16, current: u8, values: &[u8]) -> PropInfo {
        PropInfo {
            code,
            data_type: 0x0002,
            get_set: 1,
            enabled: 1,
            current: vec![current],
            values: values.iter().map(|v| vec![*v]).collect(),
        }
    }

    #[test]
    fn the_next_offered_value_is_tried() {
        assert_eq!(other_value(&prop(1, 2, &[1, 2, 3])), Some(&[3u8][..]));
        assert_eq!(other_value(&prop(1, 3, &[1, 2, 3])), Some(&[1u8][..]));
        assert_eq!(other_value(&prop(1, 9, &[1, 2])), Some(&[1u8][..]));
        assert_eq!(other_value(&prop(1, 1, &[1])), None);
    }

    #[test]
    fn only_picture_settings_are_tried_unless_asked_and_never_the_connection() {
        let props = [prop(0x5005, 2, &[2, 4]), prop(0xD0C7, 0, &[0, 1]), prop(0xD25A, 0, &[0, 1])];
        let codes =
            |extended| chosen(&props, extended).iter().map(|(p, _)| p.code).collect::<Vec<_>>();
        assert_eq!(codes(false), [0x5005]);
        assert_eq!(codes(true), [0x5005, 0xD0C7]);
    }

    #[test]
    fn a_contribution_lists_each_confirmed_setting_once() {
        let place = |key: Option<&str>| ChangedPlace {
            id: "0x02cf0365".into(),
            key: key.map(Into::into),
            label: None,
        };
        let row = |changed| RemoteRow {
            code: "0x5005".into(),
            name: None,
            from: "0x2".into(),
            to: "0x4".into(),
            changed,
            restored: true,
            error: None,
        };
        let report = RemoteCheck {
            model: "ILCE-7CR".into(),
            firmware: "2.01".into(),
            rows: vec![
                row(vec![place(Some("whiteBalance")), place(None)]),
                row(vec![place(Some("whiteBalance"))]),
            ],
        };
        let text = contribution(&report);
        assert_eq!(text.matches("whiteBalance\tILCE-7CR\t2.01\tremote-ILCE-7CR-2.01-").count(), 1);
        assert!(text.contains("\tanalysis\t"));
    }

    #[test]
    fn records_that_differ_are_found() {
        let a = BTreeMap::from([(1u16, vec![0]), (2, vec![1])]);
        let b = BTreeMap::from([(1u16, vec![0]), (2, vec![2])]);
        assert_eq!(differing(&a, &b), [2]);
    }
}
