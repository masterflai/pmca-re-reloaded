//! Named camera settings stored in `Backup.bin`.
//!
//! Port of the property registry in `BackupInterface` (`pmca/platform/backup.py`).
//! Every setting is one or more consecutive backup properties of equal size;
//! compound settings (the recording limit, the language table) are read and
//! written as a single contiguous byte string, exactly as the reference does.
//!
//! # Subsystem landmap
//!
//! A property id is `subsystem << 16 | index`; the subsystem groups loosely
//! by theme (confirmed by the settings already in [`PROPERTIES`] and by
//! checks on many models, not an official Sony document –
//! treat it as a rough map when placing a new setting, not as a guarantee
//! that every index in a subsystem fits the theme):
//!
//! | Subsystem | Seen holding |
//! |---|---|
//! | `0x0003` | Early NEX-era style parameters |
//! | `0x003c` | Recording / 4K time limits |
//! | `0x003e` | Model name, memory-set slot count |
//! | `0x00a5` | Region: radio band code |
//! | `0x00e7` | Model code, serial number |
//! | `0x0107` | Menu/app toggles, the PAL/NTSC selector and value |
//! | `0x010d` | The 35-entry language table |
//! | `0x0164` | PMCA app installer |
//! | `0x0166` | PMCA platform version |
//! | `0x013e` | Region: certification flags |
//! | `0x02cf` | BIONZ-XR bodies: CAMSET records (`0x02cf000N`), region flags, Creative Look slots, copyright/photographer strings |
//!
//! Region-related settings are split across three subsystems (`0x00a5`,
//! `0x013e`, `0x02cf`); a tool that only reads `0x02cf` will miss the other
//! two.

/// Definition of a named setting.
///
/// The value occupies `count` consecutive property ids starting at `base`,
/// each holding `part_size` bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropDef {
    /// Stable identifier used by the tweak layer and the UI.
    pub name: &'static str,
    /// First backup property id (`subsystem << 16 | index`).
    pub base: u32,
    /// Number of consecutive property ids the value spans.
    pub count: u32,
    /// Size in bytes of each individual property.
    pub part_size: usize,
}

impl PropDef {
    /// Total size of the assembled value in bytes.
    pub const fn size(&self) -> usize {
        self.count as usize * self.part_size
    }

    /// Iterate over the individual property ids that make up this setting.
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.count).map(move |i| self.base + i)
    }
}

/// All settings the toolkit knows about.
pub const PROPERTIES: &[PropDef] = &[
    PropDef { name: "androidPlatformVersion", base: 0x0166_0024, count: 1, part_size: 8 },
    PropDef { name: "modelCode", base: 0x00e7_0000, count: 1, part_size: 5 },
    PropDef { name: "modelName", base: 0x003e_0005, count: 1, part_size: 16 },
    PropDef { name: "serialNumber", base: 0x00e7_0003, count: 1, part_size: 4 },
    PropDef { name: "recLimit", base: 0x003c_0373, count: 3, part_size: 1 },
    PropDef { name: "recLimit4k", base: 0x003c_04b6, count: 1, part_size: 2 },
    PropDef { name: "palNtscSelector", base: 0x0107_0148, count: 1, part_size: 1 },
    PropDef { name: "palNtsc", base: 0x0107_04fd, count: 1, part_size: 1 },
    // BIONZ XR bodies (A7 IV, a7S III, FX3, ZV-E1 confirmed) drop 0x0107_0148 and
    // gate the same menu entry on this property instead; independent of `palNtsc`,
    // which still holds the value itself. Found by SHop4R (ma1co/Sony-PMCA-RE#756),
    // carried in LAK132's fork.
    PropDef { name: "palNtscSelectorXR", base: 0x02cf_0004, count: 1, part_size: 1 },
    PropDef { name: "language", base: 0x010d_008f, count: 35, part_size: 1 },
    PropDef { name: "usbAppInstaller", base: 0x0164_0001, count: 1, part_size: 1 },
    // Issue #7: NEX-6 firmware 1.03 adds the Application menu only when this reads 1.
    PropDef { name: "appMenu", base: 0x0107_09ed, count: 1, part_size: 1 },
    // Issue #37: the file format a photo is recorded in, 0 JPEG, 1 RAW, 2
    // RAW+JPEG. Found on a DSC-HX400V by Major (MajorStar974).
    PropDef { name: "fileFormat", base: 0x0107_0013, count: 1, part_size: 1 },
    // From the LAK132 fork. Newer models only: on older bodies the copyright
    // subsystem does not exist, so `BackupPatch::read` reports "not stored".
    PropDef { name: "photographer1", base: 0x02cf_0bd1, count: 1, part_size: 0x2f },
    PropDef { name: "photographer2", base: 0x02cf_0c11, count: 1, part_size: 0x2f },
    PropDef { name: "copyright1", base: 0x02cf_0bd2, count: 1, part_size: 0x2f },
    PropDef { name: "copyright2", base: 0x02cf_0c12, count: 1, part_size: 0x2f },
    // The same two strings four ids earlier, measured on a newer body; its
    // ids above hold single bytes, which the size check rejects.
    PropDef { name: "photographer1Alt", base: 0x02cf_0bcd, count: 1, part_size: 0x2f },
    PropDef { name: "copyright1Alt", base: 0x02cf_0bce, count: 1, part_size: 0x2f },
];

