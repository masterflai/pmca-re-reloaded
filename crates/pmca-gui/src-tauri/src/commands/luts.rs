//! LUT files on memory cards and in folders the user chose.
//!
//! The window names places only by what the backend handed it: a card the
//! scan found, or a folder or file a dialog here returned. Library files are
//! named by their id.

use pmca_app::lut::{CardLayout, LutCopy, LutListing, LutOrder, LutRef, PreparedLut};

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

/// Let the user pick a folder (a card in a reader, a folder of LUTs, or where
/// to save them); `None` when dismissed.
#[tauri::command(async)]
pub(crate) fn lut_pick_folder(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<String>, CommandError> {
    let Some(picked) = app.dialog().file().set_parent(&window).blocking_pick_folder() else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(CommandError::internal)?.display().to_string();
    state.remember_chosen(&path)?;
    Ok(Some(path))
}

/// Let the user pick `.cube` files to write; `None` when dismissed.
#[tauri::command(async)]
pub(crate) fn lut_pick_files(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<Vec<String>>, CommandError> {
    let Some(picked) =
        app.dialog().file().set_parent(&window).add_filter("LUT", &["cube"]).blocking_pick_files()
    else {
        return Ok(None);
    };
    let mut paths = Vec::with_capacity(picked.len());
    for file in picked {
        let path = file.into_path().map_err(CommandError::internal)?.display().to_string();
        state.remember_chosen(&path)?;
        paths.push(path);
    }
    Ok(Some(paths))
}

/// The LUTs on a card or in a folder.
#[tauri::command(async)]
pub(crate) fn lut_list(
    state: State<'_, AppState>,
    root: String,
) -> Result<LutListing, CommandError> {
    Ok(pmca_app::lut::list(&place(&state, &root)?)?)
}

/// Write LUTs to a card's import folder, or straight into a chosen folder when
/// `layout` is `None`: picked files and library files by id.
#[allow(clippy::too_many_arguments)]
#[tauri::command(async)]
pub(crate) fn lut_write(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    layout: Option<CardLayout>,
    files: Vec<String>,
    ids: Vec<String>,
    overwrite: bool,
    keep_copy: bool,
) -> Result<Vec<LutCopy>, CommandError> {
    let l = state.localizer()?;
    let target = place(&state, &root)?;
    let mut sources = Vec::with_capacity(files.len() + ids.len());
    for file in &files {
        sources.push(state.chosen_path(file)?);
    }
    for id in &ids {
        sources.push(pmca_app::library::path_of(&l, id)?.1);
    }
    Ok(pmca_app::lut::write(
        &l,
        &sources,
        &target,
        layout,
        overwrite,
        keep_copy,
        &mut progress(&app),
    )?)
}

/// Copy LUTs off a card or folder: into the library, or into a chosen folder.
#[tauri::command(async)]
pub(crate) fn lut_backup(
    state: State<'_, AppState>,
    root: String,
    picks: Vec<LutRef>,
    folder: Option<String>,
) -> Result<Vec<LutCopy>, CommandError> {
    let l = state.localizer()?;
    let source = place(&state, &root)?;
    let target = folder.map(|f| state.chosen_path(&f)).transpose()?;
    Ok(pmca_app::lut::backup(&l, &source, &picks, target.as_deref())?)
}

/// Delete LUTs from a card or folder.
#[tauri::command(async)]
pub(crate) fn lut_delete(
    state: State<'_, AppState>,
    root: String,
    picks: Vec<LutRef>,
) -> Result<usize, CommandError> {
    let l = state.localizer()?;
    let source = place(&state, &root)?;
    Ok(pmca_app::lut::delete(&l, &source, &picks)?)
}

/// Camera-ready copies of library LUTs, into the library.
#[tauri::command(async)]
pub(crate) fn lut_prepare(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<Vec<PreparedLut>, CommandError> {
    let l = state.localizer()?;
    let mut done = Vec::with_capacity(ids.len());
    for id in &ids {
        let (_, path) = pmca_app::library::path_of(&l, id)?;
        done.push(pmca_app::lut::prepare(&l, &path, None)?);
    }
    Ok(done)
}

/// Rebuild a card's LUT import folder with `first` at its start.
#[tauri::command(async)]
pub(crate) fn lut_reorder(
    state: State<'_, AppState>,
    root: String,
    first: Vec<String>,
) -> Result<LutOrder, CommandError> {
    let l = state.localizer()?;
    let card = place(&state, &root)?;
    Ok(pmca_app::lut::reorder(&l, &card, &first)?)
}

/// Width and height of the preview pictures.
const PREVIEW: (usize, usize) = (360, 216);

/// The test picture before and after a library LUT, as RGB bytes: first the
/// picture as `input` encodes it, then after the LUT, each
/// [`PREVIEW`]`.0 × .1` pixels.
#[tauri::command(async)]
pub(crate) fn lut_preview(
    state: State<'_, AppState>,
    id: String,
    input: Option<String>,
) -> Result<tauri::ipc::Response, CommandError> {
    let l = state.localizer()?;
    let (_, path) = pmca_app::library::path_of(&l, &id)?;
    let (before, mut after) =
        pmca_app::lut::preview(&l, &path, input.as_deref(), PREVIEW.0, PREVIEW.1)?;
    let mut bytes = before;
    bytes.append(&mut after);
    Ok(tauri::ipc::Response::new(bytes))
}
