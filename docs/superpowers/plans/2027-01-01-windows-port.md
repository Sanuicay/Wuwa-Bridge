# Windows Port Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make WuWa Bridge build and run natively on Windows 10/11 (x86_64, MSVC) with the same features (keyboard and mouse to virtual gamepad to scrcpy `--gamepad=uhid`), and keep the Linux build working.

**Architecture:** The Linux-only pieces (evdev capture with `EVIOCGRAB`, uinput gamepad, sysfs discovery, XDG paths, pkg-config SDL3) move behind per-platform modules selected with `#[cfg(target_os = ...)]`. Shared code (translation, engine loop, profiles, GUI, SDL FFI, scrcpy) stops depending on the `evdev` crate. A new `Key(u16)` type keeps Linux keycode numbers, so existing profile TOML files work on both OSes. On Windows, capture uses low-level hooks (`WH_KEYBOARD_LL`, `WH_MOUSE_LL`) to read and block input, plus Raw Input for unaccelerated mouse motion. The virtual pad is a ViGEmBus Xbox 360 target, which SDL3 and therefore scrcpy see as a standard XInput gamepad.

**Tech Stack:** Rust 2021, eframe/egui 0.38 (glow), `windows-sys` (Win32 hooks, Raw Input, windows), `vigem-client` 0.1 (ViGEmBus 1.22.0 driver), SDL3 (official `SDL3-devel-*-VC.zip`), scrcpy for Windows (3.3.4+/5.0.1), GitHub Actions `windows-latest`.

**Spec:** No separate spec. The requirement is "port this repo to Windows"; the "Design decisions" section below is the spec this plan argues from. Repo docs for current behavior: `docs/ARCHITECTURE.md`, `README.md`.

## Design decisions

| # | Decision | Why |
|---|---|---|
| D1 | Keep one cross-platform codebase; Linux behavior and its 50 tests stay unchanged. | The two platforms share about 80% of the code (translate, config, GUI, SDL, scrcpy). A fork would split fixes. |
| D2 | Virtual gamepad on Windows is **ViGEmBus 1.22.0** through the `vigem-client` crate (Xbox 360 wired target, `045E:028E`). | It's the only mature way for a user-mode app to create an XInput pad that SDL3/scrcpy enumerate. The project was retired in 2023, but the last signed driver still works on Win10/11. The gamepad module is a backend boundary, so a successor such as a VHF/UMDF driver can be added later. |
| D3 | Capture on Windows is **global per device class** ("All keyboards" and "All mice and touchpads" appear as two pseudo-devices in the existing checklist). | LL hooks cannot tell physical devices apart and cannot block per device. The alternative, the Interception kernel driver, means a second driver install plus a reboot. The existing UI and `CaptureSession::start(&[PathBuf])` work unchanged with two pseudo paths: `win:keyboard` and `win:mouse`. |
| D4 | Keys, mouse buttons and wheel come from the LL hooks. Mouse **motion** comes from Raw Input (`WM_INPUT`, `RIDEV_INPUTSINK`). | Hooks see every key and button and can swallow them. Raw Input gives unaccelerated device counts, which match evdev `REL_X/REL_Y`, and keeps arriving while the mouse hook swallows `WM_MOUSEMOVE`. |
| D5 | Internal key identity stays **Linux keycode numbering** (`Key(u16)`). Windows set-1 scancodes are mapped onto it. | Set-1 scancodes 0x01–0x58 equal Linux keycodes 1–88, so the mapping table is small. Profiles, display names and tests are shared. |
| D6 | SDL3 on Windows links against the official VC dev zip fetched by `scripts/fetch-sdl3.ps1` into `vendor/SDL3` (gitignored). `SDL3.dll` is copied next to the binaries. | The hand-written FFI in `src/sdl.rs` is kept as is. No CMake build is needed. |
| D7 | Profiles live in `%APPDATA%\wuwa-bridge\profiles\` on Windows. | This is the standard per-user roaming config location. |

## Global Constraints

- Targets: `x86_64-unknown-linux-gnu` (existing) and `x86_64-pc-windows-msvc` (new). Windows 10 1903+ and Windows 11.
- Linux must keep passing: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` and `nix build .#`.
- Windows must pass: `cargo clippy --all-targets -- -D warnings && cargo test`, with `cargo build --release` producing `wuwa-bridge.exe` and `wuwa-probe.exe`.
- The `evdev` crate may only be imported in files under `#[cfg(target_os = "linux")]`: `src/capture/linux.rs`, `src/gamepad/uinput.rs`, `src/devices/linux.rs` and the Linux-only parts of `src/bin/wuwa-probe.rs`.
- No admin rights at runtime on Windows. The only admin step is the one-time ViGEmBus installer.
- No network access, telemetry, game memory access or macros. scrcpy/adb are launched with fixed arguments and no shell, as today.
- Existing profile TOML files must load unchanged on both platforms. The serialized names (`"W"`, `"RMB"`, `"KEY_F13"`, …) don't change.
- Emergency chord `LeftCtrl + RightAlt + X` and pause chord `LeftCtrl + RightAlt + P` must behave the same on Windows.
- Use the `windows-sys` version already pulled in by winit (`cargo tree -i windows-sys`) to avoid a duplicate in `Cargo.lock`.

## Review Focus

1. **Starting capture with a mouse click**: the button-down reaches the desktop, then capture starts and would swallow the button-up, leaving a stuck drag or selection. Expected: a release whose press was not swallowed is always passed through. Tested by `pass_through_releases_keys_pressed_before_grab` (Task 8).
2. **AltGr layouts and the E0 fake-shift prefixes**: Right Alt on AltGr layouts also sends a synthetic LeftCtrl (scan `0x21D`), and navigation keys send fake `E0 2A`/`E0 36` shifts. Expected: neither becomes a key, so the chords need a real LeftCtrl and Shift bindings don't flicker. Tested by `win_scancode_ignores_synthetic_ctrl_and_fake_shifts` (Task 8).
3. **High-resolution and fractional wheel deltas** (precision touchpad scroll, free-spin wheels send deltas under 120). Expected: partial deltas add up to exactly one step per 120, in both directions, with no step per tiny delta. Tested by `wheel_accumulator_emits_one_step_per_120` (Task 8).
4. **Absolute-mode mice** (RDP, VMs, pen tablets; `MOUSE_MOVE_ABSOLUTE`). Expected: the first sample only seeds the position, later samples become deltas, and the camera doesn't jump. Tested by `absolute_mouse_first_sample_seeds_without_motion` (Task 8).
5. **Windows silently removing a slow LL hook** (`LowLevelHooksTimeout`). Expected: the hook procs do only atomics and a channel send, run on a dedicated time-critical thread, and the GUI or engine stalling never stalls them. Tested by the manual "drag the GUI window for 5 s while capture blocks" step (Task 9).

