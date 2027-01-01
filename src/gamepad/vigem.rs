//! Virtual Xbox 360 gamepad exposed to Windows through ViGEmBus.

use std::io;

use vigem_client::{Client, Error as VigemError, TargetId, XButtons, XGamepad, Xbox360Wired};

use super::{xusb_report, GamepadIdentity, GamepadState, PRODUCT_ID, VENDOR_ID};
use crate::platform;

pub(crate) fn vigem_error_message(err: &VigemError) -> String {
    match err {
        VigemError::BusNotFound => format!(
            "ViGEmBus driver not installed - install ViGEmBus 1.22.0 (see {})",
            platform::SETUP_DOC
        ),
        other => format!("ViGEmBus error: {other:?}"),
    }
}

fn to_io_err(err: VigemError) -> io::Error {
    io::Error::other(vigem_error_message(&err))
}

/// Owns the ViGEmBus virtual Xbox 360 controller. Dropping it releases all
/// inputs and unplugs the controller.
pub struct VirtualGamepad {
    target: Xbox360Wired<Client>,
    last: GamepadState,
}

impl VirtualGamepad {
    pub fn create() -> io::Result<Self> {
        let client = Client::connect().map_err(to_io_err)?;
        // Use WuWa Bridge's dedicated VID/PID (0x1209:0x5757) instead of generic
        // Microsoft 0x045E:0x028E so scrcpy can filter exclusively to our virtual
        // pad (via SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT) even when another
        // physical Xbox controller or wireless dongle is plugged in.
        let mut target = Xbox360Wired::new(
            client,
            TargetId {
                vendor: VENDOR_ID,
                product: PRODUCT_ID,
            },
        );
        target.plugin().map_err(to_io_err)?;
        target.wait_ready().map_err(to_io_err)?;
        Ok(Self {
            target,
            last: GamepadState::neutral(),
        })
    }

    pub fn identity(&self) -> GamepadIdentity {
        GamepadIdentity {
            label: "ViGEm Xbox 360 controller".to_string(),
            vendor: VENDOR_ID,
            product: PRODUCT_ID,
        }
    }

    pub fn apply(&mut self, state: &GamepadState) -> io::Result<()> {
        let mut next = *state;
        next.sanitize();
        if next == self.last {
            return Ok(());
        }
        let r = xusb_report(&next);
        let pad = XGamepad {
            buttons: XButtons { raw: r.buttons },
            left_trigger: r.left_trigger,
            right_trigger: r.right_trigger,
            thumb_lx: r.thumb_lx,
            thumb_ly: r.thumb_ly,
            thumb_rx: r.thumb_rx,
            thumb_ry: r.thumb_ry,
        };
        self.target.update(&pad).map_err(to_io_err)?;
        self.last = next;
        Ok(())
    }

    pub fn release_all(&mut self) -> io::Result<()> {
        self.apply(&GamepadState::neutral())
    }

    pub fn last_state(&self) -> &GamepadState {
        &self.last
    }
}

impl Drop for VirtualGamepad {
    fn drop(&mut self) {
        let _ = self.release_all();
        let _ = self.target.unplug();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bus_not_found_message_points_to_setup_doc() {
        let msg = vigem_error_message(&VigemError::BusNotFound);
        assert!(msg.contains("ViGEmBus"), "{msg}");
        assert!(msg.contains("docs/WINDOWS_SETUP.md"), "{msg}");
    }
}
