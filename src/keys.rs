//! Platform-neutral key codes and raw input events.
//!
//! Numeric values intentionally match Linux evdev keycodes so profile TOML
//! files, display names, and translation tests work identically on Linux and
//! Windows.

/// A physical key or button identifier using Linux evdev numbering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(pub u16);

impl Key {
    pub const KEY_ESC: Key = Key(1);
    pub const KEY_1: Key = Key(2);
    pub const KEY_2: Key = Key(3);
    pub const KEY_3: Key = Key(4);
    pub const KEY_4: Key = Key(5);
    pub const KEY_5: Key = Key(6);
    pub const KEY_6: Key = Key(7);
    pub const KEY_7: Key = Key(8);
    pub const KEY_8: Key = Key(9);
    pub const KEY_9: Key = Key(10);
    pub const KEY_0: Key = Key(11);
    pub const KEY_MINUS: Key = Key(12);
    pub const KEY_EQUAL: Key = Key(13);
    pub const KEY_BACKSPACE: Key = Key(14);
    pub const KEY_TAB: Key = Key(15);
    pub const KEY_Q: Key = Key(16);
    pub const KEY_W: Key = Key(17);
    pub const KEY_E: Key = Key(18);
    pub const KEY_R: Key = Key(19);
    pub const KEY_T: Key = Key(20);
    pub const KEY_Y: Key = Key(21);
    pub const KEY_U: Key = Key(22);
    pub const KEY_I: Key = Key(23);
    pub const KEY_O: Key = Key(24);
    pub const KEY_P: Key = Key(25);
    pub const KEY_LEFTBRACE: Key = Key(26);
    pub const KEY_RIGHTBRACE: Key = Key(27);
    pub const KEY_ENTER: Key = Key(28);
    pub const KEY_LEFTCTRL: Key = Key(29);
    pub const KEY_A: Key = Key(30);
    pub const KEY_S: Key = Key(31);
    pub const KEY_D: Key = Key(32);
    pub const KEY_F: Key = Key(33);
    pub const KEY_G: Key = Key(34);
    pub const KEY_H: Key = Key(35);
    pub const KEY_J: Key = Key(36);
    pub const KEY_K: Key = Key(37);
    pub const KEY_L: Key = Key(38);
    pub const KEY_SEMICOLON: Key = Key(39);
    pub const KEY_APOSTROPHE: Key = Key(40);
    pub const KEY_GRAVE: Key = Key(41);
    pub const KEY_LEFTSHIFT: Key = Key(42);
    pub const KEY_BACKSLASH: Key = Key(43);
    pub const KEY_Z: Key = Key(44);
    pub const KEY_X: Key = Key(45);
    pub const KEY_C: Key = Key(46);
    pub const KEY_V: Key = Key(47);
    pub const KEY_B: Key = Key(48);
    pub const KEY_N: Key = Key(49);
    pub const KEY_M: Key = Key(50);
    pub const KEY_COMMA: Key = Key(51);
    pub const KEY_DOT: Key = Key(52);
    pub const KEY_SLASH: Key = Key(53);
    pub const KEY_RIGHTSHIFT: Key = Key(54);
    pub const KEY_KPASTERISK: Key = Key(55);
    pub const KEY_LEFTALT: Key = Key(56);
    pub const KEY_SPACE: Key = Key(57);
    pub const KEY_CAPSLOCK: Key = Key(58);
    pub const KEY_F1: Key = Key(59);
    pub const KEY_F2: Key = Key(60);
    pub const KEY_F3: Key = Key(61);
    pub const KEY_F4: Key = Key(62);
    pub const KEY_F5: Key = Key(63);
    pub const KEY_F6: Key = Key(64);
    pub const KEY_F7: Key = Key(65);
    pub const KEY_F8: Key = Key(66);
    pub const KEY_F9: Key = Key(67);
    pub const KEY_F10: Key = Key(68);
    pub const KEY_NUMLOCK: Key = Key(69);
    pub const KEY_SCROLLLOCK: Key = Key(70);
    pub const KEY_KP7: Key = Key(71);
    pub const KEY_KP8: Key = Key(72);
    pub const KEY_KP9: Key = Key(73);
    pub const KEY_KPMINUS: Key = Key(74);
    pub const KEY_KP4: Key = Key(75);
    pub const KEY_KP5: Key = Key(76);
    pub const KEY_KP6: Key = Key(77);
    pub const KEY_KPPLUS: Key = Key(78);
    pub const KEY_KP1: Key = Key(79);
    pub const KEY_KP2: Key = Key(80);
    pub const KEY_KP3: Key = Key(81);
    pub const KEY_KP0: Key = Key(82);
    pub const KEY_KPDOT: Key = Key(83);
    pub const KEY_102ND: Key = Key(86);
    pub const KEY_F11: Key = Key(87);
    pub const KEY_F12: Key = Key(88);
    pub const KEY_KPENTER: Key = Key(96);
    pub const KEY_RIGHTCTRL: Key = Key(97);
    pub const KEY_KPSLASH: Key = Key(98);
    pub const KEY_SYSRQ: Key = Key(99);
    pub const KEY_RIGHTALT: Key = Key(100);
    pub const KEY_HOME: Key = Key(102);
    pub const KEY_UP: Key = Key(103);
    pub const KEY_PAGEUP: Key = Key(104);
    pub const KEY_LEFT: Key = Key(105);
    pub const KEY_RIGHT: Key = Key(106);
    pub const KEY_END: Key = Key(107);
    pub const KEY_DOWN: Key = Key(108);
    pub const KEY_PAGEDOWN: Key = Key(109);
    pub const KEY_INSERT: Key = Key(110);
    pub const KEY_DELETE: Key = Key(111);
    pub const KEY_MUTE: Key = Key(113);
    pub const KEY_VOLUMEDOWN: Key = Key(114);
    pub const KEY_VOLUMEUP: Key = Key(115);
    pub const KEY_LEFTMETA: Key = Key(125);
    pub const KEY_RIGHTMETA: Key = Key(126);
    pub const KEY_COMPOSE: Key = Key(127);
    pub const KEY_F13: Key = Key(183);
    pub const KEY_F14: Key = Key(184);
    pub const KEY_F15: Key = Key(185);
    pub const KEY_F16: Key = Key(186);
    pub const KEY_F17: Key = Key(187);
    pub const KEY_F18: Key = Key(188);
    pub const KEY_F19: Key = Key(189);
    pub const KEY_F20: Key = Key(190);
    pub const KEY_F21: Key = Key(191);
    pub const KEY_F22: Key = Key(192);
    pub const KEY_F23: Key = Key(193);
    pub const KEY_F24: Key = Key(194);

