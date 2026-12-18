//! Writing a camera's whole settings store out as JSON, and comparing several.
//!
//! Two operations, both of which work on files alone once the image has been
//! saved. The dump turns a `Backup.bin` into a readable, diffable JSON
//! document; the comparison lays two or more of those side by side and sorts
//! every property into the classes of [`pmca_platform::compare`]. Neither
//! touches a camera, so both can be used on images that were saved months ago
//! or that somebody else shared.
//!
//! # Privacy
//!
//! A complete dump contains everything the camera stores: its serial number,
//! the owner's name, and whatever network and account data it keeps. These
//! files exist to be exchanged — that is the whole point of comparing two
//! bodies — so by default every value [`crate::sensitive`] flags is written out
//! as zeros of the right length and marked `redacted`, with the reason in
//! `sensitive`. The length is kept so the structural picture stays honest;
//! only the value goes. [`Privacy::Full`] keeps the values and only marks them.
//!
//! The camera is still identified well enough to tell two dumps of the *same*
//! body apart from two different ones: [`DumpCamera::camera_id`] is a short
//! digest of model and serial, which matches itself and reveals nothing.

mod convert;
mod diff;
mod dump;
mod text;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pmca_platform::compare::{self as cmp, Class};
use serde::{Deserialize, Serialize};

use crate::names::FwName;
use crate::sensitive::Kind;

/// Re-exported so a front-end that does not depend on the platform crate — the
/// console does not — can still name the classes and the default rule.
pub use pmca_platform::compare::{Class as RowClass, DEFAULT_SIMILAR_DISTANCE};

pub(crate) use convert::memory_set_slot_count;
pub use diff::{compare_dumps, compare_paths};
#[cfg(test)]
pub(crate) use dump::fill_names;
pub use dump::{default_folder, dump_camera, dump_image, dump_image_file, read_dump, save};
pub use text::report_text;

use convert::{
    add_measured_noise, camera_id, classify_view, compare_row, empty_dump, invalid, is_memory_set,
    is_usb_read, layout_view, looks_like_json, mask, name_at, parse_hex_u32, property_view,
    property_view_at,
};

/// Identifies the dump format; bumped when a field changes meaning.
pub const DUMP_SCHEMA: &str = "pmca-backup-dump/1";

/// Identifies the comparison format.
pub const COMPARE_SCHEMA: &str = "pmca-backup-compare/1";

/// The most images one comparison accepts.
///
/// A wider table stops being readable, and every source is held in memory in
/// full while the comparison runs.
pub const MAX_SOURCES: usize = 8;

/// The most gaps a dump lists individually. The total is always reported; the
/// list is a sample of the largest, because a fragmented image has thousands
/// and no reader wants them all.
const MAX_GAPS: usize = 32;

/// Whether a dump, a comparison or an export carries the values
/// [`crate::sensitive`] flags.
///
/// [`Mask`](Self::Mask) is the default everywhere. These files exist to be
/// exchanged, so what may identify a person or a body, or open a network, has
/// to be asked for rather than merely not prevented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Privacy {
    /// Replace flagged values by zeros of the same length, marked `redacted`.
    #[default]
    Mask,
    /// Keep every value; flagged ones are only marked.
    Full,
}

impl Privacy {
    /// [`Full`](Self::Full) when the user asked for everything.
    #[must_use]
    pub const fn including(sensitive: bool) -> Self {
        if sensitive { Self::Full } else { Self::Mask }
    }

    /// A sentence for the file saying what it does and does not carry.
    fn describe(self) -> String {
        match self {
            Self::Mask => "Values that may be sensitive (serial number, owner, network, account \
                and other text values) are replaced by zeros and marked redacted. Without the \
                firmware's name for every field this cannot be exact, so some harmless values \
                are replaced as well. The full list: pmca-console privacy."
                .to_string(),
            Self::Full => "Complete: values that may be sensitive are included and only marked. \
                Treat this file as personal data."
                .to_string(),
        }
    }
}

/// What identifies the camera a dump came from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct DumpCamera {
    /// Model name, where the image carries one.
    pub model: Option<String>,
    /// Region string from the image header.
    pub region: String,
    /// Firmware version, where a camera was there to ask. Model, region and
    /// firmware together identify what a dump describes well enough to line
    /// two of them up later.
    pub firmware: Option<String>,
    /// Build string from the image header, which firmware name tables of newer
    /// bodies are keyed by.
    #[serde(default)]
    pub build: Option<String>,
    /// Android platform version, where the image carries one.
    pub android_platform_version: Option<String>,
    /// Short digest of model and serial number. Two dumps of the same body
    /// share it; the serial cannot be read back out of it.
    pub camera_id: String,
}

/// One run of unclaimed bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct GapView {
    /// First unclaimed byte, as hex.
    pub offset: String,
    /// How many bytes the run holds.
    pub size: usize,
}

