//! The library's index, `.pmca-index.json` in the library folder itself, so it
//! moves with the folder.
//!
//! The folder stays the truth about which files exist; the index only keeps
//! what the files cannot say about themselves: their checksum when they came
//! in, the last one seen, and the user's note and tags. It never holds what a
//! file's content says, so no serial number can end up here.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::FormatCheck;

/// The index file's name. Names starting with a dot are never listed.
pub const FILE: &str = ".pmca-index.json";

/// Where an unreadable index is moved, so nothing is lost silently.
const BROKEN: &str = ".pmca-index.json.broken";

const TEMPORARY: &str = ".pmca-index.json.tmp";

/// The version of the index format this build writes.
const SCHEMA: u32 = 1;

/// The index as stored.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Index {
    pub schema: u32,
    /// Entries by path relative to the library folder, with `/` separators.
    pub files: BTreeMap<String, Entry>,
}

/// What the index keeps about one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    pub size: u64,
    /// Modification time in nanoseconds since 1970, to notice a change without reading.
    pub modified: u64,
    /// SHA-256 of the content as last read.
    pub sha256: String,
    /// SHA-256 when the file came in, or when the user accepted a change.
    pub baseline: String,
    /// When the file came in, `YYYY-MM-DDTHH:MM:SSZ`.
    pub added: String,
    /// When every byte was last read again on request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<String>,
    pub format: FormatCheck,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// A document's label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// `camera` when PMCA read the file straight from the camera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

/// An index read from a folder.
pub(super) struct Loaded {
    pub index: Index,
    /// The stored index could not be read and was moved aside.
    pub reset: bool,
    /// Written by a newer version; read, but never overwritten.
    pub frozen: bool,
}

/// Read the index of `root`. A missing one is empty; an unreadable one is
/// moved to `.pmca-index.json.broken` and replaced by an empty one.
pub(super) fn load(root: &Path) -> Loaded {
    let path = root.join(FILE);
    let text = match std::fs::read(&path) {
        Ok(text) => text,
        Err(_) => return Loaded { index: Index::default(), reset: false, frozen: false },
    };
    match serde_json::from_slice::<Index>(&text) {
        Ok(index) => {
            let frozen = index.schema > SCHEMA;
            Loaded { index, reset: false, frozen }
        }
        Err(_) => {
            let _ = std::fs::rename(&path, root.join(BROKEN));
            Loaded { index: Index::default(), reset: true, frozen: false }
        }
    }
}

/// Write the index of `root` in one step: a crash leaves the old one or the new one.
pub(super) fn save(root: &Path, index: &mut Index) -> std::io::Result<()> {
    index.schema = SCHEMA;
    let temporary = root.join(TEMPORARY);
    std::fs::write(&temporary, serde_json::to_vec_pretty(index)?)?;
    std::fs::rename(&temporary, root.join(FILE))
}
