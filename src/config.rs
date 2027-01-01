//! User configuration: tuning values, bindings and whole profiles.
//!
//! Profiles are plain TOML files in `$XDG_CONFIG_HOME/wuwa-bridge/profiles/`.
//! Input sources are written as human-readable strings (`"W"`, `"Space"`,
//! `"LMB"`, `"WheelUp"`, or raw evdev names such as `"KEY_F13"`).

use crate::keys::Key;
use serde::de::{self, Deserializer};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::gamepad::Target;

pub const DEFAULT_PROFILE_NAME: &str = "Wuthering Waves";
pub const PROFILE_EXTENSION: &str = "toml";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// One physical input that can be bound to a gamepad target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputSource {
    Key(Key),
    MouseButton(MouseButton),
    WheelUp,
    WheelDown,
}

const KEY_NAMES: &[(&str, Key)] = &[
    ("Esc", Key::KEY_ESC),
    ("1", Key::KEY_1),
    ("2", Key::KEY_2),
    ("3", Key::KEY_3),
    ("4", Key::KEY_4),
    ("5", Key::KEY_5),
    ("6", Key::KEY_6),
    ("7", Key::KEY_7),
    ("8", Key::KEY_8),
    ("9", Key::KEY_9),
    ("0", Key::KEY_0),
    ("Minus", Key::KEY_MINUS),
    ("Equal", Key::KEY_EQUAL),
    ("Backspace", Key::KEY_BACKSPACE),
    ("Tab", Key::KEY_TAB),
    ("Q", Key::KEY_Q),
    ("W", Key::KEY_W),
    ("E", Key::KEY_E),
    ("R", Key::KEY_R),
    ("T", Key::KEY_T),
    ("Y", Key::KEY_Y),
    ("U", Key::KEY_U),
    ("I", Key::KEY_I),
    ("O", Key::KEY_O),
    ("P", Key::KEY_P),
    ("LeftBracket", Key::KEY_LEFTBRACE),
    ("RightBracket", Key::KEY_RIGHTBRACE),
    ("Enter", Key::KEY_ENTER),
    ("LeftCtrl", Key::KEY_LEFTCTRL),
    ("A", Key::KEY_A),
    ("S", Key::KEY_S),
    ("D", Key::KEY_D),
    ("F", Key::KEY_F),
    ("G", Key::KEY_G),
    ("H", Key::KEY_H),
    ("J", Key::KEY_J),
    ("K", Key::KEY_K),
    ("L", Key::KEY_L),
    ("Semicolon", Key::KEY_SEMICOLON),
    ("Apostrophe", Key::KEY_APOSTROPHE),
    ("Grave", Key::KEY_GRAVE),
    ("LeftShift", Key::KEY_LEFTSHIFT),
    ("Backslash", Key::KEY_BACKSLASH),
    ("Z", Key::KEY_Z),
    ("X", Key::KEY_X),
    ("C", Key::KEY_C),
    ("V", Key::KEY_V),
    ("B", Key::KEY_B),
    ("N", Key::KEY_N),
    ("M", Key::KEY_M),
    ("Comma", Key::KEY_COMMA),
    ("Dot", Key::KEY_DOT),
    ("Slash", Key::KEY_SLASH),
    ("RightShift", Key::KEY_RIGHTSHIFT),
    ("LeftAlt", Key::KEY_LEFTALT),
    ("Space", Key::KEY_SPACE),
    ("CapsLock", Key::KEY_CAPSLOCK),
    ("F1", Key::KEY_F1),
    ("F2", Key::KEY_F2),
    ("F3", Key::KEY_F3),
    ("F4", Key::KEY_F4),
    ("F5", Key::KEY_F5),
    ("F6", Key::KEY_F6),
    ("F7", Key::KEY_F7),
    ("F8", Key::KEY_F8),
    ("F9", Key::KEY_F9),
    ("F10", Key::KEY_F10),
    ("F11", Key::KEY_F11),
    ("F12", Key::KEY_F12),
    ("RightCtrl", Key::KEY_RIGHTCTRL),
    ("RightAlt", Key::KEY_RIGHTALT),
    ("Home", Key::KEY_HOME),
    ("Up", Key::KEY_UP),
    ("PageUp", Key::KEY_PAGEUP),
    ("Left", Key::KEY_LEFT),
    ("Right", Key::KEY_RIGHT),
    ("End", Key::KEY_END),
    ("Down", Key::KEY_DOWN),
    ("PageDown", Key::KEY_PAGEDOWN),
    ("Insert", Key::KEY_INSERT),
    ("Delete", Key::KEY_DELETE),
    ("NumLock", Key::KEY_NUMLOCK),
    ("ScrollLock", Key::KEY_SCROLLLOCK),
    ("PrintScreen", Key::KEY_SYSRQ),
    ("LeftMeta", Key::KEY_LEFTMETA),
    ("RightMeta", Key::KEY_RIGHTMETA),
    ("Mute", Key::KEY_MUTE),
    ("VolumeDown", Key::KEY_VOLUMEDOWN),
    ("VolumeUp", Key::KEY_VOLUMEUP),
];

