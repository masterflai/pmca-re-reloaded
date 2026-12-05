//! `luts`: LUT files on a camera's memory card or in a folder.

use crate::*;
use pmca_app::lut::{CardLayout, LutFolder, LutRef};

/// The card or folder `place` names; the connected camera's card by default.
pub(crate) fn lut_root(
    l: &Localizer,
    place: &LutPlace,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    if let Some(dir) = &place.dir {
        return Ok(dir.clone());
    }
    let found = pmca_app::card::cards();
    let in_camera: Vec<_> = found.cards.iter().filter(|card| card.in_camera).collect();
    let card = match place.slot {
        Some(slot) => in_camera.iter().find(|card| card.slot.unwrap_or(1) == slot).copied(),
        None => pmca_app::card::camera_card(&found),
    };
    match card {
        Some(card) => Ok(PathBuf::from(&card.root)),
        None if found.camera_without_card => Err(l.tr("card-camera-empty").into()),
        None => Err(l.tr("lut-no-camera-card").into()),
    }
}

fn folder_word(l: &Localizer, folder: LutFolder) -> String {
    l.tr(match folder {
        LutFolder::Import => "lut-folder-import",
        LutFolder::Embedded => "lut-folder-embedded",
        LutFolder::Plain => "lut-folder-plain",
    })
}

/// The Sony check ids of a LUT in words.
fn issues_text(l: &Localizer, issues: &[String]) -> String {
    issues.iter().map(|id| l.tr(&format!("lut-issue-{id}"))).collect::<Vec<_>>().join(", ")
}

/// What became of one LUT written to a card, in one line.
fn copy_line(l: &Localizer, copy: &pmca_app::lut::LutCopy) -> String {
    if copy.skipped {
        let name = copy.renamed_from.as_deref().unwrap_or(&copy.name);
        return l.tr_arg("lut-copy-skipped", "name", name);
    }
    if copy.unchanged {
        return l.tr_arg("lut-copy-unchanged", "path", &copy.path);
    }
    if let Some(from) = copy.resampled_from {
        return l
            .tr_args("lut-copy-resampled", &[("path", &copy.path), ("from", &from.to_string())]);
    }
    match &copy.renamed_from {
        Some(original) => {
            l.tr_args("lut-copy-renamed", &[("path", &copy.path), ("original", original)])
        }
        None => l.tr_arg("lut-copy-done", "path", &copy.path),
    }
}

/// The picks `names` stand for in the listing; every LUT when `names` is empty.
fn picks(
    l: &Localizer,
    listing: &pmca_app::lut::LutListing,
    names: &[String],
) -> Result<Vec<LutRef>, Box<dyn std::error::Error>> {
    if names.is_empty() {
        return Ok(listing
            .files
            .iter()
            .map(|f| LutRef { folder: f.folder, name: f.name.clone() })
            .collect());
    }
    names
        .iter()
        .map(|name| {
            listing
                .files
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case(name))
                .map(|f| LutRef { folder: f.folder, name: f.name.clone() })
                .ok_or_else(|| l.tr_arg("lut-not-found", "name", name).into())
        })
        .collect()
}

