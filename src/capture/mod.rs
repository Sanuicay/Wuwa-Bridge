//! Exclusive keyboard/mouse capture and the real-time output loop.
//!
//! Capture only starts when the user explicitly asks for it. Every selected
//! device is opened and grabbed on the calling thread so errors are reported
//! synchronously; on any failure nothing stays grabbed. The worker thread then
//! polls the backend without blocking, translates input at a fixed tick rate,
//! and writes the virtual gamepad.
//!
//! Emergency release: when the CTRL+ALT+X combination is seen it is consumed
//! *before* translation, every device is ungrabbed, the translator is reset
//! and the gamepad is neutralized. The same cleanup runs on stop, on device
//! loss and on errors.

mod backend;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
pub(crate) mod win_translate;
#[cfg(not(windows))]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod win_translate;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::config::{MouseButton, Profile};
use crate::devices::{EMERGENCY_KEYS, PAUSE_KEYS};
use crate::gamepad::{GamepadIdentity, GamepadState, VirtualGamepad};
use crate::keys::{EventKind, Key, RawEvent};
use crate::platform;
use crate::translate::{InputFrame, Translator};
use backend::{open_backend, InputBackend};

pub const DEFAULT_TICK_HZ: u32 = 250;
pub const MIN_TICK_HZ: u32 = 50;
pub const MAX_TICK_HZ: u32 = 500;
/// Rate at which live state is published for the GUI (it reads the fields
/// directly, so this is only an upper bound on how fresh the snapshot is).
const PUBLISH_INTERVAL: Duration = Duration::from_millis(8);

/// Touchpads report absolute positions in device units (about 12 units/mm on a
/// typical laptop); this gain brings them close to an 800 DPI mouse's relative
/// counts so the Mouse sensitivity sliders behave the same for both.
const TOUCHPAD_GAIN: f32 = 2.5;

/// Facts about a running (or finished) capture session, safe to read from the UI.
#[derive(Debug, Default)]
pub struct CaptureShared {
    running: AtomicBool,
    emergency: AtomicBool,
    /// True while capture runs with all devices released (pause chord).
    suspended: AtomicBool,
    resume_requested: AtomicBool,
    last_error: Mutex<Option<String>>,
    grabbed: Mutex<Vec<String>>,
    gamepad_identity: Mutex<Option<GamepadIdentity>>,
    latest_state: Mutex<GamepadState>,
    latest_input: Mutex<InputFrame>,
    ticks: AtomicU64,
    measured_hz: AtomicU32,
}

impl CaptureShared {
    fn new() -> Self {
        Self::default()
    }

    pub fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn emergency_triggered(&self) -> bool {
        self.emergency.load(Ordering::SeqCst)
    }

    /// True while the worker is paused: devices released, gamepad neutral.
    pub fn suspended(&self) -> bool {
        self.suspended.load(Ordering::SeqCst)
    }

