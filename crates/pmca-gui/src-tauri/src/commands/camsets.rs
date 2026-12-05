//! Settings files (`CAMSET*.DAT`) on memory cards and in folders the user chose.
//!
//! Places are named as for LUTs: a card the scan found, or a folder or file a
//! dialog here returned. Library files are named by their id.

use pmca_app::camsets::{CamsetCopy, CamsetListing, CamsetRef};

use crate::*;

/// A card the scan finds now, or a folder a dialog returned earlier.
fn place(state: &AppState, root: &str) -> Result<PathBuf, CommandError> {
    if pmca_app::card::cards().cards.iter().any(|card| card.root == root) {
        return Ok(PathBuf::from(root));
    }
    match state.chosen_path(root) {
        Ok(path) => Ok(path),
        Err(_) => Err(pmca_app::Error::Operation(state.localizer()?.tr("card-gone")).into()),
    }
}

/// Let the user pick one settings file to write; `None` when dismissed.
#[tauri::command(async)]
pub(crate) fn camset_pick_file(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<String>, CommandError> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("CAMSET", &["DAT", "dat"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(CommandError::internal)?.display().to_string();
    state.remember_chosen(&path)?;
    Ok(Some(path))
}

/// The settings files on a card or in a folder.
#[tauri::command(async)]
pub(crate) fn camset_list(
    state: State<'_, AppState>,
    root: String,
) -> Result<CamsetListing, CommandError> {
    Ok(pmca_app::camsets::list(&place(&state, &root)?)?)
}

/// Write one settings file, a picked file or a library file by id, to a card
/// as `CAMSETnn.DAT`.
#[tauri::command(async)]
pub(crate) fn camset_write(
    state: State<'_, AppState>,
    root: String,
    file: Option<String>,
    id: Option<String>,
    number: u8,
    overwrite: bool,
) -> Result<CamsetCopy, CommandError> {
    let l = state.localizer()?;
    let target = place(&state, &root)?;
    let source = match (file, id) {
        (Some(file), _) => state.chosen_path(&file)?,
        (None, Some(id)) => pmca_app::library::path_of(&l, &id)?.1,
        (None, None) => return Err(CommandError::internal("no settings file named")),
    };
    Ok(pmca_app::camsets::write(&l, &source, &target, number, overwrite)?)
}

/// Copy settings files off a card or folder: into the library, or into a chosen folder.
#[tauri::command(async)]
pub(crate) fn camset_backup(
    state: State<'_, AppState>,
    root: String,
    picks: Vec<CamsetRef>,
    folder: Option<String>,
) -> Result<Vec<CamsetCopy>, CommandError> {
    let l = state.localizer()?;
    let source = place(&state, &root)?;
    let target = folder.map(|f| state.chosen_path(&f)).transpose()?;
    Ok(pmca_app::camsets::backup(&l, &source, &picks, target.as_deref())?)
}

/// Delete settings files from a card or folder.
#[tauri::command(async)]
pub(crate) fn camset_delete(
    state: State<'_, AppState>,
    root: String,
    picks: Vec<CamsetRef>,
) -> Result<usize, CommandError> {
    let l = state.localizer()?;
    let source = place(&state, &root)?;
    Ok(pmca_app::camsets::delete(&l, &source, &picks)?)
}
