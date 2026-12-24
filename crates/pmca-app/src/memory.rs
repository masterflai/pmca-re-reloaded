//! One camera's settings store, row by row, for reading.
//!
//! The store stays in the backend; a front-end asks for the groups, then for
//! one filtered page of a group at a time, because a store holds over ten
//! thousand properties. A second reading of the same camera can be laid over
//! the first, so every value that changed in between is marked.
//!
//! Values that may be sensitive are shown replaced until the user asks to see
//! them ([`Memory::reveal`]); until then they never leave the backend.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use pmca_i18n::Localizer;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::compare::{self, DumpCamera, DumpFile, Privacy, PropertyView};
use crate::names::{self, FwName, FwValue, NameTableInfo, NameView};
use crate::own_names::OwnName;
use crate::sensitive::Kind;

/// The most value bytes a row carries; the detail and the dump have them all.
const VALUE_BYTES: usize = 64;

/// The most rows one page holds.
const MAX_PAGE: usize = 1000;

type Values = HashMap<String, String>;

/// A store as the view holds it, with the reading before it if one was laid under.
pub struct Memory {
    /// The store on screen: values that may be sensitive replaced, unless
    /// [`Self::reveal`] asked for them.
    pub dump: DumpFile,
    /// The same store the other way round.
    other: DumpFile,
    before: Option<Values>,
    before_other: Option<Values>,
    same_camera: Option<bool>,
    slot_count: Option<usize>,
    revealed: bool,
}

impl Memory {
    /// A store on its own, read in full and shown with sensitive values replaced.
    #[must_use]
    pub fn new(mut full: DumpFile) -> Self {
        // Marks without replacing; a dump read in full has been through it already.
        full.apply(Privacy::Full);
        Self {
            slot_count: compare::memory_set_slot_count(&full),
            dump: full.masked(),
            other: full,
            before: None,
            before_other: None,
            same_camera: None,
            revealed: false,
        }
    }

    /// A newer reading, with `previous` kept to mark what changed. Shown the
    /// way `previous` was.
    #[must_use]
    pub fn after(full: DumpFile, previous: &Self) -> Self {
        let values =
            |d: &DumpFile| rows(d).map(|(image, p)| (row_id(image, p), p.hex.clone())).collect();
        let same = !full.camera.camera_id.is_empty()
            && full.camera.camera_id == previous.dump.camera.camera_id;
        let mut memory = Self::new(full);
        memory.before = Some(values(previous.view(false)));
        memory.before_other = Some(values(previous.view(true)));
        memory.same_camera = Some(same);
        memory.reveal(previous.revealed);
        memory
    }

    fn view(&self, revealed: bool) -> &DumpFile {
        if revealed == self.revealed { &self.dump } else { &self.other }
    }

    /// Show the values that may be sensitive as they are, or replaced again.
    pub fn reveal(&mut self, on: bool) {
        if on != self.revealed {
            std::mem::swap(&mut self.dump, &mut self.other);
            std::mem::swap(&mut self.before, &mut self.before_other);
            self.revealed = on;
        }
    }

    /// Whether the values that may be sensitive are shown as they are.
    #[must_use]
    pub fn revealed(&self) -> bool {
        self.revealed
    }

    fn before_of(&self, id: &str) -> Option<&String> {
        self.before.as_ref()?.get(id)
    }

    fn changed(&self, id: &str, hex: &str) -> bool {
        self.before.as_ref().is_some_and(|b| b.get(id).is_none_or(|old| old != hex))
    }
}

/// Which rows the view asks for.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryQuery {
    /// Part of an id, a name, a note or a value; empty for all.
    #[serde(default)]
    pub text: String,
    /// Only properties with a toolkit, firmware or own name.
    #[serde(default)]
    pub only_named: bool,
    /// Only properties that differ from their factory value.
    #[serde(default)]
    pub only_touched: bool,
    /// Only properties a value could be written to.
    #[serde(default)]
    pub only_writable: bool,
    /// Only properties that changed since the reading before.
    #[serde(default)]
    pub only_changed: bool,
    /// Leave out values that look like they carry nothing.
    #[serde(default)]
    pub hide_empty: bool,
    /// Include the images behind the first.
    #[serde(default)]
    pub further: bool,
    /// Only this group, as [`MemoryGroup::key`] names it.
    #[serde(default)]
    pub group: Option<String>,
    /// First matching row to return.
    #[serde(default)]
    pub offset: usize,
    /// How many rows to return.
    #[serde(default)]
    pub limit: usize,
}

