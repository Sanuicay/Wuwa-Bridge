//! The WuWa Bridge desktop application (egui/eframe).

mod pages;
mod widgets;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Stroke, Vec2};

use crate::capture::{self, CaptureSession};
use crate::config::{self, InputSource, MovementSettings, Profile};
use crate::devices::{self, InputDeviceInfo};
use crate::gamepad::Target;
use crate::logbuf::LogBuffer;
use crate::scrcpy::{self, AdbDevice, ScrcpyOptions, ScrcpySession, ToolInfo};
use crate::sdl::{self, JoystickInfo};
use crate::translate::InputFrame;

pub const APP_TITLE: &str = "WuWa Bridge";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Dashboard,
    Controls,
    Mouse,
    Movement,
    Tester,
    Logs,
}

impl Tab {
    pub(crate) const ALL: [Tab; 6] = [
        Tab::Dashboard,
        Tab::Controls,
        Tab::Mouse,
        Tab::Movement,
        Tab::Tester,
        Tab::Logs,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Tab::Dashboard => "Dashboard",
            Tab::Controls => "Controls",
            Tab::Mouse => "Mouse",
            Tab::Movement => "Movement",
            Tab::Tester => "Controller Tester",
            Tab::Logs => "Logs & Diagnostics",
        }
    }
}

/// One of the four keys that drive the left stick.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovementDir {
    Up,
    Down,
    Left,
    Right,
}

impl MovementDir {
    pub(crate) const ALL: [MovementDir; 4] = [
        MovementDir::Up,
        MovementDir::Down,
        MovementDir::Left,
        MovementDir::Right,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            MovementDir::Up => "Move Up",
            MovementDir::Down => "Move Down",
            MovementDir::Left => "Move Left",
            MovementDir::Right => "Move Right",
        }
    }

    pub(crate) fn get(self, settings: &MovementSettings) -> &InputSource {
        match self {
            MovementDir::Up => &settings.up,
            MovementDir::Down => &settings.down,
            MovementDir::Left => &settings.left,
            MovementDir::Right => &settings.right,
        }
    }

    pub(crate) fn get_mut(self, settings: &mut MovementSettings) -> &mut InputSource {
        match self {
            MovementDir::Up => &mut settings.up,
            MovementDir::Down => &mut settings.down,
            MovementDir::Left => &mut settings.left,
            MovementDir::Right => &mut settings.right,
        }
    }
}

enum ProbeMsg {
    Scrcpy(ToolInfo),
    Adb(ToolInfo),
    Devices(Result<Vec<AdbDevice>, String>),
}

pub struct App {
    log: LogBuffer,

    /// Shared with the capture worker so edits apply on the next tick.
    profile: Arc<Mutex<Profile>>,
    profiles: Vec<(PathBuf, Profile)>,
    active_profile: usize,
    dirty: bool,
    profile_error: Option<String>,
    new_profile_name: String,
    confirm_delete: bool,

    tab: Tab,

    devices: Vec<InputDeviceInfo>,
    selected_devices: HashSet<String>,
    capture: Option<CaptureSession>,
    last_capture_error: Option<String>,
    emergency_notice: Option<String>,
    capture_was_suspended: bool,
    tick_hz: u32,
    last_device_scan: Instant,

    listener: Option<CaptureSession>,
    listen_prev: InputFrame,
    listen_error: Option<String>,
    pending_target: Option<Target>,
    pending_movement: Option<MovementDir>,

    scrcpy_info: ToolInfo,
    adb_info: ToolInfo,
    adb_devices: Vec<AdbDevice>,
    adb_error: Option<String>,
    selected_serial: Option<String>,
    scrcpy_options: ScrcpyOptions,
    scrcpy: Option<ScrcpySession>,
    last_scrcpy_error: Option<String>,
    scrcpy_exit: Option<String>,
    probe_rx: Option<Receiver<ProbeMsg>>,
    probing: bool,

