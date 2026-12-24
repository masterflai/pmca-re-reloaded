//! Checking the settings catalogue against one camera (check level 1).
//!
//! Read-only and automatic: for every place the catalogue gives for this
//! model, the backup image must hold the property, with the size the place
//! says, its factory value where the catalogue knows one, and a value the
//! setting can take. It does not show what a setting does — that needs the
//! setting changed and watched — but it shows at once whether the catalogue's
//! places fit this camera and firmware at all.

use pmca_core::backup::BackupFile;
use pmca_i18n::Localizer;
use pmca_platform::catalog::{self, CameraKey, Doubt, Kind, Location, Setting};
use serde::{Deserialize, Serialize};

use crate::{Error, ProgressEvent, ProgressKind, ProgressSink, Result};

/// How one place fared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "CatalogCheckOutcome"))]
pub enum Outcome {
    /// Present, of the right size, factory and current value plausible.
    Consistent,
    /// The camera holds no such property.
    Missing,
    /// The property has another size.
    WrongSize,
    /// The factory value differs from the one the catalogue records.
    FactoryDiffers,
    /// The current value is none the setting can take.
    OutOfRange,
}

/// One place of the catalogue, checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "CatalogCheckRow"))]
pub struct CheckRow {
    /// The setting's key.
    pub key: String,
    /// Its English label, where it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub label: Option<String>,
    /// The first property id, as hex.
    pub id: String,
    /// The result.
    pub outcome: Outcome,
    /// Why the place is not settled for this camera, if it is not
    /// (`notTried`, `firmwareUnknown`, `firmwareOutside`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub doubt: Option<String>,
}

/// The result of checking the catalogue against one camera.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "CatalogCheck"))]
pub struct CatalogCheck {
    /// The model the image says it is.
    pub model: Option<String>,
    /// The firmware version, where it could be told.
    pub firmware: Option<String>,
    /// Places checked: those the catalogue gives for this model or its
    /// platform. Places meant for every camera are left out; they are checked
    /// wherever a tweak uses them.
    pub rows: Vec<CheckRow>,
    /// How many fit.
    pub consistent: usize,
    /// How many did not.
    pub failed: usize,
}

fn doubt_token(d: Doubt) -> &'static str {
    match d {
        Doubt::NotTried => "notTried",
        Doubt::FirmwareUnknown => "firmwareUnknown",
        Doubt::FirmwareOutside => "firmwareOutside",
    }
}

/// The stored value as a little-endian unsigned number, for sizes up to 8.
fn number(data: &[u8]) -> Option<u64> {
    (1..=8).contains(&data.len()).then(|| {
        let mut b = [0u8; 8];
        b[..data.len()].copy_from_slice(data);
        u64::from_le_bytes(b)
    })
}

/// Whether `data` is a value `setting` can take, where that is known.
fn in_range(setting: &Setting, data: &[u8]) -> bool {
    match setting.kind {
        Kind::Choice => number(data).is_none_or(|v| setting.values.contains_key(&v)),
        Kind::Flag => matches!(data, [0] | [1]),
        _ => true,
    }
}

fn check_place(file: &BackupFile<&[u8]>, setting: &Setting, l: &Location) -> Outcome {
    let mut value = Vec::with_capacity(l.count as usize * l.part_size);
    let mut factory = Vec::new();
    for id in l.ids() {
        let Ok(p) = file.get_property(id) else { return Outcome::Missing };
        if p.data.len() != l.part_size {
            return Outcome::WrongSize;
        }
        value.extend_from_slice(&p.data);
        if let Some(reset) = p.reset_data {
            factory.extend_from_slice(&reset);
        }
    }
    if l.factory.as_ref().is_some_and(|f| factory.len() == f.len() && factory != *f) {
        return Outcome::FactoryDiffers;
    }
    if !in_range(setting, &value) {
        return Outcome::OutOfRange;
    }
    Outcome::Consistent
}

/// Check the catalogue's places for the camera `image` comes from.
///
/// `firmware` and `platform` are what the caller knows beyond the image; where
/// a place holds for some firmware versions only, an unknown version is
/// reported as a doubt, not as a failure.
pub fn check_image(
    image: &[u8],
    firmware: Option<String>,
    platform: Option<String>,
) -> Result<CatalogCheck> {
    check_image_with_bounds(image, firmware, platform, false)
}

fn outside_table(id: u32, count: u32, slots: u16) -> bool {
    (id & 0xffff).saturating_add(count) > u32::from(slots)
}

