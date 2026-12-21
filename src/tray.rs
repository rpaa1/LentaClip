//! The same process-lifetime icon is used by the panel and the notification area.
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
            NOTIFYICONDATAW,
        },
        WindowsAndMessaging::{
            CreateIconFromResourceEx, LoadIconW, HICON, IDI_APPLICATION, WM_APP,
        },
    },
};

pub const TRAY: u32 = WM_APP + 50;
const ID: u32 = 1;
const ICO: &[u8] = include_bytes!("../lenta.ico");

// The executable's icon resource is optional in development builds. Read the
// 32 px image from the same multi-resolution ICO in both builds.
fn icon_data(ico: &[u8]) -> Option<&[u8]> {
    if ico.get(..4)? != [0, 0, 1, 0] {
        return None;
    }
    let count = u16::from_le_bytes(ico.get(4..6)?.try_into().ok()?) as usize;
    let entry = ico
        .get(6..6 + count * 16)?
        .chunks_exact(16)
        .find(|e| (e[0], e[1]) == (32, 32))?;
    let size = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
    let pos = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
    ico.get(pos..pos.checked_add(size)?)
        .filter(|bytes| bytes.len() >= 40)
}

fn load() -> HICON {
    if let Some(dib) = icon_data(ICO) {
        // CreateIconFromResourceEx requires DWORD-aligned data. An ICO entry
        // is not necessarily aligned even when the whole file is aligned.
        let mut words = vec![0u32; dib.len().div_ceil(4)];
        let image = unsafe {
            let bytes = words.as_mut_ptr().cast::<u8>();
            std::ptr::copy_nonoverlapping(dib.as_ptr(), bytes, dib.len());
            CreateIconFromResourceEx(bytes, dib.len() as u32, 1, 0x0003_0000, 32, 32, 0)
        };
        if !image.is_null() {
            return image;
        }
    }
    unsafe { LoadIconW(null_mut(), IDI_APPLICATION) }
}

/// Borrowed by the window class, the window itself and the tray. Do not destroy
/// it on WM_DESTROY, as the class may be reused by a later panel.
pub fn icon() -> HICON {
    static ICON: OnceLock<usize> = OnceLock::new();
    *ICON.get_or_init(|| load() as usize) as HICON
}

fn identity(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ID,
        ..unsafe { zeroed() }
    }
}

fn data(hwnd: HWND, paused: bool) -> NOTIFYICONDATAW {
    let label = if paused {
        "Лента • Сбор истории приостановлен"
    } else {
        "Лента • Буфер обмена"
    };
    let mut tip = [0u16; 128];
    for (dst, ch) in tip[..127].iter_mut().zip(label.encode_utf16()) {
        *dst = ch;
    }
    NOTIFYICONDATAW {
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: icon(),
        szTip: tip,
        ..identity(hwnd)
    }
}

pub fn add(hwnd: HWND, paused: bool) {
    // Keep the default callback protocol: lParam is the unmodified mouse
    // message (WM_LBUTTONUP / WM_RBUTTONUP), wParam is the icon ID.
    let entry = data(hwnd, paused);
    unsafe {
        if Shell_NotifyIconW(NIM_ADD, &entry) == 0 {
            Shell_NotifyIconW(NIM_MODIFY, &entry);
        }
    }
}

pub fn update(hwnd: HWND, paused: bool) {
    let entry = data(hwnd, paused);
    unsafe {
        if Shell_NotifyIconW(NIM_MODIFY, &entry) == 0 {
            Shell_NotifyIconW(NIM_ADD, &entry);
        }
    }
}

pub fn remove(hwnd: HWND) {
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &identity(hwnd));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_icon_is_a_32px_color_dib_with_mask() {
        let dib = icon_data(ICO).unwrap();
        assert_eq!(&dib[0..4], &40u32.to_le_bytes());
        assert_eq!(&dib[4..8], &32u32.to_le_bytes());
        assert_eq!(&dib[8..12], &64u32.to_le_bytes());
        assert_eq!(&dib[14..16], &32u16.to_le_bytes());
        assert_eq!(dib.len(), 40 + 32 * 32 * 4 + 32 * 4);
        assert_eq!(icon_data(&ICO[..6]), None);
    }
}
