//! Minimal reader for `resources.arsc`.
//!
//! Only enough of Android's resource table format is decoded to resolve one
//! resource id (e.g. the `android:icon` reference from a manifest attribute)
//! to the string value(s) it holds across every configuration (density,
//! locale, orientation, …) a package defines. Styles, arrays, plurals and
//! anything beyond simple string/other entries are reported as `Complex`
//! rather than followed further — this is not a general-purpose resource
//! table reader.
//!
//! Every read is bounds-checked, as in [`crate::axml`]: the table comes from
//! an untrusted APK.

use crate::axml::{parse_string_pool, u16le, u32le};
use crate::{Error, Result};

/// `RES_TABLE_TYPE` — the outer chunk of a `resources.arsc` file.
const RES_TABLE_TYPE: u16 = 0x0002;
/// `RES_STRING_POOL_TYPE`, reused here for the table's single global pool.
const RES_STRING_POOL_TYPE: u16 = 0x0001;
/// `RES_TABLE_PACKAGE_TYPE`.
const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
/// `RES_TABLE_TYPE_TYPE` — one configuration's worth of entries for one type.
const RES_TABLE_TYPE_TYPE: u16 = 0x0201;

/// Marks a table slot as holding no entry.
const NO_ENTRY: u32 = 0xffff_ffff;
/// `ResTable_type::FLAG_SPARSE` — entries are a sorted `(index, offset)` list
/// instead of a dense offset array.
const FLAG_SPARSE: u8 = 0x01;
/// `ResTable_entry::FLAG_COMPLEX` — a style/array/plural "bag" entry.
const FLAG_COMPLEX: u16 = 0x0001;
/// `Res_value::TYPE_STRING`.
const TYPE_STRING: u8 = 0x03;

/// One value a resource id resolves to in a single configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// A plain string value, typically a file path such as
    /// `res/drawable/icon.png` or `res/mipmap-anydpi-v26/icon.xml`.
    Str(String),
    /// A style/array/plural entry: not a single string, and not resolved
    /// any further.
    Complex,
    /// A simple entry of some other type this reader does not interpret
    /// (an integer, a color, …).
    Other,
}

/// Resolve `resource_id` to every value it has across all configurations of
/// the package that owns it, in the order their chunks appear.
///
/// Returns an empty vector when the id's package, type or entry is simply not
/// present in the table — which includes every framework reference
/// (`@android:…`, package id `0x01`), since those live in the platform's own
/// resource table, never in an app's `resources.arsc`.
pub fn resolve(data: &[u8], resource_id: u32) -> Result<Vec<Resolved>> {
    let package_id = resource_id >> 24;
    let type_index = (resource_id >> 16) & 0xff;
    let entry_index = resource_id & 0xffff;
    if package_id == 0 || package_id == 0x01 {
        return Ok(Vec::new());
    }

    if u16le(data, 0)? != RES_TABLE_TYPE {
        return Err(Error::Axml("not a resource table"));
    }
    let declared = u32le(data, 4)? as usize;
    let end = declared.min(data.len());

    let mut pos = u16le(data, 2)? as usize;
    let mut global_pool: Option<Vec<String>> = None;
    let mut out = Vec::new();

    while pos.saturating_add(8) <= end {
        let chunk_type = u16le(data, pos)?;
        let chunk_size = u32le(data, pos + 4)? as usize;
        if chunk_size < 8 {
            return Err(Error::Axml("chunk size too small"));
        }
        let chunk_end = pos.checked_add(chunk_size).ok_or(Error::Axml("chunk size overflow"))?;
        if chunk_end > end {
            return Err(Error::Axml("chunk exceeds document"));
        }
        let chunk = &data[pos..chunk_end];
        match chunk_type {
            RES_STRING_POOL_TYPE if global_pool.is_none() => {
                global_pool = Some(parse_string_pool(chunk)?);
            }
            RES_TABLE_PACKAGE_TYPE => {
                if let Some(pool) = &global_pool {
                    resolve_package(chunk, package_id, type_index, entry_index, pool, &mut out)?;
                }
            }
            _ => {}
        }
        pos = chunk_end;
    }
    Ok(out)
}

/// Scan one `ResTable_package` chunk for `ResTable_type` sub-chunks matching
/// `type_index`, collecting `entry_index`'s value from each.
fn resolve_package(
    chunk: &[u8],
    package_id: u32,
    type_index: u32,
    entry_index: u32,
    global_pool: &[String],
    out: &mut Vec<Resolved>,
) -> Result<()> {
    // The package id occupies the low byte of a 4-byte field at offset 8.
    if u32le(chunk, 8)? & 0xff != package_id {
        return Ok(());
    }
    let header_size = u16le(chunk, 2)? as usize;
    let mut pos = header_size;
    while pos.saturating_add(8) <= chunk.len() {
        let sub_type = u16le(chunk, pos)?;
        let sub_size = u32le(chunk, pos + 4)? as usize;
        if sub_size < 8 {
            return Err(Error::Axml("chunk size too small"));
        }
        let sub_end = pos.checked_add(sub_size).ok_or(Error::Axml("chunk size overflow"))?;
        if sub_end > chunk.len() {
            return Err(Error::Axml("chunk exceeds package"));
        }
        if sub_type == RES_TABLE_TYPE_TYPE {
            let sub = &chunk[pos..sub_end];
            if u8_at(sub, 8)? as u32 == type_index
                && let Some(resolved) = resolve_type(sub, entry_index, global_pool)?
            {
                out.push(resolved);
            }
        }
        pos = sub_end;
    }
    Ok(())
}

