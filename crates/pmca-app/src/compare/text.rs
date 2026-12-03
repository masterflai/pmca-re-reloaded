//! The comparison as fixed-width text.

use pmca_i18n::Localizer;
use pmca_platform::compare::Class;

use crate::names;

use super::*;

/// How many bytes of a value the text report shows before cutting it short.
const TEXT_VALUE_BYTES: usize = 8;

/// Render a comparison as fixed-width text.
///
/// Shared by the console and the window's report pane, so a comparison reads
/// the same wherever it is shown.
#[must_use]
pub fn report_text(l: &Localizer, report: &CompareReport) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();

    let _ = writeln!(out, "{}:", l.tr("compare-heading-cameras"));
    for (i, source) in report.sources.iter().enumerate() {
        let _ = writeln!(
            out,
            "  {}  {:<16} {:<12} {}",
            i + 1,
            source.camera.model.as_deref().unwrap_or("?"),
            source.camera.region,
            source.file
        );
    }

    let _ = writeln!(out, "\n{}: {}", l.tr("compare-compared"), report.total);
    for class in Class::all() {
        let count = report.counts.get(class.as_str()).copied().unwrap_or(0);
        let _ = writeln!(out, "  {:<28} {count:>6}", class_label(l, class.as_str()));
    }
    if !report.noise_ids.is_empty() {
        let key =
            if report.noise_measured { "compare-noise-measured" } else { "compare-noise-supplied" };
        let _ = writeln!(out, "\n{}", l.tr_arg(key, "count", &report.noise_ids.len().to_string()));
    }
    if report.rows.iter().any(CompareRow::from_further_image) {
        let _ = writeln!(out, "\n{}", l.tr("compare-further-image-note"));
    }

    if report.rows.is_empty() {
        let _ = writeln!(out, "\n{}", l.tr("compare-no-rows"));
        return out;
    }

    let _ = write!(out, "\n{:<12} {:>5}  {:<12} {:<22}", "id", "size", "class", "name");
    for i in 1..=report.sources.len() {
        let _ = write!(out, " {:<24}", format!("#{i}"));
    }
    out.push('\n');
    for row in &report.rows {
        let _ = write!(
            out,
            "{:<12} {:>5}  {:<12} {:<22}",
            row.id,
            row.size.map_or_else(|| "-".to_string(), |s| s.to_string()),
            row.class,
            row.name.as_deref().unwrap_or("")
        );
        for value in &row.values {
            let text = value.as_deref().map_or_else(|| "-".to_string(), shorten);
            let _ = write!(out, " {text:<24}");
        }
        if let Some(fw) = &row.fw_name {
            let _ = write!(out, " {}", names::render_fw(fw));
            if let Some(only) = &row.fw_name_for {
                let only: Vec<String> = only.iter().map(|c| format!("#{c}")).collect();
                let _ = write!(out, " (only {})", only.join(", "));
            }
        }
        out.push('\n');
    }
    out
}

/// A translated name for a class, falling back to its stable name.
fn class_label(l: &Localizer, class: &str) -> String {
    let key = format!("compare-class-{class}");
    let text = l.tr(&key);
    if text == key { class.to_string() } else { text }
}

/// Spaced hex cut to `TEXT_VALUE_BYTES`, so one long array cannot push every
/// other column off the line.
fn shorten(hex: &str) -> String {
    let bytes: Vec<&str> = hex.split_whitespace().collect();
    if bytes.len() <= TEXT_VALUE_BYTES {
        return bytes.join(" ");
    }
    format!("{} …", bytes[..TEXT_VALUE_BYTES].join(" "))
}
