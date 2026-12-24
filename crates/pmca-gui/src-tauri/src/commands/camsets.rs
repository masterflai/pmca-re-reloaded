//! Settings files (`CAMSET*.DAT`) on memory cards and in folders the user chose.
//!
//! Places are named as for LUTs: a card the scan found, or a folder or file a
//! dialog here returned. Library files are named by their id.

use pmca_app::camsets::{CamsetContents, CamsetCopy, CamsetListing, CamsetRef, CardCamset};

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

/// A file picked for writing, with what it says about itself.
type Picked = (String, Option<CardCamset>);

/// Let the user pick settings files to write: each path with what the file
/// says about itself (`None` for a file that is no settings file); `None`
/// when dismissed.
#[tauri::command(async)]
pub(crate) fn camset_pick_files(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<Vec<Picked>>, CommandError> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("CAMSET", &["DAT", "dat"])
        .blocking_pick_files()
    else {
        return Ok(None);
    };
    let mut files = Vec::with_capacity(picked.len());
    for file in picked {
        let path = file.into_path().map_err(CommandError::internal)?;
        let shown = path.display().to_string();
        state.remember_chosen(&shown)?;
        files.push((shown, pmca_app::camsets::describe(&path, None)));
    }
    Ok(Some(files))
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

/// Read the connected camera's settings file into the library. `quiet`, for
/// the automatic read on connecting, answers `None` instead of an error when
/// the camera is not in "PC Remote" or does not offer the file.
#[tauri::command]
pub(crate) async fn camset_read_camera(
    app: AppHandle,
    quiet: bool,
) -> Result<Option<CamsetCopy>, CommandError> {
    with_camera(app, move |_, state| {
        let l = state.localizer()?;
        let outcome = pmca_app::camsets::read_from_camera(&l);
        match outcome {
            Ok(copy) => Ok(Some(copy)),
            Err(_) if quiet => Ok(None),
            Err(e) => Err(e.into()),
        }
    })
    .await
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

/// The memory sets of a library settings file with the user's titles.
#[tauri::command(async)]
pub(crate) fn camset_titles(
    state: State<'_, AppState>,
    id: String,
) -> Result<pmca_app::library::MemoryTitles, CommandError> {
    Ok(pmca_app::library::memory_titles(&state.localizer()?, &id)?)
}

/// Replace the titles of a library settings file's memory sets.
#[tauri::command(async)]
pub(crate) fn camset_set_titles(
    state: State<'_, AppState>,
    id: String,
    titles: std::collections::BTreeMap<String, String>,
) -> Result<pmca_app::library::LibraryFile, CommandError> {
    Ok(pmca_app::library::set_memory_titles(&state.localizer()?, &id, &titles)?)
}

/// The records of a library settings file, named where a table knows them,
/// compared with a second library file when `against` names one.
#[tauri::command(async)]
pub(crate) fn camset_contents(
    state: State<'_, AppState>,
    id: String,
    against: Option<String>,
) -> Result<CamsetContents, CommandError> {
    let l = state.localizer()?;
    let (_, path) = pmca_app::library::path_of(&l, &id)?;
    let other = against.map(|a| pmca_app::library::path_of(&l, &a).map(|(_, p)| p)).transpose()?;
    Ok(pmca_app::camsets::contents(&l, &path, other.as_deref())?)
}