/// One property as the view shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MemoryRow {
    /// Composite id, as hex; `2:0x…` for the second image.
    pub id: String,
    /// The group it belongs to.
    pub group: String,
    /// The toolkit's name for the setting, where it knows one.
    pub name: Option<String>,
    /// The firmware's name, where an installed plugin or the dump knows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub fw_name: Option<FwName>,
    /// The user's own name and note.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub own: Option<OwnName>,
    /// Meaning of a known switch or a measured camera setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub meaning: Option<String>,
    /// The firmware's name for the stored value, where an installed table has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub fw_value: Option<FwValue>,
    /// What the user noted the camera showed for this stored value.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub own_value: Option<String>,
    /// Whether the value is an array with one element per memory set.
    pub memory_set: bool,
    /// Length of the value.
    pub size: usize,
    /// Attribute bitfield, as hex.
    pub attr: String,
    /// The names of the bits that are set.
    pub attr_names: Vec<String>,
    /// The value as spaced hex, cut after 64 bytes.
    pub value: String,
    /// Whether `value` was cut.
    pub truncated: bool,
    /// Whether the value differs from the factory value.
    pub touched: bool,
    /// Whether a value could be written here at all.
    pub writable: bool,
    /// Whether the value looks like it carries nothing.
    pub empty: bool,
    /// Whether the value was withheld.
    pub redacted: bool,
    /// Why the value may be sensitive, where it may be.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub sensitive: Option<Kind>,
    /// Whether the value changed since the reading before.
    pub changed: bool,
}

/// One page of rows and how many match in all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MemoryPage {
    /// Rows that match the query, over all pages.
    pub total: usize,
    /// The rows of this page.
    pub rows: Vec<MemoryRow>,
}

/// The properties of one subsystem that match a query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MemoryGroup {
    /// The subsystem, as hex; `2:0x…` for the second image.
    pub key: String,
    /// The word the firmware names in this subsystem begin with most often.
    pub label: Option<String>,
    /// Matching properties.
    pub total: usize,
    /// How many of them have a name of any kind.
    pub named: usize,
    /// How many of them changed since the reading before.
    pub changed: usize,
}

/// Everything about one property.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MemoryDetail {
    /// The row, as the table shows it.
    pub row: MemoryRow,
    /// The whole value, as spaced hex.
    pub hex: String,
    /// The factory value, where the property has one.
    pub reset: Option<String>,
    /// The value in the reading before, where one was laid under.
    pub before: Option<String>,
    /// First byte of the value in the image, as hex.
    pub offset: String,
    /// Bytes reserved for the value.
    pub max_size: usize,
    /// The value split into memory-set slots, for an array that holds one element per slot.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub memory_sets: Option<Vec<MemorySlot>>,
    /// For a setting, the array right behind it that keeps its memory sets; for
    /// such an array, the setting right in front of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub partner: Option<MemoryPartner>,
    /// Which setting the program's catalogue places here on this camera, and
    /// what that rests on.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub origin: Option<SettingOrigin>,
}

/// A setting the catalogue places at a property, with what that rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SettingOrigin {
    /// The setting's key.
    pub key: String,
    /// Fluent id of its label.
    pub label_key: String,
    /// The English label, for settings without a translated one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub label: Option<String>,
    /// Why the place is not settled for this camera (`notTried`,
    /// `firmwareUnknown`, `firmwareOutside`), or `None` when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub doubt: Option<String>,
    /// The observations it rests on.
    pub observations: Vec<ObservationView>,
}

/// One observation behind a place, as the catalogue records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ObservationView {
    /// `camera`, `analysis`, `camset`, `community`, `checked` or `assumed`.
    pub method: String,
    /// The model, `*` for many.
    pub model: String,
    /// The firmware version, where recorded.
    pub firmware: String,
    /// Where it is documented: a link or a test.
    pub source: String,
    /// What was seen.
    pub text: String,
}

/// What the catalogue says about property `id` of the camera a dump describes.
fn origin(dump: &DumpFile, id: u32) -> Option<SettingOrigin> {
    origin_at(&camera_key(&dump.camera), id)
}

/// What the catalogue says about property `id` of `camera`.
pub(crate) fn origin_at(
    camera: &pmca_platform::catalog::CameraKey,
    id: u32,
) -> Option<SettingOrigin> {
    use pmca_platform::catalog::{self, Doubt};
    let c = catalog::catalog();
    let r = c.at(id, camera)?;
    Some(SettingOrigin {
        key: r.location.key.clone(),
        label_key: catalog::label_key(&r.location.key),
        label: c.setting(&r.location.key).and_then(|s| s.label.clone()),
        doubt: r.doubt.map(|d| {
            match d {
                Doubt::NotTried => "notTried",
                Doubt::FirmwareUnknown => "firmwareUnknown",
                Doubt::FirmwareOutside => "firmwareOutside",
            }
            .to_string()
        }),
        observations: c
            .observations_of(r.location)
            .map(|o| ObservationView {
                method: o.method.as_str().to_string(),
                model: o.model.clone(),
                firmware: o.firmware.clone(),
                source: o.source.clone(),
                text: o.text.clone(),
            })
            .collect(),
    })
}

/// The property that pairs with another as setting and memory-set array.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MemoryPartner {
    /// Its id.
    pub id: String,
    /// Its value, as spaced hex.
    pub hex: String,
    /// Its slots, when it is the memory-set array.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub memory_sets: Option<Vec<MemorySlot>>,
}

/// One element of a memory-set array.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MemorySlot {
    /// 0 is the working copy of the slot loaded last; 1 onwards are the slots.
    pub index: usize,
    /// The element, as spaced hex.
    pub hex: String,
}

