//! macOS: take a mass-storage camera away from the system's disk driver.
//!
//! Since macOS 26 the system refuses a user client for an interface one of
//! its own drivers holds, so a plain `nusb` claim cannot reach a camera in
//! mass-storage mode. As root, the device can be captured the way libusb does
//! it ([`iokit_usb`]): the capture ends the device's drivers, the interface is
//! claimed through IOUSBLib, and releasing the capture lets the system match
//! its drivers again, so the card comes back. An earlier IOUSBHost capture
//! never reached a camera in the app and was removed.
//!
//! The module also holds what prepares a capture and explains a failed one:
//! the root check, unmounting the camera's card, waiting for the registry to
//! go quiet and a trace of the drivers that hold the device.

use std::ffi::{CStr, c_char};
use std::time::{Duration, Instant};

use core_foundation_sys::base::{CFGetTypeID, CFIndex, CFRelease, kCFAllocatorDefault};
use core_foundation_sys::number::{CFNumberGetTypeID, CFNumberGetValue, kCFNumberSInt32Type};
use core_foundation_sys::string::{
    CFStringCreateWithCString, CFStringGetCString, CFStringGetTypeID, kCFStringEncodingUTF8,
};
use io_kit_sys::keys::kIOServicePlane;
use io_kit_sys::ret::kIOReturnSuccess;
use io_kit_sys::types::{io_iterator_t, io_registry_entry_t, io_service_t};
use io_kit_sys::{
    IOIteratorNext, IOObjectGetClass, IOObjectRelease, IORegistryEntryCreateCFProperty,
    IORegistryEntryGetChildIterator, IORegistryEntryIDMatching, IORegistryEntrySearchCFProperty,
    IOServiceGetMatchingService, kIORegistryIterateRecursively,
};

/// `kIOMainPortDefault`, which is defined as 0.
const MAIN_PORT_DEFAULT: u32 = 0;

unsafe extern "C" {
    fn geteuid() -> u32;
}

/// `mach_timespec_t`.
#[repr(C)]
struct MachTimespec {
    tv_sec: u32,
    tv_nsec: i32,
}

// IOKit itself is linked through `io-kit-sys`.
unsafe extern "C" {
    fn IOServiceWaitQuiet(service: io_service_t, wait_time: *mut MachTimespec) -> i32;
}

/// Wait up to `timeout` until the registry has no matching or driver start
/// pending for the device with IORegistry entry `registry_id`; returns the
/// outcome for a trace.
pub(crate) fn wait_quiet(registry_id: u64, timeout: Duration) -> String {
    let Some(service) = service_by_id(registry_id) else {
        return "device gone".into();
    };
    let start = Instant::now();
    let mut wait = MachTimespec { tv_sec: timeout.as_secs() as u32, tv_nsec: 0 };
    // SAFETY: the service is live until released here; `wait` outlives the call.
    let code = unsafe {
        let code = IOServiceWaitQuiet(service, &mut wait);
        IOObjectRelease(service);
        code
    };
    format!("0x{code:08x} after {:.1}s", start.elapsed().as_secs_f32())
}

/// Whether this process runs as root, which capturing requires.
pub(crate) fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { geteuid() == 0 }
}

/// The service with IORegistry entry `registry_id`, to be released by the caller.
fn service_by_id(registry_id: u64) -> Option<io_service_t> {
    // SAFETY: the matching dictionary is consumed by IOServiceGetMatchingService.
    let service = unsafe {
        IOServiceGetMatchingService(
            MAIN_PORT_DEFAULT,
            IORegistryEntryIDMatching(registry_id).cast_const(),
        )
    };
    (service != 0).then_some(service)
}

/// A numeric property of a registry entry.
///
/// # Safety
///
/// `entry` must be a live registry entry.
unsafe fn number_property(entry: io_registry_entry_t, key: &CStr) -> Option<i32> {
    // SAFETY: guaranteed by the caller; the key and the value are released.
    unsafe {
        let key =
            CFStringCreateWithCString(kCFAllocatorDefault, key.as_ptr(), kCFStringEncodingUTF8);
        let value = IORegistryEntryCreateCFProperty(entry, key, kCFAllocatorDefault, 0);
        CFRelease(key.cast());
        if value.is_null() {
            return None;
        }
        let mut number = 0i32;
        let read = CFGetTypeID(value) == CFNumberGetTypeID()
            && CFNumberGetValue(value.cast(), kCFNumberSInt32Type, (&raw mut number).cast());
        CFRelease(value);
        read.then_some(number)
    }
}

/// The BSD name of the disk below the device with IORegistry entry
/// `registry_id`, such as `disk4`.
pub(crate) fn bsd_disk(registry_id: u64) -> Option<String> {
    let service = service_by_id(registry_id)?;
    // SAFETY: the service, the key and the value are released on every path.
    unsafe {
        let key = CFStringCreateWithCString(
            kCFAllocatorDefault,
            c"BSD Name".as_ptr(),
            kCFStringEncodingUTF8,
        );
        let value = IORegistryEntrySearchCFProperty(
            service,
            kIOServicePlane,
            key,
            kCFAllocatorDefault,
            kIORegistryIterateRecursively,
        );
        CFRelease(key.cast());
        IOObjectRelease(service);
        if value.is_null() {
            return None;
        }
        let mut buffer = [0 as c_char; 64];
        let name = (CFGetTypeID(value) == CFStringGetTypeID()
            && CFStringGetCString(
                value.cast(),
                buffer.as_mut_ptr(),
                buffer.len() as CFIndex,
                kCFStringEncodingUTF8,
            ) != 0)
            .then(|| CStr::from_ptr(buffer.as_ptr()).to_string_lossy().into_owned());
        CFRelease(value);
        name
    }
}

