//! Sony's remote-control PTP extension ("SDIO"), as far as reading the
//! camera's settings file needs it.
//!
//! Newer Sony bodies hand out the file that MENU › Setup › Save/Load Settings
//! writes to a card (`CAMSETnn.DAT`) over PTP as well: setting the property
//! `SettingsSaveEnable` (`0xD271`) to 1 makes the camera prepare it, and the
//! file is then read like a picture, through GetObjectInfo/GetObject on the
//! fixed object handle `0xFFFFC004`. The operation and property codes are the
//! ones public PTP dissectors list (Wireshark's `packet-usb-ptp.h`,
//! libgphoto2); the settings-file sequence was reported working on an a7R V.
//!
//! Everything here is written against [`PtpCommands`], so it runs over the bulk
//! transport and over Windows' WPD alike. Nothing here writes a setting of the
//! camera: the only property set is the request to prepare the file.

use std::time::{Duration, Instant};

use crate::mtp::{PtpCommands, ptp};
use crate::sony::MtpDeviceInfo;
use crate::{Error, Result};

/// Operation codes.
pub mod op {
    /// SDIO_Connect, three phases.
    pub const SDIO_CONNECT: u16 = 0x9201;
    /// SDIO_GetExtDeviceInfo: the protocol version and the property codes.
    pub const SDIO_GET_EXT_DEVICE_INFO: u16 = 0x9202;
    /// SDIO_SetExtDevicePropValue.
    pub const SDIO_SET_EXT_DEVICE_PROP_VALUE: u16 = 0x9205;
    /// SDIO_GetAllExtDevicePropInfo: every property with type and value.
    pub const SDIO_GET_ALL_EXT_DEVICE_PROP_INFO: u16 = 0x9209;
    /// GetObjectInfo.
    pub const GET_OBJECT_INFO: u16 = 0x1008;
    /// GetObject.
    pub const GET_OBJECT: u16 = 0x1009;
}

/// Property codes.
pub mod prop {
    /// SettingsSaveEnable: 1 asks the camera to prepare its settings file.
    pub const SETTINGS_SAVE_ENABLE: u16 = 0xD271;
    /// SettingsReadEnable: the camera takes a settings file (not used here).
    pub const SETTINGS_READ_ENABLE: u16 = 0xD272;
    /// SettingsSaveReadState.
    pub const SETTINGS_SAVE_READ_STATE: u16 = 0xD273;
}

/// The object handle under which the prepared settings file is read.
pub const SETTINGS_OBJECT: u32 = 0xFFFF_C004;

/// Protocol versions asked for in SDIO_GetExtDeviceInfo, newest first.
const VERSIONS: [u32; 2] = [0x012C, 0x00C8];

/// How long the camera may take to prepare the settings file.
const PREPARE_WAIT: Duration = Duration::from_secs(10);

/// How often it is asked meanwhile.
const PREPARE_POLL: Duration = Duration::from_millis(300);

/// Whether the device info lists Sony's remote-control connect operation.
#[must_use]
pub fn offers_remote(info: &MtpDeviceInfo) -> bool {
    info.operations_supported.contains(&op::SDIO_CONNECT)
}

/// What SDIO_GetExtDeviceInfo answered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtDeviceInfo {
    /// The protocol version the camera speaks.
    pub version: u16,
    /// Property codes, both lists the camera sends.
    pub properties: Vec<u16>,
}

/// One property as SDIO_GetAllExtDevicePropInfo describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropInfo {
    /// The property code.
    pub code: u16,
    /// The PTP data type (`0x0004` is u16, `0xFFFF` a string).
    pub data_type: u16,
    /// 1 when the property can be set.
    pub get_set: u8,
    /// Sony's "enabled" byte.
    pub enabled: u8,
    /// The current value, little-endian as sent.
    pub current: Vec<u8>,
    /// The values the camera takes, for an enumeration; empty otherwise.
    pub values: Vec<Vec<u8>>,
}