/// What the view says about the store before the rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MemoryInfo {
    /// The file that was read.
    pub file: String,
    /// Which camera it came from.
    pub camera: DumpCamera,
    /// Properties of the first image.
    pub properties: usize,
    /// Properties of the images behind the first.
    pub further: usize,
    /// Properties of the first image with a firmware name.
    pub named: usize,
    /// Properties of the first image the program's own catalogue names.
    pub catalogued: usize,
    /// Properties with an own name.
    pub own: usize,
    /// The installed name tables that fit the camera, best first.
    pub tables: Vec<NameTableInfo>,
    /// How many values changed since the reading before, if one was laid under.
    pub changed: Option<usize>,
    /// Whether that reading came from the same camera.
    pub same_camera: Option<bool>,
    /// Elements per memory-set array (working copy plus slots), where the store says.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub memory_set_slots: Option<usize>,
    /// How many values may be sensitive, in every image.
    pub sensitive: usize,
    /// How many of them are replaced on screen; values the file itself had
    /// replaced stay so even when the others are shown.
    pub redacted: usize,
    /// Whether the values that may be sensitive are shown as they are.
    pub revealed: bool,
}

/// Read a dump or a `Backup.bin` in full and name what the installed tables know.
///
/// The values that may be sensitive are replaced only on screen, by [`Memory`].
pub fn open(l: &Localizer, path: &Path) -> Result<DumpFile> {
    compare::read_dump(l, path, Privacy::Full)
}

fn camera_key(camera: &DumpCamera) -> names::CameraKey {
    names::camera_key_of(
        camera.model.as_deref(),
        camera.firmware.as_deref(),
        camera.build.as_deref(),
    )
}

fn parse_id(id: &str) -> Option<u32> {
    u32::from_str_radix(id.strip_prefix("0x")?, 16).ok()
}

/// Every property with the number of the image it belongs to.
fn rows(dump: &DumpFile) -> impl Iterator<Item = (usize, &PropertyView)> {
    dump.properties.iter().map(|p| (1, p)).chain(
        dump.further_images
            .iter()
            .enumerate()
            .flat_map(|(i, f)| f.properties.iter().map(move |p| (i + 2, p))),
    )
}

fn row_id(image: usize, p: &PropertyView) -> String {
    if image > 1 { format!("{image}:{}", p.id) } else { p.id.clone() }
}

fn group_of(image: usize, p: &PropertyView) -> String {
    if image > 1 { format!("{image}:{}", p.subsystem) } else { p.subsystem.clone() }
}

/// The facts the view shows above the rows.
#[must_use]
pub fn info(memory: &Memory, own: &BTreeMap<String, OwnName>, path: &Path) -> MemoryInfo {
    let dump = &memory.dump;
    MemoryInfo {
        file: path.display().to_string(),
        camera: dump.camera.clone(),
        properties: dump.properties.len(),
        further: dump.further_images.iter().map(|f| f.properties.len()).sum(),
        named: dump.properties.iter().filter(|p| p.fw_name.is_some()).count(),
        catalogued: dump.properties.iter().filter(|p| p.name.is_some()).count(),
        own: own.len(),
        tables: names::table_infos(Some(&camera_key(&dump.camera))),
        changed: memory
            .before
            .as_ref()
            .map(|_| rows(dump).filter(|(i, p)| memory.changed(&row_id(*i, p), &p.hex)).count()),
        same_camera: memory.same_camera,
        memory_set_slots: memory.slot_count,
        sensitive: dump.all_properties().filter(|p| p.sensitive.is_some()).count(),
        redacted: dump.all_properties().filter(|p| p.redacted).count(),
        revealed: memory.revealed,
    }
}

/// The rows that match `query`, whichever group they are in.
fn matching<'a>(
    memory: &'a Memory,
    own: &'a BTreeMap<String, OwnName>,
    query: &'a MemoryQuery,
) -> impl Iterator<Item = MemoryRow> + 'a {
    let needle = query.text.trim().to_lowercase();
    rows(&memory.dump)
        .filter(move |(image, _)| query.further || *image == 1)
        .map(move |(image, p)| row(memory, own, image, p))
        .filter(move |r| keeps(r, query, &needle))
}

fn keeps(r: &MemoryRow, query: &MemoryQuery, needle: &str) -> bool {
    let named = r.name.is_some() || r.fw_name.is_some() || r.own.is_some();
    if (query.only_named && !named)
        || (query.only_touched && !r.touched)
        || (query.only_writable && !r.writable)
        || (query.only_changed && !r.changed)
        // A value that changed to nothing is still a change.
        || (query.hide_empty && r.empty && !query.only_changed)
        || query.group.as_ref().is_some_and(|g| *g != r.group)
    {
        return false;
    }
    if needle.is_empty() {
        return true;
    }
    let has = |s: &str| s.to_lowercase().contains(needle);
    r.id.contains(needle)
        || r.name.as_deref().is_some_and(has)
        || r.fw_name.as_ref().is_some_and(|f| has(&f.name))
        || r.own.as_ref().is_some_and(|o| has(&o.name) || has(&o.note))
        || r.value.contains(needle)
}

