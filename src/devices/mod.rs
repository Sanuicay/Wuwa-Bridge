//! Platform-neutral input device metadata, candidate filtering, and chord constants.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{bitmap_has, bitmap_set_bits, list_input_devices};
#[cfg(windows)]
pub use windows::{
    list_input_devices, list_raw_input_devices, RawDeviceInfo, PSEUDO_KEYBOARD_PATH,
    PSEUDO_MOUSE_PATH,
};

use std::path::PathBuf;

use crate::gamepad::DEVICE_NAME;
use crate::keys::Key;

#[derive(Clone, Debug, Default)]
pub struct InputDeviceInfo {
    /// Kernel event node name on Linux (e.g. `event4`) or class id on Windows (`keyboard`/`mouse`).
    pub event_node: String,
    /// `/dev/input/event4` on Linux or `win:keyboard`/`win:mouse` on Windows.
    pub dev_path: PathBuf,
    /// `/sys/devices/.../inputN` on Linux.
    pub syspath: String,
    pub name: String,
    pub phys: String,
    pub uniq: String,
    pub bus: u16,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
    pub is_keyboard: bool,
    pub is_mouse: bool,
    pub is_gamepad: bool,
    pub is_touchpad: bool,
    /// True when the event node can be opened read-only by this process.
    pub readable: bool,
    /// True for devices created by uinput (in particular our own virtual gamepad).
    pub is_virtual: bool,
    pub key_count: usize,
    pub abs_count: usize,
    pub rel_count: usize,
}

impl InputDeviceInfo {
    pub fn is_our_gamepad(&self) -> bool {
        self.name == DEVICE_NAME
    }

    /// Short label for lists: `event4  AT Translated Set 2 keyboard`.
    pub fn label(&self) -> String {
        format!("{}  {}", self.event_node, self.name)
    }
}

/// Devices that are useful as keyboard, mouse or touchpad input sources.
/// Virtual devices and our own gamepad are never offered.
pub fn capture_candidates(devices: &[InputDeviceInfo]) -> Vec<&InputDeviceInfo> {
    devices
        .iter()
        .filter(|d| {
            !d.is_virtual && !d.is_our_gamepad() && (d.is_keyboard || d.is_mouse || d.is_touchpad)
        })
        .collect()
}

/// Keys that must not be used as a capture source shortcut (kept for docs/UI hints).
/// Letter chords (not F-keys) so they never trigger a VT/TTY switch or a
/// desktop function-key shortcut.
pub const EMERGENCY_COMBO_LABEL: &str = "CTRL+ALT+X";
pub const EMERGENCY_KEYS: [Key; 3] = [Key::KEY_LEFTCTRL, Key::KEY_RIGHTALT, Key::KEY_X];

/// Toggles pause: releases the grabs so the desktop works while capture stays
/// alive (virtual gamepad neutral, scrcpy keeps its pad); press again or use
/// the UI resume button to re-grab.
pub const PAUSE_COMBO_LABEL: &str = "CTRL+ALT+P";
pub const PAUSE_KEYS: [Key; 3] = [Key::KEY_LEFTCTRL, Key::KEY_RIGHTALT, Key::KEY_P];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_candidates_include_touchpads_and_skip_virtual_devices() {
        let keyboard = InputDeviceInfo {
            event_node: "event0".to_string(),
            is_keyboard: true,
            ..Default::default()
        };
        let mouse = InputDeviceInfo {
            event_node: "event1".to_string(),
            is_mouse: true,
            ..Default::default()
        };
        let touchpad = InputDeviceInfo {
            event_node: "event2".to_string(),
            is_touchpad: true,
            ..Default::default()
        };
        let virtual_touchpad = InputDeviceInfo {
            event_node: "event3".to_string(),
            is_touchpad: true,
            is_virtual: true,
            ..Default::default()
        };
        let devices = vec![keyboard, mouse, touchpad, virtual_touchpad];
        let nodes: Vec<&str> = capture_candidates(&devices)
            .into_iter()
            .map(|d| d.event_node.as_str())
            .collect();
        assert_eq!(nodes, vec!["event0", "event1", "event2"]);
    }
}
