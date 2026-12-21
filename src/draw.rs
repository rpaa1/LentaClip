use crate::{clipboard, wide};
use std::{collections::HashMap, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*};
pub const BG: u32 = 0xf5f6fb;
pub const PAPER: u32 = 0xffffff;
pub const INK: u32 = 0x202538;
pub const SUB: u32 = 0x646c81;
pub const BORDER: u32 = 0xe1e4ed;
pub const BLUE: u32 = 0x5055d8;
pub const SOFT: u32 = 0xeaebff;
pub const HOT: u32 = 0xf0f1ff;
pub const RED: u32 = 0xc64056;
pub const GREEN: u32 = 0x178165;
pub const INVERSE: u32 = 0xfffffe;
pub fn dark_theme(theme: u8) -> bool {
    if theme != 2 {
        return theme == 0;
    }
    use windows_sys::Win32::System::Registry::*;
    let mut on = 0u32;
    let mut len = 4u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut on as *mut u32).cast(),
            &mut len,
        );
    }
    on == 0
}
fn color(dark: bool, c: u32, fg: bool) -> u32 {
    if !dark {
        return c;
    }
    match c {
        BG => 0x292b2d,
        PAPER => 0x373a3d,
        INK => 0xe6e9ee,
        SUB => 0xabb6c3,
        BORDER => 0x4a4f53,
        BLUE if fg => 0x82b8ff,
        BLUE => 0x365e92,
        HOT => 0x394759,
        SOFT => 0x304760,
        RED => 0xff8c83,
        GREEN => 0x89c88b,
        0xf3f3ff => 0x304662,
        0xa8adf2 => 0x6088b9,
        0x4146bf | 0x3e43bc => 0x4473aa,
        0xfff2da => 0x51432f,
        0xb56c08 => 0xffc66d,
        0xe2f6f3 => 0x284847,
        0x138077 => 0x7dcbb7,
        0xe5efff => 0x353c51,
        0x3168b7 => 0xabbfff,
        0xd69316 => 0xffc66d,
        0x818ba2 => 0xa9b2bf,
        0xc6cbda => 0x747b83,
        0xb7bece => 0x686e77,
        _ => c,
    }
}
pub const LEFT: u32 = DT_LEFT;
pub const CENTER: u32 = DT_CENTER;
pub const RIGHT: u32 = DT_RIGHT;
pub fn rgb(c: u32) -> u32 {
    (c >> 16) | (c & 0xff00) | ((c & 255) << 16)
}
pub fn sc(v: i32, dpi: i32) -> i32 {
    ((v as f64 * dpi as f64) / 96.).round() as i32
}
#[derive(Clone, Copy, Default, Debug)]
pub struct R(pub i32, pub i32, pub i32, pub i32);
impl R {
    pub fn has(self, x: i32, y: i32) -> bool {
        x >= self.0 && x < self.0 + self.2 && y >= self.1 && y < self.1 + self.3
    }
    pub fn expand(self, x: i32, y: i32) -> R {
        R(self.0 - x, self.1 - y, self.2 + 2 * x, self.3 + 2 * y)
    }
}
pub struct Canvas {
    pub dc: HDC,
    pub dpi: i32,
    pub dark: bool,
    fonts: HashMap<(i32, i32, bool), HFONT>,
}
impl Canvas {
    pub unsafe fn new(dc: HDC, dpi: i32, dark: bool) -> Self {
        SetBkMode(dc, TRANSPARENT as i32);
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        Self {
            dc,
            dpi,
            dark,
            fonts: HashMap::new(),
        }
    }
    fn s(&self, x: i32) -> i32 {
        sc(x, self.dpi)
    }
    pub fn rect(&self, r: R) -> RECT {
        RECT {
            left: self.s(r.0),
            top: self.s(r.1),
            right: self.s(r.0 + r.2),
            bottom: self.s(r.1 + r.3),
        }
    }
    pub fn block(&self, r: R, color: u32) {
        unsafe {
            let br = CreateSolidBrush(rgb(self.fill(color)));
            FillRect(self.dc, &self.rect(r), br);
            DeleteObject(br);
        }
    }
    fn fill(&self, c: u32) -> u32 {
        color(self.dark, c, false)
    }
    pub fn rounded(&self, r: R, rad: i32, color: u32, line: u32) {
        unsafe {
            let br = CreateSolidBrush(rgb(self.fill(color)));
            let pen = CreatePen(PS_SOLID, 1, rgb(self.fill(line)));
            let prev = SelectObject(self.dc, br);
            let p = SelectObject(self.dc, pen);
            let v = self.rect(r);
            let d = self.s(rad * 2);
            RoundRect(self.dc, v.left, v.top, v.right, v.bottom, d, d);
            SelectObject(self.dc, p);
            SelectObject(self.dc, prev);
            DeleteObject(pen);
            DeleteObject(br);
        }
    }
    fn font(&mut self, size: i32, weight: i32, icon: bool) -> HFONT {
        let h = self.s(size);
        *self
            .fonts
            .entry((size, weight, icon))
            .or_insert_with(|| unsafe {
                CreateFontW(
                    -h,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as _,
                    OUT_DEFAULT_PRECIS as _,
                    CLIP_DEFAULT_PRECIS as _,
                    CLEARTYPE_QUALITY as _,
                    DEFAULT_PITCH as _,
                    wide(if icon {
                        "Segoe Fluent Icons"
                    } else {
                        "Segoe UI"
                    })
                    .as_ptr(),
                )
            })
    }
    pub fn text(&mut self, r: R, t: &str, sz: i32, wt: i32, col: u32, align: u32) {
        self.label(
            r,
            t,
            sz,
            wt,
            col,
            align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            false,
        )
    }
    pub fn icon(&mut self, r: R, t: &str, sz: i32, col: u32) {
        self.label(
            r,
            t,
            sz,
            400,
            col,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            true,
        )
    }
    pub fn para(&mut self, r: R, t: &str, sz: i32, col: u32, align: u32) {
        self.label(
            r,
            t,
            sz,
            400,
            col,
            DT_WORDBREAK | DT_END_ELLIPSIS | align,
            false,
        )
    }
    fn label(&mut self, r: R, t: &str, sz: i32, wt: i32, col: u32, flags: u32, icon: bool) {
        if r.2 <= 0 || t.is_empty() {
            return;
        }
        let s = wide(t);
        let f = self.font(sz, wt, icon);
        unsafe {
            let p = SelectObject(self.dc, f);
            SetTextColor(self.dc, rgb(color(self.dark, col, true)));
            DrawTextW(
                self.dc,
                s.as_ptr(),
                (s.len() - 1) as i32,
                &mut self.rect(r),
                flags | DT_NOPREFIX,
            );
            SelectObject(self.dc, p);
        }
    }
    pub fn clip(&self, r: R) {
        unsafe {
            let v = self.rect(r);
            SaveDC(self.dc);
            IntersectClipRect(self.dc, v.left, v.top, v.right, v.bottom);
        }
    }
    pub fn pop(&self) {
        unsafe {
            RestoreDC(self.dc, -1);
        }
    }
    pub fn image(&self, r: R, bytes: &[u8]) {
        let (Some((w, h)), Some(start)) =
            (clipboard::dib_size(bytes), clipboard::dib_offset(bytes))
        else {
            return;
        };
        let ratio = (r.2 as f64 / w as f64).min(r.3 as f64 / h as f64);
        let (dw, dh) = (
            ((w as f64 * ratio) as i32).max(1),
            ((h as f64 * ratio) as i32).max(1),
        );
        unsafe {
            StretchDIBits(
                self.dc,
                self.s(r.0 + (r.2 - dw) / 2),
                self.s(r.1 + (r.3 - dh) / 2),
                self.s(dw),
                self.s(dh),
                0,
                0,
                w,
                h,
                bytes.as_ptr().add(start).cast(),
                bytes.as_ptr().cast(),
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
    pub fn switch(&mut self, x: i32, y: i32, on: bool) {
        let c = if on { BLUE } else { 0xb7bece };
        self.rounded(R(x, y, 36, 20), 10, c, c);
        self.rounded(
            R(x + if on { 19 } else { 3 }, y + 3, 14, 14),
            7,
            INVERSE,
            INVERSE,
        );
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            for f in self.fonts.values() {
                DeleteObject(*f);
            }
        }
    }
}
