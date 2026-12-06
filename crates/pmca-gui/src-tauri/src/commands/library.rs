//! The library page and the "From the library…" picker.
//!
//! Every dialog that picks a file or folder runs here, so the window never
//! names a path to write to; it only ever names a library file by its id.

use std::collections::BTreeMap;

use pmca_app::library::{self, Listing, Tab};

use crate::*;

/// A listing plus the columns each group shows, both from `pmca-app`.
#[derive(serde::Serialize)]
pub(crate) struct LibraryView {
    listing: Listing,
    columns: BTreeMap<&'static str, &'static [&'static str]>,
}

/// Every file in the library, read from its folder now; new or changed files
/// are read whole, with progress.
#[tauri::command(async)]
pub(crate) fn library_list(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LibraryView, CommandError> {
    let listing = library::list_with(&state.localizer()?, &mut progress(&app))?;
    let columns = Tab::ALL.into_iter().map(|tab| (tab.id(), library::columns(tab))).collect();
    Ok(LibraryView { listing, columns })
}

/// A value that changes whenever the library folder does; cheap to poll.
#[tauri::command(async)]
pub(crate) fn library_fingerprint(state: State<'_, AppState>) -> Result<String, CommandError> {
    Ok(library::fingerprint(&state.localizer()?)?)
}

/// Where the library is, and whether the user chose that folder.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LibraryFolder {
    path: Option<String>,
    chosen: bool,
}

fn library_folder_state() -> LibraryFolder {
    LibraryFolder {
        path: library::location().map(|p| p.display().to_string()),
        chosen: library::chosen_dir().is_some(),
    }
}

/// The library folder.
#[tauri::command]
pub(crate) fn library_folder() -> LibraryFolder {
    library_folder_state()
}

/// How many files the current library folder holds, to ask what becomes of them.
#[tauri::command(async)]
pub(crate) fn library_file_count(state: State<'_, AppState>) -> Result<usize, CommandError> {
    Ok(library::file_count(&state.localizer()?)?)
}

/// The folder now in use, and what was carried into it.
#[derive(serde::Serialize)]
pub(crate) struct LibraryMoved {
    folder: LibraryFolder,
    relocated: library::Relocated,
}

/// Let the user pick another library folder and move, copy or leave the
/// files of the current one; `None` when the dialog was dismissed.
#[tauri::command(async)]
pub(crate) fn library_choose_folder(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    transfer: library::Transfer,
) -> Result<Option<LibraryMoved>, CommandError> {
    let Some(picked) = app.dialog().file().set_parent(&window).blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = picked.into_path().map_err(CommandError::internal)?;
    let relocated =
        library::relocate(&state.localizer()?, Some(&folder), transfer, &mut progress(&app))?;
    Ok(Some(LibraryMoved { folder: library_folder_state(), relocated }))
}

/// Return to the default library folder, moving, copying or leaving the files
/// of the current one.
#[tauri::command(async)]
pub(crate) fn library_reset_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    transfer: library::Transfer,
) -> Result<LibraryMoved, CommandError> {
    let relocated = library::relocate(&state.localizer()?, None, transfer, &mut progress(&app))?;
    Ok(LibraryMoved { folder: library_folder_state(), relocated })
}