impl PropInfo {
    /// The current value as a number, for the integer types.
    #[must_use]
    pub fn value(&self) -> Option<u64> {
        if self.current.is_empty() || self.current.len() > 8 {
            return None;
        }
        let mut bytes = [0u8; 8];
        bytes[..self.current.len()].copy_from_slice(&self.current);
        Some(u64::from_le_bytes(bytes))
    }
}

/// The parts of a PTP ObjectInfo the settings file needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectInfo {
    /// The object format code.
    pub format: u16,
    /// Size in bytes.
    pub size: u32,
    /// The file name the camera gives it.
    pub file_name: String,
}

fn check(code: u16, what: &'static str) -> Result<()> {
    match code {
        ptp::RC_OK => Ok(()),
        ptp::RC_OPERATION_NOT_SUPPORTED
        | ptp::RC_PARAMETER_NOT_SUPPORTED
        | ptp::RC_DEVICE_PROP_NOT_SUPPORTED => Err(Error::Unsupported),
        _ => Err(Error::Protocol(what)),
    }
}

/// One phase (1, 2 or 3) of SDIO_Connect.
pub fn connect<D: PtpCommands + ?Sized>(dev: &mut D, phase: u32) -> Result<u16> {
    let (code, _) = dev.send_read_command_opt(op::SDIO_CONNECT, &[phase, 0, 0])?;
    Ok(code)
}