/// Resolve `entry_index` within one `ResTable_type` chunk, if present.
fn resolve_type(
    chunk: &[u8],
    entry_index: u32,
    global_pool: &[String],
) -> Result<Option<Resolved>> {
    let header_size = u16le(chunk, 2)? as usize;
    let flags = u8_at(chunk, 9)?;
    let entry_count = u32le(chunk, 12)?;
    let entries_start = u32le(chunk, 16)? as usize;

    let offset = if flags & FLAG_SPARSE != 0 {
        // A sorted `(u16 index, u16 offset_in_dwords)` list.
        let mut found = None;
        for i in 0..entry_count as usize {
            let at = header_size + i * 4;
            if u16le(chunk, at)? as u32 == entry_index {
                found = Some(u16le(chunk, at + 2)? as usize * 4);
                break;
            }
        }
        found
    } else {
        if entry_index >= entry_count {
            return Ok(None);
        }
        let at = header_size + entry_index as usize * 4;
        match u32le(chunk, at)? {
            NO_ENTRY => None,
            rel => Some(rel as usize),
        }
    };
    let Some(offset) = offset else { return Ok(None) };

    let entry = entries_start.checked_add(offset).ok_or(Error::Axml("entry offset overflow"))?;
    let entry_flags = u16le(chunk, entry + 2)?;
    if entry_flags & FLAG_COMPLEX != 0 {
        return Ok(Some(Resolved::Complex));
    }
    // A simple `ResTable_entry` is 8 bytes, immediately followed by one
    // `Res_value`: size(u16) res0(u8) dataType(u8) data(u32).
    let value = entry + 8;
    let data_type = *chunk.get(value + 3).ok_or(Error::Axml("truncated resource entry"))?;
    let data = u32le(chunk, value + 4)?;
    Ok(Some(if data_type == TYPE_STRING {
        global_pool.get(data as usize).cloned().map(Resolved::Str).unwrap_or(Resolved::Other)
    } else {
        Resolved::Other
    }))
}

