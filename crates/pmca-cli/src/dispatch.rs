//! Running a parsed command: the risk gate, the camera check and the dispatch.

use crate::*;

/// Whether `cmd` talks to a camera, and so needs the start-up driver sweep.
pub(crate) fn uses_camera(cmd: &Command) -> bool {
    match cmd {
        Command::Info
        | Command::MassStorage
        | Command::UsageLog { .. }
        | Command::Install { .. }
        | Command::Updatershell { .. }
        | Command::Serviceshell
        | Command::Tweaks { .. }
        | Command::Analyze { .. }
        | Command::AnalyzeGroup { .. }
        | Command::Backup { .. }
        | Command::Fonts { .. }
        | Command::CatalogCheck { file: None, remote: false, .. }
        | Command::Reference { .. }
        | Command::Gps { .. }
        | Command::Wifi { .. }
        | Command::Stream { .. }
        | Command::Firmware { .. } => true,
        Command::Apps { action } => {
            matches!(action, Some(AppsAction::Backup { .. } | AppsAction::Installed { .. }))
        }
        Command::CatalogCheck { file: Some(_), .. }
        | Command::CatalogCheck { remote: true, .. }
        | Command::License { .. }
        | Command::Apk2spk { .. }
        | Command::Spk2apk { .. }
        | Command::Wbi { .. }
        | Command::Privacy
        | Command::PrintBackup { .. }
        | Command::DumpBackup { .. }
        | Command::CompareBackups { .. }
        | Command::PrintUsageLog { .. }
        | Command::PrintCamset { .. }
        | Command::GuessFirmware { .. }
        | Command::XpdChecksum { .. }
        | Command::Photo { .. }
        | Command::Sources { .. }
        | Command::Projects { .. }
        | Command::Driver { .. }
        | Command::Update
        | Command::Files { .. }
        | Command::Luts { .. }
        | Command::Camsets { .. }
        | Command::Keys { .. } => false,
        // Spelled out, so a new plugin action has to decide as well.
        Command::Plugins { action } => match action {
            PluginsAction::List
            | PluginsAction::Inspect { .. }
            | PluginsAction::Install { .. }
            | PluginsAction::Remove { .. }
            | PluginsAction::Run { .. }
            | PluginsAction::Pack { .. }
            | PluginsAction::Keygen { .. }
            | PluginsAction::Available
            | PluginsAction::Names { .. }
            | PluginsAction::Get { .. } => false,
        },
    }
}

