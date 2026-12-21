//! Windows clipboard I/O. No persistence or foreground-window changes here.
use std::{mem::size_of, ptr, sync::OnceLock};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GlobalFree, HGLOBAL, HWND},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner,
            GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
            RegisterClipboardFormatW, SetClipboardData,
        },
        Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT},
        Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT},
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
            KEYEVENTF_KEYUP, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::GetWindowThreadProcessId,
    },
};

const MIB: usize = 1024 * 1024;
const TEXT_MAX: usize = 2 * MIB;
const RICH_MAX: usize = 4 * MIB;
const DIB_MAX: usize = 32 * MIB;
const DROP_MAX: usize = 4 * MIB;
const FILE_COUNT_MAX: usize = 2048;
const DROP_HEADER: usize = 20;
const KEY_V: u16 = b'V' as u16;

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Payload {
    pub text: String,
    pub html: Vec<u8>,
    pub rtf: Vec<u8>,
    pub dib: Vec<u8>,
    pub files: Vec<String>,
}

struct Formats {
    exclude: u32,
    ignore: u32,
    history: u32,
    cloud: u32,
    html: u32,
    rtf: u32,
}

fn formats() -> &'static Formats {
    fn register(name: &str) -> u32 {
        let name: Vec<_> = name.encode_utf16().chain([0]).collect();
        unsafe { RegisterClipboardFormatW(name.as_ptr()) }
    }
    static IDS: OnceLock<Formats> = OnceLock::new();
    IDS.get_or_init(|| Formats {
        exclude: register("ExcludeClipboardContentFromMonitorProcessing"),
        ignore: register("Clipboard Viewer Ignore"),
        history: register("CanIncludeInClipboardHistory"),
        cloud: register("CanUploadToCloudClipboard"),
        html: register("HTML Format"),
        rtf: register("Rich Text Format"),
    })
}

pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn source_exe() -> String {
    let mut pid = 0;
    unsafe {
        let hwnd = GetClipboardOwner();
        if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == 0 {
            return String::new();
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return String::new();
        }
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 || len as usize > path.len() {
            return String::new();
        }
        String::from_utf16_lossy(&path[..len as usize])
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    }
}

pub fn sensitive_source(exe: &str) -> bool {
    let file = exe
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let stem = file.strip_suffix(".exe").unwrap_or(&file);
    [
        "1password",
        "bitwarden",
        "keepass",
        "keepassxc",
        "dashlane",
        "lastpass",
        "proton pass",
        "protonpass",
        "enpass",
        "nordpass",
        "roboform",
        "keeperpasswordmanager",
        "keeper desktop",
        "keeperdesktop",
        "passbolt",
        "passwordsafe",
        "sticky password",
        "buttercup",
        "safeincloud",
        "authy",
        "kaspersky password manager",
        "avast passwords",
        "psono",
        "zoho vault",
        "applepasswords",
        "icloudpasswords",
        "icloud passwords",
        "remembear",
    ]
    .iter()
    .any(|prefix| stem.starts_with(*prefix))
        || matches!(
            stem,
            "kpm" | "kpmui" | "pwsafe" | "rfwin" | "passwords" | "keeper" | "spmgr"
        )
}

struct Open;
impl Open {
    fn try_now(owner: HWND) -> Option<Self> {
        (unsafe { OpenClipboard(owner) } != 0).then(|| Self)
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

fn available(fmt: u32) -> bool {
    fmt != 0 && unsafe { IsClipboardFormatAvailable(fmt) != 0 }
}

/// Only global-memory formats are passed here. Never retain a system pointer or
/// read past its allocation, even if the advertised length or terminator is bad.
fn get_bytes(_open: &Open, fmt: u32, limit: usize) -> Option<Vec<u8>> {
    if !available(fmt) {
        return None;
    }
    unsafe {
        let handle = GetClipboardData(fmt);
        if handle.is_null() {
            return None;
        }
        let size = GlobalSize(handle);
        if size == 0 || size > limit {
            return None;
        }
        let ptr = GlobalLock(handle).cast::<u8>();
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        GlobalUnlock(handle);
        Some(bytes)
    }
}

fn dword(bytes: &[u8], index: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(index..index + 4)?.try_into().ok()?,
    ))
}

