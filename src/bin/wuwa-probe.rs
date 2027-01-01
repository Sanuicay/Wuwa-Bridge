//! Command line diagnostics for WuWa Bridge.
//!
//! These commands are the Milestone 2/3 validation harness: they exercise the
//! virtual gamepad, SDL3 detection and scrcpy discovery without the GUI.

use std::collections::HashMap;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use wuwa_bridge::devices::bitmap_has;
use wuwa_bridge::devices::list_input_devices;
use wuwa_bridge::gamepad::{self, GamepadState, Target, VirtualGamepad};
use wuwa_bridge::scrcpy;
use wuwa_bridge::sdl;

const EXIT_OK: u8 = 0;
const EXIT_FAIL: u8 = 1;
const EXIT_USAGE: u8 = 2;
#[cfg(target_os = "linux")]
const EXIT_BLOCKED: u8 = 3;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let code = match refs.as_slice() {
        ["gamepad-selftest", rest @ ..] => cmd_gamepad_selftest(rest),
        ["devices"] => cmd_devices(),
        ["sdl", "list"] => cmd_sdl_list(),
        ["sdl", "selftest", rest @ ..] => cmd_sdl_selftest(rest),
        ["sdl", "watch", rest @ ..] => cmd_sdl_watch(rest),
        ["mapping", "print"] => cmd_mapping_print(),
        ["mapping", "validate"] => cmd_mapping_validate(),
        ["scrcpy", "probe"] => cmd_scrcpy_probe(),
        ["profile", "print"] => cmd_profile_print(),
        [] | ["help"] | ["--help"] | ["-h"] => {
            usage();
            EXIT_OK
        }
        _ => {
            usage();
            EXIT_USAGE
        }
    };
    ExitCode::from(code)
}

