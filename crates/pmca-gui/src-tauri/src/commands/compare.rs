//! Reading a settings store out as JSON and comparing several of them.
//!
//! Only [`compare_dump_camera`] touches a camera; the other three work on
//! files alone and need neither the camera lock nor elevated rights.
//!
//! The comparison is kept in [`AppState`] rather than handed back and forth:
//! a real image holds thousands of properties, and sending the whole result
//! into the webview only to send it back for an export would move several
//! megabytes through the IPC channel for no gain.
//!
//! Values that may be sensitive ([`pmca_app::sensitive`]) reach the webview
//! only when the user asked to see them, and an export carries them only when
//! the user asked for that too.

use crate::*;

use pmca_app::compare::Privacy;

/// A comparison as it was asked for, so an export can repeat it the other way.
pub(crate) struct Comparison {
    paths: Vec<PathBuf>,
    options: pmca_app::compare::CompareOptions,
    report: pmca_app::compare::CompareReport,
}

/// The catalogue of values that may be sensitive, in the user's language.
#[tauri::command(async)]
pub(crate) fn privacy_catalog(
    state: State<'_, AppState>,
) -> Result<pmca_app::sensitive::Catalog, CommandError> {
    Ok(pmca_app::sensitive::catalog(&state.localizer()?))
}

/// Read the connected camera and write a dump of it into `folder`.
///
/// The one command here that needs the camera, so it takes the camera lock
/// and goes through the elevated helper on macOS, like every other
/// service-mode operation.
#[tauri::command]
pub(crate) async fn compare_dump_camera(
    app: AppHandle,
    folder: String,
    include_sensitive: bool,
    keep_image: bool,
) -> Result<pmca_app::compare::DumpSummary, CommandError> {
    with_camera(app, move |app, state| {
        let folder = state.chosen_path(&folder)?;
        #[cfg(target_os = "macos")]
        {
            let relayed = remote::call(
                app,
                state,
                remote::Request::CompareDumpCamera {
                    folder: folder.clone(),
                    include_sensitive,
                    keep_image,
                },
            )?;
            pmca_app::ownership::return_paths(&[folder]);
            serde_json::from_value(relayed).map_err(CommandError::internal)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let l = state.localizer()?;
            Ok(pmca_app::compare::dump_camera(
                &l,
                &mut progress(app),
                &folder,
                Privacy::including(include_sensitive),
                keep_image,
            )?)
        }
    })
    .await
}

/// Read a dump or a backup image and report what it holds, writing nothing.
///
/// What the list of dumps shows beside each entry: which camera it came from
/// and how much it holds. Without this a dump somebody else made would appear
/// as a file name and nothing else.
#[tauri::command]
pub(crate) async fn compare_inspect(
    app: AppHandle,
    path: String,
) -> Result<pmca_app::compare::DumpSummary, CommandError> {
    in_background(move || {
        let state = app.state::<AppState>();
        let localizer = state.localizer()?;
        let path = PathBuf::from(path);
        let dump = pmca_app::compare::read_dump(&localizer, &path, Privacy::Mask)?;
        Ok(dump.summary(&path, None))
    })
    .await
}

/// Where every value of a dump or backup image lies, for pointing at a map.
///
/// Read once per map so pointing needs no round trip per pixel. Values that
/// may be sensitive come along only with `reveal`.
#[tauri::command]
pub(crate) async fn compare_index(
    app: AppHandle,
    path: String,
    reveal: Option<bool>,
) -> Result<Vec<pmca_app::compare::IndexImage>, CommandError> {
    in_background(move || {
        let state = app.state::<AppState>();
        let localizer = state.localizer()?;
        let privacy = Privacy::including(reveal.unwrap_or(false));
        let dump = pmca_app::compare::read_dump(&localizer, &PathBuf::from(path), privacy)?;
        Ok(pmca_app::compare::image_index(&dump))
    })
    .await
}

