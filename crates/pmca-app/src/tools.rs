//! The file utilities: everything the toolkit can do without a camera.
//!
//! Converting between APK and SPK containers, dumping a `Backup.bin` or a
//! downloaded `usagelog.bin`, locating the payload inside a firmware `.dat` and
//! checksumming an XPD file are all
//! pure file operations. They lived in `pmca-console`'s `main` for as long as
//! the console was the only front-end that offered them, which made them
//! unavailable to the window and made "the CLI can do things the GUI cannot" a
//! statement about where the code happened to sit rather than about the tool.
//!
//! They are gathered here for the same reason the two shells are: one
//! implementation, one wording, one set of failure messages, whichever
//! front-end the user reaches for.
//!
//! Every operation reads a file and produces text; the two converting ones also
//! write a file. Nothing here touches USB, so nothing here can damage a camera.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use pmca_core::{backup, camset, firmware, photo, spk, usagelog, xpd};
use pmca_i18n::Localizer;

use crate::dto::{PhotoSummary, UsageLogView};
use crate::service::hexdump;
use crate::{Error, Result};

/// One file operation, with the paths it works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolRequest {
    /// Wrap an `.apk` in the SPK container the cameras expect.
    ApkToSpk {
        /// The `.apk` to read.
        input: PathBuf,
        /// The `.spk` to write.
        output: PathBuf,
    },
    /// Unwrap an `.spk` back into a plain `.apk`.
    SpkToApk {
        /// The `.spk` to read.
        input: PathBuf,
        /// The `.apk` to write.
        output: PathBuf,
    },
    /// Dump the properties stored in a `Backup.bin` image.
    PrintBackup {
        /// The backup image to read.
        input: PathBuf,
    },
    /// Dump the entries stored in a downloaded `usagelog.bin`.
    PrintUsageLog {
        /// The usage log to read.
        input: PathBuf,
    },
    /// Dump a Save/Load Settings file, or what changed against a second one.
    PrintCamset {
        /// The settings file to read.
        input: PathBuf,
        /// A later file of the same camera; only differing records are shown.
        against: Option<PathBuf>,
        /// A `Backup.bin` of the same camera; each record is located in it.
        backup: Option<PathBuf>,
    },
    /// Report where the `FDAT` payload sits inside a firmware `.dat`.
    GuessFirmware {
        /// The firmware container to read.
        input: PathBuf,
    },
    /// Compute the CIC (HMAC-SHA256) checksum of a file.
    XpdChecksum {
        /// The file to read.
        input: PathBuf,
    },
    /// Describe the memory sections of a WBI1 warm-boot image.
    PrintWbi {
        /// The image to read.
        input: PathBuf,
    },
    /// Write every section of a WBI1 image into a new folder.
    UnpackWbi {
        /// The image to read.
        input: PathBuf,
        /// The folder to create; it must not exist yet.
        output: PathBuf,
    },
    /// Show which memory sections differ between two WBI1 images.
    CompareWbi {
        /// The earlier image.
        input: PathBuf,
        /// The later image.
        against: PathBuf,
    },
}

impl ToolRequest {
    /// The file this operation writes, if it writes one.
    ///
    /// A front-end uses this to decide whether to ask for a destination at all,
    /// rather than keeping its own list of which operations produce a file.
    #[must_use]
    pub fn output(&self) -> Option<&Path> {
        match self {
            Self::ApkToSpk { output, .. }
            | Self::SpkToApk { output, .. }
            | Self::UnpackWbi { output, .. } => Some(output),
            _ => None,
        }
    }
}

/// What an operation produced.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolOutcome {
    /// One line describing what happened, already translated.
    pub message: String,
    /// Fixed-width output — a property dump — if the operation produced one.
    pub report: Option<String>,
}