/// What `cmd` would change, so the risk gate can ask before it runs; `None`
/// for a command that only reads or stays on this computer.
pub(crate) fn command_gate(cmd: &Command, yes: bool) -> Option<Gate> {
    use pmca_app::risk::Action;
    let gate = |action, warning, confirmed| Gate { action, warning, confirmed, asks_itself: false };
    match cmd {
        Command::Install { allow_non_bitmap_icon: true, .. } => {
            Some(gate(Action::AppInstallUnsafeIcon, Some("apk-icon-non-bitmap-confirm"), yes))
        }
        Command::Install { apk, app, .. } if apk.is_some() || app.is_some() => {
            Some(gate(Action::AppInstall, Some("risk-install-confirm"), yes))
        }
        Command::Updatershell { flash: true, .. } => {
            Some(gate(Action::UpdaterShell, Some("updater-confirm"), yes))
        }
        Command::Serviceshell => Some(gate(Action::ServiceShell, Some("service-warning"), yes)),
        Command::Tweaks { undo: true, confirm, .. } => {
            Some(gate(Action::TweaksUndo, Some("tweaks-undo-confirm"), yes || *confirm))
        }
        Command::Tweaks { enable, disable, set, confirm, whole_image, .. }
            if !(enable.is_empty() && disable.is_empty() && set.is_empty()) =>
        {
            let (action, warning) = if *whole_image {
                (Action::TweaksWholeImage, "tweaks-whole-image-confirm")
            } else {
                (Action::TweaksApply, "tweaks-warning")
            };
            Some(gate(action, Some(warning), yes || *confirm))
        }
        // The analysis asks for its confirmation word itself, at the moment of writing.
        Command::Analyze { write_test, restore, .. } if *write_test || *restore => Some(Gate {
            action: Action::AnalysisWrite,
            warning: None,
            confirmed: false,
            asks_itself: true,
        }),
        Command::Backup { restore: Some(_), .. } => {
            Some(gate(Action::BackupRestore, Some("backup-restore-warning"), yes))
        }
        // The write test asks for its confirmation word itself, at the moment of writing.
        Command::Reference { write, restore, .. } if write.is_some() || *restore => Some(Gate {
            action: Action::ReferenceWrite,
            warning: None,
            confirmed: false,
            asks_itself: true,
        }),
        Command::Fonts { restore: Some(_), confirm } => {
            Some(gate(Action::FontsRestore, Some("fonts-restore-confirm"), yes || *confirm))
        }
        Command::Gps { .. } => Some(gate(Action::GpsUpload, Some("risk-gps-confirm"), yes)),
        Command::Wifi { write: Some(_), .. } => {
            Some(gate(Action::WifiSave, Some("wifi-confirm"), yes))
        }
        Command::Stream { write: Some(_), .. } => {
            Some(gate(Action::StreamSave, Some("stream-confirm"), yes))
        }
        Command::Firmware { restore_version, set_version, .. }
            if *restore_version || set_version.is_some() =>
        {
            Some(gate(Action::FirmwareSetVersion, Some("firmware-set-version-hint"), yes))
        }
        Command::Firmware { flash: true, .. } => {
            Some(gate(Action::FirmwareFlash, Some("firmware-warning"), yes))
        }
        Command::Apps { action: Some(AppsAction::Backup { updater, .. }) } => {
            let action = if *updater { Action::AppBackupUpdater } else { Action::AppBackup };
            Some(gate(
                action,
                Some(if action == Action::AppBackup {
                    "app-backup-service-confirm"
                } else {
                    "app-backup-confirm"
                }),
                yes,
            ))
        }
        Command::Files { action: FilesAction::Delete { permanently: true, .. } } => {
            Some(gate(Action::LibraryDelete, Some("library-delete-permanently-warning"), yes))
        }
        Command::Files { action: FilesAction::Delete { .. } }
        | Command::Files { action: FilesAction::Cleanup { delete: true, .. } } => {
            Some(gate(Action::LibraryDelete, Some("library-delete-warning"), yes))
        }
        Command::Files { action: FilesAction::Accept { .. } } => {
            Some(gate(Action::LibraryAccept, Some("library-accept-warning"), yes))
        }
        Command::Files { action: FilesAction::ToCard { .. } } => {
            Some(gate(Action::CardWrite, Some("card-warning"), yes))
        }
        Command::Luts { action: LutsAction::Write { .. } } => {
            Some(gate(Action::LutWrite, Some("lut-write-warning"), yes))
        }
        Command::Luts { action: LutsAction::Delete { .. } } => {
            Some(gate(Action::LutDelete, Some("lut-delete-warning"), yes))
        }
        Command::Luts { action: LutsAction::Order { .. } } => {
            Some(gate(Action::LutOrder, Some("lut-order-warning"), yes))
        }
        Command::Camsets { action: CamsetsAction::Write { .. } } => {
            Some(gate(Action::CamsetWrite, Some("camset-write-warning"), yes))
        }
        Command::Camsets { action: CamsetsAction::Delete { .. } } => {
            Some(gate(Action::CamsetDelete, Some("camset-delete-warning"), yes))
        }
        _ => None,
    }
}

