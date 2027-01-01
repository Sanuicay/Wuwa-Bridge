//! Logical gamepad state, raw conversions, XUSB report mapping, and the
//! platform virtual gamepad backend.

#[cfg(target_os = "linux")]
mod uinput;
#[cfg(windows)]
mod vigem;

#[cfg(target_os = "linux")]
pub use uinput::VirtualGamepad;
#[cfg(windows)]
pub(crate) use vigem::vigem_error_message;
#[cfg(windows)]
pub use vigem::VirtualGamepad;

use std::fmt::Write as _;

pub const DEVICE_NAME: &str = "WuWa Bridge Virtual Gamepad";

/// pid.codes vendor id (shared by open-source USB projects) - deliberately not a real
/// controller vendor so SDL never applies an unrelated built-in mapping database entry.
pub const VENDOR_ID: u16 = 0x1209;
pub const PRODUCT_ID: u16 = 0x5757;
pub const VERSION: u16 = 0x0100;
pub const BUS: u16 = 0x0003; // BUS_USB

pub const STICK_MIN: i32 = -32768;
pub const STICK_MAX: i32 = 32767;
pub const TRIGGER_MAX: i32 = 32767;

pub const SDL_MAPPING_ENV: &str = "SDL_GAMECONTROLLERCONFIG";

/// Runtime identity of the active virtual gamepad (used by the UI and tester).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GamepadIdentity {
    pub label: String,
    pub vendor: u16,
    pub product: u16,
}

/// Platform-neutral representation of an Xbox 360 (XUSB / XInput) report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XusbReport {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

// XUSB button bitmasks (matching XInput / ViGEmBus).
const XUSB_DPAD_UP: u16 = 0x0001;
const XUSB_DPAD_DOWN: u16 = 0x0002;
const XUSB_DPAD_LEFT: u16 = 0x0004;
const XUSB_DPAD_RIGHT: u16 = 0x0008;
const XUSB_START: u16 = 0x0010;
const XUSB_BACK: u16 = 0x0020;
const XUSB_LEFT_THUMB: u16 = 0x0040;
const XUSB_RIGHT_THUMB: u16 = 0x0080;
const XUSB_LEFT_SHOULDER: u16 = 0x0100;
const XUSB_RIGHT_SHOULDER: u16 = 0x0200;
const XUSB_GUIDE: u16 = 0x0400;
const XUSB_A: u16 = 0x1000;
const XUSB_B: u16 = 0x2000;
const XUSB_X: u16 = 0x4000;
const XUSB_Y: u16 = 0x8000;

/// Logical gamepad outputs. Index = bit position inside [`GamepadState::buttons`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    A,
    B,
    X,
    Y,
    LeftBumper,
    RightBumper,
    LeftTrigger,
    RightTrigger,
    Back,
    Start,
    Guide,
    LeftStick,
    RightStick,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

impl Target {
    pub const ALL: [Target; 17] = [
        Target::A,
        Target::B,
        Target::X,
        Target::Y,
        Target::LeftBumper,
        Target::RightBumper,
        Target::LeftTrigger,
        Target::RightTrigger,
        Target::Back,
        Target::Start,
        Target::Guide,
        Target::LeftStick,
        Target::RightStick,
        Target::DPadUp,
        Target::DPadDown,
        Target::DPadLeft,
        Target::DPadRight,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn is_trigger(self) -> bool {
        matches!(self, Target::LeftTrigger | Target::RightTrigger)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Target::A => "A",
            Target::B => "B",
            Target::X => "X",
            Target::Y => "Y",
            Target::LeftBumper => "LB",
            Target::RightBumper => "RB",
            Target::LeftTrigger => "LT",
            Target::RightTrigger => "RT",
            Target::Back => "Back",
            Target::Start => "Start",
            Target::Guide => "Guide",
            Target::LeftStick => "L3",
            Target::RightStick => "R3",
            Target::DPadUp => "D-Pad Up",
            Target::DPadDown => "D-Pad Down",
            Target::DPadLeft => "D-Pad Left",
            Target::DPadRight => "D-Pad Right",
        }
    }
}

/// Complete controller state. Stick values are -1.0..=1.0 (Y positive = down, like
/// evdev/SDL), triggers are 0.0..=1.0, buttons is a bitmask over [`Target::index`].
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct GamepadState {
    pub left: [f32; 2],
    pub right: [f32; 2],
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub buttons: u32,
}

impl GamepadState {
    pub const fn neutral() -> Self {
        Self {
            left: [0.0, 0.0],
            right: [0.0, 0.0],
            left_trigger: 0.0,
            right_trigger: 0.0,
            buttons: 0,
        }
    }

