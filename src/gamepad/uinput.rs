//! Virtual Xbox-style gamepad exposed to the kernel through Linux uinput.

use std::io;
use std::path::{Path, PathBuf};

use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AttributeSet, BusType, EventType, InputEvent, InputId, KeyCode,
    UinputAbsSetup,
};

use super::{
    stick_to_raw, trigger_to_raw, GamepadIdentity, GamepadState, Target, DEVICE_NAME, PRODUCT_ID,
    STICK_MAX, STICK_MIN, TRIGGER_MAX, VENDOR_ID, VERSION,
};

const fn evdev_button(target: Target) -> Option<KeyCode> {
    Some(match target {
        Target::A => KeyCode::BTN_SOUTH,
        Target::B => KeyCode::BTN_EAST,
        Target::X => KeyCode::BTN_NORTH,
        Target::Y => KeyCode::BTN_WEST,
        Target::LeftBumper => KeyCode::BTN_TL,
        Target::RightBumper => KeyCode::BTN_TR,
        Target::Back => KeyCode::BTN_SELECT,
        Target::Start => KeyCode::BTN_START,
        Target::Guide => KeyCode::BTN_MODE,
        Target::LeftStick => KeyCode::BTN_THUMBL,
        Target::RightStick => KeyCode::BTN_THUMBR,
        Target::LeftTrigger
        | Target::RightTrigger
        | Target::DPadUp
        | Target::DPadDown
        | Target::DPadLeft
        | Target::DPadRight => return None,
    })
}

fn push_abs(events: &mut Vec<InputEvent>, code: AbsoluteAxisCode, previous: i32, next: i32) {
    if previous != next {
        events.push(InputEvent::new(EventType::ABSOLUTE.0, code.0, next));
    }
}

fn push_key(events: &mut Vec<InputEvent>, code: KeyCode, pressed: bool, was_pressed: bool) {
    if pressed != was_pressed {
        events.push(InputEvent::new(
            EventType::KEY.0,
            code.0,
            if pressed { 1 } else { 0 },
        ));
    }
}

fn hat(state: &GamepadState) -> (i32, i32) {
    let pressed = |t| if state.is_pressed(t) { 1 } else { 0 };
    let x = pressed(Target::DPadRight) - pressed(Target::DPadLeft);
    let y = pressed(Target::DPadDown) - pressed(Target::DPadUp);
    (x, y)
}

fn diff_events(previous: &GamepadState, next: &GamepadState) -> Vec<InputEvent> {
    let mut events = Vec::with_capacity(32);

    push_abs(
        &mut events,
        AbsoluteAxisCode::ABS_X,
        stick_to_raw(previous.left[0]),
        stick_to_raw(next.left[0]),
    );
    push_abs(
        &mut events,
        AbsoluteAxisCode::ABS_Y,
        stick_to_raw(previous.left[1]),
        stick_to_raw(next.left[1]),
    );
    push_abs(
        &mut events,
        AbsoluteAxisCode::ABS_RX,
        stick_to_raw(previous.right[0]),
        stick_to_raw(next.right[0]),
    );
    push_abs(
        &mut events,
        AbsoluteAxisCode::ABS_RY,
        stick_to_raw(previous.right[1]),
        stick_to_raw(next.right[1]),
    );
    push_abs(
        &mut events,
        AbsoluteAxisCode::ABS_Z,
        trigger_to_raw(previous.left_trigger),
        trigger_to_raw(next.left_trigger),
    );
    push_abs(
        &mut events,
        AbsoluteAxisCode::ABS_RZ,
        trigger_to_raw(previous.right_trigger),
        trigger_to_raw(next.right_trigger),
    );

    let (prev_hx, prev_hy) = hat(previous);
    let (next_hx, next_hy) = hat(next);
    push_abs(&mut events, AbsoluteAxisCode::ABS_HAT0X, prev_hx, next_hx);
    push_abs(&mut events, AbsoluteAxisCode::ABS_HAT0Y, prev_hy, next_hy);

    for target in Target::ALL {
        if let Some(code) = evdev_button(target) {
            push_key(
                &mut events,
                code,
                next.is_pressed(target),
                previous.is_pressed(target),
            );
        }
    }

    push_key(
        &mut events,
        KeyCode::BTN_TL2,
        next.is_pressed(Target::LeftTrigger),
        previous.is_pressed(Target::LeftTrigger),
    );
    push_key(
        &mut events,
        KeyCode::BTN_TR2,
        next.is_pressed(Target::RightTrigger),
        previous.is_pressed(Target::RightTrigger),
    );

    events
}

/// Owns the uinput device. Dropping it emits a neutral state and destroys the device.
pub struct VirtualGamepad {
    device: VirtualDevice,
    last: GamepadState,
    syspath: PathBuf,
}

