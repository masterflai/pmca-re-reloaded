//! How much the system's recycle bin takes on the volume a file lies on.
//!
//! Windows refuses to move a selection larger than the bin's maximum size into
//! it: it wants to ask whether to delete for good instead, and a caller that
//! asked for no dialogs gets an "unknown error" dialog per file. Knowing the
//! limit lets the caller ask that question itself, first.
//!
//! The limit is the bin's per-volume setting under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{GUID}`
//! (`MaxCapacity` in MB, `NukeOnDelete` when the bin is switched off). Where
//! nothing is set, nothing is known, and `None` is answered.

use std::path::Path;

/// The recycle bin of one volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecycleBin {
    /// Its maximum size in bytes.
    pub capacity: u64,
    /// The bin is switched off: deleted files are removed at once.
    pub off: bool,
}

/// The recycle bin of the volume `path` lies on, where Windows has a setting
/// for it; always `None` on other systems.
#[must_use]
pub fn of(path: &Path) -> Option<RecycleBin> {
    #[cfg(all(windows, feature = "hardware"))]
    {
        imp::of(path)
    }
    #[cfg(not(all(windows, feature = "hardware")))]
    {
        let _ = path;
        None
    }
}

/// `{GUID}` out of a volume name such as `\\?\Volume{GUID}\`.
#[cfg_attr(not(all(windows, feature = "hardware")), allow(dead_code))]
fn volume_guid(name: &str) -> Option<&str> {
    let start = name.find('{')?;
    let end = name[start..].find('}')? + start;
    Some(&name[start..=end])
}

#[cfg(all(windows, feature = "hardware"))]
#[allow(unsafe_code)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::Storage::FileSystem::{
        GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    };
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::PCWSTR;

    use super::{RecycleBin, volume_guid};

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }

    fn text(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }

    fn dword(key: &str, value: &str) -> Option<u32> {
        let key = wide(key.as_ref());
        let value = wide(value.as_ref());
        let mut data = 0u32;
        let mut size = 4u32;
        // SAFETY: `data` holds the four bytes `size` names; both strings outlive the call.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut data).cast()),
                Some(&mut size),
            )
        };
        (status == ERROR_SUCCESS).then_some(data)
    }

    pub(super) fn of(path: &Path) -> Option<RecycleBin> {
        let file = wide(path.as_os_str());
        let mut mount = [0u16; 512];
        let mut volume = [0u16; 128];
        // SAFETY: both buffers are writable and their lengths are passed with them.
        unsafe {
            GetVolumePathNameW(PCWSTR(file.as_ptr()), &mut mount).ok()?;
            GetVolumeNameForVolumeMountPointW(PCWSTR(mount.as_ptr()), &mut volume).ok()?;
        }
        let name = text(&volume);
        let key = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{}",
            volume_guid(&name)?
        );
        let off = dword(&key, "NukeOnDelete") == Some(1);
        let capacity = u64::from(dword(&key, "MaxCapacity")?) * 1024 * 1024;
        Some(RecycleBin { capacity, off })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guid_is_taken_out_of_a_volume_name() {
        assert_eq!(
            volume_guid(r"\\?\Volume{d2d1afcd-598b-4df8-993b-2381802c102f}\"),
            Some("{d2d1afcd-598b-4df8-993b-2381802c102f}")
        );
        assert_eq!(volume_guid("C:\\"), None);
    }

    /// Reads this computer's setting: `cargo test -p pmca-usb recycle -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the local Windows setting"]
    fn the_system_drive_has_a_bin() {
        let bin = of(Path::new(&std::env::temp_dir()));
        println!("{bin:?}");
        assert!(bin.is_some());
    }
}
