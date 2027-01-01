# Testing

## Windows

Automated and probe checks run on Windows (rustc 1.101.0, MSVC, SDL3 3.4.20, scrcpy 5.1, adb 37.0.4, ViGEmBus 1.22.0):

- `cargo test`: **66 passed, 0 failed** (including `win_translate`, `from_win_scancode`, `xusb_report`, `capture::tests::open_and_drop_installs_and_removes_hooks`, and engine FakeBackend tests).
- `cargo clippy --all-targets -- -D warnings`: **pass**.
- `cargo build --release` + `scripts/package-windows.ps1`: **pass** (`dist/wuwa-bridge-windows-x86_64.zip`, 4.5 MB, with `SDL3.dll` bundled).
- `wuwa-probe devices`: **pass** (lists `win:keyboard`, `win:mouse`, and physical Raw Input HID/mouse/keyboard devices).
- `wuwa-probe scrcpy probe`: **pass** (scrcpy 5.1 + bundled adb 37.0.4 detected, `--gamepad=uhid --keyboard=disabled --mouse=disabled` verified).
- `wuwa-probe gamepad-selftest` / `sdl selftest`: `ViGEmBus` service is `RUNNING`, `Client::connect()` succeeded, and `plugin()` returned `WinError(483)` immediately after driver install (reboot required to finish ViGEmBus initialization). Not yet verified on a real phone.

Manual checklist still to run after reboot / with a phone attached:
- `wuwa-probe gamepad-selftest --pattern` and `wuwa-probe sdl selftest` (confirm Guide button behavior).
- Start capture by clicking the button, verify no stuck drag, verify typing blocked in Notepad.
- Drag the GUI title bar for 5 s while capture blocks (verify hook is not dropped).
- Kill from Task Manager while blocking (verify immediate recovery).
- End-to-end phone test with `scrcpy --gamepad=uhid` (including unfocused window test).

Two layers: automated tests that need no hardware, and hardware-in-the-loop
procedures for what cannot be tested automatically. This page records what was
actually run and observed on the reference machine (NixOS 27.05pre, kernel
7.4.0-cachyos, SDL 3.4.20, scrcpy 3.3.4 system-wide / 5.0.1 in the dev shell;
the NixOS setup was applied on 2026-12-24 so the user is in the `input` group
and the 70-wuwa-bridge.rules uaccess rule is installed) and, once a phone was
attached, on a real Android phone; it also lists what remains unverified.

## Automated checks

All run from the repository root inside `nix develop`:

```sh
cargo build            # both binaries, no warnings
cargo test             # 50 unit tests
cargo clippy --all-targets
cargo fmt --check
nix build .#           # sandboxed release build; runs the test suite in the check phase
```

Observed on 2026-12-23:

| Command | Result |
|---|---|
| `cargo test` | 50 passed, 0 failed |
| `cargo build` | success, 0 warnings |
| `cargo clippy --all-targets` | 0 warnings |
| `nix build .#` | success; `result/bin/wuwa-bridge` and `result/bin/wuwa-probe` |
| GUI launch (`nix develop --command cargo run --bin wuwa-bridge`) | process stayed alive with the window open (had `/dev/dri/renderD128` open) and exited with status 143 on `SIGTERM` |

### What the 50 unit tests cover

`cargo test -- --list` groups them by module. They are pure logic tests: no
`/dev/input`, no `/dev/uinput`, no SDL, no scrcpy process, no display.

**`capture` (8)** - the parts of the capture loop that are testable without a
kernel device:

| Test | Asserts |
|---|---|
| `emergency_combo_needs_all_three_keys` | CTRL+ALT+X fires only when Left Ctrl + Right Alt + X are all held; Left Alt or a partial combo does not |
| `pause_combo_is_p_not_emergency` | Left Ctrl + Right Alt + P is the pause chord; it does not trigger the X emergency combo and releasing P clears it, while X does not count as pause |
| `key_press_release_and_repeat` | key state tracking, release and auto-repeat handle correctly |
| `mouse_buttons_are_not_keyboard_keys` | `BTN_LEFT` etc. never satisfy a keyboard binding |
| `relative_motion_accumulates_and_wheel_counts` | `REL_X/Y` accumulate into the mouse delta; wheel events count as `WheelUp`/`WheelDown` |
| `touchpad_absolute_motion_becomes_relative_delta` | `BTN_TOUCH` + `ABS_X/ABS_Y` seed the first contact with no jump, subsequent moves become relative delta × 2.5 per `SYN_REPORT`, a new contact re-seeds without a jump, and `BTN_TOOL_*` tool keys never enter `keys` or `mouse_buttons` |
| `starting_without_devices_is_an_error` | an empty device list is rejected before anything is created |
| `starting_with_unopenable_device_reports_it` | a missing/unreadable device path fails before uinput is touched and no device is grabbed |