    pub fn set(&mut self, target: Target, pressed: bool) {
        match target {
            Target::LeftTrigger => self.left_trigger = if pressed { 1.0 } else { 0.0 },
            Target::RightTrigger => self.right_trigger = if pressed { 1.0 } else { 0.0 },
            _ => {
                let bit = 1u32 << target.index();
                if pressed {
                    self.buttons |= bit;
                } else {
                    self.buttons &= !bit;
                }
            }
        }
    }

    pub fn is_pressed(&self, target: Target) -> bool {
        match target {
            Target::LeftTrigger => self.left_trigger >= 0.5,
            Target::RightTrigger => self.right_trigger >= 0.5,
            _ => self.buttons & (1u32 << target.index()) != 0,
        }
    }

    pub fn clear_buttons(&mut self) {
        self.buttons = 0;
    }

    pub fn sanitize(&mut self) {
        fn axis(value: f32) -> f32 {
            if value.is_finite() {
                value.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        }
        fn trigger(value: f32) -> f32 {
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            }
        }
        self.left = [axis(self.left[0]), axis(self.left[1])];
        self.right = [axis(self.right[0]), axis(self.right[1])];
        self.left_trigger = trigger(self.left_trigger);
        self.right_trigger = trigger(self.right_trigger);
    }
}

pub fn stick_to_raw(value: f32) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let value = value.clamp(-1.0, 1.0);
    if value < 0.0 {
        (value * 32768.0).round() as i32
    } else {
        (value * 32767.0).round() as i32
    }
}

pub fn trigger_to_raw(value: f32) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    (value.clamp(0.0, 1.0) * TRIGGER_MAX as f32).round() as i32
}

