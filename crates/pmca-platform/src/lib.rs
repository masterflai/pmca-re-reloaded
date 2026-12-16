//! Camera settings and tweaks for PMCA-RE RELOADED.
//!
//! Port of `pmca/platform/backup.py`, `properties.py` and `tweaks.py`. The
//! crate is deliberately transport-free: it operates on a `Backup.bin` image
//! that some backend (service mode or the on-camera shell) has read from the
//! camera, and produces the modified image(s) to write back. That keeps the
//! risky part — deciding which bytes change — fully unit-testable without
//! hardware.
//!
//! # Security
//!
//! `#![forbid(unsafe_code)]`. All property resolution is delegated to the
//! bounds-checked parser in `pmca-core`, so a hostile or corrupt backup image
//! can only produce errors, never out-of-bounds access. Writes are additionally
//! size-checked against the property's existing slot.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use pmca_core::backup::BackupFile;

pub mod analysis;
pub mod catalog;
pub mod compare;
pub mod direct;
pub mod identity;
mod language_tables;
pub mod languages;
pub mod models;
pub mod names;
pub mod props;
pub mod tweak_models;
pub mod tweaks;

pub use direct::DirectPatch;

/// Errors produced by the settings/tweak layer.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The underlying backup image could not be parsed or addressed.
    #[error(transparent)]
    Core(#[from] pmca_core::Error),
    /// The requested setting or tweak does not exist.
    #[error("unknown setting: {0}")]
    Unknown(String),
    /// A value did not have the size the camera's property slot expects.
    #[error("wrong value size for {name}: expected {expected}, got {actual}")]
    Size {
        /// Name of the setting.
        name: String,
        /// Expected size in bytes.
        expected: usize,
        /// Size that was supplied.
        actual: usize,
    },
    /// The setting exists but this camera cannot use it.
    #[error("setting not available on this camera: {0}")]
    Unavailable(String),
    /// The setting cannot be set back to the factory value, because that value
    /// is not known for this camera. The value from before the change can
    /// still be restored from the saved copy.
    #[error(
        "the factory value of {0} is not known for this camera; use Undo to restore the value from before the change"
    )]
    NoFactoryValue(String),
    /// The tweak was checked on other models only, and the user has not
    /// accepted that for this one.
    #[error("{0} was not tested on this model; accept the caution to write it")]
    CautionRequired(String),
}

/// Convenience result alias.
pub type Result<T> = std::result::Result<T, Error>;

/// Named settings of one camera, however they were obtained.
///
/// [`BackupPatch`] works on a complete backup image, [`DirectPatch`] on values
/// read one property at a time. The tweak and identity logic only needs this.
pub trait Settings {
    /// The camera's region string (e.g. `"EU_CE3"`).
    fn region(&self) -> &str;
    /// What is known about the camera: model, and firmware and platform where
    /// the caller supplied them. Decides where each setting is read.
    fn camera(&self) -> &catalog::CameraKey;
    /// Why the place of setting `name` is not settled for this camera, if it
    /// is not.
    fn doubt(&self, name: &str) -> Option<catalog::Doubt> {
        props::locate(name, self.camera()).ok().and_then(|l| l.doubt)
    }
    /// Read a named setting, concatenating its parts.
    fn read(&self, name: &str) -> Result<Vec<u8>>;
    /// Stage a change to a named setting.
    fn write(&mut self, name: &str, data: &[u8]) -> Result<()>;
}

impl Settings for BackupPatch {
    fn region(&self) -> &str {
        BackupPatch::region(self)
    }

    fn camera(&self) -> &catalog::CameraKey {
        &self.camera
    }

