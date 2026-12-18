//! Comparing dumps, with firmware names aligned across sources.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use pmca_i18n::Localizer;
use pmca_platform::compare::{self as cmp, Class, Dump, Shape};

use crate::analysis::report::timestamp;
use crate::names::{self, FwName, NameTable, NameView};
use crate::sensitive::Kind;
use crate::{Error, Result};

use super::*;

/// Compare the dumps in `paths`.
pub fn compare_paths(
    l: &Localizer,
    paths: &[PathBuf],
    options: &CompareOptions,
) -> Result<CompareReport> {
    if paths.len() < 2 {
        return Err(Error::Operation(l.tr("compare-needs-two")));
    }
    if paths.len() > MAX_SOURCES {
        return Err(Error::Operation(l.tr_arg(
            "compare-too-many",
            "max",
            &MAX_SOURCES.to_string(),
        )));
    }
    let files = paths
        .iter()
        .map(|p| read_dump(l, p, options.privacy).map(|d| (p.clone(), d)))
        .collect::<Result<Vec<_>>>()?;
    Ok(compare_dumps(&files, options))
}

/// Compare dumps that have already been read.
#[must_use]
pub fn compare_dumps(files: &[(PathBuf, DumpFile)], options: &CompareOptions) -> CompareReport {
    compare_with_names(files, options, names::tables())
}

