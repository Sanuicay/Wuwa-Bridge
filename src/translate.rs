//! Turns raw keyboard/mouse state into a [`GamepadState`] every tick.
//!
//! Two independent paths run in the same update:
//!
//! * Movement keys (default WASD) drive the left stick as a direction with
//!   normalized diagonals. The magnitude is shaped once (radial deadzone,
//!   response curve, sensitivity) and optionally ramps toward its target at
//!   `ramp_per_second`.
//! * Relative mouse motion drives the right stick as a velocity: counts per
//!   tick are scaled, smoothed with an exponential moving average, shaped by
//!   the same deadzone/curve, and decay back to neutral when the mouse rests.
//!
//! Everything else is a direct digital binding (buttons, triggers, D-pad).

use std::collections::HashSet;

use crate::keys::Key;

use crate::config::{Bindings, InputSource, MouseButton, Profile};
use crate::gamepad::{GamepadState, Target};

/// Everything the OS reported since the previous tick.
#[derive(Clone, Debug, Default)]
pub struct InputFrame {
    pub keys: HashSet<Key>,
    pub mouse_buttons: HashSet<MouseButton>,
    /// Accumulated wheel steps this tick: positive is wheel up.
    pub wheel: i32,
    /// Relative pointer motion in device counts this tick.
    pub mouse_delta: [f32; 2],
    /// True while a finger is down on a touchpad (`BTN_TOUCH`).
    pub(crate) touch_active: bool,
    /// Latest touchpad position in device units (`ABS_X`, `ABS_Y`).
    pub(crate) touch_pos: [f32; 2],
    /// Last touchpad position already converted into `mouse_delta`.
    pub(crate) touch_prev: Option<[f32; 2]>,
    /// Axes seen since the last `SYN_REPORT`; seeds the first touch position.
    pub(crate) touch_seen: [bool; 2],
}

impl InputFrame {
    pub fn is_active(&self, source: &InputSource) -> bool {
        match source {
            InputSource::Key(code) => self.keys.contains(code),
            InputSource::MouseButton(button) => self.mouse_buttons.contains(button),
            InputSource::WheelUp => self.wheel > 0,
            InputSource::WheelDown => self.wheel < 0,
        }
    }

    /// True when no key, button, wheel or motion is present.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
            && self.mouse_buttons.is_empty()
            && self.wheel == 0
            && self.mouse_delta == [0.0, 0.0]
    }
}

/// Radial deadzone + response curve + scale. Returns a magnitude in 0..=1.
///
/// `raw` is the unsmoothed magnitude (0..=1), `deadzone` is subtracted
/// radially, `curve` is the exponent (1 = linear) and `scale` multiplies the
/// result (sensitivity).
pub fn shape_magnitude(raw: f32, deadzone: f32, curve: f32, scale: f32) -> f32 {
    if !raw.is_finite() || !scale.is_finite() || raw <= deadzone {
        return 0.0;
    }
    let span = (1.0 - deadzone).max(1e-6);
    let t = ((raw - deadzone) / span).clamp(0.0, 1.0);
    let exponent = if curve.is_finite() {
        curve.max(0.01)
    } else {
        1.0
    };
    (t.powf(exponent) * scale).clamp(0.0, 1.0)
}

/// Stateful part of the translation: the left stick's ramped magnitude and
/// last direction, and the smoothed right stick velocity.
#[derive(Clone, Debug, Default)]
pub struct Translator {
    left_direction: [f32; 2],
    left_magnitude: f32,
    right_velocity: [f32; 2],
}

