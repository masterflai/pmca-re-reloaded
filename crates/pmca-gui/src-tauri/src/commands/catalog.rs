//! Checking the settings catalogue against the camera or a backup file.

use pmca_app::catalog_check::CatalogCheck;
use pmca_app::remote_check::RemoteCheck;

use crate::*;

/// Check the catalogue against the connected camera. Only reads.
#[tauri::command]
pub(crate) async fn catalog_check_camera(app: AppHandle) -> Result<CatalogCheck, CommandError> {
    with_camera(app, move |app, state| {
        #[cfg(target_os = "macos")]
        {
            let relayed = remote::call(app, state, remote::Request::CatalogCheck)?;
            serde_json::from_value(relayed).map_err(CommandError::internal)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let l = state.localizer()?;
            Ok(pmca_app::catalog_check::check_camera(&l, &mut progress(app))?)
        }
    })
    .await
}

/// Check the catalogue against a `Backup.bin`, from the firmware version given.
#[tauri::command]
pub(crate) fn catalog_check_file(
    path: String,
    firmware: Option<String>,
) -> Result<CatalogCheck, CommandError> {
    let image = std::fs::read(&path).map_err(CommandError::internal)?;
    let firmware = firmware.map(|f| f.trim().to_string()).filter(|f| !f.is_empty());
    Ok(pmca_app::catalog_check::check_image(&image, firmware, None)?)
}

/// Check the catalogue through the camera's remote interface: each setting is
/// changed for a moment and set back. The camera has to be in "PC Remote".
#[tauri::command]
pub(crate) async fn catalog_check_remote(app: AppHandle) -> Result<RemoteCheck, CommandError> {
    with_camera(app, move |app, state| {
        let l = state.localizer()?;
        Ok(pmca_app::remote_check::run(&l, &mut progress(app), false)?)
    })
    .await
}

/// The confirmed places of a remote check in the catalogue's formats.
#[tauri::command]
pub(crate) fn catalog_remote_contribution(report: RemoteCheck) -> String {
    pmca_app::remote_check::contribution(&report)
}
