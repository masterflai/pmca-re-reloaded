//! The user's titles for the memory sets of a settings file.
//!
//! Most cameras cannot name the settings registered under 1, 2 and 3 on the
//! mode dial, so the library does. The titles live in its index: neither the
//! file nor the camera changes.
//!
//! A settings file carries no serial number, so files are matched by model.
//! A file new to the library takes over the titles of the newest titled file
//! of its model, but only for memory sets whose records are all the same;
//! any other title is offered, never applied.

use std::collections::BTreeMap;
use std::path::Path;

use pmca_core::camset::{Camset, Record};
use pmca_i18n::Localizer;
use serde::Serialize;

use crate::{Error, Result};

use super::edit::update_entry;
use super::*;

/// The longest title of a memory set, in characters.
pub const MEMORY_TITLE_MAX: usize = 40;

/// The memory sets offered when the file's own cannot be read: 1, 2 and 3 on the dial.
const UNREAD_SETS: usize = 3;

/// The places on the memory card, `M1` to `M4`. The file does not hold them.
const CARD_PLACES: u8 = 4;

/// Models that keep all memory sets in the camera (Sony Help Guides).
const WITHOUT_CARD_PLACES: [&str; 2] = ["ILCE-7RM6", "DSC-RX10M5"];

/// What a memory set belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "MemoryPlaceGroup"))]
pub enum MemoryGroup {
    /// Still images.
    Still,
    /// Movies.
    Movie,
    /// Slow and quick motion.
    Sq,
    /// Time-lapse movies.
    Timelapse,
    /// Not divided by shooting mode, or not known to be.
    Set,
    /// On the memory card; the file does not hold it.
    Card,
}

/// One place a camera keeps registered settings in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MemoryPlace {
    /// What the title is kept under: the memory set's number in the file, or `M1` to `M4`.
    pub key: String,
    /// What it belongs to.
    pub group: MemoryGroup,
    /// Its number within the group.
    pub number: u8,
    /// The user's title.
    pub title: Option<String>,
    /// Holds what most other memory sets hold, so presumably nothing was registered.
    pub unused: bool,
    /// The title it has in another file of the model, where it has none here.
    pub suggestion: Option<String>,
    /// That file's name.
    pub suggested_from: Option<String>,
}

/// The places of a settings file with their titles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MemoryTitles {
    /// The file's memory sets could be read. Otherwise the places are the
    /// usual ones and nothing is compared.
    pub readable: bool,
    /// Every place, in the order of the file, the card's last.
    pub places: Vec<MemoryPlace>,
    /// The file titles were taken over from when this one came in.
    pub taken_from: Option<String>,
}

/// The places of a file of `model` with `sets` memory sets: key, group, number.
///
/// Three slots each for stills, movies, S&Q and time-lapse, in this order,
/// were measured on an ILCE-1M2 by the camset project (see
/// [`pmca_core::camset`]). An ILCE-7CR agrees: registering Movie 1 and S&Q 3
/// changed sets 4 and 9 only. Files of other models with 12, 9 or 6 sets are
/// taken to use the same order, as their menus offer these modes.
fn layout(model: Option<&str>, sets: Option<usize>) -> Vec<(String, MemoryGroup, u8)> {
    use MemoryGroup::{Card, Movie, Set, Sq, Still, Timelapse};
    let sets = sets.unwrap_or(UNREAD_SETS);
    let families: &[MemoryGroup] = match sets {
        12 => &[Still, Movie, Sq, Timelapse],
        9 => &[Still, Movie, Sq],
        6 => &[Still, Movie],
        _ => &[],
    };
    let number = |n: usize| u8::try_from(n + 1).unwrap_or(u8::MAX);
    let mut places: Vec<_> = (0..sets)
        .map(|i| {
            let (group, n) = families.get(i / 3).map_or((Set, i), |family| (*family, i % 3));
            ((i + 1).to_string(), group, number(n))
        })
        .collect();
    if !model.is_some_and(|m| WITHOUT_CARD_PLACES.contains(&m)) {
        places.extend((1..=CARD_PLACES).map(|n| (format!("M{n}"), Card, n)));
    }
    places
}