    sdl_list: Vec<JoystickInfo>,
    sdl_error: Option<String>,
    last_sdl_scan: Instant,
    tester: Option<sdl::Gamepad>,
    tester_error: Option<String>,

    copy_flash: Option<Instant>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        widgets::apply_theme(&cc.egui_ctx);
        let log = LogBuffer::new(800);

        let dir = config::profiles_dir();
        let mut profiles = config::ensure_default_profile(&dir);
        if profiles.is_empty() {
            log.push(format!(
                "could not read or create profiles in {}; using built-in defaults",
                dir.display()
            ));
            profiles.push((
                config::profile_path(config::DEFAULT_PROFILE_NAME),
                Profile::default(),
            ));
        }
        let active_profile = profiles
            .iter()
            .position(|(_, p)| p.name == config::DEFAULT_PROFILE_NAME)
            .unwrap_or(0);
        let profile = Arc::new(Mutex::new(profiles[active_profile].1.clone()));
        log.push(format!(
            "WuWa Bridge started; profiles live in {}",
            dir.display()
        ));

        let devices = devices::list_input_devices();
        let selected_devices: HashSet<String> = devices::capture_candidates(&devices)
            .into_iter()
            .filter(|d| d.readable)
            .map(|d| d.event_node.clone())
            .collect();
        log.push(format!(
            "found {} input device(s); {} readable candidate(s) preselected",
            devices.len(),
            selected_devices.len()
        ));

        let mut sdl_error = None;
        let sdl_list = match sdl::init() {
            Ok(()) => sdl::list_joysticks(),
            Err(err) => {
                sdl_error = Some(err);
                Vec::new()
            }
        };

