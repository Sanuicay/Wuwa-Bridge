//! Windows input device discovery.
//!
//! Low-level hooks (`WH_KEYBOARD_LL` / `WH_MOUSE_LL`) cannot distinguish or
//! block individual physical devices, so the UI exposes two pseudo-devices
//! representing each capturable class. Raw Input enumeration is also provided
//! for `wuwa-probe devices`.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;

use windows_sys::Win32::UI::Input::{
    GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICELIST, RIDI_DEVICENAME,
    RIM_TYPEHID, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
};

use super::InputDeviceInfo;

pub const PSEUDO_KEYBOARD_PATH: &str = "win:keyboard";
pub const PSEUDO_MOUSE_PATH: &str = "win:mouse";

pub struct RawDeviceInfo {
    pub kind: &'static str,
    pub name: String,
}

pub fn list_input_devices() -> Vec<InputDeviceInfo> {
    vec![
        InputDeviceInfo {
            event_node: "keyboard".to_string(),
            dev_path: PathBuf::from(PSEUDO_KEYBOARD_PATH),
            name: "All keyboards".to_string(),
            is_keyboard: true,
            readable: true,
            ..Default::default()
        },
        InputDeviceInfo {
            event_node: "mouse".to_string(),
            dev_path: PathBuf::from(PSEUDO_MOUSE_PATH),
            name: "All mice and touchpads".to_string(),
            is_mouse: true,
            readable: true,
            ..Default::default()
        },
    ]
}

/// Enumerate Raw Input devices reported by Windows (for diagnostics).
pub fn list_raw_input_devices() -> Vec<RawDeviceInfo> {
    let mut count: u32 = 0;
    let entry_size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let rc = unsafe { GetRawInputDeviceList(std::ptr::null_mut(), &mut count, entry_size) };
    if rc == u32::MAX || count == 0 {
        return Vec::new();
    }
    let mut list: Vec<RAWINPUTDEVICELIST> = vec![
        RAWINPUTDEVICELIST {
            hDevice: std::ptr::null_mut(),
            dwType: 0,
        };
        count as usize
    ];
    let n = unsafe { GetRawInputDeviceList(list.as_mut_ptr(), &mut count, entry_size) };
    if n == u32::MAX {
        return Vec::new();
    }
    list.truncate(n as usize);

    let mut out = Vec::with_capacity(list.len());
    for dev in list {
        let kind = match dev.dwType {
            RIM_TYPEKEYBOARD => "keyboard",
            RIM_TYPEMOUSE => "mouse",
            RIM_TYPEHID => "hid",
            _ => continue,
        };
        let mut name_len: u32 = 0;
        let _ = unsafe {
            GetRawInputDeviceInfoW(
                dev.hDevice,
                RIDI_DEVICENAME,
                std::ptr::null_mut(),
                &mut name_len,
            )
        };
        let name = if name_len > 0 {
            let mut buf: Vec<u16> = vec![0; name_len as usize];
            let got = unsafe {
                GetRawInputDeviceInfoW(
                    dev.hDevice,
                    RIDI_DEVICENAME,
                    buf.as_mut_ptr() as *mut c_void,
                    &mut name_len,
                )
            };
            if got != u32::MAX && got > 0 {
                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                String::from_utf16_lossy(&buf[..end])
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        out.push(RawDeviceInfo { kind, name });
    }
    out
}
