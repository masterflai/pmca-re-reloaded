//! The Chinese menu fonts: check them, and put missing ones back.
//!
//! Restoring takes the folder the view let the user choose, so the folder is
//! named before the confirmation.

use pmca_app::fonts::FontReport;

use crate::*;

/// Check the Chinese menu fonts of the connected camera. Only reads.
#[tauri::command]
pub(crate) async fn fonts_inspect(app: AppHandle) -> Result<FontReport, CommandError> {
    with_camera(app, move |app, state| {
        #[cfg(target_os = "macos")]
        {
            let relayed = remote::call(app, state, remote::Request::FontsInspect)?;
            serde_json::from_value(relayed).map_err(CommandError::internal)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let l = state.localizer()?;
            Ok(pmca_app::fonts::inspect(&l, &mut progress(app))?)
        }
    })
    .await
}

/// Write the missing fonts from `dir` to the connected camera.
#[tauri::command]
pub(crate) async fn fonts_restore(app: AppHandle, dir: String) -> Result<FontReport, CommandError> {
    with_camera(app, move |app, state| {
        let dir = std::path::PathBuf::from(&dir);
        #[cfg(target_os = "macos")]
        {
            let relayed = remote::call(app, state, remote::Request::FontsRestore { dir })?;
            serde_json::from_value(relayed).map_err(CommandError::internal)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let l = state.localizer()?;
            Ok(pmca_app::fonts::restore(&l, &mut progress(app), &dir)?)
        }
    })
    .await
}