**`config` (8)** - default profile round-trips through TOML; every `Target` has
a default binding; key names map to human-readable strings and back; save/load
of profile files; the default profile is created when the profile directory is
empty; `sanitize` clamps out-of-range and non-finite values; profile file
stems are safe.

**`devices` (5)** - udev bitmap parsing (single word, multiple words high word
first, empty bitmap), event minor-number decoding, and `capture_candidates`
including readable touchpads while excluding virtual devices and our own
gamepad.

**`gamepad` (8)** - diff-only event emission covering all capabilities; D-pad
hat directions; GUID matches the documented layout; the SDL mapping references
every axis and button; stick/trigger raw conversion endpoints; `sanitize`
clamps and drops non-finite values; `Target` indices are stable; trigger
targets use the analog fields.

**`logbuf` (2)** - ring drops the oldest lines; cloned handles share storage.

**`scrcpy` (7)** - `adb devices -l` parsing (ready, no device); missing binary
is reported as an error; argument construction includes `--gamepad=uhid`,
`--keyboard=disabled`, `--mouse=disabled` and omits flags the installed
scrcpy does not advertise; version parsing; tool lookup on `PATH`.

**`translate` (12)** - shape function (deadzone, curve, scale); W/S/A/D
direction; diagonal normalisation; opposite keys cancel; magnitude ramping;
reset to neutral; bindings drive buttons/triggers/D-pad; mouse delta to
right-stick velocity; exponential smoothing; exponential decay; max-speed
clamp and invert; deadzone/curve on the right stick.

### What the unit tests do not cover

- The real evdev read loop, `EVIOCGRAB`, key-state recovery after unplug, and
  the emergency combo on physical hardware (see below).
- The uinput device against the real kernel and SDL3 (covered by
  `wuwa-probe`, below).
- The scrcpy child process, its logs and exit handling (covered by the phone
  run below, not by unit tests).
- GUI rendering, layout and interaction (needs a Wayland session and eyes).

## Hardware-in-the-loop checks that were run

These use real kernel objects and were observed to pass on the reference
machine on 2026-12-23:

| Command | Observed |
|---|---|
| `wuwa-probe gamepad-selftest` | PASS - created `/dev/input/event17`: name `WuWa Bridge Virtual Gamepad`, vendor 0x1209, product 0x5757, version 0x0100, bus 0x0003, udev `ID_INPUT_JOYSTICK` set, all 13 keys and all 8 abs axes present, node readable |
| `wuwa-probe sdl selftest` (auto-mapping) | PASS - SDL saw `guid=0300c099091200005757000000010000`, `is_gamepad=true`, `type=standard`; every axis/button round-tripped through the kernel |
| `wuwa-probe sdl selftest --with-mapping` | PASS - same result with `SDL_GAMECONTROLLERCONFIG` registered first |
| `wuwa-probe mapping validate` | PASS - `SDL_AddGamepadMapping` accepts the explicit mapping string for the virtual GUID |
| `wuwa-probe scrcpy probe` | PASS - scrcpy 3.3.4 found, `--gamepad=uhid`, `--keyboard=mode` and `--mouse=mode` supported, adb 37.0.1, no device attached; would run `scrcpy --gamepad=uhid --keyboard=disabled --mouse=disabled --max-fps=60 --fullscreen` |
| GUI launch + `SIGTERM` | window process stayed alive 6 s and exited 143 on `SIGTERM` (after the SDL signal-handler fix; before it, SDL3 swallowed SIGTERM) |

`--pattern` and `wuwa-probe sdl watch` are for watching the pad by hand
(`evtest` or a terminal live readout); they were not needed for the above.

### Real phone run: scrcpy UHID forwarding and Wuthering Waves (2026-12-23)

Phone: Xiaomi Redmi 23117RA68G (Android 16, serial `aucaibnrgigiyh5l`),
Wuthering Waves global. The host ran the dev-shell scrcpy 5.0.1 through the
app's own `ScrcpySession` and the arguments it builds:
`scrcpy --gamepad=uhid --keyboard=disabled --mouse=disabled --max-fps=60 --serial=...`.
Screenshots (`adb exec-out screencap -p`), `getevent` logs and screen
recordings were taken during the runs; they are not stored in the repository.

