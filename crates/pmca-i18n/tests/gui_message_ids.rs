//! Every message id the window names literally must be in the catalogue;
//! a missing one shows its raw id, in every language.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ts_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "bindings") {
                ts_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "ts") {
            out.push(path);
        }
    }
}

/// The ids after each `prefix`, up to the closing quote, where they are plain message ids.
fn ids_after(text: &str, prefix: &str, out: &mut BTreeSet<String>) {
    for (at, _) in text.match_indices(prefix) {
        let rest = &text[at + prefix.len()..];
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('"') else { continue };
        let Some(end) = rest.find('"') else { continue };
        let id = &rest[..end];
        if id.starts_with(|c: char| c.is_ascii_lowercase())
            && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            out.insert(id.to_string());
        }
    }
}

#[test]
fn every_message_id_the_window_names_is_in_the_catalogue() {
    let source = std::fs::read_to_string(root().join("locales/en-US/pmca.ftl")).unwrap();
    let known: BTreeSet<&str> =
        source.lines().filter_map(|l| l.split_once(" = ").map(|(id, _)| id.trim())).collect();

    let mut files = Vec::new();
    ts_files(&root().join("crates/pmca-gui/src"), &mut files);
    let mut used = BTreeSet::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for prefix in ["tr(", "trFill(", "i18n:"] {
            ids_after(&text, prefix, &mut used);
        }
    }
    assert!(used.len() > 500, "the scan found too few ids: {}", used.len());
    let missing: Vec<&String> = used.iter().filter(|id| !known.contains(id.as_str())).collect();
    assert!(
        missing.is_empty(),
        "message ids the window uses but no catalogue defines: {missing:?}"
    );
}