fn excluded(open: &Open) -> bool {
    let f = formats();
    if [f.exclude, f.ignore, f.history, f.cloud].contains(&0)
        || available(f.exclude)
        || available(f.ignore)
    {
        return true;
    }
    // Malformed flags and inaccessible delayed formats fail closed.
    [f.history, f.cloud].iter().any(|&fmt| {
        available(fmt) && get_bytes(open, fmt, 128).and_then(|v| dword(&v, 0)) != Some(1)
    })
}

fn unicode(bytes: &[u8]) -> Option<String> {
    let mut chars = Vec::new();
    for word in bytes.chunks_exact(2) {
        let value = u16::from_le_bytes([word[0], word[1]]);
        if value == 0 {
            return (!chars.is_empty()).then(|| String::from_utf16_lossy(&chars));
        }
        chars.push(value);
    }
    None
}

fn encode_text(s: &str) -> Option<Vec<u8>> {
    if s.is_empty() || s.len() > TEXT_MAX * 2 || s.contains('\0') {
        return None;
    }
    let bytes: Vec<_> = s
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    (bytes.len() <= TEXT_MAX).then_some(bytes)
}

/// CF_HDROP is a 20-byte DROPFILES header followed by a double-NUL-terminated
/// list. Decode the modern Unicode variant. Never inspect or access file paths.
fn decode_files(bytes: &[u8]) -> Option<Vec<String>> {
    let offset = dword(bytes, 0)? as usize;
    if offset < DROP_HEADER || offset % 2 != 0 || dword(bytes, 16)? == 0 {
        return None;
    }
    let mut files = Vec::new();
    let mut path = Vec::new();
    for word in bytes.get(offset..)?.chunks_exact(2) {
        let value = u16::from_le_bytes([word[0], word[1]]);
        if value != 0 {
            if path.len() >= 32767 {
                return None;
            }
            path.push(value);
        } else if path.is_empty() {
            return (!files.is_empty()).then_some(files);
        } else {
            if files.len() >= FILE_COUNT_MAX {
                return None;
            }
            files.push(String::from_utf16(&path).ok()?);
            path.clear();
        }
    }
    None
}

fn encode_files(files: &[String]) -> Option<Vec<u8>> {
    if files.is_empty() || files.len() > FILE_COUNT_MAX {
        return None;
    }
    let mut bytes = vec![0u8; DROP_HEADER];
    bytes[..4].copy_from_slice(&(DROP_HEADER as u32).to_le_bytes());
    bytes[16] = 1; // fWide
    for path in files {
        if path.is_empty()
            || path.len() > 32767 * 3
            || path.contains('\0')
            || path.encode_utf16().count() > 32767
        {
            return None;
        }
        bytes.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        if bytes.len() + 2 > DROP_MAX {
            return None;
        }
    }
    bytes.extend([0, 0]);
    Some(bytes)
}

/// Validate a packed DIB before exposing it to the renderer. A 40-byte
/// BITMAPINFOHEADER stores its masks *after* the header. V4/V5 include them.
fn dib_layout(data: &[u8]) -> Option<(i32, i32, usize)> {
    let header = dword(data, 0)? as usize;
    if data.len() > DIB_MAX || data.len() < header || !matches!(header, 40 | 52 | 56 | 108 | 124) {
        return None;
    }
    let w = dword(data, 4)? as i32;
    let h = (dword(data, 8)? as i32).checked_abs()?;
    if !(1..=32768).contains(&w) || !(1..=32768).contains(&h) || data[12..14] != [1, 0] {
        return None;
    }
    let bpp = u16::from_le_bytes([data[14], data[15]]) as usize;
    let compression = dword(data, 16)?;
    let masks = match (compression, bpp) {
        (0, 1 | 4 | 8 | 16 | 24 | 32) => 0,
        (3, 16 | 32) => {
            if header == 40 {
                12
            } else {
                0
            }
        }
        _ => return None, // no RLE/JPEG/PNG payloads
    };
    // No external profile file references or arbitrary offsets into profiles.
    if header == 124 && (dword(data, 112)? != 0 || dword(data, 116)? != 0) {
        return None;
    }
    let count = dword(data, 32)? as usize;
    let colors = if bpp <= 8 {
        if count > 1 << bpp {
            return None;
        }
        if count == 0 {
            1 << bpp
        } else {
            count
        }
    } else {
        if count > 256 {
            return None;
        }
        count
    };
    let offset = header + masks + colors * 4;
    let stride = (w as usize * bpp).div_ceil(32) * 4;
    let n = stride.checked_mul(h as usize)?;
    let claimed = dword(data, 20)? as usize;
    if n.max(claimed) > data.len().checked_sub(offset)? {
        return None;
    }
    Some((w, h, offset))
}