| Check | Observed |
|---|---|
| scrcpy connects through `ScrcpySession` | server log: `Device: [Xiaomi] Redmi 23117RA68G (Android 16)`, no SDL/gamepad errors |
| Android registers the forwarded pad | `dumpsys input` lists `Microsoft X-Box 360 Pad`, bus 0x0006 (UHID), vendor 0x045e, product 0x028e, controller number 1, class GAMEPAD |
| All 17 outputs reach Android | `adb shell getevent -l /dev/input/event8` shows the pad's raw events: `BTN_GAMEPAD` and the other buttons, `ABS_X/Y/Z/RX/RY/RZ` rescaled to 0..65535 (centre 0x8000), `ABS_HAT0X/Y` -1/0/1, trigger axes 0..65535 |
| Stopping scrcpy releases the pad | child exits, the UHID input device disappears from Android, WuWa shows its controller-disconnected notice and returns to touch mode |
| WuWa accepts controller input | first controller input opens the "Switch Operation Mode" dialog. A touch tap on its Confirm button (`adb shell input tap`) switches the game into Controller mode (gamepad-icon transition, then controller HUD prompts). In our probes the dialog did not react to the pad's A or D-pad (no focus highlight appeared); touching the phone or Settings -> Controls works |
| Gameplay through the pad | jump on A, forward movement on left stick, camera rotation on right stick, B, triggers and D-pad were observed in the game (screenshots and a 10 s screen recording) |
| Engine path end-to-end | `CaptureSession` on synthetic uinput keyboard + mouse -> scrcpy -> phone: Android `getevent` logs `BTN_GAMEPAD` down/up per Space tap and stick axes for W and mouse; with the pad in controller mode the in-game screenshots show the jump (Space), forward run (W), camera turn (mouse), B (Q) and LT (`LeftShift`, state `left_trigger=1.0`) |

### Capture engine against synthetic uinput devices

At the time of the first engine run the user was not in the `input` group and
physical `/dev/input/event*` nodes had no uaccess ACL, so the real
`CaptureSession` was exercised with devices created by the same user through
`/dev/uinput` (temporary `examples/` binaries during the session, not kept in
the repository):

- The keyboard and mouse uinput devices were given `BTN_SOUTH`/`BTN_EAST`
  capabilities and no `BTN_MOUSE`-range buttons. udev's `ID_INPUT_JOYSTICK`
  test then tags them and applies the seat uaccess ACL, so their event nodes
  are readable without root. This is a test workaround for the engine path;
  it does not change the physical-device permission requirement.
- Observed through the real engine at 250 Hz: `running=true` with both
  devices grabbed (`event17 (WuWa Test Keyboard)`,
  `event18 (WuWa Test Mouse)`), measured 250 Hz; W held gives
  `state.left=[0,-1]` and release `[0,0]`; mouse motion gives
  `state.right≈[0.92,0]`, then decay to `[0,0]`; LeftShift gives
  `left_trigger=1.0`; a Space tap sets button bit 0 (`buttons=0x1`) while held.
- Emergency release: Left Ctrl + Right Alt + X held -> capture stops
  (`running=false`, `emergency_triggered=true`), devices ungrabbed
  (`grabbed=[]`), gamepad neutralised.
- Hot unplug: removing the keyboard logs `capture device ... disconnected:
  No such device` and capture continues on the mouse; removing the mouse ends
  capture with `all capture devices disconnected` and the gamepad is
  neutralised. The shared grabbed-device list drops a device as soon as it
  disconnects.
- **Touchpad (2026-12-24, after the touchpad feature was added):** a synthetic
  uinput touchpad (`BTN_LEFT`, `BTN_TOUCH`, `BTN_TOOL_FINGER`,
  `BTN_TOOL_DOUBLETAP`, `ABS_X` 0..1272 res 12, `ABS_Y` 0..672 res 12) was
  driven through the real `CaptureSession` at 250 Hz. Observed: touch down at
  (500, 300) gave `right=[0,0]` (no jump); five +20-unit X steps (×2.5 gain =
  50 counts, sensitivity 0.01) gave a peak `right=[0.500, 0]`; `BTN_LEFT` set
  `mouse_buttons={Left}` while `BTN_TOOL_FINGER` never entered `keys`; lifting
  `BTN_TOUCH` decayed the right stick to `[0,0]` in 86 ms; re-touching at
  (900, 600) re-seeded with `right=[0,0]`. The temporary example was deleted
  after the run.
- **Pause/resume (2026-12-24, after the pause feature was added):** a
  synthetic uinput keyboard (Left Ctrl, Right Alt, P, X, Space) driven
  through the real `CaptureSession` at 250 Hz. Observed: Space set a gamepad
  button and cleared on release; Left Ctrl + Right Alt + P gave
  `suspended=true`, `grabbed=[]`, neutral state, capture still running with
  no emergency; Space while paused stayed off the gamepad; Left Ctrl + Right
  Alt + P **again** cleared `suspended`, re-grabbed the device and Space
  worked again (the chord is a toggle); pausing again and calling
  `request_resume()` (the method the Resume capture button calls) also
  cleared `suspended`, re-grabbed and restored input; Left Ctrl + Right Alt +
  X still set `emergency_triggered` and released the grab. The probe was
  run under `sudo` only because the freshly created synthetic node's uaccess
  ACL was not applied yet (physical nodes are readable as the user); the
  example was deleted after the run. The user confirmed the pause/resume
  chord and all of the above work on physical hardware on 2026-12-24.

