//! Group analysis: several menu settings in one run, each switched between
//! two values, matched to their places by the pattern they change in.
//!
//! The snapshots are read as in [`super::AnalysisRun`]; which property
//! belongs to which setting is decided by [`pmca_platform::analysis::group`].
//! Reading only: a group run never writes.

use std::path::PathBuf;

use pmca_i18n::Localizer;
use pmca_platform::analysis::group::{self as plan, Plan};
use pmca_platform::analysis::{MAX_WRITE_SIZE, Snapshot};
use pmca_platform::{BackupPatch, Settings};
use serde::Serialize;

use super::report::{hex, report_dir, timestamp};
use super::run::Service;
use crate::dto::{ProgressEvent, ProgressKind};
use crate::{Error, ProgressSink, Result, direct};

/// Identifies the report format; bumped when a field changes meaning.
pub const GROUP_REPORT_SCHEMA: &str = "pmca-group-analysis/1";

pub use pmca_platform::analysis::group::MAX_SETTINGS;

/// One setting of a group run and the two values it is switched between.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSetting {
    /// The menu setting, as the camera names it.
    pub name: String,
    /// The value the menu shows at the start.
    pub first: String,
    /// The value it is switched to.
    pub second: String,
}

impl GroupSetting {
    /// `Name=first,second`, as the console takes it.
    #[must_use]
    pub fn parse(spec: &str) -> Option<Self> {
        let (name, values) = spec.split_once('=')?;
        let (first, second) = values.split_once(',')?;
        let (name, first, second) = (name.trim(), first.trim(), second.trim());
        let valid = !name.is_empty() && !first.is_empty() && !second.is_empty();
        (valid && first != second && !second.contains(',')).then(|| Self {
            name: name.into(),
            first: first.into(),
            second: second.into(),
        })
    }
}

/// One setting to change before a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupChange {
    /// The menu setting.
    pub setting: String,
    /// The value to set it to.
    pub value: String,
}

/// A place that followed one setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupPlace {
    /// Property id, `0x` and eight hex digits.
    pub id: String,
    /// Size in bytes.
    pub size: usize,
    /// The value at the first and at the second menu value, for small values.
    pub first: Option<String>,
    /// See `first`.
    pub second: Option<String>,
    /// One value at the first and one at the second menu value throughout.
    pub consistent: bool,
    /// The catalogue's setting at this place for this camera, if any.
    pub catalog: Option<String>,
}

/// What one setting of the group showed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupResult {
    /// The menu setting.
    pub setting: String,
    /// The places that followed it.
    pub places: Vec<GroupPlace>,
}

/// A place that changed in a pattern no setting has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupUnmatched {
    /// Property id.
    pub id: String,
    /// Settings likely switched wrongly before one snapshot (counted from 1),
    /// which would explain the pattern.
    pub hints: Vec<GroupHint>,
    /// Settings the place seems to follow together.
    pub shared: Vec<String>,
    /// The value in every snapshot, for small values.
    pub values: Vec<String>,
}

/// See [`GroupUnmatched::hints`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupHint {
    /// The setting.
    pub setting: String,
    /// The snapshot, counted from 1.
    pub snapshot: usize,
}

/// The comparison of a complete group run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    /// Properties present in every snapshot.
    pub compared: usize,
    /// One entry per setting, in the order given.
    pub settings: Vec<GroupResult>,
    /// Places that followed the menu in no setting's pattern.
    pub unmatched: Vec<GroupUnmatched>,
    /// Places that changed and did not return.
    pub running: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupReport<'a> {
    schema: &'static str,
    started: &'a str,
    model: Option<&'a str>,
    firmware: Option<&'a str>,
    settings: &'a [GroupSetting],
    codes: &'a [u32],
    snapshots_taken: usize,
    result: Option<GroupView>,
}

/// One group run, from the first snapshot to the report.
pub struct GroupRun {
    settings: Vec<GroupSetting>,
    plan: Plan,
    started: String,
    snapshots: Vec<Snapshot>,
    key: Option<String>,
    camera: pmca_platform::catalog::CameraKey,
    saved: Option<PathBuf>,
}