pub fn dib_size(data: &[u8]) -> Option<(i32, i32)> {
    dib_layout(data).map(|(w, h, _)| (w, h))
}

pub fn dib_offset(data: &[u8]) -> Option<usize> {
    dib_layout(data).map(|(_, _, offset)| offset)
}

/// Err means the clipboard was busy, so callers can schedule a short retry.
/// Ok(None) is an unsupported, confidential, empty or invalid item.
pub fn read(owner: HWND) -> Result<Option<Payload>, ()> {
    let open = Open::try_now(owner).ok_or(())?;
    if sensitive_source(&source_exe()) || excluded(&open) {
        return Ok(None);
    }
    if available(CF_HDROP as u32) {
        return Ok(get_bytes(&open, CF_HDROP as u32, DROP_MAX)
            .and_then(|bytes| decode_files(&bytes))
            .map(|files| Payload {
                files,
                ..Default::default()
            }));
    }
    let f = formats();
    let text = get_bytes(&open, CF_UNICODETEXT as u32, TEXT_MAX).and_then(|bytes| unicode(&bytes));
    if let Some(text) = text {
        return Ok(Some(Payload {
            text,
            html: get_bytes(&open, f.html, RICH_MAX).unwrap_or_default(),
            rtf: get_bytes(&open, f.rtf, RICH_MAX).unwrap_or_default(),
            ..Default::default()
        }));
    }
    Ok(get_bytes(&open, CF_DIB as u32, DIB_MAX)
        .filter(|bytes| dib_layout(bytes).is_some())
        .map(|dib| Payload {
            dib,
            ..Default::default()
        }))
}

/// Prepare the primary data and privacy marker *before* changing the clipboard.
/// Windows takes ownership only after SetClipboardData succeeds.
struct Block(HGLOBAL);
impl Block {
    fn copy(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() {
            return None;
        }
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len());
            if handle.is_null() {
                return None;
            }
            let block = Self(handle);
            let target = GlobalLock(handle).cast::<u8>();
            if target.is_null() {
                return None;
            }
            ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
            GlobalUnlock(handle);
            Some(block)
        }
    }
    fn give(self, _open: &Open, format: u32) -> bool {
        if format == 0 || unsafe { SetClipboardData(format, self.0).is_null() } {
            return false;
        }
        std::mem::forget(self);
        true
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        unsafe {
            GlobalFree(self.0);
        }
    }
}

pub fn write(owner: HWND, p: &Payload, plain: bool) -> bool {
    if owner.is_null() {
        return false;
    }
    let f = formats();
    let (fmt, main) = if !p.files.is_empty() {
        (
            CF_HDROP,
            encode_files(&p.files).and_then(|v| Block::copy(&v)),
        )
    } else if !p.text.is_empty() {
        (
            CF_UNICODETEXT,
            encode_text(&p.text).and_then(|v| Block::copy(&v)),
        )
    } else {
        (CF_DIB, dib_layout(&p.dib).and_then(|_| Block::copy(&p.dib)))
    };
    let Some(main) = main else { return false };
    let Some(marker) = Block::copy(&0u32.to_le_bytes()) else {
        return false;
    };
    if f.exclude == 0 {
        return false;
    }
    let Some(open) = Open::try_now(owner) else {
        return false;
    };
    if unsafe { EmptyClipboard() } == 0
        || !marker.give(&open, f.exclude)
        || !main.give(&open, fmt as u32)
    {
        return false;
    }
    // Optional representations. A failed rich format still permits text paste.
    if fmt == CF_UNICODETEXT && !plain {
        for (id, bytes) in [(f.html, &p.html), (f.rtf, &p.rtf)] {
            if id != 0 && bytes.len() <= RICH_MAX {
                if let Some(extra) = Block::copy(bytes) {
                    extra.give(&open, id);
                }
            }
        }
    } else if fmt == CF_HDROP {
        // No "cut"/MOVE effect is replayed. A text field can receive the paths.
        if let Some(extra) = encode_text(&p.files.join("\r\n")).and_then(|v| Block::copy(&v)) {
            extra.give(&open, CF_UNICODETEXT as u32);
        }
    }
    true
}

fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}

/// Recheck from the application's timer after the hotkey has been released.
pub fn ready_for_paste() -> bool {
    ![VK_LWIN, VK_RWIN, VK_SHIFT, VK_MENU, KEY_V]
        .into_iter()
        .any(down)
}

fn key(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Called only for an explicit paste, after the caller verifies the destination.
pub fn paste_keys() -> bool {
    if !ready_for_paste() {
        return false;
    }
    let input = [
        key(VK_CONTROL, false),
        key(KEY_V, false),
        key(KEY_V, true),
        key(VK_CONTROL, true),
    ];
    // Never release a physical Ctrl key the user is holding.
    let keys = if down(VK_CONTROL) {
        &input[1..3]
    } else {
        &input[..]
    };
    let sent =
        unsafe { SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32) } as usize;
    if sent > 0 && sent < keys.len() {
        // A short injection may have left synthetic keys held. Send only key-ups.
        let release = &keys[sent.max(keys.len() / 2)..];
        unsafe {
            SendInput(
                release.len() as u32,
                release.as_ptr(),
                size_of::<INPUT>() as i32,
            );
        }
    }
    sent == keys.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_bounded_and_keeps_whitespace() {
        let raw = encode_text("Жёлтый\n🦀 ").unwrap();
        assert_eq!(unicode(&raw).unwrap(), "Жёлтый\n🦀 ");
        assert_eq!(unicode(&raw[..raw.len() - 1]), None);
        assert_eq!(encode_text("a\0b"), None);
        assert_eq!(unicode(&[0, 0, 1]), None);
    }

    #[test]
    fn file_list_checks_limits_and_terminator() {
        let paths = vec![
            r"C:\Мои файлы\раз.txt".into(),
            r"\\router\share\🌊.png".into(),
        ];
        let mut raw = encode_files(&paths).unwrap();
        assert_eq!(decode_files(&raw), Some(paths));
        assert!(decode_files(&raw[..raw.len() - 2]).is_none());
        raw[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_files(&raw).is_none());
        assert!(encode_files(&["\0".into()]).is_none());
    }

    #[test]
    fn dib_checks_header_palette_stride_and_payload() {
        let mut d = vec![0u8; 40 + 16];
        d[..4].copy_from_slice(&40u32.to_le_bytes());
        d[4..8].copy_from_slice(&2i32.to_le_bytes());
        d[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        d[12] = 1;
        d[14] = 24;
        assert_eq!(dib_size(&d), Some((2, 2)));
        assert_eq!(dib_offset(&d), Some(40));
        assert!(dib_size(&d[..55]).is_none());
        d[14] = 1;
        assert_eq!(dib_offset(&d), Some(48));
        d[14] = 8;
        assert!(dib_size(&d).is_none());
        d[14] = 32;
        d[8..12].copy_from_slice(&i32::MIN.to_le_bytes());
        assert!(dib_size(&d).is_none());
        for len in 0..d.len() {
            assert!(dib_size(&d[..len]).is_none());
        }
    }

    #[test]
    fn passwords_are_excluded_by_source() {
        assert!(sensitive_source(r"C:\Apps\KeePassXC.exe"));
        assert!(sensitive_source("1Password.exe"));
        assert!(sensitive_source("BITWARDEN.EXE"));
        assert!(!sensitive_source("notepad.exe"));
    }
}
