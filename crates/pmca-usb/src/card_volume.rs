//! Memory cards: the volumes a camera in mass-storage mode presents, as the
//! computer has mounted them.
//!
//! The card is found through the operating system, never through the camera's
//! USB interface, so writing to it is an ordinary file write. A camera that is
//! connected as mass storage but has no card in it shows up on Windows and
//! Linux as a drive without media; macOS mounts nothing then.
//!
//! On Windows this module holds a few Win32 calls (`CreateFileW`,
//! `DeviceIoControl`, `GetDiskFreeSpaceExW`, `GetVolumeInformationW`), with no
//! access rights requested, so no administrator rights are needed.
#![cfg_attr(windows, allow(unsafe_code))]

use std::path::PathBuf;

/// One mounted volume that can take a camera update file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardVolume {
    /// Where the volume is mounted: `E:\`, `/Volumes/Untitled`, `/media/…`.
    pub root: PathBuf,
    /// The volume label, or the mount directory's name.
    pub label: String,
    /// The device reports Sony as its vendor: the card sits in a camera.
    pub sony: bool,
    /// The product name the device reports, if any.
    pub product: Option<String>,
    /// The card slot, counted from 1, when the camera shows more than one.
    pub slot: Option<u8>,
    /// Free bytes.
    pub free: Option<u64>,
    /// Size in bytes.
    pub total: Option<u64>,
    /// Mounted read-only, or the card's write-protect switch is on.
    pub read_only: bool,
}

/// What a scan found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardScan {
    /// Volumes that look like memory cards, cameras first.
    pub volumes: Vec<CardVolume>,
    /// Sony drives with no medium in them: a camera without a card.
    pub sony_without_card: usize,
}

/// Look for memory cards: removable volumes, those in a Sony camera first.
pub fn scan() -> CardScan {
    let mut scan = platform::scan();
    scan.volumes.retain(|v| !software_drive(v));
    // A single camera drive has no slot to name.
    if scan.volumes.iter().filter(|v| v.sony).count() < 2 {
        for v in &mut scan.volumes {
            v.slot = None;
        }
    }
    number_slots(&mut scan.volumes);
    scan.volumes.sort_by_key(|v| (!v.sony, v.slot, v.root.clone()));
    scan
}

/// The small read-only drive some Sony bodies show next to the card, with
/// the PlayMemories Home installer on it: no card, and no slot.
fn software_drive(volume: &CardVolume) -> bool {
    volume.sony && volume.label.eq_ignore_ascii_case("PMHOME") && !camera_layout(&volume.root)
}

/// Several cards of one camera are its slots; without a better source the
/// order of the drives stands for the slot order.
fn number_slots(volumes: &mut [CardVolume]) {
    let sony = volumes.iter().filter(|v| v.sony).count();
    if sony < 2 {
        return;
    }
    let mut n = 0u8;
    for volume in volumes.iter_mut().filter(|v| v.sony && v.slot.is_none()) {
        n += 1;
        volume.slot = Some(n);
    }
}

/// Whether a directory looks like the root of a camera's memory card.
fn camera_layout(root: &std::path::Path) -> bool {
    ["DCIM", "PRIVATE", "MP_ROOT", "AVF_INFO"].iter().any(|d| root.join(d).is_dir())
}

#[cfg(windows)]
mod platform {
    use super::{CardScan, CardVolume, camera_layout};
    use core::ffi::c_void;
    use std::path::PathBuf;

