//! Session-only shortcuts for the panel. Install and remove on the HWND's thread.
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::mpsc,
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, RegisterHotKey, SendInput, UnregisterHotKey, INPUT, INPUT_0,
            INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
            MOD_SHIFT, MOD_WIN, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, PeekMessageW, PostMessageW, PostThreadMessageW,
            SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
            PM_NOREMOVE, WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN,
            WM_SYSKEYUP,
        },
    },
};

pub const TOGGLE: u32 = WM_APP + 37;
const ALT_ID: i32 = 0x4C01;
const WIN_ID: i32 = 0x4C02;
const V: u32 = b'V' as u32;

thread_local! {
    // The UI thread owns this worker only if the shell reserved Win+V.
    static WORKER: RefCell<Option<(u32, JoinHandle<()>)>> = const { RefCell::new(None) };
    // Only accessed on the worker's message-pump thread.
    static TARGET: Cell<HWND> = const { Cell::new(null_mut()) };
    static HELD: Cell<bool> = const { Cell::new(false) };
}

/// The first field is empty if both alternative shortcuts are taken.
/// The second is true if the requested Win+V binding was installed.
pub fn install(hwnd: HWND, win_v: bool) -> (String, bool) {
    if hwnd.is_null() {
        return (String::new(), false);
    }
    uninstall(hwnd);
    let fallback = [(MOD_ALT, "Ctrl+Alt+V"), (MOD_SHIFT, "Ctrl+Shift+V")]
        .into_iter()
        .find_map(|(modifier, label)| {
            let flags = MOD_NOREPEAT | MOD_CONTROL | modifier;
            (unsafe { RegisterHotKey(hwnd, ALT_ID, flags, V) } != 0).then_some(label)
        })
        .unwrap_or_default();
    let enabled = win_v
        && (unsafe { RegisterHotKey(hwnd, WIN_ID, MOD_WIN | MOD_NOREPEAT, V) } != 0
            || start_worker(hwnd));
    (fallback.to_owned(), enabled)
}

pub fn uninstall(hwnd: HWND) {
    if !hwnd.is_null() {
        unsafe {
            UnregisterHotKey(hwnd, ALT_ID);
            UnregisterHotKey(hwnd, WIN_ID);
        }
    }
    let worker = WORKER.with(|slot| slot.take());
    if let Some((id, thread)) = worker {
        if !thread.is_finished() && unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) } != 0 {
            let _ = thread.join();
        }
    }
}

fn start_worker(hwnd: HWND) -> bool {
    // A Win32 window handle may be used cross-thread for PostMessage.
    let target = hwnd as usize;
    let (tx, rx) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("LentaClip Win+V".into())
        .spawn(move || unsafe {
            TARGET.set(target as HWND);
            let mut msg: MSG = zeroed();
            // Ensure the exit message can be posted as soon as the worker reports ready.
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_v), GetModuleHandleW(null()), 0);
            if hook.is_null() {
                return;
            }
            if tx.send(GetCurrentThreadId()).is_ok() {
                // No windows on this thread. GetMessage delivers the callbacks itself.
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
            }
            UnhookWindowsHookEx(hook);
        });
    let Ok(worker) = worker else { return false };
    let Ok(id) = rx.recv() else {
        let _ = worker.join();
        return false;
    };
    WORKER.with(|slot| slot.replace(Some((id, worker))));
    true
}

unsafe extern "system" fn on_v(code: i32, msg: WPARAM, data: LPARAM) -> LRESULT {
    if code == 0 && data != 0 {
        // HC_ACTION supplies a KBDLLHOOKSTRUCT valid only during this call.
        let event = unsafe { &*(data as *const KBDLLHOOKSTRUCT) };
        if event.vkCode == V && event.flags & LLKHF_INJECTED == 0 {
            match msg as u32 {
                WM_KEYUP | WM_SYSKEYUP if HELD.replace(false) => return 1,
                WM_KEYDOWN | WM_SYSKEYDOWN if exact_chord() => {
                    if HELD.get() {
                        return 1; // no toggling on key repeat
                    }
                    if unsafe { PostMessageW(TARGET.get(), TOGGLE, 0, 0) } != 0 {
                        HELD.set(true);
                        mask_start_menu();
                        return 1;
                    }
                }
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, msg, data) }
}

fn exact_chord() -> bool {
    // Query only modifiers already held when V arrives.
    let down = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) < 0 };
    (down(VK_LWIN) || down(VK_RWIN)) && !down(VK_MENU) && !down(VK_SHIFT) && !down(VK_CONTROL)
}

fn mask_start_menu() {
    // Suppressing V would otherwise make Win look like a lone Start-menu press.
    // 0xE8 is an unassigned virtual key and generates no text.
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0xE8,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let pair = [key(0), key(KEYEVENTF_KEYUP)];
    unsafe { SendInput(2, pair.as_ptr(), size_of::<INPUT>() as i32) };
}
