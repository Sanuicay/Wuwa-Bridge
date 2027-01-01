<div align="center">

# 🎮 WuWa Bridge

**Play Android _Wuthering Waves_ on your Linux or Windows PC with your own keyboard and mouse** — while the game runs on a physical phone mirrored to your desktop through scrcpy.

![Rust](https://img.shields.io/badge/Rust-1.99.1-000000?logo=rust&logoColor=white)
![Nix flake](https://img.shields.io/badge/Nix-flake-5277C3?logo=nixos&logoColor=white)
![NixOS](https://img.shields.io/badge/NixOS-26.05-5277C3?logo=nixos&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-desktop-FCC624?logo=linux&logoColor=black)
![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?logo=windows&logoColor=white)
![Wayland](https://img.shields.io/badge/Wayland-only-3b82f6)
![egui/eframe](https://img.shields.io/badge/egui%20%2F%20eframe-0.38-1f6feb)
![SDL3](https://img.shields.io/badge/SDL3-3.4.20-0ea5e9)
![scrcpy](https://img.shields.io/badge/scrcpy-3.3.4%20%2F%205.0.1-2ea44f)
![adb](https://img.shields.io/badge/adb-37.0.1-2ea44f)
![Android](https://img.shields.io/badge/Android-16-3ddc84?logo=android&logoColor=white)
![evdev + uinput](https://img.shields.io/badge/Linux%20input-evdev%20%2B%20uinput-orange)
![Wuthering Waves](https://img.shields.io/badge/Wuthering%20Waves-controller%20mode-6f42c1)
![License](https://img.shields.io/badge/license-MIT-blue)
![CI/CD](https://img.shields.io/badge/CI%2FCD-cargo%20test%20%7C%20clippy%20%7C%20fmt%20%7C%20nix%20build-informational)

</div>

---

## ✨ What it does

WuWa Bridge turns your **keyboard + mouse** (a laptop **touchpad** works too) into a virtual **Xbox-style gamepad**
(GNU/Linux `uinput`) and lets **scrcpy** forward that gamepad to your Android
phone as a **USB HID (UHID) device** — where Wuthering Waves picks it up in
Controller mode.

- ⌨️ **Play with WASD + mouse** — your keyboard becomes the left stick and
  mouse or touchpad motion (drag one finger on a touchpad) the right stick
  (mouse look), with a real deadzone, response curve and smoothing.
- 🎮 **Every button rebindable** — A/B/X/Y, LB/RB, triggers, Back/Start/Guide,
  L3/R3 and the D-pad, with clickable Xbox-style diagram and click-to-bind.
- 🛡️ **Exclusive capture only while active** — `EVIOCGRAB` on the devices you
  tick, released on Stop, pause, disconnect, emergency combo, window close or
  death.
- ⏸️ **Pause and free input** — `Left Ctrl + Right Alt + P` toggles pause:
  it releases the grabs without stopping capture (gamepad stays neutral,
  scrcpy keeps its controller), so you can use the desktop and the GUI; press
  the chord again or click **Resume capture** to grab again.
- 🚨 **Emergency release** — `Left Ctrl + Right Alt + X` stops everything,
  ungrabs your devices and neutralises the gamepad instantly.
- 🧪 **Built-in diagnostics** — `wuwa-probe` CLI and six GUI pages
  (Dashboard, Controls, Mouse, Movement, Controller Tester, Logs & Diagnostics).
- 🧩 **No root, no daemon, no X11/xdotool/XTest, no game memory access, no
  macros, no network.**

### How the pieces fit

```
⌨️🖱️  physical keyboard + mouse or touchpad
        │  evdev (/dev/input/event*) — EVIOCGRAB only while capture runs
        ▼
🦀  capture worker ──► Translator (WASD + mouse → sticks, bindings → buttons)
        │
        ▼
🎮  VirtualGamepad (/dev/uinput, Xbox-style, 13 buttons + 8 axes)
        │  SDL3 gamepad detection
        ▼
📱  scrcpy --gamepad=uhid
        │  ADB / USB
        ▼
🤖  Android UHID controller ──► 🗡️  Wuthering Waves (Controller mode)
```

## 🏷️ Tags & tech stack

**Stack:** Rust 2021 (`rustc`/`cargo` 1.99.1) · eframe/egui 0.38
(`glow` + Wayland, `default_fonts`) · evdev 0.13 · Linux `uinput` · SDL3 3.4
(FFI for gamepad discovery) · scrcpy `--gamepad=uhid` · Android UHID ·
adb · serde + toml · Nix flake (package, app, dev shell) · Cargo.

**Topics / tags:** `rust` `nix` `nixos` `nix-flake` `linux` `wayland` `egui`
`eframe` `sdl3` `evdev` `uinput` `virtual-gamepad` `uhid` `scrcpy` `adb`
`android` `wuthering-waves` `gamepad` `controller` `keyboard-mouse`
`desktop-app` `ci` `cd` `ci-cd` `continuous-integration` `packaging`

**Checks (CI-ready — run locally or in a pipeline):**

```sh
cargo fmt --check && cargo clippy --all-targets && cargo test   # 50 unit tests
nix build .#                                                    # package build + test suite (check phase)
```

**GitHub Actions:**

| Workflow | Trigger | What it does |
|---|---|---|
| [`.github/workflows/ci.yml`](.github/workflows/ci.yml) | every push, every PR, manual | runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and `nix build .#` (with the package check phase) inside `nix develop`; archives the packaged binaries as a build artifact |
| [`.github/workflows/cd.yml`](.github/workflows/cd.yml) | pushing a `v*` tag, manual | checks the tag matches `Cargo.toml`'s version, re-runs the CI checks, builds with Nix, uploads the artifact, and creates the GitHub Release for the tag (pre-built notes, existing releases left untouched) |

```sh
git tag v0.1.0 && git push origin v0.1.0   # triggers CD and creates the release
```

---

## 📋 Requirements

| Need | Why |
|---|---|
| 🐧 Linux with a **Wayland** session (GNOME, KDE, Hyprland, …) | the GUI is built Wayland-only — a pure X11 session is not supported |
| 🎯 write access to `/dev/uinput` | creates the virtual gamepad |
| ⌨️ read access to `/dev/input/event*` for your keyboard, mouse or touchpad | evdev capture |
| 🦀 Rust (edition 2021, stable) + `pkg-config` + **SDL3** dev files | building from source |
| 🖥️ Wayland / OpenGL / fontconfig / freetype runtime libraries | eframe/egui window |
| 📱 `scrcpy` (with `--gamepad=uhid`; 3.3.4 and 5.0.1 tested) | mirrors the phone and forwards the gamepad |
| 🔌 `adb` (Android platform-tools) | dashboard device list / probes (scrcpy itself talks to the phone) |
| 📲 Android phone with USB debugging + **Wuthering Waves** | the game |

> ℹ️ `wuwa-probe devices` marks unreadable nodes and the Dashboard shows the
> same hint, so you can check permissions before starting capture.

---

## 🛠️ Installation

### 🪟 Windows (10 / 11, x86_64)

See [`docs/WINDOWS_SETUP.md`](docs/WINDOWS_SETUP.md) for the full guide:

1. Install **ViGEmBus 1.22.0** (one-time admin install, e.g. `winget install ViGEm.ViGEmBus`).
2. Install **scrcpy** (3.3.4+ or 5.0.1+) and put it on `PATH` (its bundled `adb.exe` is detected automatically).
3. Run `scripts/fetch-sdl3.ps1` and `cargo build --release` (or use the release zip with `SDL3.dll` next to the `.exe` files).

### 🐧 Linux — from source (any distribution)

#### 1. Install the build & runtime dependencies

You need: Rust/cargo, `pkg-config`, **SDL3** (the build script queries
`pkg-config --libs sdl3`), a C linker (`gcc`/`clang`), Wayland client +
`xkbcommon`, OpenGL (`libglvnd` / Mesa), fontconfig and freetype, plus
`scrcpy` and `adb`.

Package names differ per distro — examples:

```sh
# Debian / Ubuntu (SDL3 dev package name may vary by release)
sudo apt install build-essential pkg-config libsdl3-dev \
  libwayland-dev libxkbcommon-dev libglvnd-dev \
  libfontconfig-dev libfreetype-dev scrcpy adb

# Fedora
sudo dnf install gcc pkgconf-pkg-config SDL3-devel \
  wayland-devel libxkbcommon-devel mesa-libGL-devel \
  fontconfig-devel freetype-devel scrcpy android-tools

# Arch Linux
sudo pacman -S base-devel pkgconf sdl3 wayland libxkbcommon mesa \
  fontconfig freetype2 scrcpy android-tools
```

> 🧪 Tested toolchain: rustc/cargo 1.99.1 with SDL3 3.4.20. If your distro
> does not ship SDL3 development files yet, build SDL3 from source or use the
> ❄️ Nix dev shell (below), which provides everything.

#### 2. Build the binaries

```sh
cd wuwa-bridge                 # repository root
cargo build --release          # → target/release/wuwa-bridge, target/release/wuwa-probe
```

Optional — put them on your `PATH`:

```sh
install -Dm755 target/release/wuwa-bridge ~/.local/bin/wuwa-bridge
install -Dm755 target/release/wuwa-probe  ~/.local/bin/wuwa-probe
```

(If `~/.local/bin` is not on your `PATH`, add it or copy to `/usr/local/bin`.)

#### 3. Permissions (one-time, no root at runtime)

**a) Load `uinput` and allow the seat user to write it** — e.g. create
`/etc/udev/rules.d/70-wuwa-bridge.rules` with:

```udev
# Virtual gamepad (/dev/uinput) for the active local seat user
KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"

# Read access to keyboard/mouse/touchpad event nodes for the active local seat user
SUBSYSTEM=="input", KERNEL=="event*", TAG+="uaccess"
```

```sh
echo uinput | sudo tee /etc/modules-load.d/uinput.conf
sudo modprobe uinput
sudo udevadm control --reload
sudo udevadm trigger --subsystem-match=input --subsystem-match=misc
# log out and back in if the ACL is not applied yet
```

> 🔍 You may already have the `uinput` uaccess rule (e.g. Steam installs one).
> Check with `ls -l /dev/uinput` / `getfacl /dev/uinput` before duplicating.
> Prefer the per-seat `uaccess` rule over the broader `input` group; if you do
> use groups: `sudo usermod -aG input "$USER"` (or `uinput` for the virtual
> pad) and **log out and back in**. See [`docs/NIXOS_SETUP.md`](docs/NIXOS_SETUP.md)
> for narrowing the rule to specific devices.

#### 4. Verify

```sh
wuwa-probe devices            # keyboard/mouse/touchpad should show read=yes
wuwa-probe gamepad-selftest   # creates the virtual pad and checks it
wuwa-probe sdl selftest       # SDL3 sees it as a standard gamepad
wuwa-probe scrcpy probe       # scrcpy/adb found, phone listed, flags supported
```

### ❄️ NixOS (flake)

The repository ships a flake (`flake.nix` + `flake.lock`) with the package,
an app and a dev shell.

#### 1. System configuration (`configuration.nix`)

```nix
{ config, pkgs, ... }:
{
  # Virtual gamepad: loads the uinput module and creates the uinput group.
  hardware.uinput.enable = true;

  # Let the active local seat user write /dev/uinput and read input events.
  # The file must be named before systemd's 73-seat-late.rules (which applies
  # TAG+="uaccess"); services.udev.extraRules becomes 99-local.rules and runs
  # too late for uaccess. Skip the uinput line if you already have Steam's rule.
  services.udev.packages = [
    (pkgs.writeTextDir "lib/udev/rules.d/70-wuwa-bridge.rules" ''
      KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"
      SUBSYSTEM=="input", KERNEL=="event*", TAG+="uaccess"
    '')
  ];

  # scrcpy + adb are not bundled in the flake package; provide them system-wide
  environment.systemPackages = with pkgs; [ scrcpy android-tools ];
}
```

Apply with your normal workflow (`sudo nixos-rebuild switch`), then log out and
back in. Alternatives (adding yourself to `uinput` / `input`, narrowing the
event rule to a device name, adb USB permissions) are in
[`docs/NIXOS_SETUP.md`](docs/NIXOS_SETUP.md).

#### 2. Build, run or install

```sh
nix develop                      # dev shell: rustc, cargo, SDL3, scrcpy 5.0.1, adb
  cargo build                    # → target/debug/wuwa-bridge, wuwa-probe
  cargo test                     # 50 unit tests, no devices needed
  cargo run --bin wuwa-bridge    # start the GUI
  exit

nix build .#                     # release package → ./result/bin/{wuwa-bridge,wuwa-probe}
./result/bin/wuwa-bridge

nix run .#                       # build + run without keeping ./result

nix profile install .            # install into your Nix profile
```

> ℹ️ The Nix package wraps the runtime libraries but **does not bundle
> scrcpy/adb** — the app looks them up on `PATH`. With the dev shell they are
> already there; otherwise install `pkgs.scrcpy` and `pkgs.android-tools`
> (system-wide above, or `nix profile install nixpkgs#scrcpy nixpkgs#android-tools`).

---

## 🚀 Running & using

### Start it

```sh
wuwa-bridge          # installed binary
# or, from the repo:
cargo run --bin wuwa-bridge
./result/bin/wuwa-bridge
nix run .#
```

The **Dashboard** opens with a pipeline card, device checklist and the exact
scrcpy command that will be used.

### 🧭 First-time flow (Dashboard)

1. 🔌 **Connect the phone** with USB debugging enabled and accept the RSA
   fingerprint prompt. `adb devices` must list it as `device`.
2. ⌨️ **Tick your keyboard and mouse (or touchpad)** in the input checklist and press
   **Start capture**. This creates the virtual gamepad and grabs the selected
   devices (keystrokes don't leak into other windows while capture is on).
   The card shows measured tick rate and grabbed devices. Your grabbed
   input no longer reaches the desktop — use **Left Ctrl + Right Alt + P**
   to pause (release input) when you need the mouse/keyboard for the GUI or
   other windows, then press the chord again or click **Resume capture**.
3. 📱 **Press Launch** (scrcpy) on the Dashboard *after* capture is running —
   scrcpy enumerates gamepads when it starts. If the grabbed mouse can't
   reach the button, pause with `CTRL+ALT+P` first and resume afterwards.
   The command is shown on the card:
   `--gamepad=uhid --keyboard=disabled --mouse=disabled --max-fps=N
   [--fullscreen] [--serial=…]` (only flags the installed scrcpy knows).
4. 🗡️ On the phone, open **Wuthering Waves**. On the first controller input
   the game shows **“Switch Operation Mode — Controller detected.”** Tap
   **Confirm** on the phone (or set **Settings → Controls → Controller**).
   *Note: in our tests the prompt's buttons did not respond to the virtual
   pad's A/D-pad, so tap the phone screen; in-game controller input works.*
5. 🎮 Play! The Dashboard/Logs show pipeline status; the Mouse and Movement
   pages show live stick visuals.

### 🎮 Default controls (all rebindable)

| Output | Default |
|---|---|
| Movement (left stick) | `W` / `S` / `A` / `D` |
| Mouse (right stick / camera) | mouse or touchpad motion |
| A / B / X / Y | `Space` / `E` / `Q` / `F` |
| LB / RB | `1` / `2` |
| LT / RT | `LeftShift` / `RightMouse` |
| Back / Start / Guide | `Tab` / `Esc` / `3` |
| L3 / R3 | `C` / `V` |
| D-pad | arrow keys |

Left stick: radial deadzone, response curve, sensitivity and linear ramp.
Right stick: exponential smoothing on mouse/touchpad motion, speed cap,
deadzone/curve and exponential decay back to neutral. All values are clamped
on load/save. On a touchpad, drag one finger to move the camera; a physical
click is the mouse button (desktop tap-to-click and two-finger scroll gestures
are libinput features and are not forwarded).

### ⏸️ Pause and free the keyboard/mouse (use the desktop while capture runs)

While capture runs the selected keyboard, mouse or touchpad is grabbed
exclusively, so the desktop and the GUI do not receive it — the app's own
**Launch scrcpy** button and sliders cannot be clicked with the grabbed input.

Hold **Left Ctrl + Right Alt + P** together: capture pauses, every device
is ungrabbed and the virtual gamepad is neutralised, but the capture worker,
the virtual gamepad and the scrcpy session stay alive. Use the desktop
normally (click **Launch scrcpy**, adjust sliders, open other windows), then
press **Left Ctrl + Right Alt + P** again or click **Resume capture** on the
Dashboard to grab the devices again. While paused the top bar says **Capture
paused** and the Dashboard shows **Grabbed: none**. `CTRL+ALT+P` is the same
chord pattern as the emergency combo but with **P**, so it does not stop
capture and works as a pause/resume toggle.

### 🚨 Emergency release

Hold **Left Ctrl + Right Alt + X** together while capture is running.
Capture stops, every device is ungrabbed, the gamepad is neutralised and the
app shows a banner. **Left Alt does not work — Right Alt is required.**

`Stop capture`, closing the window, or killing the process also release
everything (the kernel drops the grabs and the uinput device when the process
exits). A held key can't outlive the process.

### 🗂️ Profiles

Profiles are TOML files in `$XDG_CONFIG_HOME/wuwa-bridge/profiles/`
(`~/.config/wuwa-bridge/profiles/` by default); `Wuthering Waves.toml` is
created on first launch. The **Controls** page has a profile selector,
**Save** (with an “unsaved changes” pill), **New/Create** and **Delete** with
confirmation. Changes apply live to a running capture. Corrupt files are
reported with their path. `wuwa-probe profile print` prints the built-in
default TOML.

### 🖥️ GUI pages

- **📊 Dashboard** — quick start, pipeline status (uinput, readable devices,
  SDL3 sees the gamepad, scrcpy/adb probe, Android device), capture controls
  (tick rate 50–500 Hz, measured Hz, grabbed devices), scrcpy launch and the
  exact flag preview.
- **🎮 Controls** — clickable Xbox-style diagram + table of all 17 outputs
  with **Bind / Reset**. Binding listens to the next new key press, mouse
  button or wheel step.
- **🖱️ Mouse** — right-stick (mouse camera) tuning with live stick visual.
- **🏃 Movement** — per-direction key bindings and left-stick tuning.
- **🧪 Controller Tester** — independent of capture/scrcpy: lists SDL3
  joysticks, opens one as a gamepad, shows type, GUID, mapping and live
  axes/buttons (the same path scrcpy uses to find gamepads).
- **📜 Logs & Diagnostics** — copyable diagnostics (environment, uinput
  status, devices, SDL list, tool probe) and a bounded coloured log ring.

### 🔧 Diagnostics CLI (`wuwa-probe`)

```sh
wuwa-probe devices          # input devices, keyboard/mouse/touchpad flags, readability
wuwa-probe gamepad-selftest # create the virtual gamepad + verify identity/capabilities
wuwa-probe sdl list         # what SDL3 sees
wuwa-probe sdl selftest     # round-trip every axis/button through SDL (--with-mapping)
wuwa-probe sdl watch        # live gamepad state in a terminal
wuwa-probe mapping print    # GUID, mapping string, SDL_GAMECONTROLLERCONFIG value
wuwa-probe mapping validate # offline check SDL3 accepts the mapping
wuwa-probe scrcpy probe     # scrcpy/adb/phone and the flags that would be used
wuwa-probe profile print    # built-in default profile as TOML
```

---

## ✅ Verification status (what is real)

Honest status of this build — full details in [`docs/TESTING.md`](docs/TESTING.md)
and [`docs/FEASIBILITY.md`](docs/FEASIBILITY.md):

| Area | Status |
|---|---|
| 50 unit tests (`cargo test`), clippy, fmt, Nix package | ✅ pass |
| Virtual gamepad (uinput) + sysfs identity + SDL3 detection | ✅ verified on hardware |
| scrcpy UHID forwarding to a real phone | ✅ verified (scrcpy 5.0.1; Android lists `Microsoft X-Box 360 Pad`, all 17 outputs arrive) |
| Wuthering Waves in Controller mode (jump, run, camera, buttons, triggers, D-pad) | ✅ verified on a real phone, via the virtual pad and via the full `CaptureSession` engine with synthetic uinput devices |
| Capture engine (grab, translation, pause/resume, emergency release, hot-unplug) | ✅ real engine verified with synthetic uinput devices; pause `CTRL+ALT+P` releases grabs, the chord again or Resume capture re-grabs, pad stays neutral while paused |
| Touchpad support (absolute `ABS_X/Y` → relative mouse motion, `BTN_TOUCH`, tool-key filtering) | ✅ unit-tested + real `CaptureSession` run against a synthetic uinput touchpad (peak right stick 0.5, decay after lift, no re-contact jump); physical touchpad confirmed by the user on 2026-12-24 |
| Physical keyboard/mouse/touchpad capture on the reference machine | ✅ confirmed by the user on 2026-12-24 (keyboard, touchpad, pause/resume with `CTRL+ALT+P`, emergency `CTRL+ALT+X`, Launch scrcpy from the GUI) — manual steps kept in `docs/TESTING.md` |
| GUI interaction | ✅ used end-to-end by the user on 2026-12-24 (Dashboard controls, pause/resume, Launch scrcpy); layout screenshot still not captured on the reference desktop |

---

## 🔒 Security & risk notes

WuWa Bridge is designed to be **unprivileged and local**, but some risks are
inherent to how Linux input and ADB work. Read these before granting
permissions:

- 🚫 **Never run it as root / with `sudo`.** It needs no root, no daemon, no
  setuid helper. Run it as your normal desktop user.
- ⌨️ **Input permissions are broad by nature.** A `uaccess` rule on
  `SUBSYSTEM=="input", KERNEL=="event*"` lets *every process running as the
  active seat user* read all keyboard/mouse/touchpad input (that is what enables
  keylogging malware to work too). The `input` group is even broader — it
  applies across sessions. Only install on a user/machine you trust, and
  prefer the seat-scoped `uaccess` rule, or narrow it to your specific device
  names (see [`docs/NIXOS_SETUP.md`](docs/NIXOS_SETUP.md)).
- 🎮 **`/dev/uinput` write access = ability to create/inject arbitrary input
  devices.** Never use world-writable rules (`MODE="0666"`); keep it
  root-owned or grant only the seat user / `uinput` group.
- 🔐 **Capture grabs your keyboard, mouse or touchpad exclusively** while active:
  other applications receive no input during that time. Pause with
  `Left Ctrl + Right Alt + P` to release input while keeping capture and
  scrcpy running; press it again or click **Resume capture** to re-grab, or
  stop everything with `Left Ctrl + Right Alt + X`, **Stop capture**, or by
  killing the process (the kernel releases the grabs when the process exits).
  Always keep the emergency combo in mind before starting an unattended
  capture.
- 📲 **ADB / USB debugging is a trust boundary.** Authorizing a computer on
  the phone gives that machine (and any process of yours that can talk to the
  adb server) shell access to the phone. Keep USB debugging on only while
  needed, avoid wireless debugging, and revoke USB debugging authorizations
  when finished.
- 🧰 **scrcpy is a third-party binary found on `PATH`.** The app launches it
  with fixed arguments (no shell, no user-input command construction). Install
  scrcpy/adb from your distro or Nix; check `PATH` if untrusted directories
  come first. Each run pushes `scrcpy-server` to the phone via adb — normal
  scrcpy behaviour.
- 🙈 **Keyboard/mouse are not forwarded to Android.** The app runs scrcpy with
  `--keyboard=disabled --mouse=disabled`, so raw keystrokes never reach the
  phone; only the translated gamepad is sent. If you launch scrcpy manually
  without these flags, your raw input *will* be forwarded.
- 🕵️ **What the app does not do:** no network access, no telemetry, no game
  memory reading/modification, no macros or automation, no reading of other
  processes. It does not log keystrokes to disk; the log ring is in memory
  (copying diagnostics is explicit). The only files written are profile TOML
  files under `~/.config/wuwa-bridge`; profiles are parsed as data and
  clamped, not executed.
- ⚖️ **Game terms of service are your responsibility.** Bridging/remapping
  keyboard and mouse into a virtual controller may be treated as third-party
  input tooling by the game publisher or anti-cheat. This project does not
  bypass anti-cheat or automate gameplay; use it at your own risk.

---

## 🧱 Project layout

| Path | What |
|---|---|
| `src/app/` | GUI: app state and lifecycle (`mod.rs`), six pages (`pages.rs`), theme/widgets (`widgets.rs`) |
| `src/capture.rs` | evdev capture session, worker loop, emergency release, listen mode |
| `src/translate.rs` | pure input-to-gamepad translation (no I/O) |
| `src/gamepad.rs` | `Target`, `GamepadState`, uinput virtual gamepad, SDL mapping |
| `src/devices.rs` | sysfs device discovery, classification, emergency key constants |
| `src/config.rs` | profile model, TOML load/save, clamping, key names |
| `src/scrcpy.rs` | scrcpy/adb discovery and probing, argument construction, managed child |
| `src/sdl.rs` | minimal SDL3 FFI for the gamepad view |
| `src/logbuf.rs` | bounded shared log ring |
| `src/bin/wuwa-probe.rs` | diagnostics CLI |
| `config/default-profile.toml` | built-in defaults |
| `docs/` | `ARCHITECTURE.md`, `NIXOS_SETUP.md`, `TROUBLESHOOTING.md`, `TESTING.md`, `FEASIBILITY.md` |
| `flake.nix` | dev shell and Nix package |

Thread model, capture lifecycle and translation formulas:
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

---

## 📚 Documentation

- [`docs/NIXOS_SETUP.md`](docs/NIXOS_SETUP.md) — uinput, input permissions, adb, build/run, uninstall
- [`docs/TROUBLESHOOTING.md`](docs/TROUBLESHOOTING.md) — fixes for common failures
- [`docs/TESTING.md`](docs/TESTING.md) — automated tests, hardware results, manual checklists, verified/unverified status
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — how the code is organised
- [`docs/FEASIBILITY.md`](docs/FEASIBILITY.md) — the technical feasibility study behind the design

## 📜 License

MIT.