    pub const BTN_LEFT: Key = Key(0x110);
    pub const BTN_RIGHT: Key = Key(0x111);
    pub const BTN_MIDDLE: Key = Key(0x112);
    pub const BTN_SIDE: Key = Key(0x113);
    pub const BTN_EXTRA: Key = Key(0x114);

    pub const BTN_TOOL_FINGER: Key = Key(0x145);
    pub const BTN_TOOL_QUINTTAP: Key = Key(0x148);
    pub const BTN_TOUCH: Key = Key(0x14a);
    pub const BTN_TOOL_DOUBLETAP: Key = Key(0x14d);
    pub const BTN_TOOL_TRIPLETAP: Key = Key(0x14e);
    pub const BTN_TOOL_QUADTAP: Key = Key(0x14f);

    pub fn raw_name(self) -> Option<&'static str> {
        RAW_NAMES
            .iter()
            .find(|(_, key)| *key == self)
            .map(|(name, _)| *name)
    }

    pub fn from_raw_name(name: &str) -> Option<Key> {
        RAW_NAMES
            .iter()
            .find(|(raw, _)| raw.eq_ignore_ascii_case(name))
            .map(|(_, key)| *key)
    }
}

const RAW_NAMES: &[(&str, Key)] = &[
    ("KEY_ESC", Key::KEY_ESC),
    ("KEY_1", Key::KEY_1),
    ("KEY_2", Key::KEY_2),
    ("KEY_3", Key::KEY_3),
    ("KEY_4", Key::KEY_4),
    ("KEY_5", Key::KEY_5),
    ("KEY_6", Key::KEY_6),
    ("KEY_7", Key::KEY_7),
    ("KEY_8", Key::KEY_8),
    ("KEY_9", Key::KEY_9),
    ("KEY_0", Key::KEY_0),
    ("KEY_MINUS", Key::KEY_MINUS),
    ("KEY_EQUAL", Key::KEY_EQUAL),
    ("KEY_BACKSPACE", Key::KEY_BACKSPACE),
    ("KEY_TAB", Key::KEY_TAB),
    ("KEY_Q", Key::KEY_Q),
    ("KEY_W", Key::KEY_W),
    ("KEY_E", Key::KEY_E),
    ("KEY_R", Key::KEY_R),
    ("KEY_T", Key::KEY_T),
    ("KEY_Y", Key::KEY_Y),
    ("KEY_U", Key::KEY_U),
    ("KEY_I", Key::KEY_I),
    ("KEY_O", Key::KEY_O),
    ("KEY_P", Key::KEY_P),
    ("KEY_LEFTBRACE", Key::KEY_LEFTBRACE),
    ("KEY_RIGHTBRACE", Key::KEY_RIGHTBRACE),
    ("KEY_ENTER", Key::KEY_ENTER),
    ("KEY_LEFTCTRL", Key::KEY_LEFTCTRL),
    ("KEY_A", Key::KEY_A),
    ("KEY_S", Key::KEY_S),
    ("KEY_D", Key::KEY_D),
    ("KEY_F", Key::KEY_F),
    ("KEY_G", Key::KEY_G),
    ("KEY_H", Key::KEY_H),
    ("KEY_J", Key::KEY_J),
    ("KEY_K", Key::KEY_K),
    ("KEY_L", Key::KEY_L),
    ("KEY_SEMICOLON", Key::KEY_SEMICOLON),
    ("KEY_APOSTROPHE", Key::KEY_APOSTROPHE),
    ("KEY_GRAVE", Key::KEY_GRAVE),
    ("KEY_LEFTSHIFT", Key::KEY_LEFTSHIFT),
    ("KEY_BACKSLASH", Key::KEY_BACKSLASH),
    ("KEY_Z", Key::KEY_Z),
    ("KEY_X", Key::KEY_X),
    ("KEY_C", Key::KEY_C),
    ("KEY_V", Key::KEY_V),
    ("KEY_B", Key::KEY_B),
    ("KEY_N", Key::KEY_N),
    ("KEY_M", Key::KEY_M),
    ("KEY_COMMA", Key::KEY_COMMA),
    ("KEY_DOT", Key::KEY_DOT),
    ("KEY_SLASH", Key::KEY_SLASH),
    ("KEY_RIGHTSHIFT", Key::KEY_RIGHTSHIFT),
    ("KEY_KPASTERISK", Key::KEY_KPASTERISK),
    ("KEY_LEFTALT", Key::KEY_LEFTALT),
    ("KEY_SPACE", Key::KEY_SPACE),
    ("KEY_CAPSLOCK", Key::KEY_CAPSLOCK),
    ("KEY_F1", Key::KEY_F1),
    ("KEY_F2", Key::KEY_F2),
    ("KEY_F3", Key::KEY_F3),
    ("KEY_F4", Key::KEY_F4),
    ("KEY_F5", Key::KEY_F5),
    ("KEY_F6", Key::KEY_F6),
    ("KEY_F7", Key::KEY_F7),
    ("KEY_F8", Key::KEY_F8),
    ("KEY_F9", Key::KEY_F9),
    ("KEY_F10", Key::KEY_F10),
    ("KEY_NUMLOCK", Key::KEY_NUMLOCK),
    ("KEY_SCROLLLOCK", Key::KEY_SCROLLLOCK),
    ("KEY_KP7", Key::KEY_KP7),
    ("KEY_KP8", Key::KEY_KP8),
    ("KEY_KP9", Key::KEY_KP9),
    ("KEY_KPMINUS", Key::KEY_KPMINUS),
    ("KEY_KP4", Key::KEY_KP4),
    ("KEY_KP5", Key::KEY_KP5),
    ("KEY_KP6", Key::KEY_KP6),
    ("KEY_KPPLUS", Key::KEY_KPPLUS),
    ("KEY_KP1", Key::KEY_KP1),
    ("KEY_KP2", Key::KEY_KP2),
    ("KEY_KP3", Key::KEY_KP3),
    ("KEY_KP0", Key::KEY_KP0),
    ("KEY_KPDOT", Key::KEY_KPDOT),
    ("KEY_102ND", Key::KEY_102ND),
    ("KEY_F11", Key::KEY_F11),
    ("KEY_F12", Key::KEY_F12),
    ("KEY_KPENTER", Key::KEY_KPENTER),
    ("KEY_RIGHTCTRL", Key::KEY_RIGHTCTRL),
    ("KEY_KPSLASH", Key::KEY_KPSLASH),
    ("KEY_SYSRQ", Key::KEY_SYSRQ),
    ("KEY_RIGHTALT", Key::KEY_RIGHTALT),
    ("KEY_HOME", Key::KEY_HOME),
    ("KEY_UP", Key::KEY_UP),
    ("KEY_PAGEUP", Key::KEY_PAGEUP),
    ("KEY_LEFT", Key::KEY_LEFT),
    ("KEY_RIGHT", Key::KEY_RIGHT),
    ("KEY_END", Key::KEY_END),
    ("KEY_DOWN", Key::KEY_DOWN),
    ("KEY_PAGEDOWN", Key::KEY_PAGEDOWN),
    ("KEY_INSERT", Key::KEY_INSERT),
    ("KEY_DELETE", Key::KEY_DELETE),
    ("KEY_MUTE", Key::KEY_MUTE),
    ("KEY_VOLUMEDOWN", Key::KEY_VOLUMEDOWN),
    ("KEY_VOLUMEUP", Key::KEY_VOLUMEUP),
    ("KEY_LEFTMETA", Key::KEY_LEFTMETA),
    ("KEY_RIGHTMETA", Key::KEY_RIGHTMETA),
    ("KEY_COMPOSE", Key::KEY_COMPOSE),
    ("KEY_F13", Key::KEY_F13),
    ("KEY_F14", Key::KEY_F14),
    ("KEY_F15", Key::KEY_F15),
    ("KEY_F16", Key::KEY_F16),
    ("KEY_F17", Key::KEY_F17),
    ("KEY_F18", Key::KEY_F18),
    ("KEY_F19", Key::KEY_F19),
    ("KEY_F20", Key::KEY_F20),
    ("KEY_F21", Key::KEY_F21),
    ("KEY_F22", Key::KEY_F22),
    ("KEY_F23", Key::KEY_F23),
    ("KEY_F24", Key::KEY_F24),
    ("BTN_LEFT", Key::BTN_LEFT),
    ("BTN_RIGHT", Key::BTN_RIGHT),
    ("BTN_MIDDLE", Key::BTN_MIDDLE),
    ("BTN_SIDE", Key::BTN_SIDE),
    ("BTN_EXTRA", Key::BTN_EXTRA),
    ("BTN_TOOL_FINGER", Key::BTN_TOOL_FINGER),
    ("BTN_TOOL_QUINTTAP", Key::BTN_TOOL_QUINTTAP),
    ("BTN_TOUCH", Key::BTN_TOUCH),
    ("BTN_TOOL_DOUBLETAP", Key::BTN_TOOL_DOUBLETAP),
    ("BTN_TOOL_TRIPLETAP", Key::BTN_TOOL_TRIPLETAP),
    ("BTN_TOOL_QUADTAP", Key::BTN_TOOL_QUADTAP),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Key,
    Rel,
    Abs,
    Syn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawEvent {
    pub kind: EventKind,
    pub code: u16,
    pub value: i32,
}

impl RawEvent {
    pub const REL_X: u16 = 0;
    pub const REL_Y: u16 = 1;
    pub const REL_WHEEL: u16 = 8;
    pub const ABS_X: u16 = 0;
    pub const ABS_Y: u16 = 1;
    pub const SYN_REPORT: u16 = 0;

    pub const fn key(key: Key, value: i32) -> Self {
        Self {
            kind: EventKind::Key,
            code: key.0,
            value,
        }
    }

    pub const fn rel(code: u16, value: i32) -> Self {
        Self {
            kind: EventKind::Rel,
            code,
            value,
        }
    }

    pub const fn abs(code: u16, value: i32) -> Self {
        Self {
            kind: EventKind::Abs,
            code,
            value,
        }
    }

    pub const fn syn_report() -> Self {
        Self {
            kind: EventKind::Syn,
            code: Self::SYN_REPORT,
            value: 0,
        }
    }
}

/// Map a Windows set-1 scancode (and its `E0` extended flag) onto a Linux
/// keycode. Returns `None` for unassigned and synthetic codes (such as AltGr's
/// fake LeftCtrl `0x21D` and extended fake shifts `E0 2A` / `E0 36`).
pub fn from_win_scancode(scan: u16, extended: bool) -> Option<Key> {
    if scan == 0 || scan > 0xFF {
        return None;
    }
    if extended {
        return Some(match scan {
            0x1C => Key::KEY_KPENTER,
            0x1D => Key::KEY_RIGHTCTRL,
            0x20 => Key::KEY_MUTE,
            0x2E => Key::KEY_VOLUMEDOWN,
            0x30 => Key::KEY_VOLUMEUP,
            0x35 => Key::KEY_KPSLASH,
            0x37 => Key::KEY_SYSRQ,
            0x38 => Key::KEY_RIGHTALT,
            0x47 => Key::KEY_HOME,
            0x48 => Key::KEY_UP,
            0x49 => Key::KEY_PAGEUP,
            0x4B => Key::KEY_LEFT,
            0x4D => Key::KEY_RIGHT,
            0x4F => Key::KEY_END,
            0x50 => Key::KEY_DOWN,
            0x51 => Key::KEY_PAGEDOWN,
            0x52 => Key::KEY_INSERT,
            0x53 => Key::KEY_DELETE,
            0x5B => Key::KEY_LEFTMETA,
            0x5C => Key::KEY_RIGHTMETA,
            0x5D => Key::KEY_COMPOSE,
            _ => return None,
        });
    }
    match scan {
        0x01..=0x53 | 0x56..=0x58 => Some(Key(scan)),
        0x64..=0x6E => Some(Key(Key::KEY_F13.0 + (scan - 0x64))),
        0x76 => Some(Key::KEY_F24),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_values_match_linux_codes() {
        assert_eq!(Key::KEY_ESC.0, 1);
        assert_eq!(Key::KEY_W.0, 17);
        assert_eq!(Key::KEY_RIGHTALT.0, 100);
        assert_eq!(Key::KEY_F13.0, 183);
        assert_eq!(Key::BTN_LEFT.0, 0x110);
    }

    #[test]
    fn raw_names_round_trip() {
        for key in [
            Key::KEY_F13,
            Key::KEY_F24,
            Key::KEY_KPENTER,
            Key::BTN_SIDE,
            Key::KEY_W,
        ] {
            assert_eq!(Key::from_raw_name(key.raw_name().unwrap()), Some(key));
        }
        assert_eq!(Key::from_raw_name("KEY_NOPE"), None);
    }

    #[test]
    fn win_scancode_maps_main_block_and_extended_keys() {
        assert_eq!(from_win_scancode(0x11, false), Some(Key::KEY_W));
        assert_eq!(from_win_scancode(0x48, false), Some(Key::KEY_KP8));
        assert_eq!(from_win_scancode(0x48, true), Some(Key::KEY_UP));
        assert_eq!(from_win_scancode(0x38, true), Some(Key::KEY_RIGHTALT));
        assert_eq!(from_win_scancode(0x1D, false), Some(Key::KEY_LEFTCTRL));
        assert_eq!(from_win_scancode(0x64, false), Some(Key::KEY_F13));
        assert_eq!(from_win_scancode(0x76, false), Some(Key::KEY_F24));
        assert_eq!(from_win_scancode(0x56, false), Some(Key::KEY_102ND));
    }

    #[test]
    fn win_scancode_ignores_synthetic_ctrl_and_fake_shifts() {
        assert_eq!(from_win_scancode(0x21D, false), None);
        assert_eq!(from_win_scancode(0x2A, true), None);
        assert_eq!(from_win_scancode(0x36, true), None);
        assert_eq!(from_win_scancode(0, false), None);
    }
}
