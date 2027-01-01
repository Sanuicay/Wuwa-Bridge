//! WuWa Bridge: play the Android version of Wuthering Waves on a PC.
//!
//! Keyboard and mouse events are read from Linux evdev, translated into a
//! virtual Xbox-style gamepad (uinput), and forwarded to the phone by scrcpy
//! (`--gamepad=uhid`).

pub mod app;
pub mod capture;
pub mod config;
pub mod devices;
pub mod gamepad;
pub mod keys;
pub mod logbuf;
pub mod platform;
pub mod scrcpy;
pub mod sdl;
pub mod translate;