        let mut app = Self {
            log,
            profile,
            profiles,
            active_profile,
            dirty: false,
            profile_error: None,
            new_profile_name: String::new(),
            confirm_delete: false,
            tab: Tab::Dashboard,
            devices,
            selected_devices,
            capture: None,
            last_capture_error: None,
            emergency_notice: None,
            capture_was_suspended: false,
            tick_hz: capture::DEFAULT_TICK_HZ,
            last_device_scan: Instant::now(),
            listener: None,
            listen_prev: InputFrame::default(),
            listen_error: None,
            pending_target: None,
            pending_movement: None,
            scrcpy_info: ToolInfo {
                name: "scrcpy".to_string(),
                ..Default::default()
            },
            adb_info: ToolInfo {
                name: "adb".to_string(),
                ..Default::default()
            },
            adb_devices: Vec::new(),
            adb_error: None,
            selected_serial: None,
            scrcpy_options: ScrcpyOptions::default(),
            scrcpy: None,
            last_scrcpy_error: None,
            scrcpy_exit: None,
            probe_rx: None,
            probing: false,
            sdl_list,
            sdl_error,
            last_sdl_scan: Instant::now(),
            tester: None,
            tester_error: None,
            copy_flash: None,
        };
        app.refresh_probes();
        app
    }

    fn poll_all(&mut self) {
        self.poll_probes();
        self.poll_binding();
        self.poll_capture();
        self.poll_scrcpy();
        self.poll_sdl();
        if self.last_device_scan.elapsed() >= Duration::from_secs(1) {
            self.last_device_scan = Instant::now();
            self.rescan_devices();
        }
        if let Some(at) = self.copy_flash {
            if at.elapsed() >= Duration::from_secs(2) {
                self.copy_flash = None;
            }
        }
        self.sync_profile();
    }

    // ----- tools: scrcpy / adb -------------------------------------------------

    fn refresh_probes(&mut self) {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let scrcpy_info = scrcpy::probe_scrcpy();
            let _ = tx.send(ProbeMsg::Scrcpy(scrcpy_info));
            let adb_info = scrcpy::probe_adb();
            let adb_path = adb_info.path.clone();
            let _ = tx.send(ProbeMsg::Adb(adb_info));
            let devices = match adb_path {
                Some(path) => scrcpy::list_adb_devices(&path),
                None => Err("adb was not found in PATH".to_string()),
            };
            let _ = tx.send(ProbeMsg::Devices(devices));
        });
        self.probe_rx = Some(rx);
        self.probing = true;
        self.log
            .push("probing scrcpy, adb and connected Android devices…");
    }

    fn poll_probes(&mut self) {
        let Some(rx) = self.probe_rx.take() else {
            return;
        };
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(msg) => self.handle_probe(msg),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if disconnected {
            self.probing = false;
        } else {
            self.probe_rx = Some(rx);
        }
    }

    fn handle_probe(&mut self, msg: ProbeMsg) {
        match msg {
            ProbeMsg::Scrcpy(info) => {
                if info.available() {
                    self.log.push(format!(
                        "scrcpy {} found at {}",
                        info.version.as_deref().unwrap_or("?"),
                        info.path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default()
                    ));
                } else {
                    self.log.push(format!(
                        "scrcpy unavailable: {}",
                        info.error
                            .clone()
                            .unwrap_or_else(|| "not found".to_string())
                    ));
                }
                self.scrcpy_info = info;
            }
            ProbeMsg::Adb(info) => {
                if info.available() {
                    self.log.push(format!(
                        "adb {} found at {}",
                        info.version.as_deref().unwrap_or("?"),
                        info.path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default()
                    ));
                } else {
                    self.log.push(format!(
                        "adb unavailable: {}",
                        info.error
                            .clone()
                            .unwrap_or_else(|| "not found".to_string())
                    ));
                }
                self.adb_info = info;
            }
            ProbeMsg::Devices(result) => match result {
                Ok(list) => {
                    if list.is_empty() {
                        self.log.push(
                            "no Android devices connected (enable USB debugging and accept the RSA prompt)",
                        );
                    } else {
                        for d in &list {
                            self.log.push(format!(
                                "Android device {} · {} · {}",
                                d.serial,
                                if d.model.is_empty() {
                                    "unknown model"
                                } else {
                                    &d.model
                                },
                                d.state
                            ));
                        }
                    }
                    if let Some(sel) = &self.selected_serial {
                        if !list.iter().any(|d| &d.serial == sel) {
                            self.selected_serial = None;
                        }
                    }
                    self.adb_devices = list;
                    self.adb_error = None;
                }
                Err(err) => {
                    self.adb_error = Some(err);
                    self.adb_devices.clear();
                }
            },
        }
    }

    fn launch_scrcpy(&mut self) {
        if self.scrcpy.is_some() {
            return;
        }
        let Some(path) = self.scrcpy_info.path.clone() else {
            let message = "scrcpy was not found in PATH".to_string();
            self.log.push(format!("cannot launch scrcpy: {message}"));
            self.last_scrcpy_error = Some(message);
            return;
        };
        let mut options = self.scrcpy_options.clone();
        options.serial = self.selected_serial.clone();
        let args = scrcpy::scrcpy_args_for(&options, &self.scrcpy_info);
        match ScrcpySession::start(&path, &args, self.log.clone()) {
            Ok(session) => {
                self.log
                    .push(format!("launching scrcpy {}", args.join(" ")));
                self.scrcpy = Some(session);
                self.last_scrcpy_error = None;
                self.scrcpy_exit = None;
            }
            Err(err) => {
                self.log.push(format!("scrcpy failed to start: {err}"));
                self.last_scrcpy_error = Some(err);
            }
        }
    }

    fn stop_scrcpy(&mut self, reason: &str) {
        if let Some(mut session) = self.scrcpy.take() {
            session.stop();
            self.log.push(format!("scrcpy stopped: {reason}"));
        }
    }

    fn poll_scrcpy(&mut self) {
        let mut ended: Option<Option<i32>> = None;
        if let Some(session) = &self.scrcpy {
            if !session.shared().running() {
                ended = Some(session.shared().exit_code());
            }
        }
        if let Some(code) = ended {
            if let Some(mut session) = self.scrcpy.take() {
                session.stop();
            }
            let message = match code {
                Some(code) => format!("scrcpy exited with code {code}"),
                None => "scrcpy exited (terminated by a signal)".to_string(),
            };
            self.log.push(message.clone());
            self.scrcpy_exit = Some(message);
        }
    }

    // ----- capture --------------------------------------------------------------

    fn rescan_devices(&mut self) {
        let new_devices = devices::list_input_devices();
        let new_nodes: HashSet<String> = new_devices.iter().map(|d| d.event_node.clone()).collect();
        for device in &new_devices {
            match self
                .devices
                .iter()
                .find(|old| old.event_node == device.event_node)
            {
                None => self.log.push(format!(
                    "input device added: {} ({})",
                    device.name, device.event_node
                )),
                Some(old) if !old.readable && device.readable => self.log.push(format!(
                    "input device now readable: {} ({})",
                    device.name, device.event_node
                )),
                Some(_) => {}
            }
        }
        for old in &self.devices {
            if !new_nodes.contains(&old.event_node) {
                self.log.push(format!(
                    "input device removed: {} ({})",
                    old.name, old.event_node
                ));
            }
        }
        self.selected_devices
            .retain(|node| new_nodes.contains(node));
        self.devices = new_devices;
    }

    fn selected_paths(&self) -> Vec<PathBuf> {
        self.devices
            .iter()
            .filter(|d| self.selected_devices.contains(&d.event_node))
            .map(|d| d.dev_path.clone())
            .collect()
    }

    fn listen_paths(&self) -> Vec<PathBuf> {
        let selected: Vec<PathBuf> = self
            .devices
            .iter()
            .filter(|d| d.readable && self.selected_devices.contains(&d.event_node))
            .map(|d| d.dev_path.clone())
            .collect();
        if !selected.is_empty() {
            return selected;
        }
        devices::capture_candidates(&self.devices)
            .into_iter()
            .filter(|d| d.readable)
            .map(|d| d.dev_path.clone())
            .collect()
    }

    fn start_capture(&mut self) {
        if self.capture.is_some() {
            return;
        }
        self.pending_target = None;
        self.pending_movement = None;
        self.stop_listener();
        let paths = self.selected_paths();
        if paths.is_empty() {
            self.last_capture_error =
                Some("Select at least one readable input device first.".to_string());
            return;
        }
        self.sync_profile();
        match CaptureSession::start(&paths, self.profile.clone(), self.tick_hz) {
            Ok(session) => {
                self.log.push(format!(
                    "capture started: {} device(s), {} Hz tick, {} active",
                    paths.len(),
                    self.tick_hz,
                    crate::platform::GRAB_MECHANISM,
                ));
                self.capture = Some(session);
                self.last_capture_error = None;
                self.emergency_notice = None;
                self.capture_was_suspended = false;
            }
            Err(err) => {
                self.log.push(format!("capture failed to start: {err}"));
                self.last_capture_error = Some(err);
            }
        }
    }

    fn stop_capture(&mut self, reason: &str) {
        if let Some(mut session) = self.capture.take() {
            session.stop();
            self.log.push(format!("capture stopped: {reason}"));
        }
        self.capture_was_suspended = false;
    }

    /// Re-grab the devices after a pause chord released them. Requires
    /// capture to be running; the worker performs the grab on its next loop.
    fn resume_capture(&mut self) {
        if let Some(session) = &self.capture {
            if session.shared().request_resume() {
                self.log.push(format!(
                    "input resume requested; re-grabbing devices ({} released input)",
                    devices::PAUSE_COMBO_LABEL
                ));
            }
        }
    }

    fn poll_capture(&mut self) {
        let mut outcome: Option<(String, bool)> = None;
        if let Some(session) = &self.capture {
            let shared = session.shared();
            if shared.suspended() != self.capture_was_suspended {
                self.capture_was_suspended = shared.suspended();
                if self.capture_was_suspended {
                    self.log.push(format!(
                        "capture paused: input devices released ({}); gamepad neutral, scrcpy stays connected ({} again or click Resume capture to grab again)",
                        devices::PAUSE_COMBO_LABEL,
                        devices::PAUSE_COMBO_LABEL
                    ));
                } else {
                    self.log
                        .push("capture resumed: input devices grabbed again");
                }
            }
            if shared.emergency_triggered() {
                outcome = Some((
                    format!(
                        "Input released with {}. Every device was ungrabbed and the virtual gamepad was neutralized.",
                        devices::EMERGENCY_COMBO_LABEL
                    ),
                    true,
                ));
            } else if !shared.running() {
                let message = shared
                    .last_error()
                    .unwrap_or_else(|| "capture worker stopped unexpectedly".to_string());
                outcome = Some((message, false));
            }
        }
        if let Some((message, emergency)) = outcome {
            if let Some(mut session) = self.capture.take() {
                session.stop();
            }
            self.capture_was_suspended = false;
            self.log.push(format!("capture stopped: {message}"));
            if emergency {
                self.emergency_notice = Some(message);
            } else {
                self.last_capture_error = Some(message);
            }
        }
    }

    /// Live state of the virtual gamepad, or neutral when capture is not running.
    pub(crate) fn live_state(&self) -> crate::gamepad::GamepadState {
        self.capture
            .as_ref()
            .map(|s| s.shared().latest_state())
            .unwrap_or_else(crate::gamepad::GamepadState::neutral)
    }

    // ----- click-to-bind ---------------------------------------------------------

    fn begin_bind_target(&mut self, target: Target) {
        self.pending_movement = None;
        self.pending_target = Some(target);
        self.ensure_listener();
    }

    fn begin_bind_movement(&mut self, dir: MovementDir) {
        self.pending_target = None;
        self.pending_movement = Some(dir);
        self.ensure_listener();
    }

    fn cancel_binding(&mut self) {
        self.pending_target = None;
        self.pending_movement = None;
        self.stop_listener();
    }

    fn ensure_listener(&mut self) {
        // While capture is running its published input already contains every
        // key press, and a grabbed device cannot be read by a second handle.
        if self.capture.is_some() || self.listener.is_some() {
            return;
        }
        let paths = self.listen_paths();
        if paths.is_empty() {
            let message = format!(
                "No readable input device is available to listen on. {}",
                crate::platform::INPUT_PERMISSION_HINT
            );
            self.listen_error = Some(message);
            self.pending_target = None;
            self.pending_movement = None;
            return;
        }
        match CaptureSession::start_listen(&paths) {
            Ok(session) => {
                self.log.push(format!(
                    "listening on {} device(s) for a binding",
                    paths.len()
                ));
                self.listener = Some(session);
                self.listen_prev = InputFrame::default();
                self.listen_error = None;
            }
            Err(err) => {
                self.log.push(format!("cannot listen for a binding: {err}"));
                self.listen_error = Some(err);
                self.pending_target = None;
                self.pending_movement = None;
            }
        }
    }

    fn stop_listener(&mut self) {
        if let Some(mut listener) = self.listener.take() {
            listener.stop();
        }
        self.listen_prev = InputFrame::default();
    }

    fn poll_binding(&mut self) {
        if self.pending_target.is_none() && self.pending_movement.is_none() {
            if self.listener.is_some() {
                self.stop_listener();
            }
            return;
        }
        let frame = if let Some(capture) = &self.capture {
            capture.shared().latest_input()
        } else if let Some(listener) = &self.listener {
            listener.shared().latest_input()
        } else {
            return;
        };

        let new_key = frame
            .keys
            .iter()
            .copied()
            .find(|key| !self.listen_prev.keys.contains(key));
        let new_button = frame
            .mouse_buttons
            .iter()
            .copied()
            .find(|button| !self.listen_prev.mouse_buttons.contains(button));
        let wheel = if frame.wheel > 0 && self.listen_prev.wheel <= 0 {
            Some(InputSource::WheelUp)
        } else if frame.wheel < 0 && self.listen_prev.wheel >= 0 {
            Some(InputSource::WheelDown)
        } else {
            None
        };
        let picked = new_key
            .map(InputSource::Key)
            .or_else(|| new_button.map(InputSource::MouseButton))
            .or(wheel);
        if let Some(source) = picked {
            let mut assigned: Option<String> = None;
            if let Some((_, profile)) = self.profiles.get_mut(self.active_profile) {
                if let Some(target) = self.pending_target {
                    if let Some(slot) = profile.bindings.get_mut(target) {
                        *slot = source;
                        assigned = Some(format!("bound {} → {}", target.label(), source.label()));
                    }
                } else if let Some(dir) = self.pending_movement {
                    let slot = dir.get_mut(&mut profile.movement);
                    *slot = source;
                    assigned = Some(format!("bound {} → {}", dir.label(), source.label()));
                }
            }
            if let Some(text) = assigned {
                self.log.push(text);
                self.dirty = true;
            }
            self.pending_target = None;
            self.pending_movement = None;
            self.stop_listener();
            return;
        }
        self.listen_prev = frame;
    }

    // ----- SDL / controller tester ----------------------------------------------

    fn refresh_sdl(&mut self) {
        match sdl::init() {
            Ok(()) => {
                self.sdl_error = None;
                self.sdl_list = sdl::list_joysticks();
            }
            Err(err) => {
                self.sdl_error = Some(err);
                self.sdl_list.clear();
            }
        }
    }

    fn poll_sdl(&mut self) {
        if self.last_sdl_scan.elapsed() >= Duration::from_millis(1000) {
            self.last_sdl_scan = Instant::now();
            self.refresh_sdl();
            let still_present = self
                .tester
                .as_ref()
                .map(|gamepad| self.sdl_list.iter().any(|j| j.id == gamepad.id))
                .unwrap_or(true);
            if !still_present {
                self.tester = None;
                self.tester_error = Some("The device being tested was disconnected.".to_string());
            }
        }
        if self.tester.is_some() {
            sdl::update();
        }
    }

    fn open_tester(&mut self, id: i32) {
        match sdl::Gamepad::open(id) {
            Ok(gamepad) => {
                self.log.push(format!(
                    "controller tester opened SDL gamepad id {id} ({})",
                    gamepad.name()
                ));
                self.tester = Some(gamepad);
                self.tester_error = None;
            }
            Err(err) => {
                self.log.push(format!(
                    "controller tester could not open gamepad id {id}: {err}"
                ));
                self.tester_error = Some(err);
            }
        }
    }

    fn close_tester(&mut self) {
        if let Some(gamepad) = self.tester.take() {
            self.log.push(format!(
                "controller tester closed SDL gamepad id {}",
                gamepad.id
            ));
        }
    }

    // ----- profiles ---------------------------------------------------------------

    /// Copy the active profile into the mutex shared with the capture worker.
    fn sync_profile(&self) {
        if let Some((_, profile)) = self.profiles.get(self.active_profile) {
            *self.profile.lock().unwrap_or_else(|e| e.into_inner()) = profile.clone();
        }
    }

    fn switch_profile(&mut self, index: usize) {
        if index == self.active_profile || index >= self.profiles.len() {
            return;
        }
        self.cancel_binding();
        self.active_profile = index;
        self.dirty = false;
        self.confirm_delete = false;
        self.profile_error = None;
        self.sync_profile();
        self.profile_notice(format!(
            "switched to profile \"{}\"",
            self.profiles[index].1.name
        ));
    }

    fn save_active_profile(&mut self) {
        let Some((path, profile)) = self.profiles.get_mut(self.active_profile) else {
            return;
        };
        profile.sanitize();
        let line = match config::save_profile(path, profile) {
            Ok(()) => {
                self.dirty = false;
                self.profile_error = None;
                format!("saved profile \"{}\" to {}", profile.name, path.display())
            }
            Err(err) => {
                self.profile_error = Some(err.clone());
                format!("could not save profile: {err}")
            }
        };
        self.log.push(line);
    }

    fn profile_notice(&mut self, text: impl AsRef<str>) {
        self.log.push(text);
    }

    fn create_profile(&mut self) {
        let name = self.new_profile_name.trim().to_string();
        if name.is_empty() {
            self.profile_error = Some("Enter a name for the new profile.".to_string());
            return;
        }
        if self
            .profiles
            .iter()
            .any(|(_, p)| p.name.eq_ignore_ascii_case(&name))
        {
            self.profile_error = Some(format!("A profile named \"{name}\" already exists."));
            return;
        }
        let path = config::profile_path(&name);
        if path.exists() {
            self.profile_error = Some(format!("{} already exists.", path.display()));
            return;
        }
        let profile = Profile {
            name: name.clone(),
            ..Default::default()
        };
        match config::save_profile(&path, &profile) {
            Ok(()) => {
                self.cancel_binding();
                self.profiles.push((path, profile));
                self.active_profile = self.profiles.len() - 1;
                self.dirty = false;
                self.confirm_delete = false;
                self.profile_error = None;
                self.new_profile_name.clear();
                self.sync_profile();
                self.profile_notice(format!("created profile \"{name}\" with default bindings"));
            }
            Err(err) => self.profile_error = Some(err),
        }
    }

    fn delete_active_profile(&mut self) {
        if self.profiles.len() <= 1 {
            self.profile_error = Some("At least one profile is required.".to_string());
            self.confirm_delete = false;
            return;
        }
        if !self.confirm_delete {
            self.confirm_delete = true;
            return;
        }
        let (path, name) = {
            let (path, profile) = &self.profiles[self.active_profile];
            (path.clone(), profile.name.clone())
        };
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                self.profile_error = Some(format!("could not delete {}: {err}", path.display()));
                self.confirm_delete = false;
                return;
            }
        }
        self.cancel_binding();
        self.profiles.remove(self.active_profile);
        self.active_profile = self.active_profile.min(self.profiles.len() - 1);
        self.dirty = false;
        self.confirm_delete = false;
        self.sync_profile();
        self.profile_notice(format!("deleted profile \"{name}\""));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_all();

        self.draw_top(ui);
        self.draw_bottom(ui);
        self.draw_nav(ui);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(widgets::BG)
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("page_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match self.tab {
                            Tab::Dashboard => self.page_dashboard(ui),
                            Tab::Controls => self.page_controls(ui),
                            Tab::Mouse => self.page_mouse(ui),
                            Tab::Movement => self.page_movement(ui),
                            Tab::Tester => self.page_tester(ui),
                            Tab::Logs => self.page_logs(ui),
                        }
                        ui.add_space(18.0);
                    });
            });

        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