    type Handle = isize;
    const INVALID_HANDLE_VALUE: Handle = -1;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const DRIVE_REMOVABLE: u32 = 2;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002d_1400;
    const IOCTL_SCSI_GET_ADDRESS: u32 = 0x0004_1018;
    const FILE_READ_ONLY_VOLUME: u32 = 0x0008_0000;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *mut c_void,
            disposition: u32,
            flags: u32,
            template: Handle,
        ) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn DeviceIoControl(
            handle: Handle,
            code: u32,
            input: *mut c_void,
            input_size: u32,
            output: *mut c_void,
            output_size: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn GetDiskFreeSpaceExW(
            root: *const u16,
            free_to_caller: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
        fn GetVolumeInformationW(
            root: *const u16,
            name: *mut u16,
            name_size: u32,
            serial: *mut u32,
            max_component: *mut u32,
            flags: *mut u32,
            fs_name: *mut u16,
            fs_name_size: u32,
        ) -> i32;
        fn SetErrorMode(mode: u32) -> u32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Vendor and product as the storage driver reports them, and the SCSI LUN.
    fn identity(letter: char) -> (Option<String>, Option<String>, Option<u8>) {
        let path = wide(&format!("\\\\.\\{letter}:"));
        // SAFETY: a valid NUL-terminated path; no access rights are asked for.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                0,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return (None, None, None);
        }
        // STORAGE_PROPERTY_QUERY { StorageDeviceProperty, PropertyStandardQuery, 0 }.
        let mut query = [0u32; 3];
        let mut out = vec![0u8; 1024];
        let mut returned = 0u32;
        // SAFETY: both buffers live for the call and their sizes are passed.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                query.as_mut_ptr().cast(),
                12,
                out.as_mut_ptr().cast(),
                out.len() as u32,
                &mut returned,
                core::ptr::null_mut(),
            )
        } != 0;
        let text_at = |offset_at: usize| -> Option<String> {
            let offset = u32::from_le_bytes(out.get(offset_at..offset_at + 4)?.try_into().ok()?);
            let start = offset as usize;
            if start == 0 || start >= returned as usize {
                return None;
            }
            let end = out[start..returned as usize].iter().position(|&b| b == 0)? + start;
            Some(String::from_utf8_lossy(&out[start..end]).trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let (vendor, product) = if ok { (text_at(12), text_at(16)) } else { (None, None) };
        // SCSI_ADDRESS { Length, PortNumber, PathId, TargetId, Lun }.
        let mut address = [0u8; 8];
        // SAFETY: as above.
        let lun = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_SCSI_GET_ADDRESS,
                core::ptr::null_mut(),
                0,
                address.as_mut_ptr().cast(),
                address.len() as u32,
                &mut returned,
                core::ptr::null_mut(),
            )
        } != 0;
        // SAFETY: the handle came from CreateFileW above.
        unsafe { CloseHandle(handle) };
        (vendor, product, lun.then_some(address[7]))
    }

    pub(super) fn scan() -> CardScan {
        let mut scan = CardScan::default();
        // No "insert a disk" box for drives without media.
        // SAFETY: plain flag call.
        let previous = unsafe { SetErrorMode(0x0001) };
        // SAFETY: no arguments.
        let mask = unsafe { GetLogicalDrives() };
        for i in 0..26u8 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i) as char;
            let root = format!("{letter}:\\");
            let root_w = wide(&root);
            // SAFETY: a valid NUL-terminated path.
            if unsafe { GetDriveTypeW(root_w.as_ptr()) } != DRIVE_REMOVABLE {
                continue;
            }
            let (vendor, product, lun) = identity(letter);
            let sony = vendor.as_deref().is_some_and(|v| v.eq_ignore_ascii_case("sony"));
            let (mut free, mut total, mut all_free) = (0u64, 0u64, 0u64);
            // SAFETY: valid path and three out-pointers.
            let present = unsafe {
                GetDiskFreeSpaceExW(root_w.as_ptr(), &mut free, &mut total, &mut all_free)
            } != 0;
            if !present {
                if sony {
                    scan.sony_without_card += 1;
                }
                continue;
            }
            let root_path = PathBuf::from(&root);
            if !sony && !camera_layout(&root_path) {
                continue;
            }
            let mut name = [0u16; 261];
            let mut flags = 0u32;
            // SAFETY: the name buffer's size is passed; unused outputs are null.
            unsafe {
                GetVolumeInformationW(
                    root_w.as_ptr(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    &mut flags,
                    core::ptr::null_mut(),
                    0,
                )
            };
            let end = name.iter().position(|&c| c == 0).unwrap_or(0);
            let label = String::from_utf16_lossy(&name[..end]);
            scan.volumes.push(CardVolume {
                root: root_path,
                label: if label.is_empty() { format!("{letter}:") } else { label },
                sony,
                product,
                slot: if sony { lun.map(|l| l + 1) } else { None },
                free: Some(free),
                total: Some(total),
                read_only: flags & FILE_READ_ONLY_VOLUME != 0,
            });
        }
        // SAFETY: restores the mode read above.
        unsafe { SetErrorMode(previous) };
        scan
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{CardScan, CardVolume, camera_layout};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    /// The value of `key:` in `diskutil info` output.
    fn field<'a>(info: &'a str, key: &str) -> Option<&'a str> {
        info.lines()
            .find_map(|l| l.trim().strip_prefix(key)?.trim().strip_prefix(':').map(str::trim))
    }

    /// The byte count in parentheses, as `diskutil` writes sizes.
    fn bytes(value: Option<&str>) -> Option<u64> {
        let inner = value?.split('(').nth(1)?;
        inner.split_whitespace().next()?.parse().ok()
    }

    pub(super) fn scan() -> CardScan {
        let mut scan = CardScan::default();
        let root_dev = std::fs::metadata("/").map(|m| m.dev()).unwrap_or(0);
        let Ok(entries) = std::fs::read_dir("/Volumes") else { return scan };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            if !meta.is_dir() || meta.dev() == root_dev {
                continue;
            }
            let info = std::process::Command::new("diskutil")
                .arg("info")
                .arg(&path)
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            let media = field(&info, "Device / Media Name").map(str::to_string);
            let sony = media.as_deref().is_some_and(|m| m.to_lowercase().contains("sony"));
            let usb = field(&info, "Protocol").is_some_and(|p| p.eq_ignore_ascii_case("usb"));
            let removable = field(&info, "Removable Media").is_some_and(|r| r != "Fixed");
            if !(sony || ((usb || removable) && camera_layout(&path))) {
                continue;
            }
            scan.volumes.push(CardVolume {
                label: entry.file_name().to_string_lossy().into_owned(),
                root: path.clone(),
                sony,
                product: media,
                slot: None,
                free: bytes(field(&info, "Volume Free Space"))
                    .or(bytes(field(&info, "Container Free Space"))),
                total: bytes(field(&info, "Disk Size")),
                read_only: field(&info, "Volume Read-Only").is_some_and(|r| r.starts_with("Yes"))
                    || Path::new(&path).metadata().is_ok_and(|m| m.permissions().readonly()),
            });
        }
        scan
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use super::{CardScan, CardVolume, camera_layout};
    use std::path::{Path, PathBuf};

    fn sys(disk: &str, file: &str) -> Option<String> {
        std::fs::read_to_string(format!("/sys/block/{disk}/{file}"))
            .ok()
            .map(|s| s.trim().to_string())
    }

    /// `sdb1` → `sdb`, `mmcblk0p1` → `mmcblk0`.
    fn disk_of(device: &str) -> String {
        let name = device.trim_start_matches("/dev/");
        if name.starts_with("mmcblk") || name.starts_with("nvme") {
            name.split('p').next().unwrap_or(name).to_string()
        } else {
            name.trim_end_matches(|c: char| c.is_ascii_digit()).to_string()
        }
    }

    /// `/proc/mounts` writes spaces in paths as `\040`.
    fn unescape(path: &str) -> String {
        path.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\")
    }

    fn space(root: &Path) -> (Option<u64>, Option<u64>) {
        let output = std::process::Command::new("df")
            .args(["-B1", "--output=avail,size"])
            .arg(root)
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let mut numbers = output.lines().nth(1).unwrap_or_default().split_whitespace();
        (numbers.next().and_then(|n| n.parse().ok()), numbers.next().and_then(|n| n.parse().ok()))
    }

    pub(super) fn scan() -> CardScan {
        let mut scan = CardScan::default();
        let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
        let mut mounted = Vec::new();
        for line in mounts.lines() {
            let mut parts = line.split_whitespace();
            let (Some(device), Some(point), _, Some(options)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if !device.starts_with("/dev/sd") && !device.starts_with("/dev/mmcblk") {
                continue;
            }
            let disk = disk_of(device);
            mounted.push(disk.clone());
            let sony = sys(&disk, "device/vendor").is_some_and(|v| v.eq_ignore_ascii_case("sony"));
            let removable = sys(&disk, "removable").as_deref() == Some("1");
            let root = PathBuf::from(unescape(point));
            if !(sony || (removable && camera_layout(&root))) {
                continue;
            }
            let (free, total) = space(&root);
            scan.volumes.push(CardVolume {
                label: root
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                root,
                sony,
                product: sys(&disk, "device/model"),
                slot: None,
                free,
                total,
                read_only: options.split(',').any(|o| o == "ro"),
            });
        }
        if let Ok(entries) = std::fs::read_dir("/sys/block") {
            for entry in entries.flatten() {
                let disk = entry.file_name().to_string_lossy().into_owned();
                let sony =
                    sys(&disk, "device/vendor").is_some_and(|v| v.eq_ignore_ascii_case("sony"));
                if sony && sys(&disk, "size").as_deref() == Some("0") && !mounted.contains(&disk) {
                    scan.sony_without_card += 1;
                }
            }
        }
        scan
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    pub(super) fn scan() -> super::CardScan {
        super::CardScan::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(root: &str, sony: bool) -> CardVolume {
        CardVolume {
            root: PathBuf::from(root),
            label: String::new(),
            sony,
            product: None,
            slot: None,
            free: None,
            total: None,
            read_only: false,
        }
    }

    #[test]
    fn two_cards_of_one_camera_are_numbered_as_slots() {
        let mut volumes = vec![volume("E:", true), volume("F:", true), volume("G:", false)];
        number_slots(&mut volumes);
        assert_eq!(volumes.iter().map(|v| v.slot).collect::<Vec<_>>(), [Some(1), Some(2), None]);
        let mut single = vec![volume("E:", true)];
        number_slots(&mut single);
        assert_eq!(single[0].slot, None);
    }

    #[test]
    fn the_playmemories_drive_is_no_card() {
        let software = CardVolume { label: "PMHOME".into(), ..volume("Z:\\no-such-drive", true) };
        assert!(software_drive(&software));
        let card = CardVolume { label: "PMHOME".into(), ..volume("Z:\\no-such-drive", false) };
        assert!(!software_drive(&card));
    }
}
