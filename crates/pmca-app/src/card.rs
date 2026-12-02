//! Putting a camera update file on a memory card.
//!
//! Newer bodies install their system software from the card itself: the file
//! goes to the card's top folder as `BODYDATA.DAT`, the only one there, and
//! the camera's Version menu offers the update. Sony asks for slot 1.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use pmca_i18n::Localizer;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::library::{self, Kind};
use crate::{Error, ProgressEvent, ProgressSink, Result};

/// The name the camera looks for, in the card's top folder.
pub const CARD_FILE: &str = "BODYDATA.DAT";

/// A memory card the update file could go to.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    /// Where it is mounted.
    pub root: String,
    /// Its label.
    pub label: String,
    /// It sits in a Sony camera connected as mass storage.
    pub in_camera: bool,
    /// The card slot, counted from 1, when the camera shows more than one.
    pub slot: Option<u8>,
    /// Free bytes.
    pub free: Option<u64>,
    /// Size in bytes.
    pub total: Option<u64>,
    /// It cannot be written to.
    pub read_only: bool,
    /// It already holds a `BODYDATA.DAT`.
    pub has_update_file: bool,
}

/// The cards found now.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cards {
    /// Cards, those in a camera first.
    pub cards: Vec<Card>,
    /// A camera is connected as mass storage but has no card in it.
    pub camera_without_card: bool,
}

/// Look for memory cards now.
pub fn cards() -> Cards {
    let scan = pmca_usb::card_volume::scan();
    let cards = scan
        .volumes
        .into_iter()
        .map(|v| Card {
            has_update_file: v.root.join(CARD_FILE).is_file(),
            root: v.root.display().to_string(),
            label: v.label,
            in_camera: v.sony,
            slot: v.slot,
            free: v.free,
            total: v.total,
            read_only: v.read_only,
        })
        .collect();
    Cards { cards, camera_without_card: scan.sony_without_card > 0 }
}

/// The card the update goes to when nobody has to choose: the one in the
/// camera, or slot 1 of it.
pub fn camera_card(cards: &Cards) -> Option<&Card> {
    let in_camera: Vec<&Card> = cards.cards.iter().filter(|c| c.in_camera).collect();
    match in_camera.as_slice() {
        [one] => Some(one),
        many => many.iter().copied().find(|c| c.slot == Some(1)),
    }
}

/// What copying to a card did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardCopy {
    /// The file written.
    pub path: String,
    /// Read back after writing, and the same bytes as the library's file.
    pub verified: bool,
    /// The card already held exactly this file; nothing was written.
    pub unchanged: bool,
}

/// Whether a library file can go to a memory card as a camera update.
pub fn is_card_update(file: &library::LibraryFile) -> bool {
    file.kind == Kind::Firmware && file.meta.container.as_deref() == Some("UFU")
}

/// Copy the update file `query` names to `target` as `BODYDATA.DAT`.
///
/// `target` is a card's top folder or any folder the user chose. An existing
/// `BODYDATA.DAT` with other content is only replaced with `overwrite`. The
/// copy is written under a temporary name, flushed, renamed and read back.
pub fn copy_to_card(
    l: &Localizer,
    query: &str,
    target: &Path,
    overwrite: bool,
    sink: &mut dyn ProgressSink,
) -> Result<CardCopy> {
    let (file, source) = library::path_of(l, query)?;
    if !is_card_update(&file) {
        return Err(Error::Operation(l.tr("card-not-update-file")));
    }
    if !target.is_dir() {
        return Err(Error::Operation(l.tr_arg(
            "card-no-folder",
            "path",
            &target.display().to_string(),
        )));
    }
    let destination = target.join(CARD_FILE);
    let expected = digest(&source)?;
    if destination.is_file() {
        if digest(&destination)? == expected {
            return Ok(CardCopy { path: shown(&destination), verified: true, unchanged: true });
        }
        if !overwrite {
            return Err(Error::Operation(l.tr("card-file-exists")));
        }
    }
    let temporary = target.join("BODYDATA.TMP");
    let size = file.size;
    let result = write_copy(l, &source, &temporary, size, sink).and_then(|()| {
        if destination.exists() {
            std::fs::remove_file(&destination)?;
        }
        std::fs::rename(&temporary, &destination)?;
        Ok(())
    });
    if let Err(e) = result {
        let _ = std::fs::remove_file(&temporary);
        return Err(match e {
            Error::Io(io) if io.kind() == std::io::ErrorKind::StorageFull => {
                Error::Operation(l.tr("card-full"))
            }
            other => other,
        });
    }
    sink.emit(ProgressEvent::progress(l.tr("card-verifying"), 99));
    let verified = digest(&destination)? == expected;
    if !verified {
        return Err(Error::Operation(l.tr("card-verify-failed")));
    }
    Ok(CardCopy { path: shown(&destination), verified, unchanged: false })
}

fn shown(path: &Path) -> String {
    std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path)).display().to_string()
}

fn write_copy(
    l: &Localizer,
    source: &Path,
    target: &Path,
    size: u64,
    sink: &mut dyn ProgressSink,
) -> Result<()> {
    let mut input = std::fs::File::open(source)?;
    let mut output = std::fs::File::create(target)?;
    let mut buffer = vec![0u8; 4 * 1024 * 1024];
    let mut done = 0u64;
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        output.write_all(&buffer[..n])?;
        done += n as u64;
        let percent = u8::try_from(done * 98 / size.max(1)).unwrap_or(98);
        let message = l.tr_args(
            "card-writing",
            &[
                ("done", &(done / (1 << 20)).to_string()),
                ("total", &(size / (1 << 20)).to_string()),
            ],
        );
        sink.emit(ProgressEvent::progress(message, percent));
    }
    // On the card before the camera is unplugged, not only in a cache.
    output.sync_all()?;
    Ok(())
}

fn digest(path: &Path) -> Result<Vec<u8>> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            return Ok(hasher.finalize().to_vec());
        }
        hasher.update(&buffer[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(slot: Option<u8>, in_camera: bool) -> Card {
        Card {
            root: String::new(),
            label: String::new(),
            in_camera,
            slot,
            free: None,
            total: None,
            read_only: false,
            has_update_file: false,
        }
    }

    #[test]
    fn the_camera_card_is_the_only_one_or_slot_one() {
        let one =
            Cards { cards: vec![card(None, false), card(None, true)], camera_without_card: false };
        assert!(camera_card(&one).is_some_and(|c| c.in_camera));
        let two = Cards {
            cards: vec![card(Some(2), true), card(Some(1), true)],
            camera_without_card: false,
        };
        assert_eq!(camera_card(&two).and_then(|c| c.slot), Some(1));
        let none = Cards { cards: vec![card(None, false)], camera_without_card: false };
        assert!(camera_card(&none).is_none());
    }
}