/// Carry out one file operation.
///
/// Parse failures from [`pmca_core`] are wrapped with a sentence naming the
/// kind of file that was expected: on its own, "unexpected end of input" does
/// not tell a user which of the two files they picked was the wrong one.
pub fn run(l: &Localizer, request: &ToolRequest) -> Result<ToolOutcome> {
    match request {
        ToolRequest::ApkToSpk { input, output } => {
            let apk = std::fs::read(input)?;
            let packed = spk::dump(&apk).map_err(|e| tool_error(l, "tools-apk-invalid", &e))?;
            std::fs::write(output, packed)?;
            Ok(written(l, output))
        }
        ToolRequest::SpkToApk { input, output } => {
            let data = std::fs::read(input)?;
            let apk = spk::parse(&data).map_err(|e| tool_error(l, "tools-spk-invalid", &e))?;
            std::fs::write(output, apk)?;
            Ok(written(l, output))
        }
        ToolRequest::PrintBackup { input } => {
            let data = std::fs::read(input)?;
            Ok(ToolOutcome { message: l.tr("msg-done"), report: Some(backup_report(l, &data)?) })
        }
        ToolRequest::PrintUsageLog { input } => {
            let data = std::fs::read(input)?;
            let log =
                usagelog::parse(&data).map_err(|e| invalid(l, "tools-usagelog-invalid", &e))?;
            Ok(ToolOutcome { message: l.tr("msg-done"), report: Some(usage_log_report(l, &log)) })
        }
        ToolRequest::PrintCamset { input, against, backup } => {
            let read = |path: &Path| -> Result<camset::Camset> {
                let data = std::fs::read(path)?;
                if camset::is_older_format(&data) {
                    return Err(Error::Operation(l.tr("tools-camset-older")));
                }
                camset::parse(&data).map_err(|e| invalid(l, "tools-camset-invalid", &e))
            };
            let first = read(input)?;
            let report = if let Some(backup) = backup {
                let data = std::fs::read(backup)?;
                camset_bridge_report(l, &first, &data)?
            } else {
                let second = against.as_deref().map(read).transpose()?;
                camset_report(l, &first, second.as_ref())
            };
            Ok(ToolOutcome { message: l.tr("msg-done"), report: Some(report) })
        }
        ToolRequest::GuessFirmware { input } => {
            let data = std::fs::read(input)?;
            let located =
                firmware::read_dat(&data).map_err(|e| invalid(l, "firmware-invalid", &e))?;
            Ok(ToolOutcome {
                message: l.tr_args(
                    "tools-fdat-found",
                    &[
                        ("offset", &format!("0x{:x}", located.offset)),
                        ("size", &format!("0x{:x}", located.size)),
                    ],
                ),
                report: None,
            })
        }
        ToolRequest::XpdChecksum { input } => {
            let data = std::fs::read(input)?;
            let checksum =
                xpd::calculate_checksum(&data).map_err(|e| tool_error(l, "tools-checksum", &e))?;
            Ok(ToolOutcome {
                message: format!("{}: {}", l.tr("tools-checksum"), checksum),
                report: None,
            })
        }
        ToolRequest::PrintWbi { input } => {
            let report = crate::wbi::inspect(l, input)?;
            Ok(ToolOutcome {
                message: l.tr("msg-done"),
                report: Some(crate::wbi::render_report(l, &report)),
            })
        }
        ToolRequest::UnpackWbi { input, output } => {
            let count = crate::wbi::unpack(l, input, output)?;
            Ok(ToolOutcome {
                message: l.tr_args(
                    "wbi-unpacked",
                    &[("count", &count.to_string()), ("dir", &output.display().to_string())],
                ),
                report: None,
            })
        }
        ToolRequest::CompareWbi { input, against } => {
            let diff = crate::wbi::diff(l, input, against)?;
            Ok(ToolOutcome {
                message: l.tr("msg-done"),
                report: Some(crate::wbi::render_diff(l, &diff)),
            })
        }
    }
}

/// Read the shutter count and capture details from a photo.
///
/// The camera is not involved: everything comes from the file, which is only
/// read. A Sony image without a usable count is still a success; the reason is
/// carried in [`PhotoSummary::count_unavailable`].
pub fn photo_summary(l: &Localizer, path: &Path) -> Result<PhotoSummary> {
    let data = std::fs::read(path)?;
    let info = photo::read(&data).map_err(|e| invalid(l, "shutter-invalid", &e))?;
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok(PhotoSummary::new(name, info))
}

/// Parse a usage log for display, straight from the bytes the camera sent.
pub fn usage_log_view(l: &Localizer, data: &[u8]) -> Result<UsageLogView> {
    let log = usagelog::parse(data).map_err(|e| invalid(l, "tools-usagelog-invalid", &e))?;
    let mut view = UsageLogView::from(&log);
    view.bytes = data.len() as u32;
    Ok(view)
}

