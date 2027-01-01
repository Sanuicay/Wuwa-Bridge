//! Windows input capture backend: low-level keyboard/mouse hooks (`WH_KEYBOARD_LL`,
//! `WH_MOUSE_LL`) plus Raw Input (`WM_INPUT`, `RIDEV_INPUTSINK`) for unaccelerated
//! mouse motion.

use std::cell::RefCell;
use std::collections::HashSet;
use std::mem::size_of;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEMOUSE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetMessageW, PostThreadMessageW, RegisterClassW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, LLKHF_EXTENDED, LLKHF_INJECTED,
    LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_INPUT, WM_KEYDOWN,
    WM_KEYUP, WM_MOUSEMOVE, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSW,
};

use super::backend::{InputBackend, PollOutcome};
use super::win_translate::{mouse_message_events, AbsMouseTracker, PassThrough, WheelAccumulator};
use crate::devices::{PSEUDO_KEYBOARD_PATH, PSEUDO_MOUSE_PATH};
use crate::keys::{from_win_key, Key, RawEvent};

const HID_USAGE_PAGE_GENERIC: u16 = 0x01;
const HID_USAGE_GENERIC_MOUSE: u16 = 0x02;

struct HookState {
    tx: Sender<RawEvent>,
    block_kbd: Arc<AtomicBool>,
    block_mouse: Arc<AtomicBool>,
    pass: PassThrough,
    wheel: WheelAccumulator,
    abs_mouse: AbsMouseTracker,
    last_raw_input: Option<Instant>,
    keys_down: HashSet<Key>,
    mouse_scratch: Vec<RawEvent>,
}

thread_local! {
    static HOOK_STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

pub(crate) struct WinHookBackend {
    rx: Receiver<RawEvent>,
    block_kbd: Arc<AtomicBool>,
    block_mouse: Arc<AtomicBool>,
    want_kbd: bool,
    want_mouse: bool,
    labels: Vec<String>,
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

impl WinHookBackend {
    pub(crate) fn open(device_paths: &[PathBuf]) -> Result<Self, String> {
        let mut want_kbd = false;
        let mut want_mouse = false;
        for path in device_paths {
            match path.to_str() {
                Some(PSEUDO_KEYBOARD_PATH) => want_kbd = true,
                Some(PSEUDO_MOUSE_PATH) => want_mouse = true,
                _ => {
                    return Err(format!("unknown Windows input device {}", path.display()));
                }
            }
        }

        let mut labels = Vec::new();
        if want_kbd {
            labels.push("All keyboards".to_string());
        }
        if want_mouse {
            labels.push("All mice and touchpads".to_string());
        }

        let block_kbd = Arc::new(AtomicBool::new(false));
        let block_mouse = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<RawEvent>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, String>>();

        let bk = Arc::clone(&block_kbd);
        let bm = Arc::clone(&block_mouse);
        let join = thread::Builder::new()
            .name("wuwa-input-hook".to_string())
            .spawn(move || {
                hook_thread(want_kbd, want_mouse, tx, bk, bm, ready_tx);
            })
            .map_err(|e| format!("cannot start Windows input hook thread: {e}"))?;

        let thread_id = match ready_rx.recv() {
            Ok(Ok(id)) => id,
            Ok(Err(err)) => {
                let _ = join.join();
                return Err(err);
            }
            Err(_) => {
                let _ = join.join();
                return Err("Windows input hook thread exited before initialization".to_string());
            }
        };

        Ok(Self {
            rx,
            block_kbd,
            block_mouse,
            want_kbd,
            want_mouse,
            labels,
            thread_id,
            join: Some(join),
        })
    }
}

impl InputBackend for WinHookBackend {
    fn labels(&self) -> Vec<String> {
        self.labels.clone()
    }

    fn grab_all(&mut self) -> Result<(), String> {
        if self.want_kbd {
            self.block_kbd.store(true, Ordering::SeqCst);
        }
        if self.want_mouse {
            self.block_mouse.store(true, Ordering::SeqCst);
        }
        Ok(())
    }

    fn ungrab_all(&mut self) {
        self.block_kbd.store(false, Ordering::SeqCst);
        self.block_mouse.store(false, Ordering::SeqCst);
    }

    fn poll(&mut self, out: &mut Vec<RawEvent>) -> PollOutcome {
        loop {
            match self.rx.try_recv() {
                Ok(ev) => out.push(ev),
                Err(TryRecvError::Empty) => return PollOutcome { lost: Vec::new() },
                Err(TryRecvError::Disconnected) => {
                    let lost = std::mem::take(&mut self.labels);
                    return PollOutcome { lost };
                }
            }
        }
    }
}

impl Drop for WinHookBackend {
    fn drop(&mut self) {
        self.ungrab_all();
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn hook_thread(
    want_kbd: bool,
    want_mouse: bool,
    tx: Sender<RawEvent>,
    block_kbd: Arc<AtomicBool>,
    block_mouse: Arc<AtomicBool>,
    ready_tx: Sender<Result<u32, String>>,
) {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let thread_id = GetCurrentThreadId();
        let hinstance: HINSTANCE = GetModuleHandleW(null());

        let class_name = to_wide("WuWaBridgeRawInputWnd");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        );
        if hwnd.is_null() {
            let _ = ready_tx.send(Err(
                "CreateWindowExW failed for Raw Input window".to_string()
            ));
            return;
        }

        if want_mouse {
            let rid = RAWINPUTDEVICE {
                usUsagePage: HID_USAGE_PAGE_GENERIC,
                usUsage: HID_USAGE_GENERIC_MOUSE,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            };
            if RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
                let _ = DestroyWindow(hwnd);
                let _ = ready_tx.send(Err("RegisterRawInputDevices failed for mouse".to_string()));
                return;
            }
        }

        HOOK_STATE.with(|slot| {
            *slot.borrow_mut() = Some(HookState {
                tx,
                block_kbd,
                block_mouse,
                pass: PassThrough::default(),
                wheel: WheelAccumulator::default(),
                abs_mouse: AbsMouseTracker::default(),
                last_raw_input: None,
                keys_down: HashSet::new(),
                mouse_scratch: Vec::with_capacity(8),
            });
        });

        let kbd_hook: HHOOK = if want_kbd {
            let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hinstance, 0);
            if h.is_null() {
                if want_mouse {
                    unregister_mouse_raw_input();
                }
                HOOK_STATE.with(|slot| *slot.borrow_mut() = None);
                let _ = DestroyWindow(hwnd);
                let _ = ready_tx.send(Err("SetWindowsHookExW(WH_KEYBOARD_LL) failed".to_string()));
                return;
            }
            h
        } else {
            null_mut()
        };

        let mouse_hook: HHOOK = if want_mouse {
            let h = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinstance, 0);
            if h.is_null() {
                if !kbd_hook.is_null() {
                    let _ = UnhookWindowsHookEx(kbd_hook);
                }
                unregister_mouse_raw_input();
                HOOK_STATE.with(|slot| *slot.borrow_mut() = None);
                let _ = DestroyWindow(hwnd);
                let _ = ready_tx.send(Err("SetWindowsHookExW(WH_MOUSE_LL) failed".to_string()));
                return;
            }
            h
        } else {
            null_mut()
        };

        let _ = ready_tx.send(Ok(thread_id));

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !mouse_hook.is_null() {
            let _ = UnhookWindowsHookEx(mouse_hook);
        }
        if !kbd_hook.is_null() {
            let _ = UnhookWindowsHookEx(kbd_hook);
        }
        if want_mouse {
            unregister_mouse_raw_input();
        }
        HOOK_STATE.with(|slot| *slot.borrow_mut() = None);
        let _ = DestroyWindow(hwnd);
    }
}

