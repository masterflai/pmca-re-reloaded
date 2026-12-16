//! Findings in the settings catalogue's formats, ready to send in.
//!
//! A check or an analysis shows which places belong to a setting on one
//! camera. Where the catalogue already settles that place, the finding is one
//! more observation behind it (`confirmed.tsv`); where the place is only
//! assumed or seen on other firmware versions, it becomes a place of its own
//! for this model and version (`locations.tsv`). Places the catalogue does not
//! know are listed as comments, for whoever adds the setting.

use std::collections::BTreeSet;

use pmca_platform::catalog::{self, CameraKey};

/// What a run found, before it is put in the catalogue's formats.
pub(crate) struct Finding<'a> {
    /// Prefix of the observation's record id, e.g. `remote`.
    pub kind: &'a str,
    /// The camera, as the catalogue tells cameras apart.
    pub camera: &'a CameraKey,
    /// Where it is documented, for the observation row.
    pub source: &'a str,
    /// What was seen, in English, for the observation row.
    pub text: &'a str,
    /// Properties the run showed belonging to a setting.
    pub ids: &'a [u32],
    /// One line per place the catalogue does not know.
    pub notes: &'a [String],
}

/// The finding as rows of the catalogue's files, dated today.
pub(crate) fn render(finding: &Finding<'_>) -> String {
    let stamp = crate::analysis::report::timestamp();
    let date = stamp.get(..10).unwrap_or(&stamp);
    render_on(finding, date)
}

fn render_on(finding: &Finding<'_>, date: &str) -> String {
    let camera = finding.camera;
    let model = camera.model.as_deref().unwrap_or("?");
    let firmware = camera.firmware.as_deref().unwrap_or("");
    let record = match firmware {
        "" => format!("{}-{model}-{date}", finding.kind),
        f => format!("{}-{model}-{f}-{date}", finding.kind),
    };
    let range = match firmware {
        "" => String::new(),
        f => format!("{f}..{f}"),
    };

    let c = catalog::catalog();
    let mut seen = BTreeSet::new();
    let mut confirmed = BTreeSet::new();
    let mut located = Vec::new();
    for &id in finding.ids {
        let Some(r) = c.at(id, camera) else { continue };
        let l = r.location;
        if !seen.insert((l.key.clone(), l.id)) {
            continue;
        }
        if r.doubt.is_none() {
            confirmed.insert(l.key.clone());
        } else {
            let memory_set = l.memory_set.map(|m| format!("{m:#010x}")).unwrap_or_default();
            located.push(format!(
                "{}\t{:#010x}\t{}\t{}\tmodels:{model}\t{range}\t\t{memory_set}\t{record}",
                l.key, l.id, l.count, l.part_size
            ));
        }
    }

    let mut out = format!(
        "# observations.tsv\n{record}\t{model}\t{firmware}\t{date}\tanalysis\t{}\t{}\n",
        finding.source, finding.text
    );
    if !confirmed.is_empty() {
        out.push_str("# confirmed.tsv\n");
        for key in confirmed {
            out.push_str(&format!("{key}\t{model}\t{firmware}\t{record}\n"));
        }
    }
    if !located.is_empty() {
        out.push_str("# locations.tsv\n");
        for row in located {
            out.push_str(&row);
            out.push('\n');
        }
    }
    if !finding.notes.is_empty() {
        out.push_str("# not in the catalogue\n");
        for note in finding.notes {
            out.push_str(&format!("# {note}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(model: &str, firmware: Option<&str>) -> CameraKey {
        CameraKey {
            model: Some(model.into()),
            firmware: firmware.map(Into::into),
            build: None,
            platform: None,
        }
    }

    #[test]
    fn a_settled_place_is_confirmed_once() {
        let camera = camera("ILCE-7CR", Some("2.01"));
        let finding = Finding {
            kind: "remote",
            camera: &camera,
            source: "s",
            text: "t",
            ids: &[0x02cf_0365, 0x02cf_0365],
            notes: &[],
        };
        let text = render_on(&finding, "2026-12-16");
        assert!(text.contains(
            "remote-ILCE-7CR-2.01-2026-12-16\tILCE-7CR\t2.01\t2026-12-16\tanalysis\ts\tt\n"
        ));
        assert_eq!(
            text.matches("whiteBalance\tILCE-7CR\t2.01\tremote-ILCE-7CR-2.01-2026-12-16\n").count(),
            1
        );
        assert!(!text.contains("# locations.tsv"));
    }

    #[test]
    fn a_place_seen_on_other_firmware_becomes_one_for_this_version() {
        let camera = camera("ILCE-7CR", Some("9.99"));
        let finding = Finding {
            kind: "analysis",
            camera: &camera,
            source: "s",
            text: "t",
            ids: &[0x02cf_0365],
            notes: &["0x02cf9999 size 1: A=00, B=01".into()],
        };
        let text = render_on(&finding, "2026-12-16");
        assert!(text.contains(
            "# locations.tsv\nwhiteBalance\t0x02cf0365\t1\t1\tmodels:ILCE-7CR\t9.99..9.99\t\t"
        ));
        assert!(text.contains("# not in the catalogue\n# 0x02cf9999 size 1: A=00, B=01\n"));
        assert!(!text.contains("# confirmed.tsv"));
    }
}