---

## File structure

| Path | Status | Responsibility |
|---|---|---|
| `src/keys.rs` | create | `Key(u16)` and its constants, `RawEvent`/`EventKind`, raw-name table, `from_win_scancode` (pure, all platforms) |
| `src/capture/mod.rs` | from `src/capture.rs` | `CaptureShared`, `CaptureSession`, `ingest_event`, engine loop over `Box<dyn InputBackend>` |
| `src/capture/backend.rs` | create | `InputBackend` trait, `PollOutcome`, `open_backend()` dispatch, test `FakeBackend` |
| `src/capture/linux.rs` | create | evdev backend (code moved out of today's `capture.rs`) |
| `src/capture/windows.rs` | create | hook and Raw Input thread, Windows backend |
| `src/capture/win_translate.rs` | create | pure Windows message → `RawEvent` helpers: `PassThrough`, `WheelAccumulator`, `AbsMouseTracker`, `mouse_message_events` (compiled and tested on all platforms) |
| `src/gamepad/mod.rs` | from `src/gamepad.rs` | `Target`, `GamepadState`, raw conversions, `GamepadIdentity`, `XusbReport`/`xusb_report`, SDL mapping string |
| `src/gamepad/uinput.rs` | create | Linux `VirtualGamepad` (moved) |
| `src/gamepad/vigem.rs` | create | Windows `VirtualGamepad` (ViGEm) |
| `src/devices/mod.rs` | from `src/devices.rs` | `InputDeviceInfo`, `capture_candidates`, chord constants, `list_input_devices` re-export |
| `src/devices/linux.rs` | create | sysfs discovery and bitmap helpers (moved) |
| `src/devices/windows.rs` | create | two pseudo-devices and Raw Input device enumeration for the probe |
| `src/platform.rs` | create | user-facing platform strings and the gamepad-backend availability check |
| `src/config.rs`, `src/translate.rs`, `src/scrcpy.rs`, `src/sdl.rs`, `src/app/*.rs`, `src/bin/wuwa-probe.rs`, `src/main.rs`, `src/lib.rs` | modify | per task |
| `Cargo.toml`, `build.rs`, `.gitignore` | modify | target-specific deps, SDL3 on Windows |
| `scripts/fetch-sdl3.ps1`, `scripts/package-windows.ps1` | create | SDL3 fetch and release zip |
| `.github/workflows/ci.yml`, `cd.yml` | modify | Windows job and release asset |
| `docs/WINDOWS_SETUP.md` | create | install and usage on Windows |
| `README.md`, `docs/ARCHITECTURE.md`, `docs/TROUBLESHOOTING.md`, `docs/TESTING.md` | modify | platform sections |

Tasks 1–5 run on **Linux** (the existing dev shell) and leave Linux green. Tasks 6–11 need a **Windows machine** with the MSVC build tools, rustup stable, scrcpy for Windows, and ViGEmBus 1.22.0. The current Windows workstation has none of these yet.

---

### Task 1: Platform-neutral key and event types

**Files:**
- Create: `src/keys.rs`
- Modify: `src/lib.rs` (add `pub mod keys;`), `src/translate.rs`, `src/config.rs`, `src/capture.rs` (only `ingest_event`, its helpers and its tests), `src/devices.rs` (chord constants)

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)] pub struct Key(pub u16);` with `pub const` values equal to the Linux codes for every key in `config.rs::KEY_NAMES`, plus `KEY_KP0..KEY_KP9`, `KEY_KPENTER` (96), `KEY_KPSLASH` (98), `KEY_KPASTERISK`, `KEY_KPMINUS`, `KEY_KPPLUS`, `KEY_KPDOT`, `KEY_COMPOSE` (127), `KEY_F13`(183)..`KEY_F24`(194), `BTN_LEFT` (0x110), `BTN_RIGHT`, `BTN_MIDDLE`, `BTN_SIDE` (0x113), `BTN_EXTRA` (0x114), `BTN_TOUCH` (0x14a), `BTN_TOOL_FINGER` (0x145), `BTN_TOOL_QUINTTAP` (0x148), `BTN_TOOL_DOUBLETAP` (0x14d), `BTN_TOOL_TRIPLETAP` (0x14e), `BTN_TOOL_QUADTAP` (0x14f).
  - `impl Key { pub fn raw_name(self) -> Option<&'static str>; pub fn from_raw_name(s: &str) -> Option<Key>; }`, where the raw names are the evdev-style identifiers (`"KEY_F13"`, `"BTN_SIDE"`) for every constant above.
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum EventKind { Key, Rel, Abs, Syn }`
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct RawEvent { pub kind: EventKind, pub code: u16, pub value: i32 }`, with `pub const REL_X: u16 = 0; REL_Y = 1; REL_WHEEL = 8; ABS_X = 0; ABS_Y = 1; SYN_REPORT = 0;`
  - `InputFrame.keys: HashSet<Key>`, `InputSource::Key(Key)`, `key_display_name(Key) -> String`, `ingest_event(&mut InputFrame, &RawEvent)`, `mouse_button_for(Key) -> Option<MouseButton>`, `EMERGENCY_KEYS: [Key; 3]`, `PAUSE_KEYS: [Key; 3]`

- [ ] **Step 1: Write failing tests in `src/keys.rs`**

```rust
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
    for key in [Key::KEY_F13, Key::KEY_F24, Key::KEY_KPENTER, Key::BTN_SIDE, Key::KEY_W] {
        assert_eq!(Key::from_raw_name(key.raw_name().unwrap()), Some(key));
    }
    assert_eq!(Key::from_raw_name("KEY_NOPE"), None);
}
```

And in `src/config.rs` tests:

```rust
#[test]
fn unknown_numeric_key_round_trips() {
    let src = InputSource::Key(Key(600));
    assert_eq!(src.to_string(), "Key(600)");
    assert_eq!(InputSource::parse("Key(600)").unwrap(), src);
}
```

- [ ] **Step 2: Run `cargo test keys:: config::` and confirm it fails with "unresolved module `keys`"**

- [ ] **Step 3: Implement `src/keys.rs`, then replace every `evdev::KeyCode`/`InputEvent` use in `translate.rs`, `config.rs`, `capture.rs::ingest_event`/`is_pointer_tool_key`/`mouse_button_for`/`emergency_pressed`/`pause_pressed` and `devices.rs` chord constants with `Key`/`RawEvent`**

`InputSource::parse` tries `Key::from_raw_name` and then `Key(<u16>)` in place of `KeyCode::from_str`. `key_display_name` falls back to `raw_name()` and then `format!("Key({})", code.0)`. The capture worker converts each `evdev::InputEvent` into a `RawEvent` right after `fetch_events()` (a `fn to_raw(e: &evdev::InputEvent) -> Option<RawEvent>` local to `capture.rs`; it moves to `capture/linux.rs` in Task 2). The `ingest_event` tests in `capture.rs` build `RawEvent`s instead of `evdev::InputEvent`s, with the same values and assertions.

- [ ] **Step 4: Run `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`. Expect all tests to pass (50 existing + 3 new). Then run `grep -rn "evdev" src/translate.rs src/config.rs` and expect no output.**

- [ ] **Step 5: Commit** `git commit -am "introduce platform-neutral Key/RawEvent types"`

---

### Task 2: Split the capture engine from the evdev backend

**Files:**
- Move: `src/capture.rs` → `src/capture/mod.rs`
- Create: `src/capture/backend.rs`, `src/capture/linux.rs`

**Interfaces:**
- Consumes: `RawEvent`, `ingest_event` (Task 1)
- Produces (in `backend.rs`):

```rust
pub(crate) struct PollOutcome { pub lost: Vec<String> /* labels of devices that disappeared */ }
pub(crate) trait InputBackend: Send {
    /// Labels of the devices still open, e.g. "event4 (AT keyboard)" / "All keyboards".
    fn labels(&self) -> Vec<String>;
    /// Grab every device; on error nothing stays grabbed.
    fn grab_all(&mut self) -> Result<(), String>;
    fn ungrab_all(&mut self);
    /// Drain queued events without blocking, in arrival order.
    fn poll(&mut self, out: &mut Vec<RawEvent>) -> PollOutcome;
}
/// Opens all paths (no grab). Fails without leaving anything open.
pub(crate) fn open_backend(paths: &[PathBuf]) -> Result<Box<dyn InputBackend>, String>;
```

- `CaptureSession::start`/`start_listen` keep their public signatures. The order stays: `open_backend`, then `VirtualGamepad::create()`, then `grab_all()`.

- [ ] **Step 1: Write failing engine tests in `src/capture/mod.rs` using a `#[cfg(test)] FakeBackend` in `backend.rs`** (it holds a `Arc<Mutex<VecDeque<RawEvent>>>` the test pushes into, a `grabbed: Arc<AtomicBool>`, and an optional `lose_all_after: usize`). Add `#[cfg(test)] fn start_with_backend(backend: Box<dyn InputBackend>, gamepad: Option<VirtualGamepad>, profile, tick_hz, mode)` so the engine runs without hardware (gamepad `None`, Output mode still exercises grab/pause logic):

```rust
#[test] fn emergency_chord_stops_engine_and_ungrabs()      // push LCtrl,RAlt,X downs → running()==false, emergency_triggered(), !grabbed
#[test] fn pause_chord_ungrabs_then_resume_regrabs()        // push LCtrl,RAlt,P → suspended() && !grabbed; request_resume() → !suspended() && grabbed
#[test] fn losing_all_devices_stops_with_error()           // lose_all_after=0 → last_error()==Some("all capture devices disconnected")
```

For these tests, let `run_engine` accept `Option<VirtualGamepad>` in Output mode and skip writes when it's `None`.

- [ ] **Step 2: Run `cargo test capture::` and confirm it fails (no `FakeBackend`, no `start_with_backend`)**

- [ ] **Step 3: Move the evdev open/grab/ungrab/fetch code into `EvdevBackend` in `capture/linux.rs`; make `run_engine` generic over `Box<dyn InputBackend>`; have `open_backend` dispatch on `cfg(target_os)`**

Engine behavior stays the same as `docs/ARCHITECTURE.md` "Worker loop". When `PollOutcome.lost` is non-empty, call `set_error("capture device {label} disconnected")`, clear the frame and refresh `grabbed` from `labels()`. When `labels()` is empty, stop with "all capture devices disconnected". The existing `start_fails_for_missing_device` test becomes `#[cfg(target_os = "linux")]`.

- [ ] **Step 4: Run the Linux checks from the Global Constraints and expect green. Also run `./target/debug/wuwa-probe devices` and confirm the output is unchanged.**

- [ ] **Step 5: Commit** `git commit -am "split capture engine from evdev backend"`

---

### Task 3: Split the gamepad into shared state and a uinput backend; add the XUSB mapping

**Files:**
- Move: `src/gamepad.rs` → `src/gamepad/mod.rs`
- Create: `src/gamepad/uinput.rs` (`VirtualGamepad` and `diff_events`, moved as is, `#[cfg(target_os = "linux")]`)
- Modify: `src/capture/mod.rs` (`CaptureShared` gets the identity), `src/app/pages.rs` (`is_virtual_joystick`)

**Interfaces:**
- Produces (`gamepad/mod.rs`, all platforms):

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GamepadIdentity { pub label: String, pub vendor: u16, pub product: u16 }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XusbReport { pub buttons: u16, pub left_trigger: u8, pub right_trigger: u8,
                        pub thumb_lx: i16, pub thumb_ly: i16, pub thumb_rx: i16, pub thumb_ry: i16 }
pub fn xusb_report(state: &GamepadState) -> XusbReport;
pub use platform_impl::VirtualGamepad; // uinput on Linux, vigem on Windows (Task 7)
```

- Both `VirtualGamepad`s expose `create() -> io::Result<Self>`, `apply(&GamepadState) -> io::Result<()>`, `release_all() -> io::Result<()>`, `last_state() -> &GamepadState`, `identity() -> GamepadIdentity`. The Linux label is `"WuWa Bridge Virtual Gamepad at /dev/input/eventN"` (or `"… (node pending)"`), vendor `0x1209`, product `0x5757`. `event_path()`/`syspath()` stay Linux-only.
- `CaptureShared::gamepad_identity(&self) -> Option<GamepadIdentity>`, set by `run_engine` at start and cleared at exit.
- XUSB bits: DPAD_UP `0x0001`, DPAD_DOWN `0x0002`, DPAD_LEFT `0x0004`, DPAD_RIGHT `0x0008`, START `0x0010`, BACK `0x0020`, LEFT_THUMB `0x0040`, RIGHT_THUMB `0x0080`, LEFT_SHOULDER `0x0100`, RIGHT_SHOULDER `0x0200`, GUIDE `0x0400`, A `0x1000`, B `0x2000`, X `0x4000`, Y `0x8000`. Triggers are `round(t * 255)`. Sticks are `thumb_lx = stick_to_raw(left[0])` and `thumb_ly = stick_to_raw(-left[1])`, because XInput Y positive means up.

- [ ] **Step 1: Write failing tests in `gamepad/mod.rs`**

```rust
#[test] fn xusb_neutral_is_zero() { assert_eq!(xusb_report(&GamepadState::neutral()), XusbReport::default()); }
#[test] fn xusb_inverts_y_for_xinput() {
    let mut s = GamepadState::neutral(); s.left = [0.0, -1.0]; s.right = [1.0, 1.0];
    let r = xusb_report(&s);
    assert_eq!((r.thumb_lx, r.thumb_ly, r.thumb_rx, r.thumb_ry), (0, 32767, 32767, -32768));
}
#[test] fn xusb_buttons_and_triggers() {
    let mut s = GamepadState::neutral();
    for t in [Target::A, Target::Guide, Target::DPadUp, Target::LeftTrigger] { s.set(t, true); }
    let r = xusb_report(&s);
    assert_eq!(r.buttons, 0x1000 | 0x0400 | 0x0001);
    assert_eq!((r.left_trigger, r.right_trigger), (255, 0));
}
#[test] fn xusb_every_digital_target_has_a_distinct_bit() // 15 non-trigger targets → 15 distinct single bits
```

- [ ] **Step 2: Run `cargo test gamepad::` and confirm it fails with "cannot find function `xusb_report`"**
- [ ] **Step 3: Do the module split, implement `xusb_report`, add `identity()` to the uinput pad, and store the identity in `CaptureShared`. `is_virtual_joystick(j, identity: Option<&GamepadIdentity>)` matches on vendor/product from the identity when capture runs, and otherwise falls back to the Linux constants (`#[cfg(target_os = "linux")]`). On Windows the fallback returns `false`.**
- [ ] **Step 4: Run the Linux checks and expect green.**
- [ ] **Step 5: Commit** `git commit -am "split gamepad backend; add XUSB report mapping"`

