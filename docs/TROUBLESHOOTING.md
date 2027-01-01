# Troubleshooting

## Windows

- **"ViGEmBus driver not installed"**: Install ViGEmBus 1.22.0 (see [`docs/WINDOWS_SETUP.md`](WINDOWS_SETUP.md)) and restart WuWa Bridge.
- **Keys or mouse stop working in an admin window**: Non-elevated low-level hooks cannot block or capture input sent to elevated windows (UIPI).
- **Hook feels sluggish or stops blocking after a stall**: Windows removes slow LL hooks after `LowLevelHooksTimeout`. Restart capture; hook callbacks must never block.
- **Guide button not arriving**: Some XInput/SDL3 configurations reserve or ignore the Guide button; rebind Guide if needed.
- **`scrcpy` or `adb` not found**: Add the scrcpy folder to your `PATH`; WuWa Bridge automatically detects the bundled `adb.exe` next to `scrcpy.exe`.
- **`SDL3.dll` not found**: Keep `SDL3.dll` in the same directory as `wuwa-bridge.exe` and `wuwa-probe.exe`.

Start with the Dashboard's pipeline status card and the **Logs & Diagnostics**
page: **Copy diagnostics** puts the environment, uinput status, device list,
SDL3 list and tool probe into the clipboard. `wuwa-probe` prints the same
information from a terminal.

```sh
./target/debug/wuwa-probe devices          # input devices and readability
./target/debug/wuwa-probe gamepad-selftest # uinput creation + capabilities
./target/debug/wuwa-probe sdl list         # what SDL3 sees
./target/debug/wuwa-probe scrcpy probe     # scrcpy/adb/phone
```

## Input capture

### "not readable" / Start capture fails with "Permission denied" (EACCES)

Cause: `/dev/input/event*` is `root:input 0660` and your user has neither the
`input` group nor a `uaccess` ACL. This is the default on an unconfigured
NixOS setup and affects any evdev reader, not just this app.

Fix (see `docs/NIXOS_SETUP.md` §2 for the full explanation):

- add a udev rule for the active seat user in a file numbered **before**
  systemd's `73-seat-late.rules`. On NixOS:

  ```nix
  services.udev.packages = [
    (pkgs.writeTextDir "lib/udev/rules.d/70-wuwa-bridge.rules" ''
      SUBSYSTEM=="input", KERNEL=="event*", TAG+="uaccess"
    '')
  ];
  ```

  `services.udev.extraRules` becomes `99-local.rules`, which runs after the
  `uaccess` builtin, so a `TAG+="uaccess"` added there is too late to produce
  an ACL. On a non-NixOS system put the same line directly in
  `/etc/udev/rules.d/70-wuwa-bridge.rules`.
- or add your user to the `input` group (`users.users.<name>.extraGroups =
  [ "input" ];`) and log out/in.

Then reload udev (`sudo udevadm control --reload && sudo udevadm trigger
--subsystem-match=input --action=change`) or reboot and check `wuwa-probe
devices`: the `read` column must say `yes` for your keyboard, mouse and
touchpad.

### The Input devices list is empty or missing my keyboard/mouse/touchpad

The list only shows non-virtual devices that udev classifies as a keyboard, a
mouse or a touchpad (`ID_INPUT_KEYBOARD` / `ID_INPUT_MOUSE` /
`ID_INPUT_TOUCHPAD`, with a fallback heuristic in `devices.rs`). Run
`wuwa-probe devices` and look at the `kbd`, `mouse` and `touch` columns.

- If no keyboard row is marked `kbd=yes`, udev did not tag it
  (`udevadm info /dev/input/eventN | grep ID_INPUT`). This is unusual for
  normal hardware.
- A laptop touchpad is the event node with `touch=yes` (for example `event10
  SYNA30BD:00 06CB:CE08` on the reference machine). It is a capture candidate
  too: dragging one finger becomes relative mouse motion for the right stick,
  and a physical click is a mouse button. Desktop gestures (tap-to-click,
  two-finger scroll, palm rejection) are libinput features and are not raw
  events, so they are not forwarded. Some touchpads expose extra HID mouse
  nodes (`event8`/`event9` on the reference machine); tick the touchpad node
  rather than those.
- The virtual gamepad itself is intentionally never offered (nothing is ever
  captured from it).

### Capture starts but the desktop's keyboard/mouse/touchpad stops working

That is expected: while capture runs the selected devices are grabbed
exclusively (`EVIOCGRAB`), so the desktop, other windows and the app's own
buttons no longer receive them. If you need the pointer to click **Launch
scrcpy** or adjust sliders, or simply want to use the desktop while keeping
scrcpy connected:

