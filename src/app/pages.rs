//! The six pages of the application: dashboard, controls, mouse, movement,
//! controller tester and logs/diagnostics.

use std::fmt::Write as _;
use std::time::Instant;

use eframe::egui::{self, RichText, Stroke, Ui, Vec2};

use super::widgets::{
    self, ACCENT, ACCENT_SOFT, BORDER, ERR, OK, TEXT, TEXT_DIM, TEXT_FAINT, WARN,
};
use super::{App, MovementDir};
use crate::config::{Bindings, MovementSettings};
use crate::devices;
#[cfg(target_os = "linux")]
use crate::gamepad;
use crate::gamepad::{GamepadIdentity, Target};
use crate::platform;
use crate::scrcpy::{self, AdbDevice, ToolInfo};
use crate::sdl::JoystickInfo;

fn adb_device_label(device: &AdbDevice) -> String {
    if device.model.is_empty() {
        device.serial.clone()
    } else {
        device.model.clone()
    }
}

fn is_virtual_joystick(joystick: &JoystickInfo, identity: Option<&GamepadIdentity>) -> bool {
    if let Some(id) = identity {
        return joystick.vendor == id.vendor && joystick.product == id.product;
    }
    #[cfg(target_os = "linux")]
    {
        joystick.name.contains(gamepad::DEVICE_NAME)
            || joystick.gamepad_name.contains(gamepad::DEVICE_NAME)
            || (joystick.vendor == gamepad::VENDOR_ID && joystick.product == gamepad::PRODUCT_ID)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn tool_summary(info: &ToolInfo) -> String {
    if info.available() {
        format!(
            "{} {} at {}",
            info.name,
            info.version.as_deref().unwrap_or("?"),
            info.path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        )
    } else {
        format!(
            "{} unavailable: {}",
            info.name,
            info.error.as_deref().unwrap_or("not found")
        )
    }
}

impl App {
    // ----- Dashboard ------------------------------------------------------------

    pub(crate) fn page_dashboard(&mut self, ui: &mut Ui) {
        widgets::page_header(
            ui,
            "Dashboard",
            "Status of the input pipeline and the phone connection.",
        );

        if let Some(notice) = self.emergency_notice.clone() {
            if widgets::banner(ui, WARN, &notice) {
                self.emergency_notice = None;
            }
            ui.add_space(8.0);
        }

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "Quick start");
            for line in [
                "1. Pick your keyboard and mouse (or touchpad) under Input devices, then press Start capture. Input is grabbed exclusively: the desktop stops receiving it. Hold CTRL+ALT+P to pause and release input while capture keeps running; press CTRL+ALT+P again (or click Resume capture) to grab again. CTRL+ALT+X stops capture.",
                "2. Connect the phone with USB debugging enabled and accept the debugging prompt. It appears under Android device.",
                #[cfg(target_os = "linux")]
                "3. Press Launch scrcpy (if your only mouse/keyboard is grabbed, pause with CTRL+ALT+P first). The virtual gamepad mapping is exported to scrcpy through SDL_GAMECONTROLLERCONFIG and arrives on Android as a UHID controller.",
                #[cfg(not(target_os = "linux"))]
                "3. Press Launch scrcpy (if your only mouse/keyboard is grabbed, pause with CTRL+ALT+P first). The virtual gamepad arrives on Android as a UHID controller.",
                "4. In Wuthering Waves switch Settings → Controls to Controller. Use the Controller Tester page to confirm SDL3 sees the pad.",
            ] {
                ui.label(RichText::new(line).size(12.5).color(TEXT_DIM));
            }
        });
        ui.add_space(10.0);

        // ----- pipeline status -------------------------------------------------
        let backend_status = platform::gamepad_backend_status();
        let capture_running = self.capture.is_some();
        let gamepad_identity = self
            .capture
            .as_ref()
            .and_then(|s| s.shared().gamepad_identity());
        let candidates: Vec<devices::InputDeviceInfo> = devices::capture_candidates(&self.devices)
            .into_iter()
            .cloned()
            .collect();
        let readable_count = candidates.iter().filter(|d| d.readable).count();
        let sdl_ours = self
            .sdl_list
            .iter()
            .find(|j| is_virtual_joystick(j, gamepad_identity.as_ref()))
            .cloned();
        let sdl_error = self.sdl_error.clone();

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "Pipeline status");

            let pad_title = format!("Virtual gamepad ({})", platform::GAMEPAD_BACKEND);
            match &backend_status {
                Ok(()) => match &gamepad_identity {
                    Some(id) => {
                        widgets::status_row(ui, &pad_title, &format!("active — {}", id.label), OK)
                    }
                    None => widgets::status_row(
                        ui,
                        &pad_title,
                        "ready — created while capture runs",
                        OK,
                    ),
                },
                Err(err) => widgets::status_row(ui, &pad_title, err, ERR),
            }

            if candidates.is_empty() {
                widgets::status_row(
                    ui,
                    "Input devices",
                    "no keyboard, mouse or touchpad candidates found",
                    WARN,
                );
            } else if readable_count == candidates.len() {
                widgets::status_row(
                    ui,
                    "Input devices",
                    &format!("{readable_count} keyboard/mouse/touchpad device(s) readable"),
                    OK,
                );
            } else {
                widgets::status_row(
                    ui,
                    "Input devices",
                    &format!(
                        "{readable_count} of {} candidates readable — grant input permissions ({})",
                        candidates.len(),
                        platform::SETUP_DOC
                    ),
                    WARN,
                );
            }

            if let Some(err) = &sdl_error {
                widgets::status_row(
                    ui,
                    "SDL3 detection",
                    &format!("SDL3 initialisation failed: {err}"),
                    ERR,
                );
            } else if let Some(joystick) = &sdl_ours {
                if joystick.is_gamepad {
                    widgets::status_row(
                        ui,
                        "SDL3 detection",
                        &format!(
                            "detected as {} gamepad \"{}\"",
                            joystick.gamepad_type, joystick.gamepad_name
                        ),
                        OK,
                    );
                } else {
                    widgets::status_row(
                        ui,
                        "SDL3 detection",
                        "virtual gamepad visible to SDL3 but not recognised as a gamepad",
                        WARN,
                    );
                }
            } else if capture_running {
                widgets::status_row(
                    ui,
                    "SDL3 detection",
                    "virtual gamepad not seen by SDL3 yet",
                    WARN,
                );
            } else {
                widgets::status_row(
                    ui,
                    "SDL3 detection",
                    "virtual gamepad not present (it exists only while capture runs)",
                    TEXT_DIM,
                );
            }

            if self.scrcpy_info.available() {
                widgets::status_row(
                    ui,
                    "scrcpy",
                    &format!(
                        "{} — {}",
                        self.scrcpy_info
                            .version
                            .as_deref()
                            .unwrap_or("version unknown"),
                        self.scrcpy_info
                            .path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default()
                    ),
                    OK,
                );
            } else if self.scrcpy_info.error.is_none() && self.probing {
                widgets::status_row(ui, "scrcpy", "probing…", TEXT_DIM);
            } else {
                widgets::status_row(
                    ui,
                    "scrcpy",
                    self.scrcpy_info
                        .error
                        .as_deref()
                        .unwrap_or("not found in PATH"),
                    ERR,
                );
            }

            if self.adb_info.available() {
                widgets::status_row(
                    ui,
                    "adb",
                    &format!(
                        "{} — {}",
                        self.adb_info
                            .version
                            .as_deref()
                            .unwrap_or("version unknown"),
                        self.adb_info
                            .path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default()
                    ),
                    OK,
                );
            } else if self.adb_info.error.is_none() && self.probing {
                widgets::status_row(ui, "adb", "probing…", TEXT_DIM);
            } else {
                widgets::status_row(
                    ui,
                    "adb",
                    self.adb_info
                        .error
                        .as_deref()
                        .unwrap_or("not found in PATH"),
                    ERR,
                );
            }

            if let Some(device) = self.adb_devices.first() {
                let color = if device.is_ready() { OK } else { WARN };
                let mut text = format!(
                    "{} · {} · {}",
                    adb_device_label(device),
                    device.serial,
                    device.state
                );
                if self.adb_devices.len() > 1 {
                    let _ = write!(text, " (+{} more)", self.adb_devices.len() - 1);
                }
                widgets::status_row(ui, "Android device", &text, color);
            } else if let Some(err) = &self.adb_error {
                widgets::status_row(ui, "Android device", err, WARN);
            } else {
                widgets::status_row(
                    ui,
                    "Android device",
                    "none detected — connect the phone with USB debugging enabled",
                    TEXT_DIM,
                );
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Re-probe tools & devices").clicked() {
                    self.refresh_probes();
                }
                if ui.button("Rescan input devices").clicked() {
                    self.rescan_devices();
                }
                if self.probing {
                    ui.spinner();
                    ui.label(RichText::new("probing…").size(12.0).color(TEXT_DIM));
                }
            });
        });
        ui.add_space(10.0);

        // ----- input capture ----------------------------------------------------
        widgets::card(ui, |ui| {
            widgets::section_title(ui, "Input capture");
            if let Some(err) = self.last_capture_error.clone() {
                if widgets::banner(ui, ERR, &err) {
                    self.last_capture_error = None;
                }
                ui.add_space(4.0);
            }
            if let Some(err) = self.listen_error.clone() {
                if widgets::banner(ui, WARN, &err) {
                    self.listen_error = None;
                }
                ui.add_space(4.0);
            }
            ui.label(
                RichText::new(format!(
                    "Capture grabs the selected devices exclusively ({}), translates input every tick and drives the virtual gamepad. Keyboard, mouse and touchpad are unusable by other apps until you pause with CTRL+ALT+P (input released to the desktop while capture and scrcpy stay alive), stop, press CTRL+ALT+X, or the app exits.",
                    platform::GRAB_MECHANISM
                ))
                .size(12.5)
                .color(TEXT_DIM),
            );
            ui.add_space(4.0);
            let capture_suspended = self
                .capture
                .as_ref()
                .map(|s| s.shared().suspended())
                .unwrap_or(false);
            if self.capture.is_some() && !capture_suspended {
                ui.label(
                    RichText::new(format!(
                        "Input is grabbed — the desktop will not see your keyboard/mouse/touchpad. To click Launch scrcpy or adjust settings, press {} to release input (pause), then click Resume capture or press it again.",
                        devices::PAUSE_COMBO_LABEL
                    ))
                    .size(12.0)
                    .color(WARN),
                );
                ui.add_space(4.0);
            } else if capture_suspended {
                ui.label(
                    RichText::new(
                        "Paused — input is released to the desktop, the virtual gamepad is neutral and scrcpy keeps its controller. Click Resume capture or press CTRL+ALT+P again to grab input again.",
                    )
                    .size(12.0)
                    .color(WARN),
                );
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                if self.capture.is_some() {
                    if capture_suspended {
                        let button = egui::Button::new(RichText::new("Resume capture").strong())
                            .fill(ACCENT_SOFT)
                            .stroke(Stroke::new(1.0, ACCENT))
                            .min_size(Vec2::new(150.0, 32.0));
                        if ui.add(button).clicked() {
                            self.resume_capture();
                        }
                    }
                    let button = egui::Button::new(RichText::new("Stop capture").strong())
                        .fill(widgets::BG_INSET)
                        .stroke(Stroke::new(1.0, ERR))
                        .min_size(Vec2::new(150.0, 32.0));
                    if ui.add(button).clicked() {
                        self.stop_capture("stopped by user");
                    }
                } else {
                    let button = egui::Button::new(RichText::new("Start capture").strong())
                        .fill(ACCENT_SOFT)
                        .stroke(Stroke::new(1.0, ACCENT))
                        .min_size(Vec2::new(150.0, 32.0));
                    if ui.add(button).clicked() {
                        self.start_capture();
                    }
                }
                ui.add_enabled_ui(self.capture.is_none(), |ui| {
                    if widgets::slider_row_u32(
                        ui,
                        "Update rate",
                        &mut self.tick_hz,
                        50..=500,
                        "Engine update rate in Hz (50–500, default 250)",
                    ) {
                        self.tick_hz = self.tick_hz.clamp(50, 500);
                    }
                });
            });
            if let Some(session) = &self.capture {
                let shared = session.shared();
                ui.add_space(4.0);
                if capture_suspended {
                    ui.label(
                        RichText::new("Grabbed: none — input released (paused)")
                            .size(12.0)
                            .color(WARN),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Pause / resume shortcut {} · emergency stop {}",
                            devices::PAUSE_COMBO_LABEL,
                            devices::EMERGENCY_COMBO_LABEL
                        ))
                        .size(12.0)
                        .color(TEXT_DIM),
                    );
                } else {
                    ui.label(
                        RichText::new(format!("Grabbed: {}", shared.grabbed_devices().join(", ")))
                            .size(12.0)
                            .color(TEXT_DIM),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Measured {} Hz · {} ticks · pause {} · emergency {}",
                            shared.measured_hz(),
                            shared.ticks(),
                            devices::PAUSE_COMBO_LABEL,
                            devices::EMERGENCY_COMBO_LABEL
                        ))
                        .size(12.0)
                        .color(TEXT_DIM),
                    );
                }
            }
        });
        ui.add_space(10.0);

        // ----- input devices ----------------------------------------------------
        let all_devices = self.devices.clone();
        let selectable: Vec<devices::InputDeviceInfo> = devices::capture_candidates(&all_devices)
            .into_iter()
            .cloned()
            .collect();
        let selected_nodes: Vec<String> = self.selected_devices.iter().cloned().collect();
        let _ = selected_nodes;
        let capture_running = self.capture.is_some();
        let any_unreadable = selectable.iter().any(|d| !d.readable);

        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::section_title(ui, "Input devices");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!capture_running, egui::Button::new("Clear"))
                        .clicked()
                    {
                        self.selected_devices.clear();
                    }
                    if ui
                        .add_enabled(!capture_running, egui::Button::new("Select readable"))
                        .clicked()
                    {
                        for device in &selectable {
                            if device.readable {
                                self.selected_devices.insert(device.event_node.clone());
                            }
                        }
                    }
                });
            });

            if selectable.is_empty() {
                ui.label(
                    RichText::new("No keyboard, mouse or touchpad devices were found.")
                        .size(12.5)
                        .color(TEXT_DIM),
                );
            }

            for device in &selectable {
                ui.horizontal(|ui| {
                    let mut checked = self.selected_devices.contains(&device.event_node);
                    let checkbox = ui.add_enabled(
                        !capture_running && device.readable,
                        egui::Checkbox::new(&mut checked, ""),
                    );
                    if checkbox.changed() {
                        if checked {
                            self.selected_devices.insert(device.event_node.clone());
                        } else {
                            self.selected_devices.remove(&device.event_node);
                        }
                    }
                    ui.label(
                        RichText::new(&device.name)
                            .size(12.5)
                            .color(if device.readable { TEXT } else { TEXT_DIM }),
                    );
                    if device.is_keyboard {
                        widgets::pill(ui, "keyboard", ACCENT);
                    }
                    if device.is_mouse {
                        widgets::pill(ui, "mouse", ACCENT);
                    }
                    if device.is_touchpad {
                        widgets::pill(ui, "touchpad", TEXT_DIM);
                    }
                    ui.label(
                        RichText::new(&device.event_node)
                            .monospace()
                            .size(11.0)
                            .color(TEXT_FAINT),
                    );
                    if !device.readable {
                        ui.label(RichText::new("not readable").size(11.5).color(WARN))
                            .on_hover_text(platform::INPUT_PERMISSION_HINT);
                    }
                });
            }

            if any_unreadable {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(platform::INPUT_PERMISSION_HINT)
                        .size(11.5)
                        .color(WARN),
                );
            }
            if let Some(id) = self
                .capture
                .as_ref()
                .and_then(|s| s.shared().gamepad_identity())
            {
                ui.add_space(2.0);
                widgets::status_row(ui, "Virtual gamepad", &id.label, OK);
            }
            ui.add_space(2.0);
            ui.label(
                RichText::new("Virtual devices are never offered as capture sources.")
                    .size(11.0)
                    .color(TEXT_FAINT),
            );
            if capture_running {
                ui.label(
                    RichText::new("Stop capture to change the device selection.")
                        .size(11.0)
                        .color(TEXT_FAINT),
                );
            }
        });
        ui.add_space(10.0);

        // ----- scrcpy -----------------------------------------------------------
        let adb_list = self.adb_devices.clone();
        let mut options = self.scrcpy_options.clone();
        options.serial = self.selected_serial.clone();
        let command = scrcpy::scrcpy_args_for(&options, &self.scrcpy_info).join(" ");

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "scrcpy → Android");
            if let Some(err) = self.last_scrcpy_error.clone() {
                if widgets::banner(ui, ERR, &err) {
                    self.last_scrcpy_error = None;
                }
                ui.add_space(4.0);
            }

            if let Some(session) = &self.scrcpy {
                widgets::status_row(
                    ui,
                    "scrcpy process",
                    &format!("running (pid {})", session.shared().pid()),
                    OK,
                );
            } else if let Some(exit) = &self.scrcpy_exit {
                widgets::status_row(ui, "scrcpy process", exit, WARN);
            } else {
                widgets::status_row(ui, "scrcpy process", "stopped", TEXT_DIM);
            }

            ui.horizontal(|ui| {
                ui.label(RichText::new("Android device").size(12.5).color(TEXT_DIM));
                let selected_text = match &self.selected_serial {
                    Some(serial) => adb_list
                        .iter()
                        .find(|d| &d.serial == serial)
                        .map(|d| format!("{} ({})", adb_device_label(d), d.serial))
                        .unwrap_or_else(|| serial.clone()),
                    None => "Automatic (first ready device)".to_string(),
                };
                egui::ComboBox::from_id_salt("adb_serial")
                    .width(300.0)
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.selected_serial,
                            None,
                            "Automatic (first ready device)",
                        );
                        for device in &adb_list {
                            ui.selectable_value(
                                &mut self.selected_serial,
                                Some(device.serial.clone()),
                                format!(
                                    "{} — {} ({})",
                                    adb_device_label(device),
                                    device.serial,
                                    device.state
                                ),
                            );
                        }
                    });
                if ui.button("Refresh").clicked() {
                    self.refresh_probes();
                }
            });

            ui.horizontal(|ui| {
                ui.checkbox(&mut self.scrcpy_options.fullscreen, "Fullscreen");
                ui.add_enabled_ui(self.scrcpy.is_none(), |ui| {
                    ui.add(
                        egui::Slider::new(&mut self.scrcpy_options.max_fps, 15..=144)
                            .text("Max FPS")
                            .fixed_decimals(0),
                    );
                });
            });

            ui.horizontal(|ui| {
                if self.scrcpy.is_some() {
                    let button = egui::Button::new(RichText::new("Stop scrcpy").strong())
                        .fill(widgets::BG_INSET)
                        .stroke(Stroke::new(1.0, ERR))
                        .min_size(Vec2::new(150.0, 32.0));
                    if ui.add(button).clicked() {
                        self.stop_scrcpy("stopped by user");
                    }
                } else {
                    let button = egui::Button::new(RichText::new("Launch scrcpy").strong())
                        .fill(ACCENT_SOFT)
                        .stroke(Stroke::new(1.0, ACCENT))
                        .min_size(Vec2::new(150.0, 32.0));
                    if ui.add_enabled(self.scrcpy_info.available(), button).clicked() {
                        self.launch_scrcpy();
                    }
                }
                if self.scrcpy.is_none() && self.capture.is_none() {
                    ui.label(
                        RichText::new(
                            "Capture is not running — scrcpy will show the phone, but keyboard and mouse input will not reach the game.",
                        )
                        .size(11.5)
                        .color(WARN),
                    );
                } else if self.scrcpy.is_none()
                    && self
                        .capture
                        .as_ref()
                        .map(|s| !s.shared().suspended())
                        .unwrap_or(false)
                {
                    ui.label(
                        RichText::new(format!(
                            "Input is grabbed — hold {} to release it (pause) before clicking Launch scrcpy, then click Resume capture or press {} again.",
                            devices::PAUSE_COMBO_LABEL,
                            devices::PAUSE_COMBO_LABEL
                        ))
                        .size(11.5)
                        .color(WARN),
                    );
                }
            });

            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("Flags: {command}"))
                    .monospace()
                    .size(11.0)
                    .color(TEXT_FAINT),
            );
            ui.label(
                RichText::new(
                    "The virtual gamepad mapping is exported through SDL_GAMECONTROLLERCONFIG; keyboard and mouse forwarding are disabled because the app translates them itself.",
                )
                .size(11.0)
                .color(TEXT_FAINT),
            );
        });
    }

    // ----- Controls -------------------------------------------------------------

    fn profile_bar(&mut self, ui: &mut Ui) {
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Profile").size(12.5).color(TEXT_DIM));
                let current_name = self
                    .profiles
                    .get(self.active_profile)
                    .map(|(_, p)| p.name.clone())
                    .unwrap_or_default();
                let mut switch_to = None;
                egui::ComboBox::from_id_salt("profile_select")
                    .width(200.0)
                    .selected_text(current_name)
                    .show_ui(ui, |ui| {
                        for (index, (_, profile)) in self.profiles.iter().enumerate() {
                            if ui
                                .selectable_label(index == self.active_profile, &profile.name)
                                .clicked()
                            {
                                switch_to = Some(index);
                            }
                        }
                    });
                if let Some(index) = switch_to {
                    self.switch_profile(index);
                }
                if self.dirty {
                    widgets::pill(ui, "unsaved changes", WARN);
                }
                let save = egui::Button::new(RichText::new("Save").strong())
                    .fill(ACCENT_SOFT)
                    .stroke(Stroke::new(1.0, ACCENT));
                if ui.add(save).clicked() {
                    self.save_active_profile();
                }
            });

            ui.horizontal(|ui| {
                ui.label(RichText::new("Name").size(12.0).color(TEXT_DIM));
                if let Some((_, profile)) = self.profiles.get_mut(self.active_profile) {
                    let response =
                        ui.add(egui::TextEdit::singleline(&mut profile.name).desired_width(180.0));
                    if response.changed() {
                        self.dirty = true;
                    }
                }
                ui.separator();
                ui.label(RichText::new("New").size(12.0).color(TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_profile_name)
                        .hint_text("New profile name")
                        .desired_width(160.0),
                );
                if ui.button("Create").clicked() {
                    self.create_profile();
                }
                if self.profiles.len() > 1 {
                    if self.confirm_delete {
                        let confirm = egui::Button::new(RichText::new("Confirm delete").color(ERR))
                            .stroke(Stroke::new(1.0, ERR));
                        if ui.add(confirm).clicked() {
                            self.delete_active_profile();
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_delete = false;
                        }
                    } else if ui.button("Delete…").clicked() {
                        self.confirm_delete = true;
                    }
                }
            });

            if let Some(err) = &self.profile_error {
                ui.label(RichText::new(err).size(12.0).color(ERR));
            }
            ui.label(
                RichText::new(format!(
                    "Profiles are TOML files in {}.",
                    crate::config::profiles_dir().display()
                ))
                .size(11.0)
                .color(TEXT_FAINT),
            );
        });
    }

    pub(crate) fn page_controls(&mut self, ui: &mut Ui) {
        widgets::page_header(
            ui,
            "Controls",
            "Click a control on the pad or a Bind button, then press the key or mouse button to assign it.",
        );

        if let Some(target) = self.pending_target {
            let text = format!(
                "Waiting for input for {} — press a key, mouse button or the wheel, or dismiss to cancel.",
                target.label()
            );
            if widgets::banner(ui, ACCENT, &text) {
                self.cancel_binding();
            }
            ui.add_space(6.0);
        }

        self.profile_bar(ui);
        ui.add_space(8.0);

        let state = self.live_state();
        let pending = self.pending_target;
        let clicked = {
            let pad = ((ui.available_width() - 600.0) * 0.5).max(0.0);
            let mut clicked = None;
            ui.horizontal(|ui| {
                ui.add_space(pad);
                if let Some((_, profile)) = self.profiles.get(self.active_profile) {
                    clicked = widgets::controller_visual(ui, &profile.bindings, &state, pending);
                }
            });
            clicked
        };
        if let Some(target) = clicked {
            if self.pending_target == Some(target) {
                self.cancel_binding();
            } else {
                self.begin_bind_target(target);
            }
        }
        ui.add_space(6.0);

        let mut bind_req: Option<Target> = None;
        let mut reset_req: Option<Target> = None;
        let mut reset_all = false;
        let pending_target = self.pending_target;
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::section_title(ui, "Button bindings");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(self.capture.is_none(), egui::Button::new("Reset all"))
                        .clicked()
                    {
                        reset_all = true;
                    }
                });
            });
            ui.label(
                RichText::new(
                    "Bindings apply immediately, including while capture is running. While capture is active, the key you press is also sent to the gamepad.",
                )
                .size(11.5)
                .color(TEXT_FAINT),
            );
            ui.add_space(4.0);
            let Some((_, profile)) = self.profiles.get(self.active_profile) else {
                return;
            };
            let defaults = Bindings::default();
            egui::Grid::new("bindings_grid")
                .num_columns(4)
                .spacing(Vec2::new(14.0, 8.0))
                .striped(true)
                .show(ui, |ui| {
                    for header in ["Control", "Binding", "", ""] {
                        ui.label(RichText::new(header).size(11.0).color(TEXT_FAINT));
                    }
                    ui.end_row();
                    for target in Target::ALL {
                        ui.label(RichText::new(target.label()).strong().size(13.0));
                        let is_pending = pending_target == Some(target);
                        if is_pending {
                            ui.label(
                                RichText::new("press a key or mouse button…")
                                    .color(ACCENT)
                                    .italics()
                                    .size(12.5),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    profile
                                        .bindings
                                        .get(target)
                                        .map(|s| s.label())
                                        .unwrap_or_default(),
                                )
                                .monospace()
                                .size(12.5),
                            );
                        }
                        let bind_label = if is_pending { "Cancel" } else { "Bind" };
                        if ui
                            .add(egui::Button::new(bind_label).min_size(Vec2::new(64.0, 24.0)))
                            .clicked()
                        {
                            bind_req = Some(target);
                        }
                        let is_default = profile.bindings.get(target) == defaults.get(target);
                        if ui
                            .add_enabled(
                                !is_default,
                                egui::Button::new("Reset").min_size(Vec2::new(64.0, 24.0)),
                            )
                            .clicked()
                        {
                            reset_req = Some(target);
                        }
                        ui.end_row();
                    }
                });
        });

        if reset_all {
            if let Some((_, profile)) = self.profiles.get_mut(self.active_profile) {
                profile.bindings = Bindings::default();
            }
            self.dirty = true;
            self.log.push("reset all button bindings to defaults");
        }
        if let Some(target) = reset_req {
            let defaults = Bindings::default();
            if let Some((_, profile)) = self.profiles.get_mut(self.active_profile) {
                if let Some(slot) = profile.bindings.get_mut(target) {
                    if let Some(default) = defaults.get(target) {
                        *slot = *default;
                    }
                }
            }
            if self.pending_target == Some(target) {
                self.cancel_binding();
            }
            self.dirty = true;
            self.log
                .push(format!("reset {} to default", target.label()));
        }
        if let Some(target) = bind_req {
            if self.pending_target == Some(target) {
                self.cancel_binding();
            } else {
                self.begin_bind_target(target);
            }
        }
    }

    // ----- Mouse ------------------------------------------------------------------

    pub(crate) fn page_mouse(&mut self, ui: &mut Ui) {
        widgets::page_header(
            ui,
            "Mouse",
            "Mouse / touchpad motion drives the right stick like a velocity — move to aim, stop and it recenters.",
        );
        let state = self.live_state();
        let capture_running = self.capture.is_some();
        let mut changed = false;

        ui.columns(2, |cols| {
            widgets::card(&mut cols[0], |ui| {
                widgets::section_title(ui, "Right stick tuning");
                let Some((_, profile)) = self.profiles.get_mut(self.active_profile) else {
                    return;
                };
                let m = &mut profile.mouse;
                changed |= widgets::slider_row(
                    ui,
                    "Horizontal sensitivity",
                    &mut m.sensitivity_x,
                    0.001..=0.05,
                    3,
                    "Stick units per mouse count on X",
                );
                changed |= widgets::slider_row(
                    ui,
                    "Vertical sensitivity",
                    &mut m.sensitivity_y,
                    0.001..=0.05,
                    3,
                    "Stick units per mouse count on Y",
                );
                changed |= widgets::slider_row(
                    ui,
                    "Multiplier",
                    &mut m.multiplier,
                    0.1..=3.0,
                    2,
                    "Scales both axes together",
                );
                changed |= widgets::slider_row(
                    ui,
                    "Smoothing",
                    &mut m.smoothing,
                    0.05..=1.0,
                    2,
                    "Exponential moving average factor — higher is snappier",
                );
                changed |= widgets::slider_row(
                    ui,
                    "Deadzone",
                    &mut m.deadzone,
                    0.0..=0.9,
                    2,
                    "Radial deadzone applied to the stick velocity",
                );
                changed |= widgets::slider_row(
                    ui,
                    "Response curve",
                    &mut m.curve,
                    0.25..=4.0,
                    2,
                    "Exponent applied after the deadzone — 1.0 is linear",
                );
                changed |= widgets::slider_row(
                    ui,
                    "Max stick speed",
                    &mut m.max_speed,
                    0.1..=1.0,
                    2,
                    "Clamps the right stick magnitude",
                );
                changed |= widgets::slider_row(
                    ui,
                    "Decay rate",
                    &mut m.decay_per_second,
                    0.0..=40.0,
                    1,
                    "How fast the stick recenters once the mouse stops",
                );
                changed |= ui.checkbox(&mut m.invert_x, "Invert X").changed();
                changed |= ui.checkbox(&mut m.invert_y, "Invert Y").changed();
            });

            widgets::card(&mut cols[1], |ui| {
                widgets::section_title(ui, "Live right stick");
                ui.vertical_centered(|ui| {
                    widgets::stick_visual(ui, "Right stick", state.right, 200.0);
                });
                let magnitude =
                    (state.right[0].powi(2) + state.right[1].powi(2)).sqrt();
                ui.label(
                    RichText::new(format!(
                        "X {:+.2}   Y {:+.2}   |v| {:.2}",
                        state.right[0], state.right[1], magnitude
                    ))
                    .monospace()
                    .size(12.0)
                    .color(TEXT_DIM),
                );
                if capture_running {
                    ui.label(
                        RichText::new("Live from the virtual gamepad.")
                            .size(11.5)
                            .color(TEXT_FAINT),
                    );
                } else {
                    ui.label(
                        RichText::new(
                            "Start capture on the Dashboard to see live input. Values stay neutral while capture is stopped.",
                        )
                        .size(11.5)
                        .color(TEXT_FAINT),
                    );
                }
            });
        });
        ui.add_space(10.0);

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "How the mouse path works");
            for line in [
                "Motion is accumulated per tick in device counts and scaled by sensitivity × multiplier; X and Y can be inverted independently.",
                "The result is clamped to the max stick speed, smoothed with an exponential moving average and shaped by the radial deadzone and response curve.",
                "When the mouse rests, the stick decays back to neutral at the decay rate. This path is a velocity, not absolute positioning.",
            ] {
                ui.label(RichText::new(line).size(12.0).color(TEXT_DIM));
            }
        });

        if changed {
            self.dirty = true;
        }
    }

    // ----- Movement ---------------------------------------------------------------

    pub(crate) fn page_movement(&mut self, ui: &mut Ui) {
        widgets::page_header(
            ui,
            "Movement",
            "WASD (or your chosen keys) drive the left stick. Diagonals are normalized so W+D never exceeds full deflection.",
        );
        let state = self.live_state();
        let capture_running = self.capture.is_some();
        let pending = self.pending_movement;

        if let Some(dir) = pending {
            let text = format!(
                "Waiting for input for {} — press a key or mouse button, or dismiss to cancel.",
                dir.label()
            );
            if widgets::banner(ui, ACCENT, &text) {
                self.cancel_binding();
            }
            ui.add_space(6.0);
        }

        let mut changed = false;
        let mut bind_req: Option<MovementDir> = None;
        let mut reset_req: Option<MovementDir> = None;

        ui.columns(2, |cols| {
            widgets::card(&mut cols[0], |ui| {
                widgets::section_title(ui, "Movement keys");
                let defaults = MovementSettings::default();
                let Some((_, profile)) = self.profiles.get(self.active_profile) else {
                    return;
                };
                egui::Grid::new("movement_keys")
                    .num_columns(4)
                    .spacing(Vec2::new(12.0, 8.0))
                    .striped(true)
                    .show(ui, |ui| {
                        for header in ["Direction", "Key", "", ""] {
                            ui.label(RichText::new(header).size(11.0).color(TEXT_FAINT));
                        }
                        ui.end_row();
                        for dir in MovementDir::ALL {
                            ui.label(RichText::new(dir.label()).strong().size(13.0));
                            let is_pending = pending == Some(dir);
                            if is_pending {
                                ui.label(
                                    RichText::new("press a key…").color(ACCENT).italics().size(12.5),
                                );
                            } else {
                                ui.label(
                                    RichText::new(dir.get(&profile.movement).label())
                                        .monospace()
                                        .size(12.5),
                                );
                            }
                            let bind_label = if is_pending { "Cancel" } else { "Bind" };
                            if ui
                                .add(
                                    egui::Button::new(bind_label)
                                        .min_size(Vec2::new(64.0, 24.0)),
                                )
                                .clicked()
                            {
                                bind_req = Some(dir);
                            }
                            let is_default =
                                dir.get(&profile.movement) == dir.get(&defaults);
                            if ui
                                .add_enabled(
                                    !is_default,
                                    egui::Button::new("Reset").min_size(Vec2::new(64.0, 24.0)),
                                )
                                .clicked()
                            {
                                reset_req = Some(dir);
                            }
                            ui.end_row();
                        }
                    });
            });

            widgets::card(&mut cols[1], |ui| {
                widgets::section_title(ui, "Live left stick");
                ui.vertical_centered(|ui| {
                    widgets::stick_visual(ui, "Left stick", state.left, 200.0);
                });
                let magnitude =
                    (state.left[0].powi(2) + state.left[1].powi(2)).sqrt();
                ui.label(
                    RichText::new(format!(
                        "X {:+.2}   Y {:+.2}   |v| {:.2}",
                        state.left[0], state.left[1], magnitude
                    ))
                    .monospace()
                    .size(12.0)
                    .color(TEXT_DIM),
                );
                if capture_running {
                    ui.label(
                        RichText::new("Live from the virtual gamepad.")
                            .size(11.5)
                            .color(TEXT_FAINT),
                    );
                } else {
                    ui.label(
                        RichText::new(
                            "Start capture on the Dashboard to see live input. Values stay neutral while capture is stopped.",
                        )
                        .size(11.5)
                        .color(TEXT_FAINT),
                    );
                }
            });
        });
        ui.add_space(10.0);

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "Left stick tuning");
            let Some((_, profile)) = self.profiles.get_mut(self.active_profile) else {
                return;
            };
            let m = &mut profile.movement;
            changed |= widgets::slider_row(
                ui,
                "Sensitivity",
                &mut m.sensitivity,
                0.1..=1.0,
                2,
                "Output scale for full keyboard deflection",
            );
            changed |= widgets::slider_row(
                ui,
                "Deadzone",
                &mut m.deadzone,
                0.0..=0.9,
                2,
                "Radial deadzone",
            );
            changed |= widgets::slider_row(
                ui,
                "Response curve",
                &mut m.curve,
                0.25..=4.0,
                2,
                "Exponent applied after the deadzone — 1.0 is linear",
            );
            changed |= widgets::slider_row(
                ui,
                "Ramp",
                &mut m.ramp_per_second,
                0.0..=30.0,
                1,
                "How fast deflection changes per second — 0 is instant",
            );
        });

        if let Some(dir) = reset_req {
            let defaults = MovementSettings::default();
            if let Some((_, profile)) = self.profiles.get_mut(self.active_profile) {
                *dir.get_mut(&mut profile.movement) = *dir.get(&defaults);
            }
            if self.pending_movement == Some(dir) {
                self.cancel_binding();
            }
            self.dirty = true;
            self.log.push(format!("reset {} to default", dir.label()));
        }
        if let Some(dir) = bind_req {
            if self.pending_movement == Some(dir) {
                self.cancel_binding();
            } else {
                self.begin_bind_movement(dir);
            }
        }
        if changed {
            self.dirty = true;
        }
    }

    // ----- Controller tester ------------------------------------------------------

    pub(crate) fn page_tester(&mut self, ui: &mut Ui) {
        widgets::page_header(
            ui,
            "Controller Tester",
            "Shows what SDL3 sees, independent of scrcpy. Start capture to create the virtual gamepad, then check that it appears here as a standard gamepad.",
        );

        if let Some(err) = self.tester_error.clone() {
            if widgets::banner(ui, ERR, &err) {
                self.tester_error = None;
            }
            ui.add_space(6.0);
        }

        let mut refresh = false;
        let mut toggle: Option<i32> = None;
        let tester_id = self.tester.as_ref().map(|g| g.id);
        let list = self.sdl_list.clone();
        let sdl_error = self.sdl_error.clone();

        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::section_title(ui, "SDL3 devices");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Refresh").clicked() {
                        refresh = true;
                    }
                    if tester_id.is_some() && ui.button("Close test").clicked() {
                        toggle = tester_id;
                    }
                });
            });

            if let Some(err) = &sdl_error {
                ui.label(
                    RichText::new(format!("SDL3 initialisation failed: {err}"))
                        .size(12.5)
                        .color(ERR),
                );
                return;
            }
            if list.is_empty() {
                ui.label(
                    RichText::new(
                        "No joysticks or gamepads reported by SDL3. The virtual gamepad only exists while capture is running.",
                    )
                    .size(12.0)
                    .color(TEXT_DIM),
                );
            }
            let gamepad_identity = self
                .capture
                .as_ref()
                .and_then(|s| s.shared().gamepad_identity());
            for joystick in &list {
                ui.horizontal(|ui| {
                    let ours = is_virtual_joystick(joystick, gamepad_identity.as_ref());
                    widgets::status_dot(ui, if joystick.is_gamepad { OK } else { TEXT_FAINT });
                    ui.label(RichText::new(&joystick.name).strong().size(13.0));
                    if joystick.is_gamepad {
                        widgets::pill(ui, joystick.gamepad_type, OK);
                    } else {
                        widgets::pill(ui, "not a gamepad", WARN);
                    }
                    if ours {
                        widgets::pill(ui, "virtual gamepad", ACCENT);
                    }
                    ui.label(
                        RichText::new(format!("id {} · {}", joystick.id, joystick.guid))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_FAINT),
                    );
                    let open = tester_id == Some(joystick.id);
                    let label = if open { "Close" } else { "Test" };
                    if ui
                        .add_enabled(
                            joystick.is_gamepad,
                            egui::Button::new(label).min_size(Vec2::new(56.0, 24.0)),
                        )
                        .clicked()
                    {
                        toggle = Some(joystick.id);
                    }
                });
                if is_virtual_joystick(joystick, gamepad_identity.as_ref()) {
                    if let Some(mapping) = &joystick.mapping {
                        ui.label(
                            RichText::new(mapping)
                                .monospace()
                                .size(10.0)
                                .color(TEXT_FAINT),
                        );
                    }
                }
            }
        });

        if refresh {
            self.refresh_sdl();
        }
        if let Some(id) = toggle {
            if tester_id == Some(id) {
                self.close_tester();
            } else {
                self.open_tester(id);
            }
        }
        ui.add_space(10.0);

        let tester_snapshot: Option<([i16; 6], [bool; 15], String, &'static str)> =
            self.tester.as_ref().map(|gamepad| {
                let axes: [i16; 6] = std::array::from_fn(|i| gamepad.axis(i as i32));
                let buttons: [bool; 15] = std::array::from_fn(|i| gamepad.button(i as i32));
                (axes, buttons, gamepad.name(), gamepad.gamepad_type())
            });

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "Live input");
            match &tester_snapshot {
                None => {
                    ui.label(
                        RichText::new(
                            "No gamepad is being tested. Press Test on a gamepad above — start capture first to create the virtual gamepad.",
                        )
                        .size(12.0)
                        .color(TEXT_DIM),
                    );
                }
                Some((axes, buttons, name, kind)) => {
                    ui.label(
                        RichText::new(format!("{name} — {kind}"))
                            .size(12.5)
                            .color(TEXT),
                    );
                    ui.add_space(2.0);
                    for (index, axis_name) in crate::sdl::AXIS_NAMES.iter().enumerate() {
                        widgets::axis_bar(ui, axis_name, axes[index], index < 4);
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for (index, button_name) in crate::sdl::BUTTON_NAMES.iter().enumerate() {
                            let pressed = buttons[index];
                            let fill = if pressed {
                                ACCENT_SOFT
                            } else {
                                widgets::BG_INSET
                            };
                            let stroke = if pressed {
                                Stroke::new(1.0, ACCENT)
                            } else {
                                Stroke::new(1.0, BORDER)
                            };
                            egui::Frame::default()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(6)
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(*button_name)
                                            .size(11.0)
                                            .monospace()
                                            .color(if pressed { TEXT } else { TEXT_DIM }),
                                    );
                                });
                        }
                    });
                }
            }
        });
    }

    // ----- Logs & diagnostics -----------------------------------------------------

    fn diagnostics_text(&self) -> String {
        let mut out = String::new();
        let (profile_name, profile_path) = self
            .profiles
            .get(self.active_profile)
            .map(|(path, profile)| (profile.name.clone(), path.display().to_string()))
            .unwrap_or_else(|| ("?".to_string(), "?".to_string()));
        let _ = writeln!(out, "WuWa Bridge diagnostics");
        let _ = writeln!(out, "profile: {profile_name} ({profile_path})");
        let _ = writeln!(
            out,
            "gamepad backend ({}): {}",
            platform::GAMEPAD_BACKEND,
            match platform::gamepad_backend_status() {
                Ok(()) => "ready".to_string(),
                Err(err) => format!("NOT ready ({err})"),
            }
        );
        let candidates = devices::capture_candidates(&self.devices);
        let _ = writeln!(
            out,
            "input devices: {} discovered, {} keyboard/mouse/touchpad candidate(s), {} readable",
            self.devices.len(),
            candidates.len(),
            candidates.iter().filter(|d| d.readable).count()
        );
        if let Some(id) = self
            .capture
            .as_ref()
            .and_then(|s| s.shared().gamepad_identity())
        {
            let _ = writeln!(out, "  virtual gamepad: {}", id.label);
        }
        let capture = match &self.capture {
            Some(session) => format!(
                "running, {} Hz measured, {} ticks, grabbed: {}",
                session.shared().measured_hz(),
                session.shared().ticks(),
                session.shared().grabbed_devices().join(", ")
            ),
            None => "stopped".to_string(),
        };
        let _ = writeln!(
            out,
            "capture: {capture} (configured tick {} Hz)",
            self.tick_hz
        );
        let _ = writeln!(out, "scrcpy: {}", tool_summary(&self.scrcpy_info));
        let _ = writeln!(
            out,
            "scrcpy process: {}",
            if self.scrcpy.is_some() {
                "running"
            } else {
                "stopped"
            }
        );
        let _ = writeln!(
            out,
            "sdl: {}",
            match &self.sdl_error {
                Some(err) => format!("initialisation failed: {err}"),
                None => format!("{} joystick(s)", self.sdl_list.len()),
            }
        );
        for joystick in &self.sdl_list {
            let _ = writeln!(
                out,
                "  - {} | id {} | guid {} | is_gamepad={} | type {} | name {}",
                joystick.name,
                joystick.id,
                joystick.guid,
                joystick.is_gamepad,
                joystick.gamepad_type,
                joystick.gamepad_name
            );
        }
        let _ = writeln!(out, "adb: {}", tool_summary(&self.adb_info));
        let _ = writeln!(
            out,
            "android devices: {}",
            if self.adb_devices.is_empty() {
                "none".to_string()
            } else {
                self.adb_devices
                    .iter()
                    .map(|d| format!("{} {} ({})", d.serial, d.model, d.state))
                    .collect::<Vec<_>>()
                    .join("; ")
            }
        );
        out
    }

    pub(crate) fn page_logs(&mut self, ui: &mut Ui) {
        widgets::page_header(
            ui,
            "Logs & Diagnostics",
            "Everything the app reports, plus an environment snapshot. Copy either one into a bug report.",
        );

        let diag = self.diagnostics_text();
        let mut copy_diag = false;
        let mut copy_log = false;
        let mut clear_log = false;
        let copied = self.copy_flash.is_some();

        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::section_title(ui, "Diagnostics");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Copy diagnostics").clicked() {
                        copy_diag = true;
                    }
                    if copied {
                        ui.label(RichText::new("Copied to clipboard").size(11.5).color(OK));
                    }
                });
            });
            ui.add(
                egui::Label::new(
                    RichText::new(diag.trim_end())
                        .monospace()
                        .size(11.5)
                        .color(TEXT_DIM),
                )
                .selectable(true),
            );
        });
        ui.add_space(8.0);

        let lines = self.log.lines();
        let log_text = lines.join("\n");
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::section_title(ui, "Application log");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Copy log").clicked() {
                        copy_log = true;
                    }
                    if ui.button("Clear").clicked() {
                        clear_log = true;
                    }
                    ui.label(
                        RichText::new(format!("{} lines", lines.len()))
                            .size(11.5)
                            .color(TEXT_FAINT),
                    );
                });
            });
            egui::Frame::default()
                .fill(widgets::BG_INSET)
                .corner_radius(8)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("log_scroll")
                        .auto_shrink([false, false])
                        .max_height(360.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for line in &lines {
                                let lower = line.to_lowercase();
                                let color = if lower.contains("failed")
                                    || lower.contains("error")
                                    || lower.contains("unavailable")
                                    || lower.contains("cannot")
                                    || lower.contains("could not")
                                {
                                    ERR
                                } else if lower.contains("started")
                                    || lower.contains("saved")
                                    || lower.contains("created")
                                    || lower.contains("detected")
                                    || lower.contains("bound ")
                                {
                                    OK
                                } else if lower.contains("stopped")
                                    || lower.contains("released")
                                    || lower.contains("reset ")
                                {
                                    WARN
                                } else {
                                    TEXT_DIM
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(line).monospace().size(11.5).color(color),
                                    )
                                    .selectable(true),
                                );
                            }
                        });
                });
        });

        if copy_diag {
            ui.ctx().copy_text(diag);
            self.copy_flash = Some(Instant::now());
        }
        if copy_log {
            ui.ctx().copy_text(log_text);
            self.copy_flash = Some(Instant::now());
        }
        if clear_log {
            self.log.clear();
            self.log.push("log cleared");
        }
    }
}