/// Ask for the folder the dumps of a session are written to.
///
/// `None` when the dialog was dismissed.
#[tauri::command(async)]
pub(crate) fn compare_pick_folder(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<String>, CommandError> {
    let picked =
        app.dialog().file().set_parent(&window).blocking_pick_folder().map(|p| p.to_string());
    if let Some(folder) = &picked {
        state.remember_chosen(folder)?;
    }
    Ok(picked)
}

/// The folder the view offers before anyone has chosen one.
#[tauri::command(async)]
pub(crate) fn compare_default_folder(
    state: State<'_, AppState>,
) -> Result<Option<String>, CommandError> {
    let folder = pmca_app::compare::default_folder().map(|p| p.display().to_string());
    if let Some(folder) = &folder {
        state.remember_chosen(folder)?;
    }
    Ok(folder)
}

/// Turn a backup image into a dump in `folder`.
#[tauri::command]
pub(crate) async fn compare_dump(
    app: AppHandle,
    input: String,
    folder: String,
    include_sensitive: bool,
) -> Result<pmca_app::compare::DumpSummary, CommandError> {
    in_background(move || {
        let state = app.state::<AppState>();
        let localizer = state.localizer()?;
        let folder = state.chosen_path(&folder)?;
        Ok(pmca_app::compare::dump_image_file(
            &localizer,
            &PathBuf::from(input),
            &folder,
            Privacy::including(include_sensitive),
        )?)
    })
    .await
}

/// Compare two or more dumps or images and keep the result for an export.
///
/// With `reveal`, values that may be sensitive are compared and shown as the
/// files hold them; otherwise they are replaced in every source first.
#[tauri::command]
pub(crate) async fn compare_run(
    app: AppHandle,
    paths: Vec<String>,
    similar_distance: usize,
    auto_noise: bool,
    align_by_name: Option<bool>,
    reveal: Option<bool>,
) -> Result<pmca_app::compare::CompareReport, CommandError> {
    in_background(move || {
        let state = app.state::<AppState>();
        let localizer = state.localizer()?;
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let options = pmca_app::compare::CompareOptions {
            similar_distance,
            auto_noise,
            align_by_name: align_by_name.unwrap_or(false),
            privacy: Privacy::including(reveal.unwrap_or(false)),
            ..pmca_app::compare::CompareOptions::default()
        };
        let report = pmca_app::compare::compare_paths(&localizer, &paths, &options)?;
        *state.comparison.lock().map_err(CommandError::internal)? =
            Some(Comparison { paths, options, report: report.clone() });
        Ok(report)
    })
    .await
}

/// Write the comparison that was last run out as JSON, keeping only the rows
/// the filter asks for. Returns how many rows were written.
///
/// The values that may be sensitive go in only with `include_sensitive`; when
/// that differs from what the screen shows, the comparison is run again the
/// other way, since replacing a value changes how its row compares.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn compare_export(
    app: AppHandle,
    path: String,
    classes: Vec<String>,
    only_writable: bool,
    only_named: bool,
    only_fw_named: bool,
    only_switches: bool,
    include_sensitive: Option<bool>,
) -> Result<usize, CommandError> {
    in_background(move || {
        let state = app.state::<AppState>();
        let localizer = state.localizer()?;
        let path = state.chosen_path(&path)?;
        let wanted = Privacy::including(include_sensitive.unwrap_or(false));
        let report = {
            let guard = state.comparison.lock().map_err(CommandError::internal)?;
            let last = guard
                .as_ref()
                .ok_or_else(|| CommandError::localized(localizer.tr("compare-needs-two")))?;
            if last.options.privacy == wanted {
                last.report.clone()
            } else {
                let options =
                    pmca_app::compare::CompareOptions { privacy: wanted, ..last.options.clone() };
                pmca_app::compare::compare_paths(&localizer, &last.paths, &options)?
            }
        };
        let filter = pmca_app::compare::Filter {
            classes: classes.into_iter().collect(),
            only_writable,
            only_named,
            only_fw_named,
            only_switches,
        };
        let narrowed = report.filtered(&filter);
        pmca_app::compare::save(&narrowed, &path)?;
        Ok(narrowed.rows.len())
    })
    .await
}

