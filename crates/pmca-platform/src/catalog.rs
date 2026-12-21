//! The toolkit's own catalogue of settings and where each one is stored.
//!
//! Every setting has a key of its own (`fileFormat`, `palNtsc`) and one or
//! more *locations*: the property id it occupies on a set of cameras, and
//! optionally a firmware range. The same setting can sit at different ids on
//! different models, and occasionally moves between firmware versions of one
//! model, so a location is only taken as settled where it was observed.
//!
//! Every location cites at least one *observation*: our own hardware tests,
//! the function analysis, a settings file of the same camera, or a public
//! report. A location backed only by an `assumed` observation is a candidate
//! on a related body, offered behind a caution until someone tries it.
//!
//! The catalogue ships as three tab-separated files under `data/`, embedded
//! at build time and checked by the tests below.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

pub use crate::names::CameraKey;

const SETTINGS_HEADER: &str = "#pmca-settings/1";
const LOCATIONS_HEADER: &str = "#pmca-locations/1";
const OBSERVATIONS_HEADER: &str = "#pmca-observations/1";
const BUILDS_HEADER: &str = "#pmca-builds/1";
const CONFIRMED_HEADER: &str = "#pmca-confirmed/1";

/// Add observations to places already in the catalogue:
/// `key<TAB>model<TAB>firmware<TAB>record`. The place is the one the catalogue
/// resolves for that model and version; there has to be one, and the record
/// has to be an observation the catalogue holds.
pub fn parse_confirmed(catalog: &mut Catalog, text: &str) -> Result<(), String> {
    for (row, f) in rows(text, CONFIRMED_HEADER)? {
        let err = |what: &str| format!("confirmed row {row}: {what}");
        let [key, model, firmware, record] = f[..] else {
            return Err(err("expected 4 fields"));
        };
        if !catalog.observations.contains_key(record) {
            return Err(err(&format!("unknown observation `{record}`")));
        }
        let camera = CameraKey {
            model: Some(model.to_string()),
            firmware: Some(firmware.to_string()),
            build: None,
            platform: None,
        };
        let at = catalog
            .resolve(key, &camera)
            .filter(|r| r.doubt.is_none())
            .map(|r| std::ptr::from_ref(r.location))
            .ok_or_else(|| err("no settled place for this model and version"))?;
        let location = catalog
            .locations
            .iter_mut()
            .find(|l| std::ptr::eq(*l, at))
            .ok_or_else(|| err("place not found"))?;
        if !location.records.iter().any(|r| r == record) {
            location.records.push(record.to_string());
        }
    }
    Ok(())
}

/// Read the table of build strings: `model<TAB>build<TAB>firmware`.
pub fn parse_builds(catalog: &mut Catalog, text: &str) -> Result<(), String> {
    for (row, f) in rows(text, BUILDS_HEADER)? {
        let [model, build, firmware] = f[..] else {
            return Err(format!("builds row {row}: expected 3 fields"));
        };
        if model.is_empty() || build.is_empty() || Version::parse(firmware).is_none() {
            return Err(format!(
                "builds row {row}: model, build and a firmware version are required"
            ));
        }
        let key = (model.to_ascii_uppercase(), build.to_string());
        if catalog.builds.insert(key, firmware.to_string()).is_some() {
            return Err(format!("builds row {row}: listed twice"));
        }
    }
    Ok(())
}

/// What kind of value a setting holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One byte, `0` off and `1` on.
    Flag,
    /// One of a few named values.
    Choice,
    /// A number.
    Number,
    /// A duration as hours, minutes and seconds.
    Duration,
    /// Text.
    Text,
    /// Raw bytes.
    Bytes,
    /// A row of equal elements.
    Array,
}

impl Kind {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "flag" => Self::Flag,
            "choice" => Self::Choice,
            "number" => Self::Number,
            "duration" => Self::Duration,
            "text" => Self::Text,
            "bytes" => Self::Bytes,
            "array" => Self::Array,
            _ => return None,
        })
    }
}

/// The kinds of sensitive value a setting may hold, by the token used in the
/// data files and in the sensitive-value catalogue of the program.
pub const SENSITIVE_KINDS: &[&str] = &[
    "serial",
    "owner",
    "credentials",
    "networkName",
    "address",
    "account",
    "iptc",
    "pairing",
    "location",
];