---

### Task 4: Platform strings, device module split, config directory

**Files:**
- Create: `src/platform.rs`, `src/devices/linux.rs` (sysfs code and its tests moved)
- Move: `src/devices.rs` → `src/devices/mod.rs`
- Modify: `src/config.rs` (`config_dir`), `src/app/pages.rs`, `src/app/mod.rs`, `src/capture/mod.rs`, `src/lib.rs`

**Interfaces:**
- Produces (`platform.rs`):

```rust
pub const GAMEPAD_BACKEND: &str;      // "uinput" | "ViGEmBus"
pub const SETUP_DOC: &str;            // "docs/NIXOS_SETUP.md" | "docs/WINDOWS_SETUP.md"
pub const GRAB_MECHANISM: &str;       // "EVIOCGRAB" | "low-level input hooks"
pub const INPUT_PERMISSION_HINT: &str;// the existing udev/input-group text | "Windows needs no input permissions."
/// Ok when a virtual gamepad can be created (Linux: /dev/uinput writable; Windows: ViGEmBus reachable, see Task 7).
pub fn gamepad_backend_status() -> Result<(), String>;
```

- `config.rs`: `pub(crate) fn config_dir_from(get: impl Fn(&str) -> Option<OsString>) -> PathBuf`. On Windows it uses `APPDATA`, then `USERPROFILE\AppData\Roaming`. On Linux the logic stays as today. `config_dir()` calls it with `std::env::var_os`.
- `devices/mod.rs` keeps `InputDeviceInfo`, `capture_candidates`, the chord constants and `pub use <platform>::list_input_devices;`.