fn usage() {
    println!(
        "\
wuwa-probe - WuWa Bridge diagnostics

USAGE:
  wuwa-probe gamepad-selftest [--hold-ms N] [--pattern]
      Create the uinput virtual gamepad, wait for its event node, verify sysfs
      identity and capabilities and udev classification, optionally emit a test
      pattern, then release everything.

  wuwa-probe devices
      List /dev/input/event* devices discovered through sysfs (no read access
      required) with name, vendor/product, type flags and readability.

  wuwa-probe sdl list
      List joysticks SDL3 currently sees.

  wuwa-probe sdl selftest [--hold-ms N] [--with-mapping] [--no-mapping]
      Create the virtual gamepad, wait for SDL3 to see it, open it as a gamepad,
      verify every axis/button mapping and check values round-trip through the
      kernel. --with-mapping registers the explicit mapping string first
      (default: rely on SDL's automatic Linux gamepad mapping).

  wuwa-probe sdl watch [--seconds N]
      Live-print SDL gamepad state changes (controller tester in the terminal).

  wuwa-probe mapping print
      Print the SDL GUID, mapping string and SDL_GAMECONTROLLERCONFIG value.

  wuwa-probe mapping validate
      Offline check that SDL3 accepts the mapping string for the virtual GUID.

  wuwa-probe scrcpy probe
      Report the scrcpy and adb found in PATH, supported flags, attached adb
      devices and the arguments the app would launch scrcpy with.

  wuwa-probe profile print
      Print the built-in default control profile as TOML.

EXIT CODES: 0 ok, 1 check failed, 2 usage error, 3 blocked (permission)"
    );
}

fn parse_flag_value(args: &[&str], flag: &str) -> Option<u64> {
    args.iter()
        .position(|a| *a == flag)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
}

fn has_flag(args: &[&str], flag: &str) -> bool {
    args.contains(&flag)
}

#[cfg(target_os = "linux")]
fn permission_hint() {
    println!(
        "\
HINT: physical /dev/input/event* nodes are root:input 0660 on this system and
      have no ACL for your user, so opening input devices fails with EACCES. See
      docs/NIXOS_SETUP.md ('Input device permissions') for the udev rule /
      input group setup, or run this probe as root for a one-off check."
    );
}

#[cfg(target_os = "linux")]
/// udev applies the uaccess ACL to a freshly created uinput node asynchronously,
/// so readability has to be polled instead of sampled once.
fn wait_until_readable(path: &std::path::Path, timeout: Duration) -> bool {
    let start = Instant::now();
    loop {
        if std::fs::File::open(path).is_ok() {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        sleep(Duration::from_millis(25));
    }
}

#[cfg(target_os = "linux")]
fn wait_for_event_node(gamepad: &VirtualGamepad, timeout: Duration) -> Option<std::path::PathBuf> {
    let start = Instant::now();
    loop {
        if let Some(path) = gamepad.event_path() {
            return Some(path);
        }
        if start.elapsed() >= timeout {
            return None;
        }
        sleep(Duration::from_millis(10));
    }
}

#[cfg(windows)]
fn wait_for_new_xinput_joystick(
    before_ids: &[i32],
    vendor: u16,
    product: u16,
    timeout: Duration,
) -> Option<sdl::JoystickInfo> {
    let start = Instant::now();
    loop {
        sdl::update();
        if let Some(found) = sdl::list_joysticks()
            .into_iter()
            .find(|j| !before_ids.contains(&j.id) && j.vendor == vendor && j.product == product)
        {
            return Some(found);
        }
        if start.elapsed() >= timeout {
            return None;
        }
        sleep(Duration::from_millis(50));
    }
}

#[cfg(windows)]
fn cmd_gamepad_selftest(args: &[&str]) -> u8 {
    let hold_ms = parse_flag_value(args, "--hold-ms").unwrap_or(1200);
    let pattern = has_flag(args, "--pattern");

    println!("== virtual gamepad self-test (ViGEmBus) ==");
    if let Err(err) = sdl::init() {
        println!("FAIL: {err}");
        return EXIT_FAIL;
    }
    sdl::update();
    let before_ids: Vec<i32> = sdl::list_joysticks().into_iter().map(|j| j.id).collect();

    let mut device = match VirtualGamepad::create() {
        Ok(device) => device,
        Err(err) => {
            println!("FAIL: {err}");
            return EXIT_FAIL;
        }
    };
    let identity = device.identity();
    println!(
        "identity    : {} (0x{:04x}:0x{:04x})",
        identity.label, identity.vendor, identity.product
    );

    let Some(info) = wait_for_new_xinput_joystick(
        &before_ids,
        identity.vendor,
        identity.product,
        Duration::from_secs(5),
    ) else {
        println!("FAIL: SDL3 did not see the new ViGEm Xbox 360 controller within 5 s");
        return EXIT_FAIL;
    };
    println!(
        "SDL sees    : id={} name={:?} guid={} is_gamepad={} type={}",
        info.id, info.name, info.guid, info.is_gamepad, info.gamepad_type
    );

    if pattern {
        let mut state = GamepadState::neutral();
        state.left = [0.5, -0.25];
        state.right = [-1.0, 1.0];
        state.left_trigger = 1.0;
        state.right_trigger = 0.5;
        state.set(Target::A, true);
        if let Err(err) = device.apply(&state) {
            println!("FAIL: emit failed: {err}");
            return EXIT_FAIL;
        }
        println!("emitted test pattern (holding for {hold_ms} ms)");
        sleep(Duration::from_millis(hold_ms));
        if let Err(err) = device.release_all() {
            println!("FAIL: release failed: {err}");
            return EXIT_FAIL;
        }
        println!("released all axes/buttons");
    } else {
        println!("holding neutral device for {hold_ms} ms");
        sleep(Duration::from_millis(hold_ms));
    }

    if info.is_gamepad {
        println!("RESULT: PASS");
        EXIT_OK
    } else {
        println!("RESULT: FAIL (SDL did not classify the device as a gamepad)");
        EXIT_FAIL
    }
}

#[cfg(target_os = "linux")]
fn cmd_gamepad_selftest(args: &[&str]) -> u8 {
    let hold_ms = parse_flag_value(args, "--hold-ms").unwrap_or(1200);
    let pattern = has_flag(args, "--pattern");

    println!("== virtual gamepad self-test ==");
    println!("device name : {}", gamepad::DEVICE_NAME);
    println!(
        "input id    : bus=0x{:04x} vendor=0x{:04x} product=0x{:04x} version=0x{:04x}",
        gamepad::BUS,
        gamepad::VENDOR_ID,
        gamepad::PRODUCT_ID,
        gamepad::VERSION
    );

    let mut device = match VirtualGamepad::create() {
        Ok(device) => device,
        Err(err) => {
            println!("FAIL: could not create uinput device: {err}");
            println!(
                "HINT: /dev/uinput must be writable. On NixOS: hardware.uinput.enable = true; \
                 the uinput udev rule tags the node with uaccess."
            );
            return EXIT_FAIL;
        }
    };

    let syspath = device.syspath().to_string_lossy().into_owned();
    println!("syspath     : {syspath}");

    let Some(event_path) = wait_for_event_node(&device, Duration::from_secs(3)) else {
        println!("FAIL: kernel did not create /dev/input/eventN for the virtual device");
        return EXIT_FAIL;
    };
    let event_node = event_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    println!("event node  : {}", event_path.display());

    let devices = list_input_devices();
    let Some(info) = devices.iter().find(|d| d.event_node == event_node) else {
        println!("FAIL: {event_node} is not listed by sysfs discovery");
        return EXIT_FAIL;
    };

    let failures = std::cell::Cell::new(0u32);
    let check = |label: &str, ok: bool, detail: &str| {
        println!("  [{}] {label}: {detail}", if ok { "ok" } else { "FAIL" });
        if !ok {
            failures.set(failures.get() + 1);
        }
    };

    check("name", info.name == gamepad::DEVICE_NAME, &info.name);
    check(
        "vendor",
        info.vendor == gamepad::VENDOR_ID,
        &format!("0x{:04x}", info.vendor),
    );
    check(
        "product",
        info.product == gamepad::PRODUCT_ID,
        &format!("0x{:04x}", info.product),
    );
    check(
        "version",
        info.version == gamepad::VERSION,
        &format!("0x{:04x}", info.version),
    );
    check(
        "bus",
        info.bus == gamepad::BUS,
        &format!("0x{:04x}", info.bus),
    );
    check(
        "udev ID_INPUT_JOYSTICK",
        info.is_gamepad,
        if info.is_gamepad { "set" } else { "missing" },
    );

    // Capabilities straight from sysfs.
    let caps_key = std::fs::read_to_string(format!(
        "/sys/class/input/{event_node}/device/capabilities/key"
    ))
    .unwrap_or_default();
    let caps_abs = std::fs::read_to_string(format!(
        "/sys/class/input/{event_node}/device/capabilities/abs"
    ))
    .unwrap_or_default();
    let required_keys: [(&str, u32); 13] = [
        ("BTN_SOUTH", 0x130),
        ("BTN_EAST", 0x131),
        ("BTN_NORTH", 0x133),
        ("BTN_WEST", 0x134),
        ("BTN_TL", 0x136),
        ("BTN_TR", 0x137),
        ("BTN_TL2", 0x138),
        ("BTN_TR2", 0x139),
        ("BTN_SELECT", 0x13a),
        ("BTN_START", 0x13b),
        ("BTN_MODE", 0x13c),
        ("BTN_THUMBL", 0x13d),
        ("BTN_THUMBR", 0x13e),
    ];
    let missing_keys: Vec<&str> = required_keys
        .iter()
        .filter(|(_, code)| !bitmap_has(&caps_key, *code))
        .map(|(name, _)| *name)
        .collect();
    check(
        "capabilities/key",
        missing_keys.is_empty(),
        if missing_keys.is_empty() {
            "all 13 buttons present"
        } else {
            "missing"
        },
    );
    if !missing_keys.is_empty() {
        println!("       missing keys: {missing_keys:?}");
    }
    let required_abs: [(&str, u32); 8] = [
        ("ABS_X", 0x00),
        ("ABS_Y", 0x01),
        ("ABS_Z", 0x02),
        ("ABS_RX", 0x03),
        ("ABS_RY", 0x04),
        ("ABS_RZ", 0x05),
        ("ABS_HAT0X", 0x10),
        ("ABS_HAT0Y", 0x11),
    ];
    let missing_abs: Vec<&str> = required_abs
        .iter()
        .filter(|(_, code)| !bitmap_has(&caps_abs, *code))
        .map(|(name, _)| *name)
        .collect();
    check(
        "capabilities/abs",
        missing_abs.is_empty(),
        if missing_abs.is_empty() {
            "all 8 axes present"
        } else {
            "missing axes"
        },
    );
    if !missing_abs.is_empty() {
        println!("       missing axes: {missing_abs:?}");
    }

    let readable = wait_until_readable(&event_path, Duration::from_secs(2));
    check(
        "readable by this user",
        readable,
        if readable {
            "yes"
        } else {
            "no (EACCES) - SDL and capture cannot open it"
        },
    );
    if !readable {
        permission_hint();
    }

    if pattern {
        let mut state = GamepadState::neutral();
        state.left = [0.5, -0.25];
        state.right = [-1.0, 1.0];
        state.left_trigger = 1.0;
        state.right_trigger = 0.5;
        for target in [
            Target::A,
            Target::B,
            Target::X,
            Target::Y,
            Target::LeftBumper,
            Target::RightBumper,
            Target::Back,
            Target::Start,
            Target::Guide,
            Target::LeftStick,
            Target::RightStick,
            Target::DPadUp,
            Target::DPadRight,
        ] {
            state.set(target, true);
        }
        match device.apply(&state) {
            Ok(()) => println!("emitted test pattern (holding for {hold_ms} ms)"),
            Err(err) => {
                println!("FAIL: emit failed: {err}");
                failures.set(failures.get() + 1);
            }
        }
        sleep(Duration::from_millis(hold_ms));
        match device.release_all() {
            Ok(()) => println!("released all axes/buttons"),
            Err(err) => {
                println!("FAIL: release failed: {err}");
                failures.set(failures.get() + 1);
            }
        }
    } else {
        println!("holding neutral device for {hold_ms} ms");
        sleep(Duration::from_millis(hold_ms));
    }

    if failures.get() == 0 {
        println!("RESULT: PASS");
        EXIT_OK
    } else {
        println!("RESULT: FAIL ({} check(s))", failures.get());
        EXIT_FAIL
    }
}

#[cfg(windows)]
fn cmd_devices() -> u8 {
    println!("Capture classes exposed to WuWa Bridge:");
    for d in list_input_devices() {
        println!(
            "  {:<10} {} ({})",
            d.event_node,
            d.name,
            d.dev_path.display()
        );
    }
    println!();
    println!("Raw Input devices reported by Windows:");
    let raw = wuwa_bridge::devices::list_raw_input_devices();
    if raw.is_empty() {
        println!("  (none)");
    } else {
        for d in raw {
            println!("  [{:<8}] {}", d.kind, d.name);
        }
    }
    EXIT_OK
}

#[cfg(target_os = "linux")]
fn cmd_devices() -> u8 {
    let devices = list_input_devices();
    if devices.is_empty() {
        println!("no /dev/input/event* devices found");
        return EXIT_OK;
    }
    println!(
        "{:<8} {:<28} {:<10} {:<5} {:<5} {:<5} {:<5} {:<6} {:<7} phys",
        "node", "name", "vendor:pid", "kbd", "mouse", "touch", "gamepd", "virt", "read"
    );
    for d in &devices {
        println!(
            "{:<8} {:<28} {:04x}:{:04x}  {:<5} {:<5} {:<5} {:<5} {:<6} {:<7} {}",
            d.event_node,
            truncate(&d.name, 28),
            d.vendor,
            d.product,
            yesno(d.is_keyboard),
            yesno(d.is_mouse),
            yesno(d.is_touchpad),
            yesno(d.is_gamepad),
            yesno(d.is_virtual),
            yesno(d.readable),
            d.phys
        );
    }
    println!();
    let candidates = wuwa_bridge::devices::capture_candidates(&devices);
    println!("capture candidates (non-virtual keyboards/mice/touchpads):");
    if candidates.is_empty() {
        println!("  (none)");
    }
    for d in candidates {
        let kind = if d.is_keyboard {
            "keyboard"
        } else if d.is_touchpad {
            "touchpad"
        } else {
            "mouse"
        };
        println!(
            "  {}  [{}]  readable={}",
            d.label(),
            kind,
            yesno(d.readable)
        );
    }
    EXIT_OK
}

#[cfg(target_os = "linux")]
fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

fn yesno(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "-"
    }
}

fn cmd_sdl_list() -> u8 {
    if let Err(err) = sdl::init() {
        println!("FAIL: {err}");
        return EXIT_FAIL;
    }
    sdl::update();
    let joysticks = sdl::list_joysticks();
    if joysticks.is_empty() {
        println!("SDL3 sees no joysticks.");
        #[cfg(target_os = "linux")]
        {
            let hidden: Vec<String> = list_input_devices()
                .into_iter()
                .filter(|d| d.is_gamepad)
                .map(|d| {
                    format!(
                        "{} ({}) readable={}",
                        d.event_node,
                        d.name,
                        yesno(d.readable)
                    )
                })
                .collect();
            if !hidden.is_empty() {
                println!("evdev gamepads exist in sysfs but SDL sees none:");
                for h in hidden {
                    println!("  {h}");
                }
                permission_hint();
            }
        }
        return EXIT_OK;
    }
    for j in &joysticks {
        println!(
            "id={} name={:?} guid={} vendor=0x{:04x} product=0x{:04x} gamepad={} type={}",
            j.id, j.name, j.guid, j.vendor, j.product, j.is_gamepad, j.gamepad_type
        );
        if let Some(mapping) = &j.mapping {
            println!("    mapping: {mapping}");
        }
    }
    EXIT_OK
}

#[cfg(target_os = "linux")]
fn find_our_joystick(timeout: Duration) -> Option<sdl::JoystickInfo> {
    let start = Instant::now();
    loop {
        sdl::update();
        if let Some(info) = sdl::list_joysticks()
            .into_iter()
            .find(|j| j.name == gamepad::DEVICE_NAME)
        {
            return Some(info);
        }
        if start.elapsed() >= timeout {
            return None;
        }
        sleep(Duration::from_millis(50));
    }
}

fn close_enough(actual: i32, expected: i32, tolerance: i32) -> bool {
    (actual - expected).abs() <= tolerance
}

#[cfg(windows)]
fn cmd_sdl_selftest(args: &[&str]) -> u8 {
    let hold_ms = parse_flag_value(args, "--hold-ms").unwrap_or(1200);
    println!("== SDL3 detection self-test (Windows / ViGEmBus) ==");
    if let Err(err) = sdl::init() {
        println!("FAIL: {err}");
        return EXIT_FAIL;
    }
    sdl::update();
    let before_ids: Vec<i32> = sdl::list_joysticks().into_iter().map(|j| j.id).collect();
    let mut device = match VirtualGamepad::create() {
        Ok(device) => device,
        Err(err) => {
            println!("FAIL: could not create virtual gamepad: {err}");
            return EXIT_FAIL;
        }
    };
    let identity = device.identity();
    let Some(info) = wait_for_new_xinput_joystick(
        &before_ids,
        identity.vendor,
        identity.product,
        Duration::from_secs(5),
    ) else {
        println!("FAIL: SDL3 did not see the virtual gamepad within 5 s");
        return EXIT_FAIL;
    };
    println!(
        "SDL sees: id={} name={:?} guid={} is_gamepad={} type={}",
        info.id, info.name, info.guid, info.is_gamepad, info.gamepad_type
    );
    let pad = match sdl::Gamepad::open(info.id) {
        Ok(pad) => pad,
        Err(err) => {
            println!("FAIL: {err}");
            return EXIT_FAIL;
        }
    };
    run_sdl_roundtrip(&mut device, &pad, hold_ms)
}

#[cfg(target_os = "linux")]
fn cmd_sdl_selftest(args: &[&str]) -> u8 {
    let hold_ms = parse_flag_value(args, "--hold-ms").unwrap_or(1200);
    let with_mapping = has_flag(args, "--with-mapping") && !has_flag(args, "--no-mapping");

    println!("== SDL3 detection self-test ==");
    if let Err(err) = sdl::init() {
        println!("FAIL: {err}");
        return EXIT_FAIL;
    }
    if with_mapping {
        match sdl::add_mapping(&gamepad::sdl_mapping_string()) {
            Ok(()) => println!("registered explicit mapping via SDL_AddGamepadMapping"),
            Err(err) => {
                println!("FAIL: {err}");
                return EXIT_FAIL;
            }
        }
    } else {
        println!("using SDL's automatic Linux gamepad mapping (no explicit mapping)");
    }

    let mut device = match VirtualGamepad::create() {
        Ok(device) => device,
        Err(err) => {
            println!("FAIL: could not create uinput device: {err}");
            return EXIT_FAIL;
        }
    };
    let Some(event_path) = wait_for_event_node(&device, Duration::from_secs(3)) else {
        println!("FAIL: kernel did not create /dev/input/eventN");
        return EXIT_FAIL;
    };
    println!("virtual gamepad: {}", event_path.display());

    let Some(info) = find_our_joystick(Duration::from_secs(3)) else {
        println!("FAIL: SDL3 did not see the virtual gamepad within 3 s");
        let readable = list_input_devices()
            .iter()
            .find(|d| {
                d.event_node
                    == event_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
            })
            .map(|d| d.readable)
            .unwrap_or(false);
        println!("  device node readable by this user: {}", yesno(readable));
        println!("  SDL error: {}", sdl::last_error());
        if !readable {
            permission_hint();
        }
        return EXIT_BLOCKED;
    };

    println!(
        "SDL sees: id={} name={:?} guid={} vendor=0x{:04x} product=0x{:04x} is_gamepad={} type={}",
        info.id,
        info.name,
        info.guid,
        info.vendor,
        info.product,
        info.is_gamepad,
        info.gamepad_type
    );
    if let Some(mapping) = &info.mapping {
        println!("SDL mapping: {mapping}");
    }
    if !info.is_gamepad {
        println!("FAIL: SDL does not classify the device as a gamepad");
        return EXIT_FAIL;
    }

    let pad = match sdl::Gamepad::open(info.id) {
        Ok(pad) => pad,
        Err(err) => {
            println!("FAIL: {err}");
            permission_hint();
            return EXIT_BLOCKED;
        }
    };
    println!(
        "opened gamepad: name={:?} type={}",
        pad.name(),
        pad.gamepad_type()
    );

    run_sdl_roundtrip(&mut device, &pad, hold_ms)
}

fn run_sdl_roundtrip(device: &mut VirtualGamepad, pad: &sdl::Gamepad, hold_ms: u64) -> u8 {
    let failures = std::cell::Cell::new(0u32);

    println!("-- capabilities --");
    for axis in 0..sdl::AXIS_COUNT {
        let has = pad.has_axis(axis);
        println!(
            "  axis {:>2} {:<4} has={}",
            axis,
            sdl::AXIS_NAMES[axis as usize],
            has
        );
        if !has {
            failures.set(failures.get() + 1);
        }
    }
    for button in 0..sdl::BUTTON_COUNT {
        let has = pad.has_button(button);
        println!(
            "  button {:>2} {:<8} has={}",
            button,
            sdl::BUTTON_NAMES[button as usize],
            has
        );
        if !has {
            failures.set(failures.get() + 1);
        }
    }

    println!("-- value round-trip --");
    let mut state = GamepadState::neutral();
    state.left = [0.5, -0.25];
    state.right = [-1.0, 1.0];
    state.left_trigger = 1.0;
    state.right_trigger = 0.5;
    for target in [
        Target::A,
        Target::B,
        Target::X,
        Target::Y,
        Target::LeftBumper,
        Target::RightBumper,
        Target::Back,
        Target::Start,
        Target::Guide,
        Target::LeftStick,
        Target::RightStick,
        Target::DPadUp,
        Target::DPadRight,
    ] {
        state.set(target, true);
    }
    if let Err(err) = device.apply(&state) {
        println!("FAIL: emit failed: {err}");
        return EXIT_FAIL;
    }
    sleep(Duration::from_millis(80));
    sdl::update();

    let check = |label: &str, ok: bool, detail: String| {
        println!("  [{}] {label}: {detail}", if ok { "ok" } else { "FAIL" });
        if !ok {
            failures.set(failures.get() + 1);
        }
    };

    let expect_axes: [(i32, i32); 6] = [
        (sdl::AXIS_LEFTX, gamepad::stick_to_raw(0.5)),
        (sdl::AXIS_LEFTY, gamepad::stick_to_raw(-0.25)),
        (sdl::AXIS_RIGHTX, gamepad::stick_to_raw(-1.0)),
        (sdl::AXIS_RIGHTY, gamepad::stick_to_raw(1.0)),
        (sdl::AXIS_LEFT_TRIGGER, gamepad::trigger_to_raw(1.0)),
        (sdl::AXIS_RIGHT_TRIGGER, gamepad::trigger_to_raw(0.5)),
    ];
    for (axis, expected) in expect_axes {
        let actual = pad.axis(axis) as i32;
        check(
            &format!("axis {:<3}", sdl::AXIS_NAMES[axis as usize]),
            close_enough(actual, expected, 64),
            format!("actual={actual} expected={expected}"),
        );
    }

    let expect_buttons: [(i32, bool); 15] = [
        (sdl::BUTTON_SOUTH, true),
        (sdl::BUTTON_EAST, true),
        (sdl::BUTTON_WEST, true),
        (sdl::BUTTON_NORTH, true),
        (sdl::BUTTON_BACK, true),
        (sdl::BUTTON_GUIDE, true),
        (sdl::BUTTON_START, true),
        (sdl::BUTTON_LEFT_STICK, true),
        (sdl::BUTTON_RIGHT_STICK, true),
        (sdl::BUTTON_LEFT_SHOULDER, true),
        (sdl::BUTTON_RIGHT_SHOULDER, true),
        (sdl::BUTTON_DPAD_UP, true),
        (sdl::BUTTON_DPAD_DOWN, false),
        (sdl::BUTTON_DPAD_LEFT, false),
        (sdl::BUTTON_DPAD_RIGHT, true),
    ];
    for (button, expected) in expect_buttons {
        let actual = pad.button(button);
        check(
            &format!("button {:<8}", sdl::BUTTON_NAMES[button as usize]),
            actual == expected,
            format!("actual={actual} expected={expected}"),
        );
    }

    println!("-- release --");
    if let Err(err) = device.release_all() {
        println!("FAIL: release failed: {err}");
        failures.set(failures.get() + 1);
    }
    sleep(Duration::from_millis(80));
    sdl::update();
    for axis in 0..sdl::AXIS_COUNT {
        let actual = pad.axis(axis) as i32;
        check(
            &format!("axis {:<3} neutral", sdl::AXIS_NAMES[axis as usize]),
            actual == 0,
            format!("actual={actual} expected=0"),
        );
    }
    for button in 0..sdl::BUTTON_COUNT {
        let actual = pad.button(button);
        check(
            &format!("button {:<8} neutral", sdl::BUTTON_NAMES[button as usize]),
            !actual,
            format!("actual={actual} expected=false"),
        );
    }

    println!("holding device for {hold_ms} ms before closing");
    sleep(Duration::from_millis(hold_ms));

    if failures.get() == 0 {
        println!("RESULT: PASS");
        EXIT_OK
    } else {
        println!("RESULT: FAIL ({} check(s))", failures.get());
        EXIT_FAIL
    }
}

fn cmd_sdl_watch(args: &[&str]) -> u8 {
    let seconds = parse_flag_value(args, "--seconds").unwrap_or(10);
    if let Err(err) = sdl::init() {
        println!("FAIL: {err}");
        return EXIT_FAIL;
    }
    println!("watching SDL gamepads for {seconds} s (Ctrl+C to stop)");
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut opened: HashMap<i32, sdl::Gamepad> = HashMap::new();
    let mut last: HashMap<i32, String> = HashMap::new();
    while Instant::now() < deadline {
        sdl::update();
        let joysticks = sdl::list_joysticks();
        for info in joysticks.iter().filter(|j| j.is_gamepad) {
            if let std::collections::hash_map::Entry::Vacant(entry) = opened.entry(info.id) {
                match sdl::Gamepad::open(info.id) {
                    Ok(pad) => {
                        println!("opened #{} {:?}", info.id, pad.name());
                        entry.insert(pad);
                    }
                    Err(err) => {
                        let line = format!("open failed: {err}");
                        if last.get(&info.id) != Some(&line) {
                            println!("#{} {}", info.id, line);
                            last.insert(info.id, line);
                        }
                        continue;
                    }
                }
            }
            let Some(pad) = opened.get(&info.id) else {
                continue;
            };
            let mut line = String::new();
            for axis in 0..sdl::AXIS_COUNT {
                line.push_str(&format!(
                    "{}={:<6} ",
                    sdl::AXIS_NAMES[axis as usize],
                    pad.axis(axis)
                ));
            }
            line.push('|');
            for button in 0..sdl::BUTTON_COUNT {
                if pad.button(button) {
                    line.push(' ');
                    line.push_str(sdl::BUTTON_NAMES[button as usize]);
                }
            }
            if last.get(&info.id) != Some(&line) {
                println!("#{} {line}", info.id);
                last.insert(info.id, line);
            }
        }
        sleep(Duration::from_millis(16));
    }
    EXIT_OK
}

#[cfg(windows)]
fn cmd_mapping_print() -> u8 {
    println!("not needed on Windows: SDL uses its built-in Xbox 360 (XInput) mapping");
    EXIT_OK
}

#[cfg(target_os = "linux")]
fn cmd_mapping_print() -> u8 {
    println!("guid:    {}", gamepad::guid_string());
    println!("name:    {}", gamepad::DEVICE_NAME);
    println!("mapping: {}", gamepad::sdl_mapping_string());
    println!();
    println!(
        "{}={}",
        gamepad::SDL_MAPPING_ENV,
        gamepad::sdl_mapping_string()
    );
    EXIT_OK
}

#[cfg(windows)]
fn cmd_mapping_validate() -> u8 {
    println!("not needed on Windows: SDL uses its built-in Xbox 360 (XInput) mapping");
    EXIT_OK
}

#[cfg(target_os = "linux")]
fn cmd_mapping_validate() -> u8 {
    println!("== SDL3 mapping validation (offline) ==");
    let guid = gamepad::guid_string();
    println!("guid string: {guid}");
    let Some(parsed) = sdl::string_to_guid(&guid) else {
        println!("FAIL: SDL_StringToGUID rejected the GUID");
        return EXIT_FAIL;
    };
    let roundtrip = sdl::guid_to_string(parsed);
    let failures = std::cell::Cell::new(0u32);
    let check = |label: &str, ok: bool, detail: &str| {
        println!("  [{}] {label}: {detail}", if ok { "ok" } else { "FAIL" });
        if !ok {
            failures.set(failures.get() + 1);
        }
    };
    check("GUID round-trip", roundtrip == guid, &roundtrip);

    if let Err(err) = sdl::init() {
        println!("FAIL: {err}");
        return EXIT_FAIL;
    }
    let mapping = gamepad::sdl_mapping_string();
    match sdl::add_mapping(&mapping) {
        Ok(()) => check("SDL_AddGamepadMapping", true, "accepted"),
        Err(err) => {
            check("SDL_AddGamepadMapping", false, &err);
            println!("RESULT: FAIL");
            return EXIT_FAIL;
        }
    }
    match sdl::mapping_for_guid(&guid) {
        Some(resolved) => {
            check(
                "mapping resolved for GUID",
                resolved.contains("a:b0") && resolved.contains("lefttrigger:a2"),
                &resolved,
            );
        }
        None => check("mapping resolved for GUID", false, "SDL returned NULL"),
    }
    if failures.get() == 0 {
        println!("RESULT: PASS");
        EXIT_OK
    } else {
        println!("RESULT: FAIL ({} check(s))", failures.get());
        EXIT_FAIL
    }
}

fn cmd_scrcpy_probe() -> u8 {
    println!("== scrcpy / adb probe ==");
    let scrcpy_info = scrcpy::probe_scrcpy();
    match &scrcpy_info.path {
        Some(path) => println!("scrcpy      : {}", path.display()),
        None => println!("scrcpy      : not found"),
    }
    if let Some(version) = &scrcpy_info.version {
        println!("scrcpy ver  : {version}");
    }
    println!(
        "scrcpy flags: gamepad=uhid {}, keyboard=mode {}, mouse=mode {}",
        yesno(scrcpy_info.supports_gamepad_uhid),
        yesno(scrcpy_info.supports_keyboard_mode),
        yesno(scrcpy_info.supports_mouse_mode),
    );
    if let Some(err) = &scrcpy_info.error {
        println!("scrcpy error: {err}");
    }

    let adb_info = scrcpy::probe_adb();
    match &adb_info.path {
        Some(path) => println!("adb         : {}", path.display()),
        None => println!("adb         : not found"),
    }
    if let Some(version) = &adb_info.version {
        println!("adb version : {version}");
    }
    if let Some(err) = &adb_info.error {
        println!("adb error   : {err}");
    }
    if let Some(path) = &adb_info.path {
        match scrcpy::list_adb_devices(path) {
            Ok(devices) if devices.is_empty() => println!("adb devices : none connected"),
            Ok(devices) => {
                for device in devices {
                    println!(
                        "adb device  : {} state={} model={}",
                        device.serial,
                        device.state,
                        if device.model.is_empty() {
                            "?"
                        } else {
                            &device.model
                        }
                    );
                }
            }
            Err(err) => println!("adb devices : error: {err}"),
        }
    }

    let args = scrcpy::scrcpy_args_for(&scrcpy::ScrcpyOptions::default(), &scrcpy_info);
    println!("would run   : scrcpy {}", args.join(" "));

    if scrcpy_info.available() && scrcpy_info.supports_gamepad_uhid {
        println!("RESULT: PASS");
        EXIT_OK
    } else {
        println!("RESULT: FAIL (scrcpy missing or --gamepad=uhid unsupported)");
        EXIT_FAIL
    }
}

fn cmd_profile_print() -> u8 {
    let profile = wuwa_bridge::config::Profile::default();
    print!("{}", profile.to_toml());
    EXIT_OK
}
