//! Official Sony firmware and updater files, recognised by their SHA-256.
//!
//! The list is hashed from the files as Sony publishes them. A hit names the
//! models and the version for certain; a miss proves nothing either way. What
//! an update changes is kept in this project's own words, as catalogue codes
//! (`firmware-notes.tsv`); Sony's own text is only linked to.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Serialize;

const DATA: &str = include_str!("../../data/known-firmware.tsv");
const NOTES: &str = include_str!("../../data/firmware-notes.tsv");

/// An official file this program knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "KnownFirmware"))]
pub struct Known {
    /// The models Sony publishes the file for.
    pub models: Vec<String>,
    /// The firmware version it installs.
    pub version: String,
    /// How Sony ships it: `exe`, `dmg`, `zip` or `dat` (a body data file).
    pub package: String,
    /// An intermediate version a staged update needs first.
    pub step: bool,
    /// Where it runs: `windows`, `macos`, or `card` (copied to a memory card
    /// and installed by the camera itself, whatever the computer).
    pub platform: String,
    /// When Sony released the newest version for the model, `YYYY-MM-DD`.
    pub released: Option<String>,
    /// Sony's download page for the model's firmware.
    pub page: Option<String>,
    /// What the version changes, as catalogue codes.
    pub notes: Vec<Note>,
}

/// One change of a firmware version: a catalogue code (`fw-note-<code>`) and
/// the name or number it is about, shown as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "FirmwareNote"))]
pub struct Note {
    /// The catalogue code.
    pub code: String,
    /// The lens, accessory, format or version the change is about.
    pub item: Option<String>,
}

/// Every code `firmware-notes.tsv` may use; each has a `fw-note-<code>` message.
pub const CODES: &[&str] = &[
    "af",
    "af-noise",
    "animal-eye-af",
    "audio",
    "auto-subject",
    "battery-warning",
    "beep",
    "bracketing",
    "button-assign",
    "clock",
    "clock-gps",
    "display-layout",
    "dns",
    "exposure-range",
    "external-flash",
    "eye-af-half-press",
    "fast-hybrid-af",
    "fixes",
    "flip-video",
    "focus-area",
    "focus-bracketing",
    "ftp",
    "hdmi-output",
    "interval-shooting",
    "iso",
    "lens-adapter",
    "lens-correction",
    "lens-newer",
    "lens-optimise",
    "lens-support",
    "live-streaming",
    "loop-recording",
    "lut",
    "menu",
    "mirroring",
    "nfc",
    "not-stated",
    "pan-tilt",
    "peaking",
    "photo-modes",
    "picture-effect",
    "preset-focus",
    "raw-format",
    "recognition-af",
    "recording-modes",
    "recording-stability",
    "remote",
    "remote-settings",
    "serial-range",
    "settings-reset",
    "shoot-without-lens",
    "smart-remote-startup",
    "smartphone-power-on",
    "stability",
    "staged",
    "steadyshot",
    "underwater",
    "update-notice",
    "usb-streaming",
    "video-format",
    "wb-water",
    "wifi-security",
    "xavc-s-copy",
    "xavc-s-sdhc",
];

struct Entry {
    size: u64,
    known: Known,
}

fn notes_of(model: &str, version: &str) -> Vec<Note> {
    NOTES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let mut columns = line.split('\t');
            (columns.next()? == model && columns.next()? == version).then(|| columns.next())?
        })
        .flat_map(|changes| changes.split(';'))
        .map(|change| match change.split_once('=') {
            Some((code, item)) => Note { code: code.into(), item: Some(item.into()) },
            None => Note { code: change.into(), item: None },
        })
        .collect()
}

fn table() -> &'static HashMap<&'static str, Entry> {
    static TABLE: OnceLock<HashMap<&'static str, Entry>> = OnceLock::new();
    TABLE.get_or_init(|| {
        DATA.lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .filter_map(|line| {
                let mut columns = line.split('\t');
                let sha256 = columns.next()?;
                let size = columns.next()?.parse().ok()?;
                let models: Vec<String> = columns.next()?.split(',').map(str::to_string).collect();
                let version = columns.next()?.to_string();
                let package = columns.next()?.to_string();
                let step = columns.next() == Some("step");
                let platform = columns.next()?.to_string();
                let optional = |c: Option<&str>| c.filter(|v| !v.is_empty()).map(str::to_string);
                let released = optional(columns.next());
                let page = optional(columns.next());
                let notes = models.iter().map(|m| notes_of(m, &version)).find(|n| !n.is_empty());
                let known = Known {
                    notes: notes.unwrap_or_default(),
                    models,
                    version,
                    package,
                    step,
                    platform,
                    released,
                    page,
                };
                Some((sha256, Entry { size, known }))
            })
            .collect()
    })
}

/// The official file with this SHA-256 (lowercase hex) and size.
pub fn lookup(sha256: &str, size: u64) -> Option<&'static Known> {
    table().get(sha256).filter(|entry| entry.size == size).map(|entry| &entry.known)
}

/// How many official files the list holds.
pub fn count() -> usize {
    table().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_of_the_list_is_read() {
        let lines = DATA.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).count();
        assert_eq!(count(), lines);
        assert!(count() > 100);
        for (sha256, entry) in table() {
            assert_eq!(sha256.len(), 64);
            assert!(sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
            assert!(!entry.known.models.is_empty() && !entry.known.version.is_empty());
            assert!(["exe", "dmg", "zip", "dat"].contains(&entry.known.package.as_str()));
            assert!(["windows", "macos", "card"].contains(&entry.known.platform.as_str()));
        }
    }

    #[test]
    fn every_note_uses_a_known_code_and_names_a_listed_version() {
        let versions: Vec<(&str, &str)> = table()
            .values()
            .flat_map(|e| e.known.models.iter().map(|m| (m.as_str(), e.known.version.as_str())))
            .collect();
        for line in NOTES.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let columns: Vec<&str> = line.split('\t').collect();
            assert_eq!(columns.len(), 3, "{line}");
            assert!(versions.contains(&(columns[0], columns[1])), "not in the list: {line}");
            for change in columns[2].split(';') {
                let code = change.split_once('=').map_or(change, |(code, _)| code);
                assert!(CODES.contains(&code), "unknown code {code} in {line}");
            }
        }
    }

    #[test]
    fn a_hit_needs_the_size_too() {
        let (sha256, entry) = table().iter().next().unwrap();
        assert!(lookup(sha256, entry.size).is_some());
        assert!(lookup(sha256, entry.size + 1).is_none());
        assert!(lookup(&"0".repeat(64), entry.size).is_none());
    }
}
