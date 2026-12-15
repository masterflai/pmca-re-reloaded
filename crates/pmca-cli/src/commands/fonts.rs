//! `fonts`: check the Chinese menu fonts of the camera, or put missing ones back.

use crate::*;

/// Show what is on the camera; with `restore`, first write the missing files
/// from that folder.
pub(crate) fn fonts_command(
    l: &Localizer,
    restore: Option<&std::path::Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut sink = |event: pmca_app::ProgressEvent| println!("{}", event.message);
    eprintln!("{}", l.tr("usb-mode-advice"));
    let report = match restore {
        Some(dir) => pmca_app::fonts::restore(l, &mut sink, dir),
        None => pmca_app::fonts::inspect(l, &mut sink),
    }
    .map_err(|e| app_driver_hint(l, e))?;

    if !report.layout_known {
        println!("{}", l.tr("fonts-layout-unknown"));
        return Ok(());
    }
    for file in &report.files {
        let key = match file.state {
            pmca_app::fonts::FontState::Missing => "fonts-state-missing",
            pmca_app::fonts::FontState::Official => "fonts-state-official",
            pmca_app::fonts::FontState::Other { .. } => "fonts-state-other",
        };
        println!("{}", l.tr_arg(key, "name", &file.name));
    }
    if restore.is_some() {
        println!("{}", l.tr_arg("fonts-restored", "count", &report.written.len().to_string()));
    }
    println!(
        "{}",
        l.tr(if report.chinese_present() {
            "fonts-chinese-ready"
        } else {
            "fonts-chinese-not-ready"
        })
    );
    Ok(())
}
