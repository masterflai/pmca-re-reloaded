//! Firmware flashing and app installation.

use crate::*;

/// Validate a `.dat` firmware image against the camera, and write it once the
/// front-end has confirmed.
///
/// Flashing is the only irreversible operation in the GUI, so the CLI's two
/// gates are preserved verbatim: `flash` selects between a read-only check and a
/// real write, and `confirm` must accompany a write. The front-end runs a check
/// first, so the user sees the actual version transition before agreeing to it.
#[tauri::command]
pub(crate) async fn flash_firmware(
    app: AppHandle,
    file: String,
    flash: bool,
    confirm: bool,
    reflash: bool,
) -> Result<Reply<FirmwareOutcome>, CommandError> {
    with_camera(app, move |app, state| {
        #[cfg(target_os = "macos")]
        {
            let request = remote::Request::FirmwareFlash {
                file: PathBuf::from(file),
                flash,
                confirm,
                reflash,
            };
            remote::call(app, state, request).map(Reply::Relayed)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let localizer = state.localizer()?;
            let request = pmca_app::firmware::FlashRequest {
                file: Path::new(&file),
                flash,
                confirm,
                reflash,
            };
            Ok(Reply::Here(pmca_app::firmware::flash_firmware(
                &localizer,
                &request,
                &mut progress(app),
            )?))
        }
    })
    .await
}

/// The genuine version a failed re-flash still owes the camera, if any.
#[tauri::command]
pub(crate) async fn firmware_pending_version() -> Result<Option<String>, CommandError> {
    in_background(|| Ok(pmca_app::firmware::pending_version())).await
}

/// Finish an interrupted re-flash by restoring the camera's genuine version.
#[tauri::command]
pub(crate) async fn restore_firmware_version(
    app: AppHandle,
) -> Result<Reply<String>, CommandError> {
    with_camera(app, move |app, state| {
        #[cfg(target_os = "macos")]
        {
            remote::call(app, state, remote::Request::FirmwareRestoreVersion).map(Reply::Relayed)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let localizer = state.localizer()?;
            Ok(Reply::Here(pmca_app::firmware::restore_pending_version(
                &localizer,
                &mut progress(app),
            )?))
        }
    })
    .await
}

/// Set the reported firmware version by hand over service mode (expert tool).
#[tauri::command]
pub(crate) async fn set_firmware_version(
    app: AppHandle,
    version: String,
) -> Result<Reply<String>, CommandError> {
    with_camera(app, move |app, state| {
        #[cfg(target_os = "macos")]
        {
            remote::call(app, state, remote::Request::FirmwareSetVersion { version })
                .map(Reply::Relayed)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let localizer = state.localizer()?;
            Ok(Reply::Here(pmca_app::firmware::set_firmware_version(
                &localizer,
                &version,
                &mut progress(app),
            )?))
        }
    })
    .await
}

/// Fetch the apps the user's sources offer.
#[tauri::command]
pub(crate) async fn list_community_apps() -> Result<CommunityList, CommandError> {
    in_background(|| Ok(pmca_app::store::community_apps())).await
}

/// Copy the apps installed on the camera into the backup folder: every app,
/// or only `packages` when given.
///
/// `confirm` carries the user's agreement to the restart into updater mode;
/// without it the backend refuses before the camera is opened.
#[tauri::command]
pub(crate) async fn backup_apps(
    app: AppHandle,
    confirm: bool,
    packages: Option<Vec<String>>,
) -> Result<Reply<AppBackupOutcome>, CommandError> {
    let packages = packages.unwrap_or_default();
    with_camera(app, move |app, state| {
        #[cfg(target_os = "macos")]
        {
            let request = remote::Request::AppsBackup {
                fdat_dir: state.fdat_root.clone(),
                confirm,
                packages,
            };
            remote::call(app, state, request).map(Reply::Relayed)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let localizer = state.localizer()?;
            let request = pmca_app::app_backup::BackupRequest {
                fdat_dir: state.fdat_root.clone(),
                out_dir: None,
                confirm,
                packages,
            };
            Ok(Reply::Here(pmca_app::app_backup::backup_apps(
                &localizer,
                &request,
                &mut progress(app),
            )?))
        }
    })
    .await
}

