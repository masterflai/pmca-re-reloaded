//! `info`, `usage-log`, `install` and `apps`.

use crate::*;

/// Import or report the Sony-derived key material.
pub(crate) fn keys_command(
    l: &Localizer,
    action: &KeysAction,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        KeysAction::Status => print_key_status(l, &pmca_app::keys::status()),
        KeysAction::Import { url } => {
            let mut sink = |event: pmca_app::ProgressEvent| println!("{}", event.message);
            let status = pmca_app::keys::import_from_urls(url, l, &mut sink)?;
            print_key_status(l, &status);
        }
    }
    Ok(())
}

/// Print one line per key class and a summary.
fn print_key_status(l: &Localizer, status: &pmca_app::keys::KeyStatus) {
    for class in &status.classes {
        let state = if class.present { "keys-present" } else { "keys-missing" };
        println!("{}: {}", l.tr(&format!("keys-class-{}", class.slug)), l.tr(state));
    }
    println!("{}", l.tr(if status.complete { "keys-complete" } else { "keys-incomplete" }));
}

/// Enumerate a single attached Sony camera and print its identifying details.
pub(crate) fn info_command(l: &Localizer) -> Result<(), Box<dyn std::error::Error>> {
    let report = pmca_app::camera_info()?;

    println!("{}: {}", l.tr("info-mode"), l.tr(&format!("mode-{}", report.mode)));
    print_field(l, "info-model", report.model_name.as_deref());
    print_field(l, "info-product-code", report.model_code.as_deref());
    print_field(l, "info-serial", report.serial.as_deref());
    print_field(l, "info-firmware", report.firmware.as_deref());
    if let Some(lens) = report.lens.as_deref() {
        println!("{}: {}", l.tr("info-lens"), lens);
    }
    Ok(())
}

/// Print the shutter count and capture details stored in a photo.
pub(crate) fn photo_command(
    l: &Localizer,
    file: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let photo = pmca_app::tools::photo_summary(l, file)?;
    print_field(l, "shutter-file", Some(&photo.file_name));
    print_field(l, "shutter-taken", photo.taken.as_deref());
    print_field(l, "shutter-count", photo.shutter_count.map(|n| n.to_string()).as_deref());
    let shutter = photo.shutter.as_deref().map(|s| l.tr(&format!("shutter-type-{s}")));
    print_field(l, "shutter-type", shutter.as_deref());
    print_field(l, "info-model", photo.model.as_deref());
    print_field(l, "info-firmware", photo.software.as_deref());
    print_field(l, "info-lens", photo.lens.as_deref());
    if let Some(reason) = &photo.count_unavailable {
        println!("{}", l.tr(&format!("shutter-{reason}")));
    }
    if photo.shutter.as_deref() == Some("electronic") {
        println!("{}", l.tr("shutter-electronic-hint"));
    }
    Ok(())
}

/// Say so when the device lists do not vouch for the camera's model.
///
/// Only a warning: the lists are what is known, not what is possible. Silent
/// when the camera cannot be identified, which some modes do not allow.
pub(crate) fn warn_unsupported(l: &Localizer, capability: pmca_app::devices::Capability) {
    let Some(model) = pmca_app::camera_info().ok().and_then(|info| info.model_name) else {
        return;
    };
    if pmca_app::devices::support(&model, capability) != pmca_app::devices::Support::Yes {
        eprintln!("{}", pmca_app::devices::support_text(l, Some(&model), capability));
    }
}

/// Download the camera's usage log to a file.
///
/// The log's structure is undocumented, so it is stored verbatim rather than
/// being rendered into a format that might misrepresent it.
pub(crate) fn usage_log_command(
    l: &Localizer,
    out: Option<&std::path::Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let default = std::path::Path::new("Usagelog.bin");
    let out = out.unwrap_or(default);
    println!("{}", l.tr("msg-connecting"));
    let log = pmca_app::usage_log()?;
    std::fs::write(out, &log)?;
    println!(
        "{} ({} bytes)",
        l.tr_arg("msg-usage-log-written", "path", &out.display().to_string()),
        log.len()
    );
    Ok(())
}