fn measured_value(dump: &DumpFile, p: &PropertyView, data: &[u8]) -> Option<&'static str> {
    if p.redacted || data.len() != p.size {
        return None;
    }
    let key = p.name.as_deref()?;
    match dump.camera.model.as_deref() {
        Some("DSC-RX1R") => {}
        Some("DSC-RX1RM2") if key == "jpegQualityBionzX" => {}
        _ => return None,
    }
    let camera = camera_key(&dump.camera);
    let place = pmca_platform::catalog::catalog().resolve(key, &camera)?;
    if place.doubt.is_some()
        || place.location.id != parse_id(&p.id)?
        || place.location.part_size != p.size
    {
        return None;
    }
    match (key, data) {
        ("photoSideRatioBionzX", [1]) => Some("3:2"),
        ("photoSideRatioBionzX", [2]) => Some("16:9"),
        ("jpegQualityBionzX", [0]) => Some("Standard"),
        ("jpegQualityBionzX", [1]) => Some("Fine"),
        ("gridLineBionzX", [0]) => Some("off"),
        ("gridLineBionzX", [1]) => Some("3×3"),
        ("audioSignalsBionzX", [1, 0, 0, 0]) => Some("on"),
        ("audioSignalsBionzX", [2, 0, 0, 0]) => Some("off"),
        ("colourTemperatureKelvinBionzX", [55]) => Some("5500 K"),
        ("colourTemperatureKelvinBionzX", [60]) => Some("6000 K"),
        ("photoPixelCountBionzX", [size @ 0..=2]) => {
            let ratio = dump
                .properties
                .iter()
                .find(|v| v.id == "0x01070012" && !v.redacted && v.size == 1)?;
            let labels = match ratio.hex.as_str() {
                "01" => ["L (24 MP)", "M (10 MP)", "S (4.6 MP)"],
                "02" => ["L (20 MP)", "M (8.7 MP)", "S (3.9 MP)"],
                _ => return None,
            };
            Some(labels[usize::from(*size)])
        }
        _ => None,
    }
}

fn row(
    memory: &Memory,
    own: &BTreeMap<String, OwnName>,
    image: usize,
    p: &PropertyView,
) -> MemoryRow {
    let id = row_id(image, p);
    let bytes: Vec<&str> = p.hex.split_whitespace().collect();
    let data: Vec<u8> = bytes.iter().filter_map(|b| u8::from_str_radix(b, 16).ok()).collect();
    let own = if image == 1 { own.get(&p.id).cloned() } else { None };
    let own_value = own
        .as_ref()
        .filter(|_| !p.redacted)
        .and_then(|o| o.values.get(&names::value_of(&data)?.to_string()).cloned());
    MemoryRow {
        group: group_of(image, p),
        name: p.name.clone(),
        fw_name: p.fw_name.clone(),
        own,
        own_value,
        memory_set: image == 1 && memory.slot_count.is_some_and(|n| slots(p, n).is_some()),
        meaning: p
            .name
            .as_deref()
            .and_then(|n| pmca_platform::tweaks::meaning(n, &data))
            .or_else(|| (image == 1).then(|| measured_value(&memory.dump, p, &data)).flatten())
            .map(str::to_string),
        fw_value: (image == 1 && !p.redacted).then(|| parse_id(&p.id)).flatten().and_then(|id| {
            let tables = names::tables();
            let view = NameView::new(tables, &camera_key(&memory.dump.camera));
            names::value_name(&view, id, &data)
        }),
        size: p.size,
        attr: p.attr.clone(),
        attr_names: p.attr_names.clone(),
        value: bytes[..bytes.len().min(VALUE_BYTES)].join(" "),
        truncated: bytes.len() > VALUE_BYTES,
        touched: p.touched,
        writable: p.writable,
        empty: p.empty,
        redacted: p.redacted,
        sensitive: p.sensitive,
        changed: memory.changed(&id, &p.hex),
        id,
    }
}

/// One page of the rows `query` asks for.
#[must_use]
pub fn page(memory: &Memory, own: &BTreeMap<String, OwnName>, query: &MemoryQuery) -> MemoryPage {
    let limit = query.limit.clamp(1, MAX_PAGE);
    let mut total = 0;
    let mut rows = Vec::new();
    for r in matching(memory, own, query) {
        if total >= query.offset && rows.len() < limit {
            rows.push(r);
        }
        total += 1;
    }
    MemoryPage { total, rows }
}

