//! # pmca-apk
//!
//! Reads the metadata the toolkit needs out of an Android APK: the package
//! name, version and minimum SDK level, plus whether the archive carries a
//! v1 (JAR) signature.
//!
//! This is a Rust port of `pmca/apk`, which relied on `axmlparserpy` and
//! `asn1crypto`. An APK is untrusted input — it is downloaded from a third
//! party and handed straight to a camera — so the decoder here validates every
//! offset ([`axml`]) and caps how much data it will decompress.
//!
//! [`verify_signature`] checks the v1 signature as Android does before an
//! install, so the certificate it reports is the one that signed the content.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod arsc;
pub mod axml;
mod signature;

pub use signature::{Signature, verify_signature};

use std::io::Read;

/// Path of the manifest inside every APK.
const MANIFEST_PATH: &str = "AndroidManifest.xml";
/// Path of the resource table inside every APK that has one.
const RESOURCES_PATH: &str = "resources.arsc";

/// Upper bound on the decompressed manifest, guarding against a zip bomb.
const MAX_MANIFEST_SIZE: u64 = 4 * 1024 * 1024;
/// Upper bound on the decompressed resource table.
const MAX_RESOURCES_SIZE: u64 = 16 * 1024 * 1024;

/// Errors produced while inspecting an APK.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file is not a readable ZIP archive.
    #[error("invalid apk archive: {0}")]
    Zip(String),
    /// The archive has no `AndroidManifest.xml`.
    #[error("apk contains no AndroidManifest.xml")]
    NoManifest,
    /// The binary manifest could not be decoded.
    #[error("invalid AndroidManifest.xml: {0}")]
    Axml(&'static str),
    /// The manifest decoded but lacks the `<manifest package="…">` attribute.
    #[error("AndroidManifest.xml declares no package name")]
    NoPackage,
    /// Reading the archive failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Convenience alias.
pub type Result<T> = std::result::Result<T, Error>;

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::Zip(e.to_string())
    }
}

/// The metadata of an APK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkInfo {
    /// Application package name, e.g. `com.github.ma1co.pmcademo.app`.
    pub package: String,
    /// `android:versionCode`, if declared.
    pub version_code: Option<u32>,
    /// `android:versionName`, if declared.
    pub version_name: Option<String>,
    /// `<uses-sdk android:minSdkVersion>`, if declared.
    pub min_sdk_version: Option<u32>,
    /// Whether the archive contains a v1 (JAR) signature block.
    pub signed: bool,
}

/// Read the metadata of a complete APK file.
pub fn read(data: &[u8]) -> Result<ApkInfo> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data))?;

    let signed = archive.file_names().any(|n| n.is_ok_and(|n| is_signature_block(&n)));

    let mut manifest = Vec::new();
    match archive.by_name(MANIFEST_PATH) {
        Ok(entry) => {
            entry.take(MAX_MANIFEST_SIZE).read_to_end(&mut manifest)?;
        }
        Err(zip::result::ZipError::FileNotFound) => return Err(Error::NoManifest),
        Err(e) => return Err(e.into()),
    }

    let mut info = read_manifest(&manifest)?;
    info.signed = signed;
    Ok(info)
}

/// Upper bound on everything [`check_archive`] decompresses.
const MAX_ARCHIVE_CHECK_SIZE: u64 = 512 * 1024 * 1024;

/// Decompress every entry, so the zip CRC of each one is checked.
pub fn check_archive(data: &[u8]) -> Result<()> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data))?;
    let mut budget = MAX_ARCHIVE_CHECK_SIZE;
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let read = std::io::copy(&mut entry.take(budget + 1), &mut std::io::sink())?;
        budget = budget
            .checked_sub(read)
            .ok_or_else(|| Error::Zip("archive decompresses beyond the check limit".into()))?;
    }
    Ok(())
}