    fn read(&self, name: &str) -> Result<Vec<u8>> {
        BackupPatch::read(self, name)
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<()> {
        BackupPatch::write(self, name, data)
    }
}

/// An in-memory, staged editor for a camera's `Backup.bin`.
///
/// Port of `BackupPatchDataInterface`. Changes accumulate in a patch map and
/// are only materialised by [`BackupPatch::build_images`], so nothing is
/// written to the camera until the caller explicitly asks for the result.
pub struct BackupPatch {
    image: Vec<u8>,
    region: String,
    camera: catalog::CameraKey,
    patch: BTreeMap<u32, Vec<u8>>,
}

/// The model name an image holds, without its padding.
fn model_of(file: &BackupFile<&[u8]>) -> Option<String> {
    let at = props::locate("modelName", &catalog::CameraKey::default()).ok()?;
    let raw = file.get_property(at.base).ok()?.data;
    let model = pmca_core::util::latin1_trim_nul(&raw);
    (!model.trim().is_empty()).then(|| model.trim().to_string())
}

impl BackupPatch {
    /// Parse a backup image read from the camera.
    pub fn new(image: Vec<u8>) -> Result<Self> {
        let file = BackupFile::new(&image[..])?;
        let region = file.region();
        let model = model_of(&file);
        let build = Some(file.build()).filter(|b| !b.is_empty());
        // The image says which build it is; the catalogue knows which version that is.
        let firmware = model
            .as_deref()
            .zip(build.as_deref())
            .and_then(|(m, b)| catalog::catalog().firmware_of_build(m, b))
            .map(str::to_string);
        let camera = catalog::CameraKey { model, firmware, build, platform: None };
        Ok(Self { image, region, camera, patch: BTreeMap::new() })
    }

    /// Tell the patch the camera's firmware version and processor family,
    /// which the image itself does not say. Where a setting sits can depend
    /// on both.
    pub fn set_camera(&mut self, firmware: Option<String>, platform: Option<String>) {
        // The camera's own answer wins; without one, the version told by the
        // image's build string stays.
        if firmware.is_some() {
            self.camera.firmware = firmware;
        }
        self.camera.platform = platform;
    }

    /// The camera's region string (e.g. `"EU_CE3"`), as read.
    pub fn region(&self) -> &str {
        &self.region
    }

    /// `true` if any value has been changed.
    pub fn is_dirty(&self) -> bool {
        !self.patch.is_empty()
    }

    /// Read a single backup property, preferring a staged change.
    fn read_prop(&self, id: u32) -> Result<Vec<u8>> {
        if let Some(data) = self.patch.get(&id) {
            return Ok(data.clone());
        }
        Ok(BackupFile::new(&self.image[..])?.get_property(id)?.data)
    }

    /// Stage a change to a single backup property.
    fn write_prop(&mut self, id: u32, data: Vec<u8>) -> Result<()> {
        let current = BackupFile::new(&self.image[..])?.get_property(id)?.data;
        if current.len() != data.len() {
            return Err(Error::Size {
                name: format!("{id:#010x}"),
                expected: current.len(),
                actual: data.len(),
            });
        }
        self.patch.insert(id, data);
        Ok(())
    }

    /// Read a named setting, concatenating its parts.
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let def = props::locate(name, &self.camera)?;
        let mut out = Vec::with_capacity(def.size());
        for id in def.ids() {
            let part = self.read_prop(id)?;
            if part.len() != def.part_size {
                return Err(Error::Size {
                    name: name.to_string(),
                    expected: def.part_size,
                    actual: part.len(),
                });
            }
            out.extend_from_slice(&part);
        }
        Ok(out)
    }

    /// Stage a change to a named setting, splitting it across its parts.
    pub fn write(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let def = props::locate(name, &self.camera)?;
        if data.len() != def.size() {
            return Err(Error::Size {
                name: name.to_string(),
                expected: def.size(),
                actual: data.len(),
            });
        }
        for (i, id) in def.ids().enumerate() {
            let chunk = &data[i * def.part_size..(i + 1) * def.part_size];
            self.write_prop(id, chunk.to_vec())?;
        }
        Ok(())
    }