- [ ] **Step 1: Write failing tests**

```rust
// config.rs
#[cfg(windows)] #[test] fn config_dir_uses_appdata() {
    let dir = config_dir_from(|k| (k == "APPDATA").then(|| r"C:\Users\u\AppData\Roaming".into()));
    assert_eq!(dir, PathBuf::from(r"C:\Users\u\AppData\Roaming\wuwa-bridge"));
}
#[cfg(target_os = "linux")] #[test] fn config_dir_prefers_xdg() {
    let dir = config_dir_from(|k| (k == "XDG_CONFIG_HOME").then(|| "/x".into()));
    assert_eq!(dir, PathBuf::from("/x/wuwa-bridge"));
}
```

- [ ] **Step 2: Run `cargo test config::` and confirm it fails with "cannot find function `config_dir_from`"**
- [ ] **Step 3: Implement. Replace every literal `/dev/uinput`, `/dev/input/`, `docs/NIXOS_SETUP.md`, `EVIOCGRAB`, the `uinput_accessible()` helper and the udev hint in `src/app/` and `src/capture/mod.rs` with `platform::*` or `GamepadIdentity.label`. The dashboard "Virtual gamepad" row shows `Virtual gamepad ({GAMEPAD_BACKEND})` and uses `gamepad_backend_status()`. The "Quick start" step 3 drops the `SDL_GAMECONTROLLERCONFIG` sentence on Windows.**
- [ ] **Step 4: Run the Linux checks and expect green. Then run `grep -rnE '/dev/(u)?input|NIXOS_SETUP|EVIOCGRAB' src/app src/capture/mod.rs` and expect no output.**
- [ ] **Step 5: Commit** `git commit -am "platform module, devices split, per-OS config dir"`

---

### Task 5: scrcpy/adb discovery and child processes on Windows

**Files:**
- Modify: `src/scrcpy.rs`