unsafe fn unregister_mouse_raw_input() {
    let rid = RAWINPUTDEVICE {
        usUsagePage: HID_USAGE_PAGE_GENERIC,
        usUsage: HID_USAGE_GENERIC_MOUSE,
        dwFlags: RIDEV_REMOVE,
        hwndTarget: null_mut(),
    };
    let _ = RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32);
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(null_mut(), code, wparam, lparam);
    }
    let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
    if kb.flags & LLKHF_INJECTED != 0 {
        return CallNextHookEx(null_mut(), code, wparam, lparam);
    }
    let extended = kb.flags & LLKHF_EXTENDED != 0;
    let Some(key) = from_win_key(kb.scanCode as u16, kb.vkCode, extended) else {
        return CallNextHookEx(null_mut(), code, wparam, lparam);
    };
    let pressed = match wparam as u32 {
        WM_KEYDOWN | WM_SYSKEYDOWN => true,
        WM_KEYUP | WM_SYSKEYUP => false,
        _ => return CallNextHookEx(null_mut(), code, wparam, lparam),
    };

    let swallow = HOOK_STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else {
            return false;
        };
        if pressed {
            state.keys_down.insert(key);
        } else {
            state.keys_down.remove(&key);
        }
        let ctrl = state.keys_down.contains(&Key::KEY_LEFTCTRL)
            || state.keys_down.contains(&Key::KEY_RIGHTCTRL);
        let alt_in_set = state.keys_down.contains(&Key::KEY_LEFTALT)
            || state.keys_down.contains(&Key::KEY_RIGHTALT);
        let alt = alt_in_set || (kb.flags & LLKHF_ALTDOWN != 0);
        let shift = state.keys_down.contains(&Key::KEY_LEFTSHIFT)
            || state.keys_down.contains(&Key::KEY_RIGHTSHIFT);

        // Failsafe: release both block flags directly inside the hook thread
        // as soon as Ctrl+Alt+X (emergency) or Ctrl+Alt+P (pause while active)
        // is pressed, using either Left or Right Ctrl/Alt.
        let is_emergency = pressed && ctrl && alt && (key == Key::KEY_X || kb.vkCode == 0x58);
        let is_pause_while_blocking = pressed
            && ctrl
            && alt
            && (key == Key::KEY_P || kb.vkCode == 0x50)
            && (state.block_kbd.load(Ordering::Acquire)
                || state.block_mouse.load(Ordering::Acquire));

        if is_emergency || is_pause_while_blocking {
            state.block_kbd.store(false, Ordering::SeqCst);
            state.block_mouse.store(false, Ordering::SeqCst);
            if !alt_in_set {
                let _ = state.tx.send(RawEvent::key(Key::KEY_LEFTALT, 1));
            }
        }

        let _ = state
            .tx
            .send(RawEvent::key(key, if pressed { 1 } else { 0 }));
        let _ = state.tx.send(RawEvent::syn_report());

        // Never swallow Ctrl+Shift+Esc (Windows Task Manager) as an extra escape hatch.
        if ctrl && shift && key == Key::KEY_ESC {
            return false;
        }
        // Always swallow the chord key itself so P/X doesn't type into an app.
        if is_emergency || is_pause_while_blocking {
            return true;
        }

        let blocking = state.block_kbd.load(Ordering::Acquire);
        state.pass.should_swallow(key.0, pressed, blocking)
    });

    if swallow {
        1
    } else {
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(null_mut(), code, wparam, lparam);
    }
    let ms = &*(lparam as *const MSLLHOOKSTRUCT);
    if ms.flags & LLMHF_INJECTED != 0 {
        return CallNextHookEx(null_mut(), code, wparam, lparam);
    }
    let msg = wparam as u32;

    let swallow = HOOK_STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else {
            return false;
        };
        let blocking = state.block_mouse.load(Ordering::Acquire);
        if msg == WM_MOUSEMOVE {
            // Prefer unaccelerated Raw Input (WM_INPUT); if Raw Input has not
            // delivered motion recently (e.g. suppressed by a driver or touchpad),
            // fall back to the delta between the proposed hook position and the
            // frozen cursor position so camera look still works.
            if blocking {
                let raw_fresh = state
                    .last_raw_input
                    .map(|t| t.elapsed() < Duration::from_millis(100))
                    .unwrap_or(false);
                if !raw_fresh {
                    let mut cur = POINT { x: 0, y: 0 };
                    if GetCursorPos(&mut cur) != 0 {
                        let dx = ms.pt.x - cur.x;
                        let dy = ms.pt.y - cur.y;
                        if dx != 0 || dy != 0 {
                            let _ = state.tx.send(RawEvent::rel(RawEvent::REL_X, dx));
                            let _ = state.tx.send(RawEvent::rel(RawEvent::REL_Y, dy));
                            let _ = state.tx.send(RawEvent::syn_report());
                        }
                    }
                }
            }
            return blocking;
        }
        state.mouse_scratch.clear();
        mouse_message_events(
            msg,
            ms.mouseData,
            &mut state.wheel,
            &mut state.mouse_scratch,
        );
        let mut swallow = false;
        for ev in &state.mouse_scratch {
            let _ = state.tx.send(*ev);
            if ev.kind == crate::keys::EventKind::Key {
                let pressed = ev.value != 0;
                swallow |= state.pass.should_swallow(ev.code, pressed, blocking);
            } else if ev.kind == crate::keys::EventKind::Rel {
                swallow |= blocking;
            }
        }
        swallow
    });

    if swallow {
        1
    } else {
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_INPUT {
        handle_raw_input(lparam as HRAWINPUT);
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn handle_raw_input(hraw: HRAWINPUT) {
    let mut size: u32 = 0;
    let header_size = size_of::<RAWINPUTHEADER>() as u32;
    if GetRawInputData(hraw, RID_INPUT, null_mut(), &mut size, header_size) != 0 || size == 0 {
        return;
    }
    let mut raw: RAWINPUT = std::mem::zeroed();
    if size as usize > size_of::<RAWINPUT>() {
        return;
    }
    let got = GetRawInputData(
        hraw,
        RID_INPUT,
        &mut raw as *mut RAWINPUT as *mut _,
        &mut size,
        header_size,
    );
    if got == u32::MAX || raw.header.dwType != RIM_TYPEMOUSE {
        return;
    }
    let mouse = raw.data.mouse;
    let (dx, dy) = HOOK_STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else {
            return (0, 0);
        };
        let delta = if mouse.usFlags & MOUSE_MOVE_ABSOLUTE != 0 {
            state.abs_mouse.push(mouse.lLastX, mouse.lLastY)
        } else {
            (mouse.lLastX, mouse.lLastY)
        };
        if delta.0 != 0 || delta.1 != 0 {
            state.last_raw_input = Some(Instant::now());
            let _ = state.tx.send(RawEvent::rel(RawEvent::REL_X, delta.0));
            let _ = state.tx.send(RawEvent::rel(RawEvent::REL_Y, delta.1));
            let _ = state.tx.send(RawEvent::syn_report());
        }
        delta
    });
    let _ = (dx, dy);
}
