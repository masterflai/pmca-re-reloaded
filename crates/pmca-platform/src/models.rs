//! Model names that share one firmware.
//!
//! A camera reports its model name from its settings, and the same firmware
//! writes different names depending on where the body was sold: a DSC-HX400
//! with GPS calls itself `DSC-HX400V`, one FDR-AX33 firmware also runs the
//! AX30, AXP33 and AXP35. Lists that name a model must accept every name of
//! its firmware, or the camera of a user with a variant is left out.

use std::sync::OnceLock;

/// The families, one firmware per row, all names upper-case.
fn families() -> &'static [Vec<String>] {
    static FAMILIES: OnceLock<Vec<Vec<String>>> = OnceLock::new();
    FAMILIES.get_or_init(|| parse(include_str!("../data/models.tsv")))
}

fn parse(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            l.split(['\t', ','])
                .map(|n| n.trim().to_ascii_uppercase())
                .filter(|n| !n.is_empty())
                .collect()
        })
        .collect()
}

/// Whether `a` and `b` name the same body: the same name, ignoring case and
/// padding, or two names one firmware reports.
#[must_use]
pub fn same_body(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim().to_ascii_uppercase(), b.trim().to_ascii_uppercase());
    a == b || families().iter().any(|f| f.contains(&a) && f.contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_family_has_at_least_two_distinct_names_and_no_name_is_in_two() {
        let all: Vec<&String> = families().iter().flatten().collect();
        assert!(families().iter().all(|f| f.len() >= 2));
        for name in &all {
            assert_eq!(all.iter().filter(|n| n == &name).count(), 1, "{name}");
        }
    }

    #[test]
    fn variants_of_one_firmware_are_the_same_body() {
        assert!(same_body("DSC-HX400", "DSC-HX400V"));
        assert!(same_body("dsc-hx400v ", "DSC-HX400"));
        assert!(same_body("FDR-AXP35", "FDR-AX33"));
        assert!(same_body("ILCE-6000", "ilce-6000"));
        assert!(!same_body("DSC-HX400", "DSC-HX60V"));
        assert!(!same_body("ILCE-6400", "ILCE-6400A"));
    }
}