/// One setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    /// Its key, also the Fluent id `setting-<key>` of its label.
    pub key: String,
    /// The group it is shown in.
    pub category: String,
    /// What kind of value it holds.
    pub kind: Kind,
    /// The sensitive-value kind, if it may identify a person, a camera or an account.
    pub sensitive: Option<String>,
    /// Own names for stored values, by value (choice settings).
    pub values: BTreeMap<u64, String>,
    /// An English label for settings that have no translated one.
    pub label: Option<String>,
}

/// How an observation was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Method {
    /// Same platform as a body where it was observed; not tried on this model.
    Assumed,
    /// Size and factory value checked on many models.
    Checked,
    /// Determined by analysis; can be checked on the camera.
    Derived,
    /// A public report: an issue, a discussion or another project.
    Community,
    /// A settings file and a backup of the same camera.
    Camset,
    /// The toolkit's function analysis or remote check, run by anyone.
    Analysis,
    /// Our own hardware test.
    Camera,
}

impl Method {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "assumed" => Self::Assumed,
            "checked" => Self::Checked,
            "derived" => Self::Derived,
            "community" => Self::Community,
            "camset" => Self::Camset,
            "analysis" => Self::Analysis,
            "camera" => Self::Camera,
            _ => return None,
        })
    }

    /// The token used in the data files.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assumed => "assumed",
            Self::Checked => "checked",
            Self::Derived => "derived",
            Self::Community => "community",
            Self::Camset => "camset",
            Self::Analysis => "analysis",
            Self::Camera => "camera",
        }
    }
}

/// One observation a location rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// Its id, cited by locations.
    pub record: String,
    /// The model it was made on, `*` for many.
    pub model: String,
    /// The firmware version, where known.
    pub firmware: String,
    /// When, as `YYYY-MM-DD`, where known.
    pub date: String,
    /// How.
    pub method: Method,
    /// Where it is documented: a link or a test.
    pub source: String,
    /// What was seen, in our own words.
    pub text: String,
}

/// Which cameras a location is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Every camera.
    All,
    /// These models.
    Models(Vec<String>),
    /// Every model of these processor families.
    Platforms(Vec<String>),
}

/// A firmware version as numbers, `2.10` as `[2, 10]`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(Vec<u32>);

impl Version {
    /// Parse `2.10`; anything that is not dot-separated numbers is `None`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Option<Vec<u32>> = text.trim().split('.').map(|p| p.parse().ok()).collect();
        parts.filter(|p| !p.is_empty()).map(Self)
    }
}

/// The firmware versions a location holds for; both ends inclusive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirmwareRange {
    /// The first version, if bounded.
    pub min: Option<Version>,
    /// The last version, if bounded.
    pub max: Option<Version>,
}

impl FirmwareRange {
    /// Whether any firmware matches.
    #[must_use]
    pub fn is_any(&self) -> bool {
        self.min.is_none() && self.max.is_none()
    }

    /// Whether `version` lies in the range.
    #[must_use]
    pub fn contains(&self, version: &Version) -> bool {
        self.min.as_ref().is_none_or(|m| version >= m)
            && self.max.as_ref().is_none_or(|m| version <= m)
    }

    fn overlaps(&self, other: &Self) -> bool {
        let below = |max: &Option<Version>, min: &Option<Version>| match (max, min) {
            (Some(a), Some(b)) => a < b,
            _ => false,
        };
        !below(&self.max, &other.min) && !below(&other.max, &self.min)
    }
}

/// Where a setting is stored on a set of cameras.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// The setting.
    pub key: String,
    /// Its first property id.
    pub id: u32,
    /// How many consecutive ids it spans.
    pub count: u32,
    /// The size of each of them.
    pub part_size: usize,
    /// Which cameras.
    pub scope: Scope,
    /// Which firmware versions.
    pub firmware: FirmwareRange,
    /// The factory value, where it is the same on every camera in scope.
    pub factory: Option<Vec<u8>>,
    /// The array property holding the setting's memory sets, if any.
    pub memory_set: Option<u32>,
    /// The observations it rests on.
    pub records: Vec<String>,
}