/// Run `diskutil` on `disk` and summarise the outcome in one line.
pub(crate) fn diskutil(args: &[&str], disk: &str) -> String {
    match std::process::Command::new("/usr/sbin/diskutil").args(args).arg(disk).output() {
        Ok(out) => {
            let text = if out.status.success() { &out.stdout } else { &out.stderr };
            let text = String::from_utf8_lossy(text);
            format!("{} {}", out.status, text.lines().next().unwrap_or("").trim())
        }
        Err(e) => e.to_string(),
    }
}

/// The macOS version, for a trace.
pub(crate) fn os_version() -> String {
    std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_else(|e| e.to_string())
}

/// The IOKit classes below the device with IORegistry entry `registry_id`,
/// three levels deep, for a trace: which drivers hold its interfaces.
pub(crate) fn driver_tree(registry_id: u64) -> String {
    let Some(service) = service_by_id(registry_id) else {
        return "device gone".into();
    };
    // SAFETY: `service` is live until released below.
    unsafe {
        let tree = children(service, 3).join(" ");
        IOObjectRelease(service);
        tree
    }
}

/// # Safety
///
/// `entry` must be a live registry entry.
unsafe fn children(entry: io_registry_entry_t, depth: u32) -> Vec<String> {
    let mut iterator: io_iterator_t = 0;
    // SAFETY: guaranteed by the caller; the iterator and every child are released.
    unsafe {
        if depth == 0
            || IORegistryEntryGetChildIterator(entry, kIOServicePlane, &mut iterator)
                != kIOReturnSuccess
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        loop {
            let child = IOIteratorNext(iterator);
            if child == 0 {
                break;
            }
            let mut name = [0 as c_char; 128];
            IOObjectGetClass(child, name.as_mut_ptr());
            let mut name = CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned();
            if let Some(creator) = string_property(child, c"IOUserClientCreator") {
                name = format!("{name}({creator})");
            }
            let below = children(child, depth - 1);
            out.push(if below.is_empty() { name } else { format!("{name}[{}]", below.join(",")) });
            IOObjectRelease(child);
        }
        IOObjectRelease(iterator);
        out
    }
}

/// The processes other than this one with a user client open on the device
/// with IORegistry entry `registry_id`, such as a browser looking for USB
/// devices.
pub(crate) fn foreign_holders(registry_id: u64) -> Vec<String> {
    let Some(service) = service_by_id(registry_id) else {
        return Vec::new();
    };
    let mut creators = Vec::new();
    // SAFETY: `service` is live until released below.
    unsafe {
        collect_creators(service, 3, &mut creators);
        IOObjectRelease(service);
    }
    let own = std::process::id();
    // The window runs the same executable unprivileged; the kernel cuts names short.
    let own_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let mut names = Vec::new();
    for creator in creators {
        // The kernel writes "pid <n>, <process name>".
        let Some((pid, name)) = creator.strip_prefix("pid ").and_then(|c| c.split_once(',')) else {
            continue;
        };
        let name = name.trim();
        if pid.trim().parse::<u32>().ok() == Some(own)
            || (!name.is_empty() && own_name.starts_with(name))
        {
            continue;
        }
        let name = format!("{name} (pid {})", pid.trim());
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// # Safety
///
/// `entry` must be a live registry entry.
unsafe fn collect_creators(entry: io_registry_entry_t, depth: u32, out: &mut Vec<String>) {
    let mut iterator: io_iterator_t = 0;
    // SAFETY: guaranteed by the caller; the iterator and every child are released.
    unsafe {
        if depth == 0
            || IORegistryEntryGetChildIterator(entry, kIOServicePlane, &mut iterator)
                != kIOReturnSuccess
        {
            return;
        }
        loop {
            let child = IOIteratorNext(iterator);
            if child == 0 {
                break;
            }
            if let Some(creator) = string_property(child, c"IOUserClientCreator") {
                out.push(creator);
            }
            collect_creators(child, depth - 1, out);
            IOObjectRelease(child);
        }
        IOObjectRelease(iterator);
    }
}

/// A string property of a registry entry.
///
/// # Safety
///
/// `entry` must be a live registry entry.
unsafe fn string_property(entry: io_registry_entry_t, key: &CStr) -> Option<String> {
    // SAFETY: guaranteed by the caller; the key and the value are released.
    unsafe {
        let key =
            CFStringCreateWithCString(kCFAllocatorDefault, key.as_ptr(), kCFStringEncodingUTF8);
        let value = IORegistryEntryCreateCFProperty(entry, key, kCFAllocatorDefault, 0);
        CFRelease(key.cast());
        if value.is_null() {
            return None;
        }
        let mut buffer = [0 as c_char; 256];
        let text = (CFGetTypeID(value) == CFStringGetTypeID()
            && CFStringGetCString(
                value.cast(),
                buffer.as_mut_ptr(),
                buffer.len() as CFIndex,
                kCFStringEncodingUTF8,
            ) != 0)
            .then(|| CStr::from_ptr(buffer.as_ptr()).to_string_lossy().into_owned());
        CFRelease(value);
        text
    }
}

/// The IOUSBLib capture path, libusb's way to a mass-storage camera.
pub(crate) mod iokit_usb;