pub(crate) fn luts_command(
    l: &Localizer,
    action: &LutsAction,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        LutsAction::List { place } => {
            if place.dir.is_none() {
                let found = pmca_app::card::cards();
                for card in found.cards.iter().filter(|card| card.in_camera) {
                    let slot = card.slot.map(|s| format!(" [{s}]")).unwrap_or_default();
                    println!("{}{slot}  {}", card.root, card.label);
                }
            }
            let root = lut_root(l, place)?;
            let listing = pmca_app::lut::list(&root)?;
            let layout = match listing.layout {
                Some(CardLayout::Sd) => "SD",
                Some(CardLayout::Cfexpress) => "CFexpress Type A",
                None => "–",
            };
            println!("{}  ({layout})", listing.root);
            if listing.files.is_empty() {
                println!("{}", l.tr("lut-none"));
            }
            let unlisted = listing
                .files
                .iter()
                .filter(|f| f.issues.iter().any(|i| i == pmca_app::lut::NOT_LISTED))
                .count();
            if unlisted > 0 {
                println!("{}", l.tr_arg("lut-not-listed-count", "count", &unlisted.to_string()));
            }
            let words: Vec<String> =
                listing.files.iter().map(|file| folder_word(l, file.folder)).collect();
            let folder_width = words.iter().map(|w| w.chars().count()).max().unwrap_or(0);
            let name_width =
                listing.files.iter().map(|f| f.name.chars().count()).max().unwrap_or(0);
            for (file, word) in listing.files.iter().zip(&words) {
                let issues = if file.issues.is_empty() {
                    l.tr("lut-sony-ok")
                } else {
                    issues_text(l, &file.issues)
                };
                println!(
                    "{:<name_width$} {:<8} {:<folder_width$} {:<8} {}  {}",
                    file.name,
                    file.lut,
                    word,
                    file.input.as_deref().unwrap_or("-"),
                    issues,
                    file.title.as_deref().unwrap_or_default()
                );
            }
        }
        LutsAction::Backup { names, place, out } => {
            let root = lut_root(l, place)?;
            let listing = pmca_app::lut::list(&root)?;
            let picks = picks(l, &listing, names)?;
            for copy in pmca_app::lut::backup(l, &root, &picks, out.as_deref())? {
                let key = if copy.unchanged { "lut-copy-unchanged" } else { "lut-copy-done" };
                println!("{}", l.tr_arg(key, "path", &copy.path));
            }
        }
        LutsAction::Write { files, place, sd, cfexpress, overwrite, keep_copy } => {
            let root = lut_root(l, place)?;
            let mut sources = Vec::with_capacity(files.len());
            for file in files {
                sources.push(pmca_app::library::resolve(l, file)?);
            }
            let layout = if *sd {
                Some(CardLayout::Sd)
            } else if *cfexpress {
                Some(CardLayout::Cfexpress)
            } else {
                let listing = pmca_app::lut::list(&root)?;
                match (listing.layout, listing.card) {
                    (Some(layout), _) => Some(layout),
                    // A folder that is not a card takes the files as they are.
                    (None, false) => None,
                    (None, true) => return Err(l.tr("lut-layout-unknown-cli").into()),
                }
            };
            let mut sink = |event: pmca_app::ProgressEvent| eprint!("\r{}   ", event.message);
            let copies = pmca_app::lut::write(
                l, &sources, &root, layout, *overwrite, *keep_copy, &mut sink,
            )?;
            eprintln!();
            for copy in &copies {
                println!("{}", copy_line(l, copy));
                if !copy.issues.is_empty() {
                    println!(
                        "  {}",
                        l.tr_arg("lut-sony-issues", "issues", &issues_text(l, &copy.issues))
                    );
                }
            }
            if layout.is_some() {
                println!("{}", l.tr("lut-import-steps"));
            }
        }
        LutsAction::Delete { names, place } => {
            let root = lut_root(l, place)?;
            let listing = pmca_app::lut::list(&root)?;
            let picks = picks(l, &listing, names)?;
            let count = pmca_app::lut::delete(l, &root, &picks)?;
            println!("{}", l.tr_arg("lut-deleted", "count", &count.to_string()));
        }
        LutsAction::Prepare { files, out } => {
            for file in files {
                let source = pmca_app::library::resolve(l, file)?;
                let done = pmca_app::lut::prepare(l, &source, out.as_deref())?;
                println!(
                    "{}",
                    l.tr_args(
                        "lut-prepared",
                        &[
                            ("path", &done.path),
                            ("from", &done.from_size.to_string()),
                            ("to", &done.to_size.to_string()),
                        ],
                    )
                );
            }
        }
        LutsAction::Order { first, place } => {
            let root = lut_root(l, place)?;
            let order = pmca_app::lut::reorder(l, &root, first)?;
            for (i, name) in order.order.iter().enumerate() {
                let mark = if i < pmca_app::lut::CAMERA_LISTS { " " } else { "-" };
                println!("{mark} {:>3}  {name}", i + 1);
            }
            if !order.kept {
                println!("{}", l.tr("lut-order-not-kept"));
            }
        }
    }
    Ok(())
}