impl Location {
    /// Whether property `id` is part of this location.
    #[must_use]
    pub fn covers(&self, id: u32) -> bool {
        id >= self.id && id - self.id < self.count
    }

    /// The property ids it spans.
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.count).map(move |i| self.id + i)
    }
}

/// The whole catalogue.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    /// Settings by key.
    pub settings: BTreeMap<String, Setting>,
    /// Every location, in file order.
    pub locations: Vec<Location>,
    /// Observations by record id.
    pub observations: BTreeMap<String, Observation>,
    /// Locations by setting key, as positions in [`Catalog::locations`].
    by_key: HashMap<String, Vec<usize>>,
    /// Locations by every property id they cover.
    by_id: HashMap<u32, Vec<usize>>,
    /// Firmware version by model and the build string a `Backup.bin` carries.
    builds: HashMap<(String, String), String>,
}

/// Why a location that fits a camera is not taken as settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// The location was not tried on this model, only on a related one.
    NotTried,
    /// The camera's firmware is unknown, and the location holds for some versions only.
    FirmwareUnknown,
    /// The camera's firmware lies outside the versions it was observed on.
    FirmwareOutside,
}

/// A location chosen for one camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved<'a> {
    /// The location.
    pub location: &'a Location,
    /// `None` when settled, otherwise why not.
    pub doubt: Option<Doubt>,
}

fn fields(line: &str) -> Vec<&str> {
    line.split('\t').map(str::trim).collect()
}

fn rows<'a>(text: &'a str, header: &str) -> Result<Vec<(usize, Vec<&'a str>)>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().map(|l| l.trim_end_matches('\r'));
    if lines.next().map(str::trim) != Some(header) {
        return Err(format!("the first line must be `{header}`"));
    }
    let mut out = Vec::new();
    for (n, line) in lines.enumerate() {
        let row = n + 2;
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }

        out.push((row, fields(line)));
    }
    Ok(out)
}

fn is_key(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text.chars().all(|c| c.is_ascii_alphanumeric())
}

fn parse_hex_u32(text: &str) -> Option<u32> {
    text.strip_prefix("0x")
        .filter(|h| (1..=8).contains(&h.len()))
        .and_then(|h| u32::from_str_radix(h, 16).ok())
}

