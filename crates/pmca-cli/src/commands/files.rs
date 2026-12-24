//! `files`: the library of camera files, read from its folder on every call.

use crate::*;
use pmca_app::library::{
    self, FormatCheck, Integrity, Kind, LibraryFile, Listing, Lookup, Sidecar, Tab,
};

/// A failed lookup, carrying the exit code scripts can tell apart.
#[derive(Debug)]
pub(crate) struct LookupFailed {
    /// 1: nothing matched, 2: several files matched.
    pub code: u8,
    message: String,
}

impl std::fmt::Display for LookupFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LookupFailed {}

fn lookup<'a>(
    l: &Localizer,
    listing: &'a Listing,
    query: &str,
) -> Result<&'a LibraryFile, LookupFailed> {
    library::find(listing, query).map_err(|e| match e {
        Lookup::NotFound => {
            LookupFailed { code: 1, message: l.tr_arg("library-not-found", "query", query) }
        }
        Lookup::Ambiguous(ids) => LookupFailed {
            code: 2,
            message: l.tr_args("library-ambiguous", &[("query", query), ("ids", &ids.join(", "))]),
        },
    })
}

/// A path as given on the command line, or the library file `library:<id|name>` names.
pub(crate) fn input_path(
    l: &Localizer,
    path: &std::path::Path,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    Ok(library::resolve(l, path)?)
}

/// Where to write: the path as given, or a new file in the library for `library:`.
pub(crate) fn output_path(
    l: &Localizer,
    path: &std::path::Path,
    tab: Tab,
    name: &str,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    if library::is_save_target(path) {
        Ok(library::save_target(l, tab, name)?)
    } else {
        Ok(path.to_path_buf())
    }
}

fn kind_name(l: &Localizer, kind: Kind) -> String {
    l.tr(&format!("library-kind-{}", kind.id()))
}

fn size_text(size: u64) -> String {
    match size {
        s if s >= 1 << 30 => format!("{:.1} GiB", s as f64 / f64::from(1u32 << 30)),
        s if s >= 1 << 20 => format!("{:.1} MiB", s as f64 / f64::from(1u32 << 20)),
        s if s >= 1 << 10 => format!("{:.1} KiB", s as f64 / 1024.0),
        s => format!("{s} B"),
    }
}

/// Delete library files: to the recycle bin unless `permanently`, and only
/// when they fit there, since Windows answers a larger selection with an
/// error dialog per file.
fn delete_checked(
    l: &Localizer,
    ids: &[String],
    unprotect: bool,
    permanently: bool,
) -> Result<usize, Box<dyn std::error::Error>> {
    if !permanently {
        let check = library::bin_check(l, ids)?;
        if !check.fits {
            let why = if check.off {
                l.tr("library-bin-off")
            } else {
                l.tr_args(
                    "library-bin-too-small",
                    &[
                        ("size", &size_text(check.bytes)),
                        ("capacity", &size_text(check.capacity.unwrap_or_default())),
                    ],
                )
            };
            return Err(format!("{why} {}", l.tr("library-bin-permanently-hint")).into());
        }
    }
    Ok(library::delete_many(l, ids, unprotect, permanently)?)
}

/// Print rows as columns padded to their widest cell.
fn print_table(rows: &[Vec<String>]) {
    let widths: Vec<usize> = (0..rows.first().map_or(0, Vec::len))
        .map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0))
        .collect();
    for row in rows {
        let line: Vec<String> = row
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell}{}", " ".repeat(width - cell.chars().count())))
            .collect();
        println!("{}", line.join("  ").trim_end());
    }
}