/// How the bytes of an image divide up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FreeSpaceView {
    /// Bytes of header.
    pub header: usize,
    /// Bytes of subsystem table.
    pub subsystem_table: usize,
    /// Bytes of property table.
    pub property_table: usize,
    /// Bytes set aside for table entries that do not exist.
    pub table_reserve: usize,
    /// Bytes in the data region.
    pub data_size: usize,
    /// Data-region bytes a property claims.
    pub data_used: usize,
    /// Data-region bytes no property claims.
    pub data_free: usize,
    /// Bytes reserved by variable-size properties beyond what they hold.
    pub data_slack: usize,
    /// Size of the longest unclaimed run.
    pub largest_gap: usize,
    /// How many unclaimed runs there are in total.
    pub gap_count: usize,
    /// The largest of them, at most `MAX_GAPS`.
    pub gaps: Vec<GapView>,
    /// Bytes past the end the header declares; outside the checksum.
    pub trailing: usize,
}

/// The shape of the image a dump came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct DumpLayout {
    /// Backup format revision (2 or 4).
    pub revision: u8,
    /// Meaningful bytes in the image.
    pub image_size: usize,
    /// First byte of the data region, as hex.
    pub data_offset: String,
    /// First byte after the property table, as hex.
    pub table_end: String,
    /// Subsystems the header declares.
    pub num_subsystems: u32,
    /// Property table entries the header declares.
    pub num_properties: u32,
    /// Properties that actually have an entry.
    pub present: usize,
    /// How many properties each subsystem holds, by subsystem.
    pub subsystems: BTreeMap<String, usize>,
    /// What is claimed and what is not.
    pub free: FreeSpaceView,
}

/// One property, as a dump records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PropertyView {
    /// Composite id, as hex.
    pub id: String,
    /// Subsystem half of the id, as hex.
    pub subsystem: String,
    /// The toolkit's name for the setting, where it knows one.
    pub name: Option<String>,
    /// The firmware's name, where an installed plugin knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub fw_name: Option<FwName>,
    /// First byte of the value in the image, as hex.
    pub offset: String,
    /// Length of the value.
    pub size: usize,
    /// Bytes reserved for the value.
    pub max_size: usize,
    /// Attribute bitfield, as hex.
    pub attr: String,
    /// The names of the bits that are set.
    pub attr_names: Vec<String>,
    /// The value as spaced lowercase hex.
    pub hex: String,
    /// The factory value, where the property has one.
    pub reset: Option<String>,
    /// Whether the value differs from the factory value.
    pub touched: bool,
    /// Whether a value could be written here at all.
    pub writable: bool,
    /// Whether the value looks like it carries no information.
    pub empty: bool,
    /// Whether the value was withheld; see the module documentation.
    pub redacted: bool,
    /// Why the value may be sensitive, where it may be; whether it was
    /// withheld says `redacted`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub sensitive: Option<Kind>,
}

/// A camera's whole settings store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct DumpFile {
    /// Format identifier, [`DUMP_SCHEMA`].
    pub schema: String,
    /// Which version of the toolkit wrote it.
    pub tool: String,
    /// When, as `YYYY-MM-DDTHH:MM:SSZ`.
    pub taken: String,
    /// Which camera it came from.
    pub camera: DumpCamera,
    /// The shape of the image.
    pub layout: DumpLayout,
    /// Every property that has a table entry.
    pub properties: Vec<PropertyView>,
    /// The images behind the first, on bodies that send more than one.
    #[serde(default)]
    pub further_images: Vec<FurtherImageView>,
    /// What was left out, in plain words.
    pub privacy: String,
}

/// An image behind the first in the same `Backup.bin`.
///
/// It numbers its properties on its own, and the toolkit has no way to write
/// to it, so none of its properties is ever marked writable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FurtherImageView {
    /// Where the image starts in the file, as hex.
    pub offset: String,
    /// The shape of the image.
    pub layout: DumpLayout,
    /// Every property that has a table entry.
    pub properties: Vec<PropertyView>,
}

/// One property as a comparison sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CompareRow {
    /// Composite id, as hex.
    pub id: String,
    /// Subsystem half of the id, as hex.
    pub subsystem: String,
    /// The toolkit's name for the setting, where it knows one.
    pub name: Option<String>,
    /// The firmware's name, where an installed plugin or a source dump knows
    /// it; competing names of different cameras are marked as a conflict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub fw_name: Option<FwName>,
    /// The columns (from 1) the firmware name holds for, when it does not
    /// hold for every camera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub fw_name_for: Option<Vec<usize>>,
    /// `Some(true)` when this is one of the per-slot arrays a memory set
    /// spreads a value across, by the rule in the module documentation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub memory_set: Option<bool>,
    /// `Some(true)` when reading the backup over USB changes this property by
    /// itself, regardless of what is asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub usb_read: Option<bool>,
    /// The original id each source held this property under, where the row
    /// was lined up by firmware name rather than id because the sources are
    /// different models. `None` for an id-aligned row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub ids_by_source: Option<Vec<Option<String>>>,
    /// Where the first source holds the value, as an offset into its image.
    /// `None` for rows of images behind the first, and for rows the first
    /// source does not hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub offset: Option<usize>,
    /// The class, as named by [`Class::as_str`].
    pub class: String,
    /// The common length, where every camera agrees on one.
    pub size: Option<usize>,
    /// Attribute bitfield of the first camera that has the property, as hex.
    pub attr: Option<String>,
    /// The names of the bits that are set.
    pub attr_names: Vec<String>,
    /// Whether the cameras disagree about the attribute bits.
    pub attr_differs: bool,
    /// Most differing byte positions between any value and the first.
    pub distance: usize,
    /// Whether any camera holds something other than its factory value.
    pub touched: bool,
    /// Whether a value could be written here at all.
    pub writable: bool,
    /// What the form of the value suggests: `switch`, `choice` or `plain`.
    pub shape: String,
    /// The value on each camera, `null` where it has no such property.
    pub values: Vec<Option<String>>,
    /// Why a value of this row may be sensitive, where one may be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub sensitive: Option<Kind>,
    /// Whether a source had the value replaced; its zeros are no value then.
    #[serde(default)]
    pub redacted: bool,
}