impl GroupRun {
    /// Start a run. Every setting must show its first value now.
    pub fn new(l: &Localizer, settings: Vec<GroupSetting>) -> Result<Self> {
        let names_distinct = settings
            .iter()
            .enumerate()
            .all(|(i, s)| settings[..i].iter().all(|t| t.name != s.name));
        let plan = Plan::new(settings.len()).filter(|_| names_distinct).ok_or_else(|| {
            Error::Operation(l.tr_arg(
                "group-invalid-settings",
                "max",
                plan::MAX_SETTINGS.to_string().as_str(),
            ))
        })?;
        Ok(Self {
            settings,
            plan,
            started: timestamp(),
            snapshots: Vec::new(),
            key: None,
            camera: pmca_platform::catalog::CameraKey::default(),
            saved: None,
        })
    }

    /// The settings of the run.
    #[must_use]
    pub fn settings(&self) -> &[GroupSetting] {
        &self.settings
    }

    /// How many snapshots the run takes.
    #[must_use]
    pub fn total(&self) -> usize {
        self.plan.snapshots()
    }

    /// How many snapshots have been taken.
    #[must_use]
    pub fn taken(&self) -> usize {
        self.snapshots.len()
    }

    /// Whether every snapshot has been taken.
    #[must_use]
    pub fn complete(&self) -> bool {
        self.taken() == self.total()
    }

    /// What to change on the camera before the next snapshot; empty before
    /// the first, where every setting is at its first value already.
    #[must_use]
    pub fn changes(&self) -> Vec<GroupChange> {
        self.changes_before(self.taken())
    }

    fn changes_before(&self, snapshot: usize) -> Vec<GroupChange> {
        self.plan
            .changes(snapshot)
            .into_iter()
            .map(|(i, second)| {
                let s = &self.settings[i];
                GroupChange {
                    setting: s.name.clone(),
                    value: if second { s.second.clone() } else { s.first.clone() },
                }
            })
            .collect()
    }

    /// Read the next snapshot in a service session of its own, which ends
    /// before this returns.
    pub fn take_snapshot(&mut self, l: &Localizer, sink: &mut dyn ProgressSink) -> Result<()> {
        if self.complete() {
            return Err(Error::Operation(l.tr("analysis-already-complete")));
        }
        let firmware = if self.snapshots.is_empty() {
            crate::camera_info().ok().and_then(|c| c.firmware)
        } else {
            None
        };
        let image = {
            let mut cam = Service::open(l, sink)?;
            sink.emit(ProgressEvent::step(ProgressKind::Info, l.tr("tweaks-reading")));
            cam.0.get_backup_preset_data(true).map_err(|e| {
                Error::Operation(l.tr_arg("tweaks-full-read-failed", "detail", &e.to_string()))
            })?
        };
        self.add_image(l, &image, firmware)?;
        sink.emit(ProgressEvent::step(ProgressKind::Done, l.tr("analysis-snapshot-done")));
        Ok(())
    }

    /// Everything [`Self::take_snapshot`] does after the image is read.
    pub(crate) fn add_image(
        &mut self,
        l: &Localizer,
        image: &[u8],
        firmware: Option<String>,
    ) -> Result<()> {
        let snapshot = Snapshot::parse(self.taken().to_string(), image)
            .map_err(|e| Error::Operation(e.to_string()))?;
        let mut patch =
            BackupPatch::new(image.to_vec()).map_err(|e| Error::Operation(e.to_string()))?;
        let key = direct::camera_key(&patch);
        match &self.key {
            Some(first) if *first != key => {
                return Err(Error::Operation(l.tr("analysis-other-camera")));
            }
            Some(_) => {}
            None => {
                let platform = Settings::camera(&patch)
                    .model
                    .as_deref()
                    .and_then(crate::devices::arch_of)
                    .map(String::from);
                patch.set_camera(firmware, platform);
                self.camera = Settings::camera(&patch).clone();
                self.key = Some(key);
            }
        }
        self.snapshots.push(snapshot);
        Ok(())
    }

