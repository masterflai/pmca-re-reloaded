//! File tools that need no camera.

use crate::*;

/// Run one of the file operations that need no camera.
///
/// The six operations are the console's file subcommands; naming them by
/// string keeps the front-end from having to model the request shape, and
/// [`pmca_app::tools`] rejects an unknown one. The two converters write an
/// output file: the window chooses it up front
/// through [`pick_save_path`] and passes it in, and only a place that dialog
/// returned is accepted; if it is empty a save dialog is opened here as a
/// fallback; `None` when dismissed. `library:` puts the output into the
/// library's app folder instead, under a name not yet taken.
#[tauri::command]
pub(crate) async fn run_tool(
    app: AppHandle,
    window: Window,
    operation: String,
    input: String,
    output: Option<String>,
) -> Result<Option<pmca_app::tools::ToolOutcome>, CommandError> {
    in_background(move || {
        let state = app.state::<AppState>();
        let localizer = state.localizer()?;
        let input = PathBuf::from(input);
        let chosen = output.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        let output_name = |extension: &str| {
            input.file_stem().map_or_else(
                || format!("output.{extension}"),
                |stem| format!("{}.{extension}", stem.to_string_lossy()),
            )
        };
        let mut into_library = false;
        let output = match (converted_kind(&operation), chosen) {
            // A converter writing into the library's app folder, under a name not yet taken.
            (Some((_, extension)), Some(path)) if path == pmca_app::library::PREFIX => {
                into_library = true;
                Some(pmca_app::library::save_target(
                    &localizer,
                    pmca_app::library::Tab::Apps,
                    &output_name(extension),
                )?)
            }
            // A converter whose output the window already chose in a dialog.
            (Some(_), Some(path)) => Some(state.chosen_path(&path)?),
            // A converter without one: ask here, as a fallback.
            (Some((kind, extension)), None) => {
                match ask_save_path(&app, &window, state.inner(), kind, &output_name(extension))? {
                    Some(path) => Some(path),
                    None => return Ok(None),
                }
            }
            (None, _) => None,
        };
        let saved = output.clone().filter(|_| into_library);
        let outcome = tool(&localizer, &operation, input, output)?;
        if let Some(path) = saved {
            pmca_app::library::saved(&path, false)?;
        }
        Ok(Some(outcome))
    })
    .await
}

/// Open a save dialog for a converter's output and return the chosen path.
///
/// `None` when the dialog was dismissed. Lets the window show where the result
/// will go before the operation runs, rather than popping a dialog on run.
#[tauri::command(async)]
pub(crate) fn pick_save_path(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    kind: String,
    name: String,
) -> Result<Option<String>, CommandError> {
    let picked =
        ask_save_path(&app, &window, &state, &kind, &name)?.map(|p| p.display().to_string());
    if let Some(path) = &picked {
        state.remember_chosen(path)?;
    }
    Ok(picked)
}

/// The dialog kind and file extension of a converter's output.
fn converted_kind(operation: &str) -> Option<(&'static str, &'static str)> {
    match operation {
        "apk2spk" => Some(("spk", "spk")),
        "spk2apk" => Some(("apk", "apk")),
        _ => None,
    }
}

/// Map a tool name from the window onto its request and run it.
pub(crate) fn tool(
    localizer: &Localizer,
    operation: &str,
    input: PathBuf,
    output: Option<PathBuf>,
) -> Result<pmca_app::tools::ToolOutcome, CommandError> {
    let missing_output = || CommandError {
        code: "tool-output-required".into(),
        message: localizer.tr("tools-file-required"),
        detail: None,
        recovery: None,
    };
    let request = match operation {
        "apk2spk" => pmca_app::tools::ToolRequest::ApkToSpk {
            input,
            output: output.ok_or_else(missing_output)?,
        },
        "spk2apk" => pmca_app::tools::ToolRequest::SpkToApk {
            input,
            output: output.ok_or_else(missing_output)?,
        },
        "print-backup" => pmca_app::tools::ToolRequest::PrintBackup { input },
        "print-usagelog" => pmca_app::tools::ToolRequest::PrintUsageLog { input },
        "guess-firmware" => pmca_app::tools::ToolRequest::GuessFirmware { input },
        "xpd-checksum" => pmca_app::tools::ToolRequest::XpdChecksum { input },
        other => {
            return Err(CommandError {
                code: "unknown-tool".into(),
                message: format!("unknown tool: {other}"),
                detail: Some(other.to_string()),
                recovery: None,
            });
        }
    };
    Ok(pmca_app::tools::run(localizer, &request)?)
}