**Interfaces:**
- Produces:
  - `pub(crate) fn executable_candidates(name: &str, pathext: Option<&str>) -> Vec<String>`. With `None` it returns `[name]`. With `Some(".COM;.EXE;.BAT")` it returns `[name, "name.com", "name.exe", "name.bat"]`, lowercased extensions in PATHEXT order, with duplicates removed.
  - `find_in_path` uses it (PATHEXT is read only on Windows).
  - `probe_adb` falls back to `adb(.exe)` in the same directory as the scrcpy it found, because the scrcpy Windows zip bundles adb.
  - `fn command(path: &Path) -> Command` applies `CREATE_NO_WINDOW` (`0x0800_0000`) via `std::os::windows::process::CommandExt::creation_flags` on Windows. All `Command::new` calls in this file go through it.
  - `ScrcpySession::start` env: `SDL_GAMECONTROLLERCONFIG` on Linux only. `SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS=1` on both platforms, so the pad still reaches scrcpy when its window is not focused.

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn candidates_without_pathext() { assert_eq!(executable_candidates("scrcpy", None), vec!["scrcpy"]); }
#[test] fn candidates_with_pathext() {
    assert_eq!(executable_candidates("adb", Some(".COM;.EXE;.exe")), vec!["adb", "adb.com", "adb.exe"]);
}
#[test] fn scrcpy_env_always_allows_background_joystick_events() {
    assert!(scrcpy_child_env().iter().any(|(k, v)| k == "SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS" && v == "1"));
}
```

(Pull the env list out into `fn scrcpy_child_env() -> Vec<(String, String)>`.)

- [ ] **Step 2: Run `cargo test scrcpy::` and confirm it fails**
- [ ] **Step 3: Implement as specified above**
- [ ] **Step 4: Run the Linux checks, then `./target/debug/wuwa-probe scrcpy probe`, and confirm the output is unchanged on Linux.**
- [ ] **Step 5: Commit** `git commit -am "scrcpy: PATHEXT lookup, bundled adb, no console windows"`

---

### Task 6: Windows build skeleton (Cargo, build.rs, SDL3, stubs)

*Run from here on on Windows (x64 Native Tools or any shell with MSVC on PATH).*

**Files:**
- Modify: `Cargo.toml`, `build.rs`, `.gitignore` (add `/vendor/`), `src/main.rs`
- Create: `scripts/fetch-sdl3.ps1`, `src/devices/windows.rs`, temporary stubs `src/capture/windows.rs` and `src/gamepad/vigem.rs`

**Interfaces:**
- `Cargo.toml`:

```toml
[dependencies]            # shared: serde, serde_json, toml (unchanged)
[target.'cfg(target_os = "linux")'.dependencies]
eframe = { version = "0.38", default-features = false, features = ["default_fonts", "glow", "wayland"] }
evdev = "0.13"
[target.'cfg(windows)'.dependencies]
eframe = { version = "0.38", default-features = false, features = ["default_fonts", "glow"] }
vigem-client = "0.1"
windows-sys = { version = "<as in Cargo.lock>", features = ["Win32_Foundation", "Win32_UI_WindowsAndMessaging",
  "Win32_UI_Input", "Win32_UI_Input_KeyboardAndMouse", "Win32_System_LibraryLoader", "Win32_System_Threading"] }
```

- `build.rs` branches on `CARGO_CFG_TARGET_OS`. `linux` keeps the current pkg-config code. `windows`: `dir = env SDL3_DIR or {CARGO_MANIFEST_DIR}/vendor/SDL3`, `arch = x64 | arm64` from `CARGO_CFG_TARGET_ARCH`. It requires `{dir}/lib/{arch}/SDL3.lib`, or panics with `"SDL3 not found at {dir}; run scripts/fetch-sdl3.ps1 or set SDL3_DIR"`. It emits `rustc-link-search=native={dir}/lib/{arch}` and `rustc-link-lib=dylib=SDL3`, copies `SDL3.dll` into the profile directory (`OUT_DIR/../../..`) **and** its `deps/` subdirectory so test binaries start, and prints `rerun-if-env-changed=SDL3_DIR`. Any other OS panics with "unsupported target OS".
- `scripts/fetch-sdl3.ps1 [-Version 3.4.20]` (the default matches the version tested on Linux) downloads `https://github.com/libsdl-org/SDL/releases/download/release-$Version/SDL3-devel-$Version-VC.zip` and extracts its `SDL3-$Version/` contents into `vendor/SDL3/`. It's idempotent: if `vendor/SDL3/lib/x64/SDL3.lib` exists it skips the download.
- `src/main.rs`: add `#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]`.
- `devices/windows.rs`: `list_input_devices()` returns two `InputDeviceInfo`s: `{event_node: "keyboard", dev_path: "win:keyboard", name: "All keyboards", is_keyboard: true, readable: true}` and `{event_node: "mouse", dev_path: "win:mouse", name: "All mice and touchpads", is_mouse: true, readable: true}`.
- Stubs: `open_backend` returns `Err("Windows capture not implemented yet")`. `VirtualGamepad::create` returns `io::ErrorKind::Unsupported`. Tasks 7 and 9 replace both.

- [ ] **Step 1: Run `cargo build` on Windows before any change and confirm it fails (evdev/pkg-config). Record the first error in the commit message.**
- [ ] **Step 2: Implement the files above**
- [ ] **Step 3: Run `pwsh scripts/fetch-sdl3.ps1; cargo clippy --all-targets -- -D warnings; cargo test`. Expect green (Linux-only tests are `cfg`-gated, the Task 1–5 tests run).**
- [ ] **Step 4: Run `cargo run --bin wuwa-bridge`. The window opens, the Dashboard lists "All keyboards" and "All mice and touchpads", and Start capture shows "Windows capture not implemented yet" without crashing. With a real Xbox/PS pad plugged in, the Controller Tester lists and opens it.**
- [ ] **Step 5: Run `cargo build` on Linux and confirm it's still green, then commit** `git commit -am "windows build skeleton: target deps, SDL3 linking, pseudo devices"`

---

### Task 7: ViGEm virtual gamepad and probe gamepad commands

**Files:**
- Replace stub: `src/gamepad/vigem.rs`
- Modify: `src/platform.rs` (Windows `gamepad_backend_status`), `src/bin/wuwa-probe.rs` (`gamepad-selftest`, `sdl selftest`, `mapping *` on Windows)

