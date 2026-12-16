//! Checking the settings catalogue against the camera or a backup file.

use pmca_app::catalog_check::CatalogCheck;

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