fn same_records(a: &[Record], b: &[Record]) -> bool {
    let content = |r: &Record| (r.id, r.elem_size, r.count);
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| content(x) == content(y) && x.data == y.data)
}

/// For each memory set, whether it holds what most of them hold. With no
/// content shared by more sets than any other, none counts as unused.
fn unused(sets: &[Vec<Record>]) -> Vec<bool> {
    let alike: Vec<usize> =
        sets.iter().map(|a| sets.iter().filter(|b| same_records(a, b)).count()).collect();
    let most = alike.iter().copied().max().unwrap_or(0);
    let clear = most > 1 && alike.iter().filter(|n| **n == most).count() == most;
    alike.iter().map(|n| clear && *n == most).collect()
}

fn read(root: &Path, file: &LibraryFile) -> Option<Camset> {
    if file.size > WHOLE_BYTES {
        return None;
    }
    pmca_core::camset::parse(&std::fs::read(absolute(root, file)).ok()?).ok()
}

fn memory_sets(file: &Camset) -> &[Vec<Record>] {
    file.sections.get(1..).unwrap_or_default()
}

/// The newest file of the same model that has titles, other than `file`.
fn newest_titled<'a>(
    files: &'a [LibraryFile],
    file: &LibraryFile,
    titled: impl Fn(&LibraryFile) -> bool,
) -> Option<&'a LibraryFile> {
    let model = file.meta.model.as_ref()?;
    files
        .iter()
        .filter(|f| f.kind == Kind::Camset && f.id != file.id)
        .filter(|f| f.meta.model.as_ref() == Some(model) && titled(f))
        .max_by(|a, b| a.meta.saved.cmp(&b.meta.saved).then_with(|| b.path.cmp(&a.path)))
}

/// Let settings files that are new to the library take over titles. Whether
/// the index changed.
pub(super) fn take_over(root: &Path, files: &[LibraryFile], index: &mut index::Index) -> bool {
    let mut new: Vec<&LibraryFile> = files
        .iter()
        .filter(|f| f.kind == Kind::Camset)
        .filter(|f| index.files.get(&f.path).is_some_and(|e| !e.titles_checked))
        .collect();
    // Oldest first, so that titles pass through several files coming in at once.
    new.sort_by(|a, b| a.meta.saved.cmp(&b.meta.saved).then_with(|| a.path.cmp(&b.path)));
    for file in &new {
        let source = newest_titled(files, file, |f| {
            index.files.get(&f.path).is_some_and(|e| !e.memory_titles.is_empty())
        });
        let taken = source.and_then(|source| {
            let titles = &index.files.get(&source.path)?.memory_titles;
            let titles = unchanged_titles(&read(root, source)?, &read(root, file)?, titles);
            (!titles.is_empty()).then(|| (source.name.clone(), titles))
        });
        let Some(entry) = index.files.get_mut(&file.path) else { continue };
        entry.titles_checked = true;
        if entry.memory_titles.is_empty()
            && let Some((from, titles)) = taken
        {
            entry.memory_titles = titles;
            entry.memory_titles_from = Some(from);
        }
    }
    !new.is_empty()
}

/// The titles of `from` whose memory sets hold the same in `to`. Record
/// numbers move between firmware versions, so only files of one are compared.
fn unchanged_titles(
    from: &Camset,
    to: &Camset,
    titles: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    if from.firmware != to.firmware {
        return BTreeMap::new();
    }
    let same = |key: &str| {
        let Some(i) = key.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) else {
            return false;
        };
        match (memory_sets(from).get(i), memory_sets(to).get(i)) {
            (Some(a), Some(b)) => same_records(a, b),
            _ => false,
        }
    };
    titles.iter().filter(|(key, _)| same(key)).map(|(k, t)| (k.clone(), t.clone())).collect()
}

