//! Platform-specific labels, setup doc links, and gamepad backend readiness.

#[cfg(target_os = "linux")]
pub const GAMEPAD_BACKEND: &str = "uinput";
#[cfg(windows)]
pub const GAMEPAD_BACKEND: &str = "ViGEmBus";

#[cfg(target_os = "linux")]
pub const SETUP_DOC: &str = "docs/NIXOS_SETUP.md";
#[cfg(windows)]
pub const SETUP_DOC: &str = "docs/WINDOWS_SETUP.md";

#[cfg(target_os = "linux")]
pub const GRAB_MECHANISM: &str = "EVIOCGRAB";
#[cfg(windows)]
pub const GRAB_MECHANISM: &str = "low-level input hooks";

#[cfg(target_os = "linux")]
pub const INPUT_PERMISSION_HINT: &str =
    "Some devices are not readable by this user. Fix: add your user to the `input` group, or install the udev rule (TAG+=\"uaccess\") — see docs/NIXOS_SETUP.md.";
#[cfg(windows)]
pub const INPUT_PERMISSION_HINT: &str = "Windows needs no input permissions.";

/// Returns `Ok(())` when the platform can create a virtual gamepad right now.
pub fn gamepad_backend_status() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .map(|_| ())
            .map_err(|e| format!("no write access to /dev/uinput ({e}) — see {SETUP_DOC}"))
    }
    #[cfg(windows)]
    {
        vigem_client::Client::connect()
            .map(|_| ())
            .map_err(|e| crate::gamepad::vigem_error_message(&e))
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        Err("unsupported operating system".to_string())
    }
}