impl CompareRow {
    /// Whether the row belongs to an image behind the first.
    #[must_use]
    pub fn from_further_image(&self) -> bool {
        self.id.contains(':')
    }
}

/// Where one side of a comparison came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CompareSource {
    /// The file that was read.
    pub file: String,
    /// The camera it describes.
    pub camera: DumpCamera,
    /// How many properties it holds.
    pub properties: usize,
}

/// The result of comparing two or more dumps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CompareReport {
    /// Format identifier, [`COMPARE_SCHEMA`].
    pub schema: String,
    /// Which version of the toolkit wrote it.
    pub tool: String,
    /// When, as `YYYY-MM-DDTHH:MM:SSZ`.
    pub created: String,
    /// The rule that decided what counts as near.
    pub similar_distance: usize,
    /// Properties that were excluded as self-changing, as hex ids.
    pub noise_ids: Vec<String>,
    /// Whether that list was derived from two readings of the same camera.
    pub noise_measured: bool,
    /// The dumps that were compared, in column order.
    pub sources: Vec<CompareSource>,
    /// How many properties fell into each class, before any filtering.
    pub counts: BTreeMap<String, usize>,
    /// How many properties were compared in total.
    pub total: usize,
    /// Which classes `rows` holds.
    pub included: Vec<String>,
    /// One row per property, by ascending id.
    pub rows: Vec<CompareRow>,
    /// What was left out, in plain words.
    pub privacy: String,
    /// Where the findings sit in the first source's data region, by column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub map: Option<CompareMap>,
}

/// How many columns the comparison map divides the data region into.
const MAP_COLUMNS: usize = 1024;

/// Where the findings of a comparison sit in the data region of the first source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CompareMap {
    /// First byte of the data region.
    pub data_start: usize,
    /// First byte after the data region.
    pub data_end: usize,
    /// Bytes each column covers.
    pub column_bytes: usize,
    /// For each column, how many rows of each class begin in it.
    pub columns: Vec<BTreeMap<String, usize>>,
}

/// Which rows an export keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    /// The classes to keep, by their [`Class::as_str`] names.
    pub classes: BTreeSet<String>,
    /// Keep only properties that could be written.
    pub only_writable: bool,
    /// Keep only properties the toolkit has a name for.
    pub only_named: bool,
    /// Keep only properties a firmware name table names.
    pub only_fw_named: bool,
    /// Keep only properties whose form suggests a setting (`switch` or
    /// `choice`).
    pub only_switches: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            classes: Class::all().iter().map(|c| c.as_str().to_string()).collect(),
            only_writable: false,
            only_named: false,
            only_fw_named: false,
            only_switches: false,
        }
    }
}

/// What the comparison treats as near, and what it ignores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareOptions {
    /// Largest number of differing bytes still called similar.
    pub similar_distance: usize,
    /// Properties to exclude as self-changing.
    pub noise: BTreeSet<u32>,
    /// Also exclude whatever differs between two dumps of the same camera.
    pub auto_noise: bool,
    /// Pair properties across sources of different models by their firmware
    /// name rather than by id. Ignored where every source is the same model,
    /// and for properties no source has a firmware name for.
    pub align_by_name: bool,
    /// Whether values that may be sensitive are compared and shown as they are.
    pub privacy: Privacy,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            similar_distance: cmp::DEFAULT_SIMILAR_DISTANCE,
            noise: BTreeSet::new(),
            auto_noise: true,
            align_by_name: false,
            privacy: Privacy::Mask,
        }
    }
}

/// Where one image sits in a `Backup.bin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ImageSpan {
    /// First byte of the image in the file.
    pub start: usize,
    /// Meaningful bytes in the image.
    pub size: usize,
}

/// How many value bytes an index entry carries; enough to recognise a value at a glance.
const INDEX_VALUE_BYTES: usize = 8;

/// Where one value lies, so a map can say what the pointer is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct IndexEntry {
    /// First byte of the value in its image.
    pub offset: usize,
    /// Bytes reserved for the value.
    pub size: usize,
    /// Composite id, as hex.
    pub id: String,
    /// The toolkit's or the firmware's name, where one is known.
    pub name: Option<String>,
    /// The first bytes of the value as spaced hex; empty when withheld.
    pub value: String,
    /// Whether the value was withheld.
    pub redacted: bool,
}