- Hold **Left Ctrl + Right Alt + P** together. Capture pauses: all devices
  are ungrabbed, the gamepad is neutral, and the scrcpy session and virtual
  gamepad stay alive. The top bar pill says **Capture paused** and the
  Dashboard shows **Grabbed: none**.
- Use the desktop normally, then press **Left Ctrl + Right Alt + P** again
  (or click **Resume capture** on the Dashboard) to grab the devices again.
  The **Resume capture** button appears next to **Stop capture** while
  capture is paused.
- To stop capture instead, press **Left Ctrl + Right Alt + X** (emergency
  release) or kill the process; both release the grabs.

`CTRL+ALT+P` requires Left Ctrl + Right Alt + P from a captured device.
It toggles: press it once to pause, press it again to resume (resume is also
available from the Dashboard button). While paused, events are still read (not
grabbed) so the chord and click-to-bind work, but they are not translated and
the virtual gamepad stays neutral.

### Capture starts but keys/mouse do nothing

- Check that capture is running (top bar pill, bottom status bar shows the
  measured Hz) and that your keyboard and mouse/touchpad are ticked.
- Open **Movement** / **Mouse**: the live stick visuals read the engine's
  output. If they move, the engine works and the problem is downstream
  (scrcpy/phone); if they do not, check the Logs page.
- Touchpad: tick the event node shown with `touch=yes` in `wuwa-probe devices`
  (not the extra `mouse` HID nodes some touchpads expose), then drag one
  finger across the pad while watching the Mouse page. A tap or two-finger
  scroll does nothing; only movement while a finger is down and physical
  clicks are read.
- Mouse camera movement only happens while the mouse moves; it returns to
  neutral when the mouse rests (that is the right-stick decay, not a bug).
  Sensitivity 0 or a huge deadzone makes motion tiny - use the Mouse sliders
  and the live right-stick visual to tune.

### Capture stops by itself

Look at the Logs page and the error banner:

- "capture device … disconnected" - a selected device was unplugged. The app
  drops that device, clears its state (no stuck keys) and stops if no devices
  remain. Replug and start again.
- "virtual gamepad write failed" - `/dev/uinput` stopped being writable.
- "Input released with CTRL+ALT+X" - the emergency combo fired (see below).

### The emergency combo does not release input

`CTRL+ALT+X` means **Left Ctrl + Right Alt + X**, all held at the same
time. Left Alt does not work. The keys must come from the selected devices
(during capture they are grabbed by the app). Press them together for a moment.
After it fires, the app shows a banner and the capture stops. If you only want
to use the desktop for a moment, press **Left Ctrl + Right Alt + P** to pause
instead (see above); press it again to resume and keep capture and scrcpy
running. You can always
also press **Stop capture** (if the mouse still works) or close the window /
kill the process: the kernel releases the grab and destroys the virtual
gamepad when the process exits.

### Keys seem "stuck" after stopping or crashing

Stopping capture deliberately neutralises the gamepad before ungrabbing. If
the process is killed the kernel closes the device fds, which ungrabs all
devices and destroys the uinput gamepad; a held key cannot survive that. If
something still looks stuck on the phone, stop scrcpy and start it again (this
drops the UHID device on Android) - and report what happened with the
diagnostics text.

### Wayland / desktop shortcuts

While capture runs the selected keyboard is exclusively grabbed, so the
desktop does not see keys pressed on it (that is the point: typing W does not
type into other windows, and compositor shortcuts do not fire for keys on that
keyboard). Keys on keyboards you did not select are unaffected. The pause
(`CTRL+ALT+P`) and emergency (`CTRL+ALT+X`) combos are read from the
captured device itself, so they work while grabbed. They use letters rather
than F-keys because Ctrl+Alt+Fn is a kernel VT switch that still fires while
the device is grabbed (it would jump to a TTY). Pausing releases the grabs
and lets the compositor and other windows see your input again.

## Virtual gamepad

### Dashboard says "uinput: not writable" / gamepad selftest fails to create uinput

`/dev/uinput` is missing or not writable. See `docs/NIXOS_SETUP.md` §1:
`hardware.uinput.enable = true;` plus either the `uinput` group or a uaccess
rule. Verify with `wuwa-probe gamepad-selftest`.

### SDL3 does not list the virtual gamepad

The virtual gamepad is created when capture starts and is destroyed when
capture stops. So: start capture, then open **Controller Tester** and press
**Refresh** (or run `wuwa-probe sdl list`). If it is still missing:

- `wuwa-probe gamepad-selftest` must pass; if uinput fails, fix that first.
- Remove stale `SDL_GAMECONTROLLERCONFIG` entries from your environment; the
  app sets its own for scrcpy only.
- The device is designed to be detected by SDL3 as a `standard` gamepad via
  SDL's Linux auto-mapping (verified on SDL 3.4.20: `wuwa-probe sdl selftest`
  passes both with and without the explicit mapping).