/// The groups that hold matching rows, in id order. The group filter is ignored.
#[must_use]
pub fn groups(
    memory: &Memory,
    own: &BTreeMap<String, OwnName>,
    query: &MemoryQuery,
) -> Vec<MemoryGroup> {
    let query = MemoryQuery { group: None, ..query.clone() };
    let mut groups: BTreeMap<(usize, String), MemoryGroup> = BTreeMap::new();
    for r in matching(memory, own, &query) {
        let image = r.id.split_once(':').map_or(1, |(i, _)| i.parse().unwrap_or(1));
        let g = groups.entry((image, r.group.clone())).or_insert_with(|| MemoryGroup {
            key: r.group.clone(),
            label: None,
            total: 0,
            named: 0,
            changed: 0,
        });
        g.total += 1;
        g.named += usize::from(r.name.is_some() || r.fw_name.is_some() || r.own.is_some());
        g.changed += usize::from(r.changed);
    }
    let labels = labels(&memory.dump);
    groups
        .into_values()
        .map(|mut g| {
            g.label = labels.get(g.key.rsplit(':').next().unwrap_or(&g.key)).cloned();
            g
        })
        .collect()
}

/// For each subsystem, the first word its firmware names share most, after a
/// leading word nearly every name in the dump starts with (in a dump with a\n/// handful of names, no word counts as such).
fn labels(dump: &DumpFile) -> HashMap<String, String> {
    let names: Vec<&str> = dump
        .properties
        .iter()
        .filter_map(|p| p.fw_name.as_ref().filter(|fw| !fw.conflict))
        .map(|fw| fw.name.as_str())
        .collect();
    let mut firsts: HashMap<&str, usize> = HashMap::new();
    for name in &names {
        if let Some((first, _)) = name.split_once('_') {
            *firsts.entry(first).or_default() += 1;
        }
    }
    let prefix = firsts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .filter(|(_, n)| names.len() >= 8 && *n * 10 >= names.len() * 9)
        .map(|(word, _)| format!("{word}_"));
    let mut words: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    for p in &dump.properties {
        let Some(fw) = &p.fw_name else { continue };
        let rest = prefix.as_deref().and_then(|x| fw.name.strip_prefix(x)).unwrap_or(&fw.name);
        let word = rest.split('_').next().unwrap_or(rest);
        if !word.is_empty() && !fw.conflict {
            *words.entry(&p.subsystem).or_default().entry(word).or_default() += 1;
        }
    }
    words
        .into_iter()
        .filter_map(|(sub, counts)| {
            let (word, _) = counts.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0)))?;
            Some((sub.to_string(), word.to_string()))
        })
        .collect()
}

/// Everything about the property `id`.
#[must_use]
pub fn detail(memory: &Memory, own: &BTreeMap<String, OwnName>, id: &str) -> Option<MemoryDetail> {
    let (image, p) = rows(&memory.dump).find(|(i, p)| row_id(*i, p) == id)?;
    let count = if image == 1 { memory.slot_count } else { None };
    let memory_sets = count.and_then(|n| slots(p, n));
    Some(MemoryDetail {
        row: row(memory, own, image, p),
        hex: p.hex.clone(),
        reset: p.reset.clone(),
        before: memory.before_of(id).filter(|old| **old != p.hex && !p.redacted).cloned(),
        offset: p.offset.clone(),
        max_size: p.max_size,
        partner: count.and_then(|n| partner(&memory.dump, p, n, memory_sets.is_some())),
        memory_sets,
        origin: (image == 1)
            .then(|| parse_id(&p.id))
            .flatten()
            .and_then(|i| origin(&memory.dump, i)),
    })
}

/// The memory-set array right behind a setting, or the setting right in front
/// of such an array, where the sizes say they belong together.
fn partner(
    dump: &DumpFile,
    p: &PropertyView,
    count: usize,
    is_sets: bool,
) -> Option<MemoryPartner> {
    let id = parse_id(&p.id)?;
    let other_id = if is_sets { id.checked_sub(1)? } else { id.checked_add(1)? };
    let other = dump.properties.iter().find(|q| parse_id(&q.id) == Some(other_id))?;
    if p.redacted || other.redacted {
        return None;
    }
    let (setting, sets) = if is_sets { (other, p) } else { (p, other) };
    let sets_slots = slots(sets, count)?;
    if setting.size == 0 || setting.size * count != sets.size || slots(setting, count).is_some() {
        return None;
    }
    Some(MemoryPartner {
        id: other.id.clone(),
        hex: other.hex.clone(),
        memory_sets: (!is_sets).then_some(sets_slots),
    })
}

/// An array property cut into `count` equal elements, one per memory-set slot.
fn slots(p: &PropertyView, count: usize) -> Option<Vec<MemorySlot>> {
    let attr = u16::from_str_radix(p.attr.trim_start_matches("0x"), 16).ok()?;
    if p.redacted
        || attr & pmca_core::backup::attr::ARRAY_DATA == 0
        || !p.size.is_multiple_of(count)
    {
        return None;
    }
    let bytes: Vec<&str> = p.hex.split_whitespace().collect();
    let width = bytes.len() / count;
    (width > 0).then(|| {
        bytes
            .chunks(width)
            .enumerate()
            .map(|(index, b)| MemorySlot { index, hex: b.join(" ") })
            .collect()
    })
}