pub(crate) fn run(
    cmd: &Command,
    yes: bool,
    l: &Localizer,
) -> Result<(), Box<dyn std::error::Error>> {
    // `library:<id|name>` stands for a file of the library wherever a file is read.
    let input = |path: &PathBuf| input_path(l, path);
    let input_opt = |path: &Option<PathBuf>| path.as_ref().map(input).transpose();
    match cmd {
        Command::License { third_party } => {
            license_command(l, *third_party);
        }
        Command::Apk2spk { input, output } => {
            tool_command(
                l,
                ToolRequest::ApkToSpk { input: input.clone(), output: output.clone() },
            )?;
        }
        Command::Spk2apk { input, output } => {
            tool_command(
                l,
                ToolRequest::SpkToApk { input: input.clone(), output: output.clone() },
            )?;
        }
        Command::Wbi { action } => {
            wbi_command(l, action)?;
        }
        Command::PrintBackup { file } => {
            tool_command(l, ToolRequest::PrintBackup { input: input(file)? })?;
        }
        Command::DumpBackup { file, out, include_sensitive } => {
            dump_backup_command(
                l,
                &input(file)?,
                out,
                pmca_app::compare::Privacy::including(*include_sensitive),
            )?;
        }
        Command::CompareBackups {
            files,
            out,
            include,
            only_writable,
            only_named,
            only_fw_named,
            only_switches,
            similar_distance,
            no_auto_noise,
            by_name,
            include_sensitive,
        } => {
            compare_backups_command(
                l,
                &files.iter().map(input).collect::<Result<Vec<_>, _>>()?,
                out.as_deref(),
                include.as_deref(),
                *only_writable,
                *only_named,
                *only_fw_named,
                *only_switches,
                *similar_distance,
                !*no_auto_noise,
                *by_name,
                pmca_app::compare::Privacy::including(*include_sensitive),
            )?;
        }
        Command::Privacy => privacy_command(l),
        Command::PrintUsageLog { file } => {
            tool_command(l, ToolRequest::PrintUsageLog { input: input(file)? })?;
        }
        Command::PrintCamset { file, against, backup } => {
            tool_command(
                l,
                ToolRequest::PrintCamset {
                    input: input(file)?,
                    against: input_opt(against)?,
                    backup: input_opt(backup)?,
                },
            )?;
        }
        Command::GuessFirmware { file } => {
            tool_command(l, ToolRequest::GuessFirmware { input: input(file)? })?;
        }
        Command::XpdChecksum { file } => {
            tool_command(l, ToolRequest::XpdChecksum { input: file.clone() })?;
        }
        Command::Photo { file } => {
            photo_command(l, file)?;
        }
        Command::Info => {
            info_command(l)?;
        }
        Command::MassStorage => {
            let mut sink = |event: pmca_app::ProgressEvent| println!("{}", event.message);
            pmca_app::switch_to_mass_storage(l, &mut sink)?;
        }
        Command::UsageLog { out } => {
            let name = format!("Usagelog_{}.bin", pmca_app::library::stamp());
            let out_spec = out.as_ref();
            let out = out
                .as_ref()
                .map(|p| output_path(l, p, pmca_app::library::Tab::Logs, &name))
                .transpose()?;
            usage_log_command(l, out.as_deref())?;
            if let (Some(spec), Some(path)) = (out_spec, &out)
                && pmca_app::library::is_save_target(spec)
                && path.exists()
            {
                pmca_app::library::saved(path, true)?;
            }
        }
        Command::Updatershell { model, fdat_file, fdat_dir, flash } => {
            let fdat_file = input_opt(fdat_file)?;
            updatershell_command(l, model.as_deref(), fdat_file.as_deref(), fdat_dir, *flash)?;
        }
        Command::Install { apk, app, source, out, cert, allow_non_bitmap_icon } => {
            let apk = input_opt(apk)?;
            install_command(
                l,
                apk.as_deref(),
                app.as_deref(),
                source.as_deref(),
                out.as_deref(),
                cert.as_deref(),
                *allow_non_bitmap_icon,
            )?;
        }
        Command::Apps { action: None | Some(AppsAction::List) } => {
            apps_command(l)?;
        }
        Command::Apps { action: Some(AppsAction::Installed { system }) } => {
            apps_installed_command(l, *system)?;
        }
        Command::Apps {
            action: Some(AppsAction::Backup { out, fdat_dir, packages, updater, keep_settings, .. }),
        } => {
            apps_backup_command(l, out.as_deref(), fdat_dir, packages, *updater, *keep_settings)?;
        }
        Command::Sources { action } => {
            sources_command(l, action)?;
        }
        Command::Projects { action } => {
            projects_command(l, action)?;
        }
        Command::Serviceshell => {
            serviceshell_command(l)?;
        }
        Command::Driver { action } => {
            driver_command(l, action)?;
        }
        Command::Keys { action } => {
            keys_command(l, action)?;
        }
        Command::Plugins { action } => {
            plugins_command(l, action)?;
        }
        Command::Files { action } => {
            files_command(l, action)?;
        }
        Command::Luts { action } => {
            luts_command(l, action)?;
        }
        Command::Camsets { action } => {
            camsets_command(l, action)?;
        }
        Command::Update => {
            update_command(l, yes)?;
        }
        Command::Tweaks { enable, disable, set, accept_caution, undo, whole_image, .. } => {
            let write = match (undo, whole_image) {
                (true, _) => TweakWrite::Undo,
                (_, true) => TweakWrite::WholeImage,
                _ => TweakWrite::Default,
            };
            tweaks_command(l, enable, disable, set, *accept_caution, write)?;
        }
        Command::Analyze { setting, values, write_test, out, observations, restore } => {
            if *restore {
                analyze_restore_command(l)?;
            } else {
                let setting = setting.as_deref().unwrap_or_default();
                analyze_command(
                    l,
                    setting,
                    values,
                    *write_test,
                    out.as_deref(),
                    observations.as_deref(),
                )?;
            }
        }
        Command::AnalyzeGroup { settings, out, observations } => {
            analyze_group_command(l, settings, out.as_deref(), observations.as_deref())?;
        }
        Command::Backup { save, restore, other_camera, .. } => {
            let name = format!("Backup_{}.bin", pmca_app::library::stamp());
            let save_spec = save.as_ref();
            let save = save
                .as_ref()
                .map(|p| output_path(l, p, pmca_app::library::Tab::Backup, &name))
                .transpose()?;
            let restore = input_opt(restore)?;
            backup_command(l, save.as_deref(), restore.as_deref(), *other_camera)?;
            if let (Some(spec), Some(path)) = (save_spec, &save)
                && pmca_app::library::is_save_target(spec)
            {
                pmca_app::library::saved(path, true)?;
            }
        }
        Command::Reference { file, write, value, out, restore } => {
            reference_command(
                l,
                file.as_deref(),
                write.zip(value.as_deref()),
                out.as_deref(),
                *restore,
            )?;
        }
        Command::Fonts { restore, .. } => {
            fonts_command(l, restore.as_deref())?;
        }
        Command::CatalogCheck { remote: true, extended, out, observations, .. } => {
            remote_check_command(l, *extended, out.as_deref(), observations.as_deref())?;
        }
        Command::CatalogCheck { file, firmware, all, out, within_table, .. } => {
            catalog_check_command(
                l,
                file.as_deref(),
                firmware.clone(),
                *all,
                out.as_deref(),
                *within_table,
            )?;
        }
        Command::Gps { file } => {
            gps_command(l, file.as_deref())?;
        }
        Command::Wifi { write, out, multi } => {
            wifi_command(l, write.as_deref(), out.as_deref(), *multi)?;
        }
        Command::Stream { write, out } => {
            stream_command(l, write.as_deref(), out.as_deref())?;
        }
        Command::Firmware { file, flash, reflash, restore_version, set_version, .. } => {
            let file = input_opt(file)?;
            firmware_command(
                l,
                file.as_deref(),
                *flash,
                *reflash,
                *restore_version,
                set_version.as_deref(),
            )?;
        }
    }
    Ok(())
}