**Interfaces:**
- Consumes: `xusb_report`, `GamepadIdentity` (Task 3)
- Produces: `VirtualGamepad` (Windows) that owns `vigem_client::Xbox360Wired<vigem_client::Client>` and `last: GamepadState`.
  - `create()` runs `Client::connect()`, then `Xbox360Wired::new(client, TargetId::XBOX360_WIRED)`, then `plugin()`, then `wait_ready()`, and maps errors through `pub(crate) fn vigem_error_message(e: &vigem_client::Error) -> String`. `BusNotFound` becomes `"ViGEmBus driver not installed — install ViGEmBus 1.22.0 (see docs/WINDOWS_SETUP.md)"`.
  - `apply()` sanitizes the state, skips identical states, and otherwise sends `update(&XGamepad{..})` built from `xusb_report`.
  - `identity()` returns `{label: "ViGEm Xbox 360 controller", vendor: 0x045E, product: 0x028E}`.
  - `Drop` releases all and unplugs.
- Probe on Windows:
  - `gamepad-selftest` creates the pad, finds the new SDL joystick (the one whose id is in the list after plugin but not before, with vendor/product `045E:028E`), emits the existing test pattern, prints PASS/FAIL, and releases.
  - `sdl selftest` runs the existing round-trip assertions against that joystick without registering a mapping, because SDL's built-in XInput mapping is used.
  - `mapping print|validate` prints `"not needed on Windows: SDL uses its built-in Xbox 360 (XInput) mapping"` and exits 0.
  - The Linux-only helpers (`wait_for_event_node`, `wait_until_readable`, sysfs checks) become `#[cfg(target_os = "linux")]`.

- [ ] **Step 1: Write a failing test (Windows-only)**

```rust
#[cfg(windows)] #[test] fn bus_not_found_message_points_to_setup_doc() {
    let msg = vigem_error_message(&vigem_client::Error::BusNotFound);
    assert!(msg.contains("ViGEmBus") && msg.contains("docs/WINDOWS_SETUP.md"));
}
```

- [ ] **Step 2: Run `cargo test gamepad::` on Windows and confirm it fails**
- [ ] **Step 3: Implement as specified above**
- [ ] **Step 4: Run `cargo test` and expect green. With ViGEmBus 1.22.0 installed, run `target\debug\wuwa-probe gamepad-selftest` and expect PASS, then `target\debug\wuwa-probe sdl selftest` and expect every axis and button to pass, **including Guide**. If Guide fails, record it in `docs/TESTING.md` as a known XInput limitation and leave Guide unbound in the Windows profile notes. Without ViGEmBus, `gamepad-selftest` must print the BusNotFound message and exit non-zero.**
- [ ] **Step 5: Commit** `git commit -am "windows: ViGEm virtual gamepad + probe support"`

---

### Task 8: Pure Windows input translation helpers

**Files:**
- Create: `src/capture/win_translate.rs`. It has no Win32 imports, is compiled on every platform (`#[cfg_attr(not(windows), allow(dead_code))]`) and tested on both CIs.
- Modify: `src/keys.rs` (`from_win_scancode`)

**Interfaces:**
- Produces:

```rust
// keys.rs
/// Set-1 scancode (+E0 "extended" flag) → Linux keycode. None for unknown and synthetic codes.
pub fn from_win_scancode(scan: u16, extended: bool) -> Option<Key>;

// win_translate.rs
pub const WM_LBUTTONDOWN: u32 = 0x0201; /* …UP 0x0202, R 0x0204/0x0205, M 0x0207/0x0208,
   WM_MOUSEWHEEL 0x020A, WM_XBUTTONDOWN 0x020B, WM_XBUTTONUP 0x020C, WM_MOUSEHWHEEL 0x020E */
pub struct WheelAccumulator { /* remainder: i32 */ }
impl WheelAccumulator { pub fn push(&mut self, delta: i16) -> i32 /* whole steps, +up */; }
pub struct AbsMouseTracker { /* last: Option<(i32,i32)> */ }
impl AbsMouseTracker { pub fn push(&mut self, x: i32, y: i32) -> (i32, i32); pub fn reset(&mut self); }
/// Hook-message → RawEvents (Key events for BTN_*, Rel REL_WHEEL), each followed by SYN_REPORT.
pub fn mouse_message_events(msg: u32, mouse_data: u32, wheel: &mut WheelAccumulator, out: &mut Vec<RawEvent>);
/// Decides whether a hook swallows an event.
pub struct PassThrough { /* held: HashSet<u16> — ids pressed while not blocking */ }
impl PassThrough { pub fn should_swallow(&mut self, id: u16, pressed: bool, blocking: bool) -> bool; }
```