/// Bounds-checked single byte.
fn u8_at(data: &[u8], off: usize) -> Result<u8> {
    data.get(off).copied().ok_or(Error::Axml("truncated resource table"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Build a minimal single-package `resources.arsc` (package id `0x7f`,
    /// matching every real app) with one string-typed entry at
    /// `(type_index, entry_index)`, optionally sparse-encoded.
    pub(crate) fn table(type_index: u8, entry_index: u16, value: &str, sparse: bool) -> Vec<u8> {
        // Global string pool: just the one value string, UTF-8.
        let mut pool_strings = Vec::new();
        let mut pool_data = Vec::new();
        pool_data.extend_from_slice(&(value.len() as u8).to_le_bytes());
        pool_data.push(value.len() as u8); // utf16 len byte, unused by the reader
        pool_data.extend_from_slice(value.as_bytes());
        pool_data.push(0);
        pool_strings.push(0u32.to_le_bytes());
        let pool_header_size = 28u16;
        let strings_start = pool_header_size as u32 + 4; // one offset entry
        let mut pool = Vec::new();
        pool.extend_from_slice(&RES_STRING_POOL_TYPE.to_le_bytes());
        pool.extend_from_slice(&pool_header_size.to_le_bytes());
        let pool_size_pos = pool.len();
        pool.extend_from_slice(&0u32.to_le_bytes()); // size, patched below
        pool.extend_from_slice(&1u32.to_le_bytes()); // stringCount
        pool.extend_from_slice(&0u32.to_le_bytes()); // styleCount
        pool.extend_from_slice(&(1u32 << 8).to_le_bytes()); // UTF8_FLAG
        pool.extend_from_slice(&strings_start.to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes()); // stylesStart
        pool.extend_from_slice(&pool_strings[0]);
        pool.extend_from_slice(&pool_data);
        while pool.len() % 4 != 0 {
            pool.push(0);
        }
        let pool_size = (pool.len() as u32).to_le_bytes();
        pool[pool_size_pos..pool_size_pos + 4].copy_from_slice(&pool_size);

        // One ResTable_type chunk holding a single simple string entry.
        let type_header_size = 0x4cu16; // base(8) + id/flags/reserved(4) + entryCount(4) + entriesStart(4) + config(64)
        let entry = {
            let mut e = Vec::new();
            e.extend_from_slice(&8u16.to_le_bytes()); // ResTable_entry size
            e.extend_from_slice(&0u16.to_le_bytes()); // flags: simple
            e.extend_from_slice(&0u32.to_le_bytes()); // key, unused
            e.extend_from_slice(&8u16.to_le_bytes()); // Res_value size
            e.push(0); // res0
            e.push(TYPE_STRING);
            e.extend_from_slice(&0u32.to_le_bytes()); // index into global pool
            e
        };
        let offsets: Vec<u8> = if sparse {
            let mut o = Vec::new();
            o.extend_from_slice(&entry_index.to_le_bytes());
            o.extend_from_slice(&0u16.to_le_bytes()); // offset 0 dwords in
            o
        } else {
            let mut o = Vec::new();
            for i in 0..=entry_index {
                o.extend_from_slice(&(if i == entry_index { 0 } else { NO_ENTRY }).to_le_bytes());
            }
            o
        };
        let entries_start = type_header_size as u32 + offsets.len() as u32;
        let mut ty = Vec::new();
        ty.extend_from_slice(&RES_TABLE_TYPE_TYPE.to_le_bytes());
        ty.extend_from_slice(&type_header_size.to_le_bytes());
        let ty_size_pos = ty.len();
        ty.extend_from_slice(&0u32.to_le_bytes()); // size, patched below
        ty.push(type_index);
        ty.push(if sparse { FLAG_SPARSE } else { 0 });
        ty.extend_from_slice(&0u16.to_le_bytes()); // reserved
        let entry_count = if sparse { 1 } else { entry_index as u32 + 1 };
        ty.extend_from_slice(&entry_count.to_le_bytes());
        ty.extend_from_slice(&entries_start.to_le_bytes());
        ty.resize(type_header_size as usize, 0); // zeroed ResTable_config; its
        // contents are never read, since `resolve_type` trusts `entries_start`.
        ty.extend_from_slice(&offsets);
        ty.extend_from_slice(&entry);
        while ty.len() % 4 != 0 {
            ty.push(0);
        }
        let ty_size = (ty.len() as u32).to_le_bytes();
        ty[ty_size_pos..ty_size_pos + 4].copy_from_slice(&ty_size);

        // The package: id 0x7f, empty type/key string pools right after the
        // fixed header (neither is read by `resolve`, but their chunk
        // headers must still parse as *something* harmless, so they are
        // omitted entirely and the type chunk follows the header directly).
        let package_header_size = 0x120u16; // matches AOSP's ResTable_package
        let mut package = Vec::new();
        package.extend_from_slice(&RES_TABLE_PACKAGE_TYPE.to_le_bytes());
        package.extend_from_slice(&package_header_size.to_le_bytes());
        let package_size_pos = package.len();
        package.extend_from_slice(&0u32.to_le_bytes()); // size, patched below
        package.extend_from_slice(&0x7fu32.to_le_bytes()); // id
        package.resize(package_header_size as usize, 0);
        package.extend_from_slice(&ty);
        let package_size = (package.len() as u32).to_le_bytes();
        package[package_size_pos..package_size_pos + 4].copy_from_slice(&package_size);

        let header_size = 12u16;
        let mut buf = Vec::new();
        buf.extend_from_slice(&RES_TABLE_TYPE.to_le_bytes());
        buf.extend_from_slice(&header_size.to_le_bytes());
        let size_pos = buf.len();
        buf.extend_from_slice(&0u32.to_le_bytes()); // size, patched below
        buf.extend_from_slice(&1u32.to_le_bytes()); // packageCount
        buf.extend_from_slice(&pool);
        buf.extend_from_slice(&package);
        let size = (buf.len() as u32).to_le_bytes();
        buf[size_pos..size_pos + 4].copy_from_slice(&size);
        buf
    }

    #[test]
    fn resolves_a_string_entry() {
        let id = 0x7f02_0001; // package 0x7f, type 2, entry 1
        let data = table(2, 1, "res/drawable/icon.xml", false);
        assert_eq!(
            resolve(&data, id).unwrap(),
            vec![Resolved::Str("res/drawable/icon.xml".into())]
        );
    }

    #[test]
    fn resolves_a_sparse_entry() {
        let id = 0x7f02_0003;
        let data = table(2, 3, "res/mipmap-anydpi-v26/icon.xml", true);
        assert_eq!(
            resolve(&data, id).unwrap(),
            vec![Resolved::Str("res/mipmap-anydpi-v26/icon.xml".into())]
        );
    }

    #[test]
    fn an_absent_entry_resolves_to_nothing() {
        let data = table(2, 1, "res/drawable/icon.xml", false);
        assert_eq!(resolve(&data, 0x7f02_0002).unwrap(), Vec::new());
    }

    #[test]
    fn a_different_package_resolves_to_nothing() {
        let data = table(2, 1, "res/drawable/icon.xml", false);
        assert_eq!(resolve(&data, 0x8002_0001).unwrap(), Vec::new());
    }

    #[test]
    fn framework_references_are_never_looked_up() {
        let data = table(2, 1, "res/drawable/icon.xml", false);
        assert_eq!(resolve(&data, 0x0102_0001).unwrap(), Vec::new());
    }
}