/// Render a parsed usage log as text.
///
/// Three blocks: the header fields the layout justifies naming, a tally of how
/// often each event number occurs, and then every entry in order.
///
/// The tally comes first because it is the part a reader can act on without
/// knowing what any single number means — an event that occurs eleven thousand
/// times and one that occurs twice are obviously different kinds of thing, and
/// that is visible before any entry is read. Nothing here translates an event
/// number into words; see [`pmca_core::usagelog`] for why.
fn usage_log_report(l: &Localizer, log: &usagelog::UsageLog) -> String {
    let mut out = String::new();
    let mut field = |key: &str, value: u32| {
        let _ = writeln!(out, "{}: {value} (0x{value:x})", l.tr(key));
    };
    field("usagelog-size", log.log_size());
    field("usagelog-cursor", log.cursor());
    field("usagelog-spare", log.spare_size());
    let _ = writeln!(out, "{}: {}", l.tr("usagelog-count"), log.entries.len());

    // BTreeMap rather than a hash: the same log has to produce the same report
    // twice, and ordering by event number keeps neighbouring numbers together,
    // which is how related events turn out to be numbered.
    let mut tally: BTreeMap<u16, usize> = BTreeMap::new();
    for entry in &log.entries {
        *tally.entry(entry.event).or_default() += 1;
    }
    let _ = writeln!(out, "\n{}:", l.tr("usagelog-events"));
    for (event, count) in &tally {
        let _ = writeln!(out, "  0x{event:04x}: {count}");
    }

    let _ = writeln!(out, "\n{}:", l.tr("usagelog-entries"));
    for entry in &log.entries {
        let time = entry.time().map_or_else(String::new, |t| format!("  {t}"));
        let _ = writeln!(
            out,
            "  0x{:08x}  id=0x{:04x}  src=0x{:04x}  0x{:08x}{time}",
            entry.offset, entry.event, entry.source, entry.value
        );
    }
    out
}

/// Render a settings file as text: its header, then every record, or with a
/// second file only the records that differ.
///
/// One record per line with its value as hex, so that a script can set the
/// lines against a `compare-backups` export of the same moment.
fn camset_report(l: &Localizer, file: &camset::Camset, against: Option<&camset::Camset>) -> String {
    let mut out = String::new();
    for (n, file) in std::iter::once(file).chain(against).enumerate() {
        if against.is_some() {
            let _ = writeln!(out, "#{}", n + 1);
        }
        write_camset_header(l, &mut out, file);
    }

    let Some(later) = against else {
        for (section, records) in file.sections.iter().enumerate() {
            for r in records {
                let _ = writeln!(
                    out,
                    "s{section:<2} id=0x{:04x} {}x{} @0x{:05x}: {}",
                    r.id,
                    r.elem_size,
                    r.count,
                    r.offset,
                    camset_value(Some(r))
                );
            }
        }
        return out;
    };

    let changes = camset::changes(file, later);
    if changes.is_empty() {
        let _ = writeln!(out, "{}", l.tr("camset-no-changes"));
        return out;
    }
    let _ = writeln!(out, "{}: {}", l.tr("camset-changes"), changes.len());
    for c in &changes {
        let shape = c
            .after
            .or(c.before)
            .map_or_else(String::new, |r| format!(" {}x{}", r.elem_size, r.count));
        let _ = writeln!(
            out,
            "s{:<2} id=0x{:04x}{shape}: {} -> {}",
            c.section,
            c.id,
            camset_value(c.before),
            camset_value(c.after)
        );
    }
    out
}

/// Model, save time, firmware, video system and section sizes of one file.
fn write_camset_header(l: &Localizer, out: &mut String, file: &camset::Camset) {
    let video = match file.video_system {
        0 => "NTSC".to_string(),
        1 => "PAL".to_string(),
        other => other.to_string(),
    };
    let counts: Vec<String> = file.sections.iter().map(|s| s.len().to_string()).collect();
    let _ = writeln!(out, "{}: {}", l.tr("info-model"), file.model);
    let _ = writeln!(out, "{}: {}", l.tr("camset-saved"), file.saved);
    let _ =
        writeln!(out, "{}: {}.{:02}", l.tr("info-firmware"), file.firmware[0], file.firmware[1]);
    let _ = writeln!(out, "{}: {video}", l.tr("camset-video-system"));
    let _ = writeln!(out, "{}: {}\n", l.tr("camset-sections"), counts.join(", "));
}

