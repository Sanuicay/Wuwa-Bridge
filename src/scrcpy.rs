//! scrcpy and adb discovery, device listing, and a managed scrcpy process.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::gamepad;
use crate::logbuf::LogBuffer;

#[derive(Clone, Debug, Default)]
pub struct ToolInfo {
    pub name: String,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    /// scrcpy accepts `--gamepad=uhid`.
    pub supports_gamepad_uhid: bool,
    /// scrcpy accepts `--keyboard=<mode>` (in particular `disabled`).
    pub supports_keyboard_mode: bool,
    /// scrcpy accepts `--mouse=<mode>` (in particular `disabled`).
    pub supports_mouse_mode: bool,
    pub error: Option<String>,
}

impl ToolInfo {
    pub fn available(&self) -> bool {
        self.path.is_some() && self.error.is_none()
    }
}

pub(crate) fn executable_candidates(name: &str, pathext: Option<&str>) -> Vec<String> {
    let mut out = vec![name.to_string()];
    if let Some(exts) = pathext {
        for ext in exts.split(';') {
            let ext = ext.trim().to_ascii_lowercase();
            if ext.is_empty() {
                continue;
            }
            let candidate = format!("{name}{ext}");
            if !out.contains(&candidate) {
                out.push(candidate);
            }
        }
    }
    out
}