fn described(root: &Path, listing: &Listing, file: &LibraryFile) -> MemoryTitles {
    let content = read(root, file);
    let sets = content.as_ref().map(memory_sets);
    let unused = sets.map(unused).unwrap_or_default();
    let places: Vec<MemoryPlace> = layout(file.meta.model.as_deref(), sets.map(<[_]>::len))
        .into_iter()
        .enumerate()
        .map(|(i, (key, group, number))| {
            let title = file.memory_titles.get(&key).cloned();
            // Each place from the newest file that has a title there, so none
            // is lost when a file in between was left without it.
            let source =
                newest_titled(&listing.files, file, |f| f.memory_titles.contains_key(&key))
                    .filter(|_| title.is_none());
            MemoryPlace {
                unused: group != MemoryGroup::Card && unused.get(i).copied().unwrap_or(false),
                suggestion: source.and_then(|s| s.memory_titles.get(&key).cloned()),
                suggested_from: source.map(|s| s.name.clone()),
                key,
                group,
                number,
                title,
            }
        })
        .collect();
    MemoryTitles {
        readable: content.is_some(),
        taken_from: file.memory_titles_from.clone(),
        places,
    }
}

fn camset_named(l: &Localizer, listing: &Listing, query: &str) -> Result<LibraryFile> {
    let file = find(listing, query).map_err(|e| lookup_error(l, query, e))?;
    if file.kind != Kind::Camset {
        return Err(Error::Operation(l.tr_arg("camset-not-camset", "name", &file.name)));
    }
    Ok(file.clone())
}

/// The memory sets of the settings file `query` names, with their titles.
pub fn memory_titles(l: &Localizer, query: &str) -> Result<MemoryTitles> {
    let root = root(l)?;
    let listing = list_in(&root)?;
    let file = camset_named(l, &listing, query)?;
    Ok(described(&root, &listing, &file))
}

/// Give the settings file `query` names exactly these titles, by place.
/// An empty title removes it.
pub fn set_memory_titles(
    l: &Localizer,
    query: &str,
    titles: &BTreeMap<String, String>,
) -> Result<LibraryFile> {
    let root = root(l)?;
    let listing = list_in(&root)?;
    let file = camset_named(l, &listing, query)?;
    let places = described(&root, &listing, &file).places;
    let titles = checked(l, &places, titles)?;
    update_entry(l, &file.id, |entry| {
        if entry.memory_titles != titles {
            entry.memory_titles_from = None;
        }
        entry.memory_titles = titles;
        entry.titles_checked = true;
        Ok(())
    })
}

fn checked(
    l: &Localizer,
    places: &[MemoryPlace],
    titles: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let mut kept = BTreeMap::new();
    for (key, title) in titles {
        let title = title.trim();
        if title.is_empty() {
            continue;
        }
        let Some(place) = places.iter().find(|p| p.key.eq_ignore_ascii_case(key)) else {
            let known: Vec<&str> = places.iter().map(|p| p.key.as_str()).collect();
            return Err(Error::Operation(l.tr_args(
                "camset-title-no-place",
                &[("place", key.as_str()), ("places", &known.join(", "))],
            )));
        };
        if title.chars().count() > MEMORY_TITLE_MAX || title.chars().any(char::is_control) {
            return Err(Error::Operation(l.tr_arg(
                "camset-title-invalid",
                "max",
                &MEMORY_TITLE_MAX.to_string(),
            )));
        }
        kept.insert(place.key.clone(), title.to_string());
    }
    Ok(kept)
}

/// What a place is called: `Photo 2`, `Memory set 5`, `M3`.
pub fn memory_place_label(l: &Localizer, place: &MemoryPlace) -> String {
    let group = match place.group {
        MemoryGroup::Still => "camset-group-still",
        MemoryGroup::Movie => "camset-group-movie",
        MemoryGroup::Sq => "camset-group-sq",
        MemoryGroup::Timelapse => "camset-group-timelapse",
        MemoryGroup::Set => {
            return l.tr_arg("camset-section-memory", "number", &place.number.to_string());
        }
        MemoryGroup::Card => return place.key.clone(),
    };
    format!("{} {}", l.tr(group), place.number)
}

#[cfg(test)]
mod tests {
    use pmca_core::camset::{sample, sample_with_sets};

    use super::*;

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("pmca-titles-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn put(&self, name: &str, data: &[u8]) {
            std::fs::write(self.0.join(name), data).unwrap();
        }

