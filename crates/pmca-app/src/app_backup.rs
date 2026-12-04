//! Copying the apps installed on a camera to this computer.
//!
//! None of the camera's normal USB modes hands an installed app back. Two
//! other modes do:
//!
//! - Service mode reads files by name, and on the older bodies Android's app
//!   folder is among what it may read (ILCE-6000, hardware test 9.2). Nothing
//!   restarts and nothing is reset, so [`backup_apps_service`] is the way to go
//!   first. It cannot list a folder, so the packages have to be named; the
//!   camera's own list comes from an empty install task.
//! - The updater payload: in updater mode the camera's Android data partition
//!   is not in use, so it is mounted read-only and the packages in its `app/`
//!   folder are copied with the payload's own file transfer ([`backup_apps`]).
//!   That needs no list, and reaches bodies whose service mode refuses the
//!   folder, but it costs the same reboot and payload write as the updater
//!   shell, which is why [`BackupRequest::confirm`] must be set. The payload is
//!   gone after the next power cycle; the reboot can reset the camera's
//!   settings, so the window offers to save them first and write them back.
//!
//! Restoring a backup is an ordinary installation of the saved file.
//!
//! Backups go into the library's app folder unless the user chose a folder of
//! their own; there the library's index holds each file's checksum and marks
//! it as read from the camera.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pmca_i18n::Localizer;
use pmca_usb::command::SonyExtCmdTransport;
use pmca_usb::platform_shell::{PlatformShell, ShellEndpoint};
use sha2::{Digest, Sha256};

use crate::dto::{AppBackupOutcome, BackedUpApp, ProgressEvent, ProgressKind};
use crate::{Error, ProgressSink, Result};

/// Marks the lines the scripts below report through.
///
/// The scripts spell it `PM""CA`, so a shell that echoes its input cannot make
/// a command line look like a result.
const MARK: &str = "PMCA:";