pub fn key_display_name(code: Key) -> String {
    if let Some((name, _)) = KEY_NAMES.iter().find(|(_, c)| *c == code) {
        return (*name).to_string();
    }
    if let Some(raw) = code.raw_name() {
        raw.to_string()
    } else {
        format!("Key({})", code.0)
    }
}

impl InputSource {
    pub const MOUSE_LEFT: InputSource = InputSource::MouseButton(MouseButton::Left);
    pub const MOUSE_RIGHT: InputSource = InputSource::MouseButton(MouseButton::Right);
    pub const MOUSE_MIDDLE: InputSource = InputSource::MouseButton(MouseButton::Middle);

    pub fn parse(text: &str) -> Result<Self, String> {
        let trimmed = text.trim();
        match trimmed.to_ascii_lowercase().as_str() {
            "lmb" | "mouseleft" | "mouse_left" | "mouse left" => return Ok(Self::MOUSE_LEFT),
            "rmb" | "mouseright" | "mouse_right" | "mouse right" => return Ok(Self::MOUSE_RIGHT),
            "mmb" | "mousemiddle" | "mouse_middle" | "mouse middle" => {
                return Ok(Self::MOUSE_MIDDLE)
            }
            "wheelup" | "wheel_up" | "wheel up" => return Ok(InputSource::WheelUp),
            "wheeldown" | "wheel_down" | "wheel down" => return Ok(InputSource::WheelDown),
            _ => {}
        }
        if let Some((_, code)) = KEY_NAMES
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(trimmed))
        {
            return Ok(InputSource::Key(*code));
        }
        if let Some(key) = Key::from_raw_name(trimmed) {
            return Ok(InputSource::Key(key));
        }
        if let Some(inner) = trimmed
            .strip_prefix("Key(")
            .and_then(|s| s.strip_suffix(')'))
        {
            if let Ok(code) = inner.trim().parse::<u16>() {
                return Ok(InputSource::Key(Key(code)));
            }
        }
        Err(format!("unknown input source \"{text}\""))
    }

    pub fn label(&self) -> String {
        match self {
            InputSource::Key(code) => key_display_name(*code),
            InputSource::MouseButton(MouseButton::Left) => "LMB".to_string(),
            InputSource::MouseButton(MouseButton::Right) => "RMB".to_string(),
            InputSource::MouseButton(MouseButton::Middle) => "MMB".to_string(),
            InputSource::WheelUp => "WheelUp".to_string(),
            InputSource::WheelDown => "WheelDown".to_string(),
        }
    }
}

impl fmt::Display for InputSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label())
    }
}

impl Serialize for InputSource {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.label())
    }
}

impl<'de> Deserialize<'de> for InputSource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        InputSource::parse(&text).map_err(de::Error::custom)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MovementSettings {
    pub up: InputSource,
    pub down: InputSource,
    pub left: InputSource,
    pub right: InputSource,
    /// Radial deadzone in 0..0.9.
    pub deadzone: f32,
    /// Output scale, 0.1..1.0.
    pub sensitivity: f32,
    /// Response curve exponent applied after the deadzone (1.0 = linear).
    pub curve: f32,
    /// How fast deflection can change: 1.0 = full deflection per second, 0 = instant.
    pub ramp_per_second: f32,
}