    /// Compare the snapshots; `None` until every one is taken.
    #[must_use]
    pub fn evaluate(&self) -> Option<GroupView> {
        if !self.complete() {
            return None;
        }
        let eval = plan::evaluate(&self.plan, &self.snapshots);
        let catalog = pmca_platform::catalog::catalog();
        let place = |c: &pmca_platform::analysis::Candidate| {
            let small = c.size() <= MAX_WRITE_SIZE;
            let second = c.values[1..c.values.len() - 1].iter().find(|v| **v != c.values[0]);
            GroupPlace {
                id: format!("{:#010x}", c.id),
                size: c.size(),
                first: small.then(|| hex(&c.values[0])),
                second: second.filter(|_| small).map(|v| hex(v)),
                consistent: c.consistent,
                catalog: catalog.at(c.id, &self.camera).map(|r| r.location.key.clone()),
            }
        };
        let settings = self
            .settings
            .iter()
            .enumerate()
            .map(|(i, s)| GroupResult {
                setting: s.name.clone(),
                places: eval
                    .assigned
                    .iter()
                    .filter(|a| a.setting == i)
                    .map(|a| place(&a.candidate))
                    .collect(),
            })
            .collect();
        let unmatched = eval
            .unmatched
            .iter()
            .map(|u| GroupUnmatched {
                id: format!("{:#010x}", u.candidate.id),
                hints: u
                    .near
                    .iter()
                    .map(|&(i, s)| GroupHint {
                        setting: self.settings[i].name.clone(),
                        snapshot: s + 1,
                    })
                    .collect(),
                shared: u.shared.iter().map(|&i| self.settings[i].name.clone()).collect(),
                values: if u.candidate.size() <= MAX_WRITE_SIZE {
                    u.candidate.values.iter().map(|v| hex(v)).collect()
                } else {
                    Vec::new()
                },
            })
            .collect();
        Some(GroupView {
            compared: eval.compared,
            settings,
            unmatched,
            running: eval.running.len(),
        })
    }

    /// The consistent places of every setting in the catalogue's formats,
    /// ready to contribute, under one observation for the whole run; `None`
    /// until every snapshot is taken.
    #[must_use]
    pub fn contribution(&self) -> Option<String> {
        let view = self.evaluate()?;
        let mut ids = Vec::new();
        let mut notes = Vec::new();
        let mut found = Vec::new();
        for result in &view.settings {
            let places: Vec<&GroupPlace> = result.places.iter().filter(|p| p.consistent).collect();
            if places.is_empty() {
                continue;
            }
            found.push(result.setting.as_str());
            ids.extend(
                places
                    .iter()
                    .filter_map(|p| u32::from_str_radix(p.id.trim_start_matches("0x"), 16).ok()),
            );
            let setting = self.settings.iter().find(|s| s.name == result.setting);
            notes.extend(places.iter().filter(|p| p.catalog.is_none()).map(|p| {
                let values = match (setting, &p.first, &p.second) {
                    (Some(s), Some(a), Some(b)) => format!("{}={a}, {}={b}", s.first, s.second),
                    _ => "too large to list".to_string(),
                };
                format!("{} size {} ({}): {values}", p.id, p.size, result.setting)
            }));
        }
        if ids.is_empty() {
            return Some(String::new());
        }
        let source = format!("group analysis: {}", found.join(", "));
        Some(crate::contribution::render(&crate::contribution::Finding {
            kind: "group",
            camera: &self.camera,
            source: &source,
            text: "Each setting was switched between two menu values together with the others; each value changed in exactly the snapshots its setting was switched in, and came back with it.",
            ids: &ids,
            notes: &notes,
        }))
    }