/// Mount the data partition read-only on `/mnt` and list its packages.
///
/// The partition is `nflasha17` on the third camera generation and `nflashb2`
/// on the second, as the payload's own Android-data code has it. A candidate
/// counts only if it holds the folders of an Android data partition.
const LIST_SCRIPT: &str = "\
for d in /dev/nflasha17 /dev/nflashb2; do [ -b $d ] || continue; \
mount -t vfat -o ro $d /mnt 2>/dev/null || continue; \
if [ -d /mnt/app ] && [ -d /mnt/dalvik-cache ]; then echo \"PM\"\"CA:MOUNTED $d\"; break; fi; \
umount /mnt; done
for f in /mnt/app/*.apk; do [ -f \"$f\" ] && echo \"PM\"\"CA:APK $f\"; done
echo \"PM\"\"CA:END\"
exit
";

const UNMOUNT_SCRIPT: &str = "umount /mnt\nexit\n";

/// How long a script may run before its input is closed.
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(60);

/// What to back up, and where to.
#[derive(Debug, Clone)]
pub struct BackupRequest {
    /// Directory holding the updater payload images.
    pub fdat_dir: PathBuf,
    /// Folder for the backups; `None` uses [`backups_dir`].
    pub out_dir: Option<PathBuf>,
    /// The user's agreement to the reboot into updater mode.
    pub confirm: bool,
    /// Only these packages; empty for every app on the camera.
    pub packages: Vec<String>,
}

/// Where backups go: the folder the user chose, else the library's app
/// folder, else [`default_dir`].
pub fn backups_dir() -> Option<PathBuf> {
    chosen_dir().or_else(library_dir).or_else(default_dir)
}

fn library_dir() -> Option<PathBuf> {
    Some(crate::library::location()?.join(crate::library::Tab::Apps.id()))
}

/// `app-backups` in the user's data folder, where backups went before the library.
pub fn default_dir() -> Option<PathBuf> {
    Some(pmca_i18n::catalog::user_data_dir()?.join("app-backups"))
}

/// Remembers the chosen folder, so the console uses the one picked in the window.
const SETTINGS_FILE: &str = "app-backup.json";

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Settings {
    folder: Option<PathBuf>,
}

fn settings_path() -> Option<PathBuf> {
    Some(pmca_i18n::catalog::user_data_dir()?.join(SETTINGS_FILE))
}

/// The folder the user chose for backups, if any.
pub fn chosen_dir() -> Option<PathBuf> {
    let text = std::fs::read_to_string(settings_path()?).ok()?;
    serde_json::from_str::<Settings>(&text).ok()?.folder
}

/// Remember `folder` for later backups; `None` returns to the library.
pub fn choose_dir(folder: Option<&Path>) -> Result<()> {
    let path = settings_path().ok_or_else(|| Error::Io(std::io::ErrorKind::NotFound.into()))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let settings = Settings { folder: folder.map(Path::to_path_buf) };
    std::fs::write(path, serde_json::to_vec_pretty(&settings)?)?;
    Ok(())
}

/// Copy the apps installed on the attached camera into a folder of its own:
/// every app, or those [`BackupRequest::packages`] names.
///
/// The camera has to be in its normal mode: its model and serial number name
/// the folder, and a camera in updater mode reports neither.
pub fn backup_apps(
    l: &Localizer,
    request: &BackupRequest,
    sink: &mut dyn ProgressSink,
) -> Result<AppBackupOutcome> {
    // Refused before the camera is opened, so a missing confirmation costs nothing.
    if !request.confirm {
        return Err(Error::Operation(l.tr("app-backup-confirm-required")));
    }
    let root = request
        .out_dir
        .clone()
        .or_else(backups_dir)
        .ok_or_else(|| Error::Operation(l.tr("app-backup-no-folder")))?;

    let info = crate::camera_info()?;
    let model = info.model_name.ok_or_else(|| Error::Operation(l.tr("app-backup-no-model")))?;
    let folder = root.join(folder_name(&model, info.serial.as_deref()));

    let open = crate::updater::OpenRequest {
        model: Some(model),
        fdat_file: None,
        fdat_dir: request.fdat_dir.clone(),
        flash: true,
    };
    let (payload, updater, already_updater) = crate::updater::prepare(l, &open, sink)?;
    let mut updater =
        crate::firmware::enter_updater_mode(l, updater, &payload, already_updater, true, sink)?
            .ok_or_else(|| Error::Operation(l.tr("updater-flash-required")))?;

    sink.emit(ProgressEvent::step(ProgressKind::Progress, l.tr("updater-flashing")));
    let mut copied = None;
    updater.write_firmware(
        &payload,
        Some(&mut |camera| {
            let mut shell = PlatformShell::new(camera.transport_mut());
            shell.start()?;
            copied = Some(copy_apps(l, &mut shell, &folder, &request.packages, sink));
            shell.stop()
        }),
    )?;
    updater.complete()?;
    let apps = copied.ok_or_else(|| Error::Operation(l.tr("updater-flash-required")))??;

    let done = if apps.is_empty() {
        l.tr("app-backup-none")
    } else {
        l.tr_arg("app-backup-done", "count", &apps.len().to_string())
    };
    sink.emit(ProgressEvent::step(ProgressKind::Notice, l.tr("app-backup-power-cycle")));
    sink.emit(ProgressEvent::step(ProgressKind::Done, done));
    Ok(AppBackupOutcome {
        folder: folder.display().to_string(),
        apps,
        refused: Vec::new(),
        missing: Vec::new(),
    })
}

/// Where Android keeps installed packages, as service mode sees it.
const SERVICE_APP_DIR: &str = "/android/data/app";

/// Android's package list, as service mode sees it (hardware test 9.4).
const PACKAGES_XML: [&str; 2] = ["/android/data/system/packages.xml", "/data/system/packages.xml"];

/// File control's answer for a file that does not exist.
const FILE_MISSING: u32 = 130;

/// File control's answer for a path service mode may not read.
const FILE_REFUSED: u32 = 128;

/// The apps the camera's Android knows, read from its package list in service
/// mode: no install task, no app-install mode, nothing changed.
///
/// The list names only a version code, so each app a user installed is read
/// once more for the version name its package file declares; the same name
/// the sources and the library use.
pub fn list_apps_service(
    l: &Localizer,
    sink: &mut dyn ProgressSink,
) -> Result<Vec<crate::dto::CameraPackage>> {
    let mut session = crate::service::ServiceSession::open(l, sink)?;
    sink.emit(ProgressEvent::step(ProgressKind::Progress, l.tr("store-batch-query")));
    let mut listed = read_package_list(&mut session)?
        .ok_or_else(|| Error::Operation(l.tr("app-backup-no-package-list")))?;
    let total = listed.iter().filter(|p| !p.system).count();
    for (i, app) in listed.iter_mut().filter(|p| !p.system).enumerate() {
        let percent = u8::try_from(i * 100 / total.max(1)).unwrap_or(100);
        sink.emit(ProgressEvent::progress(
            l.tr_args(
                "camera-apps-reading-version",
                &[
                    ("name", &app.package),
                    ("current", &(i + 1).to_string()),
                    ("total", &total.to_string()),
                ],
            ),
            percent,
        ));
        if let Package::Found(_, data) =
            read_package(&mut session, &app.package, Some(&app.code_path))?
        {
            app.size = Some(data.len() as u64);
            app.version_name = pmca_apk::read(&data).ok().and_then(|apk| apk.version_name);
        }
    }
    session.close();
    Ok(listed)
}

/// The package list, `None` when the camera has none where service mode looks.
fn read_package_list(
    session: &mut crate::service::ServiceSession,
) -> Result<Option<Vec<crate::dto::CameraPackage>>> {
    for path in PACKAGES_XML {
        match session.read_camera_file(path) {
            Ok(data) if !data.is_empty() => {
                return Ok(Some(parse_packages_xml(&String::from_utf8_lossy(&data))));
            }
            Ok(_) => continue,
            Err(e) if matches!(file_control_code(&e), Some(FILE_MISSING | FILE_REFUSED)) => {
                continue;
            }
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

/// The `<package>` entries of Android's `packages.xml`.
///
/// Android writes the file itself, one element per line with plain attribute
/// values, so a scan for the three attributes is enough; no XML library.
fn parse_packages_xml(xml: &str) -> Vec<crate::dto::CameraPackage> {
    let mut packages = Vec::new();
    for chunk in xml.split("<package ").skip(1) {
        // The leading space lets the first attribute match like the others.
        let tag = format!(" {}", chunk.split('>').next().unwrap_or_default());
        let (Some(package), Some(code_path)) =
            (attribute(&tag, "name"), attribute(&tag, "codePath"))
        else {
            continue;
        };
        let system = code_path.starts_with("/system/");
        packages.push(crate::dto::CameraPackage {
            package,
            code_path,
            version_code: attribute(&tag, "version"),
            version_name: None,
            size: None,
            system,
        });
    }
    packages
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let value = &tag[start..start + tag[start..].find('"')?];
    Some(
        value
            .replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

/// Copy apps off the camera over service mode: `request.packages`, or every
/// app a user installed when none is named.
///
/// Unlike [`backup_apps`] nothing restarts and nothing is reset: service mode
/// reads each package straight from Android's app folder, the same way the
/// settings memory is read. Android's package list says where each package
/// file is; a package it does not name is looked for under the names Android
/// gives. A package the camera refuses to hand over is reported in
/// [`AppBackupOutcome::refused`] for updater mode to try, one that is not
/// there in [`AppBackupOutcome::missing`].
pub fn backup_apps_service(
    l: &Localizer,
    request: &BackupRequest,
    sink: &mut dyn ProgressSink,
) -> Result<AppBackupOutcome> {
    let root = request
        .out_dir
        .clone()
        .or_else(backups_dir)
        .ok_or_else(|| Error::Operation(l.tr("app-backup-no-folder")))?;
    let info = crate::camera_info()?;
    let model = info.model_name.ok_or_else(|| Error::Operation(l.tr("app-backup-no-model")))?;
    let folder = root.join(folder_name(&model, info.serial.as_deref()));
    let in_library = crate::library::location().is_some_and(|root| folder.starts_with(root));

    let mut session = crate::service::ServiceSession::open(l, sink)?;
    let listed = read_package_list(&mut session)?.unwrap_or_default();
    let packages: Vec<String> = if request.packages.is_empty() {
        listed.iter().filter(|p| !p.system).map(|p| p.package.clone()).collect()
    } else {
        request.packages.clone()
    };
    if packages.is_empty() && listed.is_empty() {
        return Err(Error::Operation(l.tr("app-backup-service-needs-packages")));
    }
    let mut outcome = AppBackupOutcome {
        folder: folder.display().to_string(),
        apps: Vec::new(),
        refused: Vec::new(),
        missing: Vec::new(),
    };
    let total = packages.len().to_string();
    for (i, package) in packages.iter().enumerate() {
        sink.emit(ProgressEvent::step(
            ProgressKind::Progress,
            l.tr_args(
                "app-backup-copying",
                &[("name", package), ("current", &(i + 1).to_string()), ("total", &total)],
            ),
        ));
        let code_path = listed.iter().find(|p| &p.package == package).map(|p| p.code_path.as_str());
        match read_package(&mut session, package, code_path)? {
            Package::Found(name, data) => {
                std::fs::create_dir_all(&folder)?;
                outcome.apps.push(save(&folder, &name, &data, in_library)?);
            }
            Package::Refused => outcome.refused.push(package.clone()),
            Package::Missing => outcome.missing.push(package.clone()),
        }
    }
    session.close();

    let done = if outcome.apps.is_empty() {
        l.tr("app-backup-none")
    } else {
        l.tr_arg("app-backup-done", "count", &outcome.apps.len().to_string())
    };
    sink.emit(ProgressEvent::step(ProgressKind::Done, done));
    Ok(outcome)
}

/// What service mode made of one package.
#[derive(Debug, PartialEq, Eq)]
enum Package {
    /// The camera's file name and the bytes.
    Found(String, Vec<u8>),
    Refused,
    Missing,
}

/// Where to look for a package: the path the package list gives, as service
/// mode sees it, else `<package>-<n>.apk` with the numbers Android hands out.
fn candidates(package: &str, code_path: Option<&str>) -> Vec<String> {
    match code_path {
        Some(path) if path.starts_with("/data/") => {
            vec![format!("/android{path}"), path.to_string()]
        }
        Some(path) => vec![path.to_string()],
        None => (1..=3).map(|n| format!("{SERVICE_APP_DIR}/{package}-{n}.apk")).collect(),
    }
}

fn read_package(
    session: &mut crate::service::ServiceSession,
    package: &str,
    code_path: Option<&str>,
) -> Result<Package> {
    for remote in candidates(package, code_path) {
        let name = remote.rsplit('/').next().unwrap_or(&remote).to_string();
        match session.read_camera_file(&remote) {
            Ok(data) if !data.is_empty() => return Ok(Package::Found(name, data)),
            Ok(_) => continue,
            Err(e) => match file_control_code(&e) {
                Some(FILE_MISSING) => continue,
                Some(FILE_REFUSED) => return Ok(Package::Refused),
                _ => return Err(e),
            },
        }
    }
    Ok(Package::Missing)
}

/// The camera's answer code inside a failed file control request.
fn file_control_code(error: &Error) -> Option<u32> {
    let Error::Usb(pmca_usb::Error::Senser(message)) = error else { return None };
    message.strip_prefix("senser file control error ")?.trim().parse().ok()
}

/// Mount, copy and unmount, on a running payload.
fn copy_apps<T: SonyExtCmdTransport>(
    l: &Localizer,
    shell: &mut PlatformShell<T>,
    folder: &Path,
    packages: &[String],
    sink: &mut dyn ProgressSink,
) -> Result<Vec<BackedUpApp>> {
    sink.emit(ProgressEvent::step(ProgressKind::Progress, l.tr("app-backup-mounting")));
    let listing = parse_listing(&run_script(shell, LIST_SCRIPT)?);
    if !listing.mounted {
        return Err(Error::Operation(l.tr("app-backup-no-partition")));
    }
    let wanted = chosen(&listing.apks, packages);
    let copied = pull_all(l, shell, &wanted, folder, sink);
    // Also after a failed copy; switching the camera off drops the mount as well.
    let _ = run_script(shell, UNMOUNT_SCRIPT);
    copied
}

/// The camera's package files for `packages`; all of them when none is named.
fn chosen(apks: &[String], packages: &[String]) -> Vec<String> {
    apks.iter()
        .filter(|remote| packages.is_empty() || packages.iter().any(|p| p == package_of(remote)))
        .cloned()
        .collect()
}

/// The package a file in the camera's `app/` folder holds: Android names it
/// `<package>-<n>.apk`.
fn package_of(remote: &str) -> &str {
    let name = remote.rsplit('/').next().unwrap_or(remote);
    let stem = name.strip_suffix(".apk").unwrap_or(name);
    match stem.rsplit_once('-') {
        Some((package, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => package,
        _ => stem,
    }
}

fn pull_all<T: SonyExtCmdTransport>(
    l: &Localizer,
    shell: &mut PlatformShell<T>,
    apks: &[String],
    folder: &Path,
    sink: &mut dyn ProgressSink,
) -> Result<Vec<BackedUpApp>> {
    if !apks.is_empty() {
        std::fs::create_dir_all(folder)?;
    }
    let in_library = crate::library::location().is_some_and(|root| folder.starts_with(root));
    let mut saved = Vec::with_capacity(apks.len());
    for (i, remote) in apks.iter().enumerate() {
        let name = remote.rsplit('/').next().unwrap_or(remote);
        sink.emit(ProgressEvent::step(
            ProgressKind::Progress,
            l.tr_args(
                "app-backup-copying",
                &[
                    ("name", name),
                    ("current", &(i + 1).to_string()),
                    ("total", &apks.len().to_string()),
                ],
            ),
        ));
        let mut data = Vec::new();
        shell.read_file(remote, &mut data)?;
        saved.push(save(folder, name, &data, in_library)?);
    }
    Ok(saved)
}

/// Store one package under its package name and version.
///
/// A file of the same name is kept: identical content is reported as already
/// saved, different content goes to a name with the start of its checksum.
/// Outside the library a `.sha256` file goes with it; inside, the library's
/// index records the checksum and that the file came from the camera.
fn save(folder: &Path, camera_name: &str, data: &[u8], in_library: bool) -> Result<BackedUpApp> {
    let sha256: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    let apk = pmca_apk::read(data).ok();
    let version = apk
        .as_ref()
        .and_then(|a| a.version_name.clone().or_else(|| a.version_code.map(|c| c.to_string())));
    let package = apk.map(|a| a.package);
    let stem = match (&package, &version) {
        (Some(p), Some(v)) => format!("{p}-{v}"),
        (Some(p), None) => p.clone(),
        _ => camera_name.trim_end_matches(".apk").to_string(),
    };
    let stem = safe_name(&stem);

    let mut file = format!("{stem}.apk");
    let mut already_saved = false;
    if let Ok(existing) = std::fs::read(folder.join(&file)) {
        if existing == data {
            already_saved = true;
        } else {
            file = format!("{stem}-{}.apk", &sha256[..8]);
            already_saved = folder.join(&file).exists();
        }
    }
    if !already_saved {
        let path = folder.join(&file);
        write_atomically(&path, data)?;
        if in_library {
            crate::library::saved(&path, true)?;
        } else {
            write_atomically(
                &folder.join(format!("{file}.sha256")),
                format!("{sha256}  {file}\n").as_bytes(),
            )?;
        }
    }
    Ok(BackedUpApp {
        package: package.unwrap_or_else(|| camera_name.to_string()),
        version,
        file,
        sha256,
        already_saved,
    })
}

/// Write via a temporary file, so an interrupted copy leaves no partial backup.
fn write_atomically(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    std::fs::write(&part, data)?;
    std::fs::rename(&part, path)
}

/// `<model>-<digest>`, reduced to characters every file system accepts.
///
/// The digest tells two bodies of one model apart without putting the serial
/// number into a folder name that turns up in listings and screenshots.
fn folder_name(model: &str, serial: Option<&str>) -> String {
    use sha2::{Digest, Sha256};
    match serial {
        Some(serial) if !serial.is_empty() => {
            let digest = Sha256::digest(serial.as_bytes());
            let short: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
            safe_name(&format!("{model}-{short}"))
        }
        _ => safe_name(model),
    }
}

fn safe_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_') { c } else { '_' })
        .collect()
}

/// What [`LIST_SCRIPT`] reported.
#[derive(Debug, Default, PartialEq, Eq)]
struct Listing {
    mounted: bool,
    apks: Vec<String>,
}

fn parse_listing(output: &str) -> Listing {
    let mut listing = Listing::default();
    for line in output.lines() {
        let Some(at) = line.find(MARK) else { continue };
        let report = line[at + MARK.len()..].trim_end();
        if report.starts_with("MOUNTED ") {
            listing.mounted = true;
        } else if let Some(path) = report.strip_prefix("APK ") {
            listing.apks.push(path.to_string());
        }
    }
    listing
}

/// Run `script` in the camera's shell and return what it printed.
///
/// The script has to end with `exit`: the tunnel only returns once the camera
/// has closed its side.
fn run_script<T: SonyExtCmdTransport>(
    shell: &mut PlatformShell<T>,
    script: &str,
) -> Result<String> {
    let mut endpoint = Script::new(script);
    shell.interactive_shell(&mut endpoint)?;
    Ok(String::from_utf8_lossy(&endpoint.output).into_owned())
}

/// A shell endpoint that types a fixed script and keeps the output.
struct Script {
    input: Vec<u8>,
    sent: usize,
    output: Vec<u8>,
    deadline: Instant,
}

impl Script {
    fn new(script: &str) -> Self {
        Self {
            input: script.as_bytes().to_vec(),
            sent: 0,
            output: Vec::new(),
            deadline: Instant::now() + SCRIPT_TIMEOUT,
        }
    }
}

impl ShellEndpoint for Script {
    fn try_read(&mut self, buf: &mut [u8]) -> std::io::Result<Option<usize>> {
        if self.sent < self.input.len() {
            let n = (&self.input[self.sent..]).read(buf)?;
            self.sent += n;
            return Ok(Some(n));
        }
        // End of input makes the camera's shell exit should the script hang.
        Ok((Instant::now() > self.deadline).then_some(0))
    }

    fn try_write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.output.write_all(data)?;
        Ok(data.len())
    }

    fn close(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_listing_is_read_from_marked_lines_only() {
        let output = "BusyBox v1.13.4\r\n/ # PMCA:MOUNTED /dev/nflasha17\r\n\
            / # PMCA:APK /mnt/app/com.example.app-1.apk\r\nPMCA:APK /mnt/app/b-2.apk\n\
            echo \"PM\"\"CA:APK $f\"\n/ # PMCA:END\n";
        assert_eq!(
            parse_listing(output),
            Listing {
                mounted: true,
                apks: vec!["/mnt/app/com.example.app-1.apk".into(), "/mnt/app/b-2.apk".into()],
            }
        );
        assert!(!parse_listing("/ # PMCA:END\n").mounted);
    }

    #[test]
    fn the_scripts_never_spell_the_mark() {
        assert!(!LIST_SCRIPT.contains(MARK));
        assert!(LIST_SCRIPT.trim_end().ends_with("exit"));
        assert!(UNMOUNT_SCRIPT.trim_end().ends_with("exit"));
    }

    #[test]
    fn a_package_is_picked_by_the_name_android_gives_its_file() {
        assert_eq!(package_of("/mnt/app/com.voxivoid.recipelab-1.apk"), "com.voxivoid.recipelab");
        assert_eq!(package_of("/mnt/app/com.example.my-app-12.apk"), "com.example.my-app");
        assert_eq!(package_of("/mnt/app/com.example.app.apk"), "com.example.app");
        let apks = ["/mnt/app/a.b-1.apk".to_string(), "/mnt/app/a.bc-1.apk".to_string()];
        assert_eq!(chosen(&apks, &[]), apks);
        assert_eq!(chosen(&apks, &["a.b".into()]), ["/mnt/app/a.b-1.apk".to_string()]);
    }

    #[test]
    fn the_package_list_names_each_app_s_file_and_whether_it_is_the_system_s() {
        let xml = r#"<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<packages>
<package name="com.github.ma1co.openmemories.tweak" codePath="/data/app/com.github.ma1co.openmemories.tweak-1.apk" nativeLibraryPath="/data/lib/x/lib" flags="0" version="39" userId="10017">
<sigs count="1"><cert index="0" /></sigs>
</package>
<package name="com.sony.imaging.app.srctrl" codePath="/system/app/SmartRemote.apk" flags="1" version="1" userId="10005">
</package>
<updated-package name="x" codePath="/data/app/x-1.apk" />
</packages>"#;
        let listed = parse_packages_xml(xml);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].package, "com.github.ma1co.openmemories.tweak");
        assert_eq!(listed[0].code_path, "/data/app/com.github.ma1co.openmemories.tweak-1.apk");
        assert_eq!(listed[0].version_code.as_deref(), Some("39"));
        assert!(!listed[0].system);
        assert!(listed[1].system);
    }

    #[test]
    fn a_listed_package_is_read_where_the_list_says() {
        assert_eq!(
            candidates("a.b", Some("/data/app/a.b-2.apk")),
            ["/android/data/app/a.b-2.apk", "/data/app/a.b-2.apk"]
        );
        assert_eq!(candidates("a.b", None).len(), 3);
        assert_eq!(candidates("a.b", None)[0], "/android/data/app/a.b-1.apk");
    }

    #[test]
    fn the_camera_s_file_control_answers_are_told_apart() {
        let error = |text: &str| Error::Usb(pmca_usb::Error::Senser(text.into()));
        assert_eq!(file_control_code(&error("senser file control error 130")), Some(FILE_MISSING));
        assert_eq!(file_control_code(&error("senser file control error 128")), Some(FILE_REFUSED));
        assert_eq!(file_control_code(&error("senser adjust control error 2")), None);
        assert_eq!(file_control_code(&Error::Operation("x".into())), None);
    }

    #[test]
    fn folder_names_are_safe() {
        let named = folder_name("DSC-RX1RM2", Some("0a1b"));
        assert!(named.starts_with("DSC-RX1RM2-") && !named.contains("0a1b"), "{named}");
        assert_eq!(named, folder_name("DSC-RX1RM2", Some("0a1b")));
        assert_ne!(named, folder_name("DSC-RX1RM2", Some("0a1c")));
        assert_eq!(folder_name("ILCE 6000/x", None), "ILCE_6000_x");
        assert_eq!(folder_name("ILCE-6000", Some("")), "ILCE-6000");
    }

    #[test]
    fn a_backup_keeps_earlier_files() {
        let dir = std::env::temp_dir().join(format!("pmca-app-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let first = save(&dir, "x-1.apk", b"not an apk", false).unwrap();
        assert_eq!(first.file, "x-1.apk");
        assert_eq!(first.package, "x-1.apk");
        assert!(!first.already_saved);
        let checksum = std::fs::read_to_string(dir.join("x-1.apk.sha256")).unwrap();
        assert_eq!(checksum, format!("{}  x-1.apk\n", first.sha256));

        assert!(save(&dir, "x-1.apk", b"not an apk", false).unwrap().already_saved);

        let other = save(&dir, "x-1.apk", b"something else", false).unwrap();
        assert_eq!(other.file, format!("x-1-{}.apk", &other.sha256[..8]));
        assert!(!other.already_saved);
        assert_eq!(std::fs::read(dir.join("x-1.apk")).unwrap(), b"not an apk");

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