/// [`compare_dumps`] with the name tables given rather than the installed ones.
pub(super) fn compare_with_names(
    files: &[(PathBuf, DumpFile)],
    options: &CompareOptions,
    tables: &[NameTable],
) -> CompareReport {
    let dumps: Vec<Dump> = files.iter().map(|(_, f)| f.to_dump()).collect();
    let fw_names = SourceNames::new(files, tables);

    let distinct_models =
        files.iter().filter_map(|(_, f)| f.camera.model.as_deref()).collect::<BTreeSet<_>>().len();
    let (dumps, alignment, remapped) = if options.align_by_name && distinct_models >= 2 {
        let per_source: Vec<BTreeMap<u32, String>> = dumps
            .iter()
            .enumerate()
            .map(|(i, d)| {
                d.entries
                    .iter()
                    .filter_map(|e| {
                        let fw = fw_names.get_one(i, e.id)?;
                        (!fw.conflict).then_some((e.id, fw.name))
                    })
                    .collect()
            })
            .collect();
        let (dumps, ids) = remap_by_name(dumps, &per_source);
        let remapped: Vec<BTreeSet<u32>> =
            per_source.iter().map(|m| m.keys().copied().collect()).collect();
        (dumps, Some(ids), remapped)
    } else {
        (dumps, None, Vec::new())
    };

    // Taken from the first source's own view, before any alignment remaps
    // ids: the property that counts the slots is named by id, not by name.
    let slots = files.first().and_then(|(_, f)| memory_set_slot_count(f));

    let mut noise = options.noise.clone();
    let mut measured = options.auto_noise && add_measured_noise(files, &dumps, &mut noise);

    let refs: Vec<&Dump> = dumps.iter().collect();
    let comparison = cmp::compare(
        &refs,
        &cmp::Options { similar_distance: options.similar_distance, noise: noise.clone() },
    );
    let mut counts = comparison.counts();
    let first_offsets: BTreeMap<u32, usize> = files
        .first()
        .map(|(_, f)| {
            f.properties
                .iter()
                .filter_map(|p| Some((parse_hex_u32(&p.id)?, parse_hex_u32(&p.offset)? as usize)))
                .collect()
        })
        .unwrap_or_default();
    let first_flags: Vec<_> = files.iter().map(|(_, f)| flags_of(&f.properties)).collect();
    // The name each source gives the id on its own camera; the first source that holds it decides.
    let mut camera_names: BTreeMap<u32, Option<String>> = BTreeMap::new();
    for (_, f) in files {
        for p in &f.properties {
            if let Some(id) = parse_hex_u32(&p.id) {
                camera_names.entry(id).or_insert_with(|| p.name.clone());
            }
        }
    }
    let mut rows: Vec<CompareRow> = comparison
        .rows
        .iter()
        .map(|r| {
            let aligned = alignment.as_ref().and_then(|a| a.get(&r.id));
            let (fw_name, fw_name_for) = match aligned {
                Some(ids) => fw_name_for_aligned(&fw_names, ids),
                // A source whose property under this id moved to a named row names nothing here.
                None if !remapped.is_empty() => {
                    let ids: Vec<Option<u32>> =
                        remapped.iter().map(|m| (!m.contains(&r.id)).then_some(r.id)).collect();
                    fw_name_for_aligned(&fw_names, &ids)
                }
                None => fw_names.get(r.id),
            };
            let ids_by_source = aligned.map(|ids| {
                ids.iter().map(|id| id.map(|id| format!("{id:#010x}"))).collect::<Vec<_>>()
            });
            let usb_read = is_usb_read(fw_name.as_ref());
            let source0 = match aligned {
                Some(ids) => ids.first().copied().flatten(),
                None => Some(r.id),
            };
            let mut row = CompareRow {
                memory_set: is_memory_set(r, slots),
                usb_read,
                fw_name,
                fw_name_for,
                offset: source0.and_then(|id| first_offsets.get(&id).copied()),
                ..compare_row(r, 1)
            };
            if let Some(name) = source0.and_then(|id| camera_names.get(&id)) {
                row.name.clone_from(name);
            }
            if let Some(first) = ids_by_source.iter().flatten().flatten().next() {
                row.id = first.clone();
            }
            row.ids_by_source = ids_by_source;
            let ids = aligned.cloned().unwrap_or_else(|| vec![Some(r.id); files.len()]);
            mark_sensitive(&mut row, &first_flags, &ids);
            row
        })
        .collect();
    let mut noise_ids: Vec<String> = noise.iter().map(|id| format!("{id:#010x}")).collect();

    // Image n of every source side by side; a source without one counts as
    // having none of its properties. Supplied noise ids name first-image ids.
    let mut further: Vec<_> = files.iter().map(|(_, f)| f.further_dumps().into_iter()).collect();
    let deepest = files.iter().map(|(_, f)| f.further_images.len()).max().unwrap_or(0);
    for image in 2..deepest + 2 {
        let dumps: Vec<Dump> =
            further.iter_mut().map(|d| d.next().unwrap_or_else(empty_dump)).collect();
        let mut noise = BTreeSet::new();
        if options.auto_noise {
            measured |= add_measured_noise(files, &dumps, &mut noise);
        }
        let refs: Vec<&Dump> = dumps.iter().collect();
        let comparison = cmp::compare(
            &refs,
            &cmp::Options { similar_distance: options.similar_distance, noise: noise.clone() },
        );
        for (class, n) in comparison.counts() {
            *counts.entry(class).or_default() += n;
        }
        let flags: Vec<_> = files
            .iter()
            .map(|(_, f)| {
                f.further_images.get(image - 2).map(|i| flags_of(&i.properties)).unwrap_or_default()
            })
            .collect();
        rows.extend(comparison.rows.iter().map(|r| {
            let mut row = compare_row(r, image);
            mark_sensitive(&mut row, &flags, &vec![Some(r.id); files.len()]);
            row
        }));
        noise_ids.extend(noise.iter().map(|id| format!("{image}:{id:#010x}")));
    }

    let map = compare_map(files, &rows);

    CompareReport {
        schema: COMPARE_SCHEMA.to_string(),
        tool: format!("PMCA-RE RELOADED {}", env!("CARGO_PKG_VERSION")),
        created: timestamp(),
        similar_distance: options.similar_distance,
        noise_ids,
        noise_measured: measured,
        sources: files
            .iter()
            .map(|(path, file)| CompareSource {
                file: path
                    .file_name()
                    .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into()),
                camera: file.camera.clone(),
                properties: file.properties.len(),
            })
            .collect(),
        total: rows.len(),
        included: Class::all().iter().map(|c| c.as_str().to_string()).collect(),
        rows,
        counts: counts.into_iter().map(|(class, n)| (class.as_str().to_string(), n)).collect(),
        privacy: Privacy::including(
            options.privacy == Privacy::Full
                && !files.iter().any(|(_, f)| f.all_properties().any(|p| p.redacted)),
        )
        .describe(),
        map,
    }
}