/// Locate a data file shipped alongside the executable.
///
/// Relative paths are tried against the working directory first, then next to
/// the binary. Without the second step a released copy would only work when
/// started from its own directory, and an absolute path baked in at build time
/// would only work on the machine that compiled it.
pub(crate) fn resolve_data_file(
    path: &std::path::Path,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    if path.is_absolute() || path.exists() {
        return Ok(path.to_path_buf());
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from))
    {
        let candidate = dir.join(path);
        if candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(format!("{} not found", path.display()).into())
}

/// Install an application on the connected camera.
///
/// The orchestration (mode switch, local HTTPS server, proxy relay) lives in
/// `pmca-app` and is shared with the GUI; this only renders progress and the
/// final report.
pub(crate) fn install_command(
    l: &Localizer,
    apk_path: Option<&std::path::Path>,
    package: Option<&str>,
    source: Option<&str>,
    out_path: Option<&std::path::Path>,
    cert: Option<&std::path::Path>,
    allow_non_bitmap_icon: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let cert = match cert {
        Some(path) => Some(resolve_data_file(path)?),
        None => None,
    };

    let mut sink = |event: pmca_app::ProgressEvent| match event.percent {
        Some(percent) => println!("{} {percent}%", event.message),
        None => println!("{}", event.message),
    };

    // Downloading happens before the camera session so a store or network
    // failure cannot leave the camera in app-install mode.
    let downloaded = match package {
        Some(package) => {
            let source = pick_source(l, package, source, pmca_market::appstore::EntryKind::App)?;
            Some(pmca_app::store::download_community_app(l, &source, package, &mut sink)?.data)
        }
        None => None,
    };
    let apk = match (apk_path, downloaded.as_deref()) {
        (Some(path), _) => Some(pmca_app::ApkSource::File(path)),
        (None, Some(data)) => Some(pmca_app::ApkSource::Bytes(data)),
        (None, None) => None,
    };

    let request = pmca_app::InstallRequest { apk, cert: cert.as_deref(), allow_non_bitmap_icon };
    if request.apk.is_some() {
        warn_unsupported(l, pmca_app::devices::Capability::Apps);
    }
    let outcome = match pmca_app::install_app(l, &request, &mut sink) {
        Ok(outcome) => outcome,
        // The refusal installs nothing, so pointing at the override is safe;
        // using it stays the user's decision. The message is already
        // localized, so it can carry the hint.
        Err(e) if e.recovery() == Some(pmca_app::RECOVERY_ALLOW_NON_BITMAP_ICON) => {
            return Err(format!("{e}\n{}", l.tr("apk-icon-non-bitmap-hint")).into());
        }
        Err(e) => return Err(e.into()),
    };

    if let Some(device) = outcome.device {
        if let (Some(path), Some(raw)) = (out_path, outcome.raw.as_ref()) {
            std::fs::write(path, serde_json::to_vec_pretty(raw)?)?;
        }
        print_field(l, "info-model", Some(&device.name));
        print_field(l, "info-product-code", Some(&device.product_code));
        print_field(l, "info-serial", Some(&device.device_id));
        print_field(l, "info-firmware", Some(&device.firmware_version));
        if let (Some(free), Some(total)) = (device.free_space, device.total_space)
            && free <= total
        {
            let mb = |bytes| megabytes(l.current(), bytes);
            let value = l.tr_args(
                "info-app-storage-value",
                &[("used", &mb(total - free)), ("free", &mb(free)), ("total", &mb(total))],
            );
            print_field(l, "info-app-storage", Some(&value));
        }
    }
    Ok(())
}

/// Bytes as megabytes with one decimal, in the locale's decimal separator.
fn megabytes(locale: &str, bytes: u64) -> String {
    const DECIMAL_COMMA: &[&str] =
        &["cs", "da", "de", "es", "fr", "hr", "id", "nb", "nl", "pl", "pt", "ru", "tr", "uk", "vi"];
    let text = format!("{:.1}", bytes as f64 / (1024.0 * 1024.0));
    let language = locale.split('-').next().unwrap_or_default();
    if DECIMAL_COMMA.contains(&language) { text.replace('.', ",") } else { text }
}