/// Look up an executable in `PATH` (no shell involved).
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    #[cfg(windows)]
    let pathext = std::env::var("PATHEXT")
        .ok()
        .or_else(|| Some(".COM;.EXE;.BAT;.CMD".to_string()));
    #[cfg(not(windows))]
    let pathext: Option<String> = None;
    let candidates = executable_candidates(name, pathext.as_deref());
    for dir in std::env::split_paths(&path) {
        for candidate_name in &candidates {
            let candidate = dir.join(candidate_name);
            if let Ok(meta) = std::fs::metadata(&candidate) {
                if meta.is_file() && is_executable(&meta) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_meta: &std::fs::Metadata) -> bool {
    true
}

fn command(path: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn run_capture(path: &Path, args: &[&str]) -> Result<String, String> {
    let output = command(path)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    if !output.status.success() && text.trim().is_empty() {
        return Err(format!("{} exited with {}", path.display(), output.status));
    }
    Ok(text)
}

/// Extract the version number from `scrcpy --version` output.
pub fn parse_scrcpy_version(output: &str) -> Option<String> {
    let first = output.lines().next()?.trim();
    let mut words = first.split_whitespace();
    let _name = words.next()?;
    let token = words.next()?;
    let token = token.trim_start_matches('v');
    if token.chars().next()?.is_ascii_digit() {
        Some(token.to_string())
    } else {
        None
    }
}

pub fn probe_scrcpy() -> ToolInfo {
    let mut info = ToolInfo {
        name: "scrcpy".to_string(),
        ..Default::default()
    };
    let Some(path) = find_in_path("scrcpy") else {
        info.error = Some("scrcpy was not found in PATH".to_string());
        return info;
    };
    info.path = Some(path.clone());

    match run_capture(&path, &["--version"]) {
        Ok(text) => info.version = parse_scrcpy_version(&text),
        Err(err) => {
            info.error = Some(format!("could not run scrcpy: {err}"));
            return info;
        }
    }

    match run_capture(&path, &["--help"]) {
        Ok(help) => {
            info.supports_gamepad_uhid = help.contains("--gamepad") && help.contains("uhid");
            info.supports_keyboard_mode = help.contains("--keyboard");
            info.supports_mouse_mode = help.contains("--mouse");
        }
        Err(err) => info.error = Some(format!("could not read scrcpy --help: {err}")),
    }
    info
}

pub fn probe_adb() -> ToolInfo {
    let mut info = ToolInfo {
        name: "adb".to_string(),
        ..Default::default()
    };
    let path = find_in_path("adb").or_else(|| {
        let scrcpy = find_in_path("scrcpy")?;
        let dir = scrcpy.parent()?;
        #[cfg(windows)]
        let names = ["adb.exe", "adb"];
        #[cfg(not(windows))]
        let names = ["adb"];
        names.iter().map(|n| dir.join(n)).find(|p| p.is_file())
    });
    let Some(path) = path else {
        info.error = Some("adb was not found in PATH".to_string());
        return info;
    };
    info.path = Some(path.clone());
    match run_capture(&path, &["version"]) {
        Ok(text) => {
            info.version = text
                .lines()
                .find_map(|line| line.trim().strip_prefix("Version ").map(str::to_string))
                .or_else(|| text.lines().next().map(str::trim).map(str::to_string));
        }
        Err(err) => info.error = Some(format!("could not run adb: {err}")),
    }
    info
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    /// `device`, `unauthorized`, `offline`, ...
    pub state: String,
    pub model: String,
}

impl AdbDevice {
    pub fn is_ready(&self) -> bool {
        self.state == "device"
    }
}

/// Parse `adb devices -l` output. Daemon start-up lines are ignored.
pub fn parse_adb_devices(output: &str) -> Vec<AdbDevice> {
    let mut devices = Vec::new();
    let mut in_list = false;
    for line in output.lines() {
        let line = line.trim();
        if line.starts_with("List of devices attached") {
            in_list = true;
            continue;
        }
        if !in_list || line.is_empty() || line.starts_with('*') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(state) = parts.next() else {
            continue;
        };
        let model = parts
            .find_map(|token| token.strip_prefix("model:").map(str::to_string))
            .unwrap_or_default();
        devices.push(AdbDevice {
            serial: serial.to_string(),
            state: state.to_string(),
            model,
        });
    }
    devices
}

pub fn list_adb_devices(adb_path: &Path) -> Result<Vec<AdbDevice>, String> {
    let text = run_capture(adb_path, &["devices", "-l"])?;
    Ok(parse_adb_devices(&text))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrcpyOptions {
    pub serial: Option<String>,
    pub fullscreen: bool,
    pub max_fps: u32,
}

impl Default for ScrcpyOptions {
    fn default() -> Self {
        Self {
            serial: None,
            fullscreen: true,
            max_fps: 60,
        }
    }
}

/// Flags for scrcpy version 3+. Keyboard and mouse forwarding are disabled
/// because the app translates those inputs itself.
pub fn build_scrcpy_args(options: &ScrcpyOptions) -> Vec<String> {
    let mut args = vec![
        "--gamepad=uhid".to_string(),
        "--keyboard=disabled".to_string(),
        "--mouse=disabled".to_string(),
        format!("--max-fps={}", options.max_fps.max(1)),
    ];
    if options.fullscreen {
        args.push("--fullscreen".to_string());
    }
    if let Some(serial) = &options.serial {
        args.push(format!("--serial={serial}"));
    }
    args
}

/// Pick only flags the installed scrcpy understands.
pub fn scrcpy_args_for(options: &ScrcpyOptions, info: &ToolInfo) -> Vec<String> {
    let mut args = vec!["--gamepad=uhid".to_string()];
    if info.supports_keyboard_mode {
        args.push("--keyboard=disabled".to_string());
    }
    if info.supports_mouse_mode {
        args.push("--mouse=disabled".to_string());
    }
    args.push(format!("--max-fps={}", options.max_fps.max(1)));
    if options.fullscreen {
        args.push("--fullscreen".to_string());
    }
    if let Some(serial) = &options.serial {
        args.push(format!("--serial={serial}"));
    }
    args
}

/// Status of the managed scrcpy process.
#[derive(Debug, Default)]
pub struct ScrcpyShared {
    running: AtomicBool,
    exit_code: Mutex<Option<i32>>,
    pid: AtomicU32,
    log: LogBuffer,
}

impl ScrcpyShared {
    pub fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn exit_code(&self) -> Option<i32> {
        *self.exit_code.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn pid(&self) -> u32 {
        self.pid.load(Ordering::Relaxed)
    }
}

/// A running scrcpy child. Dropping it terminates the process.
pub struct ScrcpySession {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    shared: Arc<ScrcpyShared>,
}

pub(crate) fn scrcpy_child_env() -> Vec<(String, String)> {
    #[allow(unused_mut)]
    let mut env = vec![
        (
            "SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS".to_string(),
            "1".to_string(),
        ),
        // Only forward WuWa Bridge's own virtual gamepad so idle physical
        // controllers / wireless dongles never steal Player 1 (ControllerNum 1)
        // on Android.
        (
            "SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT".to_string(),
            format!("0x{:04x}/0x{:04x}", gamepad::VENDOR_ID, gamepad::PRODUCT_ID),
        ),
    ];
    #[cfg(target_os = "linux")]
    env.push((
        gamepad::SDL_MAPPING_ENV.to_string(),
        gamepad::sdl_mapping_string(),
    ));
    env
}

impl ScrcpySession {
    /// Start scrcpy. On Linux, the virtual gamepad mapping is exported through
    /// `SDL_GAMECONTROLLERCONFIG`. The child's output is appended to `log`.
    pub fn start(scrcpy: &Path, args: &[String], log: LogBuffer) -> Result<Self, String> {
        let mut cmd = command(scrcpy);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in scrcpy_child_env() {
            cmd.env(k, v);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("could not start {}: {e}", scrcpy.display()))?;

        let pid = child.id();
        let shared = Arc::new(ScrcpyShared {
            running: AtomicBool::new(true),
            exit_code: Mutex::new(None),
            pid: AtomicU32::new(pid),
            log: log.clone(),
        });
        log.push(format!(
            "scrcpy started (pid {pid}): {} {}",
            scrcpy.display(),
            args.join(" ")
        ));

        if let Some(stdout) = child.stdout.take() {
            let log = log.clone();
            thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    log.push(format!("scrcpy: {line}"));
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let log = log.clone();
            thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    log.push(format!("scrcpy: {line}"));
                }
            });
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let shared_thread = Arc::clone(&shared);
        let join = thread::Builder::new()
            .name("wuwa-scrcpy-wait".to_string())
            .spawn(move || {
                let mut exited = None;
                loop {
                    if stop_thread.load(Ordering::SeqCst) {
                        let _ = child.kill();
                        exited = child.wait().ok();
                        break;
                    }
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            exited = Some(status);
                            break;
                        }
                        Ok(None) => thread::sleep(Duration::from_millis(50)),
                        Err(err) => {
                            shared_thread.log.push(format!("scrcpy wait failed: {err}"));
                            break;
                        }
                    }
                }
                if let Some(status) = exited {
                    let code = status.code();
                    *shared_thread
                        .exit_code
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = code;
                    shared_thread.log.push(format!("scrcpy exited ({status})"));
                }
                shared_thread.running.store(false, Ordering::SeqCst);
            })
            .map_err(|e| format!("cannot start scrcpy waiter: {e}"))?;

        Ok(Self {
            stop,
            join: Some(join),
            shared,
        })
    }

    pub fn shared(&self) -> &Arc<ScrcpyShared> {
        &self.shared
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for ScrcpySession {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parsing() {
        assert_eq!(
            parse_scrcpy_version("scrcpy 3.3.4 <https://github.com/Genymobile/scrcpy>\n"),
            Some("3.3.4".to_string())
        );
        assert_eq!(
            parse_scrcpy_version("scrcpy 5.0.1 <https://github.com/Genymobile/scrcpy>"),
            Some("5.0.1".to_string())
        );
        assert_eq!(parse_scrcpy_version("garbage"), None);
    }

    #[test]
    fn adb_device_parsing() {
        let text = "List of devices attached\n\
                    * daemon not running; starting now at tcp:5037\n\
                    * daemon started successfully\n\
                    ABC123\tdevice product:foo model:Pixel_8 device:shiba transport_id:1\n\
                    XYZ999\tunauthorized transport_id:2\n\
                    OFFLINE1\toffline\n\
                    \n";
        let devices = parse_adb_devices(text);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].serial, "ABC123");
        assert_eq!(devices[0].state, "device");
        assert_eq!(devices[0].model, "Pixel_8");
        assert!(devices[0].is_ready());
        assert_eq!(devices[1].state, "unauthorized");
        assert!(!devices[1].is_ready());
        assert_eq!(devices[2].state, "offline");
    }

    #[test]
    fn adb_no_devices() {
        assert!(parse_adb_devices("List of devices attached\n\n").is_empty());
    }

    #[test]
    fn candidates_without_pathext() {
        assert_eq!(executable_candidates("scrcpy", None), vec!["scrcpy"]);
    }

    #[test]
    fn candidates_with_pathext() {
        assert_eq!(
            executable_candidates("adb", Some(".COM;.EXE;.exe")),
            vec!["adb", "adb.com", "adb.exe"]
        );
    }

    #[test]
    fn scrcpy_env_always_allows_background_joystick_events() {
        let env = scrcpy_child_env();
        assert!(env
            .iter()
            .any(|(k, v)| k == "SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS" && v == "1"));
        assert!(env.iter().any(|(k, v)| {
            k == "SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT" && v == "0x1209/0x5757"
        }));
    }

    #[test]
    fn scrcpy_args_disable_direct_inputs() {
        let args = build_scrcpy_args(&ScrcpyOptions {
            serial: Some("ABC".to_string()),
            fullscreen: true,
            max_fps: 60,
        });
        assert!(args.contains(&"--gamepad=uhid".to_string()));
        assert!(args.contains(&"--keyboard=disabled".to_string()));
        assert!(args.contains(&"--mouse=disabled".to_string()));
        assert!(args.contains(&"--max-fps=60".to_string()));
        assert!(args.contains(&"--fullscreen".to_string()));
        assert!(args.contains(&"--serial=ABC".to_string()));
    }

    #[test]
    fn scrcpy_args_respect_capabilities() {
        let info = ToolInfo {
            name: "scrcpy".to_string(),
            path: Some(PathBuf::from("/usr/bin/scrcpy")),
            version: Some("2.0.0".to_string()),
            supports_gamepad_uhid: true,
            supports_keyboard_mode: false,
            supports_mouse_mode: false,
            error: None,
        };
        let args = scrcpy_args_for(
            &ScrcpyOptions {
                serial: None,
                fullscreen: false,
                max_fps: 60,
            },
            &info,
        );
        assert!(args.contains(&"--gamepad=uhid".to_string()));
        assert!(!args.iter().any(|a| a.starts_with("--keyboard")));
        assert!(!args.iter().any(|a| a.starts_with("--mouse")));
        assert!(!args.iter().any(|a| a == "--fullscreen"));
    }

    #[test]
    fn missing_scrcpy_binary_reports_error() {
        let log = LogBuffer::new(16);
        let result = ScrcpySession::start(
            Path::new("/nonexistent/scrcpy-does-not-exist"),
            &["--gamepad=uhid".to_string()],
            log,
        );
        assert!(result.is_err());
    }

    #[test]
    fn tool_lookup_finds_a_known_binary_if_present() {
        // Not all environments have `sh` on PATH, so only assert when found.
        if let Some(path) = find_in_path("sh") {
            assert!(path.is_file());
        }
    }
}