- `from_win_scancode` rules:
  - Not extended, `0x01..=0x58`, returns `Key(scan)`, except `0x54` and `0x55`, which return `None`. `0x56` is `KEY_102ND`, the ISO `<>` key.
  - Not extended, `0x64..=0x6E` returns `KEY_F13..KEY_F23` (183..193), and `0x76` returns `KEY_F24` (194).
  - Extended table: `1C→96 KPENTER`, `1D→97 RIGHTCTRL`, `35→98 KPSLASH`, `37→99 SYSRQ`, `38→100 RIGHTALT`, `47→102 HOME`, `48→103 UP`, `49→104 PAGEUP`, `4B→105 LEFT`, `4D→106 RIGHT`, `4F→107 END`, `50→108 DOWN`, `51→109 PAGEDOWN`, `52→110 INSERT`, `53→111 DELETE`, `5B→125 LEFTMETA`, `5C→126 RIGHTMETA`, `5D→127 COMPOSE`, `20→113 MUTE`, `2E→114 VOLUMEDOWN`, `30→115 VOLUMEUP`.
  - Extended `2A`/`36` (fake shifts), any scan `> 0xFF` (e.g. `0x21D` AltGr's synthetic Ctrl) and `0` all return `None`.
- `PassThrough` rules: on a press while not blocking, remember the id and return false. On a press while blocking, return false if the id is remembered (autorepeat of a pre-grab key), else true. On a release, return false if the id was remembered (forget it), else return `blocking`.

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn win_scancode_maps_main_block_and_extended_keys() {
    assert_eq!(from_win_scancode(0x11, false), Some(Key::KEY_W));
    assert_eq!(from_win_scancode(0x48, false), Some(Key::KEY_KP8));
    assert_eq!(from_win_scancode(0x48, true),  Some(Key::KEY_UP));
    assert_eq!(from_win_scancode(0x38, true),  Some(Key::KEY_RIGHTALT));
    assert_eq!(from_win_scancode(0x1D, false), Some(Key::KEY_LEFTCTRL));
    assert_eq!(from_win_scancode(0x64, false), Some(Key::KEY_F13));
}
#[test] fn win_scancode_ignores_synthetic_ctrl_and_fake_shifts() {
    assert_eq!(from_win_scancode(0x21D, false), None);
    assert_eq!(from_win_scancode(0x2A, true), None);
    assert_eq!(from_win_scancode(0x36, true), None);
    assert_eq!(from_win_scancode(0, false), None);
}
#[test] fn wheel_accumulator_emits_one_step_per_120() {
    let mut w = WheelAccumulator::default();
    assert_eq!(w.push(40), 0); assert_eq!(w.push(40), 0); assert_eq!(w.push(40), 1);
    assert_eq!(w.push(-240), -2); assert_eq!(w.push(-60), 0); assert_eq!(w.push(60), 0);
}
#[test] fn absolute_mouse_first_sample_seeds_without_motion() {
    let mut a = AbsMouseTracker::default();
    assert_eq!(a.push(1000, 1000), (0, 0)); assert_eq!(a.push(1010, 995), (10, -5));
    a.reset(); assert_eq!(a.push(0, 0), (0, 0));
}
#[test] fn mouse_messages_become_btn_and_wheel_events() {
    // WM_RBUTTONDOWN → [Key BTN_RIGHT 1, Syn]; WM_XBUTTONDOWN with HIWORD(mouse_data)=2 → BTN_EXTRA 1;
    // WM_MOUSEWHEEL with HIWORD=(-120i16) → [Rel REL_WHEEL -1, Syn]; WM_MOUSEHWHEEL → no events
}
#[test] fn pass_through_releases_keys_pressed_before_grab() {
    let mut p = PassThrough::default();
    assert!(!p.should_swallow(0x110, true, false)); // click Start capture: down passes
    assert!(!p.should_swallow(0x110, false, true)); // up after grab still passes
    assert!(p.should_swallow(0x110, true, true));   // next click is swallowed
    assert!(p.should_swallow(0x110, false, true));
    assert!(p.should_swallow(17, false, true));     // stray release while blocking is swallowed
}
```

- [ ] **Step 2: Run `cargo test win_translate keys::` and confirm it fails**
- [ ] **Step 3: Implement as specified above**
- [ ] **Step 4: Run `cargo test` and expect green on **both** Linux and Windows.**
- [ ] **Step 5: Commit** `git commit -am "pure windows input translation helpers"`

---

### Task 9: Windows capture backend (hooks and Raw Input thread)

**Files:**
- Replace stub: `src/capture/windows.rs`
- Modify: `src/devices/windows.rs` (add `list_raw_input_devices()` for the probe), `src/bin/wuwa-probe.rs` (`devices` on Windows)

**Interfaces:**
- Consumes: `InputBackend`, `PollOutcome` (Task 2); `from_win_scancode`, `PassThrough`, `WheelAccumulator`, `AbsMouseTracker`, `mouse_message_events` (Task 8); `EMERGENCY_KEYS` (Task 1)
- Produces: `pub(crate) struct WinHookBackend` implementing `InputBackend`, created by `open_backend` for the paths `win:keyboard` and/or `win:mouse`. Any other path fails with `"unknown Windows input device {path}"`. `labels()` returns `"All keyboards"` and/or `"All mice and touchpads"`.
  - `pub struct RawDeviceInfo { pub kind: &'static str /* keyboard|mouse|hid */, pub name: String /* RIDI_DEVICENAME */ }` and `pub fn list_raw_input_devices() -> Vec<RawDeviceInfo>`.

**Design (the implementer writes the code):**
- `WinHookBackend::open` spawns thread `wuwa-input-hook` and waits on a `std::sync::mpsc` handshake for `Result<u32 /* thread id */, String>`, so hook install errors are reported synchronously. The thread:
  1. Sets `THREAD_PRIORITY_TIME_CRITICAL`.
  2. Registers a window class and creates a hidden window that is never shown.
  3. Registers Raw Input for usage page 1, usage 2 (mouse) with `RIDEV_INPUTSINK`, only when `win:mouse` is selected.
  4. Installs `WH_KEYBOARD_LL` (if keyboard) and `WH_MOUSE_LL` (if mouse) with `SetWindowsHookExW(.., GetModuleHandleW(null), 0)`.
  5. Runs `GetMessageW` until `WM_QUIT`.
  6. On exit calls `UnhookWindowsHookEx`, unregisters with `RIDEV_REMOVE` and destroys the window.
- Hook procs read a `thread_local!` `HookState { tx: mpsc::Sender<RawEvent>, block_kbd: Arc<AtomicBool>, block_mouse: Arc<AtomicBool>, pass: PassThrough, wheel: WheelAccumulator, keys_down: HashSet<Key> }`. They must not take locks or allocate beyond the channel send.
  - **Keyboard proc:** skip events with `LLKHF_INJECTED` (pass through, don't record). Compute `scan | (0x200 if fake)` and `extended = flags & LLKHF_EXTENDED`. Map with `from_win_scancode`; unmapped keys pass through and aren't recorded. Send `Key` + `SYN_REPORT` and update `keys_down`. **Failsafe:** if every key in `EMERGENCY_KEYS` is in `keys_down`, store `false` into both block flags before deciding. Swallow (return 1) only when `pass.should_swallow(key.0, pressed, block_kbd)`. Otherwise call `CallNextHookEx`.
  - **Mouse proc:** skip `LLMHF_INJECTED`. Ignore `WM_MOUSEMOVE` for recording, because motion comes from Raw Input, but swallow it while `block_mouse` is set. Feed buttons and wheel through `mouse_message_events` and the same `PassThrough` with id = BTN code.
  - **`WM_INPUT`** (window proc): for `RIM_TYPEMOUSE` with relative motion, send `Rel REL_X lLastX`, `Rel REL_Y lLastY`, `SYN_REPORT`. With `MOUSE_MOVE_ABSOLUTE`, use `AbsMouseTracker`.
- `grab_all` stores `true` into the selected block flags. `ungrab_all` stores `false`. `poll` drains `rx.try_recv()`; if it returns `Disconnected`, it reports every label as lost.
- `Drop` calls `PostThreadMessageW(thread_id, WM_QUIT, 0, 0)` and joins.
- Listen mode (`start_listen`) uses the same backend and never calls `grab_all`.

- [ ] **Step 1: Write a failing test (Windows-only)**

```rust
#[cfg(windows)] #[test] fn open_rejects_unknown_windows_device() {
    let err = open_backend(&[PathBuf::from("win:joystick")]).err().unwrap();
    assert!(err.contains("unknown Windows input device"));
}
#[cfg(windows)] #[test] fn open_and_drop_installs_and_removes_hooks() {
    let b = open_backend(&[PathBuf::from("win:keyboard"), PathBuf::from("win:mouse")]).unwrap();
    assert_eq!(b.labels(), vec!["All keyboards", "All mice and touchpads"]);
    drop(b); // must return (thread joined) within 1 s
}
```

- [ ] **Step 2: Run `cargo test capture::` on Windows and confirm it fails (stub returns Err)**
- [ ] **Step 3: Implement the backend and the probe `devices` listing**
- [ ] **Step 4: Run `cargo test` and expect green. Then do this manual checklist, recording the results in `docs/TESTING.md` under a new "Windows" section:**
  - Start capture by clicking the button. The click does not leave a stuck drag, and keyboard and mouse stop reaching Notepad.
  - Mouse page stick visual follows the mouse, and the cursor stays still.
  - The status bar shows a measured tick rate of at least 240 Hz with tick rate set to 250.
  - `CTRL+ALT+P` releases input (typing in Notepad works) and pressing it again re-grabs it. `CTRL+ALT+X` stops capture and shows the banner.
  - Click-to-bind on Controls picks up `F13`/mouse side button/WheelDown.
  - Drag the WuWa Bridge window by its title bar for 5 s while capture blocks, then release. Capture is still blocking afterwards (the hook was not removed).
  - Kill the process from Task Manager while capture blocks. Keyboard and mouse immediately work again.
  - `target\debug\wuwa-probe devices` lists your physical keyboard, mouse and touchpad.
- [ ] **Step 5: Commit** `git commit -am "windows capture backend: LL hooks + raw input"`

---

### Task 10: CI and release packaging for Windows

**Files:**
- Create: `scripts/package-windows.ps1`
- Modify: `.github/workflows/ci.yml`, `.github/workflows/cd.yml`

**Interfaces:**
- `scripts/package-windows.ps1 [-Profile release] [-Out dist]` builds nothing. It zips `target\release\wuwa-bridge.exe`, `wuwa-probe.exe`, `SDL3.dll`, `LICENSE` and `docs\WINDOWS_SETUP.md` into `dist\wuwa-bridge-windows-x86_64.zip`, and fails if any file is missing.
- CI job `windows` (`runs-on: windows-latest`):
  1. `actions/checkout@v4`
  2. `dtolnay/rust-toolchain@stable` with `components: clippy`
  3. `pwsh scripts/fetch-sdl3.ps1`
  4. `cargo clippy --all-targets -- -D warnings`
  5. `cargo test`
  6. `cargo build --release`
  7. `target\release\wuwa-probe.exe --help`
  8. `pwsh scripts/package-windows.ps1`
  9. `actions/upload-artifact@v4`, name `wuwa-bridge-windows-x86_64`
- CD adds job `windows-release` with `needs: release`: the same build steps, then `gh release upload "$GITHUB_REF_NAME" dist/wuwa-bridge-windows-x86_64.zip --clobber` (only on tag refs).

- [ ] **Step 1: Push a branch and confirm the new `windows` job runs and is green. The Linux jobs must still be green.**
- [ ] **Step 2: Download the artifact on a clean Windows machine (no Rust, no SDL) with ViGEmBus installed and run `wuwa-probe.exe gamepad-selftest`. Expect PASS, which proves `SDL3.dll` is bundled correctly.**
- [ ] **Step 3: Commit** `git commit -am "ci/cd: windows build, tests and release zip"`

---

### Task 11: Documentation and end-to-end verification on a real phone

**Files:**
- Create: `docs/WINDOWS_SETUP.md`
- Modify: `README.md` (badges: add Windows; a "Windows" installation section that links to the setup doc; "Requirements" table per OS), `docs/ARCHITECTURE.md` (remove "no Windows code" and add a Windows backends section covering D2–D4 and the hook/Raw Input thread model), `docs/TROUBLESHOOTING.md` (Windows section), `docs/TESTING.md` (Windows results)

**Content `docs/WINDOWS_SETUP.md` must contain:**
1. Install ViGEmBus 1.22.0 (signed installer from the ViGEmBus GitHub releases; admin once; notes that the project is retired and that Nefarius's Legacinator tool removes old updaters).
2. Download scrcpy for Windows (3.3.4+ or 5.0.1), unzip, and add it to PATH. The bundled adb is found automatically.
3. Enable USB debugging on the phone and accept the RSA prompt.
4. Unzip WuWa Bridge and run `wuwa-probe gamepad-selftest`, `wuwa-probe sdl selftest` and `wuwa-probe scrcpy probe`.
5. First-run flow. It's the same as Linux, except the device list shows "All keyboards" and "All mice and touchpads".
6. Windows-specific notes:
   - Capture blocks **all** keyboards and mice of the selected class.
   - `Ctrl+Alt+Del` always works as a last-resort escape.
   - Input to elevated (admin) windows cannot be captured or blocked (UIPI).
   - SmartScreen warns about unsigned executables.
   - Profiles are stored in `%APPDATA%\wuwa-bridge\profiles`.
   - If a real Xbox controller is connected, scrcpy forwards it too.
7. Security notes that parallel the README (global hooks can see all input; no root or admin at runtime; ADB trust boundary).
8. Uninstall: delete the folder and `%APPDATA%\wuwa-bridge`, and optionally uninstall ViGEmBus.

- [ ] **Step 1: Write the docs**
- [ ] **Step 2: End-to-end check on a Windows PC with a phone:**
  1. Start capture.
  2. Launch scrcpy from the Dashboard (pause with `CTRL+ALT+P` to click it, then resume).
  3. Check that Android lists an Xbox 360 controller.
  4. In Wuthering Waves (Controller mode), check that movement (WASD), camera (mouse), jump, dodge, attack, triggers and the D-pad work.
  5. Check that gameplay input still works with the scrcpy window **unfocused**, which confirms `SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS`.
  6. Check that Copy diagnostics puts text on the Windows clipboard.

  Record the results in `docs/TESTING.md`, with the Windows version, scrcpy version and phone model.
- [ ] **Step 3: Run the Linux checks from the Global Constraints one last time (including `nix build .#`) and expect them to pass.**
- [ ] **Step 4: Commit** `git commit -am "docs: Windows setup, architecture and test results"`
