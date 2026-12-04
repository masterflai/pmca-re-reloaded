//! The checksums a format carries itself: a backup's byte sum, a settings
//! file's header and body sums, a firmware header's CRC, an app's zip CRCs.
//! They tell a damaged file from a whole one without anything stored.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{HEAD_BYTES, Kind, WHOLE_BYTES};

/// What the format's own checksums say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LibraryFormatCheck"))]
pub enum FormatCheck {
    /// Every checksum matches.
    Intact,
    /// A checksum does not match, or the structure is broken.
    Damaged,
    /// Encrypted; only the key could show more.
    Encrypted,
    /// Larger than this check reads.
    TooLarge,
    /// The format has no checksum of its own.
    NotApplicable,
}

/// Check the file at `path`, of `kind` and `size` bytes.
pub fn check(kind: Kind, path: &Path, size: u64) -> FormatCheck {
    match kind {
        Kind::Backup | Kind::Camset | Kind::Apk | Kind::Lut if size > WHOLE_BYTES => {
            FormatCheck::TooLarge
        }
        Kind::Backup => whole(path, |data| pmca_core::backup::BackupFile::new(data).is_ok()),
        Kind::Camset => whole(path, |data| pmca_core::camset::parse(data).is_ok()),
        Kind::Apk => whole(path, |data| pmca_apk::check_archive(data).is_ok()),
        // A LUT has no checksum, but a table short of its size is cut off.
        Kind::Lut => {
            whole(path, |data| pmca_core::cube::parse(data).is_ok_and(|cube| cube.complete))
        }
        Kind::Firmware => firmware(path),
        _ => FormatCheck::NotApplicable,
    }
}

fn whole(path: &Path, intact: impl Fn(&[u8]) -> bool) -> FormatCheck {
    match std::fs::read(path) {
        Ok(data) if intact(&data) => FormatCheck::Intact,
        _ => FormatCheck::Damaged,
    }
}

fn firmware(path: &Path) -> FormatCheck {
    let mut head = Vec::new();
    let read = File::open(path).and_then(|f| f.take(HEAD_BYTES as u64).read_to_end(&mut head));
    if read.is_err() {
        return FormatCheck::Damaged;
    }
    if head.starts_with(b"UDTRFIRM") {
        return match pmca_core::fdat::read_header(&head) {
            Ok(_) => FormatCheck::Intact,
            Err(_) => FormatCheck::Damaged,
        };
    }
    FormatCheck::Encrypted
}