/// Per property id of one image: why it may be sensitive, and whether it was replaced.
type Flags = BTreeMap<u32, (Option<Kind>, bool)>;

fn flags_of(properties: &[PropertyView]) -> Flags {
    properties
        .iter()
        .filter_map(|p| Some((parse_hex_u32(&p.id)?, (p.sensitive, p.redacted))))
        .collect()
}

/// Mark a row sensitive or replaced when any source's property behind it is.
fn mark_sensitive(row: &mut CompareRow, flags: &[Flags], ids: &[Option<u32>]) {
    for (source, id) in flags.iter().zip(ids) {
        if let Some((kind, redacted)) = id.and_then(|id| source.get(&id)) {
            row.sensitive = row.sensitive.or(*kind);
            row.redacted |= *redacted;
        }
    }
}

/// Bucket the rows of the first image into columns over the first source's data region.
///
/// Rows whose offset falls outside that region are left out of the map.
fn compare_map(files: &[(PathBuf, DumpFile)], rows: &[CompareRow]) -> Option<CompareMap> {
    let (_, first) = files.first()?;
    let data_start = parse_hex_u32(&first.layout.data_offset)? as usize;
    let data_end = first.layout.image_size;
    if data_end <= data_start {
        return None;
    }
    let span = data_end - data_start;
    let column_bytes = span.div_ceil(MAP_COLUMNS).max(1);
    let mut columns: Vec<BTreeMap<String, usize>> =
        vec![BTreeMap::new(); span.div_ceil(column_bytes)];
    for row in rows {
        let Some(offset) = row.offset else { continue };
        if !(data_start..data_end).contains(&offset) {
            continue;
        }
        *columns[(offset - data_start) / column_bytes].entry(row.class.clone()).or_default() += 1;
    }
    Some(CompareMap { data_start, data_end, column_bytes, columns })
}

impl CompareReport {
    /// The same report with only the rows a filter keeps.
    ///
    /// `counts` is left as it was on purpose: a reader has to be able to see
    /// what the file does *not* contain, or an export of the differences alone
    /// reads as though nothing else was ever compared.
    #[must_use]
    pub fn filtered(&self, filter: &Filter) -> Self {
        let mut out = self.clone();
        // The map counts every row, so it cannot describe a narrowed report.
        out.map = None;
        out.included = Class::all()
            .iter()
            .map(|c| c.as_str().to_string())
            .filter(|c| filter.classes.contains(c))
            .collect();
        out.rows.retain(|row| {
            filter.classes.contains(&row.class)
                && (!filter.only_writable || row.writable)
                && (!filter.only_named || row.name.is_some())
                && (!filter.only_fw_named || row.fw_name.is_some())
                && (!filter.only_switches || row.shape != Shape::Plain.as_str())
        });
        out
    }
}

/// The firmware names each source of a comparison knows.
struct SourceNames<'a> {
    views: Vec<NameView<'a>>,
    stored: Vec<BTreeMap<u32, &'a FwName>>,
}

impl<'a> SourceNames<'a> {
    fn new(files: &'a [(PathBuf, DumpFile)], tables: &'a [NameTable]) -> Self {
        let views = files
            .iter()
            .map(|(_, f)| {
                let c = &f.camera;
                let key = names::camera_key_of(
                    c.model.as_deref(),
                    c.firmware.as_deref(),
                    c.build.as_deref(),
                );
                NameView::new(tables, &key)
            })
            .collect();
        let stored = files
            .iter()
            .map(|(_, f)| {
                f.properties
                    .iter()
                    .filter_map(|p| Some((parse_hex_u32(&p.id)?, p.fw_name.as_ref()?)))
                    .collect()
            })
            .collect();
        Self { views, stored }
    }