pub(crate) fn files_command(
    l: &Localizer,
    action: &FilesAction,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        FilesAction::List { tab, model, find, json } => {
            let tab = match tab.as_deref() {
                Some(id) => Some(
                    Tab::from_id(id).ok_or_else(|| l.tr_arg("library-unknown-tab", "tab", id))?,
                ),
                None => None,
            };
            let mut listing = library::list(l)?;
            listing.files.retain(|f| {
                tab.is_none_or(|t| f.tab == t)
                    && model.as_deref().is_none_or(|m| {
                        f.meta.model.as_deref().is_some_and(|fm| fm.eq_ignore_ascii_case(m))
                    })
                    && find.as_deref().is_none_or(|text| {
                        let text = text.to_lowercase();
                        f.name.to_lowercase().contains(&text)
                            || f.path.to_lowercase().contains(&text)
                    })
            });
            if *json {
                return emit_json(&listing, None);
            }
            if listing.files.is_empty() {
                println!("{}", l.tr_arg("library-empty", "folder", &listing.root));
                return Ok(());
            }
            let extra: &[&str] = tab.map_or(&[], library::columns);
            let mut header =
                ["library-col-id", "library-col-kind", "library-col-size", "library-col-state"]
                    .iter()
                    .map(|k| l.tr(k))
                    .collect::<Vec<_>>();
            header.extend(extra.iter().map(|f| l.tr(&format!("library-field-{f}"))));
            if tab.is_none() {
                header.push(l.tr("library-col-details"));
            }
            header.push(l.tr("library-col-name"));
            let mut rows = vec![header];
            for f in &listing.files {
                let mut row =
                    vec![f.id.clone(), kind_name(l, f.kind), size_text(f.size), state_text(l, f)];
                row.extend(extra.iter().map(|field| f.meta.get(field).unwrap_or("–").to_string()));
                if tab.is_none() {
                    let details = library::details(f);
                    row.push(if details.is_empty() { "–".into() } else { details });
                }
                row.push(f.path.clone());
                rows.push(row);
            }
            print_table(&rows);
            if listing.truncated {
                eprintln!("{}", l.tr("library-truncated"));
            }
        }
        FilesAction::Info { query, json } => {
            let listing = library::list(l)?;
            let file = lookup(l, &listing, query)?;
            if *json {
                return emit_json(file, None);
            }
            println!("{}: {}", l.tr("library-col-name"), file.name);
            println!("{}: {}", l.tr("library-col-id"), file.id);
            println!("{}: {}", l.tr("library-col-kind"), kind_name(l, file.kind));
            println!("{}: {} ({} B)", l.tr("library-col-size"), size_text(file.size), file.size);
            print_field(l, "library-col-modified", file.modified.as_deref());
            for field in [
                "container",
                "model",
                "modelCode",
                "firmware",
                "region",
                "videoSystem",
                "saved",
                "build",
                "revision",
                "package",
                "version",
                "platform",
                "format",
            ] {
                let value = match (field, file.meta.get(field)) {
                    ("platform", Some(p)) => Some(l.tr(&format!("library-platform-{p}"))),
                    (_, value) => value.map(str::to_string),
                };
                print_field(l, &format!("library-field-{field}"), value.as_deref());
            }
            print_field(l, "library-col-state", Some(&state_text(l, file)));
            if let Some(format) = file.format {
                println!("{}: {}", l.tr("library-field-format-check"), format_text(l, format));
            }
            if let Some(known) = &file.known {
                println!("{}: {}", l.tr("library-field-known"), known_text(l, known));
            }
            if let Some(reason) = file.unrecognised {
                println!("{}", l.tr(&format!("library-unrecognised-{}", kebab(&reason))));
            }
            print_field(l, "library-field-sha256", file.sha256.as_deref());
            print_field(l, "library-field-added", file.added.as_deref());
            print_field(l, "library-field-verified", file.verified.as_deref());
            if !file.tags.is_empty() {
                println!("{}: {}", l.tr("library-field-tags"), file.tags.join(", "));
            }
            print_field(l, "library-field-note", file.note.as_deref());
            if !file.memory_titles.is_empty() {
                let titles: Vec<String> = library::memory_titles(l, &file.id)?
                    .places
                    .iter()
                    .filter_map(|p| {
                        let title = p.title.as_deref()?;
                        Some(format!("{}: {title}", library::memory_place_label(l, p)))
                    })
                    .collect();
                println!("{}: {}", l.tr("camset-titles-heading"), titles.join(", "));
            }
            if let Some(category) = library::category_of(file) {
                println!("{}: {}", l.tr("library-field-category"), category_text(l, category));
            }
            print_field(l, "library-field-changelog", file.changelog.as_deref());
            if !file.twins.is_empty() {
                println!("{}", l.tr_arg("library-twins", "ids", &file.twins.join(", ")));
            }
            println!("{}: {}", l.tr("library-col-path"), file.path);
        }
        FilesAction::Path { query } => {
            let root = pmca_app::library::location().ok_or_else(|| l.tr("library-no-folder"))?;
            let listing = library::list(l)?;
            let file = lookup(l, &listing, query)?;
            println!("{}", library::absolute(&root, file).display());
        }
        FilesAction::Kinds { json } => {
            if *json {
                let kinds: Vec<_> = Kind::ALL
                    .iter()
                    .map(|k| serde_json::json!({ "kind": k.id(), "tab": k.tab().id(), "columns": library::columns(k.tab()) }))
                    .collect();
                return emit_json(
                    &serde_json::json!({ "schema": library::SCHEMA, "kinds": kinds }),
                    None,
                );
            }
            for kind in Kind::ALL {
                println!("{:<10} {:<10} {}", kind.id(), kind.tab().id(), kind_name(l, kind));
            }
        }
        FilesAction::Import { file, .. } if file.is_dir() => {
            let mut sink = |_: pmca_app::ProgressEvent| {};
            let outcome = library::import_folder(l, file, &mut sink)?;
            println!(
                "{}",
                l.tr_args(
                    "library-imported-folder",
                    &[
                        ("count", &outcome.imported.to_string()),
                        ("skipped", &outcome.skipped.to_string())
                    ]
                )
            );
            if outcome.verified > 0 {
                println!(
                    "{}",
                    l.tr_arg("library-sidecar-verified", "count", &outcome.verified.to_string())
                );
            }
            for name in &outcome.mismatched {
                eprintln!("{}", l.tr_arg("library-sidecar-mismatch", "name", name));
            }
        }
        FilesAction::Import { file, force } => {
            let outcome = library::import(l, file, *force)?;
            let name =
                file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let Some(imported) = outcome.file else {
                return Err(format!(
                    "{}\n{}",
                    l.tr_arg("library-sidecar-mismatch", "name", &name),
                    l.tr("library-sidecar-force-hint")
                )
                .into());
            };
            match outcome.sidecar {
                Sidecar::Match => println!("{}", l.tr_arg("library-sidecar-match", "name", &name)),
                Sidecar::Mismatch => {
                    eprintln!("{}", l.tr_arg("library-sidecar-mismatch", "name", &name))
                }
                Sidecar::None => {}
            }
            println!(
                "{}",
                l.tr_args(
                    "library-imported",
                    &[
                        ("id", &imported.id),
                        ("path", &imported.path),
                        ("kind", &kind_name(l, imported.kind))
                    ]
                )
            );
        }
        FilesAction::Export { query, folder, sha256 } => {
            let listing = library::list(l)?;
            let id = lookup(l, &listing, query)?.id.clone();
            let written = library::export(l, &id, folder, *sha256)?;
            println!("{}", l.tr_arg("library-exported", "path", &written.display().to_string()));
        }
        FilesAction::Delete { query, unprotect, permanently } => {
            let listing = library::list(l)?;
            let ids = query
                .iter()
                .map(|q| lookup(l, &listing, q).map(|f| f.id.clone()))
                .collect::<Result<Vec<_>, _>>()?;
            let count = delete_checked(l, &ids, *unprotect, *permanently)?;
            println!("{}", l.tr_arg("library-deleted-many", "count", &count.to_string()));
        }
        FilesAction::Rename { query, name } => {
            let listing = library::list(l)?;
            let id = lookup(l, &listing, query)?.id.clone();
            let renamed = library::rename(l, &id, name)?;
            println!(
                "{}",
                l.tr_args("library-renamed", &[("path", &renamed.path), ("id", &renamed.id)])
            );
        }
        FilesAction::Duplicates { json } => {
            let groups = library::duplicates(l)?;
            if *json {
                return emit_json(
                    &serde_json::json!({ "schema": library::SCHEMA, "groups": groups }),
                    None,
                );
            }
            if groups.is_empty() {
                println!("{}", l.tr("library-no-duplicates"));
            }
            let listing = library::list(l)?;
            for group in &groups {
                for id in group {
                    let path =
                        listing.files.iter().find(|f| &f.id == id).map_or("", |f| f.path.as_str());
                    println!("{id}  {path}");
                }
                println!();
            }
        }
        FilesAction::Location { set, reset, files } => {
            if *reset || set.is_some() {
                let transfer = match files {
                    Some(FilesTransfer::Move) => library::Transfer::Move,
                    Some(FilesTransfer::Copy) => library::Transfer::Copy,
                    Some(FilesTransfer::Leave) => library::Transfer::Leave,
                    None if library::file_count(l)? == 0 => library::Transfer::Leave,
                    None => return Err(l.tr("library-relocate-choose").into()),
                };
                let folder = set.as_ref().map(std::path::absolute).transpose()?;
                let mut sink = |event: pmca_app::ProgressEvent| eprintln!("{}", event.message);
                let done = library::relocate(l, folder.as_deref(), transfer, &mut sink)?;
                if transfer != library::Transfer::Leave {
                    println!(
                        "{}",
                        l.tr_args(
                            if transfer == library::Transfer::Move {
                                "library-relocated-move"
                            } else {
                                "library-relocated-copy"
                            },
                            &[
                                ("files", &done.files.to_string()),
                                ("renamed", &done.renamed.to_string()),
                            ],
                        )
                    );
                }
            }
            let folder = library::location().map(|p| p.display().to_string()).unwrap_or_default();
            println!("{}", l.tr_arg("library-location", "folder", &folder));
        }
        FilesAction::Verify { query, json } => {
            let listing = library::list(l)?;
            let ids = query
                .iter()
                .map(|q| lookup(l, &listing, q).map(|f| f.id.clone()))
                .collect::<Result<Vec<_>, _>>()?;
            let mut sink = |event: pmca_app::ProgressEvent| eprintln!("{}", event.message);
            let report = library::verify(l, &ids, &mut sink)?;
            if *json {
                return emit_json(&report, None);
            }
            println!(
                "{}",
                l.tr_args(
                    "library-verified",
                    &[
                        ("checked", &report.checked.to_string()),
                        ("changed", &report.changed.to_string()),
                        ("damaged", &report.damaged.to_string()),
                        ("unreadable", &report.unreadable.to_string()),
                    ]
                )
            );
        }
        FilesAction::Accept { query } => {
            let listing = library::list(l)?;
            let id = lookup(l, &listing, query)?.id.clone();
            let file = library::accept(l, &id)?;
            println!("{}", l.tr_arg("library-accepted", "name", &file.name));
        }
        FilesAction::Note { query, text, clear } => {
            let listing = library::list(l)?;
            let file = lookup(l, &listing, query)?;
            let file = match (text, clear) {
                (Some(text), _) => library::set_note(l, &file.id, Some(text))?,
                (None, true) => library::set_note(l, &file.id, None)?,
                (None, false) => file.clone(),
            };
            println!("{}", file.note.as_deref().unwrap_or_default());
        }
        FilesAction::Cards => {
            let found = pmca_app::card::cards();
            if found.cards.is_empty() {
                println!("{}", l.tr("card-none"));
            }
            for card in &found.cards {
                let place = match (card.in_camera, card.slot) {
                    (true, Some(slot)) => {
                        l.tr_arg("card-in-camera-slot", "slot", &slot.to_string())
                    }
                    (true, None) => l.tr("card-in-camera"),
                    (false, _) => l.tr("card-elsewhere"),
                };
                let free = card.free.map(size_text).unwrap_or_else(|| "–".into());
                println!("{}  {}  {}  {free}", card.root, card.label, place);
            }
            if found.camera_without_card {
                println!("{}", l.tr("card-camera-empty"));
            }
        }
        FilesAction::ToCard { query, target, overwrite } => {
            let listing = library::list(l)?;
            let id = lookup(l, &listing, query)?.id.clone();
            let target = match target {
                Some(target) => target.clone(),
                None => {
                    let found = pmca_app::card::cards();
                    match pmca_app::card::camera_card(&found) {
                        Some(card) => std::path::PathBuf::from(&card.root),
                        None if found.camera_without_card => {
                            return Err(l.tr("card-camera-empty").into());
                        }
                        None => return Err(l.tr("card-no-camera-card").into()),
                    }
                }
            };
            let mut sink = |event: pmca_app::ProgressEvent| eprint!("\r{}   ", event.message);
            let copy = pmca_app::card::copy_to_card(l, &id, &target, *overwrite, &mut sink)?;
            eprintln!();
            let key = if copy.unchanged { "card-unchanged" } else { "card-written" };
            println!("{}", l.tr_arg(key, "path", &copy.path));
            println!("{}", l.tr("card-next-steps"));
        }
        FilesAction::Category { query, label, clear } => {
            let listing = library::list(l)?;
            let file = lookup(l, &listing, query)?;
            let file = match (label, clear) {
                (Some(label), _) => library::set_category(l, &file.id, Some(label))?,
                (None, true) => library::set_category(l, &file.id, None)?,
                (None, false) => file.clone(),
            };
            println!(
                "{}",
                library::category_of(&file).map(|c| category_text(l, c)).unwrap_or_default()
            );
        }
        FilesAction::Tag { query, op, tag } => {
            let listing = library::list(l)?;
            let id = lookup(l, &listing, query)?.id.clone();
            let file = library::tag(l, &id, tag, matches!(op, TagOp::Add))?;
            println!("{}", file.tags.join(", "));
        }
        FilesAction::Protect { query, off } => {
            let listing = library::list(l)?;
            let ids = query
                .iter()
                .map(|q| lookup(l, &listing, q).map(|f| f.id.clone()))
                .collect::<Result<Vec<_>, _>>()?;
            let count = library::protect(l, &ids, !*off)?.to_string();
            let key = if *off { "library-unprotected-many" } else { "library-protected-many" };
            println!("{}", l.tr_arg(key, "count", &count));
        }
        FilesAction::AutoProtect { state } => {
            if let Some(state) = state {
                library::set_auto_protect(matches!(state, Switch::On))?;
            }
            let key = if library::auto_protect() {
                "library-auto-protect-on"
            } else {
                "library-auto-protect-off"
            };
            println!("{}", l.tr(key));
        }
        FilesAction::Cleanup { keep, delete, json } => {
            let listing = library::list(l)?;
            let ids = library::cleanup(&listing, *keep);
            if *json && !*delete {
                return emit_json(
                    &serde_json::json!({ "schema": library::SCHEMA, "ids": ids }),
                    None,
                );
            }
            if ids.is_empty() {
                println!("{}", l.tr("library-cleanup-nothing"));
                return Ok(());
            }
            for id in &ids {
                let path =
                    listing.files.iter().find(|f| &f.id == id).map_or("", |f| f.path.as_str());
                println!("{id}  {path}");
            }
            if *delete {
                let count = delete_checked(l, &ids, true, false)?;
                println!("{}", l.tr_arg("library-deleted-many", "count", &count.to_string()));
            } else {
                println!("{}", l.tr("library-cleanup-hint"));
            }
        }
    }
    Ok(())
}

