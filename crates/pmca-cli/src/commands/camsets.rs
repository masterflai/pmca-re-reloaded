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
            // `Err(n)`: the same content is already there as number `n`; not written again.
            let numbers: Vec<std::result::Result<u8, u8>> = match number {
                Some(n) if sources.len() == 1 => vec![Ok(*n)],
                Some(_) => return Err(l.tr("camset-number-one-file").into()),
                None => {
                    // Free numbers per model folder, handed out in order.
                    let listing = pmca_app::camsets::list(&root)?;
                    let mut taken: Vec<(Option<String>, u8)> = Vec::new();
                    let mut planned: Vec<(Option<String>, String, u8)> = Vec::new();
                    let mut short = 0usize;
                    let mut out = Vec::with_capacity(sources.len());
                    for source in &sources {
                        let seen = pmca_app::camsets::describe(source, None);
                        let model = seen.as_ref().and_then(|c| c.model.clone()).unwrap_or_default();
                        let sha = seen.map(|c| c.sha256).unwrap_or_default();
                        let folder = pmca_app::camsets::folder_for(&listing, &model);
                        let twin =
                            pmca_app::camsets::same_on_card(&listing, source).or_else(|| {
                                planned
                                    .iter()
                                    .find(|(f, s, _)| *f == folder && *s == sha)
                                    .map(|p| p.2)
                            });
                        if let Some(n) = twin {
                            out.push(Err(n));
                            continue;
                        }
                        let free = pmca_app::camsets::free_numbers(&listing, &model);
                        let next =
                            free.into_iter().find(|n| !taken.contains(&(folder.clone(), *n)));
                        let Some(n) = next else {
                            short += 1;
                            continue;
                        };
                        taken.push((folder.clone(), n));
                        planned.push((folder, sha, n));
                        out.push(Ok(n));
                    }
                    if short > 0 {
                        let writing = out.iter().filter(|n| n.is_ok()).count();
                        return Err(l
                            .tr_args(
                                "camset-no-free-numbers",
                                &[
                                    ("count", &(writing + short).to_string()),
                                    ("free", &writing.to_string()),
                                ],
                            )
                            .into());
                    }
                    out
                }
            };
            for (source, n) in sources.iter().zip(numbers) {
                let n = match n {
                    Ok(n) => n,
                    Err(n) => {
                        let name = format!("CAMSET{n:02}.DAT");
                        let file = source.file_name().map(|f| f.to_string_lossy().into_owned());
                        println!(
                            "{}",
                            l.tr_args(
                                "camset-already-on-card",
                                &[("file", &file.unwrap_or_default()), ("name", &name)]
                            )
                        );
                        continue;
                    }
                };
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
        CamsetsAction::Title { file, place, text, clear } => {
            let query = file.strip_prefix(pmca_app::library::PREFIX).unwrap_or(file);
            if let Some(place) = place
                && (*clear || text.is_some())
            {
                let seen = pmca_app::library::memory_titles(l, query)?;
                let mut titles: std::collections::BTreeMap<String, String> = seen
                    .places
                    .into_iter()
                    .filter(|p| !p.key.eq_ignore_ascii_case(place))
                    .filter_map(|p| p.title.map(|title| (p.key, title)))
                    .collect();
                if let Some(text) = text {
                    titles.insert(place.clone(), text.clone());
                }
                pmca_app::library::set_memory_titles(l, query, &titles)?;
            }
            print_titles(l, &pmca_app::library::memory_titles(l, query)?, place.as_deref())?;
        }
        CamsetsAction::ProbeCamera { out } => probe_camera(out)?,
        CamsetsAction::ReadCamera => {
            println!("{}", l.tr("camset-reading-camera"));
            let copy = pmca_app::camsets::read_from_camera(l)?;
            let key = if copy.unchanged { "lut-copy-unchanged" } else { "camset-read-done" };
            println!("{}", l.tr_arg(key, "path", &copy.path));
        }
    }
    Ok(())
}

/// Print every place, or only `place`, with its title and what is known about it.
fn print_titles(
    l: &Localizer,
    seen: &pmca_app::library::MemoryTitles,
    place: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let shown: Vec<_> = seen
        .places
        .iter()
        .filter(|p| place.is_none_or(|wanted| p.key.eq_ignore_ascii_case(wanted)))
        .collect();
    if let (Some(place), true) = (place, shown.is_empty()) {
        let known: Vec<&str> = seen.places.iter().map(|p| p.key.as_str()).collect();
        return Err(l
            .tr_args("camset-title-no-place", &[("place", place), ("places", &known.join(", "))])
            .into());
    }
    if !seen.readable {
        println!("{}", l.tr("camset-titles-unread"));
    }
    if let Some(from) = &seen.taken_from {
        println!("{}", l.tr_arg("camset-titles-taken", "file", from));
    }
    for p in shown {
        let label = pmca_app::library::memory_place_label(l, p);
        let suggested = match (&p.suggestion, &p.suggested_from) {
            (Some(title), Some(file)) => l.tr_args(
                "camset-title-suggested",
                &[("title", title.as_str()), ("file", file.as_str())],
            ),
            _ => String::new(),
        };
        let unused = if p.unused { l.tr("camset-place-unused") } else { String::new() };
        let facts: Vec<String> = [p.title.clone().unwrap_or_default(), unused, suggested]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        println!("{:<4} {:<16} {}", p.key, label, facts.join("  |  "));
    }
    Ok(())
}

/// Hardware probe for reading the settings file over PTP: every step is
/// printed and every raw answer saved into `out`, the file too when it came.
fn probe_camera(out: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(out)?;
    let (mut camera, info) = pmca_usb::discovery::open_ptp_camera()?;
    let mut dumps = Vec::new();
    let mut note = |line: String| println!("{line}");
    let outcome = pmca_usb::sony_remote::probe(camera.as_mut(), &info, &mut note, &mut dumps);
    for (name, data) in &dumps {
        std::fs::write(out.join(format!("{name}.bin")), data)?;
    }
    let file = outcome?;
    let Some(data) = file else {
        println!("no settings file");
        return Ok(());
    };
    let path = out.join("camera-settings.DAT");
    std::fs::write(&path, &data)?;
    println!("saved {} ({} bytes)", path.display(), data.len());
    match pmca_app::camsets::describe(&path, None) {
        Some(seen) => println!(
            "reads as a settings file: {} firmware {}, saved {}, sha256 {}",
            seen.model.unwrap_or_default(),
            seen.firmware.unwrap_or_default(),
            seen.saved.unwrap_or_default(),
            seen.sha256
        ),
        None => println!("does not read as a settings file"),
    }
    Ok(())
}