fn trigger_to_u8(value: f32) -> u8 {
    if !value.is_finite() {
        return 0;
    }
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Convert a [`GamepadState`] into an Xbox 360 (XInput) report.
///
/// XInput uses Y positive = up, so both stick Y axes are negated.
pub fn xusb_report(state: &GamepadState) -> XusbReport {
    let mut s = *state;
    s.sanitize();
    let mut buttons = 0u16;
    for (target, bit) in [
        (Target::DPadUp, XUSB_DPAD_UP),
        (Target::DPadDown, XUSB_DPAD_DOWN),
        (Target::DPadLeft, XUSB_DPAD_LEFT),
        (Target::DPadRight, XUSB_DPAD_RIGHT),
        (Target::Start, XUSB_START),
        (Target::Back, XUSB_BACK),
        (Target::LeftStick, XUSB_LEFT_THUMB),
        (Target::RightStick, XUSB_RIGHT_THUMB),
        (Target::LeftBumper, XUSB_LEFT_SHOULDER),
        (Target::RightBumper, XUSB_RIGHT_SHOULDER),
        (Target::Guide, XUSB_GUIDE),
        (Target::A, XUSB_A),
        (Target::B, XUSB_B),
        (Target::X, XUSB_X),
        (Target::Y, XUSB_Y),
    ] {
        if s.is_pressed(target) {
            buttons |= bit;
        }
    }
    XusbReport {
        buttons,
        left_trigger: trigger_to_u8(s.left_trigger),
        right_trigger: trigger_to_u8(s.right_trigger),
        thumb_lx: stick_to_raw(s.left[0]) as i16,
        thumb_ly: stick_to_raw(-s.left[1]) as i16,
        thumb_rx: stick_to_raw(s.right[0]) as i16,
        thumb_ry: stick_to_raw(-s.right[1]) as i16,
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// SDL joystick GUID of the virtual gamepad, with the CRC field zeroed as SDL
/// expects inside mapping strings (CRC is derived from the device name at runtime).
pub fn guid_string() -> String {
    let mut bytes = [0u8; 16];
    bytes[0..2].copy_from_slice(&BUS.to_le_bytes());
    bytes[4..6].copy_from_slice(&VENDOR_ID.to_le_bytes());
    bytes[8..10].copy_from_slice(&PRODUCT_ID.to_le_bytes());
    bytes[12..14].copy_from_slice(&VERSION.to_le_bytes());
    hex(&bytes)
}

/// Explicit SDL gamepad mapping for the virtual gamepad. Passed to scrcpy through
/// `SDL_GAMECONTROLLERCONFIG` so detection never depends on SDL's heuristics.
pub fn sdl_mapping_string() -> String {
    format!(
        "{guid},{name},a:b0,b:b1,x:b2,y:b3,back:b8,guide:b10,start:b9,leftstick:b11,rightstick:b12,\
         leftshoulder:b4,rightshoulder:b5,dpup:h0.1,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,leftx:a0,\
         lefty:a1,lefttrigger:a2,rightx:a3,righty:a4,righttrigger:a5,",
        guid = guid_string(),
        name = DEVICE_NAME,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_matches_documented_layout() {
        assert_eq!(guid_string(), "03000000091200005757000000010000");
        assert_eq!(guid_string().len(), 32);
    }

    #[test]
    fn mapping_references_every_axis_and_button() {
        let mapping = sdl_mapping_string();
        assert!(mapping.starts_with(&guid_string()));
        assert!(mapping.contains(DEVICE_NAME));
        for field in [
            "a:b0",
            "b:b1",
            "x:b2",
            "y:b3",
            "back:b8",
            "guide:b10",
            "start:b9",
            "leftstick:b11",
            "rightstick:b12",
            "leftshoulder:b4",
            "rightshoulder:b5",
            "dpup:h0.1",
            "dpdown:h0.4",
            "dpleft:h0.8",
            "dpright:h0.2",
            "leftx:a0",
            "lefty:a1",
            "lefttrigger:a2",
            "rightx:a3",
            "righty:a4",
            "righttrigger:a5",
        ] {
            assert!(mapping.contains(field), "missing {field}");
        }
    }

    #[test]
    fn target_indices_are_stable() {
        for (i, t) in Target::ALL.iter().enumerate() {
            assert_eq!(t.index(), i);
        }
        assert_eq!(Target::A.index(), 0);
        assert_eq!(Target::DPadRight.index(), 16);
    }

    #[test]
    fn trigger_targets_use_analog_fields() {
        let mut s = GamepadState::neutral();
        s.set(Target::LeftTrigger, true);
        assert_eq!(s.left_trigger, 1.0);
        assert!(s.is_pressed(Target::LeftTrigger));
        assert_eq!(s.buttons, 0);
        s.set(Target::LeftTrigger, false);
        assert_eq!(s.left_trigger, 0.0);
        assert!(!s.is_pressed(Target::LeftTrigger));
    }

    #[test]
    fn raw_conversion_endpoints() {
        assert_eq!(stick_to_raw(-1.0), STICK_MIN);
        assert_eq!(stick_to_raw(0.0), 0);
        assert_eq!(stick_to_raw(1.0), STICK_MAX);
        assert_eq!(trigger_to_raw(0.0), 0);
        assert_eq!(trigger_to_raw(1.0), TRIGGER_MAX);
        assert_eq!(trigger_to_raw(0.5), 16384);
        assert_eq!(stick_to_raw(f32::NAN), 0);
        assert_eq!(stick_to_raw(7.0), STICK_MAX);
    }

    #[test]
    fn sanitize_clamps_and_drops_non_finite() {
        let mut s = GamepadState::neutral();
        s.left = [2.0, f32::NAN];
        s.right = [-3.0, f32::INFINITY];
        s.left_trigger = 9.0;
        s.right_trigger = -1.0;
        s.sanitize();
        assert_eq!(s.left, [1.0, 0.0]);
        assert_eq!(s.right, [-1.0, 0.0]);
        assert_eq!(s.left_trigger, 1.0);
        assert_eq!(s.right_trigger, 0.0);
    }

    #[test]
    fn xusb_neutral_is_zero() {
        assert_eq!(xusb_report(&GamepadState::neutral()), XusbReport::default());
    }

    #[test]
    fn xusb_inverts_y_for_xinput() {
        let mut s = GamepadState::neutral();
        s.left = [0.0, -1.0];
        s.right = [1.0, 1.0];
        let r = xusb_report(&s);
        assert_eq!(
            (r.thumb_lx, r.thumb_ly, r.thumb_rx, r.thumb_ry),
            (0, 32767, 32767, -32768)
        );
    }

    #[test]
    fn xusb_buttons_and_triggers() {
        let mut s = GamepadState::neutral();
        for t in [
            Target::A,
            Target::Guide,
            Target::DPadUp,
            Target::LeftTrigger,
        ] {
            s.set(t, true);
        }
        let r = xusb_report(&s);
        assert_eq!(r.buttons, 0x1000 | 0x0400 | 0x0001);
        assert_eq!((r.left_trigger, r.right_trigger), (255, 0));
    }

    #[test]
    fn xusb_every_digital_target_has_a_distinct_bit() {
        let mut seen = 0u16;
        for target in Target::ALL {
            if target.is_trigger() {
                continue;
            }
            let mut s = GamepadState::neutral();
            s.set(target, true);
            let r = xusb_report(&s);
            assert_eq!(
                r.buttons.count_ones(),
                1,
                "{target:?} mapped to {:04x}",
                r.buttons
            );
            assert_eq!(seen & r.buttons, 0, "duplicate bit for {target:?}");
            seen |= r.buttons;
        }
        assert_eq!(seen.count_ones(), 15);
    }
}