/// Optionally omit untried locations extending beyond a declared subsystem table.
pub fn check_image_with_bounds(
    image: &[u8],
    firmware: Option<String>,
    platform: Option<String>,
    within_table: bool,
) -> Result<CatalogCheck> {
    let file = BackupFile::new(image).map_err(|e| Error::Operation(e.to_string()))?;
    let patch = pmca_platform::BackupPatch::new(image.to_vec())
        .map_err(|e| Error::Operation(e.to_string()))?;
    let model = pmca_platform::Settings::camera(&patch).model.clone();
    // Without a version from the camera, the image's build string tells it.
    let firmware = firmware.or_else(|| pmca_platform::Settings::camera(&patch).firmware.clone());
    let platform =
        platform.or_else(|| model.as_deref().and_then(crate::devices::arch_of).map(String::from));
    let camera =
        CameraKey { model: model.clone(), firmware: firmware.clone(), build: None, platform };
    let c = catalog::catalog();
    let mut rows = Vec::new();
    for setting in c.settings.values() {
        let Some(r) = c.resolve(&setting.key, &camera) else { continue };
        if matches!(r.location.scope, catalog::Scope::All) {
            continue;
        }
        if within_table && r.doubt == Some(Doubt::NotTried) {
            let subsystem = r.location.id >> 16;
            if subsystem < file.num_subsystems() {
                let slots =
                    file.subsystem_slots(subsystem).map_err(|e| Error::Operation(e.to_string()))?;
                if outside_table(r.location.id, r.location.count, slots) {
                    continue;
                }
            }
        }
        rows.push(CheckRow {
            key: setting.key.clone(),
            label: setting.label.clone(),
            id: format!("{:#010x}", r.location.id),
            outcome: check_place(&file, setting, r.location),
            doubt: r.doubt.map(|d| doubt_token(d).to_string()),
        });
    }
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    let consistent = rows.iter().filter(|r| r.outcome == Outcome::Consistent).count();
    Ok(CatalogCheck { model, firmware, failed: rows.len() - consistent, consistent, rows })
}

/// Read the connected camera's settings and check the catalogue against them.
pub fn check_camera(l: &Localizer, sink: &mut dyn ProgressSink) -> Result<CatalogCheck> {
    let (image, firmware) = crate::tweaks::read_image_and_firmware(l, sink)?;
    sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr("catalog-check-running")));
    let report = check_image(&image, firmware, None)?;
    sink.emit(ProgressEvent::step(ProgressKind::Done, l.tr("catalog-check-done")));
    Ok(report)
}

/// The report as text: a summary, then every place that did not fit, or every
/// place with `all`.
#[must_use]
pub fn report_text(l: &Localizer, report: &CatalogCheck, all: bool) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let model = report.model.as_deref().unwrap_or("?");
    let firmware = report.firmware.as_deref().unwrap_or("?");
    let _ = writeln!(out, "{model} FW {firmware}");
    let args = [
        ("total", report.rows.len().to_string()),
        ("consistent", report.consistent.to_string()),
        ("failed", report.failed.to_string()),
    ];
    let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let _ = writeln!(out, "{}", l.tr_args("catalog-check-summary", &args));
    for r in report.rows.iter().filter(|r| all || r.outcome != Outcome::Consistent) {
        let outcome = l.tr(match r.outcome {
            Outcome::Consistent => "catalog-check-consistent",
            Outcome::Missing => "catalog-check-missing",
            Outcome::WrongSize => "catalog-check-wrong-size",
            Outcome::FactoryDiffers => "catalog-check-factory-differs",
            Outcome::OutOfRange => "catalog-check-out-of-range",
        });
        let english;
        let label = match r.label.as_deref() {
            Some(label) => label,
            None => {
                english = crate::names::setting_label(&r.key);
                &english
            }
        };
        let doubt = r.doubt.as_deref().map(|d| format!(" ({d})")).unwrap_or_default();
        let _ = writeln!(out, "  {} {:<34} {outcome}{doubt}", r.id, label);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_bounds_cover_the_entire_location() {
        assert!(!outside_table(0x0107_0003, 1, 4));
        assert!(outside_table(0x0107_0004, 1, 4));
        assert!(outside_table(0x0107_0003, 2, 4));
        assert!(!outside_table(0x0107_0003, 2, 5));
        assert!(outside_table(0x0107_0000, 1, 0));
    }

    #[test]
    fn values_are_checked_against_what_the_setting_can_take() {
        let choice = |values: &[u64]| Setting {
            key: "x".into(),
            category: "c".into(),
            kind: Kind::Choice,
            sensitive: None,
            values: values.iter().map(|v| (*v, format!("v{v}"))).collect(),
            label: None,
        };
        assert!(in_range(&choice(&[0, 2]), &[2]));
        assert!(!in_range(&choice(&[0, 2]), &[1]));
        assert!(in_range(&choice(&[0, 0x0102]), &[2, 1]));
        let flag = Setting { kind: Kind::Flag, ..choice(&[]) };
        assert!(in_range(&flag, &[1]));
        assert!(!in_range(&flag, &[2]));
    }
}