/// Integrity, damage and protection in a few words.
fn state_text(l: &Localizer, file: &LibraryFile) -> String {
    let mut parts = Vec::new();
    if let Some(integrity) = file.integrity {
        parts.push(l.tr(match integrity {
            Integrity::Unchanged => "library-state-unchanged",
            Integrity::Changed => "library-state-changed",
            Integrity::New => "library-state-new",
        }));
    }
    if file.format == Some(FormatCheck::Damaged) {
        parts.push(l.tr("library-state-damaged"));
    }
    if file.known.is_some() {
        parts.push(l.tr("library-state-official"));
    }
    if file.newest {
        parts.push(l.tr("library-state-newest"));
    }
    if !file.twins.is_empty() {
        parts.push(l.tr("library-duplicate"));
    }
    if file.protected {
        parts.push(l.tr("library-state-protected"));
    }
    if parts.is_empty() { "–".into() } else { parts.join(", ") }
}

fn format_text(l: &Localizer, format: FormatCheck) -> String {
    l.tr(&format!("library-format-{}", kebab(&format)))
}

/// A label in words: the offered ones translated, the user's own as written.
fn category_text(l: &Localizer, category: &str) -> String {
    if library::CATEGORIES.contains(&category) {
        l.tr(&format!("library-category-{category}"))
    } else {
        category.to_string()
    }
}

fn known_text(l: &Localizer, known: &library::Known) -> String {
    let key = if known.step { "library-known-step" } else { "library-known" };
    l.tr_args(key, &[("version", &known.version), ("models", &known.models.join(", "))])
}

/// The kebab-case name a value serialises to.
fn kebab(value: &impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}