/// Look up a setting by name, built-in or registered by a plugin.
pub fn find(name: &str) -> Option<&'static PropDef> {
    all().find(|p| p.name == name)
}

/// Settings that tell one camera from another. Plugins may not define a tweak
/// on any of their property ids.
pub const IDENTITY: &[&str] = &["modelName", "modelCode", "serialNumber", "androidPlatformVersion"];

/// Settings defined by installed plugins.
static EXTRA: std::sync::OnceLock<Vec<PropDef>> = std::sync::OnceLock::new();

/// Register the settings installed plugins define, once per process.
///
/// Returns `false` if settings were already registered.
pub fn register_extra(defs: Vec<PropDef>) -> bool {
    EXTRA.set(defs).is_ok()
}

/// Every known setting: the built-in ones first, then those of plugins.
pub fn all() -> impl Iterator<Item = &'static PropDef> {
    PROPERTIES.iter().chain(EXTRA.get().map_or(&[][..], Vec::as_slice))
}

/// Where a named setting is stored on one camera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// First property id.
    pub base: u32,
    /// Number of consecutive property ids.
    pub count: u32,
    /// Size of each of them.
    pub part_size: usize,
    /// Why the place is not settled for this camera, if it is not.
    pub doubt: Option<crate::catalog::Doubt>,
}

impl Located {
    /// Total size of the assembled value in bytes.
    #[must_use]
    pub const fn size(&self) -> usize {
        self.count as usize * self.part_size
    }

    /// The individual property ids.
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.count).map(move |i| self.base + i)
    }
}

/// Where setting `name` is stored on `camera`.
///
/// A built-in setting is looked up in the catalogue, which knows where it sits
/// on which models and firmware versions; one the catalogue has no place for on
/// this camera is [`crate::Error::Unavailable`]. A setting a plugin defines keeps the
/// one place the plugin gave it.
pub fn locate(name: &str, camera: &crate::catalog::CameraKey) -> crate::Result<Located> {
    let catalog = crate::catalog::catalog();
    if catalog.setting(name).is_some() {
        let r = catalog
            .resolve(name, camera)
            .ok_or_else(|| crate::Error::Unavailable(name.to_string()))?;
        let l = r.location;
        return Ok(Located { base: l.id, count: l.count, part_size: l.part_size, doubt: r.doubt });
    }
    let def = find(name).ok_or_else(|| crate::Error::Unknown(name.to_string()))?;
    Ok(Located { base: def.base, count: def.count, part_size: def.part_size, doubt: None })
}

/// Every property id a known setting can occupy on any camera.
pub fn all_ids() -> impl Iterator<Item = u32> {
    let catalog = crate::catalog::catalog();
    let mut ids: std::collections::BTreeSet<u32> =
        catalog.locations.iter().flat_map(|l| l.ids()).collect();
    ids.extend(EXTRA.get().into_iter().flatten().flat_map(|p| p.ids()));
    ids.into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compound_sizes_match_the_reference() {
        assert_eq!(find("recLimit").unwrap().size(), 3);
        assert_eq!(find("language").unwrap().size(), 35);
        assert_eq!(find("modelName").unwrap().size(), 16);
    }

    #[test]
    fn compound_ids_are_consecutive() {
        let ids: Vec<u32> = find("recLimit").unwrap().ids().collect();
        assert_eq!(ids, vec![0x003c_0373, 0x003c_0374, 0x003c_0375]);
    }

    #[test]
    fn unknown_property_is_none() {
        assert!(find("nope").is_none());
    }
}
