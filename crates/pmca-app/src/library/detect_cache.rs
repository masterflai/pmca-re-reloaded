//! What [`describe`](super::detect::describe) found in each file, kept on this
//! computer so a listing opens only files that are new or changed.
//!
//! Recognising a file reads its head, and LUTs, settings files, backups and
//! apps whole: in a library of a few hundred files that is well over 100 MB
//! per listing, and the first listing after a start pays for it from the disk
//! and the virus scanner (measured: 14 s). With the results kept, an unchanged
//! file (same size, same time) is described without being opened.
//!
//! The results are what the files say about themselves (model, region, a
//! keyed camera fingerprint), so they do not go into the library's index,
//! which travels with the folder; they stay in this program's data folder.
//! They are tied to this program's version, so improved recognition in an
//! update is applied to every file once.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Kind, Meta, Unrecognised};

/// One file's recognition, with the size and time it was made for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Detected {
    pub size: u64,
    pub modified: u64,
    pub kind: Kind,
    pub meta: Meta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unrecognised: Option<Unrecognised>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    version: String,
    files: BTreeMap<String, Detected>,
}

/// The kept results of one library folder, by path relative to it.
#[derive(Debug, Default)]
pub(super) struct Cache {
    pub files: BTreeMap<String, Detected>,
    /// Something was added, changed or dropped since it was loaded.
    pub dirty: bool,
}

impl Cache {
    /// The result for `rel` if it was made for this size and time.
    pub fn fresh(&self, rel: &str, size: u64, modified: u64) -> Option<&Detected> {
        self.files.get(rel).filter(|d| d.size == size && d.modified == modified)
    }

    pub fn put(&mut self, rel: String, detected: Detected) {
        self.files.insert(rel, detected);
        self.dirty = true;
    }

    /// Drop results of files no longer listed.
    pub fn keep_only<'a>(&mut self, present: impl IntoIterator<Item = &'a str>) {
        let present: std::collections::BTreeSet<&str> = present.into_iter().collect();
        let before = self.files.len();
        self.files.retain(|rel, _| present.contains(rel.as_str()));
        self.dirty |= self.files.len() != before;
    }
}

/// The file holding the results for library folder `root`; `None` in tests
/// and without a data folder, which only means every listing reads the files.
fn path_for(root: &Path) -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let digest = Sha256::digest(root.as_os_str().as_encoded_bytes());
    let name: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
    Some(pmca_i18n::catalog::user_data_dir()?.join("cache").join(format!("library-{name}.json")))
}

/// The kept results for `root`; empty when there are none, they are
/// unreadable, or another version of the program made them.
pub(super) fn load(root: &Path) -> Cache {
    let Some(path) = path_for(root) else { return Cache::default() };
    let stored = std::fs::read(&path)
        .ok()
        .and_then(|data| serde_json::from_slice::<Stored>(&data).ok())
        .filter(|s| s.version == env!("CARGO_PKG_VERSION"));
    match stored {
        Some(stored) => Cache { files: stored.files, dirty: false },
        None => Cache::default(),
    }
}

/// Keep the results for `root` if anything changed. Failing to write only
/// costs the next listing its speed.
pub(super) fn save(root: &Path, cache: &Cache) {
    if !cache.dirty {
        return;
    }
    let Some(path) = path_for(root) else { return };
    let stored = Stored { version: env!("CARGO_PKG_VERSION").into(), files: cache.files.clone() };
    let Ok(data) = serde_json::to_vec(&stored) else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let temporary = path.with_extension("json.tmp");
    if std::fs::write(&temporary, data).is_ok() {
        let _ = std::fs::rename(&temporary, &path);
    }
}