/// Forget the comparison, so leaving the page does not keep a large report in
/// memory for the rest of the session.
#[tauri::command(async)]
pub(crate) fn compare_close(state: State<'_, AppState>) -> Result<(), CommandError> {
    *state.comparison.lock().map_err(CommandError::internal)? = None;
    Ok(())
}

/// Read a dump or a backup image for the memory view and say what it holds.
///
/// With `after`, the store already open is kept underneath, so every value
/// that changed between the two readings is marked. Values that may be
/// sensitive are shown only with `reveal`.
#[tauri::command]
pub(crate) async fn memory_open(
    app: AppHandle,
    path: String,
    after: bool,
    reveal: Option<bool>,
) -> Result<pmca_app::memory::MemoryInfo, CommandError> {
    in_background(move || {
        let state = app.state::<AppState>();
        let localizer = state.localizer()?;
        let path = PathBuf::from(path);
        let dump = pmca_app::memory::open(&localizer, &path)?;
        let mut slot = state.memory.lock().map_err(CommandError::internal)?;
        let mut memory = match slot.as_ref() {
            Some(previous) if after => pmca_app::memory::Memory::after(dump, previous),
            _ => pmca_app::memory::Memory::new(dump),
        };
        memory.reveal(reveal.unwrap_or(false));
        let info = pmca_app::memory::info(&memory, &own_names(&memory), &path);
        *slot = Some(memory);
        Ok(info)
    })
    .await
}

/// Show the values that may be sensitive as they are, or replaced again.
#[tauri::command(async)]
pub(crate) fn memory_reveal(state: State<'_, AppState>, on: bool) -> Result<(), CommandError> {
    with_memory_mut(&state, |m| m.reveal(on))
}

/// The own names for the camera the memory view shows.
fn own_names(
    memory: &pmca_app::memory::Memory,
) -> std::collections::BTreeMap<String, pmca_app::own_names::OwnName> {
    memory.dump.camera.model.as_deref().map(pmca_app::own_names::for_model).unwrap_or_default()
}

/// Run `f` on the store the memory view holds.
fn with_memory<T>(
    state: &AppState,
    f: impl FnOnce(&pmca_app::memory::Memory) -> T,
) -> Result<T, CommandError> {
    let guard = state.memory.lock().map_err(CommandError::internal)?;
    let memory = guard.as_ref().ok_or_else(|| CommandError::internal("no store is open"))?;
    Ok(f(memory))
}

/// Run `f` on the store the memory view holds, able to change how it is shown.
fn with_memory_mut<T>(
    state: &AppState,
    f: impl FnOnce(&mut pmca_app::memory::Memory) -> T,
) -> Result<T, CommandError> {
    let mut guard = state.memory.lock().map_err(CommandError::internal)?;
    let memory = guard.as_mut().ok_or_else(|| CommandError::internal("no store is open"))?;
    Ok(f(memory))
}

/// The groups of the store that hold rows the query keeps.
#[tauri::command(async)]
pub(crate) fn memory_groups(
    state: State<'_, AppState>,
    query: pmca_app::memory::MemoryQuery,
) -> Result<Vec<pmca_app::memory::MemoryGroup>, CommandError> {
    with_memory(&state, |m| pmca_app::memory::groups(m, &own_names(m), &query))
}

/// One filtered page of the store the memory view holds.
#[tauri::command(async)]
pub(crate) fn memory_page(
    state: State<'_, AppState>,
    query: pmca_app::memory::MemoryQuery,
) -> Result<pmca_app::memory::MemoryPage, CommandError> {
    with_memory(&state, |m| pmca_app::memory::page(m, &own_names(m), &query))
}