/// Run one of the file operations and print what it produced.
///
/// The work itself lives in [`pmca_app::tools`] so that the window can offer
/// the same five operations; all that is left here is deciding where the text
/// goes. The report — a backup dump, a payload offset — is printed after the
/// summary line, because a summary that scrolls off the top of a long dump is
/// no summary at all.
pub(crate) fn tool_command(
    l: &Localizer,
    request: ToolRequest,
) -> Result<(), Box<dyn std::error::Error>> {
    let outcome = pmca_app::tools::run(l, &request)?;
    println!("{}", outcome.message);
    if let Some(report) = outcome.report {
        print!("{report}");
    }
    Ok(())
}

/// Print the acknowledgements, the origin of this port and the license.
///
/// The paragraphs come from the shared catalogue, so this prints what the GUI
/// shows. Lines are left unwrapped: the terminal knows its own width, and
/// breaking the text here would break it in the wrong places for the languages
/// that do not put spaces between words.
///
/// The dependency notices are behind `--third-party` rather than appended,
/// because there are several hundred of them: printed unasked they would push
/// everything above them out of the scrollback, which would hide the licence
/// in the act of showing it.
pub(crate) fn license_command(l: &Localizer, third_party: bool) {
    let about = pmca_app::about::info();

    if third_party {
        print!("{}", about.third_party_text);
        return;
    }

    for section in about.sections {
        println!("{}", l.tr(section.heading));
        for key in section.body {
            println!("  {}", l.tr(key));
        }
        if !section.people.is_empty() {
            println!("  {}", section.people.join(", "));
        }
        println!();
    }

    println!("{}", l.tr("about-license-full"));
    for line in about.license_text.lines() {
        println!("  {line}");
    }
    println!();

    println!("{}", l.tr("about-links-heading"));
    for link in about.links {
        println!("  {}", l.tr(link.label));
        println!("    {}", link.url);
    }
    println!();

    println!("{}", l.tr("about-third-party-heading"));
    println!("  {}", l.tr("about-third-party-body"));
    println!();

    println!("{}: {} ({})", l.tr("about-version"), about.version, about.license);
}

/// Write `value` as pretty JSON to `path`, or to stdout when no path is given.
pub(crate) fn emit_json<T: serde::Serialize>(
    value: &T,
    path: Option<&std::path::Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let json = serde_json::to_string_pretty(value)?;
    match path {
        Some(path) => std::fs::write(path, json)?,
        None => println!("{json}"),
    }
    Ok(())
}

/// Print `label: value` when a value is present, otherwise skip the line.
pub(crate) fn print_field(l: &Localizer, key: &str, value: Option<&str>) {
    if let Some(v) = value
        && !v.is_empty()
    {
        println!("{}: {}", l.tr(key), v);
    }
}
