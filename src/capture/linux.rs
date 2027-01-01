//! Linux evdev input capture backend (`EVIOCGRAB`).

use std::io;
use std::path::{Path, PathBuf};

use evdev::{Device, EventType, InputEvent};

use super::backend::{InputBackend, PollOutcome};
use crate::keys::{EventKind, RawEvent};
use crate::platform;

struct BoundDevice {
    device: Device,
    path: PathBuf,
    label: String,
    grabbed: bool,
}

impl BoundDevice {
    fn label_for(device: &Device, path: &Path) -> String {
        let name = device.name().unwrap_or("unknown input device");
        let node = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        format!("{node} ({name})")
    }
}

pub(crate) struct EvdevBackend {
    devices: Vec<BoundDevice>,
}

impl EvdevBackend {
    pub(crate) fn open(device_paths: &[PathBuf]) -> Result<Self, String> {
        let mut devices = Vec::with_capacity(device_paths.len());
        for path in device_paths {
            let device = Device::open(path).map_err(|e| {
                format!(
                    "cannot open {}: {e}. If this is a permission error see {} \
                     (input device permissions).",
                    path.display(),
                    platform::SETUP_DOC
                )
            })?;
            let _ = device.set_nonblocking(true);
            let label = BoundDevice::label_for(&device, path);
            devices.push(BoundDevice {
                device,
                path: path.clone(),
                label,
                grabbed: false,
            });
        }
        Ok(Self { devices })
    }
}

impl InputBackend for EvdevBackend {
    fn labels(&self) -> Vec<String> {
        self.devices.iter().map(|d| d.label.clone()).collect()
    }

    fn grab_all(&mut self) -> Result<(), String> {
        for index in 0..self.devices.len() {
            if self.devices[index].grabbed {
                continue;
            }
            if let Err(err) = self.devices[index].device.grab() {
                for previous in &mut self.devices {
                    if previous.grabbed {
                        let _ = previous.device.ungrab();
                        previous.grabbed = false;
                    }
                }
                return Err(format!(
                    "cannot grab {} ({}): {err}",
                    self.devices[index].label,
                    self.devices[index].path.display()
                ));
            }
            self.devices[index].grabbed = true;
        }
        Ok(())
    }

    fn ungrab_all(&mut self) {
        for device in &mut self.devices {
            if device.grabbed {
                let _ = device.device.ungrab();
                device.grabbed = false;
            }
        }
    }

    fn poll(&mut self, out: &mut Vec<RawEvent>) -> PollOutcome {
        let mut lost = Vec::new();
        let mut index = 0;
        while index < self.devices.len() {
            let mut disconnected = false;
            match self.devices[index].device.fetch_events() {
                Ok(events) => {
                    for event in events {
                        if let Some(raw) = to_raw(&event) {
                            out.push(raw);
                        }
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => {
                    disconnected = true;
                }
            }
            if disconnected {
                let mut removed = self.devices.remove(index);
                if removed.grabbed {
                    let _ = removed.device.ungrab();
                }
                lost.push(removed.label);
            } else {
                index += 1;
            }
        }
        PollOutcome { lost }
    }
}

impl Drop for EvdevBackend {
    fn drop(&mut self) {
        self.ungrab_all();
    }
}

fn to_raw(event: &InputEvent) -> Option<RawEvent> {
    let kind = match event.event_type() {
        EventType::KEY => EventKind::Key,
        EventType::RELATIVE => EventKind::Rel,
        EventType::ABSOLUTE => EventKind::Abs,
        EventType::SYNCHRONIZATION => EventKind::Syn,
        _ => return None,
    };
    Some(RawEvent {
        kind,
        code: event.code(),
        value: event.value(),
    })
}