/// Locate every record of a settings file in a `Backup.bin` of the same camera.
///
/// A tally first, then one line per live record and one per memory-set
/// element, so a record number can be searched for. Where installed firmware
/// names resolve a record unambiguously, they are used ahead of the
/// positional rule; [`Placement::Named`] and the set links' `name` tag mark
/// where that happened.
fn camset_bridge_report(l: &Localizer, file: &camset::Camset, data: &[u8]) -> Result<String> {
    use camset::Placement;
    let image =
        backup::BackupFile::new(data).map_err(|e| invalid(l, "tools-backup-invalid", &e))?;
    let firmware = format!("{}.{:02}", file.firmware[0], file.firmware[1]);
    let names = crate::names::for_image(&image, Some(&firmware));
    let name_fn = |id: u32| names.get(id).filter(|n| !n.conflict).map(|n| n.name);
    let camera = pmca_platform::catalog::CameraKey {
        model: Some(file.model.clone()),
        firmware: Some(firmware.clone()),
        ..Default::default()
    };
    let catalogued = |id: u32| {
        pmca_platform::catalog::catalog()
            .at(id, &camera)
            .filter(|r| r.doubt.is_none() && r.location.id == id)
            .and_then(|r| r.location.memory_set)
    };
    let set_fn = |id: u32| {
        catalogued(id)
            .or_else(|| names.get(id).filter(|n| !n.conflict).and_then(|n| n.entry.memory_set))
    };
    let bridge = camset::bridge_with_names(file, &image, &name_fn, &set_fn)
        .map_err(|e| invalid(l, "tools-backup-invalid", &e))?;
    let mut out = String::new();
    write_camset_header(l, &mut out, file);
    let model = pmca_platform::props::find("modelName")
        .and_then(|def| image.get_property(def.base).ok())
        .map(|p| pmca_core::util::latin1_trim_nul(&p.data));
    if let Some(model) = model
        && model != file.model
    {
        let args = [("file", file.model.as_str()), ("backup", model.as_str())];
        let _ = writeln!(out, "{}\n", l.tr_args("camset-bridge-other-camera", &args));
    }

    let mut placed: BTreeMap<Placement, usize> = BTreeMap::new();
    for link in &bridge.live {
        *placed.entry(link.placement).or_default() += 1;
    }
    let _ = writeln!(
        out,
        "{}",
        l.tr_args(
            "camset-bridge-live",
            &[
                ("records", &bridge.live.len().to_string()),
                ("properties", &bridge.backup_properties.to_string()),
            ],
        )
    );
    for (placement, n) in &placed {
        let _ = writeln!(out, "  {:<12} {n:>6}", placement.as_str());
    }
    let set_tag = |s: &camset::SetLink| match (s.array, s.by_name, s.beside) {
        (Some(_), true, _) => "name",
        (Some(_), false, true) => "beside",
        (Some(_), false, false) => "elsewhere",
        (None, ..) => "unlocated",
    };
    if bridge.sets > 0 {
        let _ = writeln!(
            out,
            "\n{}",
            match bridge.mr_elements {
                Some(elements) =>
                    l.tr_args("camset-bridge-mr-elements", &[("elements", &elements.to_string())],),
                None => l.tr_args(
                    "camset-bridge-mr-elements-file",
                    &[("elements", &(bridge.sets + 1).to_string())],
                ),
            }
        );
        let mut tally: BTreeMap<&str, usize> = BTreeMap::new();
        for link in &bridge.set_links {
            *tally.entry(set_tag(link)).or_default() += 1;
        }
        let _ = writeln!(
            out,
            "{}",
            l.tr_args(
                "camset-bridge-sets",
                &[
                    ("sets", &bridge.sets.to_string()),
                    ("values", &bridge.set_links.len().to_string()),
                ],
            )
        );
        for (tag, n) in &tally {
            let _ = writeln!(out, "  {tag:<12} {n:>6}");
        }
    }
    let _ = writeln!(
        out,
        "\n{}\n{}\n{}\n",
        l.tr("camset-bridge-legend"),
        l.tr("camset-bridge-legend-named"),
        l.tr("camset-bridge-legend-mr-name"),
    );

    let shape: BTreeMap<u16, (u16, u16)> = file
        .sections
        .first()
        .into_iter()
        .flatten()
        .map(|r| (r.id, (r.elem_size, r.count)))
        .collect();
    let named = |id: Option<u32>| {
        id.and_then(|id| names.get(id))
            .map_or_else(String::new, |n| format!("  {}", crate::names::render(&n)))
    };
    for link in &bridge.live {
        let (size, count) = shape.get(&link.id).copied().unwrap_or_default();
        let ids: Vec<String> = link.properties.iter().map(|id| format!("0x{id:08x}")).collect();
        let ids = match ids.as_slice() {
            [] => "-".to_string(),
            [first, .., last] if ids.len() > 3 => format!("{first} … {last} ({})", ids.len()),
            _ => ids.join(", "),
        };
        let _ = writeln!(
            out,
            "s0  id=0x{:04x} {size}x{count} {:<12} {ids}{}",
            link.id,
            link.placement.as_str(),
            named(link.properties.first().copied())
        );
    }
    for link in &bridge.set_links {
        let array = link.array.map_or_else(|| "-".to_string(), |id| format!("0x{id:08x}"));
        let _ = writeln!(
            out,
            "mr  id=0x{:04x}[{}] {:<12} {array}{}",
            link.id,
            link.element,
            set_tag(link),
            named(link.array)
        );
    }
    Ok(out)
}