    /// Materialise the staged changes as the image(s) to write to the camera.
    ///
    /// Returns an empty vector when nothing changed. Otherwise it returns one
    /// or two images that must be written **in order**:
    ///
    /// 1. Properties marked read-only (`attr & 1`) temporarily have that bit
    ///    cleared, because the camera refuses to accept a value for them.
    /// 2. If step 1 cleared any bit, a second image restores the original
    ///    attributes so the camera is left in its normal state.
    ///
    /// This mirrors the two-phase `apply()` of `BackupPatchDataInterface`.
    /// `protect` sets the `id1` write-protection flag in the header.
    pub fn build_images(&self, protect: bool) -> Result<Vec<Vec<u8>>> {
        if !self.is_dirty() {
            return Ok(Vec::new());
        }

        let mut file = BackupFile::new(self.image.clone())?;
        let mut restore: Vec<(u32, u16)> = Vec::new();

        for (&id, data) in &self.patch {
            let prop = file.get_property(id)?;
            if prop.data != *data && prop.attr & 1 != 0 {
                restore.push((id, prop.attr));
                file.set_property_attr(id, prop.attr & !1)?;
            }
            file.set_property(id, data)?;
        }
        file.set_id1(protect);
        file.update_checksum();

        let mut images = vec![file.as_bytes().to_vec()];

        if !restore.is_empty() {
            for (id, attr) in restore {
                file.set_property_attr(id, attr)?;
            }
            file.set_id1(protect);
            file.update_checksum();
            images.push(file.into_inner());
        }
        Ok(images)
    }

    /// The image this patch was read from.
    pub fn original(&self) -> &[u8] {
        &self.image
    }