impl Translator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget every dynamic value. Call when capture stops so the next session
    /// starts centered.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn update(&mut self, frame: &InputFrame, profile: &Profile, dt: f32) -> GamepadState {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.25)
        } else {
            0.0
        };
        let mut state = GamepadState::neutral();

        self.update_left_stick(frame, profile, dt, &mut state);
        self.update_right_stick(frame, profile, dt, &mut state);
        self.update_bindings(frame, &profile.bindings, &mut state);
        state
    }

    fn update_left_stick(
        &mut self,
        frame: &InputFrame,
        profile: &Profile,
        dt: f32,
        state: &mut GamepadState,
    ) {
        let m = &profile.movement;
        let right = frame.is_active(&m.right);
        let left = frame.is_active(&m.left);
        let down = frame.is_active(&m.down);
        let up = frame.is_active(&m.up);

        let dx: f32 = if right { 1.0 } else { 0.0 } - if left { 1.0 } else { 0.0 };
        let dy: f32 = if down { 1.0 } else { 0.0 } - if up { 1.0 } else { 0.0 };

        // Normalize diagonals so W+D does not exceed unit magnitude.
        if dx != 0.0 || dy != 0.0 {
            let len = (dx * dx + dy * dy).sqrt();
            if len > 0.0 {
                self.left_direction = [dx / len, dy / len];
            }
        }

        let target = if dx != 0.0 || dy != 0.0 {
            shape_magnitude(1.0, m.deadzone, m.curve, m.sensitivity)
        } else {
            0.0
        };

        if m.ramp_per_second > 0.0 && dt > 0.0 {
            let step = m.ramp_per_second * dt;
            let delta = (target - self.left_magnitude).clamp(-step, step);
            self.left_magnitude = (self.left_magnitude + delta).clamp(0.0, 1.0);
        } else {
            self.left_magnitude = target;
        }

        // Keep the old direction while ramping down; snap direction once fully neutral.
        if self.left_magnitude <= 0.0 && target <= 0.0 {
            self.left_direction = [0.0, 0.0];
            self.left_magnitude = 0.0;
        }

        state.left = [
            self.left_direction[0] * self.left_magnitude,
            self.left_direction[1] * self.left_magnitude,
        ];
    }

    fn update_right_stick(
        &mut self,
        frame: &InputFrame,
        profile: &Profile,
        dt: f32,
        state: &mut GamepadState,
    ) {
        let ms = &profile.mouse;
        let raw_dx = if frame.mouse_delta[0].is_finite() {
            frame.mouse_delta[0]
        } else {
            0.0
        };
        let raw_dy = if frame.mouse_delta[1].is_finite() {
            frame.mouse_delta[1]
        } else {
            0.0
        };

        let mut target = [
            raw_dx * ms.sensitivity_x * ms.multiplier,
            raw_dy * ms.sensitivity_y * ms.multiplier,
        ];
        if ms.invert_x {
            target[0] = -target[0];
        }
        if ms.invert_y {
            target[1] = -target[1];
        }
        let target_len = (target[0] * target[0] + target[1] * target[1]).sqrt();
        if target_len > ms.max_speed && target_len > 0.0 {
            let k = ms.max_speed / target_len;
            target[0] *= k;
            target[1] *= k;
        }

        if raw_dx != 0.0 || raw_dy != 0.0 {
            let alpha = if ms.smoothing.is_finite() {
                ms.smoothing.clamp(0.05, 1.0)
            } else {
                1.0
            };
            for (velocity, goal) in self.right_velocity.iter_mut().zip(target) {
                *velocity += (goal - *velocity) * alpha;
            }
        } else if dt > 0.0 {
            // Exponential decay toward neutral when the mouse is resting.
            let factor = ms.decay_per_second.max(0.0).mul_add(-dt, 0.0).exp();
            for value in &mut self.right_velocity {
                *value *= factor;
                if value.abs() < 1e-4 {
                    *value = 0.0;
                }
            }
        }

        let vel = self.right_velocity;
        let mag = (vel[0] * vel[0] + vel[1] * vel[1]).sqrt();
        if mag > 0.0 {
            let shaped = shape_magnitude(mag.min(1.0), ms.deadzone, ms.curve, 1.0);
            if shaped > 0.0 {
                state.right = [vel[0] / mag * shaped, vel[1] / mag * shaped];
            }
        }
    }

    fn update_bindings(&self, frame: &InputFrame, bindings: &Bindings, state: &mut GamepadState) {
        let _ = Target::ALL;
        for (target, source) in bindings.all() {
            state.set(target, frame.is_active(source));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::Target;

    fn profile_linear() -> Profile {
        let mut p = Profile::default();
        p.movement.ramp_per_second = 0.0;
        p.movement.deadzone = 0.0;
        p.movement.curve = 1.0;
        p.movement.sensitivity = 1.0;
        p.mouse.deadzone = 0.0;
        p.mouse.curve = 1.0;
        p.mouse.smoothing = 1.0;
        p.mouse.multiplier = 1.0;
        p.mouse.max_speed = 1.0;
        p
    }

    fn frame_with_key(key: Key) -> InputFrame {
        let mut f = InputFrame::default();
        f.keys.insert(key);
        f
    }

    #[test]
    fn w_moves_left_stick_up_and_s_opposite() {
        let p = profile_linear();
        let mut t = Translator::new();
        let up = t.update(&frame_with_key(Key::KEY_W), &p, 0.004);
        assert!((up.left[0]).abs() < 1e-6);
        assert!((up.left[1] + 1.0).abs() < 1e-6);
        let down = t.update(&frame_with_key(Key::KEY_S), &p, 0.004);
        assert!((down.left[1] - 1.0).abs() < 1e-6);
        let left = t.update(&frame_with_key(Key::KEY_A), &p, 0.004);
        assert!((left.left[0] + 1.0).abs() < 1e-6);
        let right = t.update(&frame_with_key(Key::KEY_D), &p, 0.004);
        assert!((right.left[0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn diagonal_is_normalized() {
        let p = profile_linear();
        let mut t = Translator::new();
        let mut f = InputFrame::default();
        f.keys.insert(Key::KEY_W);
        f.keys.insert(Key::KEY_D);
        let state = t.update(&f, &p, 0.004);
        let expected = std::f32::consts::FRAC_1_SQRT_2;
        assert!((state.left[0] - expected).abs() < 1e-4, "{:?}", state.left);
        assert!((state.left[1] + expected).abs() < 1e-4, "{:?}", state.left);
        let mag = (state.left[0].powi(2) + state.left[1].powi(2)).sqrt();
        assert!((mag - 1.0).abs() < 1e-4);
    }

    #[test]
    fn opposite_keys_cancel() {
        let p = profile_linear();
        let mut t = Translator::new();
        let mut f = InputFrame::default();
        f.keys.insert(Key::KEY_W);
        f.keys.insert(Key::KEY_S);
        let state = t.update(&f, &p, 0.004);
        assert_eq!(state.left, [0.0, 0.0]);
    }

    #[test]
    fn ramping_reaches_target_over_time_and_decays_in_place() {
        let mut p = profile_linear();
        p.movement.ramp_per_second = 4.0;
        p.movement.sensitivity = 0.8;
        let mut t = Translator::new();
        let f = frame_with_key(Key::KEY_W);

        let first = t.update(&f, &p, 0.1);
        assert!((first.left[1] + 0.4).abs() < 1e-4, "{:?}", first.left);
        let second = t.update(&f, &p, 0.1);
        assert!((second.left[1] + 0.8).abs() < 1e-4, "{:?}", second.left);
        let third = t.update(&f, &p, 0.1);
        assert!((third.left[1] + 0.8).abs() < 1e-4, "{:?}", third.left);

        // Releasing decays along the last direction instead of snapping.
        let released = t.update(&InputFrame::default(), &p, 0.1);
        assert!((released.left[1] + 0.4).abs() < 1e-4, "{:?}", released.left);
        for _ in 0..10 {
            t.update(&InputFrame::default(), &p, 0.1);
        }
        let neutral = t.update(&InputFrame::default(), &p, 0.1);
        assert_eq!(neutral.left, [0.0, 0.0]);
    }

    #[test]
    fn shape_applies_deadzone_curve_and_scale() {
        assert_eq!(shape_magnitude(0.1, 0.2, 1.0, 1.0), 0.0);
        let v = shape_magnitude(0.6, 0.2, 1.0, 1.0);
        assert!((v - 0.5).abs() < 1e-5);
        let curved = shape_magnitude(0.6, 0.2, 2.0, 1.0);
        assert!((curved - 0.25).abs() < 1e-5);
        // Keyboard path: raw 1.0 always clears the deadzone, scaled by sensitivity.
        assert!((shape_magnitude(1.0, 0.5, 3.0, 0.7) - 0.7).abs() < 1e-5);
    }

    #[test]
    fn mouse_delta_becomes_right_stick_velocity() {
        let mut p = profile_linear();
        p.mouse.sensitivity_x = 0.01;
        p.mouse.sensitivity_y = 0.02;
        let mut t = Translator::new();
        let f = InputFrame {
            mouse_delta: [10.0, -5.0],
            ..Default::default()
        };
        let state = t.update(&f, &p, 0.004);
        assert!((state.right[0] - 0.1).abs() < 1e-5, "{:?}", state.right);
        assert!((state.right[1] + 0.1).abs() < 1e-5, "{:?}", state.right);

        // No motion: not absolute positioning; it decays back toward neutral.
        for _ in 0..200 {
            let state = t.update(&InputFrame::default(), &p, 0.004);
            if state.right == [0.0, 0.0] {
                return;
            }
        }
        panic!("right stick never returned to neutral");
    }

    #[test]
    fn mouse_clamps_to_max_speed_and_honors_invert() {
        let mut p = profile_linear();
        p.mouse.sensitivity_x = 0.1;
        p.mouse.sensitivity_y = 0.1;
        p.mouse.max_speed = 0.5;
        p.mouse.invert_x = true;
        p.mouse.invert_y = true;
        let mut t = Translator::new();
        let f = InputFrame {
            mouse_delta: [-100.0, -100.0],
            ..Default::default()
        };
        let state = t.update(&f, &p, 0.004);
        let mag = (state.right[0].powi(2) + state.right[1].powi(2)).sqrt();
        assert!((mag - 0.5).abs() < 1e-4, "{:?}", state.right);
        assert!(
            state.right[0] > 0.0 && state.right[1] > 0.0,
            "invert failed"
        );
    }

    #[test]
    fn mouse_smoothing_is_exponential_moving_average() {
        let mut p = profile_linear();
        p.mouse.sensitivity_x = 0.01;
        p.mouse.smoothing = 0.5;
        let mut t = Translator::new();
        let f = InputFrame {
            mouse_delta: [10.0, 0.0], // target = 0.1
            ..Default::default()
        };
        let a = t.update(&f, &p, 0.004);
        assert!((a.right[0] - 0.05).abs() < 1e-5, "{:?}", a.right);
        let b = t.update(&f, &p, 0.004);
        assert!((b.right[0] - 0.075).abs() < 1e-5, "{:?}", b.right);
        let c = t.update(&f, &p, 0.004);
        assert!((c.right[0] - 0.0875).abs() < 1e-5, "{:?}", c.right);
    }

    #[test]
    fn mouse_respects_deadzone_and_curve() {
        let mut p = profile_linear();
        p.mouse.sensitivity_x = 0.01;
        p.mouse.deadzone = 0.2;
        let mut t = Translator::new();
        let mut f = InputFrame {
            mouse_delta: [10.0, 0.0], // velocity 0.1 < deadzone 0.2
            ..Default::default()
        };
        let state = t.update(&f, &p, 0.004);
        assert_eq!(state.right, [0.0, 0.0]);

        p.mouse.deadzone = 0.0;
        p.mouse.curve = 2.0;
        let mut t = Translator::new();
        f.mouse_delta = [50.0, 0.0]; // velocity 0.5 -> curve^2 = 0.25
        let state = t.update(&f, &p, 0.004);
        assert!((state.right[0] - 0.25).abs() < 1e-4, "{:?}", state.right);
    }

    #[test]
    fn mouse_exponential_decay_rate() {
        let mut p = profile_linear();
        p.mouse.sensitivity_x = 0.01;
        p.mouse.decay_per_second = 10.0;
        let mut t = Translator::new();
        let f = InputFrame {
            mouse_delta: [100.0, 0.0], // 1.0
            ..Default::default()
        };
        let first = t.update(&f, &p, 0.004);
        assert!((first.right[0] - 1.0).abs() < 1e-4);
        let rest = t.update(&InputFrame::default(), &p, 0.1);
        let expected = (-1.0f32).exp();
        assert!((rest.right[0] - expected).abs() < 1e-3, "{:?}", rest.right);
    }

    #[test]
    fn bindings_drive_buttons_triggers_and_dpad() {
        let mut p = profile_linear();
        p.bindings.a = InputSource::Key(Key::KEY_SPACE);
        p.bindings.left_trigger = InputSource::Key(Key::KEY_LEFTSHIFT);
        p.bindings.right_trigger = InputSource::MOUSE_RIGHT;
        p.bindings.guide = InputSource::WheelUp;
        p.bindings.dpad_up = InputSource::Key(Key::KEY_UP);
        let mut t = Translator::new();

        let mut f = InputFrame::default();
        f.keys.insert(Key::KEY_SPACE);
        f.keys.insert(Key::KEY_LEFTSHIFT);
        f.keys.insert(Key::KEY_UP);
        f.mouse_buttons.insert(MouseButton::Right);
        f.wheel = 1;
        let state = t.update(&f, &p, 0.004);
        assert!(state.is_pressed(Target::A));
        assert!(!state.is_pressed(Target::B));
        assert_eq!(state.left_trigger, 1.0);
        assert_eq!(state.right_trigger, 1.0);
        assert!(state.is_pressed(Target::Guide));
        assert!(state.is_pressed(Target::DPadUp));
        assert!(!state.is_pressed(Target::DPadDown));

        // Wheel is a one-tick pulse and buttons release cleanly.
        let released = t.update(&InputFrame::default(), &p, 0.004);
        assert!(!released.is_pressed(Target::A));
        assert_eq!(released.left_trigger, 0.0);
        assert_eq!(released.right_trigger, 0.0);
        assert!(!released.is_pressed(Target::Guide));
    }

    #[test]
    fn reset_returns_to_centered_state() {
        let p = profile_linear();
        let mut t = Translator::new();
        t.update(&frame_with_key(Key::KEY_W), &p, 0.004);
        t.reset();
        let state = t.update(&InputFrame::default(), &p, 0.004);
        assert_eq!(state, GamepadState::neutral());
    }
}
