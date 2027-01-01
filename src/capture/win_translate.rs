//! Pure Windows hook message translation helpers (no Win32 imports).
//!
//! Compiled and unit-tested on all platforms so the subtle edge cases
//! (fractional wheel deltas, absolute mice, pre-grab button releases) stay
//! verified on both Linux and Windows CI.

use std::collections::HashSet;

use crate::keys::{Key, RawEvent};

pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_XBUTTONDOWN: u32 = 0x020B;
pub const WM_XBUTTONUP: u32 = 0x020C;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;

const WHEEL_DELTA: i32 = 120;

/// Accumulates fractional `WM_MOUSEWHEEL` deltas (e.g. precision touchpads,
/// free-spin wheels) and emits one whole step per 120 units.
#[derive(Clone, Debug, Default)]
pub struct WheelAccumulator {
    remainder: i32,
}

impl WheelAccumulator {
    pub fn push(&mut self, delta: i16) -> i32 {
        self.remainder += delta as i32;
        let steps = self.remainder / WHEEL_DELTA;
        self.remainder -= steps * WHEEL_DELTA;
        steps
    }
}

/// Converts absolute pointer samples (`MOUSE_MOVE_ABSOLUTE`) into relative
/// deltas. The first sample after creation or `reset()` seeds the position
/// without emitting motion.
#[derive(Clone, Debug, Default)]
pub struct AbsMouseTracker {
    last: Option<(i32, i32)>,
}

impl AbsMouseTracker {
    pub fn push(&mut self, x: i32, y: i32) -> (i32, i32) {
        let delta = match self.last {
            Some((lx, ly)) => (x - lx, y - ly),
            None => (0, 0),
        };
        self.last = Some((x, y));
        delta
    }

    #[allow(dead_code)]
    pub fn reset(&mut self) {
        self.last = None;
    }
}

/// Tracks keys/buttons pressed *before* capture started blocking so their
/// corresponding releases are passed through instead of leaving stuck inputs
/// on the desktop.
#[derive(Clone, Debug, Default)]
pub struct PassThrough {
    held: HashSet<u16>,
}

impl PassThrough {
    pub fn should_swallow(&mut self, id: u16, pressed: bool, blocking: bool) -> bool {
        if pressed {
            if !blocking {
                self.held.insert(id);
                false
            } else if self.held.contains(&id) {
                // Autorepeat of a key originally pressed before blocking.
                false
            } else {
                true
            }
        } else if self.held.remove(&id) {
            false
        } else {
            blocking
        }
    }
}

/// Convert a `WH_MOUSE_LL` button or wheel message into `RawEvent`s, each
/// followed by `SYN_REPORT`.
pub fn mouse_message_events(
    msg: u32,
    mouse_data: u32,
    wheel: &mut WheelAccumulator,
    out: &mut Vec<RawEvent>,
) {
    let hiword = ((mouse_data >> 16) & 0xFFFF) as u16;
    let push_key = |out: &mut Vec<RawEvent>, key: Key, pressed: bool| {
        out.push(RawEvent::key(key, if pressed { 1 } else { 0 }));
        out.push(RawEvent::syn_report());
    };
    match msg {
        WM_LBUTTONDOWN => push_key(out, Key::BTN_LEFT, true),
        WM_LBUTTONUP => push_key(out, Key::BTN_LEFT, false),
        WM_RBUTTONDOWN => push_key(out, Key::BTN_RIGHT, true),
        WM_RBUTTONUP => push_key(out, Key::BTN_RIGHT, false),
        WM_MBUTTONDOWN => push_key(out, Key::BTN_MIDDLE, true),
        WM_MBUTTONUP => push_key(out, Key::BTN_MIDDLE, false),
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let pressed = msg == WM_XBUTTONDOWN;
            let key = match hiword {
                1 => Some(Key::BTN_SIDE),
                2 => Some(Key::BTN_EXTRA),
                _ => None,
            };
            if let Some(key) = key {
                push_key(out, key, pressed);
            }
        }
        WM_MOUSEWHEEL => {
            let steps = wheel.push(hiword as i16);
            if steps != 0 {
                out.push(RawEvent::rel(RawEvent::REL_WHEEL, steps));
                out.push(RawEvent::syn_report());
            }
        }
        WM_MOUSEHWHEEL => {}
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_accumulator_emits_one_step_per_120() {
        let mut w = WheelAccumulator::default();
        assert_eq!(w.push(40), 0);
        assert_eq!(w.push(40), 0);
        assert_eq!(w.push(40), 1);
        assert_eq!(w.push(-240), -2);
        assert_eq!(w.push(-60), 0);
        assert_eq!(w.push(60), 0);
    }

    #[test]
    fn absolute_mouse_first_sample_seeds_without_motion() {
        let mut a = AbsMouseTracker::default();
        assert_eq!(a.push(1000, 1000), (0, 0));
        assert_eq!(a.push(1010, 995), (10, -5));
        a.reset();
        assert_eq!(a.push(0, 0), (0, 0));
    }

    #[test]
    fn mouse_messages_become_btn_and_wheel_events() {
        let mut wheel = WheelAccumulator::default();
        let mut out = Vec::new();

        mouse_message_events(WM_RBUTTONDOWN, 0, &mut wheel, &mut out);
        assert_eq!(
            out,
            vec![RawEvent::key(Key::BTN_RIGHT, 1), RawEvent::syn_report()]
        );

        out.clear();
        mouse_message_events(WM_XBUTTONDOWN, 2u32 << 16, &mut wheel, &mut out);
        assert_eq!(
            out,
            vec![RawEvent::key(Key::BTN_EXTRA, 1), RawEvent::syn_report()]
        );

        out.clear();
        let neg_120 = ((-120i16 as u16) as u32) << 16;
        mouse_message_events(WM_MOUSEWHEEL, neg_120, &mut wheel, &mut out);
        assert_eq!(
            out,
            vec![
                RawEvent::rel(RawEvent::REL_WHEEL, -1),
                RawEvent::syn_report()
            ]
        );

        out.clear();
        mouse_message_events(WM_MOUSEHWHEEL, 120u32 << 16, &mut wheel, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn pass_through_releases_keys_pressed_before_grab() {
        let mut p = PassThrough::default();
        assert!(!p.should_swallow(0x110, true, false)); // click Start capture: down passes
        assert!(!p.should_swallow(0x110, false, true)); // up after grab still passes
        assert!(p.should_swallow(0x110, true, true)); // next click is swallowed
        assert!(p.should_swallow(0x110, false, true));
        assert!(p.should_swallow(17, false, true)); // stray release while blocking is swallowed
    }
}