/// Read the metadata out of an already-extracted binary `AndroidManifest.xml`.
pub fn read_manifest(manifest: &[u8]) -> Result<ApkInfo> {
    let elements = axml::parse(manifest)?;
    let root = elements
        .iter()
        .find(|e| e.name == "manifest")
        .ok_or(Error::Axml("no <manifest> element"))?;

    let package = root
        .attr("package")
        .and_then(axml::Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(Error::NoPackage)?
        .to_string();

    Ok(ApkInfo {
        package,
        version_code: root.attr("versionCode").and_then(axml::Value::as_int),
        version_name: root.attr("versionName").and_then(axml::Value::as_str).map(str::to_string),
        min_sdk_version: elements
            .iter()
            .find(|e| e.name == "uses-sdk")
            .and_then(|e| e.attr("minSdkVersion"))
            .and_then(axml::Value::as_int),
        signed: false,
    })
}

/// A `META-INF/*.RSA|DSA|EC` entry marks a v1-signed archive.
fn is_signature_block(name: &str) -> bool {
    name.starts_with("META-INF/")
        && (name.ends_with(".RSA") || name.ends_with(".DSA") || name.ends_with(".EC"))
}

/// How risky an APK's launcher icon is, from [`read_icon_risk`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconRisk {
    /// Every launcher icon that could be checked resolves to a bitmap
    /// (`.png`, including nine-patch `.9.png`), or the manifest declares no
    /// custom icon at all.
    Ok,
    /// At least one launcher icon is confirmed to be something other than a
    /// bitmap, listed by its resolved path in the archive.
    NonBitmap(Vec<String>),
    /// At least one icon reference could not be resolved — no
    /// `resources.arsc`, a style/array/plural entry rather than a plain
    /// value, or the id is simply missing from the table — and none of the
    /// others were confirmed non-bitmap. The APK may well be fine; this only
    /// means the check could not rule out a problem.
    Unresolved,
}

/// Classify the risk of Sony's `ScalarALauncher` boot-loop bug
/// (`ma1co/Sony-PMCA-RE#760`): the launcher casts every launcher icon
/// straight to `BitmapDrawable` without checking its type, so an app whose
/// `android:icon` is a vector, shape or layer-list drawable crashes the
/// launcher on every boot. No USB mode comes up before the crash, so the
/// camera is stuck in a boot loop nothing here can reach any more.
///
/// Every `android:icon` on `<application>` and each `<activity>` is checked,
/// since any of them may end up as a launcher entry. A reference into the
/// Android framework (`@android:…`) is never risky — it lives in the
/// platform's own resource table, not the app's — and is skipped.
pub fn read_icon_risk(data: &[u8]) -> Result<IconRisk> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data))?;

    let mut manifest = Vec::new();
    match archive.by_name(MANIFEST_PATH) {
        Ok(entry) => {
            entry.take(MAX_MANIFEST_SIZE).read_to_end(&mut manifest)?;
        }
        Err(zip::result::ZipError::FileNotFound) => return Err(Error::NoManifest),
        Err(e) => return Err(e.into()),
    }
    let elements = axml::parse(&manifest)?;

    let icon_refs: Vec<u32> = elements
        .iter()
        .filter(|e| e.name == "application" || e.name == "activity")
        .filter_map(|e| e.attr("icon"))
        .filter_map(axml::Value::as_reference)
        .filter(|id| id >> 24 != 0x01)
        .collect();
    if icon_refs.is_empty() {
        return Ok(IconRisk::Ok);
    }

    let mut resources = Vec::new();
    match archive.by_name(RESOURCES_PATH) {
        Ok(entry) => {
            entry.take(MAX_RESOURCES_SIZE).read_to_end(&mut resources)?;
        }
        // No resource table at all: every reference is unresolvable, but that
        // is not by itself evidence of a non-bitmap icon.
        Err(zip::result::ZipError::FileNotFound) => return Ok(IconRisk::Unresolved),
        Err(e) => return Err(e.into()),
    }

    let mut non_bitmap = Vec::new();
    let mut unresolved = false;
    for id in icon_refs {
        let Ok(values) = arsc::resolve(&resources, id) else {
            unresolved = true;
            continue;
        };
        if values.is_empty() {
            unresolved = true;
        }
        for value in values {
            match value {
                arsc::Resolved::Str(path) if is_bitmap_path(&path) => {}
                arsc::Resolved::Str(path) => non_bitmap.push(path),
                arsc::Resolved::Complex | arsc::Resolved::Other => unresolved = true,
            }
        }
    }

    if !non_bitmap.is_empty() {
        non_bitmap.sort();
        non_bitmap.dedup();
        return Ok(IconRisk::NonBitmap(non_bitmap));
    }
    Ok(if unresolved { IconRisk::Unresolved } else { IconRisk::Ok })
}

