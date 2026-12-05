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
        CamsetsAction::Write { file, number, place, overwrite } => {
            let root = lut_root(l, place)?;
            let source = pmca_app::library::resolve(l, file)?;
            let copy = pmca_app::camsets::write(l, &source, &root, *number, *overwrite)?;
            let key = if copy.unchanged { "lut-copy-unchanged" } else { "camset-written" };
            println!("{}", l.tr_arg(key, "path", &copy.path));
            println!("{}", l.tr("camset-load-steps"));
        }
        CamsetsAction::Delete { names, place } => {
            let root = lut_root(l, place)?;
            let listing = pmca_app::camsets::list(&root)?;
            let picks = picks(l, &listing, names)?;
            let count = pmca_app::camsets::delete(l, &root, &picks)?;
            println!("{}", l.tr_arg("camset-deleted", "count", &count.to_string()));
        }
    }
    Ok(())
}