### The Controller Tester shows the pad but axes/buttons are wrong

The tester reads SDL3 directly. Compare with `wuwa-probe sdl selftest`, which
verifies every axis and button round-trips through the kernel. If the device
is not a standard gamepad (type shown in the tester), the mapping is missing
for that SDL version - use the explicit mapping probe
(`wuwa-probe sdl selftest --with-mapping`).

## scrcpy and the phone

### scrcpy is "not found" or "too old"

- The app searches `PATH`. Run `wuwa-probe scrcpy probe` in the same
  environment. From the repository, `nix develop` provides scrcpy 5.0.1 and
  adb; system-wide use `environment.systemPackages = [ pkgs.scrcpy
  pkgs.android-tools ];`.
- `--gamepad=uhid` requires a scrcpy built with SDL gamepad support and a
  version that knows the flag. The probe prints the version and whether the
  flag was found in `scrcpy --help`; if it is missing, update scrcpy. The app
  only passes flags the installed scrcpy advertises.

### `adb devices` shows nothing / `unauthorized` / `offline`

- Enable developer options and USB debugging on the phone; accept the RSA
  fingerprint prompt on the phone screen.
- Try another cable/port (data cable, not charge-only) and set the USB mode
  if asked.
- `unauthorized`: revoke USB debugging authorisations on the phone and replug.
- If `adb devices` lists nothing at all, it may be a USB permission issue
  (see `docs/NIXOS_SETUP.md` §3). Note scrcpy does not require `adb` for
  mirroring; the dashboard just uses adb for the device list.

### scrcpy starts, but no controller appears on Android

- Launch scrcpy **after** starting capture. Capture creates the virtual
  gamepad; scrcpy enumerates gamepads when it starts (the Dashboard quick
  start follows this order). If you started scrcpy first, stop it, start
  capture, then launch scrcpy again.
- The launch flags must include `--gamepad=uhid` - shown in the scrcpy card
  ("Flags: ..."). The app adds it automatically.
- Check the scrcpy lines in the Logs page for SDL/gamepad messages. Also run
  `wuwa-probe sdl selftest` to confirm SDL3 sees the pad in the same session.
- On Android, some phones hide input devices from apps; check
  `adb shell getevent -pl` (while scrcpy is running) for a device named
  `WuWa Bridge Virtual Gamepad` or an "uhid" device. If Android shows it but
  Wuthering Waves ignores it, make sure the game's control mode is set to
  Controller in its settings and that the game is not in a touch-only screen.
- If scrcpy itself prints a gamepad/SDL error, try the dev-shell scrcpy
  (5.0.1, SDL3) instead of an older SDL2-compat build, or vice versa.

### The phone's touch screen acts weirdly / keyboard shortcuts trigger on the phone

Make sure scrcpy is launched by the app (it passes `--keyboard=disabled
--mouse=disabled` when the installed scrcpy supports them so only the gamepad
is forwarded). If you launched scrcpy manually with keyboard or mouse modes
enabled, stop it and use the app's Launch button. The flags preview on the
scrcpy card shows exactly what will be run.

### Wuthering Waves behaves like touch input, not controller

- Start capture first, then scrcpy, then enter the game and switch its
  Settings -> Controls to Controller (the Dashboard quick start step 4).
- Restart the game after the controller appears, or reconnect it in the
  game's controller settings.
- Confirm the phone itself recognizes the controller: Android usually reports
  a connected input device; `adb shell getevent -pl` shows it.

## App / window

### The window does not open

- A Wayland session is required (the build has no X11 backend). Check
  `echo $WAYLAND_DISPLAY`; running under pure X11 or a TTY will fail to create
  a window.
- From the repository run `nix develop --command cargo run --bin wuwa-bridge`;
  the Nix package (`./result/bin/wuwa-bridge`) wraps `LD_LIBRARY_PATH` for
  SDL3/GL/Wayland. Missing libraries usually mean running a raw binary without
  the wrapper.
- The app logs startup errors to the terminal it was started from.

### Profiles

Profiles are TOML files in `~/.config/wuwa-bridge/profiles/` (respects
`XDG_CONFIG_HOME`). A corrupt profile is reported with its path; fix the TOML
or delete the file. Values outside the allowed ranges are clamped on load, and
saving writes a sanitised copy. The built-in defaults are printed by
`wuwa-probe profile print` and mirrored in `config/default-profile.toml`.

### Everything else

Use **Logs & Diagnostics -> Copy diagnostics** and attach it to a bug report.
Log lines are prefixed with seconds since app start and are kept in a bounded
ring (800 lines in the GUI); nothing sensitive (no keystrokes are logged) is
collected.