        fn title(&self, name: &str, titles: &[(&str, &str)]) {
            list_in(&self.0).unwrap();
            let mut loaded = index::load(&self.0);
            loaded.index.files.get_mut(name).unwrap().memory_titles = map(titles);
            index::save(&self.0, &mut loaded.index).unwrap();
        }

        fn file(&self, name: &str) -> LibraryFile {
            let listing = list_in(&self.0).unwrap();
            listing.files.into_iter().find(|f| f.name == name).unwrap()
        }

        fn places(&self, name: &str) -> MemoryTitles {
            let listing = list_in(&self.0).unwrap();
            let file = listing.files.iter().find(|f| f.name == name).unwrap();
            described(&self.0, &listing, file)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn map(titles: &[(&str, &str)]) -> BTreeMap<String, String> {
        titles.iter().map(|(k, t)| ((*k).to_string(), (*t).to_string())).collect()
    }

    fn groups(model: &str, sets: Option<usize>) -> Vec<(String, MemoryGroup, u8)> {
        layout(Some(model), sets).into_iter().filter(|p| p.1 != MemoryGroup::Card).collect()
    }

    #[test]
    fn places_follow_the_number_of_memory_sets() {
        let twelve = groups("ILCE-7CR", Some(12));
        assert_eq!(twelve[3], ("4".into(), MemoryGroup::Movie, 1));
        assert_eq!(twelve[8], ("9".into(), MemoryGroup::Sq, 3));
        assert_eq!(twelve[11], ("12".into(), MemoryGroup::Timelapse, 3));
        assert_eq!(groups("ILCE-7M4", Some(9))[8].1, MemoryGroup::Sq);
        assert_eq!(groups("ILME-FX2", Some(6))[5].1, MemoryGroup::Movie);
        assert_eq!(groups("ILCE-7SM3", Some(3))[2], ("3".into(), MemoryGroup::Set, 3));
        assert_eq!(groups("ILCE-7RM6", Some(40))[39], ("40".into(), MemoryGroup::Set, 40));
        assert_eq!(groups("ILCE-9M2", None).len(), 3);
        assert!(layout(None, None).iter().any(|p| p.0 == "M4"));
        assert!(!layout(Some("ILCE-7RM6"), Some(40)).iter().any(|p| p.1 == MemoryGroup::Card));
    }

    #[test]
    fn a_set_like_most_others_counts_as_unused() {
        let flags = |sets: &[u8]| {
            let data = sample_with_sets("ILCE-7CR", "20261205_101500", sets);
            unused(memory_sets(&pmca_core::camset::parse(&data).unwrap()))
        };
        assert_eq!(flags(&[9, 1, 1, 1]), [false, true, true, true]);
        assert_eq!(flags(&[1, 2, 3]), [false; 3]);
        assert_eq!(flags(&[1, 1, 2, 2]), [false; 4], "no clear majority");
    }

    #[test]
    fn a_new_file_takes_over_titles_of_unchanged_sets_only() {
        let dir = TempDir::new("take");
        dir.put("old.DAT", &sample_with_sets("ILCE-7CR", "20261201_100000", &[5, 6, 1]));
        dir.title("old.DAT", &[("1", "Birds"), ("2", "Sports"), ("M1", "Studio")]);
        dir.put("new.DAT", &sample_with_sets("ILCE-7CR", "20261205_100000", &[5, 7, 1]));
        dir.put("other.DAT", &sample_with_sets("ILCE-7CM2", "20261205_100000", &[5, 6, 1]));

        let new = dir.file("new.DAT");
        assert_eq!(new.memory_titles, map(&[("1", "Birds")]));
        assert!(dir.file("other.DAT").memory_titles.is_empty(), "another model");

        let seen = dir.places("new.DAT");
        assert_eq!(seen.taken_from.as_deref(), Some("old.DAT"));
        let of = |key: &str| seen.places.iter().find(|p| p.key == key).unwrap();
        assert_eq!(of("1").suggestion, None);
        assert_eq!(of("2").suggestion.as_deref(), Some("Sports"));
        assert_eq!(of("M1").suggestion.as_deref(), Some("Studio"));

        // A third file still learns of the titles the second one was left without.
        dir.put("third.DAT", &sample_with_sets("ILCE-7CR", "20261209_100000", &[5, 7, 1]));
        assert_eq!(dir.file("third.DAT").memory_titles, map(&[("1", "Birds")]));
        let seen = dir.places("third.DAT");
        assert_eq!(seen.taken_from.as_deref(), Some("new.DAT"));
        assert_eq!(seen.places[1].suggestion.as_deref(), Some("Sports"));
        assert_eq!(seen.places[1].suggested_from.as_deref(), Some("old.DAT"));
    }

    #[test]
    fn another_firmware_only_suggests() {
        let data = sample_with_sets("ILCE-7CR", "20261201_100000", &[5, 1, 1]);
        let to = pmca_core::camset::parse(&data).unwrap();
        let mut from = to.clone();
        assert_eq!(unchanged_titles(&from, &to, &map(&[("1", "Birds")])).len(), 1);
        from.firmware = [2, 1];
        assert!(unchanged_titles(&from, &to, &map(&[("1", "Birds")])).is_empty());
    }

    #[test]
    fn removed_titles_do_not_come_back_by_themselves() {
        let dir = TempDir::new("removed");
        dir.put("old.DAT", &sample_with_sets("ILCE-7CR", "20261201_100000", &[5, 1, 1]));
        dir.title("old.DAT", &[("1", "Birds")]);
        dir.put("new.DAT", &sample_with_sets("ILCE-7CR", "20261205_100000", &[5, 1, 1]));
        assert_eq!(dir.file("new.DAT").memory_titles.len(), 1);
        dir.title("new.DAT", &[]);
        assert!(dir.file("new.DAT").memory_titles.is_empty());
        assert_eq!(dir.places("new.DAT").places[0].suggestion.as_deref(), Some("Birds"));
    }

    #[test]
    fn a_file_in_the_older_format_gets_titles_without_a_comparison() {
        let dir = TempDir::new("older");
        dir.put("A7R4.DAT", b"SON\0!ILCE-7RM4 and the rest");
        dir.title("A7R4.DAT", &[("2", "Night")]);
        let seen = dir.places("A7R4.DAT");
        assert!(!seen.readable);
        assert_eq!(seen.places.len(), 7);
        assert_eq!(seen.places[1].title.as_deref(), Some("Night"));
        assert!(seen.places.iter().all(|p| !p.unused));
    }

    #[test]
    fn titles_are_checked_against_the_places() {
        let l = Localizer::new("en-US");
        let dir = TempDir::new("checked");
        dir.put("a.DAT", &sample("ILCE-7CR", "20261205_100000"));
        dir.put("b.DAT", &sample_with_sets("ILCE-7CR", "20261205_100000", &[1, 2, 3]));
        let places = dir.places("b.DAT").places;
        let ok = checked(&l, &places, &map(&[("1", " Birds "), ("m2", "Studio"), ("3", " ")]));
        assert_eq!(ok.unwrap(), map(&[("1", "Birds"), ("M2", "Studio")]));
        assert!(checked(&l, &places, &map(&[("4", "x")])).is_err());
        assert!(checked(&l, &places, &map(&[("1", &"x".repeat(MEMORY_TITLE_MAX + 1))])).is_err());
        assert!(checked(&l, &places, &map(&[("1", "a\nb")])).is_err());
    }

    #[test]
    fn only_an_index_with_titles_shuts_out_older_versions() {
        let dir = TempDir::new("schema");
        dir.put("a.DAT", &sample_with_sets("ILCE-7CR", "20261205_100000", &[1, 2, 3]));
        list_in(&dir.0).unwrap();
        let schema = || index::load(&dir.0).index.schema;
        assert_eq!(schema(), 1);
        dir.title("a.DAT", &[("1", "Birds")]);
        assert_eq!(schema(), 2);
        assert!(!index::load(&dir.0).frozen);
        dir.title("a.DAT", &[]);
        assert_eq!(schema(), 1);
    }
}
