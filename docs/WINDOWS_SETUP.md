# Windows Setup (Windows 10 / 11, x86_64)

WuWa Bridge runs natively on Windows 10 (1903+) and Windows 11 using:
- **Low-level hooks** (`WH_KEYBOARD_LL`, `WH_MOUSE_LL`) to capture and block keyboard/mouse buttons and wheel.
- **Raw Input** (`WM_INPUT`, `RIDEV_INPUTSINK`) for unaccelerated mouse motion.
- **ViGEmBus** (virtual Xbox 360 controller) so SDL3 and `scrcpy --gamepad=uhid` see a standard XInput gamepad.

## 1. Install ViGEmBus 1.22.0 (one-time, admin)

Download and install the signed **ViGEmBus 1.22.0** installer from the official ViGEmBus GitHub releases (or `winget install ViGEm.ViGEmBus`).

> **Note:** The ViGEmBus project was officially retired in November 2023, but the final signed 1.22.0 release continues to work reliably on Windows 10 and 11. If you previously installed older Nefarius drivers, you can use Nefarius's **Legacinator** tool to remove legacy updaters.

No administrator rights are needed at runtime once ViGEmBus is installed.

## 2. Install scrcpy for Windows

Download **scrcpy** (3.3.4+ or 5.0.1+) from GitHub Releases (or `winget install Genymobile.scrcpy`), unzip it, and ensure it is on your `PATH`. WuWa Bridge automatically finds the `adb.exe` bundled alongside `scrcpy.exe`.

## 3. Connect your Android phone

Enable **USB debugging** on your phone, connect via USB, and accept the RSA debugging prompt so `adb devices` lists it as `device`.

## 4. Verify with `wuwa-probe`

Unzip WuWa Bridge (keeping `SDL3.dll` next to the `.exe` files) and run:

```powershell
.\wuwa-probe.exe devices
.\wuwa-probe.exe gamepad-selftest
.\wuwa-probe.exe sdl selftest
.\wuwa-probe.exe scrcpy probe
```

## 5. First-run flow

1. Open `wuwa-bridge.exe`.
2. Under **Input devices**, tick **All keyboards** and/or **All mice and touchpads** and press **Start capture**.
3. Hold **Left Ctrl + Right Alt + P** to pause and release input back to the desktop, then click **Launch scrcpy**.
4. Resume capture with **Left Ctrl + Right Alt + P** (or **Resume capture**).
5. In Wuthering Waves, switch **Settings → Controls** to **Controller**.

## Windows-specific notes

- **Class-wide capture:** Low-level hooks cannot distinguish individual physical devices, so capture blocks *all* keyboards or *all* mice/touchpads of the selected class.
- **Emergency release:** Hold **Left Ctrl + Right Alt + X** to stop capture and unblock input immediately. `Ctrl+Alt+Del` always works as a last-resort OS escape.
- **Elevated windows (UIPI):** Input directed to administrator windows cannot be captured or blocked by a non-elevated process.
- **SmartScreen:** Unsigned executables may trigger a Windows SmartScreen warning on first launch.
- **Profiles:** Stored as TOML files in `%APPDATA%\wuwa-bridge\profiles\`.
- **Other controllers:** If a physical Xbox controller is connected, `scrcpy` forwards it too.

## Security notes

- Global input hooks can observe all non-elevated keyboard and mouse input while active.
- WuWa Bridge requires no admin rights at runtime, makes no network connections, collects no telemetry, does not access game memory, and has no macros.
- ADB / USB debugging grants shell access to your phone to any authorized computer; revoke authorization when finished.

## Uninstall

Delete the WuWa Bridge folder and `%APPDATA%\wuwa-bridge`. Optionally uninstall **ViGEm Bus Driver** from Windows Settings → Apps.
