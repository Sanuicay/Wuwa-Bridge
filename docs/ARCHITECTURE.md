# Architecture

WuWa Bridge is a single native Linux process (Rust, egui/eframe). It reads the
physical keyboard and mouse directly from Linux evdev, turns them into a
virtual Xbox-style gamepad through uinput, and lets scrcpy forward that
gamepad to an Android phone over UHID. There is no daemon, no root helper, no
X11/xdotool/XTest path.

## Windows backends

On Windows 10/11 (`#[cfg(windows)]`), the Linux-specific modules are swapped at compile time while `translate.rs`, `config.rs`, `app/`, `sdl.rs`, and `scrcpy.rs` stay shared:

- **`src/capture/windows.rs` + `src/capture/win_translate.rs`**: Dedicated time-critical thread running `WH_KEYBOARD_LL` / `WH_MOUSE_LL` hooks (for keys, buttons, wheel, and blocking) plus Raw Input (`WM_INPUT` with `RIDEV_INPUTSINK`) for unaccelerated mouse motion. Set-1 scancodes are mapped onto Linux keycodes via `keys::from_win_scancode` so profiles are portable. Because LL hooks cannot distinguish physical devices, `src/devices/windows.rs` exposes two pseudo-devices: `win:keyboard` ("All keyboards") and `win:mouse` ("All mice and touchpads").
- **`src/gamepad/vigem.rs`**: Virtual Xbox 360 wired controller via ViGEmBus 1.22.0 (`vigem-client`), using the XUSB report mapping in `src/gamepad/mod.rs` (with stick Y axes inverted for XInput). SDL3 enumerates it with its built-in XInput mapping.
- **`src/config.rs`**: Profiles are stored in `%APPDATA%\wuwa-bridge\profiles\`.
- **`src/scrcpy.rs`**: Uses `PATHEXT` for lookup, falls back to `adb.exe` bundled alongside `scrcpy.exe`, sets `CREATE_NO_WINDOW` on child processes, and exports `SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS=1`.

```
physical keyboard / mouse
   |  /dev/input/event*  (evdev, EVIOCGRAB only while capture runs)
   v
capture worker thread ── InputFrame (keys, mouse buttons, wheel, pointer delta)
   |                        |
   |                        v
   |                    Translator.update(frame, profile, dt)
   |                        |
   |                        v
   |                    GamepadState (left/right stick, triggers, 15 buttons)
   |                        |
   v                        v
CaptureShared snapshot   VirtualGamepad (uinput, /dev/input/eventN)
   |                        |
   v                        v