/// The values of one image, by ascending offset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct IndexImage {
    /// Where the image starts in the file.
    pub start: usize,
    /// Its values, sorted by offset.
    pub entries: Vec<IndexEntry>,
}

/// Every image of a dump with where its values lie.
#[must_use]
pub fn image_index(dump: &DumpFile) -> Vec<IndexImage> {
    let entries = |properties: &[PropertyView]| {
        let mut out: Vec<IndexEntry> = properties
            .iter()
            .filter_map(|p| {
                Some(IndexEntry {
                    offset: parse_hex_u32(&p.offset)? as usize,
                    size: p.size.max(p.max_size),
                    id: p.id.clone(),
                    name: p.name.clone().or_else(|| p.fw_name.as_ref().map(|f| f.name.clone())),
                    value: if p.redacted {
                        String::new()
                    } else {
                        p.hex
                            .split_whitespace()
                            .take(INDEX_VALUE_BYTES)
                            .collect::<Vec<_>>()
                            .join(" ")
                    },
                    redacted: p.redacted,
                })
            })
            .collect();
        out.sort_by_key(|e| e.offset);
        out
    };
    std::iter::once(IndexImage { start: 0, entries: entries(&dump.properties) })
        .chain(dump.further_images.iter().filter_map(|f| {
            Some(IndexImage {
                start: parse_hex_u32(&f.offset)? as usize,
                entries: entries(&f.properties),
            })
        }))
        .collect()
}

/// What a front-end shows after a dump was written.
///
/// Everything but the values: a window needs the shape of the image and the
/// tally, and shipping several megabytes of hex through the IPC channel to
/// display a dozen numbers would be waste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct DumpSummary {
    /// Where the dump was written.
    pub path: String,
    /// Which camera it came from.
    pub camera: DumpCamera,
    /// The shape of the image.
    pub layout: DumpLayout,
    /// How many properties were written.
    pub properties: usize,
    /// How many of them had their value withheld.
    pub redacted: usize,
    /// Where the backup image was kept, when the user asked to keep it.
    pub image_path: Option<String>,
    /// Where the images behind the first sit in the file.
    #[serde(default)]
    pub further_images: Vec<ImageSpan>,
    /// What was left out, in plain words.
    pub privacy: String,
}

impl DumpFile {
    /// The parts of this dump a front-end displays.
    #[must_use]
    pub fn summary(&self, path: &Path, image_path: Option<&Path>) -> DumpSummary {
        DumpSummary {
            path: path.display().to_string(),
            camera: self.camera.clone(),
            layout: self.layout.clone(),
            properties: self.properties.len(),
            redacted: self.all_properties().filter(|p| p.redacted).count(),
            image_path: image_path.map(|p| p.display().to_string()),
            further_images: self
                .further_images
                .iter()
                .filter_map(|f| {
                    Some(ImageSpan {
                        start: parse_hex_u32(&f.offset)? as usize,
                        size: f.layout.image_size,
                    })
                })
                .collect(),
            privacy: self.privacy.clone(),
        }
    }

    /// A file name that says which camera and which day, without an extension.
    ///
    /// Model and region are what distinguishes the cameras a comparison is
    /// about, so a list of these files reads correctly without anybody having
    /// named them.
    #[must_use]
    pub fn stem(&self) -> String {
        let keep = |s: &str| -> String {
            s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
        };
        let model = self.camera.model.as_deref().unwrap_or("camera");
        let day = self.taken.split('T').next().unwrap_or(&self.taken);
        format!("{}-{}-{}", keep(model), keep(&self.camera.region), keep(day))
    }

    /// Every property of every image, the first image first.
    pub fn all_properties(&self) -> impl Iterator<Item = &PropertyView> {
        self.properties.iter().chain(self.further_images.iter().flat_map(|f| f.properties.iter()))
    }

    fn all_properties_mut(&mut self) -> impl Iterator<Item = &mut PropertyView> {
        self.properties
            .iter_mut()
            .chain(self.further_images.iter_mut().flat_map(|f| f.properties.iter_mut()))
    }

    /// Mark every value that may be sensitive and, unless `privacy` is
    /// [`Privacy::Full`], replace it.
    ///
    /// A value replaced already, in a file written that way, stays replaced:
    /// there is nothing left to show.
    pub fn apply(&mut self, privacy: Privacy) {
        for p in self.all_properties_mut() {
            if p.sensitive.is_none() && !p.redacted {
                p.sensitive = classify_view(p);
            }
            if privacy == Privacy::Mask && p.sensitive.is_some() && !p.redacted {
                mask(p);
            }
        }
        let replaced = self.all_properties().any(|p| p.redacted);
        self.privacy = Privacy::including(privacy == Privacy::Full && !replaced).describe();
    }