    /// Ask a suspended worker to grab the devices again. Returns false when
    /// capture is not paused.
    pub fn request_resume(&self) -> bool {
        if self.suspended.load(Ordering::SeqCst) {
            self.resume_requested.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn grabbed_devices(&self) -> Vec<String> {
        self.grabbed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn gamepad_identity(&self) -> Option<GamepadIdentity> {
        self.gamepad_identity
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn latest_state(&self) -> GamepadState {
        *self.latest_state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn latest_input(&self) -> InputFrame {
        self.latest_input
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn ticks(&self) -> u64 {
        self.ticks.load(Ordering::Relaxed)
    }

    pub fn measured_hz(&self) -> u32 {
        self.measured_hz.load(Ordering::Relaxed)
    }

    fn set_error(&self, message: String) {
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(message);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Grab the devices, translate input and drive the virtual gamepad.
    Output,
    /// Only observe events (no grab, no gamepad). Used for click-to-bind.
    Listen,
}

/// An exclusive capture session. Dropping it stops the worker and releases
/// every grab.
pub struct CaptureSession {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    shared: Arc<CaptureShared>,
}

impl CaptureSession {
    /// Open and grab `device_paths`, create the virtual gamepad and start the
    /// output thread. Fails without leaving any device grabbed.
    pub fn start(
        device_paths: &[PathBuf],
        profile: Arc<Mutex<Profile>>,
        tick_hz: u32,
    ) -> Result<Self, String> {
        if device_paths.is_empty() {
            return Err("no input devices selected".to_string());
        }
        let tick_hz = tick_hz.clamp(MIN_TICK_HZ, MAX_TICK_HZ);

        // Open everything first (no grab yet) so a missing or unreadable
        // device is reported before any virtual gamepad is created.
        let mut backend = open_backend(device_paths)?;

        let gamepad = VirtualGamepad::create().map_err(|e| {
            format!(
                "cannot create virtual gamepad ({}): {e}",
                platform::GAMEPAD_BACKEND
            )
        })?;

        backend.grab_all()?;

        Self::spawn_worker(
            backend,
            Some(profile),
            tick_hz,
            Some(gamepad),
            Mode::Output,
            "wuwa-engine",
        )
    }

    /// Open devices read-only (no grab, no gamepad) just to observe events,
    /// for example while the user picks a key binding.
    pub fn start_listen(device_paths: &[PathBuf]) -> Result<Self, String> {
        if device_paths.is_empty() {
            return Err("no input devices selected".to_string());
        }

        let backend = open_backend(device_paths)?;

        Self::spawn_worker(backend, None, 60, None, Mode::Listen, "wuwa-listen")
    }

    fn spawn_worker(
        backend: Box<dyn InputBackend>,
        profile: Option<Arc<Mutex<Profile>>>,
        tick_hz: u32,
        gamepad: Option<VirtualGamepad>,
        mode: Mode,
        thread_name: &str,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(CaptureShared::new());
        shared.running.store(true, Ordering::SeqCst);
        let stop_thread = Arc::clone(&stop);
        let shared_thread = Arc::clone(&shared);

        let join = thread::Builder::new()
            .name(thread_name.to_string())
            .spawn(move || {
                run_engine(
                    backend,
                    profile,
                    tick_hz,
                    gamepad,
                    mode,
                    stop_thread,
                    shared_thread,
                );
            })
            .map_err(|e| format!("cannot start capture thread: {e}"))?;

        Ok(Self {
            stop,
            join: Some(join),
            shared,
        })
    }

    #[cfg(test)]
    fn start_with_backend(
        mut backend: Box<dyn InputBackend>,
        gamepad: Option<VirtualGamepad>,
        profile: Arc<Mutex<Profile>>,
        tick_hz: u32,
        mode: Mode,
    ) -> Result<Self, String> {
        if mode == Mode::Output {
            backend.grab_all()?;
        }
        Self::spawn_worker(
            backend,
            Some(profile),
            tick_hz,
            gamepad,
            mode,
            "wuwa-test-engine",
        )
    }

    pub fn shared(&self) -> &Arc<CaptureShared> {
        &self.shared
    }

    /// Ask the worker to stop, ungrab everything and neutralize the gamepad.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for CaptureSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Apply one raw input event to the current input frame.
///
/// Mouse buttons are kept apart from keyboard keys so a mouse binding can
/// never be satisfied by a key with the same numeric code.
pub fn ingest_event(frame: &mut InputFrame, event: &RawEvent) {
    match event.kind {
        EventKind::Key => {
            let code = Key(event.code);
            let pressed = match event.value {
                0 => false,
                1 => true,
                // 2 is autorepeat; nothing changes.
                _ => return,
            };
            if code == Key::BTN_TOUCH {
                frame.touch_active = pressed;
                if !pressed {
                    frame.touch_prev = None;
                }
            } else if is_pointer_tool_key(code) {
                // Finger-count tool keys are not bindable buttons.
            } else if let Some(button) = mouse_button_for(code) {
                if pressed {
                    frame.mouse_buttons.insert(button);
                } else {
                    frame.mouse_buttons.remove(&button);
                }
            } else if pressed {
                frame.keys.insert(code);
            } else {
                frame.keys.remove(&code);
            }
        }
        EventKind::Rel => match event.code {
            RawEvent::REL_X => {
                frame.mouse_delta[0] += event.value as f32;
            }
            RawEvent::REL_Y => {
                frame.mouse_delta[1] += event.value as f32;
            }
            RawEvent::REL_WHEEL => {
                frame.wheel += event.value;
            }
            _ => {}
        },
        EventKind::Abs => match event.code {
            RawEvent::ABS_X => {
                frame.touch_pos[0] = event.value as f32;
                frame.touch_seen[0] = true;
            }
            RawEvent::ABS_Y => {
                frame.touch_pos[1] = event.value as f32;
                frame.touch_seen[1] = true;
            }
            _ => {}
        },
        EventKind::Syn if event.code == RawEvent::SYN_REPORT => {
            flush_touchpad(frame);
        }
        EventKind::Syn => {}
    }
}

fn is_pointer_tool_key(code: Key) -> bool {
    matches!(
        code,
        Key::BTN_TOOL_FINGER
            | Key::BTN_TOOL_DOUBLETAP
            | Key::BTN_TOOL_TRIPLETAP
            | Key::BTN_TOOL_QUADTAP
            | Key::BTN_TOOL_QUINTTAP
    )
}

/// Turn the latest absolute touchpad position into a relative delta once per
/// `SYN_REPORT`. The first report of a touch only records the starting point,
/// so placing a finger elsewhere on the pad never jumps the camera.
fn flush_touchpad(frame: &mut InputFrame) {
    if frame.touch_active {
        if let Some(prev) = frame.touch_prev {
            let dx = (frame.touch_pos[0] - prev[0]) * TOUCHPAD_GAIN;
            let dy = (frame.touch_pos[1] - prev[1]) * TOUCHPAD_GAIN;
            if dx.is_finite() {
                frame.mouse_delta[0] += dx;
            }
            if dy.is_finite() {
                frame.mouse_delta[1] += dy;
            }
            frame.touch_prev = Some(frame.touch_pos);
        } else if frame.touch_seen[0] && frame.touch_seen[1] {
            frame.touch_prev = Some(frame.touch_pos);
        }
    } else {
        frame.touch_prev = None;
    }
    frame.touch_seen = [false, false];
}

pub fn mouse_button_for(code: Key) -> Option<MouseButton> {
    if code == Key::BTN_LEFT {
        Some(MouseButton::Left)
    } else if code == Key::BTN_RIGHT {
        Some(MouseButton::Right)
    } else if code == Key::BTN_MIDDLE {
        Some(MouseButton::Middle)
    } else {
        None
    }
}

/// True when the emergency release combination is currently held.
pub fn emergency_pressed(frame: &InputFrame) -> bool {
    EMERGENCY_KEYS.iter().all(|key| frame.keys.contains(key))
}

/// True when the pause/resume combination is currently held (ungrabs in
/// output mode without stopping capture, or re-grabs while paused).
pub fn pause_pressed(frame: &InputFrame) -> bool {
    PAUSE_KEYS.iter().all(|key| frame.keys.contains(key))
}

fn run_engine(
    mut backend: Box<dyn InputBackend>,
    profile: Option<Arc<Mutex<Profile>>>,
    tick_hz: u32,
    mut gamepad: Option<VirtualGamepad>,
    mode: Mode,
    stop: Arc<AtomicBool>,
    shared: Arc<CaptureShared>,
) {
    shared.running.store(true, Ordering::SeqCst);
    *shared.grabbed.lock().unwrap_or_else(|e| e.into_inner()) = backend.labels();
    if let Some(gp) = &gamepad {
        *shared
            .gamepad_identity
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(gp.identity());
    }

    let period = Duration::from_secs_f64(1.0 / tick_hz as f64);
    let mut frame = InputFrame::default();
    let mut translator = Translator::new();
    let mut last_tick = Instant::now();
    let mut next_tick = last_tick + period;
    let mut last_publish = Instant::now();
    let mut hz_window_start = last_tick;
    let mut hz_ticks: u32 = 0;
    let mut suspended = false;
    let mut batch: Vec<RawEvent> = Vec::with_capacity(64);

    'main: loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }

        if suspended && shared.resume_requested.swap(false, Ordering::SeqCst) {
            if let Err(err) = backend.grab_all() {
                shared.set_error(err);
                break 'main;
            }
            suspended = false;
            shared.suspended.store(false, Ordering::SeqCst);
            frame = InputFrame::default();
            translator.reset();
            *shared.grabbed.lock().unwrap_or_else(|e| e.into_inner()) = backend.labels();
            if let Some(gamepad) = &mut gamepad {
                let _ = gamepad.apply(&GamepadState::neutral());
            }
        }

        batch.clear();
        let outcome = backend.poll(&mut batch);
        let saw_events = !batch.is_empty();

        for event in &batch {
            ingest_event(&mut frame, event);
            if emergency_pressed(&frame) {
                shared.emergency.store(true, Ordering::SeqCst);
                break 'main;
            }
            if mode == Mode::Output && pause_pressed(&frame) {
                if suspended {
                    shared.resume_requested.store(true, Ordering::SeqCst);
                } else {
                    suspended = true;
                    shared.suspended.store(true, Ordering::SeqCst);
                    translator.reset();
                    if let Some(gamepad) = gamepad.as_mut() {
                        let _ = gamepad.apply(&GamepadState::neutral());
                    }
                    backend.ungrab_all();
                    *shared.grabbed.lock().unwrap_or_else(|e| e.into_inner()) = Vec::new();
                    *shared
                        .latest_state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = GamepadState::neutral();
                }
                frame = InputFrame::default();
            }
        }

        if !outcome.lost.is_empty() {
            for label in &outcome.lost {
                shared.set_error(format!("capture device {label} disconnected"));
            }
            frame = InputFrame::default();
            let remaining = backend.labels();
            let empty = remaining.is_empty();
            *shared.grabbed.lock().unwrap_or_else(|e| e.into_inner()) = remaining;
            if empty {
                shared.set_error("all capture devices disconnected".to_string());
                break 'main;
            }
        }

        let now = Instant::now();
        if now < next_tick {
            let wait = (next_tick - now).min(Duration::from_millis(2));
            thread::sleep(wait);
            continue;
        }

        let dt = now.duration_since(last_tick).as_secs_f32();
        last_tick = now;
        next_tick += period;
        if next_tick <= now {
            next_tick = now + period;
        }

        if mode == Mode::Output {
            if suspended {
                if now.duration_since(last_publish) >= PUBLISH_INTERVAL {
                    last_publish = now;
                    *shared
                        .latest_input
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = frame.clone();
                }
            } else if let Some(profile) = profile.as_ref() {
                let state = {
                    let profile = profile.lock().unwrap_or_else(|e| e.into_inner());
                    translator.update(&frame, &profile, dt)
                };

                if let Some(gamepad) = gamepad.as_mut() {
                    if let Err(err) = gamepad.apply(&state) {
                        shared.set_error(format!("virtual gamepad write failed: {err}"));
                        break;
                    }
                }

                if now.duration_since(last_publish) >= PUBLISH_INTERVAL {
                    last_publish = now;
                    *shared
                        .latest_state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = state;
                    *shared
                        .latest_input
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = frame.clone();
                }
                shared.ticks.fetch_add(1, Ordering::Relaxed);
                hz_ticks += 1;
                let window = now.duration_since(hz_window_start);
                if window >= Duration::from_millis(500) {
                    let hz = hz_ticks as f32 / window.as_secs_f32();
                    shared
                        .measured_hz
                        .store(hz.round().clamp(0.0, 100_000.0) as u32, Ordering::Relaxed);
                    hz_window_start = now;
                    hz_ticks = 0;
                }
            }
        } else if (saw_events && now.duration_since(last_publish) >= Duration::from_millis(20))
            || now.duration_since(last_publish) >= Duration::from_millis(200)
        {
            last_publish = now;
            *shared
                .latest_input
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = frame.clone();
            shared.ticks.fetch_add(1, Ordering::Relaxed);
        }

        frame.wheel = 0;
        frame.mouse_delta = [0.0, 0.0];
    }

    translator.reset();
    if let Some(gamepad) = &mut gamepad {
        let _ = gamepad.apply(&GamepadState::neutral());
    }
    backend.ungrab_all();
    *shared.grabbed.lock().unwrap_or_else(|e| e.into_inner()) = Vec::new();
    *shared
        .gamepad_identity
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    *shared
        .latest_state
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = GamepadState::neutral();
    *shared
        .latest_input
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = InputFrame::default();
    shared.suspended.store(false, Ordering::SeqCst);
    shared.resume_requested.store(false, Ordering::SeqCst);
    shared.running.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    use backend::fake::FakeBackend;

    fn key_event(code: Key, value: i32) -> RawEvent {
        RawEvent::key(code, value)
    }

    fn rel_event(code: u16, value: i32) -> RawEvent {
        RawEvent::rel(code, value)
    }

    fn abs_event(code: u16, value: i32) -> RawEvent {
        RawEvent::abs(code, value)
    }

    fn syn_event() -> RawEvent {
        RawEvent::syn_report()
    }

    #[test]
    fn key_press_release_and_repeat() {
        let mut frame = InputFrame::default();
        ingest_event(&mut frame, &key_event(Key::KEY_W, 1));
        assert!(frame.keys.contains(&Key::KEY_W));
        ingest_event(&mut frame, &key_event(Key::KEY_W, 2)); // repeat
        assert!(frame.keys.contains(&Key::KEY_W));
        ingest_event(&mut frame, &key_event(Key::KEY_W, 0));
        assert!(!frame.keys.contains(&Key::KEY_W));
    }

    #[test]
    fn mouse_buttons_are_not_keyboard_keys() {
        let mut frame = InputFrame::default();
        ingest_event(&mut frame, &key_event(Key::BTN_RIGHT, 1));
        assert!(frame.mouse_buttons.contains(&MouseButton::Right));
        assert!(!frame.keys.contains(&Key::BTN_RIGHT));
        ingest_event(&mut frame, &key_event(Key::BTN_RIGHT, 0));
        assert!(frame.mouse_buttons.is_empty());
    }

    #[test]
    fn relative_motion_accumulates_and_wheel_counts() {
        let mut frame = InputFrame::default();
        ingest_event(&mut frame, &rel_event(RawEvent::REL_X, 5));
        ingest_event(&mut frame, &rel_event(RawEvent::REL_X, -2));
        ingest_event(&mut frame, &rel_event(RawEvent::REL_Y, 7));
        assert_eq!(frame.mouse_delta, [3.0, 7.0]);
        ingest_event(&mut frame, &rel_event(RawEvent::REL_WHEEL, 1));
        assert_eq!(frame.wheel, 1);
        ingest_event(&mut frame, &rel_event(RawEvent::REL_WHEEL, -1));
        assert_eq!(frame.wheel, 0);
        // High-resolution wheel reports (code 11) are ignored so they cannot double count.
        ingest_event(&mut frame, &rel_event(11, 120));
        assert_eq!(frame.wheel, 0);
    }

    #[test]
    fn touchpad_absolute_motion_becomes_relative_delta() {
        let mut frame = InputFrame::default();
        ingest_event(&mut frame, &key_event(Key::BTN_TOUCH, 1));
        ingest_event(&mut frame, &abs_event(RawEvent::ABS_X, 100));
        ingest_event(&mut frame, &abs_event(RawEvent::ABS_Y, 200));
        ingest_event(&mut frame, &syn_event());
        assert_eq!(frame.mouse_delta, [0.0, 0.0]);

        ingest_event(&mut frame, &abs_event(RawEvent::ABS_X, 120));
        ingest_event(&mut frame, &abs_event(RawEvent::ABS_Y, 190));
        ingest_event(&mut frame, &syn_event());
        assert_eq!(
            frame.mouse_delta,
            [20.0 * TOUCHPAD_GAIN, -10.0 * TOUCHPAD_GAIN]
        );

        ingest_event(&mut frame, &abs_event(RawEvent::ABS_X, 130));
        ingest_event(&mut frame, &syn_event());
        assert_eq!(
            frame.mouse_delta,
            [30.0 * TOUCHPAD_GAIN, -10.0 * TOUCHPAD_GAIN]
        );

        ingest_event(&mut frame, &key_event(Key::BTN_TOUCH, 0));
        ingest_event(&mut frame, &syn_event());
        frame.mouse_delta = [0.0, 0.0];
        ingest_event(&mut frame, &key_event(Key::BTN_TOUCH, 1));
        ingest_event(&mut frame, &abs_event(RawEvent::ABS_X, 900));
        ingest_event(&mut frame, &abs_event(RawEvent::ABS_Y, 600));
        ingest_event(&mut frame, &syn_event());
        assert_eq!(frame.mouse_delta, [0.0, 0.0]);

        ingest_event(&mut frame, &key_event(Key::BTN_TOOL_FINGER, 1));
        ingest_event(&mut frame, &key_event(Key::BTN_TOOL_DOUBLETAP, 1));
        assert!(frame.keys.is_empty());
        assert!(frame.mouse_buttons.is_empty());
    }

    #[test]
    fn emergency_combo_needs_all_three_keys() {
        let mut frame = InputFrame::default();
        ingest_event(&mut frame, &key_event(Key::KEY_LEFTCTRL, 1));
        ingest_event(&mut frame, &key_event(Key::KEY_RIGHTALT, 1));
        assert!(!emergency_pressed(&frame));
        ingest_event(&mut frame, &key_event(Key::KEY_X, 1));
        assert!(emergency_pressed(&frame));
        ingest_event(&mut frame, &key_event(Key::KEY_X, 0));
        assert!(!emergency_pressed(&frame));
    }

    #[test]
    fn pause_combo_is_p_not_emergency() {
        let mut frame = InputFrame::default();
        ingest_event(&mut frame, &key_event(Key::KEY_LEFTCTRL, 1));
        ingest_event(&mut frame, &key_event(Key::KEY_RIGHTALT, 1));
        assert!(!pause_pressed(&frame));
        ingest_event(&mut frame, &key_event(Key::KEY_P, 1));
        assert!(pause_pressed(&frame));
        assert!(!emergency_pressed(&frame));
        ingest_event(&mut frame, &key_event(Key::KEY_P, 0));
        assert!(!pause_pressed(&frame));
        ingest_event(&mut frame, &key_event(Key::KEY_X, 1));
        assert!(emergency_pressed(&frame));
        assert!(!pause_pressed(&frame));
    }

    #[test]
    fn starting_without_devices_is_an_error() {
        let profile = Arc::new(Mutex::new(Profile::default()));
        let result = CaptureSession::start(&[], profile, DEFAULT_TICK_HZ);
        assert!(result.is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn starting_with_unopenable_device_reports_it() {
        let profile = Arc::new(Mutex::new(Profile::default()));
        let missing = PathBuf::from("/dev/input/event-does-not-exist");
        let result = CaptureSession::start(&[missing], profile, DEFAULT_TICK_HZ);
        match result {
            Err(message) => assert!(message.contains("cannot open"), "{message}"),
            Ok(_) => panic!("unexpectedly started capture on a missing device"),
        }
    }

    #[test]
    fn emergency_chord_stops_engine_and_ungrabs() {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let grabbed = Arc::new(AtomicBool::new(false));
        let backend = Box::new(FakeBackend::new(
            Arc::clone(&queue),
            Arc::clone(&grabbed),
            vec!["fake".into()],
            None,
        ));
        let session = CaptureSession::start_with_backend(
            backend,
            None,
            Arc::new(Mutex::new(Profile::default())),
            250,
            Mode::Output,
        )
        .unwrap();
        let shared = Arc::clone(session.shared());
        {
            let mut q = queue.lock().unwrap();
            q.push_back(key_event(Key::KEY_LEFTCTRL, 1));
            q.push_back(key_event(Key::KEY_RIGHTALT, 1));
            q.push_back(key_event(Key::KEY_X, 1));
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while shared.running() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!shared.running());
        assert!(shared.emergency_triggered());
        assert!(!grabbed.load(Ordering::SeqCst));
    }

    #[test]
    fn pause_chord_ungrabs_then_resume_regrabs() {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let grabbed = Arc::new(AtomicBool::new(false));
        let backend = Box::new(FakeBackend::new(
            Arc::clone(&queue),
            Arc::clone(&grabbed),
            vec!["fake".into()],
            None,
        ));
        let session = CaptureSession::start_with_backend(
            backend,
            None,
            Arc::new(Mutex::new(Profile::default())),
            250,
            Mode::Output,
        )
        .unwrap();
        let shared = Arc::clone(session.shared());
        {
            let mut q = queue.lock().unwrap();
            q.push_back(key_event(Key::KEY_LEFTCTRL, 1));
            q.push_back(key_event(Key::KEY_RIGHTALT, 1));
            q.push_back(key_event(Key::KEY_P, 1));
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while !shared.suspended() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(shared.suspended());
        assert!(!grabbed.load(Ordering::SeqCst));

        assert!(shared.request_resume());
        let deadline = Instant::now() + Duration::from_secs(2);
        while shared.suspended() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!shared.suspended());
        assert!(grabbed.load(Ordering::SeqCst));
    }

    #[test]
    fn losing_all_devices_stops_with_error() {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let grabbed = Arc::new(AtomicBool::new(false));
        let backend = Box::new(FakeBackend::new(
            Arc::clone(&queue),
            Arc::clone(&grabbed),
            vec!["fake".into()],
            Some(0),
        ));
        let session = CaptureSession::start_with_backend(
            backend,
            None,
            Arc::new(Mutex::new(Profile::default())),
            250,
            Mode::Output,
        )
        .unwrap();
        let shared = Arc::clone(session.shared());
        let deadline = Instant::now() + Duration::from_secs(2);
        while shared.running() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!shared.running());
        assert_eq!(
            shared.last_error().as_deref(),
            Some("all capture devices disconnected")
        );
    }

    #[cfg(windows)]
    #[test]
    fn open_rejects_unknown_windows_device() {
        let err = open_backend(&[PathBuf::from("win:joystick")])
            .err()
            .unwrap();
        assert!(err.contains("unknown Windows input device"), "{err}");
    }

    #[cfg(windows)]
    #[test]
    fn open_and_drop_installs_and_removes_hooks() {
        let b = open_backend(&[PathBuf::from("win:keyboard"), PathBuf::from("win:mouse")]).unwrap();
        assert_eq!(b.labels(), vec!["All keyboards", "All mice and touchpads"]);
        drop(b);
    }
}