/// SDIO_GetExtDeviceInfo, trying the newer protocol version first. Returns the
/// raw answer as well, for a probe to keep.
pub fn ext_device_info<D: PtpCommands + ?Sized>(dev: &mut D) -> Result<(ExtDeviceInfo, Vec<u8>)> {
    let mut last = Error::Unsupported;
    for version in VERSIONS {
        let (code, data) = dev.send_read_command_opt(op::SDIO_GET_EXT_DEVICE_INFO, &[version])?;
        match check(code, "SDIO_GetExtDeviceInfo failed") {
            Ok(()) => return Ok((parse_ext_device_info(&data)?, data)),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The raw answer of SDIO_GetAllExtDevicePropInfo.
pub fn all_prop_info_raw<D: PtpCommands + ?Sized>(dev: &mut D) -> Result<Vec<u8>> {
    let (code, data) = dev.send_read_command_opt(op::SDIO_GET_ALL_EXT_DEVICE_PROP_INFO, &[])?;
    check(code, "SDIO_GetAllExtDevicePropInfo failed")?;
    Ok(data)
}

/// Set property `code` to `value`, sent in the size of `data_type`.
pub fn set_prop<D: PtpCommands + ?Sized>(
    dev: &mut D,
    code: u16,
    data_type: u16,
    value: u64,
) -> Result<()> {
    let size = scalar_size(data_type).ok_or(Error::Protocol("property is no integer"))?;
    let data = value.to_le_bytes()[..size].to_vec();
    let rc =
        dev.send_write_command(op::SDIO_SET_EXT_DEVICE_PROP_VALUE, &[u32::from(code)], &data)?;
    check(rc, "SDIO_SetExtDevicePropValue failed")
}

/// GetObjectInfo on `handle`, with the raw dataset.
pub fn object_info<D: PtpCommands + ?Sized>(
    dev: &mut D,
    handle: u32,
) -> Result<(ObjectInfo, Vec<u8>)> {
    let (code, data) = dev.send_read_command_opt(op::GET_OBJECT_INFO, &[handle])?;
    check(code, "GetObjectInfo failed")?;
    Ok((parse_object_info(&data)?, data))
}

/// GetObject on `handle`.
pub fn object<D: PtpCommands + ?Sized>(dev: &mut D, handle: u32) -> Result<Vec<u8>> {
    let (code, data) = dev.send_read_command(op::GET_OBJECT, &[handle])?;
    check(code, "GetObject failed")?;
    Ok(data)
}

/// Read the camera's settings file, the one Save/Load Settings writes to a
/// card. The camera has to be in its "PC Remote" USB mode; a camera that does
/// not offer the file answers [`Error::Unsupported`].
pub fn read_settings<D: PtpCommands + ?Sized>(dev: &mut D) -> Result<Vec<u8>> {
    open_remote(dev)?;
    // Measured on an ILCE-7CR: u8. The description says so where it can be read.
    let data_type = all_prop_info_raw(dev)
        .ok()
        .and_then(|raw| parse_all_prop_info(&raw).ok())
        .and_then(|props| props.into_iter().find(|p| p.code == prop::SETTINGS_SAVE_ENABLE))
        .map_or(0x0002, |p| p.data_type);
    fetch_settings(dev, data_type)
}

/// The three phases of SDIO_Connect, on a camera that hands out its settings
/// file. After this, properties can be read and set and the file fetched.
pub fn open_remote<D: PtpCommands + ?Sized>(dev: &mut D) -> Result<ExtDeviceInfo> {
    for phase in [1, 2] {
        check(connect(dev, phase)?, "SDIO_Connect failed")?;
    }
    let (ext, _) = ext_device_info(dev)?;
    if !ext.properties.contains(&prop::SETTINGS_SAVE_ENABLE) {
        return Err(Error::Unsupported);
    }
    check(connect(dev, 3)?, "SDIO_Connect failed")?;
    Ok(ext)
}

/// Ask an opened camera for its settings file as it is now, and read it.
/// `data_type` is that of `SettingsSaveEnable`. Can be repeated.
pub fn fetch_settings<D: PtpCommands + ?Sized>(dev: &mut D, data_type: u16) -> Result<Vec<u8>> {
    set_prop(dev, prop::SETTINGS_SAVE_ENABLE, data_type, 1)?;
    let start = Instant::now();
    loop {
        match object_info(dev, SETTINGS_OBJECT) {
            Ok(_) => break,
            Err(e) if start.elapsed() >= PREPARE_WAIT => return Err(e),
            Err(_) => std::thread::sleep(PREPARE_POLL),
        }
    }
    object(dev, SETTINGS_OBJECT)
}

/// Bytes of a scalar PTP data type.
fn scalar_size(data_type: u16) -> Option<usize> {
    match data_type {
        0x0001 | 0x0002 => Some(1),
        0x0003 | 0x0004 => Some(2),
        0x0005 | 0x0006 => Some(4),
        0x0007 | 0x0008 => Some(8),
        0x0009 | 0x000A => Some(16),
        _ => None,
    }
}

fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    data.get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or(Error::Protocol("short PTP dataset"))
}

fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    data.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or(Error::Protocol("short PTP dataset"))
}

/// The length of one value of `data_type` at `at`.
fn value_len(data: &[u8], at: usize, data_type: u16) -> Result<usize> {
    if let Some(size) = scalar_size(data_type) {
        return Ok(size);
    }
    match data_type {
        // A string: a count of UTF-16 units, the NUL included.
        0xFFFF => Ok(1 + 2 * usize::from(*data.get(at).ok_or(Error::Protocol("short string"))?)),
        // An array: a u32 count of elements of the scalar type below.
        0x4001..=0x400A => {
            let element = scalar_size(data_type & 0x00FF).ok_or(Error::Protocol("bad array"))?;
            Ok(4 + element * u32_at(data, at)? as usize)
        }
        _ => Err(Error::Protocol("unknown PTP data type")),
    }
}

/// Parse SDIO_GetExtDeviceInfo: a u16 version, then two u32-counted lists of
/// u16 property codes.
pub fn parse_ext_device_info(data: &[u8]) -> Result<ExtDeviceInfo> {
    let version = u16_at(data, 0)?;
    let mut at = 2;
    let mut properties = Vec::new();
    while at + 4 <= data.len() {
        let count = u32_at(data, at)? as usize;
        at += 4;
        for _ in 0..count {
            properties.push(u16_at(data, at)?);
            at += 2;
        }
    }
    Ok(ExtDeviceInfo { version, properties })
}

/// Parse SDIO_GetAllExtDevicePropInfo: a u64 count, then one description per
/// property. An enumeration carries one list of values, or two from protocol
/// version 300 on (the values that can be set, then those that can be read);
/// both layouts are tried, and the one that walks the whole answer wins.
pub fn parse_all_prop_info(data: &[u8]) -> Result<Vec<PropInfo>> {
    let count = u32_at(data, 0)? as usize;
    let mut last = Error::Protocol("no property descriptions");
    for lists in [2, 1] {
        match walk_props(data, count, lists) {
            Ok(props) => return Ok(props),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn walk_props(data: &[u8], count: usize, enum_lists: usize) -> Result<Vec<PropInfo>> {
    let mut at = 8;
    let mut props = Vec::with_capacity(count);
    for _ in 0..count {
        let code = u16_at(data, at)?;
        let data_type = u16_at(data, at + 2)?;
        let get_set = *data.get(at + 4).ok_or(Error::Protocol("short PTP dataset"))?;
        let enabled = *data.get(at + 5).ok_or(Error::Protocol("short PTP dataset"))?;
        if get_set > 1 {
            return Err(Error::Protocol("property description out of step"));
        }
        at += 6;
        let default = value_len(data, at, data_type)?;
        at += default;
        let current_len = value_len(data, at, data_type)?;
        let current =
            data.get(at..at + current_len).ok_or(Error::Protocol("short PTP dataset"))?.to_vec();
        at += current_len;
        let form = *data.get(at).ok_or(Error::Protocol("short PTP dataset"))?;
        at += 1;
        let mut values = Vec::new();
        match form {
            0 => {}
            1 => {
                for _ in 0..3 {
                    at += value_len(data, at, data_type)?;
                }
            }
            2 => {
                // The first list holds the values that can be set.
                for list in 0..enum_lists {
                    let n = u16_at(data, at)?;
                    at += 2;
                    for _ in 0..n {
                        let len = value_len(data, at, data_type)?;
                        if list == 0 {
                            values.push(
                                data.get(at..at + len)
                                    .ok_or(Error::Protocol("short PTP dataset"))?
                                    .to_vec(),
                            );
                        }
                        at += len;
                    }
                }
            }
            _ => return Err(Error::Protocol("property description out of step")),
        }
        if at > data.len() {
            return Err(Error::Protocol("short PTP dataset"));
        }
        props.push(PropInfo { code, data_type, get_set, enabled, current, values });
    }
    if at != data.len() {
        return Err(Error::Protocol("property descriptions do not fill the answer"));
    }
    Ok(props)
}

/// Parse a PTP ObjectInfo dataset.
pub fn parse_object_info(data: &[u8]) -> Result<ObjectInfo> {
    let format = u16_at(data, 4)?;
    let size = u32_at(data, 8)?;
    let name_len = usize::from(*data.get(52).ok_or(Error::Protocol("short ObjectInfo"))?);
    let units: Vec<u16> = (0..name_len)
        .map(|i| u16_at(data, 53 + 2 * i))
        .collect::<Result<Vec<u16>>>()?
        .into_iter()
        .take_while(|&u| u != 0)
        .collect();
    Ok(ObjectInfo { format, size, file_name: String::from_utf16_lossy(&units) })
}

/// Raw answers a probe keeps, by a short name for the file.
pub type ProbeDumps = Vec<(&'static str, Vec<u8>)>;

/// Walk the whole settings-file sequence on an opened camera, noting every
/// step and keeping every raw answer. Returns the settings file, if the camera
/// handed one out.
///
/// Only `SettingsSaveEnable` is written to the camera.
pub fn probe<D: PtpCommands + ?Sized>(
    dev: &mut D,
    info: &MtpDeviceInfo,
    note: &mut dyn FnMut(String),
    dumps: &mut ProbeDumps,
) -> Result<Option<Vec<u8>>> {
    note(format!(
        "device: {} {}, vendor extension {:?}, {} operations",
        info.manufacturer,
        info.model,
        info.vendor_extension,
        info.operations_supported.len()
    ));
    let sony_ops: Vec<String> = info
        .operations_supported
        .iter()
        .filter(|&&o| o >= 0x9000)
        .map(|o| format!("{o:04X}"))
        .collect();
    note(format!("vendor operations: {}", sony_ops.join(" ")));
    note(format!("SDIO_Connect offered: {}", offers_remote(info)));

    for phase in [1, 2] {
        let code = connect(dev, phase)?;
        note(format!("SDIO_Connect phase {phase}: 0x{code:04X}"));
    }
    match ext_device_info(dev) {
        Ok((ext, raw)) => {
            dumps.push(("ext-device-info", raw));
            note(format!(
                "SDIO_GetExtDeviceInfo: version {}, {} property codes; D271 {} D272 {} D273 {}",
                ext.version,
                ext.properties.len(),
                ext.properties.contains(&prop::SETTINGS_SAVE_ENABLE),
                ext.properties.contains(&prop::SETTINGS_READ_ENABLE),
                ext.properties.contains(&prop::SETTINGS_SAVE_READ_STATE),
            ));
        }
        Err(e) => note(format!("SDIO_GetExtDeviceInfo: {e}")),
    }
    let code = connect(dev, 3)?;
    note(format!("SDIO_Connect phase 3: 0x{code:04X}"));

    let settings_props = |raw: &[u8], note: &mut dyn FnMut(String)| -> Option<PropInfo> {
        match parse_all_prop_info(raw) {
            Ok(props) => {
                note(format!("{} property descriptions", props.len()));
                let mut save = None;
                for p in props.iter().filter(|p| (0xD271..=0xD274).contains(&p.code)) {
                    note(format!(
                        "  {:04X}: type 0x{:04X}, settable {}, enabled {}, current {:?}",
                        p.code,
                        p.data_type,
                        p.get_set,
                        p.enabled,
                        p.value()
                    ));
                    if p.code == prop::SETTINGS_SAVE_ENABLE {
                        save = Some(p.clone());
                    }
                }
                save
            }
            Err(e) => {
                note(format!("property descriptions not understood: {e}"));
                None
            }
        }
    };

    let before = match all_prop_info_raw(dev) {
        Ok(raw) => raw,
        Err(e) => {
            note(format!("SDIO_GetAllExtDevicePropInfo: {e}"));
            return Ok(None);
        }
    };
    let save = settings_props(&before, note);
    dumps.push(("props-before", before));

    // Without a description, u8 is what the ILCE-7CR uses.
    let data_type = save.as_ref().map_or(0x0002, |p| p.data_type);
    match set_prop(dev, prop::SETTINGS_SAVE_ENABLE, data_type, 1) {
        Ok(()) => note(format!("SettingsSaveEnable = 1 (type 0x{data_type:04X}): ok")),
        Err(e) => note(format!("SettingsSaveEnable = 1 (type 0x{data_type:04X}): {e}")),
    }

    let start = Instant::now();
    let mut last_state = None;
    let found = loop {
        if let Ok(raw) = all_prop_info_raw(dev) {
            let state = parse_all_prop_info(&raw).ok().and_then(|props| {
                props.into_iter().find(|p| p.code == prop::SETTINGS_SAVE_READ_STATE)
            });
            let value = state.and_then(|p| p.value());
            if value != last_state {
                note(format!(
                    "{:.1}s SettingsSaveReadState: {value:?}",
                    start.elapsed().as_secs_f32()
                ));
                last_state = value;
            }
        }
        match object_info(dev, SETTINGS_OBJECT) {
            Ok((object, raw)) => {
                dumps.push(("object-info", raw));
                note(format!(
                    "{:.1}s ObjectInfo: {:?}, {} bytes, format 0x{:04X}",
                    start.elapsed().as_secs_f32(),
                    object.file_name,
                    object.size,
                    object.format
                ));
                break Some(object);
            }
            Err(e) if start.elapsed() >= PREPARE_WAIT => {
                note(format!("ObjectInfo 0x{SETTINGS_OBJECT:08X}: {e}"));
                break None;
            }
            Err(_) => std::thread::sleep(PREPARE_POLL),
        }
    };

    let file = match found {
        Some(_) => match object(dev, SETTINGS_OBJECT) {
            Ok(data) => {
                note(format!("GetObject: {} bytes", data.len()));
                Some(data)
            }
            Err(e) => {
                note(format!("GetObject: {e}"));
                None
            }
        },
        None => None,
    };

    if let Ok(after) = all_prop_info_raw(dev) {
        note("after reading:".into());
        settings_props(&after, note);
        dumps.push(("props-after", after));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(code: u16, data_type: u16, current: &[u8], form: &[u8]) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(&code.to_le_bytes());
        d.extend_from_slice(&data_type.to_le_bytes());
        d.extend_from_slice(&[1, 1]);
        d.extend_from_slice(current);
        d.extend_from_slice(current);
        d.extend_from_slice(form);
        d
    }

    #[test]
    fn property_descriptions_with_two_value_lists_are_walked() {
        let mut data = 2u64.to_le_bytes().to_vec();
        // u16 enumeration: two settable values, then three readable ones.
        data.extend(desc(0xD271, 0x0004, &[1, 0], &[2, 2, 0, 1, 0, 2, 0, 3, 0, 1, 0, 2, 0, 3, 0]));
        // u8 range: min, max, step.
        data.extend(desc(0xD273, 0x0002, &[7], &[1, 0, 9, 1]));
        let props = parse_all_prop_info(&data).unwrap();
        assert_eq!(props.len(), 2);
        assert_eq!((props[0].code, props[0].data_type, props[0].value()), (0xD271, 4, Some(1)));
        // Only the settable list is kept.
        assert_eq!(props[0].values, vec![vec![1, 0], vec![2, 0]]);
        assert_eq!((props[1].code, props[1].value()), (0xD273, Some(7)));
        assert!(props[1].values.is_empty());
    }

    #[test]
    fn property_descriptions_with_one_value_list_are_walked() {
        let mut data = 1u64.to_le_bytes().to_vec();
        data.extend(desc(0xD271, 0x0004, &[0, 0], &[2, 2, 0, 0, 0, 1, 0]));
        assert_eq!(parse_all_prop_info(&data).unwrap()[0].value(), Some(0));
    }

    #[test]
    fn ext_device_info_gathers_both_lists() {
        let mut data = 300u16.to_le_bytes().to_vec();
        data.extend(1u32.to_le_bytes());
        data.extend(0xD271u16.to_le_bytes());
        data.extend(2u32.to_le_bytes());
        data.extend(0xD272u16.to_le_bytes());
        data.extend(0xD273u16.to_le_bytes());
        let ext = parse_ext_device_info(&data).unwrap();
        assert_eq!((ext.version, ext.properties), (300, vec![0xD271, 0xD272, 0xD273]));
    }

    #[test]
    fn object_info_gives_size_and_name() {
        let mut data = vec![0u8; 52];
        data[4..6].copy_from_slice(&0x3000u16.to_le_bytes());
        data[8..12].copy_from_slice(&123_456u32.to_le_bytes());
        let name: Vec<u16> = "CAMSET.DAT\0".encode_utf16().collect();
        data.push(name.len() as u8);
        data.extend(name.iter().flat_map(|u| u.to_le_bytes()));
        let info = parse_object_info(&data).unwrap();
        assert_eq!(
            (info.format, info.size, info.file_name.as_str()),
            (0x3000, 123_456, "CAMSET.DAT")
        );
    }

    /// A camera in "PC Remote" that prepares its settings file on the second ask.
    struct Camera {
        sent: Vec<(u16, Vec<u32>, Vec<u8>)>,
        asks: usize,
    }

    impl PtpCommands for Camera {
        fn send_command(&mut self, code: u16, args: &[u32]) -> Result<u16> {
            self.sent.push((code, args.to_vec(), Vec::new()));
            Ok(ptp::RC_OK)
        }

        fn send_write_command(&mut self, code: u16, args: &[u32], data: &[u8]) -> Result<u16> {
            self.sent.push((code, args.to_vec(), data.to_vec()));
            Ok(ptp::RC_OK)
        }

        fn send_read_command(&mut self, code: u16, args: &[u32]) -> Result<(u16, Vec<u8>)> {
            self.send_read_command_opt(code, args)
        }

        fn send_read_command_opt(&mut self, code: u16, args: &[u32]) -> Result<(u16, Vec<u8>)> {
            self.sent.push((code, args.to_vec(), Vec::new()));
            let answer = match code {
                op::SDIO_GET_EXT_DEVICE_INFO => {
                    let mut d = 300u16.to_le_bytes().to_vec();
                    d.extend(1u32.to_le_bytes());
                    d.extend(prop::SETTINGS_SAVE_ENABLE.to_le_bytes());
                    d
                }
                op::SDIO_GET_ALL_EXT_DEVICE_PROP_INFO => {
                    let mut d = 1u64.to_le_bytes().to_vec();
                    d.extend(desc(prop::SETTINGS_SAVE_ENABLE, 0x0002, &[1], &[0]));
                    d
                }
                op::GET_OBJECT_INFO => {
                    self.asks += 1;
                    if self.asks < 2 {
                        return Ok((0x2009, Vec::new()));
                    }
                    let mut d = vec![0u8; 52];
                    d[8..12].copy_from_slice(&3u32.to_le_bytes());
                    d.push(0);
                    d
                }
                op::GET_OBJECT => b"set".to_vec(),
                _ => Vec::new(),
            };
            Ok((ptp::RC_OK, answer))
        }
    }

    #[test]
    fn the_settings_file_is_asked_for_and_read() {
        let mut camera = Camera { sent: Vec::new(), asks: 0 };
        assert_eq!(read_settings(&mut camera).unwrap(), b"set");
        let codes: Vec<u16> = camera.sent.iter().map(|s| s.0).collect();
        assert_eq!(
            codes,
            [
                op::SDIO_CONNECT,
                op::SDIO_CONNECT,
                op::SDIO_GET_EXT_DEVICE_INFO,
                op::SDIO_CONNECT,
                op::SDIO_GET_ALL_EXT_DEVICE_PROP_INFO,
                op::SDIO_SET_EXT_DEVICE_PROP_VALUE,
                op::GET_OBJECT_INFO,
                op::GET_OBJECT_INFO,
                op::GET_OBJECT,
            ]
        );
        // One byte, as the property's u8 type asks, set to 1.
        assert_eq!(camera.sent[5].1, [u32::from(prop::SETTINGS_SAVE_ENABLE)]);
        assert_eq!(camera.sent[5].2, [1]);
        assert_eq!(camera.sent[6].1, [SETTINGS_OBJECT]);
    }

    #[test]
    fn a_camera_without_the_settings_file_is_unsupported() {
        struct Old;
        impl PtpCommands for Old {
            fn send_command(&mut self, _: u16, _: &[u32]) -> Result<u16> {
                Ok(ptp::RC_OK)
            }
            fn send_write_command(&mut self, _: u16, _: &[u32], _: &[u8]) -> Result<u16> {
                Ok(ptp::RC_OK)
            }
            fn send_read_command(&mut self, code: u16, args: &[u32]) -> Result<(u16, Vec<u8>)> {
                self.send_read_command_opt(code, args)
            }
            fn send_read_command_opt(&mut self, code: u16, _: &[u32]) -> Result<(u16, Vec<u8>)> {
                let answer = if code == op::SDIO_GET_EXT_DEVICE_INFO {
                    let mut d = 200u16.to_le_bytes().to_vec();
                    d.extend(0u32.to_le_bytes());
                    d
                } else {
                    Vec::new()
                };
                Ok((ptp::RC_OK, answer))
            }
        }
        assert!(matches!(read_settings(&mut Old), Err(Error::Unsupported)));
    }
}