/// Bytes worth showing of one record value, with the integer reading of a
/// single element, or `-` where the file has no such record.
fn camset_value(record: Option<&camset::Record>) -> String {
    /// Enough for every scalar and short array; a lens name is not.
    const SHOWN: usize = 16;
    let Some(record) = record else { return "-".to_string() };
    let mut text: Vec<String> =
        record.data.iter().take(SHOWN).map(|b| format!("{b:02x}")).collect();
    if record.data.len() > SHOWN {
        text.push("…".to_string());
    }
    let mut text = text.join(" ");
    if let Some([single]) = record.values().as_deref() {
        let _ = write!(text, " ({single})");
    }
    text
}

/// Render every property of a `Backup.bin` image as text.
///
/// Shared by `print-backup` and the service shell's `bk dump-txt`, so a dump
/// taken from the camera reads exactly like one printed from a file later.
/// Attribute bits and the names of known settings are spelled out, as in the
/// LAK132 fork's text dump. A further image behind the first follows under a
/// heading of its own, since its ids are numbered independently.
pub(crate) fn backup_report(l: &Localizer, data: &[u8]) -> Result<String> {
    let image =
        backup::BackupFile::new(data).map_err(|e| invalid(l, "tools-backup-invalid", &e))?;
    let mut report = String::new();
    let _ = writeln!(report, "{}: {}", l.tr("info-region"), image.region());
    let names = crate::names::for_image(&image, None);
    write_properties(l, &mut report, &image, Some(&names))?;
    for (n, (offset, further)) in image.further_images().iter().enumerate() {
        let _ = writeln!(
            report,
            "\n{}",
            l.tr_args(
                "backup-further-image",
                &[("number", &(n + 2).to_string()), ("offset", &format!("0x{offset:x}"))],
            )
        );
        // The tables name the first image's ids; the others are numbered on their own.
        write_properties(l, &mut report, further, None)?;
    }
    Ok(report)
}

/// One line per property of `image`, with its value and any reset value.
fn write_properties(
    l: &Localizer,
    report: &mut String,
    image: &backup::BackupFile<&[u8]>,
    fw_names: Option<&pmca_platform::names::NameView<'_>>,
) -> Result<()> {
    for (id, property) in
        image.list_properties().map_err(|e| invalid(l, "tools-backup-invalid", &e))?
    {
        let _ = write!(
            report,
            "id=0x{:08x}, size=0x{:04x}, attr=0x{:02x}",
            id,
            property.data.len(),
            property.attr
        );
        let names = backup::attr::names(property.attr);
        if !names.is_empty() {
            let _ = write!(report, " ({})", names.join("|"));
        }
        if let Some(def) = pmca_platform::props::PROPERTIES
            .iter()
            .find(|p| p.part_size == property.data.len() && p.ids().any(|i| i == id))
        {
            let _ = write!(report, ", name=\"{}\"", def.name);
        }
        if let Some(named) = fw_names.and_then(|n| n.get(id)) {
            let _ = write!(report, ", {}", crate::names::render(&named));
        }
        report.push_str(":\n");
        indent(report, &hexdump(&property.data));
        // Only worth showing when it differs: a reset value equal to the
        // current one is noise on every single property.
        if let Some(reset) = &property.reset_data
            && reset != &property.data
        {
            let _ = writeln!(report, "  {}", l.tr("tools-reset-value"));
            indent(report, &hexdump(reset));
        }
    }
    Ok(())
}