fn parse_bytes(text: &str) -> Option<Vec<u8>> {
    (text.len().is_multiple_of(2) && !text.is_empty())
        .then(|| {
            (0..text.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
                .collect::<Option<Vec<u8>>>()
        })
        .flatten()
}

fn parse_scope(text: &str) -> Option<Scope> {
    let list = |rest: &str| -> Option<Vec<String>> {
        let items: Vec<String> =
            rest.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
        (!items.is_empty()).then_some(items)
    };
    if text == "all" {
        Some(Scope::All)
    } else if let Some(rest) = text.strip_prefix("models:") {
        list(rest).map(Scope::Models)
    } else {
        text.strip_prefix("platforms:").and_then(list).map(Scope::Platforms)
    }
}

fn parse_range(text: &str) -> Option<FirmwareRange> {
    if text.is_empty() {
        return Some(FirmwareRange::default());
    }
    let (min, max) = text.split_once("..")?;
    let end = |t: &str| if t.is_empty() { Some(None) } else { Version::parse(t).map(Some) };
    let range = FirmwareRange { min: end(min)?, max: end(max)? };
    match (&range.min, &range.max) {
        (Some(a), Some(b)) if a > b => None,
        (None, None) => None,
        _ => Some(range),
    }
}

/// Parse and cross-check the three files.
pub fn parse(settings: &str, locations: &str, observations: &str) -> Result<Catalog, String> {
    parse_sets(&[(settings, locations, observations)])
}

/// Parse several sets of the three files into one catalogue and cross-check
/// it as a whole: a key, a record or a place may not be claimed twice.
pub fn parse_sets(sets: &[(&str, &str, &str)]) -> Result<Catalog, String> {
    let mut catalog = Catalog::default();
    for (_, _, observations) in sets {
        parse_observations(&mut catalog, observations)?;
    }
    for (settings, _, _) in sets {
        parse_settings(&mut catalog, settings)?;
    }
    for (_, locations, _) in sets {
        parse_locations(&mut catalog, locations)?;
    }
    catalog.index();
    check_overlaps(&catalog)?;
    Ok(catalog)
}

fn parse_observations(catalog: &mut Catalog, text: &str) -> Result<(), String> {
    for (row, f) in rows(text, OBSERVATIONS_HEADER)? {
        let err = |what: &str| format!("observations row {row}: {what}");
        let [record, model, firmware, date, method, source, text] = f[..] else {
            return Err(err("expected 7 fields"));
        };
        if record.is_empty() || model.is_empty() || text.is_empty() {
            return Err(err("record, model and observation are required"));
        }
        if !firmware.is_empty() && Version::parse(firmware).is_none() {
            return Err(err("firmware must look like 2.10"));
        }
        let method = Method::parse(method).ok_or_else(|| err("unknown method"))?;
        let o = Observation {
            record: record.to_string(),
            model: model.to_string(),
            firmware: firmware.to_string(),
            date: date.to_string(),
            method,
            source: source.to_string(),
            text: text.to_string(),
        };
        if catalog.observations.insert(record.to_string(), o).is_some() {
            return Err(err("record listed twice"));
        }
    }
    Ok(())
}

fn parse_settings(catalog: &mut Catalog, text: &str) -> Result<(), String> {
    for (row, f) in rows(text, SETTINGS_HEADER)? {
        let err = |what: &str| format!("settings row {row}: {what}");
        let (key, category, kind, sensitive, values, label) = match f[..] {
            [k, c, kind, s, v] => (k, c, kind, s, v, ""),
            [k, c, kind, s, v, l] => (k, c, kind, s, v, l),
            _ => return Err(err("expected 5 or 6 fields")),
        };
        if !is_key(key) || !is_key(category) {
            return Err(err("key and category must be camelCase words"));
        }
        let kind = Kind::parse(kind).ok_or_else(|| err("unknown kind"))?;
        let sensitive = match sensitive {
            "none" => None,
            s if SENSITIVE_KINDS.contains(&s) => Some(s.to_string()),
            _ => return Err(err("unknown sensitive kind")),
        };
        let mut named = BTreeMap::new();
        for pair in values.split_whitespace() {
            let (v, name) = pair.split_once('=').ok_or_else(|| err("values read value=name"))?;
            let v: u64 = v.parse().map_err(|_| err("a stored value must be decimal"))?;
            if !is_key(name) || named.insert(v, name.to_string()).is_some() {
                return Err(err("invalid or repeated value"));
            }
        }
        if (kind == Kind::Choice) == named.is_empty() {
            return Err(err("choice settings, and only they, name their values"));
        }
        if label.chars().count() > 80 || label.chars().any(char::is_control) {
            return Err(err("the label is too long or holds control characters"));
        }
        let s = Setting {
            key: key.to_string(),
            category: category.to_string(),
            kind,
            sensitive,
            values: named,
            label: (!label.is_empty()).then(|| label.to_string()),
        };
        if catalog.settings.insert(key.to_string(), s).is_some() {
            return Err(err("key listed twice"));
        }
    }
    Ok(())
}

fn parse_locations(catalog: &mut Catalog, text: &str) -> Result<(), String> {
    for (row, f) in rows(text, LOCATIONS_HEADER)? {
        let err = |what: &str| format!("locations row {row}: {what}");
        let [key, id, count, part_size, scope, firmware, factory, memory_set, records] = f[..]
        else {
            return Err(err("expected 9 fields"));
        };
        if !catalog.settings.contains_key(key) {
            return Err(err("unknown setting"));
        }
        let id = parse_hex_u32(id).ok_or_else(|| err("the id must be hex like 0x003e0005"))?;
        let count: u32 =
            count.parse().ok().filter(|c| (1..=4096).contains(c)).ok_or_else(|| err("count"))?;
        let part_size: usize = part_size
            .parse()
            .ok()
            .filter(|s| (1..=65535).contains(s))
            .ok_or_else(|| err("part_size"))?;
        let scope = parse_scope(scope).ok_or_else(|| err("scope"))?;
        let firmware = parse_range(firmware).ok_or_else(|| err("firmware range"))?;
        let factory = match factory {
            "" => None,
            hex => Some(parse_bytes(hex).ok_or_else(|| err("factory must be hex bytes"))?),
        };
        if factory.as_ref().is_some_and(|f| f.len() != count as usize * part_size) {
            return Err(err("the factory value has the wrong size"));
        }
        let memory_set = match memory_set {
            "" => None,
            hex => Some(parse_hex_u32(hex).ok_or_else(|| err("memory_set must be an id"))?),
        };
        let records: Vec<String> =
            records.split(',').map(str::trim).filter(|r| !r.is_empty()).map(String::from).collect();
        if records.is_empty() {
            return Err(err("every location needs an observation"));
        }
        if let Some(r) = records.iter().find(|r| !catalog.observations.contains_key(*r)) {
            return Err(err(&format!("unknown observation `{r}`")));
        }
        catalog.locations.push(Location {
            key: key.to_string(),
            id,
            count,
            part_size,
            scope,
            firmware,
            factory,
            memory_set,
            records,
        });
    }
    Ok(())
}

fn scopes_meet(a: &Scope, b: &Scope) -> bool {
    match (a, b) {
        (Scope::All, _) | (_, Scope::All) => true,
        (Scope::Models(x), Scope::Models(y)) | (Scope::Platforms(x), Scope::Platforms(y)) => {
            x.iter().any(|m| y.iter().any(|n| m.eq_ignore_ascii_case(n)))
        }
        // A model list and a platform list may well meet; err on the safe side.
        _ => true,
    }
}

/// Two locations must not claim the same id for the same camera, and one
/// setting must not have two places for the same camera. Only locations that
/// share a key or an id can clash, so only those are compared.
fn check_overlaps(catalog: &Catalog) -> Result<(), String> {
    let all = &catalog.locations;
    let clash = |i: usize, j: usize| -> Result<(), String> {
        let (a, b) = (&all[i], &all[j]);
        if scopes_meet(&a.scope, &b.scope) && a.firmware.overlaps(&b.firmware) {
            return Err(format!(
                "`{}` at {:#010x} and `{}` at {:#010x} claim the same camera",
                a.key, a.id, b.key, b.id
            ));
        }
        Ok(())
    };
    for group in catalog.by_key.values().chain(catalog.by_id.values()) {
        for (n, &i) in group.iter().enumerate() {
            for &j in &group[n + 1..] {
                clash(i, j)?;
            }
        }
    }
    Ok(())
}

/// The catalogue the program ships: the curated entries and those determined
/// by analysis.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        parse_sets(&[
            (
                include_str!("../data/settings.tsv"),
                include_str!("../data/locations.tsv"),
                include_str!("../data/observations.tsv"),
            ),
            (
                include_str!("../data/derived/settings.tsv"),
                include_str!("../data/derived/locations.tsv"),
                include_str!("../data/derived/observations.tsv"),
            ),
            (
                include_str!("../data/derived/legacy-settings.tsv"),
                include_str!("../data/derived/legacy-locations.tsv"),
                include_str!("../data/derived/legacy-observations.tsv"),
            ),
        ])
        .and_then(|mut c| {
            parse_builds(&mut c, include_str!("../data/derived/builds.tsv"))?;
            parse_confirmed(&mut c, include_str!("../data/confirmed.tsv"))?;
            Ok(c)
        })
        .expect("the shipped catalogue is checked by the tests")
    })
}
/// `recLimit4k` as `rec-limit4k`, `palNtscSelectorXR` as `pal-ntsc-selector-xr`.
fn kebab(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 4);
    let mut previous: Option<char> = None;
    for c in key.chars() {
        if c.is_ascii_uppercase() {
            if previous.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit()) {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
        previous = Some(c);
    }
    out
}

