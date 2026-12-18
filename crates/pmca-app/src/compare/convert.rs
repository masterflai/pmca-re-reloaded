//! Converting between dumps, the comparison layer and the views a front-end shows.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use pmca_core::backup::attr;
use pmca_i18n::Localizer;
use pmca_platform::compare::{self as cmp, Dump, DumpEntry, Shape};
use pmca_platform::{BackupPatch, props};
use sha2::{Digest, Sha256};

use crate::Error;
use crate::analysis::report::hex;
use crate::names::FwName;
use crate::sensitive::{self, Kind};

use super::*;

impl DumpFile {
    /// The properties of this dump, as the comparison layer wants them.
    #[must_use]
    pub fn to_dump(&self) -> Dump {
        dump_from_views(&self.camera.region, &self.layout, &self.properties)
    }

    /// The images behind the first, in order.
    pub(super) fn further_dumps(&self) -> Vec<Dump> {
        self.further_images
            .iter()
            .map(|f| dump_from_views(&self.camera.region, &f.layout, &f.properties))
            .collect()
    }
}

fn dump_from_views(region: &str, layout: &DumpLayout, properties: &[PropertyView]) -> Dump {
    let mut entries: Vec<DumpEntry> = properties
        .iter()
        .filter_map(|p| {
            let id = parse_hex_u32(&p.id)?;
            Some(DumpEntry {
                id,
                attr: parse_hex_u32(&p.attr)? as u16,
                offset: parse_hex_u32(&p.offset)? as usize,
                max_size: p.max_size,
                slot_size: p.max_size,
                data: parse_hex_bytes(&p.hex),
                reset: p.reset.as_deref().map(parse_hex_bytes),
            })
        })
        .collect();
    entries.sort_unstable_by_key(|e| e.id);
    Dump {
        region: region.to_string(),
        revision: layout.revision,
        image_size: layout.image_size,
        buffer_size: layout.image_size,
        data_offset: parse_hex_u32(&layout.data_offset).unwrap_or_default() as usize,
        table_end: parse_hex_u32(&layout.table_end).unwrap_or_default() as usize,
        num_subsystems: layout.num_subsystems,
        num_properties: layout.num_properties,
        entries,
    }
}

/// The stand-in for an image a source does not have.
pub(super) fn empty_dump() -> Dump {
    Dump {
        region: String::new(),
        revision: 0,
        image_size: 0,
        buffer_size: 0,
        data_offset: 0,
        table_end: 0,
        num_subsystems: 0,
        num_properties: 0,
        entries: Vec::new(),
    }
}

/// Add whatever differs between two dumps of the same camera to `noise`.
///
/// Nothing changed between those two readings, so anything that moved did so
/// by itself. Returns whether such a pair was found: a report has to say
/// whether its noise list was measured or merely supplied.
pub(super) fn add_measured_noise(
    files: &[(PathBuf, DumpFile)],
    dumps: &[Dump],
    noise: &mut BTreeSet<u32>,
) -> bool {
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut measured = false;
    for (i, (_, file)) in files.iter().enumerate() {
        if file.camera.camera_id.is_empty() {
            continue;
        }
        match seen.get(file.camera.camera_id.as_str()) {
            Some(&first) => {
                noise.extend(cmp::drift(&dumps[first], &dumps[i]));
                measured = true;
            }
            None => {
                seen.insert(file.camera.camera_id.as_str(), i);
            }
        }
    }
    measured
}

/// Why a property may be sensitive, from its id, its value and its firmware name.
pub(super) fn classify_view(view: &PropertyView) -> Option<Kind> {
    let id = parse_hex_u32(&view.id)?;
    let data = parse_hex_bytes(&view.hex);
    sensitive::classify(id, &data, view.fw_name.as_ref().map(|f| f.name.as_str()))
}

/// Replace a value by zeros of its length, and everything that would hint at it.
pub(super) fn mask(view: &mut PropertyView) {
    view.hex = hex(&vec![0u8; view.size]);
    view.reset = None;
    view.touched = false;
    view.redacted = true;
}