impl VirtualGamepad {
    pub fn create() -> io::Result<Self> {
        let mut keys = AttributeSet::<KeyCode>::new();
        for target in Target::ALL {
            if let Some(code) = evdev_button(target) {
                keys.insert(code);
            }
        }
        keys.insert(KeyCode::BTN_TL2);
        keys.insert(KeyCode::BTN_TR2);

        let stick = |code: AbsoluteAxisCode| {
            UinputAbsSetup::new(code, AbsInfo::new(0, STICK_MIN, STICK_MAX, 0, 0, 0))
        };
        let trigger = |code: AbsoluteAxisCode| {
            UinputAbsSetup::new(code, AbsInfo::new(0, 0, TRIGGER_MAX, 0, 0, 0))
        };
        let hat_axis =
            |code: AbsoluteAxisCode| UinputAbsSetup::new(code, AbsInfo::new(0, -1, 1, 0, 0, 0));

        let mut device = VirtualDevice::builder()?
            .name(DEVICE_NAME)
            .input_id(InputId::new(
                BusType::BUS_USB,
                VENDOR_ID,
                PRODUCT_ID,
                VERSION,
            ))
            .with_keys(&keys)?
            .with_absolute_axis(&stick(AbsoluteAxisCode::ABS_X))?
            .with_absolute_axis(&stick(AbsoluteAxisCode::ABS_Y))?
            .with_absolute_axis(&trigger(AbsoluteAxisCode::ABS_Z))?
            .with_absolute_axis(&stick(AbsoluteAxisCode::ABS_RX))?
            .with_absolute_axis(&stick(AbsoluteAxisCode::ABS_RY))?
            .with_absolute_axis(&trigger(AbsoluteAxisCode::ABS_RZ))?
            .with_absolute_axis(&hat_axis(AbsoluteAxisCode::ABS_HAT0X))?
            .with_absolute_axis(&hat_axis(AbsoluteAxisCode::ABS_HAT0Y))?
            .build()?;

        let syspath = device.get_syspath()?;

        Ok(Self {
            device,
            last: GamepadState::neutral(),
            syspath,
        })
    }

    pub fn identity(&self) -> GamepadIdentity {
        let label = match self.event_path() {
            Some(path) => format!("{DEVICE_NAME} at {}", path.display()),
            None => format!("{DEVICE_NAME} (node pending)"),
        };
        GamepadIdentity {
            label,
            vendor: VENDOR_ID,
            product: PRODUCT_ID,
        }
    }

    /// `/sys/devices/virtual/input/inputN`
    pub fn syspath(&self) -> &Path {
        &self.syspath
    }

    /// `/dev/input/eventN` belonging to this virtual device, if the kernel has
    /// already created the node.
    pub fn event_path(&self) -> Option<PathBuf> {
        let sysname = self.syspath.file_name()?.to_str()?;
        let class_dir = Path::new("/sys/class/input");
        let entries = std::fs::read_dir(class_dir).ok()?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_str()?;
            if !name.starts_with("event") {
                continue;
            }
            let device_link = entry.path().join("device");
            let Ok(target) = std::fs::canonicalize(&device_link) else {
                continue;
            };
            if target.file_name().and_then(|n| n.to_str()) == Some(sysname) {
                return Some(PathBuf::from("/dev/input").join(name));
            }
        }
        None
    }

    /// Push `state` to the kernel. Only changed values are emitted.
    pub fn apply(&mut self, state: &GamepadState) -> io::Result<()> {
        let mut next = *state;
        next.sanitize();
        let events = diff_events(&self.last, &next);
        self.last = next;
        if events.is_empty() {
            return Ok(());
        }
        self.device.emit(&events)
    }

    /// Neutralize every axis and release every button.
    pub fn release_all(&mut self) -> io::Result<()> {
        self.apply(&GamepadState::neutral())
    }

    pub fn last_state(&self) -> &GamepadState {
        &self.last
    }
}

impl Drop for VirtualGamepad {
    fn drop(&mut self) {
        let _ = self.release_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_emits_only_changes_and_covers_all_capabilities() {
        let a = GamepadState::neutral();
        let mut b = GamepadState::neutral();
        b.left = [0.5, -0.5];
        b.right = [-1.0, 1.0];
        b.left_trigger = 1.0;
        b.right_trigger = 0.25;
        for t in Target::ALL {
            b.set(t, true);
        }
        b.set(Target::DPadDown, false);
        b.set(Target::DPadLeft, false);
        let events = diff_events(&a, &b);

        let abs_codes: Vec<u16> = events
            .iter()
            .filter(|e| e.event_type() == EventType::ABSOLUTE)
            .map(|e| e.code())
            .collect();
        let key_codes: Vec<u16> = events
            .iter()
            .filter(|e| e.event_type() == EventType::KEY)
            .map(|e| e.code())
            .collect();

        for code in [
            AbsoluteAxisCode::ABS_X,
            AbsoluteAxisCode::ABS_Y,
            AbsoluteAxisCode::ABS_Z,
            AbsoluteAxisCode::ABS_RX,
            AbsoluteAxisCode::ABS_RY,
            AbsoluteAxisCode::ABS_RZ,
            AbsoluteAxisCode::ABS_HAT0X,
            AbsoluteAxisCode::ABS_HAT0Y,
        ] {
            assert!(abs_codes.contains(&code.0), "missing abs {}", code.0);
        }
        for code in [
            KeyCode::BTN_SOUTH,
            KeyCode::BTN_EAST,
            KeyCode::BTN_NORTH,
            KeyCode::BTN_WEST,
            KeyCode::BTN_TL,
            KeyCode::BTN_TR,
            KeyCode::BTN_TL2,
            KeyCode::BTN_TR2,
            KeyCode::BTN_SELECT,
            KeyCode::BTN_START,
            KeyCode::BTN_MODE,
            KeyCode::BTN_THUMBL,
            KeyCode::BTN_THUMBR,
        ] {
            assert!(key_codes.contains(&code.0), "missing key {}", code.0);
        }

        assert!(diff_events(&b, &b).is_empty());
    }

    #[test]
    fn dpad_hat_directions() {
        let mut s = GamepadState::neutral();
        s.set(Target::DPadUp, true);
        assert_eq!(hat(&s), (0, -1));
        s.set(Target::DPadUp, false);
        s.set(Target::DPadRight, true);
        s.set(Target::DPadDown, true);
        assert_eq!(hat(&s), (1, 1));
        s.set(Target::DPadLeft, true);
        assert_eq!(hat(&s), (0, 1));
    }
}
