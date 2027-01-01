//! Platform input capture backend trait and dispatch.

use std::path::PathBuf;

use crate::keys::RawEvent;

/// Result of a single non-blocking poll across all open input devices.
pub(crate) struct PollOutcome {
    /// Labels of devices that disappeared (disconnected) during this poll.
    pub lost: Vec<String>,
}

/// Platform-specific input capture backend (evdev on Linux, LL hooks + Raw Input on Windows).
pub(crate) trait InputBackend: Send {
    /// Labels of the devices still open, e.g. `event4 (AT keyboard)` or `All keyboards`.
    fn labels(&self) -> Vec<String>;

    /// Grab every device; on error nothing stays grabbed.
    fn grab_all(&mut self) -> Result<(), String>;

    /// Release any active grabs.
    fn ungrab_all(&mut self);

    /// Drain queued events without blocking, in arrival order.
    fn poll(&mut self, out: &mut Vec<RawEvent>) -> PollOutcome;
}

/// Opens all selected paths without grabbing. Fails without leaving anything open.
pub(crate) fn open_backend(paths: &[PathBuf]) -> Result<Box<dyn InputBackend>, String> {
    #[cfg(target_os = "linux")]
    {
        super::linux::EvdevBackend::open(paths).map(|b| Box::new(b) as Box<dyn InputBackend>)
    }
    #[cfg(windows)]
    {
        super::windows::WinHookBackend::open(paths).map(|b| Box::new(b) as Box<dyn InputBackend>)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = paths;
        Err("unsupported operating system for input capture".to_string())
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use super::*;

    pub(crate) struct FakeBackend {
        pub queue: Arc<Mutex<VecDeque<RawEvent>>>,
        pub grabbed: Arc<AtomicBool>,
        pub labels: Vec<String>,
        pub polls: usize,
        pub lose_all_after: Option<usize>,
    }

    impl FakeBackend {
        pub(crate) fn new(
            queue: Arc<Mutex<VecDeque<RawEvent>>>,
            grabbed: Arc<AtomicBool>,
            labels: Vec<String>,
            lose_all_after: Option<usize>,
        ) -> Self {
            Self {
                queue,
                grabbed,
                labels,
                polls: 0,
                lose_all_after,
            }
        }
    }

    impl InputBackend for FakeBackend {
        fn labels(&self) -> Vec<String> {
            self.labels.clone()
        }

        fn grab_all(&mut self) -> Result<(), String> {
            self.grabbed.store(true, Ordering::SeqCst);
            Ok(())
        }

        fn ungrab_all(&mut self) {
            self.grabbed.store(false, Ordering::SeqCst);
        }

        fn poll(&mut self, out: &mut Vec<RawEvent>) -> PollOutcome {
            if let Some(after) = self.lose_all_after {
                if self.polls >= after {
                    let lost = std::mem::take(&mut self.labels);
                    return PollOutcome { lost };
                }
            }
            self.polls += 1;
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            out.extend(q.drain(..));
            PollOutcome { lost: Vec::new() }
        }
    }
}