impl App {
    fn draw_top(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::default()
            .fill(widgets::BG_PANEL)
            .inner_margin(egui::Margin::symmetric(18, 12))
            .stroke(Stroke::new(1.0, widgets::BORDER));
        egui::Panel::top("top_bar").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(APP_TITLE)
                        .size(20.0)
                        .strong()
                        .color(widgets::TEXT),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("keyboard + mouse → virtual Xbox gamepad → scrcpy UHID")
                        .size(12.0)
                        .color(widgets::TEXT_FAINT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.capture.is_some() {
                        let suspended = self
                            .capture
                            .as_ref()
                            .map(|s| s.shared().suspended())
                            .unwrap_or(false);
                        if suspended {
                            widgets::pill(ui, "Capture paused", widgets::WARN);
                        } else {
                            widgets::pill(ui, "Capture running", widgets::OK);
                        }
                    } else {
                        widgets::pill(ui, "Capture stopped", widgets::TEXT_DIM);
                    }
                    if self.scrcpy.is_some() {
                        widgets::pill(ui, "scrcpy running", widgets::OK);
                    } else {
                        widgets::pill(ui, "scrcpy idle", widgets::TEXT_DIM);
                    }
                });
            });
        });
    }

    fn draw_nav(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::default()
            .fill(widgets::BG_PANEL)
            .inner_margin(egui::Margin::symmetric(12, 14))
            .stroke(Stroke::new(1.0, widgets::BORDER));
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(200.0)
            .frame(frame)
            .show(ui, |ui| {
                ui.add_space(4.0);
                for tab in Tab::ALL {
                    let selected = self.tab == tab;
                    let text_color = if selected {
                        widgets::TEXT
                    } else {
                        widgets::TEXT_DIM
                    };
                    let fill = if selected {
                        widgets::ACCENT_SOFT
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if selected {
                        Stroke::new(1.0, widgets::ACCENT)
                    } else {
                        Stroke::NONE
                    };
                    let button =
                        egui::Button::new(RichText::new(tab.title()).size(14.0).color(text_color))
                            .fill(fill)
                            .stroke(stroke)
                            .min_size(Vec2::new(ui.available_width(), 34.0));
                    if ui.add(button).clicked() && self.tab != tab {
                        self.tab = tab;
                        self.cancel_binding();
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        RichText::new("Emergency release: CTRL+ALT+X")
                            .size(11.0)
                            .color(widgets::TEXT_FAINT),
                    );
                    ui.label(
                        RichText::new("Pause / resume input: CTRL+ALT+P")
                            .size(11.0)
                            .color(widgets::TEXT_FAINT),
                    );
                    ui.label(
                        RichText::new("Devices are grabbed only while capture runs.")
                            .size(11.0)
                            .color(widgets::TEXT_FAINT),
                    );
                });
            });
    }

    fn draw_bottom(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::default()
            .fill(widgets::BG_PANEL)
            .inner_margin(egui::Margin::symmetric(18, 7))
            .stroke(Stroke::new(1.0, widgets::BORDER));
        egui::Panel::bottom("status_bar")
            .frame(frame)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(session) = &self.capture {
                        let shared = session.shared();
                        if shared.suspended() {
                            widgets::status_dot(ui, widgets::WARN);
                            ui.label(
                                RichText::new(
                                    "Capture paused — input released for the desktop; virtual gamepad neutral. Click Resume capture or press CTRL+ALT+P again.",
                                )
                                .size(12.0)
                                .color(widgets::TEXT_DIM),
                            );
                        } else {
                            widgets::status_dot(ui, widgets::OK);
                            ui.label(
                                RichText::new(format!(
                                    "Capture running · {} Hz · {} device(s) grabbed · {} ticks",
                                    shared.measured_hz(),
                                    shared.grabbed_devices().len(),
                                    shared.ticks()
                                ))
                                .size(12.0)
                                .color(widgets::TEXT_DIM),
                            );
                        }
                    } else {
                        widgets::status_dot(ui, widgets::TEXT_FAINT);
                        ui.label(
                            RichText::new(
                                "Capture stopped — keyboard and mouse (or touchpad) are free",
                            )
                            .size(12.0)
                            .color(widgets::TEXT_DIM),
                        );
                    }
                });
            });
    }
}

/// Start the GUI. Blocks until the window is closed.
pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_TITLE)
            .with_app_id("wuwa-bridge")
            .with_inner_size([1240.0, 860.0])
            .with_min_inner_size([1000.0, 680.0]),
        ..Default::default()
    };
    eframe::run_native(
        APP_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