    /// Whether `read_back` holds what `sent` says for every staged property,
    /// value and attribute alike.
    ///
    /// Only the staged properties are compared: the camera keeps running
    /// counters in the same image, and one of them ticking between the write
    /// and the read-back must not count as a rejected write.
    pub fn stored(&self, sent: &[u8], read_back: &[u8]) -> Result<bool> {
        let sent = BackupFile::new(sent)?;
        let back = BackupFile::new(read_back)?;
        for &id in self.patch.keys() {
            let (a, b) = (sent.get_property(id)?, back.get_property(id)?);
            if a.data != b.data || a.attr != b.attr {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// One attribute set back by [`restore_attributes`]: `(id, was, now)`.
pub type AttributeChange = (u32, u16, u16);

/// Most properties a whole-image write may read back differently and still
/// count as stored.
const MAX_KEPT: usize = 16;

/// Every image in a buffer, each with the offset it starts at.
type Images<'a> = Vec<(usize, BackupFile<&'a [u8]>)>;

/// Every image in a buffer as `(offset, image)`: the first, then any further
/// ones behind it.
fn images(buf: &[u8]) -> Result<Images<'_>> {
    let starts: Vec<usize> =
        BackupFile::new(buf)?.further_images().into_iter().map(|(start, _)| start).collect();
    let mut out = vec![(0, BackupFile::new(buf)?)];
    for start in starts {
        out.push((start, BackupFile::new(&buf[start..])?));
    }
    Ok(out)
}

/// A copy of `image` with the named setting replaced; attributes, header flags
/// and every other byte stay as they are, and the checksum is renewed.
pub fn replace_setting(image: &[u8], name: &str, data: &[u8]) -> Result<Vec<u8>> {
    let camera =
        catalog::CameraKey { model: model_of(&BackupFile::new(image)?), ..Default::default() };
    let def = props::locate(name, &camera)?;
    if data.len() != def.size() {
        return Err(Error::Size {
            name: name.to_string(),
            expected: def.size(),
            actual: data.len(),
        });
    }
    let mut file = BackupFile::new(image.to_vec())?;
    for (i, id) in def.ids().enumerate() {
        file.set_property(id, &data[i * def.part_size..(i + 1) * def.part_size])?;
    }
    file.update_checksum();
    Ok(file.into_inner())
}

/// The properties the camera kept its own value in while a whole image was
/// written back, as `(image, id)` with the first image numbered 1.
///
/// `Some` when `read_back` holds `sent` everywhere except the first `skip`
/// bytes of each image and the values of at most a few properties the camera
/// keeps for itself: a clock or counter that moved on during the transfer, or
/// a read-only value it does not take from outside. `None` when any other byte
/// differs, an attribute differs, or a writable property reads back as it was
/// in `before`, which is what a write that did not take looks like.
pub fn camera_kept(
    before: &[u8],
    sent: &[u8],
    read_back: &[u8],
    skip: usize,
) -> Result<Option<Vec<(usize, u32)>>> {
    if sent.len() != read_back.len() {
        return Ok(None);
    }
    let (sent_images, back_images) = (images(sent)?, images(read_back)?);
    if sent_images.iter().map(|i| i.0).ne(back_images.iter().map(|i| i.0)) {
        return Ok(None);
    }
    let before_images = images(before)?;
    let mut allowed = Vec::new();
    let mut kept = Vec::new();
    for (n, ((start, s), (_, b))) in sent_images.iter().zip(&back_images).enumerate() {
        allowed.push(*start..start + skip);
        let prior = before_images.iter().find(|(o, _)| o == start).map(|(_, f)| f);
        for (id, layout) in s.list_layouts()? {
            let Ok(now) = b.get_property(id) else { return Ok(None) };
            let was_sent = s.get_property(id)?;
            if was_sent.data == now.data && was_sent.attr == now.attr {
                continue;
            }
            if was_sent.attr != now.attr {
                return Ok(None);
            }
            let moved_on =
                prior.and_then(|p| p.get_property(id).ok()).is_none_or(|was| was.data != now.data);
            if !moved_on && was_sent.attr & pmca_core::backup::attr::READ_ONLY == 0 {
                return Ok(None);
            }
            kept.push((n + 1, id));
            allowed.push(start + layout.slot_offset..start + layout.offset + layout.max_size);
        }
    }
    if kept.len() > MAX_KEPT {
        return Ok(None);
    }
    let stray = sent
        .iter()
        .zip(read_back)
        .enumerate()
        .any(|(i, (x, y))| x != y && !allowed.iter().any(|r| r.contains(&i)));
    Ok((!stray).then_some(kept))
}

/// `image` with the read-only bit cleared on every property of its first image
/// whose value differs from the one in `current`, or `None` when there is none.
///
/// The camera ignores a value sent for a property marked read-only, so a whole
/// image written back over one whose read-only values differ (a region cell, a
/// tweaked selector) would leave those values as they are. Writing this image
/// first and `image` itself second takes the values and then restores the
/// attributes, the same two phases as [`BackupPatch::build_images`]. Further
/// images are left alone: a BIONZ XR camera rewrites its second image from its
/// own memory and takes no value sent for it (hardware test 5.45).
pub fn unlock_read_only(current: &[u8], image: &[u8]) -> Result<Option<Vec<u8>>> {
    let now = BackupFile::new(current)?;
    let mut file = BackupFile::new(image.to_vec())?;
    let mut unlocked = false;
    for (id, prop) in BackupFile::new(image)?.list_properties()? {
        if prop.attr & pmca_core::backup::attr::READ_ONLY == 0 {
            continue;
        }
        if now.get_property(id).is_ok_and(|p| p.data != prop.data) {
            file.set_property_attr(id, prop.attr & !pmca_core::backup::attr::READ_ONLY)?;
            unlocked = true;
        }
    }
    if !unlocked {
        return Ok(None);
    }
    file.update_checksum();
    Ok(Some(file.into_inner()))
}

/// `current` with every property attribute set back to the one in `reference`.
///
/// Returns the new image and the changes; the
/// image is unchanged apart from its checksum when that list is empty. Used to
/// put read-only bits back after a two-image write stopped half-way.
pub fn restore_attributes(
    current: &[u8],
    reference: &[u8],
) -> Result<(Vec<u8>, Vec<AttributeChange>)> {
    let mut file = BackupFile::new(current.to_vec())?;
    let reference = BackupFile::new(reference)?;
    let mut changed = Vec::new();
    for (id, prop) in reference.list_properties()? {
        if let Ok(now) = file.get_property(id)
            && now.attr != prop.attr
        {
            file.set_property_attr(id, prop.attr)?;
            changed.push((id, now.attr, prop.attr));
        }
    }
    file.update_checksum();
    Ok((file.into_inner(), changed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A backup image exposing the `recLimit` (writable) and `palNtscSelector`
    /// (read-only) settings at their real property ids.
    pub(crate) fn sample_image() -> Vec<u8> {
        // Subsystems are addressed by the high 16 bits of a property id, so the
        // table must be large enough to contain 0x02cf (the copyright strings).
        let num_subsystems: u32 = 0x02d0;
        let data_size: u32 = 0x100;

        // Properties, laid out one after another in the data region.
        // (id, size, attr, initial value)
        let entries: &[(u32, usize, u16, &[u8])] = &[
            (0x003c_0373, 1, 0x00, &[0]),
            (0x003c_0374, 1, 0x00, &[29]),
            (0x003c_0375, 1, 0x00, &[50]),
            (0x003c_04b6, 2, 0x00, &[0x2c, 0x01]),
            (0x0107_0148, 1, 0x01, &[0]), // read-only, like on a real camera
            (0x0107_04fd, 1, 0x00, &[0]), // video system, 0 = PAL
            (0x0107_09ed, 1, 0x01, &[0]), // Application menu, read-only like a CN2 NEX-6
            (0x0107_0013, 1, 0x00, &[0]), // photo file format, 0 = JPEG
            (0x02cf_0004, 1, 0x00, &[0]), // BIONZ XR selector gate, 0 = hidden
            (0x0164_0001, 1, 0x00, &[0]),
            // The identifying values, all read-only on a real camera.
            (0x003e_0005, 16, 0x01, b"ILCE-5100\0\0\0\0\0\0\0"),
            (0x00e7_0000, 5, 0x01, &[0x11, 0x22, 0x33, 0x44, 0x55]),
            (0x00e7_0003, 4, 0x01, &[0x01, 0x23, 0x45, 0x67]),
            (0x0166_0024, 8, 0x01, b"3.0.0\0\0\0"),
            (0x02cf_0bd1, 0x2f, 0x00, &[b'A'; 0x2f]),
            (0x02cf_0bd2, 0x2f, 0x00, &[0; 0x2f]), // copyright left empty
        ];

        // One subsystem table entry per subsystem; each subsystem gets a slice
        // of the flat property table.
        let mut sub_props: Vec<u16> = vec![0; num_subsystems as usize];
        for (id, ..) in entries {
            let sub = (id >> 16) as usize;
            let idx = (id & 0xffff) as u16;
            sub_props[sub] = sub_props[sub].max(idx + 1);
        }
        let num_properties: u32 = sub_props.iter().map(|&n| n as u32).sum();

        // A subsystem's slice runs from index 0 to its highest used property,
        // so the table's size follows from the ids and cannot be a constant:
        // adding one high-numbered property adds hundreds of empty entries.
        let table = 0x100 + num_subsystems as usize * 6;
        let data_offset = (table as u32 + num_properties * 6).next_multiple_of(0x1000);
        let mut buf = vec![0u8; (data_offset + data_size) as usize];

        buf[12..16].copy_from_slice(b"BK4\0");
        buf[16..20].copy_from_slice(&num_subsystems.to_le_bytes());
        buf[20..24].copy_from_slice(&num_properties.to_le_bytes());
        buf[24..28].copy_from_slice(&data_offset.to_le_bytes());
        buf[28..32].copy_from_slice(&data_size.to_le_bytes());
        buf[0xc0..0xc6].copy_from_slice(b"EU_CE3");

        let mut ptrs: Vec<u32> = Vec::with_capacity(num_subsystems as usize);
        let mut next = 0u32;
        for &n in &sub_props {
            ptrs.push(next);
            next += n as u32;
        }

        for (sub, (&n, &ptr)) in sub_props.iter().zip(ptrs.iter()).enumerate() {
            let off = 0x100 + sub * 6;
            buf[off..off + 2].copy_from_slice(&n.to_le_bytes());
            buf[off + 2..off + 6].copy_from_slice(&ptr.to_le_bytes());
        }
        // Absent properties must be marked with the "no data" pointer.
        for i in 0..num_properties as usize {
            let e = table + i * 6;
            buf[e + 2..e + 6].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
        }

        let mut data_ptr = data_offset;
        for (id, size, attr, value) in entries {
            let sub = (id >> 16) as usize;
            let idx = (id & 0xffff) as usize;
            let e = table + (ptrs[sub] as usize + idx) * 6;
            buf[e..e + 2].copy_from_slice(&attr.to_le_bytes());
            let ptr = ((*size as u32) << 24) | data_ptr;
            buf[e + 2..e + 6].copy_from_slice(&ptr.to_le_bytes());
            buf[data_ptr as usize..data_ptr as usize + size].copy_from_slice(value);
            data_ptr += *size as u32;
        }

        let end = (data_offset + data_size) as usize;
        fix_checksum(&mut buf[..end]);
        buf
    }

    /// Recompute the header checksum over a whole backup image.
    ///
    /// The camera's checksum is a plain byte sum that excludes the checksum
    /// field itself, so any test that edits an image has to restore it before
    /// the parser will accept the result.
    pub(crate) fn fix_checksum(buf: &mut [u8]) {
        let sum: u32 = buf
            .iter()
            .enumerate()
            .filter(|(i, _)| !(0x20..0x24).contains(i))
            .fold(0u32, |acc, (_, &b)| acc.wrapping_add(b as u32));
        buf[0x20..0x24].copy_from_slice(&sum.to_le_bytes());
    }

    #[test]
    fn a_replaced_setting_keeps_everything_else() {
        let image = sample_image();
        let changed = replace_setting(&image, "serialNumber", &[9, 8, 7, 6]).unwrap();
        let patch = BackupPatch::new(changed.clone()).unwrap();
        assert_eq!(patch.read("serialNumber").unwrap(), vec![9, 8, 7, 6]);
        assert_eq!(patch.region(), BackupPatch::new(image.clone()).unwrap().region());
        assert_eq!(changed.len(), image.len());
        assert!(replace_setting(&image, "serialNumber", &[1]).is_err());
    }

    #[test]
    fn reads_the_region_from_the_header() {
        let patch = BackupPatch::new(sample_image()).unwrap();
        assert_eq!(patch.region(), "EU_CE3");
        assert!(!patch.is_dirty());
    }

    fn with_value(image: &[u8], id: u32, data: &[u8]) -> Vec<u8> {
        let mut file = BackupFile::new(image.to_vec()).unwrap();
        file.set_property(id, data).unwrap();
        file.update_checksum();
        file.into_inner()
    }

    #[test]
    fn a_counter_that_moved_on_during_a_restore_is_the_cameras_own() {
        let sent = sample_image();
        let before = with_value(&sent, 0x0164_0001, &[5]);
        let back = with_value(&sent, 0x0164_0001, &[6]);
        assert_eq!(camera_kept(&before, &sent, &sent, 0x100).unwrap(), Some(vec![]));
        assert_eq!(
            camera_kept(&before, &sent, &back, 0x100).unwrap(),
            Some(vec![(1, 0x0164_0001)])
        );
    }

    #[test]
    fn a_value_that_reads_back_as_before_was_not_written() {
        let sent = sample_image();
        let before = with_value(&sent, 0x003c_0374, &[13]);
        assert_eq!(camera_kept(&before, &sent, &before, 0x100).unwrap(), None);
        // A read-only value is one the camera does not take from outside.
        let before = with_value(&sent, 0x0107_0148, &[1]);
        assert_eq!(
            camera_kept(&before, &sent, &before, 0x100).unwrap(),
            Some(vec![(1, 0x0107_0148)])
        );
    }

    #[test]
    fn only_changed_read_only_values_are_unlocked_for_a_restore() {
        let image = sample_image();
        assert_eq!(unlock_read_only(&image, &image).unwrap(), None);
        // A changed writable value needs no unlocking.
        let current = with_value(&image, 0x003c_0374, &[13]);
        assert_eq!(unlock_read_only(&current, &image).unwrap(), None);

        let current = with_value(&image, 0x0107_0148, &[1]);
        let unlocked = unlock_read_only(&current, &image).unwrap().unwrap();
        let file = BackupFile::new(&unlocked[..]).unwrap();
        assert_eq!(file.get_property(0x0107_0148).unwrap().attr, 0x00);
        assert_eq!(file.get_property(0x0107_0148).unwrap().data, vec![0]);
        // An unchanged read-only value keeps its bit.
        assert_eq!(file.get_property(0x0107_09ed).unwrap().attr, 0x01);
        assert!(BackupFile::new(&unlocked[..]).is_ok());
        // Putting the attributes back gives the image that was asked for.
        assert_eq!(restore_attributes(&unlocked, &image).unwrap().0, image);
    }

    #[test]
    fn a_difference_outside_any_value_is_never_the_cameras_own() {
        let sent = sample_image();
        let mut back = sent.clone();
        // The data region ends in bytes no property claims.
        let last = back.len() - 1;
        back[last] ^= 0xff;
        fix_checksum(&mut back);
        assert_eq!(camera_kept(&sent, &sent, &back, 0x100).unwrap(), None);
    }

    #[test]
    fn reads_a_compound_setting_as_one_value() {
        let patch = BackupPatch::new(sample_image()).unwrap();
        assert_eq!(patch.read("recLimit").unwrap(), vec![0, 29, 50]);
    }

    #[test]
    fn staged_write_is_visible_to_read_but_not_to_the_image() {
        let mut patch = BackupPatch::new(sample_image()).unwrap();
        patch.write("recLimit", &[13, 1, 0]).unwrap();
        assert!(patch.is_dirty());
        assert_eq!(patch.read("recLimit").unwrap(), vec![13, 1, 0]);
        // The original image is untouched until build_images runs.
        let original = BackupFile::new(&patch.image[..]).unwrap();
        assert_eq!(original.get_property(0x003c_0373).unwrap().data, vec![0]);
    }

    #[test]
    fn rejects_a_value_of_the_wrong_length() {
        let mut patch = BackupPatch::new(sample_image()).unwrap();
        assert!(matches!(patch.write("recLimit", &[1, 2]), Err(Error::Size { .. })));
    }

    #[test]
    fn rejects_an_unknown_setting() {
        let mut patch = BackupPatch::new(sample_image()).unwrap();
        assert!(matches!(patch.read("nope"), Err(Error::Unknown(_))));
        assert!(matches!(patch.write("nope", &[0]), Err(Error::Unknown(_))));
    }

    #[test]
    fn no_changes_produce_no_images() {
        let patch = BackupPatch::new(sample_image()).unwrap();
        assert!(patch.build_images(true).unwrap().is_empty());
    }

    #[test]
    fn writable_property_needs_a_single_image() {
        let mut patch = BackupPatch::new(sample_image()).unwrap();
        patch.write("recLimit", &[13, 1, 0]).unwrap();
        let images = patch.build_images(false).unwrap();
        assert_eq!(images.len(), 1);

        let result = BackupFile::new(&images[0][..]).unwrap();
        assert_eq!(result.get_property(0x003c_0373).unwrap().data, vec![13]);
        assert_eq!(result.get_property(0x003c_0375).unwrap().data, vec![0]);
        assert_eq!(result.id1().unwrap(), 0);
    }

    #[test]
    fn read_only_property_needs_a_second_restoring_image() {
        let mut patch = BackupPatch::new(sample_image()).unwrap();
        patch.write("palNtscSelector", &[1]).unwrap();
        let images = patch.build_images(true).unwrap();
        assert_eq!(images.len(), 2);

        // First image: read-only bit cleared so the camera accepts the write.
        let first = BackupFile::new(&images[0][..]).unwrap();
        assert_eq!(first.get_property(0x0107_0148).unwrap().attr, 0x00);
        assert_eq!(first.get_property(0x0107_0148).unwrap().data, vec![1]);

        // Second image: original attribute restored, value kept.
        let second = BackupFile::new(&images[1][..]).unwrap();
        assert_eq!(second.get_property(0x0107_0148).unwrap().attr, 0x01);
        assert_eq!(second.get_property(0x0107_0148).unwrap().data, vec![1]);
        assert_eq!(second.id1().unwrap(), 1);
    }

    #[test]
    fn every_generated_image_carries_a_valid_checksum() {
        let mut patch = BackupPatch::new(sample_image()).unwrap();
        patch.write("palNtscSelector", &[1]).unwrap();
        patch.write("recLimit", &[13, 1, 0]).unwrap();
        for image in patch.build_images(true).unwrap() {
            // BackupFile::new verifies the checksum.
            BackupFile::new(&image[..]).expect("checksum must be valid");
        }
    }

    /// A camera property that is not part of the patch, changed after writing.
    fn with_counter_ticked(image: &[u8]) -> Vec<u8> {
        let mut file = BackupFile::new(image.to_vec()).unwrap();
        file.set_property(0x0164_0001, &[7]).unwrap();
        file.update_checksum();
        file.into_inner()
    }

    #[test]
    fn verification_ignores_properties_the_patch_does_not_touch() {
        let mut patch = BackupPatch::new(sample_image()).unwrap();
        patch.write("palNtscSelector", &[1]).unwrap();
        for image in patch.build_images(true).unwrap() {
            assert!(patch.stored(&image, &with_counter_ticked(&image)).unwrap());
        }
    }

    #[test]
    fn verification_notices_a_value_or_attribute_that_did_not_stick() {
        let mut patch = BackupPatch::new(sample_image()).unwrap();
        patch.write("palNtscSelector", &[1]).unwrap();
        let images = patch.build_images(true).unwrap();
        // The original image differs in the value; the first image differs
        // from the second only in the restored read-only bit.
        assert!(!patch.stored(&images[0], patch.original()).unwrap());
        assert!(!patch.stored(&images[1], &images[0]).unwrap());
    }

    #[test]
    fn attributes_cleared_by_a_stopped_write_are_put_back() {
        let mut patch = BackupPatch::new(sample_image()).unwrap();
        patch.write("palNtscSelector", &[1]).unwrap();
        let half_way = &patch.build_images(true).unwrap()[0];

        let (image, changed) = restore_attributes(half_way, patch.original()).unwrap();
        assert_eq!(changed, vec![(0x0107_0148, 0x00, 0x01)]);
        let file = BackupFile::new(&image[..]).unwrap();
        assert_eq!(file.get_property(0x0107_0148).unwrap().attr, 0x01);
        // The value stays as written; only the attribute is put back.
        assert_eq!(file.get_property(0x0107_0148).unwrap().data, vec![1]);

        let (_, nothing) = restore_attributes(&image, patch.original()).unwrap();
        assert!(nothing.is_empty());
    }
}