/// The Fluent id of a setting's label.
#[must_use]
pub fn label_key(key: &str) -> String {
    format!("setting-{}", kebab(key))
}

/// The Fluent id of a stored value's label, by the value's own name.
#[must_use]
pub fn value_key(key: &str, value: &str) -> String {
    format!("setting-{}-value-{}", kebab(key), kebab(value))
}

/// The Fluent id of a category's label.
#[must_use]
pub fn category_key(category: &str) -> String {
    format!("setting-category-{}", kebab(category))
}

impl Catalog {
    /// Build the lookups by key and by id.
    fn index(&mut self) {
        self.by_key.clear();
        self.by_id.clear();
        for (i, l) in self.locations.iter().enumerate() {
            self.by_key.entry(l.key.clone()).or_default().push(i);
            for id in l.ids() {
                self.by_id.entry(id).or_default().push(i);
            }
        }
    }

    /// Every location that covers property `id`, on any camera.
    pub fn covering(&self, id: u32) -> impl Iterator<Item = &Location> + '_ {
        self.by_id.get(&id).into_iter().flatten().map(|&i| &self.locations[i])
    }

    /// The firmware version a `Backup.bin` of `model` with this build string
    /// comes from, where the build is known.
    #[must_use]
    pub fn firmware_of_build(&self, model: &str, build: &str) -> Option<&str> {
        self.builds
            .get(&(model.trim().to_ascii_uppercase(), build.trim().to_string()))
            .map(String::as_str)
    }

    /// A setting by key.
    #[must_use]
    pub fn setting(&self, key: &str) -> Option<&Setting> {
        self.settings.get(key)
    }

    /// The observations a location rests on.
    pub fn observations_of<'a>(
        &'a self,
        location: &'a Location,
    ) -> impl Iterator<Item = &'a Observation> + 'a {
        location.records.iter().filter_map(|r| self.observations.get(r))
    }

    /// How closely a location's scope fits a camera, or `None` if it does not.
    fn rank(location: &Location, camera: &CameraKey) -> Option<u8> {
        let listed = |list: &[String], value: &Option<String>| {
            value.as_deref().is_some_and(|v| list.iter().any(|l| l.eq_ignore_ascii_case(v.trim())))
        };
        let model = |list: &[String], value: &Option<String>| {
            value.as_deref().is_some_and(|v| list.iter().any(|l| crate::models::same_body(l, v)))
        };
        match &location.scope {
            Scope::All => Some(1),
            Scope::Platforms(p) => listed(p, &camera.platform).then_some(2),
            Scope::Models(m) => model(m, &camera.model).then_some(3),
        }
    }

    fn doubt(&self, location: &Location, camera: &CameraKey) -> Option<Doubt> {
        if self.observations_of(location).all(|o| o.method == Method::Assumed) {
            return Some(Doubt::NotTried);
        }
        if location.firmware.is_any() {
            return None;
        }
        match camera.firmware.as_deref().and_then(Version::parse) {
            None => Some(Doubt::FirmwareUnknown),
            Some(v) if location.firmware.contains(&v) => None,
            Some(_) => Some(Doubt::FirmwareOutside),
        }
    }

    /// Where `key` is stored on `camera`: the closest-fitting location, a
    /// settled one ahead of a doubtful one.
    #[must_use]
    pub fn resolve(&self, key: &str, camera: &CameraKey) -> Option<Resolved<'_>> {
        self.by_key
            .get(key)
            .into_iter()
            .flatten()
            .map(|&i| &self.locations[i])
            .filter_map(|l| Some((Self::rank(l, camera)?, l)))
            .map(|(rank, l)| (rank, Resolved { location: l, doubt: self.doubt(l, camera) }))
            .max_by_key(|(rank, r)| (*rank, r.doubt.is_none()))
            .map(|(_, r)| r)
    }

    /// The setting stored at property `id` on `camera`, with its location.
    #[must_use]
    pub fn at(&self, id: u32, camera: &CameraKey) -> Option<Resolved<'_>> {
        let keys: BTreeSet<&str> = self.covering(id).map(|l| l.key.as_str()).collect();
        keys.into_iter().filter_map(|k| self.resolve(k, camera)).find(|r| r.location.covers(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(model: &str, firmware: Option<&str>) -> CameraKey {
        CameraKey {
            model: Some(model.into()),
            firmware: firmware.map(Into::into),
            build: None,
            platform: None,
        }
    }

    const OBS: &str = "#pmca-observations/1\nseen\tX-1\t1.00\t\tcamera\ttest\tSeen.\nguess\t*\t\t\tassumed\t\tRelated body.\n";
    const SET: &str =
        "#pmca-settings/1\nmode\tvideo\tchoice\tnone\t0=pal 1=ntsc\nowner\towner\ttext\towner\t\n";

    #[test]
    fn the_shipped_catalogue_is_consistent() {
        let c = catalog();
        assert!(c.settings.len() >= 19);
        for l in &c.locations {
            assert!(c.settings.contains_key(&l.key));
        }
        for (key, s) in &c.settings {
            assert!(c.locations.iter().any(|l| &l.key == key), "{key} has no location");
            assert_eq!(&s.key, key);
        }
    }

    #[test]
    fn the_catalogue_holds_every_built_in_setting_where_the_toolkit_uses_it() {
        let c = catalog();
        for p in crate::props::PROPERTIES {
            let found = c.locations.iter().filter(|l| l.key == p.name).collect::<Vec<_>>();
            assert!(!found.is_empty(), "{} missing", p.name);
            for l in found {
                assert_eq!(
                    (l.id, l.count, l.part_size),
                    (p.base, p.count, p.part_size),
                    "{}",
                    p.name
                );
            }
        }
        // The RAW+JPEG tweak is for these bodies; the catalogue has a place on
        // each, settled only where it was tried.
        for m in crate::tweak_models::RAW_JPEG {
            let r = c.resolve("fileFormat", &camera(m, None)).unwrap();
            assert_eq!(r.doubt.is_none(), *m == "DSC-HX400", "{m}");
        }
    }
    #[test]
    fn a_shipped_setting_that_moved_between_firmware_versions_follows_the_version() {
        let c = catalog();
        let at = |fw: &str| c.resolve("gridLineDisplay", &camera("ILCE-7M4", Some(fw))).unwrap();
        assert_eq!((at("1.05").location.id, at("1.05").doubt), (0x02cf_02b1, None));
        assert_eq!((at("6.02").location.id, at("6.02").doubt), (0x02cf_0068, None));
        assert_eq!(at("6.02").location.memory_set, Some(0x02cf_0069));
        assert_eq!(at("3.00").doubt, Some(Doubt::FirmwareOutside));
        let s = c.setting("gridLineDisplay").unwrap();
        assert!(s.label.as_deref().is_some_and(|l| l.ends_with("Grid Line Display")));
        assert!(c.observations_of(at("6.02").location).all(|o| o.method == Method::Derived));
    }

    #[test]
    fn an_older_body_takes_a_place_from_its_processor_family_but_not_from_another() {
        let c = catalog();
        let at = |m: &str| c.resolve("whiteBalanceBionzX", &camera(m, None));
        let checked = at("SLT-A99").unwrap();
        assert_eq!((checked.location.id, checked.doubt), (0x0107_0019, None));
        let family = at("SLT-A58").unwrap();
        assert_eq!((family.location.id, family.doubt), (0x0107_0019, Some(Doubt::NotTried)));
        let bionz_x = c.resolve("autoReviewBionzX", &camera("ILCA-68", None)).unwrap();
        assert_eq!((bionz_x.location.id, bionz_x.doubt), (0x0107_0007, Some(Doubt::NotTried)));
        let beyond_its_table =
            c.resolve("evenOutVariableNeutralDensityFilterBionzX", &camera("ILCA-68", None));
        assert!(beyond_its_table.is_none());
        assert!(at("SLT-A33").is_none());
    }

    #[test]
    fn a_place_confirmed_on_the_camera_cites_that_test() {
        let c = catalog();
        let r = c.resolve("whiteBalance", &camera("ILCE-7CR", Some("2.01"))).unwrap();
        let methods: Vec<Method> = c.observations_of(r.location).map(|o| o.method).collect();
        assert!(methods.contains(&Method::Derived) && methods.contains(&Method::Camera));
        let other = c.resolve("whiteBalance", &camera("ILCE-7M4", Some("6.02"))).unwrap();
        assert!(c.observations_of(other.location).all(|o| o.method == Method::Derived));
    }

    #[test]
    fn a_build_string_tells_the_firmware_version() {
        let c = catalog();
        assert_eq!(c.firmware_of_build("ILCE-7CR", "32013_05.2025101101"), Some("2.01"));
        assert_eq!(c.firmware_of_build("ilce-6000", "34135_14.2019012401"), Some("3.21"));
        assert_eq!(c.firmware_of_build("ILCE-7CR", "34135_14.2019012401"), None);
    }

    #[test]
    fn keys_turn_into_fluent_ids() {
        assert_eq!(label_key("recLimit4k"), "setting-rec-limit4k");
        assert_eq!(label_key("palNtscSelectorXR"), "setting-pal-ntsc-selector-xr");
        assert_eq!(label_key("photographer1Alt"), "setting-photographer1-alt");
        assert_eq!(value_key("fileFormat", "rawJpeg"), "setting-file-format-value-raw-jpeg");
        assert_eq!(category_key("still"), "setting-category-still");
    }

    #[test]
    fn a_setting_that_moved_between_firmware_versions_resolves_per_version() {
        let loc = "#pmca-locations/1\nmode\t0x02cf02b1\t1\t1\tmodels:X-1\t..1.05\t\t\tseen\nmode\t0x02cf0068\t1\t1\tmodels:X-1\t6.00..\t\t\tseen\n";
        let c = parse(SET, loc, OBS).unwrap();
        let at = |fw: Option<&str>| {
            c.resolve("mode", &camera("X-1", fw)).map(|r| (r.location.id, r.doubt))
        };
        assert_eq!(at(Some("1.05")), Some((0x02cf_02b1, None)));
        assert_eq!(at(Some("6.02")), Some((0x02cf_0068, None)));
        assert_eq!(at(Some("3.00")).unwrap().1, Some(Doubt::FirmwareOutside));
        assert_eq!(at(None).unwrap().1, Some(Doubt::FirmwareUnknown));
        assert!(c.resolve("mode", &camera("Y-2", Some("1.00"))).is_none());
        assert_eq!(c.at(0x02cf_0068, &camera("X-1", Some("6.02"))).unwrap().location.key, "mode");
        assert!(c.at(0x02cf_0068, &camera("X-1", Some("1.00"))).is_none());
    }

    #[test]
    fn a_model_list_wins_over_all_and_an_assumed_location_is_doubted() {
        let loc = "#pmca-locations/1\nmode\t0x00000010\t1\t1\tall\t\t\t\tseen\nowner\t0x00000020\t1\t4\tmodels:X-2\t\t\t\tguess\n";
        let c = parse(SET, loc, OBS).unwrap();
        assert_eq!(c.resolve("mode", &camera("Z-9", None)).unwrap().doubt, None);
        assert_eq!(c.resolve("owner", &camera("X-2", None)).unwrap().doubt, Some(Doubt::NotTried));
        assert!(c.resolve("owner", &camera("X-1", None)).is_none());
    }

    #[test]
    fn malformed_or_overlapping_rows_are_refused() {
        for (loc, expected) in [
            ("mode\t0x10\t1\t1\tall\t\t\t\tnobody", "unknown observation"),
            ("mode\t0x10\t1\t1\tall\t\t\t\t", "every location needs"),
            ("other\t0x10\t1\t1\tall\t\t\t\tseen", "unknown setting"),
            ("mode\t0x10\t1\t1\tsome\t\t\t\tseen", "scope"),
            ("mode\t0x10\t1\t1\tall\t2.0..1.0\t\t\tseen", "firmware range"),
            ("mode\t0x10\t1\t1\tall\t\t0000\t\tseen", "wrong size"),
            (
                "mode\t0x10\t1\t1\tall\t\t\t\tseen\nowner\t0x10\t1\t1\tmodels:X-1\t\t\t\tseen",
                "claim",
            ),
            (
                "mode\t0x10\t1\t1\tall\t\t\t\tseen\nmode\t0x11\t1\t1\tmodels:X-1\t\t\t\tseen",
                "claim",
            ),
        ] {
            let err = parse(SET, &format!("#pmca-locations/1\n{loc}"), OBS).unwrap_err();
            assert!(err.contains(expected), "{loc:?}: {err}");
        }

        let wrong_kind = "#pmca-settings/1\nmode\tvideo\tflag\tnone\t0=off\n";
        assert!(parse(wrong_kind, "#pmca-locations/1\n", OBS).unwrap_err().contains("choice"));
    }
}