/// Whether a resolved drawable path is a bitmap Sony's launcher can show,
/// rather than a vector/shape/layer-list drawable that crashes it.
fn is_bitmap_path(path: &str) -> bool {
    path.rsplit('.').next().is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

/// Upper bound on a signature block; real ones are a few kilobytes.
const MAX_SIGNATURE_SIZE: u64 = 1024 * 1024;

/// Just enough DER to walk a PKCS#7 `SignedData` and an X.509 certificate.
mod der {
    /// One DER element.
    pub(crate) struct Element<'a> {
        pub(crate) tag: u8,
        /// Header and content together.
        pub(crate) whole: &'a [u8],
        pub(crate) content: &'a [u8],
        /// What follows the element.
        pub(crate) rest: &'a [u8],
    }

    pub(crate) fn element(input: &[u8]) -> Option<Element<'_>> {
        let (&tag, rest) = input.split_first()?;
        let (&first, rest) = rest.split_first()?;
        let (len, rest) = if first < 0x80 {
            (usize::from(first), rest)
        } else {
            // Indefinite (0x80) and lengths beyond 4 bytes are not DER here.
            let count = usize::from(first & 0x7f);
            if count == 0 || count > 4 || rest.len() < count {
                return None;
            }
            let len = rest[..count].iter().fold(0usize, |acc, &b| (acc << 8) | usize::from(b));
            (len, &rest[count..])
        };
        if rest.len() < len {
            return None;
        }
        let header = input.len() - rest.len();
        Some(Element {
            tag,
            whole: &input[..header + len],
            content: &rest[..len],
            rest: &rest[len..],
        })
    }

    /// The content of an element with `tag`, and what follows it.
    pub(crate) fn expect(input: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
        let found = element(input)?;
        (found.tag == tag).then_some((found.content, found.rest))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_short_and_long_lengths() {
            let long = [&[0x04, 0x81, 0x80][..], &[7; 0x80], &[0x05, 0x00]].concat();
            let found = element(&long).unwrap();
            assert_eq!((found.tag, found.content.len(), found.rest), (0x04, 0x80, &[5, 0][..]));
            assert_eq!(found.whole.len(), 0x83);
            assert_eq!(expect(&[0x02, 0x01, 0x09], 0x02), Some((&[9][..], &[][..])));
        }

        #[test]
        fn refuses_what_is_not_der() {
            assert!(element(&[]).is_none());
            assert!(element(&[0x30, 0x05, 0x01]).is_none());
            assert!(element(&[0x30, 0x80, 0x00, 0x00]).is_none());
            assert!(expect(&[0x02, 0x01, 0x09], 0x04).is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_metadata_from_a_manifest() {
        let info = read_manifest(&axml::tests::sample(false)).unwrap();
        assert_eq!(info.package, "com.example.app");
        assert_eq!(info.version_code, Some(42));
        assert_eq!(info.version_name.as_deref(), Some("1.2.3"));
        assert_eq!(info.min_sdk_version, Some(10));
        assert!(!info.signed);
    }

    #[test]
    fn a_garbage_manifest_is_rejected() {
        assert!(read_manifest(b"not xml at all").is_err());
    }

    #[test]
    fn a_non_zip_file_is_rejected() {
        assert!(matches!(read(b"PK-not-really"), Err(Error::Zip(_))));
    }

    #[test]
    fn signature_blocks_are_recognized() {
        assert!(is_signature_block("META-INF/CERT.RSA"));
        assert!(is_signature_block("META-INF/CERT.EC"));
        assert!(!is_signature_block("META-INF/MANIFEST.MF"));
        assert!(!is_signature_block("res/CERT.RSA"));
    }

    /// A single `<application icon="@7f020001">` start element, flat (no
    /// parent `<manifest>` needed: `read_icon_risk` only filters by name).
    fn manifest_with_icon_ref(id: u32) -> Vec<u8> {
        let strings = ["application", "icon"];
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for s in strings {
            offsets.push(data.len() as u32);
            data.push(s.len() as u8);
            data.push(s.len() as u8);
            data.extend_from_slice(s.as_bytes());
            data.push(0);
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
        let header_size = 28usize;
        let strings_start = header_size + offsets.len() * 4;
        let pool_size = strings_start + data.len();
        let mut pool = Vec::new();
        pool.extend_from_slice(&1u16.to_le_bytes()); // RES_STRING_POOL_TYPE
        pool.extend_from_slice(&(header_size as u16).to_le_bytes());
        pool.extend_from_slice(&(pool_size as u32).to_le_bytes());
        pool.extend_from_slice(&(offsets.len() as u32).to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes()); // styleCount
        pool.extend_from_slice(&(1u32 << 8).to_le_bytes()); // UTF8_FLAG
        pool.extend_from_slice(&(strings_start as u32).to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes()); // stylesStart
        for o in &offsets {
            pool.extend_from_slice(&o.to_le_bytes());
        }
        pool.extend_from_slice(&data);

        let attr_size = 20usize;
        let elem_size = 16 + 20 + attr_size;
        let mut elem = Vec::new();
        elem.extend_from_slice(&0x0102u16.to_le_bytes()); // RES_XML_START_ELEMENT_TYPE
        elem.extend_from_slice(&16u16.to_le_bytes());
        elem.extend_from_slice(&(elem_size as u32).to_le_bytes());
        elem.extend_from_slice(&1u32.to_le_bytes()); // lineNumber
        elem.extend_from_slice(&0xffff_ffffu32.to_le_bytes()); // comment
        elem.extend_from_slice(&0xffff_ffffu32.to_le_bytes()); // ns
        elem.extend_from_slice(&0u32.to_le_bytes()); // name index: "application"
        elem.extend_from_slice(&20u16.to_le_bytes()); // attributeStart
        elem.extend_from_slice(&(attr_size as u16).to_le_bytes());
        elem.extend_from_slice(&1u16.to_le_bytes()); // attributeCount
        elem.extend_from_slice(&0u16.to_le_bytes());
        elem.extend_from_slice(&0u16.to_le_bytes());
        elem.extend_from_slice(&0u16.to_le_bytes());
        elem.extend_from_slice(&0xffff_ffffu32.to_le_bytes()); // attr ns
        elem.extend_from_slice(&1u32.to_le_bytes()); // attr name index: "icon"
        elem.extend_from_slice(&0xffff_ffffu32.to_le_bytes()); // rawValue
        elem.extend_from_slice(&8u16.to_le_bytes()); // Res_value size
        elem.push(0); // res0
        elem.push(0x01); // TYPE_REFERENCE
        elem.extend_from_slice(&id.to_le_bytes());

        let total = 8 + pool.len() + elem.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&0x0003u16.to_le_bytes()); // RES_XML_TYPE
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&pool);
        out.extend_from_slice(&elem);
        out
    }

    fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    /// Resource id `0x7f02_0001`: package `0x7f` (every real app), type index
    /// 2, entry 1 — matches [`arsc::tests::table`]'s fixture.
    const ICON_ID: u32 = 0x7f02_0001;

    #[test]
    fn no_custom_icon_is_not_a_risk() {
        let manifest = axml::tests::sample(false);
        let apk = zip(&[("AndroidManifest.xml", &manifest)]);
        assert_eq!(read_icon_risk(&apk).unwrap(), IconRisk::Ok);
    }

    #[test]
    fn a_png_icon_is_not_a_risk() {
        let manifest = manifest_with_icon_ref(ICON_ID);
        let resources = arsc::tests::table(2, 1, "res/drawable/icon.png", false);
        let apk = zip(&[("AndroidManifest.xml", &manifest), ("resources.arsc", &resources)]);
        assert_eq!(read_icon_risk(&apk).unwrap(), IconRisk::Ok);
    }

    #[test]
    fn an_xml_icon_is_flagged() {
        let manifest = manifest_with_icon_ref(ICON_ID);
        let resources = arsc::tests::table(2, 1, "res/drawable/icon.xml", false);
        let apk = zip(&[("AndroidManifest.xml", &manifest), ("resources.arsc", &resources)]);
        assert_eq!(
            read_icon_risk(&apk).unwrap(),
            IconRisk::NonBitmap(vec!["res/drawable/icon.xml".to_string()])
        );
    }

    #[test]
    fn a_framework_icon_is_never_flagged() {
        // Package 0x01: the Android platform's own resources, never the app's.
        let manifest = manifest_with_icon_ref(0x0102_0001);
        let apk = zip(&[("AndroidManifest.xml", &manifest)]);
        assert_eq!(read_icon_risk(&apk).unwrap(), IconRisk::Ok);
    }

    #[test]
    fn a_missing_resource_table_is_unresolved_not_risky() {
        let manifest = manifest_with_icon_ref(ICON_ID);
        let apk = zip(&[("AndroidManifest.xml", &manifest)]);
        assert_eq!(read_icon_risk(&apk).unwrap(), IconRisk::Unresolved);
    }

    #[test]
    fn an_id_missing_from_the_table_is_unresolved() {
        let manifest = manifest_with_icon_ref(ICON_ID);
        // The table only defines (2, 1); nothing resolves the reference.
        let resources = arsc::tests::table(2, 5, "res/drawable/other.png", false);
        let apk = zip(&[("AndroidManifest.xml", &manifest), ("resources.arsc", &resources)]);
        assert_eq!(read_icon_risk(&apk).unwrap(), IconRisk::Unresolved);
    }
}
