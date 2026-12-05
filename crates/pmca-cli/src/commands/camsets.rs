//! `camsets`: settings files (`CAMSET*.DAT`) on a camera's memory card or in a folder.

use crate::*;
use pmca_app::camsets::CamsetRef;

/// The picks `names` stand for in the listing; every file when `names` is empty.
fn picks(
    l: &Localizer,
    listing: &pmca_app::camsets::CamsetListing,
    names: &[String],
) -> Result<Vec<CamsetRef>, Box<dyn std::error::Error>> {
    let all = || {
        listing.files.iter().map(|f| CamsetRef { folder: f.folder.clone(), name: f.name.clone() })
    };
    if names.is_empty() {
        return Ok(all().collect());
    }
    names
        .iter()
        .map(|name| {
            all()
                .find(|f| f.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| l.tr_arg("camset-not-found", "name", name).into())
        })
        .collect()
}

pub(crate) fn camsets_command(
    l: &Localizer,
    action: &CamsetsAction,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        CamsetsAction::List { place } => {
            let root = lut_root(l, place)?;
            let listing = pmca_app::camsets::list(&root)?;
            println!("{}", listing.root);
            if listing.card && listing.folders.is_empty() {
                println!("{}", l.tr("camset-no-folder-yet"));
            }
            if listing.files.is_empty() {
                println!("{}", l.tr("camset-none"));
            }
            for file in &listing.files {
                println!(
                    "{:<14} {:<6} {:<10} {:<6} {:<5} {}",
                    file.name,
                    file.folder.as_deref().unwrap_or("-"),
                    file.model.as_deref().unwrap_or("-"),
                    file.firmware.as_deref().unwrap_or("-"),
                    file.video_system.as_deref().unwrap_or("-"),
                    file.saved.as_deref().unwrap_or("-"),
                );
            }
        }
        CamsetsAction::Backup { names, place, out } => {
            let root = lut_root(l, place)?;
            let listing = pmca_app::camsets::list(&root)?;
            let picks = picks(l, &listing, names)?;
            for copy in pmca_app::camsets::backup(l, &root, &picks, out.as_deref())? {
                let key = if copy.unchanged { "lut-copy-unchanged" } else { "lut-copy-done" };
                println!("{}", l.tr_arg(key, "path", &copy.path));
            }
        }
        CamsetsAction::Write { files, number, place, overwrite } => {
            let root = lut_root(l, place)?;
            let mut sources = Vec::with_capacity(files.len());
            for file in files {
                sources.push(pmca_app::library::resolve(l, file)?);
            }
            let numbers: Vec<u8> = match number {
                Some(n) if sources.len() == 1 => vec![*n],
                Some(_) => return Err(l.tr("camset-number-one-file").into()),
                None => {
                    // Free numbers per model folder, handed out in order.
                    let listing = pmca_app::camsets::list(&root)?;
                    let mut taken: Vec<(Option<String>, u8)> = Vec::new();
                    let mut out = Vec::with_capacity(sources.len());
                    for source in &sources {
                        let model = pmca_app::camsets::describe(source, None)
                            .and_then(|c| c.model)
                            .unwrap_or_default();
                        let folder = pmca_app::camsets::folder_for(&listing, &model);
                        let free = pmca_app::camsets::free_numbers(&listing, &model);
                        let next =
                            free.into_iter().find(|n| !taken.contains(&(folder.clone(), *n)));
                        let Some(n) = next else {
                            return Err(l
                                .tr_args(
                                    "camset-no-free-numbers",
                                    &[
                                        ("count", &sources.len().to_string()),
                                        ("free", &out.len().to_string()),
                                    ],
                                )
                                .into());
                        };
                        taken.push((folder, n));
                        out.push(n);
                    }
                    out
                }
            };
            for (source, n) in sources.iter().zip(numbers) {
                let copy = pmca_app::camsets::write(l, source, &root, n, *overwrite)?;
                let key = if copy.unchanged { "lut-copy-unchanged" } else { "camset-written" };
                println!("{}", l.tr_arg(key, "path", &copy.path));
            }
            println!("{}", l.tr("camset-load-steps"));
        }
        CamsetsAction::Delete { names, place } => {
            let root = lut_root(l, place)?;
            let listing = pmca_app::camsets::list(&root)?;
            let picks = picks(l, &listing, names)?;
            let count = pmca_app::camsets::delete(l, &root, &picks)?;
            println!("{}", l.tr_arg("camset-deleted", "count", &count.to_string()));
        }
        CamsetsAction::Show { file, against, differences } => {
            let path = pmca_app::library::resolve(l, file)?;
            let other = against.as_ref().map(|a| pmca_app::library::resolve(l, a)).transpose()?;
            let seen = pmca_app::camsets::contents(l, &path, other.as_deref())?;
            println!(
                "{}  {}  {}  ({} / {})",
                seen.model,
                seen.firmware,
                seen.saved,
                l.tr_arg("camset-named-count", "count", &seen.named.to_string()),
                seen.entries.len()
            );
            for entry in seen.entries.iter().filter(|e| !*differences || e.differs) {
                let name = entry.name.as_ref().map(pmca_app::names::render_fw).unwrap_or_default();
                let other = entry.other.as_deref().map(|o| format!(" -> {o}")).unwrap_or_default();
                println!(
                    "s{} 0x{:04x}  {}{}  {}",
                    entry.section, entry.id, entry.value, other, name
                );
            }
        }
    }
    Ok(())
}