    /// This dump with every value that may be sensitive replaced.
    #[must_use]
    pub fn masked(&self) -> Self {
        let mut dump = self.clone();
        dump.apply(Privacy::Mask);
        dump
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use pmca_i18n::Localizer;

    use super::convert::parse_hex_bytes;
    use super::diff::compare_with_names;
    use super::dump::{dump_with_names, stamp};
    use super::*;

    fn localizer() -> Localizer {
        Localizer::new("en-US")
    }

    /// A revision-4 image whose subsystem `0x00e7` holds three single bytes
    /// and, at index 3, the four bytes the toolkit knows as the serial number.
    ///
    /// The subsystem table has to run all the way to `0x00e7` for that id to
    /// resolve at all, which is why the tables are this large.
    fn image(serial: [u8; 4], other: u8) -> Vec<u8> {
        const SUBSYSTEMS: u32 = 0xe8;
        const PROPERTIES: u32 = 4;
        let data_offset: u32 = 0x700;
        let data_size: u32 = 0x100;
        let mut buf = vec![0u8; (data_offset + data_size) as usize];
        buf[12..16].copy_from_slice(b"BK4\0");
        buf[16..20].copy_from_slice(&SUBSYSTEMS.to_le_bytes());
        buf[20..24].copy_from_slice(&PROPERTIES.to_le_bytes());
        buf[24..28].copy_from_slice(&data_offset.to_le_bytes());
        buf[28..32].copy_from_slice(&data_size.to_le_bytes());
        buf[0xc0..0xc4].copy_from_slice(b"XX_U");

        // Every subsystem is empty except 0x00e7, which owns all four entries.
        let subsystem = 0x100 + 0xe7 * 6;
        buf[subsystem..subsystem + 2].copy_from_slice(&(PROPERTIES as u16).to_le_bytes());
        buf[subsystem + 2..subsystem + 6].copy_from_slice(&0u32.to_le_bytes());

        let table = 0x100 + SUBSYSTEMS as usize * 6;
        let entries: [(u16, u32, u32); 4] =
            [(0, 1, 0x700), (0, 1, 0x701), (0, 1, 0x702), (0, 4, 0x710)];
        for (i, (attr, size, off)) in entries.iter().enumerate() {
            let e = table + i * 6;
            buf[e..e + 2].copy_from_slice(&attr.to_le_bytes());
            buf[e + 2..e + 6].copy_from_slice(&((size << 24) | off).to_le_bytes());
        }
        buf[0x700] = other;
        buf[0x710..0x714].copy_from_slice(&serial);

        let end = (data_offset + data_size) as usize;
        let sum: u32 = buf[..end]
            .iter()
            .enumerate()
            .filter(|(i, _)| !(0x20..0x24).contains(i))
            .map(|(_, &b)| u32::from(b))
            .fold(0u32, u32::wrapping_add);
        buf[0x20..0x24].copy_from_slice(&sum.to_le_bytes());
        buf
    }

    /// The id of the first of those single bytes.
    const FIRST: &str = "0x00e70000";

    fn dump_of(serial: [u8; 4], other: u8) -> DumpFile {
        dump_image(&localizer(), &image(serial, other), Privacy::Mask, None).unwrap()
    }

    #[test]
    fn a_dump_round_trips_through_json() {
        let file = dump_of([1, 2, 3, 4], 9);
        let text = serde_json::to_string(&file).unwrap();
        let back: DumpFile = serde_json::from_str(&text).unwrap();
        assert_eq!(file, back);
        assert_eq!(back.to_dump().entries.len(), file.properties.len());
    }

    #[test]
    fn values_survive_the_hex_round_trip() {
        let file = dump_of([1, 2, 3, 4], 9);
        let dump = file.to_dump();
        assert_eq!(dump.entry(0x00e7_0000).unwrap().data, vec![9]);
    }

    #[test]
    fn the_serial_number_is_withheld_but_its_length_is_kept() {
        let file = dump_of([1, 2, 3, 4], 9);
        let serial = file.properties.iter().find(|p| p.id == "0x00e70003").unwrap();
        assert_eq!(serial.name.as_deref(), Some("serialNumber"));
        assert!(serial.redacted);
        assert_eq!(serial.size, 4);
        assert_eq!(serial.hex, "00 00 00 00");
        assert_eq!(serial.sensitive, Some(Kind::Serial));
        assert!(!serde_json::to_string(&file).unwrap().contains("01 02 03 04"));
    }

    #[test]
    fn a_full_dump_keeps_the_serial_number_and_marks_it() {
        let file = dump_image(&localizer(), &image([1, 2, 3, 4], 9), Privacy::Full, None).unwrap();
        let serial = file.properties.iter().find(|p| p.id == "0x00e70003").unwrap();
        assert!(!serial.redacted);
        assert_eq!(serial.hex, "01 02 03 04");
        assert_eq!(serial.sensitive, Some(Kind::Serial));
        assert!(file.privacy.starts_with("Complete"));

        // Masking it later gives the same as masking it at once.
        let masked = file.masked();
        assert_eq!(masked.properties, dump_of([1, 2, 3, 4], 9).properties);
        assert!(masked.privacy.starts_with("Values that may be sensitive"));
    }

    #[test]
    fn a_full_dump_read_back_masked_loses_its_sensitive_values() {
        let dir = std::env::temp_dir().join(format!("pmca-sensitive-{}", stamp()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("full.json");
        let full = dump_image(&localizer(), &image([1, 2, 3, 4], 9), Privacy::Full, None).unwrap();
        save(&full, &path).unwrap();
        let masked = read_dump(&localizer(), &path, Privacy::Mask).unwrap();
        assert!(masked.properties.iter().find(|p| p.id == "0x00e70003").unwrap().redacted);
        let again = read_dump(&localizer(), &path, Privacy::Full).unwrap();
        assert_eq!(again.properties, full.properties);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_masked_comparison_marks_the_row_and_a_full_one_shows_the_values() {
        let full =
            |serial| dump_image(&localizer(), &image(serial, 9), Privacy::Full, None).unwrap();
        let files = [
            (PathBuf::from("a.json"), full([1, 2, 3, 4])),
            (PathBuf::from("b.json"), full([9, 9, 9, 9])),
        ];
        let options = CompareOptions {
            auto_noise: false,
            privacy: Privacy::Full,
            ..CompareOptions::default()
        };
        let report = compare_with_names(&files, &options, &[]);
        let row = report.rows.iter().find(|r| r.id == "0x00e70003").unwrap();
        assert_eq!(row.sensitive, Some(Kind::Serial));
        assert!(!row.redacted);
        assert_eq!(row.class, "different");
        assert!(report.privacy.starts_with("Complete"));

        let masked: Vec<_> = files.iter().map(|(p, d)| (p.clone(), d.masked())).collect();
        let report =
            compare_with_names(&masked, &CompareOptions { privacy: Privacy::Mask, ..options }, &[]);
        let row = report.rows.iter().find(|r| r.id == "0x00e70003").unwrap();
        assert!(row.redacted);
        assert_eq!(row.values, vec![Some("00 00 00 00".into()), Some("00 00 00 00".into())]);
    }

    #[test]
    fn the_camera_id_matches_itself_without_carrying_the_serial() {
        let one = dump_of([1, 2, 3, 4], 9);
        let same = dump_of([1, 2, 3, 4], 7);
        let other = dump_of([9, 9, 9, 9], 9);
        assert_eq!(one.camera.camera_id, same.camera.camera_id);
        assert_ne!(one.camera.camera_id, other.camera.camera_id);
        assert!(!one.camera.camera_id.contains("01020304"));
    }

    #[test]
    fn two_identical_images_compare_as_identical() {
        let a = (PathBuf::from("a.json"), dump_of([1, 2, 3, 4], 9));
        let b = (PathBuf::from("b.json"), dump_of([1, 2, 3, 4], 9));
        let report = compare_dumps(&[a, b], &CompareOptions::default());
        assert!(report.rows.iter().all(|r| r.class != "different"));
        assert_eq!(report.total, report.rows.len());
    }

    #[test]
    fn a_changed_byte_shows_up_as_similar() {
        let a = (PathBuf::from("a.json"), dump_of([1, 2, 3, 4], 9));
        let b = (PathBuf::from("b.json"), dump_of([9, 9, 9, 9], 8));
        let options = CompareOptions { auto_noise: false, ..CompareOptions::default() };
        let report = compare_dumps(&[a, b], &options);
        let row = report.rows.iter().find(|r| r.id == FIRST).unwrap();
        assert_eq!(row.class, "similar");
        assert_eq!(row.values, vec![Some("09".into()), Some("08".into())]);
    }

    #[test]
    fn two_different_cameras_produce_no_measured_noise() {
        let a = (PathBuf::from("a.json"), dump_of([1, 2, 3, 4], 9));
        let b = (PathBuf::from("b.json"), dump_of([9, 9, 9, 9], 8));
        let report = compare_dumps(&[a, b], &CompareOptions::default());
        assert!(!report.noise_measured);
        assert!(report.noise_ids.is_empty());
    }

    #[test]
    fn the_same_camera_twice_turns_its_differences_into_noise() {
        let a = (PathBuf::from("a.json"), dump_of([1, 2, 3, 4], 9));
        let b = (PathBuf::from("b.json"), dump_of([1, 2, 3, 4], 8));
        let report = compare_dumps(&[a, b], &CompareOptions::default());
        assert!(report.noise_measured);
        let row = report.rows.iter().find(|r| r.id == FIRST).unwrap();
        assert_eq!(row.class, "noise");
    }

    /// Two images in one file, as the ILCE-7CR sends them.
    fn two_images(first: u8, second: u8) -> Vec<u8> {
        let mut buf = image([1, 2, 3, 4], first);
        buf.resize(0x1000, 0);
        buf.extend_from_slice(&image([1, 2, 3, 4], second));
        buf
    }

    #[test]
    fn a_second_image_is_dumped_but_never_writable() {
        let file = dump_image(&localizer(), &two_images(9, 5), Privacy::Mask, None).unwrap();
        assert_eq!(file.further_images.len(), 1);
        let further = &file.further_images[0];
        assert_eq!(further.offset, "0x00001000");
        assert!(further.properties.iter().all(|p| !p.writable));
        // The serial rule follows the id, so it holds in the second image too.
        assert!(further.properties.iter().find(|p| p.id == "0x00e70003").unwrap().redacted);
        let back: DumpFile = serde_json::from_str(&serde_json::to_string(&file).unwrap()).unwrap();
        assert_eq!(back, file);
    }

    #[test]
    fn second_image_rows_carry_their_image_number() {
        let read = |first, second| {
            dump_image(&localizer(), &two_images(first, second), Privacy::Mask, None).unwrap()
        };
        let a = (PathBuf::from("a.json"), read(9, 5));
        let b = (PathBuf::from("b.json"), read(9, 6));
        let options = CompareOptions { auto_noise: false, ..CompareOptions::default() };
        let report = compare_dumps(&[a, b], &options);
        let first = report.rows.iter().find(|r| r.id == FIRST).unwrap();
        assert_eq!(first.class, "identical");
        let row = report.rows.iter().find(|r| r.id == format!("2:{FIRST}")).unwrap();
        assert_eq!(row.class, "similar");
        assert!(row.from_further_image() && !row.writable);
        assert_eq!(report.total, report.rows.len());
        assert!(report_text(&localizer(), &report).contains(&format!("2:{FIRST}")));
    }

    /// A dump whose first property carries the firmware name `name`.
    fn named_dump(other: u8, name: &str) -> DumpFile {
        let mut file = dump_of([1, 2, 3, 4], other);
        let first = file.properties.iter_mut().find(|p| p.id == FIRST).unwrap();
        first.fw_name = Some(FwName {
            name: name.to_string(),
            evidence: "fw-log".to_string(),
            conflict: false,
            table: "p/t".to_string(),
            usb_read: false,
        });
        file
    }

    #[test]
    fn a_comparison_carries_the_names_its_dumps_brought() {
        let options = CompareOptions { auto_noise: false, ..CompareOptions::default() };
        let a = (PathBuf::from("a.json"), named_dump(9, "NAME_A"));
        let b = (PathBuf::from("b.json"), dump_of([9, 9, 9, 9], 8));
        let report = compare_with_names(&[a.clone(), b], &options, &[]);
        let row = report.rows.iter().find(|r| r.id == FIRST).unwrap();
        assert_eq!(row.fw_name.as_ref().unwrap().name, "NAME_A");
        assert_eq!(row.fw_name_for, Some(vec![1]));
        assert!(report_text(&localizer(), &report).contains("fw=\"NAME_A\" [fw-log] (only #1)"));
        let named = Filter { only_fw_named: true, ..Filter::default() };
        assert_eq!(report.filtered(&named).rows.len(), 1);

        let c = (PathBuf::from("c.json"), named_dump(8, "NAME_C"));
        let report = compare_with_names(&[a, c], &options, &[]);
        let fw = report.rows.iter().find(|r| r.id == FIRST).unwrap().fw_name.clone().unwrap();
        assert_eq!(fw.name, "NAME_A | NAME_C");
        assert!(fw.conflict);
        assert!(report.rows.iter().find(|r| r.id == FIRST).unwrap().fw_name_for.is_none());
    }

    fn named(name: &str) -> Option<FwName> {
        Some(FwName {
            name: name.to_string(),
            evidence: "fw-log".to_string(),
            conflict: false,
            table: "p/t".to_string(),
            usb_read: false,
        })
    }

    #[test]
    fn different_models_line_up_by_firmware_name() {
        let mut a = named_dump(9, "SAME_NAME");
        a.camera.model = Some("ILCE-6000".to_string());
        let mut b = dump_of([9, 9, 9, 9], 9);
        b.camera.model = Some("DSC-RX1R".to_string());
        let second = b.properties.iter_mut().find(|p| p.id == "0x00e70001").unwrap();
        second.fw_name = named("SAME_NAME");
        second.hex = "09".to_string();
        let files = [(PathBuf::from("a.json"), a), (PathBuf::from("b.json"), b)];
        let options =
            CompareOptions { auto_noise: false, align_by_name: true, ..CompareOptions::default() };
        let report = compare_with_names(&files, &options, &[]);
        let row = report
            .rows
            .iter()
            .find(|r| r.fw_name.as_ref().is_some_and(|f| f.name == "SAME_NAME"))
            .unwrap();
        assert_eq!(
            row.ids_by_source.as_deref(),
            Some(&[Some(FIRST.to_string()), Some("0x00e70001".to_string())][..])
        );
        assert_eq!(row.class, "identical");

        let by_id = CompareOptions { align_by_name: false, ..options };
        assert!(
            compare_with_names(&files, &by_id, &[]).rows.iter().all(|r| r.ids_by_source.is_none())
        );
    }

    #[test]
    fn a_dump_without_names_leaves_the_field_out() {
        let file = dump_with_names(&localizer(), &image([1, 2, 3, 4], 9), Privacy::Mask, None, &[])
            .unwrap();
        assert!(file.properties.iter().all(|p| p.fw_name.is_none()));
        assert!(!serde_json::to_string(&file).unwrap().contains("fwName"));
    }

    #[test]
    fn a_dump_without_further_images_still_reads() {
        let mut value = serde_json::to_value(dump_of([1, 2, 3, 4], 9)).unwrap();
        value.as_object_mut().unwrap().remove("furtherImages");
        let file: DumpFile = serde_json::from_value(value).unwrap();
        assert!(file.further_images.is_empty());
    }

    #[test]
    fn a_filter_keeps_the_counts_but_drops_the_rows() {
        let a = (PathBuf::from("a.json"), dump_of([1, 2, 3, 4], 9));
        let b = (PathBuf::from("b.json"), dump_of([9, 9, 9, 9], 8));
        let options = CompareOptions { auto_noise: false, ..CompareOptions::default() };
        let report = compare_dumps(&[a, b], &options);
        let filter =
            Filter { classes: ["similar".to_string()].into_iter().collect(), ..Filter::default() };
        let narrowed = report.filtered(&filter);
        assert_eq!(narrowed.counts, report.counts);
        assert_eq!(narrowed.included, vec!["similar".to_string()]);
        assert!(narrowed.rows.iter().all(|r| r.class == "similar"));
        assert!(narrowed.rows.len() < report.rows.len());
    }

    #[test]
    fn a_difference_is_counted_in_the_column_of_its_offset() {
        let a = (PathBuf::from("a.json"), dump_of([1, 2, 3, 4], 9));
        let b = (PathBuf::from("b.json"), dump_of([1, 2, 3, 4], 8));
        let options =
            CompareOptions { auto_noise: false, similar_distance: 0, ..CompareOptions::default() };
        let report = compare_dumps(&[a, b], &options);
        let row = report.rows.iter().find(|r| r.id == FIRST).unwrap();
        assert_eq!(row.class, "different");
        assert_eq!(row.offset, Some(0x700));
        let map = report.map.as_ref().unwrap();
        let column = (0x700 - map.data_start) / map.column_bytes;
        assert_eq!(map.columns[column].get("different"), Some(&1));
        let total: usize = map.columns.iter().filter_map(|c| c.get("different")).sum();
        assert_eq!(total, 1);
    }

    #[test]
    fn the_index_finds_a_value_by_its_offset() {
        let index = image_index(&dump_of([1, 2, 3, 4], 9));
        let first = &index[0];
        assert_eq!(first.start, 0);
        assert!(first.entries.windows(2).all(|w| w[0].offset <= w[1].offset));
        let entry = first.entries.iter().find(|e| e.offset == 0x700).unwrap();
        assert_eq!(entry.id, FIRST);
        assert!(!entry.value.is_empty());
    }

    #[test]
    fn a_filtered_report_drops_the_map() {
        let a = (PathBuf::from("a.json"), dump_of([1, 2, 3, 4], 9));
        let b = (PathBuf::from("b.json"), dump_of([1, 2, 3, 4], 8));
        let options = CompareOptions { auto_noise: false, ..CompareOptions::default() };
        let report = compare_dumps(&[a, b], &options);
        assert!(report.map.is_some());
        assert!(report.filtered(&Filter::default()).map.is_none());
    }

    #[test]
    fn the_layout_reports_the_reserve_before_the_data_region() {
        let file = dump_of([1, 2, 3, 4], 9);
        assert_eq!(file.layout.free.subsystem_table, 0xe8 * 6);
        assert_eq!(file.layout.free.property_table, 4 * 6);
        assert_eq!(file.layout.free.table_reserve, 0x700 - (0x100 + 0xe8 * 6 + 4 * 6));
        assert_eq!(file.layout.free.data_size, 0x100);
        assert_eq!(file.layout.free.data_used, 3 + 4);
        assert_eq!(file.layout.free.data_free, 0x100 - 7);
        assert_eq!(file.layout.present, 4);
    }

    #[test]
    fn json_is_recognised_without_parsing_it() {
        assert!(looks_like_json(b"  {\"schema\": 1}"));
        assert!(!looks_like_json(&image([0; 4], 0)));
    }

    #[test]
    fn hex_parsing_accepts_both_spacings() {
        assert_eq!(parse_hex_bytes("00 ff 1a"), vec![0x00, 0xff, 0x1a]);
        assert_eq!(parse_hex_bytes("00ff1a"), vec![0x00, 0xff, 0x1a]);
        assert_eq!(parse_hex_bytes(""), Vec::<u8>::new());
    }

    #[test]
    fn comparing_fewer_than_two_files_is_refused() {
        let err =
            compare_paths(&localizer(), &[PathBuf::from("a.json")], &CompareOptions::default());
        assert!(err.is_err());
    }

    #[test]
    fn a_setting_only_other_models_keep_at_an_id_does_not_name_it_on_this_one() {
        let camera = |model: Option<&str>| crate::names::camera_key_of(model, None, None);
        let at = |model| name_at(0x0107_0735, 1, &camera(model));
        assert_eq!(at(Some("NEX-5T")).as_deref(), Some("styleContrastMyStyle"));
        assert_eq!(at(Some("ILCE-6000")), None);
        assert_eq!(at(None).as_deref(), Some("styleContrastMyStyle"));
    }

    #[test]
    fn a_saved_dump_is_named_by_todays_catalogue() {
        let mut file = dump_image(&localizer(), &image([0; 4], 0), Privacy::Full, None).unwrap();
        file.camera.model = Some("ILCE-6000".to_string());
        file.properties[0].name = Some("staleName".to_string());
        fill_names(&mut file, &[]);
        assert_eq!(file.properties[0].name, None);
    }
}