/// The apps the camera's Android lists, read in service mode: nothing is
/// installed and the camera does not enter app-install mode.
#[tauri::command]
pub(crate) async fn camera_apps_service(
    app: AppHandle,
) -> Result<Reply<Vec<pmca_app::dto::CameraPackage>>, CommandError> {
    with_camera(app, move |app, state| {
        #[cfg(target_os = "macos")]
        {
            remote::call(app, state, remote::Request::AppsListService).map(Reply::Relayed)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let localizer = state.localizer()?;
            Ok(Reply::Here(pmca_app::app_backup::list_apps_service(
                &localizer,
                &mut progress(app),
            )?))
        }
    })
    .await
}

/// Read the named apps off the camera in service mode, into the backup folder.
///
/// Nothing restarts and nothing is reset. Packages the camera refuses to hand
/// over come back in `refused`, for [`backup_apps`] to try in updater mode.
#[tauri::command]
pub(crate) async fn backup_apps_service(
    app: AppHandle,
    packages: Vec<String>,
) -> Result<Reply<AppBackupOutcome>, CommandError> {
    with_camera(app, move |app, state| {
        #[cfg(target_os = "macos")]
        {
            remote::call(app, state, remote::Request::AppsBackupService { packages })
                .map(Reply::Relayed)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let localizer = state.localizer()?;
            let request = pmca_app::app_backup::BackupRequest {
                fdat_dir: PathBuf::new(),
                out_dir: None,
                confirm: false,
                packages,
            };
            Ok(Reply::Here(pmca_app::app_backup::backup_apps_service(
                &localizer,
                &request,
                &mut progress(app),
            )?))
        }
    })
    .await
}

/// Where the next backup goes, and whether the user chose that folder.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupFolder {
    path: Option<String>,
    chosen: bool,
}

fn backup_folder_state() -> BackupFolder {
    BackupFolder {
        path: pmca_app::app_backup::backups_dir().map(|p| p.display().to_string()),
        chosen: pmca_app::app_backup::chosen_dir().is_some(),
    }
}

/// The folder the next backup goes to.
#[tauri::command]
pub(crate) fn backup_folder() -> BackupFolder {
    backup_folder_state()
}

/// Let the user pick the backup folder in the system dialog; `None` when dismissed.
///
/// The dialog runs here so the window never supplies a path to write to.
#[tauri::command(async)]
pub(crate) fn choose_backup_folder(
    app: AppHandle,
    window: Window,
) -> Result<Option<BackupFolder>, CommandError> {
    let Some(picked) = app.dialog().file().set_parent(&window).blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = picked.into_path().map_err(CommandError::internal)?;
    pmca_app::app_backup::choose_dir(Some(&folder))?;
    Ok(Some(backup_folder_state()))
}

/// Return to the default backup folder.
#[tauri::command]
pub(crate) fn reset_backup_folder() -> Result<BackupFolder, CommandError> {
    pmca_app::app_backup::choose_dir(None)?;
    Ok(backup_folder_state())
}

/// Install an APK, or serve the camera an empty task when `apk` is `None`.
///
/// With `series` set the task belongs to a batch: the camera stays in
/// app-install mode until [`finish_install_series`]. Otherwise it stands alone
/// and ends with the reminder that the camera stays in that mode.
///
/// Progress is streamed to the webview via the [`PROGRESS_EVENT`] event rather
/// than being buffered until the command returns.
#[tauri::command]
pub(crate) async fn install_app(
    app: AppHandle,
    apk: Option<String>,
    series: Option<bool>,
    allow_non_bitmap_icon: Option<bool>,
) -> Result<InstallOutcome, CommandError> {
    with_camera(app, move |app, state| {
        let localizer = state.localizer()?;
        let apk_path = apk.as_deref().map(Path::new);
        let request = InstallRequest {
            apk: apk_path.map(ApkSource::File),
            cert: None,
            allow_non_bitmap_icon: allow_non_bitmap_icon.unwrap_or(false),
        };
        let mut sink = progress(app);
        if series == Some(true) {
            return in_series(state, |series| series.install(&localizer, &request, &mut sink));
        }
        Ok(pmca_app::install_app(&localizer, &request, &mut sink)?)
    })
    .await
}