## Physical verification (manual pass)

### Physical keyboard, mouse and touchpad (live evdev capture)

The NixOS setup was applied on 2026-12-24 (`hardware.uinput.enable = true`,
`/etc/udev/rules.d/70-wuwa-bridge.rules` from `services.udev.packages`, and
the user in the `input` group). `wuwa-probe devices` now shows `read=yes` for
the physical keyboard (`event0`) and the touchpad (`event10`) and lists them
as capture candidates. The user confirmed on 2026-12-24 that physical
keyboard/touchpad capture, the pause/resume chord, the emergency chord and
Launch scrcpy from the GUI work; the interactive steps below are kept as a
reproducible checklist:

1. `wuwa-probe devices` - the keyboard, mouse and touchpad rows say
   `read=yes` and appear under "capture candidates".
2. Start the GUI, tick keyboard + touchpad (or mouse), press **Start capture**.
3. Type into any other window - nothing should appear (the device is grabbed).
4. Move the mouse (or drag one finger on the touchpad) - the Mouse page's
   right-stick visual and Dashboard Hz readout move; the left-stick visual
   follows W/A/S/D.
5. Press **Left Ctrl + Right Alt + P** together - the top bar pill changes
   to "Capture paused", `Grabbed: none` appears on the Dashboard, the mouse
   and keyboard work in other windows again and scrcpy stays connected. Drive
   the pad (W / mouse) while paused - the virtual gamepad must stay neutral.
   Press **Left Ctrl + Right Alt + P** again - devices are grabbed again
   and input reaches the gamepad; the pill returns to "Capture running".
   Pause once more and click **Resume capture** on the Dashboard - the same
   re-grab happens.
6. Press **Left Ctrl + Right Alt + X** together - capture stops, banner
   "Input released with CTRL+ALT+X", keys work again immediately. Confirm
   that Left Alt + X without Right Alt does *not* trigger it.
7. Start capture again, unplug the keyboard - log line "capture device …
   disconnected", no stuck key, capture stops if no devices remain.
8. `kill -TERM` the GUI while capture runs - process exits promptly and no
   input device stays grabbed (`wuwa-probe devices` still works, typing works).

### GUI visual and interaction check

The window was confirmed to start under GNOME/mutter Wayland and to exit
cleanly, but a screenshot could not be captured (mutter rejects both
`wlr-screencopy`/`grim` and the GNOME Shell screenshot D-Bus API for this
session), so layout, readability and widget interaction were verified only by
compilation and code review. A manual pass should cover, on the Dashboard:
pipeline card rows, device checklist and permission hint, Start/Stop capture,
tick-rate slider, scrcpy flags preview and Launch/Stop; on Controls: clicking
the diagram and the table Bind/Reset, profile Save/New/Delete-with-confirm and
the unsaved-changes pill; on Mouse and Movement: sliders and live stick
visuals; on Controller Tester: Refresh, open-gamepad, live axes and buttons;
on Logs & Diagnostics: Copy diagnostics and log Copy/Clear.

## Status summary

| Area | Status |
|---|---|
| Unit tests (50) | passing |
| Build, clippy, fmt, Nix package | passing |
| Virtual gamepad (uinput) + sysfs identity | verified on hardware |
| SDL3 detection as a standard gamepad (auto and explicit mapping) | verified on hardware |
| scrcpy/adb discovery, flags and argument construction | verified on hardware |
| scrcpy UHID forwarding to a phone | verified on a real phone (scrcpy 5.0.1; Android lists the pad and receives all 17 outputs) |
| Wuthering Waves controller mode and gameplay | verified on a real phone via the virtual pad and via the full `CaptureSession` engine (synthetic uinput devices). The "Switch Operation Mode" dialog was confirmed by touch |
| Capture engine (grab, translation, pause/resume, emergency release, hot unplug) | verified through the real `CaptureSession` with synthetic uinput keyboard, mouse and touchpad; pause `CTRL+ALT+P` toggles release/re-grab (and Resume capture re-grabs), neutral pad while paused |
| Touchpad input (absolute `ABS_X/Y` → relative mouse, `BTN_TOUCH`, tool keys) | unit-tested and verified through the real `CaptureSession` with a synthetic uinput touchpad; physical touchpad confirmed by the user 2026-12-24 |
| Physical keyboard/mouse/touchpad capture | permissions fixed on 2026-12-24 (`read=yes`); confirmed by the user in an interactive pass 2026-12-24 (steps below) |
| GUI launches under Wayland, terminates on SIGTERM | verified; used end-to-end by the user 2026-12-24; layout screenshot not captured on this desktop |