/// Everything about one property of the store.
#[tauri::command(async)]
pub(crate) fn memory_detail(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<pmca_app::memory::MemoryDetail>, CommandError> {
    with_memory(&state, |m| pmca_app::memory::detail(m, &own_names(m), &id))
}

/// Give a property of the shown camera an own name and note; both empty removes them.
#[tauri::command(async)]
pub(crate) fn memory_set_own(
    state: State<'_, AppState>,
    id: String,
    name: String,
    note: String,
) -> Result<(), CommandError> {
    let localizer = state.localizer()?;
    let model = with_memory(&state, |m| m.dump.camera.model.clone())?
        .ok_or_else(|| CommandError::localized(localizer.tr("own-name-invalid")))?;
    Ok(pmca_app::own_names::set(&localizer, &model, &id, &name, &note)?)
}

/// Name what the camera showed for a property's current value; an empty label forgets it.
///
/// Refused for a value that may be sensitive: the name would go into a plugin
/// that is made to be shared, and with it the value it names.
#[tauri::command(async)]
pub(crate) fn memory_set_value(
    state: State<'_, AppState>,
    id: String,
    label: String,
) -> Result<(), CommandError> {
    let localizer = state.localizer()?;
    let invalid = || CommandError::localized(localizer.tr("own-name-invalid"));
    let (model, value) = with_memory(&state, |m| {
        let p = m
            .dump
            .properties
            .iter()
            .find(|p| p.id == id)
            .filter(|p| !p.redacted && p.sensitive.is_none())?;
        let bytes: Vec<u8> =
            p.hex.split_whitespace().filter_map(|b| u8::from_str_radix(b, 16).ok()).collect();
        Some((m.dump.camera.model.clone()?, pmca_app::names::value_of(&bytes)?))
    })?
    .ok_or_else(invalid)?;
    Ok(pmca_app::own_names::set_value(&localizer, &model, &id, value, &label)?)
}

/// Remove every own name of the shown camera's model; how many there were.
#[tauri::command(async)]
pub(crate) fn memory_clear_own(state: State<'_, AppState>) -> Result<usize, CommandError> {
    let Some(model) = with_memory(&state, |m| m.dump.camera.model.clone())? else { return Ok(0) };
    Ok(pmca_app::own_names::clear(&model)?)
}

/// Save the rows the query keeps as CSV, to a path the user picks. The path, or
/// `None` when the dialog was dismissed.
///
/// Values that may be sensitive go in only with `include_sensitive`, whatever
/// the screen shows.
#[tauri::command(async)]
pub(crate) fn memory_export_csv(
    app: AppHandle,
    window: Window,
    query: pmca_app::memory::MemoryQuery,
    include_sensitive: Option<bool>,
) -> Result<Option<String>, CommandError> {
    let state = app.state::<AppState>();
    let (csv, stem) = with_memory_mut(&state, |m| {
        let shown = m.revealed();
        m.reveal(include_sensitive.unwrap_or(false));
        let out = (pmca_app::memory::csv(m, &own_names(m), &query), m.dump.stem());
        m.reveal(shown);
        out
    })?;
    let picked = app
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("CSV", &["csv"])
        .set_file_name(format!("{stem}.csv"))
        .blocking_save_file();
    let Some(path) = picked else { return Ok(None) };
    let path = path.into_path().map_err(CommandError::internal)?;
    std::fs::write(&path, csv).map_err(pmca_app::Error::from)?;
    Ok(Some(absolute_display(&path)))
}

/// Save the own names of the shown camera's model as a name-table plugin.
#[tauri::command(async)]
pub(crate) fn memory_export_names(
    app: AppHandle,
    window: Window,
) -> Result<Option<String>, CommandError> {
    let state = app.state::<AppState>();
    let localizer = state.localizer()?;
    let model = with_memory(&state, |m| m.dump.camera.model.clone())?
        .ok_or_else(|| CommandError::localized(localizer.tr("own-names-none")))?;
    let picked = app
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter(localizer.tr("file-filter-plugin"), &["pmcaplugin"])
        .set_file_name(format!("own-names-{}.pmcaplugin", model.to_ascii_lowercase()))
        .blocking_save_file();
    let Some(path) = picked else { return Ok(None) };
    let path = path.into_path().map_err(CommandError::internal)?;
    pmca_app::own_names::export(&localizer, &model, &path)?;
    Ok(Some(absolute_display(&path)))
}

/// Forget the store the memory view showed.
#[tauri::command(async)]
pub(crate) fn memory_close(state: State<'_, AppState>) -> Result<(), CommandError> {
    *state.memory.lock().map_err(CommandError::internal)? = None;
    Ok(())
}