/// How many memory-set slots the dump declares, from the 1-byte property
/// `0x003e000c` (`MR_ELEMENT_COUNT_PROPERTY` in `pmca_core::camset`) of its
/// first image: the value plus one, element 0 being the working copy. `None`
/// where the property is missing, is not a single byte, or names fewer than
/// two slots — meaning no actual memory set, just the working copy.
pub(crate) fn memory_set_slot_count(dump: &DumpFile) -> Option<usize> {
    let p = dump.properties.iter().find(|p| p.id == "0x003e000c")?;
    let bytes: Vec<&str> = p.hex.split_whitespace().collect();
    let [byte] = bytes[..] else { return None };
    let slots = usize::from(u8::from_str_radix(byte, 16).ok()?) + 1;
    (slots >= 2).then_some(slots)
}

/// Whether a comparison row is one of the per-slot arrays a memory set
/// spreads a value across: it carries the `ARRAY_DATA` attribute, and its
/// size divides evenly by the slot count.
pub(super) fn is_memory_set(row: &cmp::Row, slots: Option<usize>) -> Option<bool> {
    let slots = slots?;
    let attr = row.attr?;
    let size = row.size.filter(|s| *s > 0)?;
    (attr & attr::ARRAY_DATA != 0 && size % slots == 0).then_some(true)
}

/// Whether reading the backup over USB changes this property by itself, as
/// the name table says.
pub(super) fn is_usb_read(fw_name: Option<&FwName>) -> Option<bool> {
    fw_name.is_some_and(|fw| fw.usb_read).then_some(true)
}

pub(super) fn property_view(entry: &DumpEntry) -> PropertyView {
    PropertyView {
        id: format!("{:#010x}", entry.id),
        subsystem: format!("{:#06x}", entry.id >> 16),
        name: prop_name(entry.id, entry.data.len()),
        fw_name: None,
        offset: format!("{:#010x}", entry.offset),
        size: entry.data.len(),
        max_size: entry.max_size,
        attr: format!("{:#04x}", entry.attr),
        attr_names: attr::names(entry.attr).iter().map(|s| (*s).to_string()).collect(),
        hex: hex(&entry.data),
        reset: entry.reset.as_deref().map(hex),
        touched: entry.touched(),
        writable: entry.writable(),
        empty: entry.looks_empty(),
        redacted: false,
        sensitive: None,
    }
}

pub(super) fn layout_view(dump: &Dump) -> DumpLayout {
    let free = dump.free_space();
    let mut gaps = free.gaps.clone();
    gaps.sort_unstable_by(|a, b| b.size.cmp(&a.size).then(a.offset.cmp(&b.offset)));
    DumpLayout {
        revision: dump.revision,
        image_size: dump.image_size,
        data_offset: format!("{:#010x}", dump.data_offset),
        table_end: format!("{:#010x}", dump.table_end),
        num_subsystems: dump.num_subsystems,
        num_properties: dump.num_properties,
        present: dump.entries.len(),
        subsystems: dump
            .subsystems()
            .into_iter()
            .map(|(sub, n)| (format!("{sub:#06x}"), n))
            .collect(),
        free: FreeSpaceView {
            header: free.header,
            subsystem_table: free.subsystem_table,
            property_table: free.property_table,
            table_reserve: free.table_reserve,
            data_size: free.data_size,
            data_used: free.data_used,
            data_free: free.data_free(),
            data_slack: free.data_slack,
            largest_gap: free.largest_gap,
            gap_count: free.gaps.len(),
            gaps: gaps
                .iter()
                .take(MAX_GAPS)
                .map(|g| GapView { offset: format!("{:#010x}", g.offset), size: g.size })
                .collect(),
            trailing: free.trailing,
        },
    }
}