/// Pick a file and copy it into the library; `None` when dismissed.
#[tauri::command(async)]
pub(crate) fn library_import(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<library::FileImport>, CommandError> {
    let Some(picked) = app.dialog().file().set_parent(&window).blocking_pick_file() else {
        return Ok(None);
    };
    let source = picked.into_path().map_err(CommandError::internal)?;
    Ok(Some(library::import(&state.localizer()?, &source, false)?))
}

/// What an import brought in: one file, or the counts of a folder.
#[derive(serde::Serialize)]
pub(crate) struct Imported {
    file: Option<library::FileImport>,
    folder: Option<library::FolderImport>,
}

fn import_any(
    app: &AppHandle,
    state: &AppState,
    path: &Path,
    force: bool,
) -> Result<Imported, CommandError> {
    let l = state.localizer()?;
    Ok(if path.is_dir() {
        let folder = library::import_folder(&l, path, &mut progress(app))?;
        Imported { file: None, folder: Some(folder) }
    } else {
        Imported { file: Some(library::import(&l, path, force)?), folder: None }
    })
}

/// Copy a dropped or chosen file or folder into the library, reporting a
/// folder's progress. `force` imports a file its `.sha256` contradicts.
#[tauri::command(async)]
pub(crate) fn library_import_path(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    force: Option<bool>,
) -> Result<Imported, CommandError> {
    import_any(&app, &state, Path::new(&path), force.unwrap_or(false))
}

/// Copy a library file into a folder the user picks; `None` when dismissed.
#[tauri::command(async)]
pub(crate) fn library_export(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    id: String,
    sha256: bool,
) -> Result<Option<String>, CommandError> {
    let Some(picked) = app.dialog().file().set_parent(&window).blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = picked.into_path().map_err(CommandError::internal)?;
    let written = library::export(&state.localizer()?, &id, &folder, sha256)?;
    Ok(Some(absolute_display(&written)))
}

/// Move a library file to the recycle bin. The window has asked first.
#[tauri::command(async)]
pub(crate) fn library_delete(
    state: State<'_, AppState>,
    id: String,
    unprotect: bool,
) -> Result<(), CommandError> {
    library::delete(&state.localizer()?, &id, unprotect)?;
    Ok(())
}

/// Move several library files to the recycle bin, or delete them for good
/// with `permanently`, reporting how far it is; their number.
#[tauri::command(async)]
pub(crate) fn library_delete_many(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
    unprotect: bool,
    permanently: bool,
) -> Result<usize, CommandError> {
    Ok(library::delete_many_with(
        &state.localizer()?,
        &ids,
        unprotect,
        permanently,
        &mut progress(&app),
    )?)
}

/// Whether `bytes` of library files fit into the recycle bin together. The
/// window adds the sizes up from its list, so no listing is read here.
#[tauri::command(async)]
pub(crate) fn library_bin_check(
    state: State<'_, AppState>,
    bytes: u64,
) -> Result<library::BinCheck, CommandError> {
    Ok(library::bin_check_bytes(&state.localizer()?, bytes)?)
}

/// Copy several library files into a folder the user picks; `None` when dismissed.
#[tauri::command(async)]
pub(crate) fn library_export_many(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    ids: Vec<String>,
    sha256: bool,
) -> Result<Option<library::BatchExport>, CommandError> {
    let Some(picked) = app.dialog().file().set_parent(&window).blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = picked.into_path().map_err(CommandError::internal)?;
    Ok(Some(library::export_many(&state.localizer()?, &ids, &folder, sha256)?))
}

/// Rename a library file in its folder.
#[tauri::command(async)]
pub(crate) fn library_rename(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<library::LibraryFile, CommandError> {
    Ok(library::rename(&state.localizer()?, &id, &name)?)
}

/// Groups of files with identical content, oldest first.
#[tauri::command(async)]
pub(crate) fn library_duplicates(
    state: State<'_, AppState>,
) -> Result<Vec<Vec<String>>, CommandError> {
    Ok(library::duplicates(&state.localizer()?)?)
}

/// The absolute path of a library file, to hand to the page that loads it.
#[tauri::command(async)]
pub(crate) fn library_path(state: State<'_, AppState>, id: String) -> Result<String, CommandError> {
    let (_, path) = library::path_of(&state.localizer()?, &id)?;
    Ok(absolute_display(&path))
}

/// Read files again, every byte; all of them when `ids` is empty.
#[tauri::command(async)]
pub(crate) fn library_verify(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<library::VerifyReport, CommandError> {
    Ok(library::verify(&state.localizer()?, &ids, &mut progress(&app))?)
}

/// Take a changed file's content as its new baseline. The window has asked first.
#[tauri::command(async)]
pub(crate) fn library_accept(
    state: State<'_, AppState>,
    id: String,
) -> Result<library::LibraryFile, CommandError> {
    Ok(library::accept(&state.localizer()?, &id)?)
}

/// Set or clear a file's note.
#[tauri::command(async)]
pub(crate) fn library_note(
    state: State<'_, AppState>,
    id: String,
    note: Option<String>,
) -> Result<library::LibraryFile, CommandError> {
    Ok(library::set_note(&state.localizer()?, &id, note.as_deref())?)
}

/// Add a tag to a file, or remove it.
#[tauri::command(async)]
pub(crate) fn library_tag(
    state: State<'_, AppState>,
    id: String,
    tag: String,
    add: bool,
) -> Result<library::LibraryFile, CommandError> {
    Ok(library::tag(&state.localizer()?, &id, &tag, add)?)
}

/// Write-protect files, or lift it; their number.
#[tauri::command(async)]
pub(crate) fn library_protect(
    state: State<'_, AppState>,
    ids: Vec<String>,
    on: bool,
) -> Result<usize, CommandError> {
    Ok(library::protect(&state.localizer()?, &ids, on)?)
}

/// Whether firmware and backups are write-protected as they come in.
#[tauri::command]
pub(crate) fn library_auto_protect() -> bool {
    library::auto_protect()
}

/// Switch write-protecting firmware and backups as they come in.
#[tauri::command]
pub(crate) fn library_set_auto_protect(on: bool) -> Result<bool, CommandError> {
    library::set_auto_protect(on)?;
    Ok(library::auto_protect())
}

/// The backups a clean-up keeping the newest `keep` per camera would remove.
#[tauri::command(async)]
pub(crate) fn library_cleanup(
    state: State<'_, AppState>,
    keep: usize,
) -> Result<Vec<String>, CommandError> {
    let listing = library::list(&state.localizer()?)?;
    Ok(library::cleanup(&listing, keep))
}

/// Show a file in the system's file manager.
#[tauri::command(async)]
pub(crate) fn library_reveal(state: State<'_, AppState>, id: String) -> Result<(), CommandError> {
    Ok(library::reveal(&state.localizer()?, &id)?)
}

/// Give a document a label, or clear it.
#[tauri::command(async)]
pub(crate) fn library_category(
    state: State<'_, AppState>,
    id: String,
    category: Option<String>,
) -> Result<library::LibraryFile, CommandError> {
    Ok(library::set_category(&state.localizer()?, &id, category.as_deref())?)
}

/// The memory cards the computer sees now, those in a camera first.
#[tauri::command(async)]
pub(crate) fn card_list() -> pmca_app::card::Cards {
    pmca_app::card::cards()
}

/// Write a camera update file as `BODYDATA.DAT` to a card the scan found, or,
/// with no card given, to a folder the user picks; `None` when dismissed.
#[tauri::command(async)]
pub(crate) fn library_copy_to_card(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    id: String,
    card: Option<String>,
    overwrite: bool,
) -> Result<Option<pmca_app::card::CardCopy>, CommandError> {
    let l = state.localizer()?;
    let target = match card {
        // A card the scan found, or a folder a dialog returned earlier; never another place.
        Some(root) => {
            let found = pmca_app::card::cards();
            match found.cards.iter().find(|c| c.root == root) {
                Some(card) => PathBuf::from(&card.root),
                None => state.chosen_path(&root).map_err(|_| {
                    CommandError::from(pmca_app::Error::Operation(l.tr("card-gone")))
                })?,
            }
        }
        None => match app.dialog().file().set_parent(&window).blocking_pick_folder() {
            Some(picked) => picked.into_path().map_err(CommandError::internal)?,
            None => return Ok(None),
        },
    };
    Ok(Some(pmca_app::card::copy_to_card(&l, &id, &target, overwrite, &mut progress(&app))?))
}

/// The text of a document, to show it in the window.
#[tauri::command(async)]
pub(crate) fn library_document_text(
    state: State<'_, AppState>,
    id: String,
) -> Result<String, CommandError> {
    Ok(library::document_text(&state.localizer()?, &id)?)
}

/// The pictures attached to a library file.
#[tauri::command(async)]
pub(crate) fn library_attachments(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<library::attachments::Attachment>, CommandError> {
    Ok(library::attachments::list(&state.localizer()?, &id)?)
}

/// Let the user pick pictures and attach copies of them to a library file;
/// the pictures it has afterwards, or `None` when the dialog was dismissed.
#[tauri::command(async)]
pub(crate) fn library_attach(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<Vec<library::attachments::Attachment>>, CommandError> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("Image", &["jpg", "jpeg", "png", "webp", "gif"])
        .blocking_pick_files()
    else {
        return Ok(None);
    };
    let mut paths = Vec::with_capacity(picked.len());
    for file in picked {
        paths.push(file.into_path().map_err(CommandError::internal)?);
    }
    Ok(Some(library::attachments::add(&state.localizer()?, &id, &paths)?))
}

/// Remove a picture from a library file.
#[tauri::command(async)]
pub(crate) fn library_attachment_remove(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<(), CommandError> {
    Ok(library::attachments::remove(&state.localizer()?, &id, &name)?)
}

/// The bytes of one attached picture, to show it.
#[tauri::command(async)]
pub(crate) fn library_attachment_data(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<tauri::ipc::Response, CommandError> {
    Ok(tauri::ipc::Response::new(library::attachments::data(&state.localizer()?, &id, &name)?))
}