    /// What the installed tables say for each source, else what its dump says,
    /// and which columns that is, unless it is all of them.
    fn get(&self, id: u32) -> (Option<FwName>, Option<Vec<usize>>) {
        let mut columns = Vec::new();
        let each: Vec<FwName> = self
            .views
            .iter()
            .zip(&self.stored)
            .enumerate()
            .filter_map(|(i, (view, stored))| {
                let fw =
                    names::lookup(view, id).or_else(|| stored.get(&id).map(|fw| (*fw).clone()))?;
                columns.push(i + 1);
                Some(fw)
            })
            .collect();
        let partial = !columns.is_empty() && columns.len() < self.views.len();
        (names::merge(each), partial.then_some(columns))
    }

    /// What one source alone says about `id`, without merging with the others.
    fn get_one(&self, source: usize, id: u32) -> Option<FwName> {
        names::lookup(&self.views[source], id)
            .or_else(|| self.stored[source].get(&id).map(|fw| (*fw).clone()))
    }
}

/// [`SourceNames::get`], but for a row that was aligned by name: `ids` gives
/// the original id each source held the property under, `None` where a source
/// did not have it.
fn fw_name_for_aligned(
    fw_names: &SourceNames,
    ids: &[Option<u32>],
) -> (Option<FwName>, Option<Vec<usize>>) {
    let mut columns = Vec::new();
    let each: Vec<FwName> = ids
        .iter()
        .enumerate()
        .filter_map(|(i, id)| {
            let fw = fw_names.get_one(i, (*id)?)?;
            columns.push(i + 1);
            Some(fw)
        })
        .collect();
    let partial = !columns.is_empty() && columns.len() < ids.len();
    (names::merge(each), partial.then_some(columns))
}

/// Base of the synthetic id range used to line up properties by firmware name
/// across different models. Far above any subsystem a real image declares,
/// so a synthetic id cannot collide with one the image itself defines.
const NAME_ALIGN_BASE: u32 = 0xf000_0000;

/// Replace the id of every entry whose firmware name is known on its own
/// source with a synthetic id shared by every source that has the same name,
/// so the ordinary id-keyed comparison lines them up. Entries with no known
/// name keep their own id, so they still align by id as before.
///
/// Returns the remapped dumps, and, for every synthetic id, the original id
/// each source held it under (`None` where that source had none).
fn remap_by_name(
    dumps: Vec<Dump>,
    names: &[BTreeMap<u32, String>],
) -> (Vec<Dump>, BTreeMap<u32, Vec<Option<u32>>>) {
    let mut synthetic: BTreeMap<&str, u32> = BTreeMap::new();
    let mut next = NAME_ALIGN_BASE;
    for map in names {
        for name in map.values() {
            synthetic.entry(name.as_str()).or_insert_with(|| {
                let id = next;
                next += 1;
                id
            });
        }
    }
    let reverse: Vec<BTreeMap<&str, u32>> =
        names.iter().map(|m| m.iter().map(|(&id, name)| (name.as_str(), id)).collect()).collect();
    let ids_by_source: BTreeMap<u32, Vec<Option<u32>>> = synthetic
        .iter()
        .map(|(&name, &sid)| (sid, reverse.iter().map(|r| r.get(name).copied()).collect()))
        .collect();
    let dumps = dumps
        .into_iter()
        .zip(names)
        .map(|(mut dump, map)| {
            for entry in &mut dump.entries {
                if let Some(&id) = map.get(&entry.id).and_then(|name| synthetic.get(name.as_str()))
                {
                    entry.id = id;
                }
            }
            dump.entries.sort_unstable_by_key(|e| e.id);
            dump
        })
        .collect();
    (dumps, ids_by_source)
}