/// One row of the report. Rows of image 2 onwards carry the image number in
/// front of the id and are never writable.
pub(super) fn compare_row(row: &cmp::Row, image: usize) -> CompareRow {
    let further = image > 1;
    CompareRow {
        id: if further { format!("{image}:{:#010x}", row.id) } else { format!("{:#010x}", row.id) },
        subsystem: format!("{:#06x}", row.id >> 16),
        name: row.size.and_then(|size| prop_name(row.id, size)),
        fw_name: None,
        fw_name_for: None,
        memory_set: None,
        usb_read: None,
        ids_by_source: None,
        offset: None,
        class: row.class.as_str().to_string(),
        size: row.size,
        attr: row.attr.map(|a| format!("{a:#04x}")),
        attr_names: row
            .attr
            .map(|a| attr::names(a).iter().map(|s| (*s).to_string()).collect())
            .unwrap_or_default(),
        attr_differs: row.attr_differs,
        distance: row.distance,
        touched: row.touched,
        writable: row.writable && !further,
        shape: if further { Shape::Plain } else { row.shape }.as_str().to_string(),
        values: row.values.iter().map(|v| v.as_deref().map(hex)).collect(),
        sensitive: None,
        redacted: false,
    }
}

/// [`property_view`] for the first image of a known camera: the name is the
/// setting the catalogue places at the id on this camera.
pub(super) fn property_view_at(
    entry: &DumpEntry,
    camera: &pmca_platform::catalog::CameraKey,
) -> PropertyView {
    PropertyView { name: name_at(entry.id, entry.data.len(), camera), ..property_view(entry) }
}

/// The toolkit's name for the setting at `id`, with parts of `size` bytes, on
/// `camera`. Of a camera whose model is known, only what the catalogue places
/// there on that model counts: a setting the catalogue has on other cameras at
/// the same id says nothing about this one.
pub(super) fn name_at(
    id: u32,
    size: usize,
    camera: &pmca_platform::catalog::CameraKey,
) -> Option<String> {
    let c = pmca_platform::catalog::catalog();
    if let Some(r) = c.at(id, camera) {
        return (r.location.part_size == size).then(|| r.location.key.clone());
    }
    if camera.model.is_none() || c.covering(id).next().is_none() {
        return prop_name(id, size);
    }
    None
}

/// The toolkit's name for a setting at `id` with parts of `size` bytes: the
/// catalogue's key where it places exactly one setting there on any camera, or
/// the name a plugin gave it.
fn prop_name(id: u32, size: usize) -> Option<String> {
    let c = pmca_platform::catalog::catalog();
    let keys: std::collections::BTreeSet<&str> =
        c.covering(id).filter(|l| l.part_size == size).map(|l| l.key.as_str()).collect();
    match keys.len() {
        1 => keys.into_iter().next().map(str::to_string),
        0 => props::all()
            .find(|p| p.part_size == size && p.ids().any(|i| i == id))
            .map(|p| p.name.to_string()),
        _ => None,
    }
}

/// A value that matches itself across dumps of one camera and says nothing
/// about which camera it was.
pub(super) fn camera_id(patch: &BackupPatch) -> String {
    let digest = Sha256::digest(crate::direct::camera_key(patch).as_bytes());
    digest.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// Whether a file is JSON rather than a backup image.
///
/// A `Backup.bin` starts with binary header fields, so the first non-blank
/// byte decides it; no need to parse either format to find out.
pub(super) fn looks_like_json(data: &[u8]) -> bool {
    data.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{')
}

pub(super) fn parse_hex_u32(text: &str) -> Option<u32> {
    u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
}

/// Bytes from spaced or unspaced lowercase hex; anything unparseable is
/// dropped rather than failing the whole dump.
pub(super) fn parse_hex_bytes(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    digits
        .chunks(2)
        .filter(|c| c.len() == 2)
        .filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
        .collect()
}

pub(super) fn invalid(l: &Localizer, error: &impl std::fmt::Display) -> Error {
    Error::Operation(l.tr_arg("tools-backup-invalid", "detail", &error.to_string()))
}