GUI pages (sticks,       SDL3 gamepad view -> scrcpy --gamepad=uhid -> Android UHID -> WuWa
tester, dashboard)
```

## Source map

| File | Responsibility |
|---|---|
| `src/lib.rs` | Library root; exports the modules below. |
| `src/main.rs` | Thin entry point: `wuwa_bridge::app::run()`. |
| `src/app/mod.rs` | `App` state, the `eframe::App` implementation, per-frame polling (`poll_all`), capture/scrcpy/listener lifecycle, profile actions, click-to-bind state, top bar/nav/status bar, `run()`. |
| `src/app/pages.rs` | The six pages: Dashboard, Controls, Mouse, Movement, Controller Tester, Logs & Diagnostics, plus the profile bar. |
| `src/app/widgets.rs` | Palette/theme, card/banner/slider helpers, live stick visual, axis bar, and the clickable controller diagram (`controller_visual`). |
| `src/capture.rs` | Grab session, worker loop, pause/resume and emergency release, listen-only session (click-to-bind), hot-unplug handling, shared snapshot. |
| `src/translate.rs` | Pure translation from `InputFrame` + `Profile` + `dt` to `GamepadState`. No I/O. |
| `src/gamepad.rs` | `Target` (17 outputs), `GamepadState`, uinput `VirtualGamepad` creation/apply/release, device identity and SDL mapping string. |
| `src/devices.rs` | sysfs discovery of `/dev/input/event*`, udev property parsing, keyboard/mouse/gamepad/touchpad classification, capture candidate filter, pause and emergency key constants. |
| `src/config.rs` | `Profile`, `MovementSettings`, `MouseSettings`, `Bindings`, `InputSource`; TOML load/save, clamping (`sanitize`), key-name table, profile directory helpers. |
| `src/scrcpy.rs` | Locating scrcpy/adb, version and flag probing, `adb devices` parsing, argument construction, managed `ScrcpySession` child process. |
| `src/sdl.rs` | Minimal SDL3 FFI: init/shutdown, joystick list, gamepad open/axis/button, explicit mapping helpers. |
| `src/logbuf.rs` | Bounded ring buffer shared by capture/scrcpy/UI. |
| `src/bin/wuwa-probe.rs` | CLI diagnostics: gamepad selftest, device list, SDL tests, mapping validation, scrcpy probe, profile print. |

The prompt's suggested layout (`src/input/`, `src/gamepad/`, `src/ui/`, ...)
was collapsed into modules named by responsibility because the codebase is
small (about 7,600 lines including tests). The boundaries that matter are
kept: `translate.rs` and `gamepad.rs` know nothing about the GUI, `app/` does
no input I/O itself, and every hardware interaction goes through
`capture.rs`/`devices.rs`/`gamepad.rs`/`sdl.rs`/`scrcpy.rs`.

## Threads and shared state

| Thread | What it does |
|---|---|
| GUI thread (eframe/winit) | Draws at ~30 fps (`request_repaint_after(33 ms)`). At the start of each frame `poll_all()` drains channels/flags; pages only read snapshots. Never blocks on a device read, `adb` or scrcpy. |
| Capture worker (one per running `CaptureSession`) | Owns the opened (and normally grabbed) `evdev::Device`s, a `Translator` and the `VirtualGamepad`. Polls, translates and emits at the configured tick rate. While paused the grabs are released, translation is skipped and the pad is neutral; a resume request re-grabs the devices. Ends on stop request, emergency combo, device loss or write error; cleanup ungrabs and neutralizes. |
| Probe thread | One-shot scrcpy/adb probe (`scrcpy --version`, `scrcpy --help`, `adb devices`) whose results arrive over an `mpsc` channel (`ProbeMsg`). |
| Listen session (click-to-bind) | Separate read-only `CaptureSession` (`start_listen`): no grab, no gamepad; only publishes `latest_input`. |
| scrcpy child + helpers | The scrcpy process plus two reader threads (stdout/stderr into `LogBuffer`) and a waiter thread (`try_wait` every 50 ms, records exit code, kills on stop). |

Shared state, all thread-safe:

- `Arc<Mutex<Profile>>` - the active profile is shared with the capture worker
  so slider edits apply on the next tick without restarting capture.
- `CaptureShared` - `running`, `emergency`, `suspended`, `resume_requested`,
  `last_error`, `grabbed` device labels, `latest_state`, `latest_input`,
  `ticks`, `measured_hz`.
- `ScrcpyShared` - `running`, `exit_code`, `pid`, and the log handle.
- `LogBuffer` - `Arc<Mutex<VecDeque<String>>>`, fixed capacity (500 default,
  800 in the GUI).

## Capture lifecycle

`CaptureSession::start(paths, profile, tick_hz)`:

1. Opens every selected device. All opens happen before any grab; any failure
   closes everything and leaves no device grabbed. A missing or unreadable
   device is therefore reported before any kernel object exists.
2. Creates the virtual gamepad (uinput). A failure here also leaves all
   devices ungrabbed (devices are dropped, closing their fds).
3. Grabs each device with `EVIOCGRAB`. A failed grab ungrabs the ones already
   grabbed before returning the error (the gamepad is dropped with the
   session).
4. Spawns the worker and returns; `Drop` (and `stop()`) sets the stop flag and
   joins the worker.

Only the Capture button on the Dashboard starts this. Nothing is grabbed at
startup, while tuning settings, while binding, or in the controller tester.
Click-to-bind uses the listen session (read-only, no grab) unless capture is
already running, in which case the capture session's published `latest_input`
is used - a grabbed device cannot be read by a second file handle in the same
process.

### Worker loop (`run_engine`)

- Devices are set non-blocking. Each pass drains every device's queued events
  with `fetch_events()`, and all of them feed one `InputFrame`.
- Emergency check runs on every ingested event *before* translation.
- Pause/resume check (`CTRL+ALT+P`) runs on every ingested event while
  Output mode is active. When not suspended the chord sets `suspended`,
  resets the translator, neutralises the gamepad, ungrabs every device and
  clears `grabbed`; while suspended the same chord stores
  `resume_requested`. The frame is cleared either way so the held chord keys
  cannot retrigger. The loop keeps polling while suspended (ungrabbed devices
  still deliver events, and the desktop receives them too), checks emergency,
  publishes `latest_input` for click-to-bind, and does no translation or
  gamepad writes. A resume request (from the chord or the GUI's **Resume
  capture** button) re-grabs every device on the next loop iteration, clears
  the frame, resets the translator and clears `suspended`; a grab failure
  stops capture with the error.
- A read error means the device is gone: it is removed from the list, its grab
  is dropped, the frame is cleared (so a key held at unplug time cannot stick)
  and the error is logged. If no devices remain, capture stops.
- Ticks run at `tick_hz` (50-500 Hz, default 250, set in the GUI). Between
  ticks the loop sleeps until the next deadline (at most 2 ms at a time).
  If it falls behind, missed ticks are skipped rather than burst-run.
- On each tick: lock the profile, `translator.update(frame, &profile, dt)`,
  `gamepad.apply(&state)` (diff-only writes). Wheel and relative motion are
  zeroed after the tick so each belongs to exactly one tick.
- Every ~8 ms it publishes `latest_state` and `latest_input` for the GUI (the
  stick visuals and live readouts). `measured_hz` is computed over 500 ms
  windows.
- Exit (stop/emergency/error/device loss): reset the translator, apply the
  neutral `GamepadState`, ungrab every device, clear `grabbed`, publish a
  neutral state.

### Failure and shutdown guarantees

- Stop button / `CaptureSession::drop` -> stop flag -> worker cleanup.
- Emergency combo -> loop breaks immediately -> same cleanup, then the GUI
  shows a banner ("Input released with CTRL+ALT+X ...").
- Window close -> eframe drops `App` -> `CaptureSession::drop` joins the
  worker (ungrab + neutral) and `ScrcpySession::drop` stops the child.
- Process killed / crash -> the kernel closes the event fds (which releases
  `EVIOCGRAB`) and destroys the uinput device when the last fd is closed. A
  held key cannot outlive the process.
- Any device error path neutralizes before stopping.
- SDL3 is initialised with `SDL_NO_SIGNAL_HANDLERS=1` so its default
  SIGINT/SIGTERM capture cannot swallow a `kill` meant for the winit loop.

## Pause/resume and emergency release

`CTRL+ALT+P` = `KEY_LEFTCTRL` (29) + `KEY_RIGHTALT` (100) + `KEY_P` (25)
toggles pause for a running capture: the first press ungrabs every device,
neutralises the gamepad and clears the frame, but keeps the worker and the
virtual gamepad and scrcpy session alive. Ungrabbed devices are broadcast to
the desktop and to the worker's own open fds, so the desktop works again and
click-to-bind still sees `latest_input`; input is not translated and the pad
stays neutral. Pressing the chord again while suspended (or clicking **Resume
capture**, which calls `CaptureShared::request_resume()`) sets the resume
request; the worker re-grabs all devices, clears the frame and resumes output.
The top bar pill shows "Capture paused" while suspended. Letter chords are
used instead of F-keys because Ctrl+Alt+Fn is a kernel VT switch that still
fires while an evdev device is grabbed.

`CTRL+ALT+X` = `KEY_LEFTCTRL` (29) + `KEY_RIGHTALT` (100) + `KEY_X` (45),
all three held on the captured devices at the same time. It is checked on the
raw key set before the frame is translated, so it works even while other keys
or mouse buttons are held and cannot be swallowed by a binding. When it fires
the combo does not reach the gamepad: the worker exits, ungrabs, neutralizes,
and the GUI stops capture and shows the banner. **Right Alt** is required; left
Alt does not trigger it. The emergency chord also works while paused (the
ungrabbed fds still receive events), stopping the session.

## Virtual gamepad (`gamepad.rs`)

- Identity: bus `BUS_USB` (0x0003), vendor `0x1209` (pid.codes), product
  `0x5757`, version `0x0100`, name `WuWa Bridge Virtual Gamepad`. SDL's
  built-in database has no 0x1209 entry with this product, so SDL's generic
  Linux gamepad auto-mapping is used; an explicit mapping string is also
  defined and is what `SDL_GAMECONTROLLERCONFIG` exports to scrcpy.
- Outputs: 4 stick axes (`ABS_X/Y`, `ABS_RX/RY`), 2 trigger axes
  (`ABS_Z/RZ`), 11 `BTN_GAMEPAD`-range buttons (A, B, X, Y, LB, RB, Back,
  Start, Guide, L3, R3, i.e. BTN_SOUTH/EAST/NORTH/WEST, TL, TR, SELECT,
  START, MODE, THUMBL, THUMBR), `BTN_TL2`/`BTN_TR2` (in the capability set so
  the button layout matches a standard gamepad; SDL exposes them as b6/b7)
  and one hat (`ABS_HAT0X/Y`) for the D-pad.
- `Target` is the 17-logical-output enum used everywhere (bindings, controller
  diagram, tester). `GamepadState` stores buttons as a bitmask plus left/right
  stick and trigger floats; `apply` emits only changed events.
- `set(target, pressed)` sets triggers to 1.0/0.0 (digital bindings) and
  buttons to bits. `stick_to_raw` is a plain linear map of -1..=1 onto
  -32768..=32767 (Y positive = down, matching evdev/SDL, so W = -1 is up);
  `trigger_to_raw` maps 0..=1 onto 0..32767. Triggers are emitted as
  `ABS_Z`/`ABS_RZ` and the D-pad as hat axes; the remaining targets are
  emitted as key events (`evdev_button`).

## Translation (`translate.rs`)

`shape_magnitude(raw, deadzone, curve, scale)`:

```
if raw <= deadzone: 0
t = clamp((raw - deadzone) / (1 - deadzone), 0, 1)
shape = t^curve * scale       (clamped to 0..1)
```

**Left stick (movement keys).** `dx = right - left`, `dy = down - up`
(so W gives `y = -1`, up on screen). The direction vector is normalized when
moving (W+D -> unit diagonal, no faster than W). The magnitude target is
`shape(1.0, deadzone, curve, sensitivity)` while any movement key is held,
else 0. With `ramp_per_second > 0` the magnitude moves linearly toward the
target by `ramp_per_second * dt` (so it attacks and releases at the same rate);
with 0 it jumps. The old direction is kept while ramping down so the stick
does not snap sideways, and is cleared once magnitude reaches neutral.
`state.left = direction * magnitude`. `dt` is clamped to 0..0.25 s and
non-finite values become 0.

**Right stick (mouse).** Per tick: `target = [dx * sensitivity_x *
multiplier, dy * sensitivity_y * multiplier]`, invert X/Y if set, then the
target vector is scaled down to length `max_speed` if it exceeds it. `dx, dy`
are accumulated pointer counts for the tick: `REL_X/REL_Y` events from a
mouse, plus touchpad `ABS_X/ABS_Y` position changes while `BTN_TOUCH` is down
(computed at each `SYN_REPORT`, scaled by 2.5 to roughly match an 800 DPI
mouse; the first contact only seeds the position and a lift clears it). If the
pointer moved,
`velocity += (target - velocity) * smoothing` (EMA with alpha = `smoothing`,
clamped 0.05..1). If the mouse did not move, `velocity *= exp(-decay_per_second
* dt)` and values below 1e-4 snap to 0. The output is the velocity direction
with magnitude `shape(|velocity|, deadzone, curve, 1)` (radial deadzone/curve
applied to speed; output limited to 1). So the stick returns to neutral on its
own when the mouse rests.

**Bindings.** Every other output is a direct binding from an `InputSource`
(key, mouse button, wheel up/down) via `state.set(target, frame.is_active(src))`.
Triggers are therefore digital on/off. Bindings are independent of the two
stick paths. Touchpad tool keys (`BTN_TOOL_FINGER/DOUBLETAP/...`) are filtered
out during ingest and never become bindable keys; `BTN_LEFT`/`BTN_RIGHT`/
`BTN_MIDDLE` are mouse buttons.

Defaults (full file: `config/default-profile.toml`): A=Space, B=E, X=Q, Y=F,
LB=1, RB=2, LT=LeftShift, RT=RightMouse, Back=Tab, Start=Esc, Guide=3, L3=C,
R3=V, D-pad=Arrow keys; movement W/S/A/D; right-stick defaults sensitivity
0.01 per count, multiplier 1.0, smoothing 0.4, deadzone 0.1, curve 1.0,
max_speed 1.0, decay 14/s.

## Configuration (`config.rs`)

Profiles are TOML files in `$XDG_CONFIG_HOME/wuwa-bridge/profiles/` (or
`~/.config/wuwa-bridge/profiles/`). The GUI lists the files, creates a new
`Wuthering Waves.toml` (the default profile) on first launch, and refuses to
overwrite an existing file when creating. `Profile::from_toml` applies
`sanitize()` on load; `save_profile` sanitizes a copy before writing, so out-of-range or
non-finite values can never reach the engine:

| Setting | Range |
|---|---|
| movement.deadzone / mouse.deadzone | 0.0 - 0.9 |
| movement.sensitivity | 0.05 - 1.0 |
| movement.curve, mouse.curve | 0.25 - 5.0 |
| movement.ramp_per_second | 0 - 100 |
| mouse.sensitivity_x / _y | 0.0001 - 1.0 (absolute value) |
| mouse.multiplier | 0.05 - 10.0 |
| mouse.smoothing | 0.05 - 1.0 |
| mouse.max_speed | 0.05 - 1.0 |
| mouse.decay_per_second | 0 - 100 |

The Controls, Mouse and Movement pages edit the active profile in memory;
a change marks it dirty (shown as an "unsaved changes" pill) and is applied
live to the running capture through the shared `Arc<Mutex<Profile>>`. Save
writes the TOML. `InputSource` serializes as a human-readable string (`"W"`,
`"RMB"`, `"WheelUp"`, ...) using a fixed key-name table in `config.rs`; the same
names are shown on the controller diagram.

## GUI (`app/`)

- Window: 1240x860 default, 1000x680 minimum, app id `wuwa-bridge`, title
  `WuWa Bridge`. Dark palette from `widgets.rs` (one accent color #7aa2f7).
- Shell: top bar (title, capture/scrcpy status pills), left navigation rail
  (six tabs, emergency-release reminder at the bottom), bottom status bar
  (measured tick rate, grabbed device count, tick counter).
- **Dashboard** - quick-start steps; pipeline status (uinput writable,
  readable capture candidates, SDL3 sees the virtual gamepad, scrcpy/adb probe
  results, Android device); capture controls (start/stop, pause with
  CTRL+ALT+P and Resume capture button, tick-rate slider 50-500 Hz, grabbed
  devices, measured Hz); input device checklist (only
  non-virtual keyboards, mice and touchpads are candidates, unreadable ones
  are disabled with a permission hint); scrcpy controls (serial combo, fullscreen, max FPS,
  launch/stop, exact flag preview) and log of the command.
- **Controls** - profile bar (selector, Save, New/Create, Delete with confirm),
  clickable Xbox-style diagram (click a control to start binding, pending
  control highlighted), and a per-control table with Bind/Reset. A pending
  bind captures the next new key press / mouse button / wheel step through a
  listen session and stops listening; `Reset` restores the built-in default.
  `CTRL+ALT+P` and `CTRL+ALT+X` are not assignable because the worker consumes them first.
- **Mouse** - sliders for the right-stick path with live right-stick visual
  fed from `CaptureShared.latest_state` every frame.
- **Movement** - per-direction key binding table (W/S/A/D default) and
  left-stick tuning with live left-stick visual.
- **Controller Tester** - independent of capture and scrcpy: lists SDL3
  joysticks, can open one as an SDL gamepad, shows the gamepad type, GUID,
  mapping (for our virtual pad) and live axes/bars and button chips. This is
  the same path scrcpy uses to find gamepads.
- **Logs & Diagnostics** - copyable diagnostics text (environment, uinput,
  devices, SDL list, tool probe) and the colored log ring with Copy/Clear.
  Copy uses `Context::copy_text` (Wayland clipboard) and shows a flash.

Every frame calls `poll_all()` which only reads atomics/mutexes and drains the
probe channel. `scrcpy::ScrcpySession` and `CaptureSession` are optional fields
of `App`; dropping them is the shutdown path.

## scrcpy integration (`scrcpy.rs`)

- `probe_scrcpy()` finds `scrcpy` on `PATH`, reads the version from
  `scrcpy --version`, then parses `scrcpy --help` for `--gamepad=uhid`,
  `--keyboard=disabled` and `--mouse=disabled`.
- `probe_adb()`/`list_adb_devices()` parse `adb devices -l` (`serial`,
  `state`, `model`); the dashboard offers only ready devices in the serial
  combo.
- Launch args (only flags the installed scrcpy supports):
  `scrcpy --gamepad=uhid --keyboard=disabled --mouse=disabled --max-fps=N
  [--fullscreen] [--serial=SERIAL]`. Keyboard and mouse forwarding are
  disabled on purpose so the captured keyboard/mouse never reaches Android
  directly - only the virtual gamepad does.
- The child gets `SDL_GAMECONTROLLERCONFIG=<explicit mapping>` in its
  environment as a belt-and-braces measure in addition to SDL's auto-mapping.
  (Requires scrcpy's SDL to be SDL3 or sdl2-compat; both installed versions
  qualify.)
- stdout/stderr are read on helper threads into the GUI log; the waiter thread
  records the exit code. The GUI polls `ScrcpyShared` and logs when it exits.

## Security and reliability properties

- No root, no daemon, no shell command construction from user input: scrcpy
  is `Command::new(path).args(&[fixed flags])`; adb is invoked with fixed
  arguments. Profiles are parsed as TOML data, never executed.
- No game memory reading/modification, no macros, no anti-cheat interaction.
- `EVIOCGRAB` is used only while capture is running and only on the devices
  the user ticked. The virtual gamepad itself is never opened for capture
  (`capture_candidates` excludes virtual devices and our own gamepad).
- Periodic device rescan (1 s) only updates the device list; it never grabs.
- No persistent grabbing across restarts; nothing is written outside
  `~/.config/wuwa-bridge`.