impl Default for MovementSettings {
    fn default() -> Self {
        Self {
            up: InputSource::Key(Key::KEY_W),
            down: InputSource::Key(Key::KEY_S),
            left: InputSource::Key(Key::KEY_A),
            right: InputSource::Key(Key::KEY_D),
            deadzone: 0.12,
            sensitivity: 1.0,
            curve: 1.0,
            ramp_per_second: 10.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MouseSettings {
    /// Stick units per mouse count on X.
    pub sensitivity_x: f32,
    /// Stick units per mouse count on Y.
    pub sensitivity_y: f32,
    /// Multiplies both axes.
    pub multiplier: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    /// Exponential moving average factor, 0.05..1.0 (higher = snappier).
    pub smoothing: f32,
    /// Radial deadzone in 0..0.9.
    pub deadzone: f32,
    /// Response curve exponent (1.0 = linear).
    pub curve: f32,
    /// Maximum stick magnitude, 0.1..1.0.
    pub max_speed: f32,
    /// Exponential decay rate (per second) once the mouse stops moving.
    pub decay_per_second: f32,
}

impl Default for MouseSettings {
    fn default() -> Self {
        Self {
            sensitivity_x: 0.01,
            sensitivity_y: 0.01,
            multiplier: 1.0,
            invert_x: false,
            invert_y: false,
            smoothing: 0.4,
            deadzone: 0.1,
            curve: 1.0,
            max_speed: 1.0,
            decay_per_second: 14.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Bindings {
    pub a: InputSource,
    pub b: InputSource,
    pub x: InputSource,
    pub y: InputSource,
    pub left_bumper: InputSource,
    pub right_bumper: InputSource,
    pub left_trigger: InputSource,
    pub right_trigger: InputSource,
    pub back: InputSource,
    pub start: InputSource,
    pub guide: InputSource,
    pub left_stick: InputSource,
    pub right_stick: InputSource,
    pub dpad_up: InputSource,
    pub dpad_down: InputSource,
    pub dpad_left: InputSource,
    pub dpad_right: InputSource,
}

impl Default for Bindings {
    fn default() -> Self {
        Self {
            a: InputSource::Key(Key::KEY_SPACE),
            b: InputSource::Key(Key::KEY_E),
            x: InputSource::Key(Key::KEY_Q),
            y: InputSource::Key(Key::KEY_F),
            left_bumper: InputSource::Key(Key::KEY_1),
            right_bumper: InputSource::Key(Key::KEY_2),
            left_trigger: InputSource::Key(Key::KEY_LEFTSHIFT),
            right_trigger: InputSource::MOUSE_RIGHT,
            back: InputSource::Key(Key::KEY_TAB),
            start: InputSource::Key(Key::KEY_ESC),
            guide: InputSource::Key(Key::KEY_3),
            left_stick: InputSource::Key(Key::KEY_C),
            right_stick: InputSource::Key(Key::KEY_V),
            dpad_up: InputSource::Key(Key::KEY_UP),
            dpad_down: InputSource::Key(Key::KEY_DOWN),
            dpad_left: InputSource::Key(Key::KEY_LEFT),
            dpad_right: InputSource::Key(Key::KEY_RIGHT),
        }
    }
}

impl Bindings {
    pub fn get(&self, target: Target) -> Option<&InputSource> {
        Some(match target {
            Target::A => &self.a,
            Target::B => &self.b,
            Target::X => &self.x,
            Target::Y => &self.y,
            Target::LeftBumper => &self.left_bumper,
            Target::RightBumper => &self.right_bumper,
            Target::LeftTrigger => &self.left_trigger,
            Target::RightTrigger => &self.right_trigger,
            Target::Back => &self.back,
            Target::Start => &self.start,
            Target::Guide => &self.guide,
            Target::LeftStick => &self.left_stick,
            Target::RightStick => &self.right_stick,
            Target::DPadUp => &self.dpad_up,
            Target::DPadDown => &self.dpad_down,
            Target::DPadLeft => &self.dpad_left,
            Target::DPadRight => &self.dpad_right,
        })
    }

    pub fn get_mut(&mut self, target: Target) -> Option<&mut InputSource> {
        Some(match target {
            Target::A => &mut self.a,
            Target::B => &mut self.b,
            Target::X => &mut self.x,
            Target::Y => &mut self.y,
            Target::LeftBumper => &mut self.left_bumper,
            Target::RightBumper => &mut self.right_bumper,
            Target::LeftTrigger => &mut self.left_trigger,
            Target::RightTrigger => &mut self.right_trigger,
            Target::Back => &mut self.back,
            Target::Start => &mut self.start,
            Target::Guide => &mut self.guide,
            Target::LeftStick => &mut self.left_stick,
            Target::RightStick => &mut self.right_stick,
            Target::DPadUp => &mut self.dpad_up,
            Target::DPadDown => &mut self.dpad_down,
            Target::DPadLeft => &mut self.dpad_left,
            Target::DPadRight => &mut self.dpad_right,
        })
    }

    /// Every button/trigger/D-pad binding in display order.
    pub fn all(&self) -> Vec<(Target, &InputSource)> {
        Target::ALL
            .iter()
            .map(|t| (*t, self.get(*t).unwrap()))
            .collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub movement: MovementSettings,
    pub mouse: MouseSettings,
    pub bindings: Bindings,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: DEFAULT_PROFILE_NAME.to_string(),
            movement: MovementSettings::default(),
            mouse: MouseSettings::default(),
            bindings: Bindings::default(),
        }
    }
}

impl Profile {
    /// Clamp every tunable into its supported range. Applied after loading and
    /// before saving so a malformed value can never destabilize the engine.
    pub fn sanitize(&mut self) {
        let m = &mut self.movement;
        m.deadzone = clamp_or(m.deadzone, 0.0, 0.9, 0.0);
        m.sensitivity = clamp_or(m.sensitivity, 0.05, 1.0, 1.0);
        m.curve = clamp_or(m.curve, 0.25, 5.0, 1.0);
        m.ramp_per_second = clamp_or(m.ramp_per_second, 0.0, 100.0, 10.0);

        let ms = &mut self.mouse;
        ms.sensitivity_x = clamp_or(ms.sensitivity_x.abs(), 0.0001, 1.0, 0.01);
        ms.sensitivity_y = clamp_or(ms.sensitivity_y.abs(), 0.0001, 1.0, 0.01);
        ms.multiplier = clamp_or(ms.multiplier, 0.05, 10.0, 1.0);
        ms.smoothing = clamp_or(ms.smoothing, 0.05, 1.0, 0.4);
        ms.deadzone = clamp_or(ms.deadzone, 0.0, 0.9, 0.0);
        ms.curve = clamp_or(ms.curve, 0.25, 5.0, 1.0);
        ms.max_speed = clamp_or(ms.max_speed, 0.05, 1.0, 1.0);
        ms.decay_per_second = clamp_or(ms.decay_per_second, 0.0, 100.0, 14.0);
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_toml(text: &str) -> Result<Self, String> {
        let mut profile: Profile = toml::from_str(text).map_err(|e| e.to_string())?;
        profile.sanitize();
        Ok(profile)
    }
}

fn clamp_or(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// Config directory: `%APPDATA%\wuwa-bridge` on Windows,
/// `$XDG_CONFIG_HOME/wuwa-bridge` (or `~/.config/wuwa-bridge`) on Linux.
pub fn config_dir() -> PathBuf {
    config_dir_from(|key| std::env::var_os(key))
}

pub(crate) fn config_dir_from(get: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(appdata) = get("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join("wuwa-bridge");
            }
        }
        let home = get("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        home.join("AppData").join("Roaming").join("wuwa-bridge")
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = get("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("wuwa-bridge");
            }
        }
        let home = get("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".config").join("wuwa-bridge")
    }
}

pub fn profiles_dir() -> PathBuf {
    config_dir().join("profiles")
}

pub fn profile_path(name: &str) -> PathBuf {
    profiles_dir().join(format!("{name}.{PROFILE_EXTENSION}"))
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "profile".to_string()
    } else {
        trimmed
    }
}

/// File stem to use for a profile name (ASCII lowercase, dashes).
pub fn profile_file_stem(name: &str) -> String {
    slugify(name)
}

pub fn load_profile(path: &Path) -> Result<Profile, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Profile::from_toml(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn save_profile(path: &Path, profile: &Profile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let mut clean = profile.clone();
    clean.sanitize();
    let text = toml::to_string_pretty(&clean).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn list_profiles_in(dir: &Path) -> Vec<(PathBuf, Profile)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some(PROFILE_EXTENSION) {
            continue;
        }
        if let Ok(profile) = load_profile(&path) {
            out.push((path, profile));
        }
    }
    out.sort_by_key(|a| a.1.name.to_lowercase());
    out
}

/// Make sure the default profile exists, then list all profiles.
pub fn ensure_default_profile(dir: &Path) -> Vec<(PathBuf, Profile)> {
    let mut profiles = list_profiles_in(dir);
    if profiles.is_empty() {
        let profile = Profile::default();
        let path = dir.join(format!("{DEFAULT_PROFILE_NAME}.{PROFILE_EXTENSION}"));
        if save_profile(&path, &profile).is_ok() {
            profiles.push((path, profile));
        }
    }
    profiles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_round_trips_through_toml() {
        let profile = Profile::default();
        let text = profile.to_toml();
        let parsed = Profile::from_toml(&text).unwrap();
        assert_eq!(parsed, profile);
    }

    #[test]
    fn input_source_round_trips_as_string() {
        for source in [
            InputSource::Key(Key::KEY_W),
            InputSource::Key(Key::KEY_SPACE),
            InputSource::Key(Key::KEY_F12),
            InputSource::MOUSE_LEFT,
            InputSource::MOUSE_RIGHT,
            InputSource::MOUSE_MIDDLE,
            InputSource::WheelUp,
            InputSource::WheelDown,
            InputSource::Key(Key::KEY_F13),
        ] {
            let text = source.to_string();
            assert_eq!(InputSource::parse(&text).unwrap(), source, "{text}");
        }
    }

    #[test]
    fn binding_names_are_human_readable() {
        assert_eq!(InputSource::Key(Key::KEY_W).to_string(), "W");
        assert_eq!(InputSource::Key(Key::KEY_SPACE).to_string(), "Space");
        assert_eq!(InputSource::MOUSE_RIGHT.to_string(), "RMB");
        assert_eq!(
            InputSource::parse("mouse_left").unwrap(),
            InputSource::MOUSE_LEFT
        );
        assert_eq!(
            InputSource::parse("KEY_F13").unwrap(),
            InputSource::Key(Key::KEY_F13)
        );
        assert!(InputSource::parse("not-a-key").is_err());
    }

    #[test]
    fn defaults_cover_every_target() {
        let bindings = Bindings::default();
        let all = bindings.all();
        assert_eq!(all.len(), Target::ALL.len());
        assert_eq!(
            *bindings.get(Target::A).unwrap(),
            InputSource::Key(Key::KEY_SPACE)
        );
        assert_eq!(
            *bindings.get(Target::DPadRight).unwrap(),
            InputSource::Key(Key::KEY_RIGHT)
        );
        assert_eq!(
            *bindings.get(Target::LeftTrigger).unwrap(),
            InputSource::Key(Key::KEY_LEFTSHIFT)
        );
        assert_eq!(
            *bindings.get(Target::RightTrigger).unwrap(),
            InputSource::MOUSE_RIGHT
        );
    }

    #[test]
    fn sanitize_clamps_out_of_range_values() {
        let mut profile = Profile::default();
        profile.movement.deadzone = 0.99;
        profile.movement.curve = f32::NAN;
        profile.mouse.smoothing = 0.0;
        profile.mouse.max_speed = 9.0;
        profile.sanitize();
        assert!(profile.movement.deadzone <= 0.9);
        assert_eq!(profile.movement.curve, 1.0);
        assert!(profile.mouse.smoothing >= 0.05);
        assert!(profile.mouse.max_speed <= 1.0);
    }

    #[test]
    fn profile_files_save_and_load() {
        let dir = std::env::temp_dir().join(format!("wuwa-bridge-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut profile = Profile {
            name: "Test Profile".to_string(),
            ..Default::default()
        };
        profile.mouse.sensitivity_x = 0.02;
        let path = dir.join("test-profile.toml");
        save_profile(&path, &profile).unwrap();
        let loaded = load_profile(&path).unwrap();
        assert_eq!(loaded, profile);
        let listed = list_profiles_in(&dir);
        assert_eq!(listed.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_default_profile_creates_one_when_empty() {
        let dir = std::env::temp_dir().join(format!("wuwa-bridge-default-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let profiles = ensure_default_profile(&dir);
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].1.name, DEFAULT_PROFILE_NAME);
        assert!(profiles[0].0.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_numeric_key_round_trips() {
        let src = InputSource::Key(Key(600));
        assert_eq!(src.to_string(), "Key(600)");
        assert_eq!(InputSource::parse("Key(600)").unwrap(), src);
    }

    #[cfg(windows)]
    #[test]
    fn config_dir_uses_appdata() {
        let dir = config_dir_from(|k| {
            (k == "APPDATA").then(|| OsString::from(r"C:\Users\u\AppData\Roaming"))
        });
        assert_eq!(
            dir,
            PathBuf::from(r"C:\Users\u\AppData\Roaming\wuwa-bridge")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn config_dir_prefers_xdg() {
        let dir = config_dir_from(|k| (k == "XDG_CONFIG_HOME").then(|| OsString::from("/x")));
        assert_eq!(dir, PathBuf::from("/x/wuwa-bridge"));
    }

    #[test]
    fn profile_stem_is_safe() {
        assert_eq!(profile_file_stem("Wuthering Waves"), "wuthering-waves");
        assert_eq!(profile_file_stem("../../etc/passwd"), "etc-passwd");
        assert_eq!(profile_file_stem("!!!"), "profile");
    }
}
