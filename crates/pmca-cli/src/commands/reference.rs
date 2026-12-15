//! `reference`: check known findings against the connected camera.

use pmca_app::analysis::{Access, ReferenceCheck, ReferenceEntry, ReferenceState};

use crate::*;

/// Read the findings in `file` from the camera; with `write`, then run the
/// write test for one value of one finding.
pub(crate) fn reference_command(
    l: &Localizer,
    file: Option<&std::path::Path>,
    write: Option<(usize, &str)>,
    out: Option<&std::path::Path>,
    restore: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut sink = |event: pmca_app::ProgressEvent| println!("{}", event.message);
    eprintln!("{}", l.tr("usb-mode-advice"));
    if restore {
        println!("{} {}", access_tag(l, Access::Write), l.tr("tweaks-writing"));
        pmca_app::analysis::restore_pending_reference(l, &mut sink)
            .map_err(|e| app_driver_hint(l, e))?;
        return Ok(());
    }
    let Some(file) = file else { return Ok(()) };
    let text = std::fs::read_to_string(file)?;
    let entries = match serde_json::from_str::<Vec<ReferenceEntry>>(&text) {
        Ok(entries) => entries,
        Err(_) => pmca_app::analysis::entries_from_report(l, &text)?,
    };
    let mut check = ReferenceCheck::new(l, entries)?;

    println!("{} {}", access_tag(l, Access::Read), l.tr("tweaks-reading"));
    let state = check.check(l, &mut sink).map_err(|e| app_driver_hint(l, e))?;
    print_reference(l, &state, file);
    save(out, &state)?;

    let Some((number, value)) = write else { return Ok(()) };
    let index = number.checked_sub(1).ok_or_else(|| l.tr("reference-no-finding"))?;
    let entry = state.entries.get(index).ok_or_else(|| l.tr("reference-no-finding"))?;
    let variant = entry
        .variants
        .iter()
        .position(|v| v.label == value)
        .or_else(|| value.parse::<usize>().ok().and_then(|n| n.checked_sub(1)))
        .filter(|&i| i < entry.variants.len())
        .ok_or_else(|| l.tr("reference-no-finding"))?;
    let setting = entry.label.clone();
    let labels: Vec<String> = entry.variants.iter().map(|v| v.label.clone()).collect();

    print_box(&format!(
        "{} {}\n{}",
        access_tag(l, Access::Write),
        l.tr_args("reference-write-confirm", &[("label", &labels[variant]), ("setting", &setting)]),
        l.tr("reference-own-hardware")
    ));
    if !confirm_word(l) {
        println!("{}", l.tr("analysis-write-declined"));
        return Ok(());
    }
    print_box(&l.tr("analysis-do-reconnect"));
    if !wait_enter(l) {
        println!("{}", l.tr("analysis-aborted"));
        return Ok(());
    }
    println!("{} {}", access_tag(l, Access::Write), l.tr("tweaks-writing"));
    check.write(l, &mut sink, index, variant).map_err(|e| app_driver_hint(l, e))?;

    print_box(&l.tr_args("analysis-do-check", &[("setting", &setting)]));
    check.record_menu(&ask_menu(l, &labels));

    print_box(&l.tr("analysis-do-reconnect"));
    // No way out here: the written value has to go back.
    let _ = wait_enter(l);
    println!("{} {}", access_tag(l, Access::Write), l.tr("tweaks-writing"));
    let state = check.restore(l, &mut sink).map_err(|e| app_driver_hint(l, e))?;
    let survived = state.write.as_ref().and_then(|w| w.survived_restart).unwrap_or(false);
    println!("{}", l.tr(if survived { "reference-survived" } else { "reference-not-survived" }));

    print_box(&l.tr_args("analysis-do-check", &[("setting", &setting)]));
    check.record_menu(&ask_menu(l, &labels));
    save(out, &check.state())?;
    Ok(())
}

/// Write the state as JSON to `out`, if one was given.
fn save(out: Option<&std::path::Path>, state: &ReferenceState) -> std::io::Result<()> {
    match out {
        Some(path) => std::fs::write(path, serde_json::to_string_pretty(state)?),
        None => Ok(()),
    }
}

/// The camera and what it holds for each finding.
fn print_reference(l: &Localizer, state: &ReferenceState, file: &std::path::Path) {
    let Some(view) = &state.result else { return };
    let c = &view.camera;
    let firmware = c.firmware.as_deref().map(|f| format!("FW {f}")).unwrap_or_default();
    println!();
    println!("{} {firmware} {}", c.model_name.as_deref().unwrap_or("?"), c.region);
    if !view.full_image {
        println!("{}", l.tr("reference-partial-note"));
    }
    for (n, (r, entry)) in view.results.iter().zip(&state.entries).enumerate() {
        let label = if r.label.is_empty() { l.tr("reference-unnamed") } else { r.label.clone() };
        let text = if !r.present {
            l.tr("reference-absent")
        } else {
            let value = r.hex.clone().unwrap_or_else(|| format!("{} B", r.size.unwrap_or(0)));
            match &r.matches {
                Some(m) => l.tr_args("reference-matches", &[("label", m), ("value", &value)]),
                None => l.tr_arg("reference-present-nomatch", "value", &value),
            }
        };
        println!("{:>3}. {:<12} {label}: {text}", n + 1, r.id);
        if let Some(fw) = &r.fw_name {
            println!("       {}", pmca_app::names::render_fw(fw));
        }
        if r.writable {
            let values: Vec<String> = entry
                .variants
                .iter()
                .enumerate()
                .map(|(i, v)| format!("{} {}", i + 1, v.label))
                .collect();
            let command = format!(
                "pmca-console reference {} --write {} --value <{}>",
                file.display(),
                n + 1,
                values.join(" | ")
            );
            println!("       {}", l.tr_arg("reference-cli-writable", "command", &command));
        } else if let Some(why) = &r.write_refusal {
            println!("       {}", l.tr(&format!("reference-write-{why}")));
        }
    }
}