/// Report that a file was written, naming where it went.
fn written(l: &Localizer, path: &Path) -> ToolOutcome {
    ToolOutcome {
        message: l.tr_arg("tools-written", "path", &path.display().to_string()),
        report: None,
    }
}

/// Wrap a parser failure in a sentence naming the file that was expected.
fn invalid(l: &Localizer, key: &str, e: &pmca_core::Error) -> Error {
    Error::Operation(format!("{}: {e}", l.tr(key)))
}

/// Like [`invalid`], but a missing-key failure becomes [`Error::MissingKeys`]
/// so the front-end can send the user to the key import instead.
fn tool_error(l: &Localizer, key: &str, e: &pmca_core::Error) -> Error {
    match e {
        pmca_core::Error::KeyUnavailable { .. } => Error::MissingKeys(l.tr("keys-not-set-up")),
        _ => invalid(l, key, e),
    }
}

/// Append `block` to `out`, indented by two spaces.
fn indent(out: &mut String, block: &str) {
    for line in block.lines() {
        let _ = writeln!(out, "  {line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l() -> Localizer {
        Localizer::new("en-US")
    }

    /// The round trip the console has always guaranteed, now through the shared
    /// entry point both front-ends use.
    #[test]
    fn an_apk_survives_the_round_trip_through_spk() {
        let _g = pmca_core::keystore::test_guard();
        pmca_core::keystore::install_test_keys();
        let dir = std::env::temp_dir().join(format!("pmca-tools-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let apk = dir.join("in.apk");
        let spk = dir.join("out.spk");
        let back = dir.join("back.apk");
        // Not a real package: the container does not inspect what it wraps.
        let payload = b"PK\x03\x04 not really an apk, but bytes are bytes";
        std::fs::write(&apk, payload).unwrap();

        run(&l(), &ToolRequest::ApkToSpk { input: apk, output: spk.clone() }).unwrap();
        run(&l(), &ToolRequest::SpkToApk { input: spk, output: back.clone() }).unwrap();

        assert_eq!(std::fs::read(&back).unwrap(), payload);
        std::fs::remove_dir_all(&dir).unwrap();
        pmca_core::keystore::clear();
    }

    /// A front-end has to be able to ask, rather than keep its own list.
    #[test]
    fn only_the_converting_operations_write_a_file() {
        let path = PathBuf::from("x");
        assert!(
            ToolRequest::ApkToSpk { input: path.clone(), output: path.clone() }.output().is_some()
        );
        assert!(
            ToolRequest::SpkToApk { input: path.clone(), output: path.clone() }.output().is_some()
        );
        assert!(ToolRequest::PrintBackup { input: path.clone() }.output().is_none());
        assert!(ToolRequest::PrintUsageLog { input: path.clone() }.output().is_none());
        assert!(
            ToolRequest::PrintCamset { input: path.clone(), against: None, backup: None }
                .output()
                .is_none()
        );
        assert!(ToolRequest::GuessFirmware { input: path.clone() }.output().is_none());
        assert!(ToolRequest::XpdChecksum { input: path }.output().is_none());
    }

    /// A wrong file must say which kind was expected, not only what the parser
    /// tripped over.
    #[test]
    fn a_malformed_file_names_the_expected_format() {
        let dir = std::env::temp_dir().join(format!("pmca-tools-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("garbage.bin");
        std::fs::write(&file, b"not any of the formats").unwrap();

        for request in [
            ToolRequest::SpkToApk { input: file.clone(), output: dir.join("out") },
            ToolRequest::PrintBackup { input: file.clone() },
            ToolRequest::PrintUsageLog { input: file.clone() },
            ToolRequest::GuessFirmware { input: file.clone() },
        ] {
            let message = run(&l(), &request).unwrap_err().to_string();
            assert!(message.contains(": "), "{request:?} produced {message}");
            assert!(!message.contains("tools-"), "{request:?} produced {message}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The usage-log dump has to show the header, the tally and the entries,
    /// and has to leave a payload slot without an invented date.
    #[test]
    fn a_usage_log_is_dumped_with_its_tally() {
        let dir = std::env::temp_dir().join(format!("pmca-tools-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("usagelog.bin");

        let mut data = Vec::new();
        for word in [0x0002_0000u32, 0x0003_0001, 64, 24 + 3 * 8, 0, 0] {
            data.extend_from_slice(&word.to_le_bytes());
        }
        for (event, source, value) in [
            (0x005du16, 0x0830u16, 1_527_364_591u32),
            (0x005d, 0x0830, 1_527_364_594),
            (0x4453, 0x5048, 0x0027_5048),
        ] {
            data.extend_from_slice(&event.to_le_bytes());
            data.extend_from_slice(&source.to_le_bytes());
            data.extend_from_slice(&value.to_le_bytes());
        }
        data.resize(24 + 64, 0);
        std::fs::write(&file, &data).unwrap();

        let outcome = run(&l(), &ToolRequest::PrintUsageLog { input: file }).unwrap();
        let report = outcome.report.unwrap();

        assert!(report.contains("48 (0x30)"), "write position missing:\n{report}");
        assert!(report.contains("0x005d: 2"), "tally missing:\n{report}");
        assert!(report.contains("2018-05-26 19:56:31 UTC"), "date missing:\n{report}");
        // The payload slot keeps its bytes and gets no date column.
        assert!(report.contains("src=0x5048  0x00275048\n"), "payload slot wrong:\n{report}");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The window shows the same numbers the dump prints, read from memory.
    #[test]
    fn a_usage_log_view_carries_the_tally_and_every_entry() {
        let mut data = Vec::new();
        for word in [0x0002_0000u32, 0x0003_0001, 64, 24 + 3 * 8, 0, 0] {
            data.extend_from_slice(&word.to_le_bytes());
        }
        for (event, source, value) in [
            (0x005du16, 0x0830u16, 1_527_364_591u32),
            (0x005d, 0x0830, 1_527_364_594),
            (0x4453, 0x5048, 0x0027_5048),
        ] {
            data.extend_from_slice(&event.to_le_bytes());
            data.extend_from_slice(&source.to_le_bytes());
            data.extend_from_slice(&value.to_le_bytes());
        }
        data.resize(24 + 64, 0);

        let view = usage_log_view(&l(), &data).unwrap();

        assert_eq!((view.bytes, view.log_size, view.cursor), (88, 64, 48));
        assert_eq!(view.events.len(), 2);
        assert_eq!((view.events[0].event, view.events[0].count), (0x005d, 2));
        assert_eq!(view.entries.len(), 3);
        assert_eq!(view.entries[0].time.as_deref(), Some("2018-05-26 19:56:31 UTC"));
        assert_eq!((view.entries[2].offset, view.entries[2].time.as_deref()), (40, None));
        assert!(usage_log_view(&l(), b"not a log").is_err());
    }

    /// Every key this module can produce has to exist in the catalogue.
    #[test]
    fn every_message_key_is_translated() {
        let l = l();
        for key in [
            "tools-apk-invalid",
            "tools-spk-invalid",
            "tools-backup-invalid",
            "tools-usagelog-invalid",
            "tools-reset-value",
            "tools-checksum",
            "firmware-invalid",
            "info-region",
            "usagelog-size",
            "usagelog-cursor",
            "usagelog-spare",
            "usagelog-count",
            "usagelog-events",
            "usagelog-entries",
            "msg-done",
        ] {
            assert_ne!(l.tr(key), key, "{key} is missing from the catalogue");
        }
        // A message with a placeholder only renders once its arguments are
        // supplied, so it has to be asked for the way this module asks for it.
        let found = l.tr_args("tools-fdat-found", &[("offset", "0x0"), ("size", "0x0")]);
        assert_ne!(found, "tools-fdat-found", "tools-fdat-found is missing from the catalogue");
        let written = l.tr_arg("tools-written", "path", "out");
        assert_ne!(written, "tools-written", "tools-written is missing from the catalogue");
    }
}