/// List the apps the user's sources offer.
///
/// Only the lists themselves are fetched; resolving each entry's newest build
/// would cost one API request per app, so that happens on install.
pub(crate) fn apps_command(l: &Localizer) -> Result<(), Box<dyn std::error::Error>> {
    if pmca_app::sources::list().is_empty() {
        println!("{}", l.tr("store-no-sources"));
        return Ok(());
    }
    let list = pmca_app::store::community_apps();
    print_failed_sources(l, &list.failed);
    if list.entries.is_empty() {
        println!("{}", l.tr("msg-no-apps"));
        return Ok(());
    }
    for app in list.entries {
        let note = if app.installable {
            String::new()
        } else {
            format!(" ({})", l.tr("store-not-installable"))
        };
        println!("{:<44} {}{}  [{}]", app.package, app.name, note, app.source);
        if let Some(desc) = app.description.filter(|d| !d.is_empty()) {
            println!("{:<44} {}", "", desc);
        }
    }
    println!();
    println!("{}", l.tr("store-sources-hint"));
    Ok(())
}

/// List the apps installed on the camera, from its package list in service mode.
pub(crate) fn apps_installed_command(
    l: &Localizer,
    system: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut sink = |event: pmca_app::ProgressEvent| println!("{}", event.message);
    let mut listed = pmca_app::app_backup::list_apps_service(l, &mut sink)?;
    listed.sort_by(|a, b| a.system.cmp(&b.system).then_with(|| a.package.cmp(&b.package)));
    for app in listed.iter().filter(|app| system || !app.system) {
        println!(
            "{:<44} {:<14} {}",
            app.package,
            app.version_name.as_deref().or(app.version_code.as_deref()).unwrap_or("-"),
            app.code_path
        );
    }
    Ok(())
}

/// Copy the apps installed on the camera into a folder on this computer.
///
/// Every app a user installed, or the named packages, go through service mode
/// unless `updater` says otherwise; then `keep_settings` saves the camera's
/// settings into the library first, because the restart can reset them.
pub(crate) fn apps_backup_command(
    l: &Localizer,
    out: Option<&std::path::Path>,
    fdat_dir: &std::path::Path,
    packages: &[String],
    updater: bool,
    keep_settings: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let service = !updater;
    let request = pmca_app::app_backup::BackupRequest {
        fdat_dir: if service { std::path::PathBuf::new() } else { resolve_data_file(fdat_dir)? },
        out_dir: out.map(std::path::Path::to_path_buf),
        confirm: true,
        packages: packages.to_vec(),
    };
    let mut sink = |event: pmca_app::ProgressEvent| println!("{}", event.message);
    if service {
        let outcome = pmca_app::app_backup::backup_apps_service(l, &request, &mut sink)?;
        print_backup(l, &outcome);
        if !outcome.missing.is_empty() {
            println!("{}", l.tr_arg("app-backup-missing", "packages", &outcome.missing.join(", ")));
        }
        if !outcome.refused.is_empty() {
            println!(
                "{}",
                l.tr_arg("app-backup-refused-cli", "packages", &outcome.refused.join(", "))
            );
        }
        return Ok(());
    }
    warn_unsupported(l, pmca_app::devices::Capability::Updater);
    let settings = if keep_settings {
        let name = format!("Backup_{}.bin", pmca_app::library::stamp());
        let path = pmca_app::library::save_target(l, pmca_app::library::Tab::Backup, &name)?;
        pmca_app::backup::save(l, &mut sink, &path)?;
        pmca_app::library::saved(&path, true)?;
        Some(path)
    } else {
        None
    };
    let outcome = pmca_app::app_backup::backup_apps(l, &request, &mut sink)?;
    print_backup(l, &outcome);
    if let Some(path) = settings {
        println!();
        println!(
            "{}",
            l.tr_arg("app-backup-settings-restore-cli", "path", &path.display().to_string())
        );
    }
    Ok(())
}

fn print_backup(l: &Localizer, outcome: &pmca_app::dto::AppBackupOutcome) {
    for app in &outcome.apps {
        let state =
            if app.already_saved { "app-backup-state-kept" } else { "app-backup-state-new" };
        println!(
            "{:<40} {:<12} {}  ({})",
            app.package,
            app.version.as_deref().unwrap_or("-"),
            app.file,
            l.tr(state)
        );
    }
    println!("{}: {}", l.tr("app-backup-folder"), outcome.folder);
}

#[cfg(test)]
mod tests {
    use super::megabytes;

    #[test]
    fn megabytes_follow_the_locale_decimal_separator() {
        assert_eq!(megabytes("en-US", 104_372_224), "99.5");
        assert_eq!(megabytes("de-DE", 104_372_224), "99,5");
        assert_eq!(megabytes("ja-JP", 3_110_912), "3.0");
    }
}
