//! Saving the camera's whole backup image and writing one back.
//!
//! Saving writes into the library's backup folder. Restoring takes the path
//! the view already let the user choose (dropped, browsed or picked from the
//! library), so the file is named and shown before the warnings.

use pmca_app::backup::{BackupRestoreOutcome, BackupSaveOutcome};

use crate::*;

/// Read the camera's backup image and save it into the library's backup folder.
///
/// The file is marked as read from the camera; the library hands out copies.
#[tauri::command(async)]
pub(crate) fn backup_save(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<BackupSaveOutcome>, CommandError> {
    let l = state.localizer()?;
    let name = format!("Backup_{}.bin", pmca_app::library::stamp());
    let path = pmca_app::library::save_target(&l, pmca_app::library::Tab::Backup, &name)?;
    let _camera = state.lock_camera();
    if !state.holds_session() {
        pmca_app::service_mode::release_leftovers(&l)?;
    }
    #[cfg(target_os = "macos")]
    let outcome: BackupSaveOutcome = {
        let relayed =
            remote::call(&app, &state, remote::Request::BackupSave { path: path.clone() })?;
        pmca_app::ownership::return_paths(std::slice::from_ref(&path));
        serde_json::from_value(relayed).map_err(CommandError::internal)?
    };
    #[cfg(not(target_os = "macos"))]
    let outcome = pmca_app::backup::save(&l, &mut progress(&app), &path)?;
    pmca_app::library::saved(&path, true)?;
    Ok(Some(outcome))
}

/// Write the backup image at `path` back to the connected camera.
///
/// The view chose and showed `path` before asking for confirmation, so this
/// opens no dialog of its own. `allow_other_camera` is set only after the view
/// showed the warning for an image of another camera body and the user
/// confirmed it.
#[tauri::command]
pub(crate) async fn backup_restore(
    app: AppHandle,
    path: String,
    allow_other_camera: Option<bool>,
) -> Result<BackupRestoreOutcome, CommandError> {
    let allow_other_camera = allow_other_camera.unwrap_or(false);
    with_camera(app, move |app, state| {
        let path = std::path::PathBuf::from(&path);
        #[cfg(target_os = "macos")]
        {
            let relayed = remote::call(
                app,
                state,
                remote::Request::BackupRestore { path, allow_other_camera },
            )?;
            pmca_app::ownership::return_user_data();
            serde_json::from_value(relayed).map_err(CommandError::internal)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let l = state.localizer()?;
            Ok(pmca_app::backup::restore(&l, &mut progress(app), &path, allow_other_camera)?)
        }
    })
    .await
}