    /// The report as pretty-printed JSON. Like the function analysis's, it
    /// holds no serial number and no image, only the places that followed.
    pub fn report_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(&GroupReport {
            schema: GROUP_REPORT_SCHEMA,
            started: &self.started,
            model: self.camera.model.as_deref(),
            firmware: self.camera.firmware.as_deref(),
            settings: &self.settings,
            codes: &self.plan.codes,
            snapshots_taken: self.taken(),
            result: self.evaluate(),
        })?)
    }

    /// Save the report in the user's data folder, overwriting this run's
    /// earlier copy. Returns the path.
    pub fn save_report(&mut self) -> Result<PathBuf> {
        let path = match &self.saved {
            Some(path) => path.clone(),
            None => {
                let dir = report_dir()
                    .ok_or_else(|| Error::Io(std::io::Error::other("no user data folder")))?;
                std::fs::create_dir_all(&dir)?;
                let model: String = self
                    .camera
                    .model
                    .as_deref()
                    .unwrap_or("camera")
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
                    .collect();
                let stamp: String = self.started.chars().filter(char::is_ascii_digit).collect();
                dir.join(format!("{model}-group-{stamp}.json"))
            }
        };
        std::fs::write(&path, self.report_json()?)?;
        self.saved = Some(path.clone());
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l() -> Localizer {
        Localizer::new("en-US")
    }

    #[test]
    fn a_setting_is_given_as_name_and_two_values() {
        let s = GroupSetting::parse(" White balance = Auto , Daylight ").unwrap();
        assert_eq!(
            (s.name.as_str(), s.first.as_str(), s.second.as_str()),
            ("White balance", "Auto", "Daylight")
        );
        assert!(GroupSetting::parse("Grid=Off").is_none());
        assert!(GroupSetting::parse("Grid=Off,Off").is_none());
        assert!(GroupSetting::parse("Grid=Off,3x3,6x4").is_none());
        assert!(GroupSetting::parse("=Off,On").is_none());
    }

    #[test]
    fn a_run_needs_distinct_settings_within_the_limit() {
        let s = |n: &str| GroupSetting::parse(&format!("{n}=a,b")).unwrap();
        assert!(GroupRun::new(&l(), vec![s("A"), s("B")]).is_ok());
        assert!(GroupRun::new(&l(), vec![s("A"), s("A")]).is_err());
        assert!(GroupRun::new(&l(), Vec::new()).is_err());
        let many = (0..=plan::MAX_SETTINGS).map(|i| s(&i.to_string())).collect();
        assert!(GroupRun::new(&l(), many).is_err());
    }

    #[test]
    fn the_changes_before_each_snapshot_follow_the_plan_and_return_at_the_end() {
        let s = |n: &str| GroupSetting::parse(&format!("{n}=off,on")).unwrap();
        let run = GroupRun::new(&l(), vec![s("A"), s("B"), s("C")]).unwrap();
        assert!(run.changes().is_empty());
        let mut on = std::collections::BTreeSet::new();
        for snapshot in 0..run.total() {
            for c in run.changes_before(snapshot) {
                if c.value == "on" {
                    assert!(on.insert(c.setting));
                } else {
                    assert!(on.remove(&c.setting));
                }
            }
        }
        assert!(on.is_empty(), "every setting is back at its first value");
    }

    #[test]
    fn a_complete_run_names_each_place_and_contributes_it() {
        let l = l();
        let settings = ["File format=JPEG,RAW", "Grid=Off,On", "Peaking=Off,On"]
            .map(|s| GroupSetting::parse(s).unwrap())
            .to_vec();
        let mut run = GroupRun::new(&l, settings).unwrap();
        assert!(run.evaluate().is_none() && run.contribution().is_none());
        let ids = [0x0107_0013, 0x0002_0001, 0x0002_0002];
        for s in 0..run.total() {
            let on = |i: usize| [u8::from(run.plan.second(i, s))];
            let (a, b, c) = (on(0), on(1), on(2));
            let counter = [u8::try_from(s).unwrap()];
            let image = super::super::tests::image(&[
                (0x003e_0005, 0x01, b"ILCE-6000\0\0\0\0\0\0\0"),
                (ids[0], 0x40, &a),
                (ids[1], 0x40, &b),
                (ids[2], 0x40, &c),
                (0x0002_0003, 0x40, &counter),
            ]);
            run.add_image(&l, &image, None).unwrap();
        }
        let view = run.evaluate().unwrap();
        let found: Vec<(&str, Vec<&str>)> = view
            .settings
            .iter()
            .map(|r| (r.setting.as_str(), r.places.iter().map(|p| p.id.as_str()).collect()))
            .collect();
        assert_eq!(
            found,
            vec![
                ("File format", vec!["0x01070013"]),
                ("Grid", vec!["0x00020001"]),
                ("Peaking", vec!["0x00020002"])
            ]
        );
        assert_eq!(view.settings[0].places[0].catalog.as_deref(), Some("fileFormat"));
        assert_eq!((view.running, view.unmatched.len()), (1, 0));

        let text = run.contribution().unwrap();
        assert!(text.contains("# confirmed.tsv\nfileFormat\tILCE-6000\t\tgroup-ILCE-6000-"));
        assert!(text.contains("# 0x00020001 size 1 (Grid): Off=00, On=01\n"));
        // One observation for the whole run, so its record id is unique.
        assert_eq!(text.matches("# observations.tsv").count(), 1);
        assert!(text.contains("\tgroup analysis: File format, Grid, Peaking\t"));
        assert!(run.report_json().unwrap().contains(GROUP_REPORT_SCHEMA));
    }
}