/// Every row `query` keeps, as CSV with the whole value.
#[must_use]
pub fn csv(memory: &Memory, own: &BTreeMap<String, OwnName>, query: &MemoryQuery) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut out = String::from(
        "id,name,firmware_name,evidence,own_name,note,size,attributes,value,factory_value,touched,writable,changed\r\n",
    );
    let query = MemoryQuery { offset: 0, limit: usize::MAX, ..query.clone() };
    for r in matching(memory, own, &query) {
        let full = detail(memory, own, &r.id);
        let fw = r.fw_name.as_ref();
        let own = r.own.as_ref();
        let fields = [
            r.id.clone(),
            r.name.clone().unwrap_or_default(),
            fw.map(|f| f.name.clone()).unwrap_or_default(),
            fw.map(|f| if f.conflict { "conflict".to_string() } else { f.evidence.clone() })
                .unwrap_or_default(),
            own.map(|o| o.name.clone()).unwrap_or_default(),
            own.map(|o| o.note.clone()).unwrap_or_default(),
            r.size.to_string(),
            r.attr_names.join(" "),
            // Withheld; the zeros the dump keeps in its place are no value.
            if r.redacted {
                r.sensitive.map_or_else(
                    || "withheld".to_string(),
                    |k| format!("withheld ({})", k.as_str()),
                )
            } else {
                full.as_ref().map(|d| d.hex.clone()).unwrap_or_default()
            },
            if r.redacted { String::new() } else { full.and_then(|d| d.reset).unwrap_or_default() },
            r.touched.to_string(),
            r.writable.to_string(),
            r.changed.to_string(),
        ];
        out.push_str(&fields.iter().map(|f| quote(f)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::{DumpLayout, FreeSpaceView, fill_names};
    use crate::names::NameTable;

    fn property(id: &str, name: Option<&str>, hex: &str, touched: bool) -> PropertyView {
        PropertyView {
            id: id.to_string(),
            subsystem: id[..6].to_string(),
            name: name.map(str::to_string),
            fw_name: None,
            offset: "0x00000000".to_string(),
            size: hex.split_whitespace().count(),
            max_size: hex.split_whitespace().count(),
            attr: "0x00".to_string(),
            attr_names: Vec::new(),
            hex: hex.to_string(),
            reset: None,
            touched,
            writable: true,
            empty: hex.split_whitespace().all(|b| b == "00"),
            redacted: false,
            sensitive: None,
        }
    }

    fn dump(pal: &str) -> DumpFile {
        let free = FreeSpaceView {
            header: 0,
            subsystem_table: 0,
            property_table: 0,
            table_reserve: 0,
            data_size: 0,
            data_used: 0,
            data_free: 0,
            data_slack: 0,
            largest_gap: 0,
            gap_count: 0,
            gaps: Vec::new(),
            trailing: 0,
        };
        let layout = DumpLayout {
            revision: 4,
            image_size: 0,
            data_offset: "0x0".to_string(),
            table_end: "0x0".to_string(),
            num_subsystems: 0,
            num_properties: 0,
            present: 0,
            subsystems: Default::default(),
            free,
        };
        DumpFile {
            schema: compare::DUMP_SCHEMA.to_string(),
            tool: String::new(),
            taken: String::new(),
            camera: DumpCamera {
                model: Some("ILCE-6000".to_string()),
                camera_id: "c1".to_string(),
                ..DumpCamera::default()
            },
            layout,
            properties: vec![
                property("0x010704fd", Some("palNtsc"), pal, true),
                property("0x00020000", None, "03", false),
                property("0x00020001", None, &"ab ".repeat(100), false),
                property("0x00020002", None, "00 00", false),
            ],
            further_images: Vec::new(),
            privacy: String::new(),
        }
    }

    #[test]
    fn rx1rm2_quality_follows_the_primary_field_only_on_the_measured_firmware() {
        let mut d = dump("01");
        d.camera.model = Some("DSC-RX1RM2".into());
        d.camera.build = Some("25135_04.2016040803".into());
        d.properties = vec![
            property("0x01070014", None, "01", false),
            property("0x01070aaa", None, "01", false),
        ];
        fill_names(&mut d, &[]);
        let own = BTreeMap::new();
        for (hex, expected) in [("01", "Fine"), ("00", "Standard"), ("01", "Fine")] {
            for p in &mut d.properties {
                p.hex = hex.into();
            }
            let m = Memory::new(d.clone());
            let primary = detail(&m, &own, "0x01070014").unwrap();
            assert_eq!(primary.row.meaning.as_deref(), Some(expected));
            let origin = primary.origin.unwrap();
            assert!(origin.doubt.is_none());
            assert!(origin.observations.iter().all(|o| o.model == "DSC-RX1RM2"));
            assert!(origin.observations.iter().any(|o| o.source == "Three menu readings"));
            assert_eq!(detail(&m, &own, "0x01070aaa").unwrap().row.meaning, None);
        }
        d.camera.firmware = Some("1.01".into());
        assert_eq!(measured_value(&d, &d.properties[0], &[1]), None);
    }

    #[test]
    fn rx1r_size_depends_on_the_ratio_and_known_firmware() {
        let mut d = dump("01");
        d.camera.model = Some("DSC-RX1R".into());
        d.camera.build = Some("22224_01.2013042301".into());
        d.properties = vec![
            property("0x01070012", None, "01", false),
            property("0x01070015", None, "01", false),
            property("0x01070014", None, "02", false),
            property("0x010706db", None, "03", false),
        ];
        fill_names(&mut d, &[]);
        let show = |d: &DumpFile, i| {
            row(&Memory::new(d.clone()), &BTreeMap::new(), 1, &d.properties[i]).meaning
        };
        assert_eq!(show(&d, 1).as_deref(), Some("M (10 MP)"));
        assert_eq!(show(&d, 2), None);
        assert_eq!(show(&d, 3), None);
        d.properties[0].hex = "02".into();
        assert_eq!(show(&d, 1).as_deref(), Some("M (8.7 MP)"));
        d.properties[0].redacted = true;
        assert_eq!(measured_value(&d, &d.properties[1], &[1]), None);
        d.properties[0].redacted = false;
        d.camera.firmware = Some("1.01".into());
        assert_eq!(show(&d, 1), None);
        d.camera.firmware = Some("1.00".into());
        d.camera.model = Some("DSC-RX1RM2".into());
        assert_eq!(show(&d, 1), None);
    }

    fn query(text: &str) -> MemoryQuery {
        MemoryQuery { text: text.to_string(), limit: 50, ..MemoryQuery::default() }
    }

    #[test]
    fn the_detail_says_which_setting_the_catalogue_places_here_and_on_what_grounds() {
        let m = Memory::new(dump("01"));
        let own = BTreeMap::new();
        let origin = detail(&m, &own, "0x010704fd").unwrap().origin.unwrap();
        assert_eq!(origin.key, "palNtsc");
        assert_eq!(origin.label_key, "setting-pal-ntsc");
        assert_eq!(origin.doubt, None);
        assert!(origin.observations.iter().all(|o| o.method == "community"));
        assert!(detail(&m, &own, "0x00020000").unwrap().origin.is_none());
    }

    #[test]
    fn a_page_filters_by_text_flags_and_group_and_cuts_long_values() {
        let m = Memory::new(dump("01"));
        let own = BTreeMap::new();
        assert_eq!(page(&m, &own, &query("")).total, 4);
        assert_eq!(page(&m, &own, &MemoryQuery { hide_empty: true, ..query("") }).total, 3);
        assert_eq!(page(&m, &own, &query("PALNTSC")).rows[0].meaning.as_deref(), Some("NTSC"));
        assert_eq!(page(&m, &own, &query("0002")).total, 3);
        assert_eq!(page(&m, &own, &MemoryQuery { only_touched: true, ..query("") }).total, 1);
        let group = MemoryQuery { group: Some("0x0002".to_string()), ..query("") };
        assert_eq!(page(&m, &own, &group).total, 3);
        let long = &page(&m, &own, &query("0x00020001")).rows[0];
        assert!(long.truncated);
        assert_eq!(long.value.split(' ').count(), VALUE_BYTES);
        assert_eq!(detail(&m, &own, "0x00020001").unwrap().hex.split_whitespace().count(), 100);
        let second = page(&m, &own, &MemoryQuery { offset: 1, limit: 1, ..query("") });
        assert_eq!((second.total, second.rows[0].id.as_str()), (4, "0x00020000"));
    }

    #[test]
    fn groups_count_their_rows_and_a_second_reading_marks_changes() {
        let first = Memory::new(dump("00"));
        let own: BTreeMap<String, OwnName> = [(
            "0x00020000".to_string(),
            OwnName {
                name: "Mine".to_string(),
                note: String::new(),
                evidence: "camera".to_string(),
                values: BTreeMap::new(),
            },
        )]
        .into_iter()
        .collect();
        let groups = groups(&first, &own, &query(""));
        assert_eq!(
            groups.iter().map(|g| (g.key.as_str(), g.total, g.named)).collect::<Vec<_>>(),
            [("0x0002", 3, 1), ("0x0107", 1, 1)]
        );
        assert_eq!(page(&first, &own, &query("mine")).total, 1);

        let second = Memory::after(dump("01"), &first);
        let changed = MemoryQuery { only_changed: true, ..query("") };
        assert_eq!(page(&second, &own, &changed).rows[0].id, "0x010704fd");
        assert_eq!(info(&second, &own, Path::new("x")).changed, Some(1));
        assert_eq!(detail(&second, &own, "0x010704fd").unwrap().before.as_deref(), Some("00"));
        assert!(csv(&second, &own, &changed).contains("\"0x010704fd\",\"palNtsc\""));
    }

    #[test]
    fn installed_tables_name_what_the_dump_left_unnamed() {
        let mut d = dump("01");
        let table = NameTable {
            plugin: "p".to_string(),
            id: "t".to_string(),
            scope: names::Scope { models: vec!["ILCE-6000".to_string()], ..Default::default() },
            source: String::new(),
            entries: pmca_platform::names::parse_table(
                "#pmca-names/1\n0x00020000\tTEST_ONE\t\tfw-table\t",
            )
            .unwrap(),
        };
        fill_names(&mut d, &[table]);
        assert_eq!(d.properties[1].fw_name.as_ref().unwrap().name, "TEST_ONE");
        let m = Memory::new(d);
        assert_eq!(page(&m, &BTreeMap::new(), &query("test_one")).total, 1);
        assert_eq!(groups(&m, &BTreeMap::new(), &query(""))[0].label.as_deref(), Some("TEST"));
    }

    #[test]
    fn a_value_named_as_network_data_is_withheld_until_asked_for() {
        let mut d = dump("01");
        let table = NameTable {
            plugin: "p".to_string(),
            id: "t".to_string(),
            scope: names::Scope { models: vec!["ILCE-6000".to_string()], ..Default::default() },
            source: String::new(),
            entries: pmca_platform::names::parse_table(
                "#pmca-names/1\n0x00020000\tWIFI_SSID\t\tfw-log\t",
            )
            .unwrap(),
        };
        fill_names(&mut d, &[table]);
        let mut m = Memory::new(d);
        let own = BTreeMap::new();
        let row = |m: &Memory| page(m, &own, &query("0x00020000")).rows[0].clone();
        assert!(row(&m).redacted);
        assert_eq!(row(&m).value, "00");
        assert_eq!(row(&m).sensitive, Some(Kind::NetworkName));
        assert!(!page(&m, &own, &query("0x00020001")).rows[0].redacted);
        assert!(csv(&m, &own, &query("0x00020000")).contains("withheld (networkName)"));

        m.reveal(true);
        assert!(!row(&m).redacted);
        assert_eq!(row(&m).value, "03");
        assert_eq!(row(&m).sensitive, Some(Kind::NetworkName));
        assert!(info(&m, &own, Path::new("x")).revealed);
        m.reveal(false);
        assert!(row(&m).redacted);
    }

    #[test]
    fn text_values_are_withheld_and_a_later_reading_keeps_the_choice() {
        let mut d = dump("01");
        d.properties.push(property("0x01000001", None, "48 6f 6d 65 00 00", false));
        let mut first = Memory::new(d.clone());
        let own = BTreeMap::new();
        let found = page(&first, &own, &query("0x01000001")).rows[0].clone();
        assert!(found.redacted);
        assert_eq!(found.sensitive, Some(Kind::Text));
        assert_eq!(info(&first, &own, Path::new("x")).sensitive, 1);

        first.reveal(true);
        d.properties[4].hex = "57 6f 72 6b 00 00".to_string();
        let second = Memory::after(d, &first);
        assert!(second.revealed());
        let detail = detail(&second, &own, "0x01000001").unwrap();
        assert_eq!(detail.before.as_deref(), Some("48 6f 6d 65 00 00"));
        assert!(detail.row.changed);
    }

    #[test]
    fn a_memory_set_array_is_split_into_its_slots() {
        let mut d = dump("01");
        d.properties.push(property("0x003e000c", None, "02", false));
        let mut array = property("0x02cf0010", None, "0a 00 0b 00 0c 00", false);
        array.attr = "0x80".to_string();
        d.properties.push(array);
        let m = Memory::new(d);
        let own = BTreeMap::new();
        assert_eq!(info(&m, &own, Path::new("x")).memory_set_slots, Some(3));
        let slots = detail(&m, &own, "0x02cf0010").unwrap().memory_sets.unwrap();
        assert_eq!(
            slots.iter().map(|s| (s.index, s.hex.as_str())).collect::<Vec<_>>(),
            [(0, "0a 00"), (1, "0b 00"), (2, "0c 00")]
        );
        assert!(detail(&m, &own, "0x00020000").unwrap().memory_sets.is_none());
    }

    #[test]
    fn a_setting_and_its_memory_sets_point_at_each_other_and_values_carry_own_names() {
        let mut d = dump("01");
        d.properties.push(property("0x003e000c", None, "02", false));
        d.properties.push(property("0x02cf0018", None, "1a", false));
        let mut array = property("0x02cf0019", None, "1f 1a 1a", false);
        array.attr = "0x80".to_string();
        d.properties.push(array);
        let m = Memory::new(d);
        let own: BTreeMap<String, OwnName> = [(
            "0x02cf0018".to_string(),
            OwnName {
                name: String::new(),
                note: String::new(),
                evidence: "camera".to_string(),
                values: [("26".to_string(), "26".to_string())].into_iter().collect(),
            },
        )]
        .into_iter()
        .collect();
        let setting = detail(&m, &own, "0x02cf0018").unwrap();
        assert_eq!(setting.row.own_value.as_deref(), Some("26"));
        assert!(!setting.row.memory_set);
        let partner = setting.partner.unwrap();
        assert_eq!(partner.id, "0x02cf0019");
        assert_eq!(partner.memory_sets.unwrap().len(), 3);
        let sets = detail(&m, &own, "0x02cf0019").unwrap();
        assert!(sets.row.memory_set);
        let back = sets.partner.unwrap();
        assert_eq!(
            (back.id.as_str(), back.hex.as_str(), back.memory_sets),
            ("0x02cf0018", "1a", None)
        );
    }
}