/// Run one task of the current batch, starting the batch if there is none.
///
/// The series is taken out of its lock for the duration, so a task that takes
/// minutes does not hold the lock.
pub(crate) fn in_series(
    state: &AppState,
    task: impl FnOnce(&mut InstallSeries) -> pmca_app::Result<InstallOutcome>,
) -> Result<InstallOutcome, CommandError> {
    let mut series =
        state.install_series.lock().map_err(CommandError::internal)?.take().unwrap_or_default();
    let result = task(&mut series);
    *state.install_series.lock().map_err(CommandError::internal)? = Some(series);
    Ok(result?)
}

/// End the current batch, telling the user once that the camera stays in
/// app-install mode.
#[tauri::command]
pub(crate) async fn finish_install_series(app: AppHandle) -> Result<(), CommandError> {
    with_camera(app, |app, state| {
        let localizer = state.localizer()?;
        let series = state.install_series.lock().map_err(CommandError::internal)?.take();
        if let Some(series) = series {
            series.finish(&localizer, &mut progress(app));
        }
        Ok(())
    })
    .await
}

/// The version label of the newest release of a store app.
///
/// Costs one request per app on first use; the answer is kept for the life of
/// the process, and a later download reuses it.
#[tauri::command]
pub(crate) async fn community_app_version(
    app: AppHandle,
    source: String,
    package: String,
) -> Result<String, CommandError> {
    in_background(move || {
        let localizer = app.state::<AppState>().localizer()?;
        Ok(pmca_app::store::latest_version(&localizer, &source, &package)?)
    })
    .await
}

/// What the window learns about an app downloaded ahead of a batch install.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DownloadedApp {
    /// Android package name, the key the bytes are kept under.
    package: String,
    /// The version the camera will report once the app is installed.
    version: String,
}

/// Download an app from a source and keep it for installation.
///
/// Progress is streamed over [`PROGRESS_EVENT`]; the bytes stay in the backend
/// until [`install_downloaded_app`] takes them.
#[tauri::command]
pub(crate) async fn download_community_app(
    app: AppHandle,
    source: String,
    package: String,
) -> Result<DownloadedApp, CommandError> {
    in_background(move || {
        let state = app.state::<AppState>();
        let localizer = state.localizer()?;
        let download = pmca_app::store::download_community_app(
            &localizer,
            &source,
            &package,
            &mut progress(&app),
        )?;
        state
            .downloads
            .lock()
            .map_err(CommandError::internal)?
            .insert(download_key(&source, &package), download.data);
        Ok(DownloadedApp { package, version: download.version })
    })
    .await
}

/// Install an app fetched earlier by [`download_community_app`], as one task of
/// the current batch.
///
/// The bytes are taken out of the cache whatever the outcome, so a retry
/// downloads afresh instead of reusing a copy that may be the cause.
#[tauri::command]
pub(crate) async fn install_downloaded_app(
    app: AppHandle,
    source: String,
    package: String,
    allow_non_bitmap_icon: Option<bool>,
) -> Result<InstallOutcome, CommandError> {
    with_camera(app, move |app, state| {
        let localizer = state.localizer()?;
        let data = state
            .downloads
            .lock()
            .map_err(CommandError::internal)?
            .remove(&download_key(&source, &package))
            .ok_or_else(|| CommandError::internal(format!("{package} has not been downloaded")))?;
        let request = InstallRequest {
            apk: Some(ApkSource::Bytes(&data)),
            cert: None,
            allow_non_bitmap_icon: allow_non_bitmap_icon.unwrap_or(false),
        };
        let mut sink = progress(app);
        in_series(state, |series| series.install(&localizer, &request, &mut sink))
    })
    .await
}

/// Drop every download a batch did not install, for instance after a stop.
#[tauri::command]
pub(crate) fn discard_downloads(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.downloads.lock().map_err(CommandError::internal)?.clear();
    Ok(())
}
