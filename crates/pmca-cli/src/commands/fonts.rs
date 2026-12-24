//! `fonts`: check the Chinese menu fonts of the camera, or put missing ones back.
//! `catalog-check`: check the settings catalogue against a camera.

use crate::*;

/// Check the catalogue through the remote interface of the connected camera.
pub(crate) fn remote_check_command(
    l: &Localizer,
    extended: bool,
    out: Option<&std::path::Path>,
    observations: Option<&std::path::Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut sink = |event: pmca_app::ProgressEvent| println!("{}", event.message);
    println!("{}", l.tr("remote-check-running"));
    let report = pmca_app::remote_check::run(l, &mut sink, extended)?;
    print!("{}", pmca_app::remote_check::report_text(l, &report));
    if let Some(out) = out {
        std::fs::write(out, serde_json::to_vec_pretty(&report)?)?;
    }
    if let Some(path) = observations {
        std::fs::write(path, pmca_app::remote_check::contribution(&report))?;
    }
    Ok(())
}

/// Check the catalogue against the connected camera or a backup file.
pub(crate) fn catalog_check_command(
    l: &Localizer,
    file: Option<&std::path::Path>,
    firmware: Option<String>,
    all: bool,
    out: Option<&std::path::Path>,
    within_table: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let report = match file {
        Some(path) => pmca_app::catalog_check::check_image_with_bounds(
            &std::fs::read(path)?,
            firmware,
            None,
            within_table,
        )?,
        None => {
            let mut sink = |event: pmca_app::ProgressEvent| println!("{}", event.message);
            eprintln!("{}", l.tr("usb-mode-advice"));
            pmca_app::catalog_check::check_camera(l, &mut sink)
                .map_err(|e| app_driver_hint(l, e))?
        }
    };
    print!("{}", pmca_app::catalog_check::report_text(l, &report, all));
    if let Some(out) = out {
        std::fs::write(out, serde_json::to_vec_pretty(&report)?)?;
    }
    Ok(())
}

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
