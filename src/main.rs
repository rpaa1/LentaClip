#![windows_subsystem = "windows"]
#![allow(non_snake_case)]
mod actions;
mod discover;
mod emoji;
mod groups;
mod media;
mod menu;
mod preferences;
mod startup;
use menu::Kind;
mod clipboard;
mod draw;
mod history;
mod hotkey;
mod tray;
mod view;

use clipboard::Payload;
use draw::{sc, R};
use history::{History, Item};
use std::{
    cell::RefCell,
    collections::VecDeque,
    mem::zeroed,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{
        DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
        LibraryLoader::GetModuleHandleW,
    },
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
const W: i32 = 432;
const ROW: i32 = 77;
const SHOW: u32 = WM_APP + 15;
const T_SAVE: usize = 2;
const T_TOAST: usize = 3;
const T_PASTE: usize = 4;
const T_READ: usize = 5;
const T_POLL: usize = 6;
const T_MIN: usize = 7;
const T_HOTKEY: usize = 8;
const SAVE_ERR: u32 = WM_APP + 16;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn down(k: u16) -> bool {
    unsafe { GetAsyncKeyState(k as i32) < 0 }
}
fn has_data() -> bool {
    std::env::var_os("LOCALAPPDATA")
        .map(|s| {
            std::path::PathBuf::from(s)
                .join("LentaClip")
                .join("history.dat")
                .exists()
        })
        .unwrap_or(false)
}
#[derive(PartialEq, Debug, Clone, Copy, Default)]
enum Act {
    #[default]
    None,
    Top,
    Gear,
    Hide,
    Search,
    Erase,
    Tab(usize),
    Item(u64),
    More(u64),
    Star(u64),
    Pause,
    Plain,
    GroupMenu,
    OpenGroup(usize),
    DeleteGroup(usize),
    NewFolder,
    BackGroups,
    Delete(u64),
    SelectMode,
    All,
    DeleteMany,
    MoveMany,
    Limit,
    Startup,
    Emoji(usize),
    Category(usize),
    Animated,
    Fetch,
    Gif(usize),
    MediaMode,
    Attribution(usize),
    Exclusions,
    WinV,
    Clear,
    Quit,
    Accept,
    Cancel,
    Next,
    Join,
    Reset,
    Bar,
    Theme(u8),
}
#[derive(PartialEq, Debug, Clone, Copy, Default)]
enum Edit {
    #[default]
    Search,
    Folder(u64),
    Confirm,
    Limit,
    GroupLimit,
    ConfirmMove,
    DropGroup(usize),
    DeleteSelected,
    Exclude,
    Preview(u64),
}
struct Paste {
    data: Payload,
    plain: bool,
    target: HWND,
    started: Instant,
    from_queue: usize,
}
struct App {
    hwnd: HWND,
    dpi: i32,
    height: i32,
    hist: History,
    menu: Option<menu::Menu>,
    startup: bool,
    limit_confirm: Option<usize>,
    selecting: bool,
    chosen: Vec<u64>,
    pending_move: Option<groups::MovePlan>,
    discover: discover::Discover,
    ids: Vec<u64>,
    hits: RefCell<Vec<(R, Act)>>,
    hover: Act,
    pressed: Act,
    tab: usize,
    settings: bool,
    folder: String,
    query: String,
    draft: String,
    edit: Edit,
    typing: bool,
    scroll: i32,
    cursor: usize,
    preview_pos: i32,
    queue: Vec<u64>,
    target: HWND,
    notice: String,
    alt: String,
    win_ok: bool,
    read_tries: u8,
    seq: u32,
    visible: bool,
    pending: VecDeque<Paste>,
    dirty: bool,
    writer: Option<std::thread::JoinHandle<bool>>,
    last_paste: Option<Instant>,
    taskbar: u32,
    preview: bool,
    demo_result: String,
    high: u16,
    dark: bool,
}
impl App {
    fn new(hwnd: HWND, dpi: i32, height: i32, preview: bool) -> Self {
        let mut hist = if preview {
            History::default()
        } else {
            History::load()
        };
        let fresh = preview || !has_data();
        if fresh && !hist.load_failed {
            hist.top = true;
            hist.win_v = true;
        }
        if preview {
            hist.add(
                Payload {
                    text: "https://www.rust-lang.org".into(),
                    ..Default::default()
                },
                "Brave".into(),
            );
            hist.add(
                Payload {
                    files: vec!["План на неделю.docx".into()],
                    ..Default::default()
                },
                "Проводник".into(),
            );
            for t in ["в пятницу.", "в 15:00 ", "Встреча "] {
                hist.add(
                    Payload {
                        text: t.to_string(),
                        ..Default::default()
                    },
                    "Блокнот".into(),
                );
            }
            hist.assign(hist.items[0].id, "Работа".into());
        }
        let (alt, win_ok) = if preview {
            ("Ctrl+Alt+V".to_owned(), true)
        } else {
            hotkey::install(hwnd, hist.win_v)
        };
        let taskbar = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        let ids = hist.filtered("", false, "");
        let dark = draw::dark_theme(hist.theme);
        Self {
            hwnd,
            dpi,
            height,
            hist,
            menu: None,
            startup: !preview && startup::enabled(),
            limit_confirm: None,
            selecting: false,
            chosen: vec![],
            pending_move: None,
            discover: Default::default(),
            ids,
            taskbar,
            alt,
            win_ok,
            dark,
            hits: RefCell::new(vec![]),
            hover: Act::None,
            pressed: Act::None,
            tab: 0,
            settings: false,
            edit: Edit::Search,
            scroll: 0,
            cursor: 0,
            typing: false,
            preview_pos: 0,
            queue: vec![],
            target: null_mut(),
            notice: String::new(),
            folder: String::new(),
            query: String::new(),
            draft: String::new(),
            read_tries: 0,
            seq: clipboard::sequence(),
            visible: false,
            pending: VecDeque::new(),
            last_paste: None,
            dirty: false,
            writer: None,
            preview,
            demo_result: String::new(),
            high: 0,
        }
    }
    fn input(&self) -> &str {
        if self.edit == Edit::Search {
            &self.query
        } else {
            &self.draft
        }
    }
    fn input_mut(&mut self) -> &mut String {
        if self.edit == Edit::Search {
            &mut self.query
        } else {
            &mut self.draft
        }
    }
    fn shortcut(&self) -> &str {
        if self.win_ok {
            "Win + V"
        } else {
            &self.alt
        }
    }
    fn list_top(&self) -> i32 {
        191
    }
    fn max_scroll(&self) -> i32 {
        let view = self.height - 53 - self.list_top();
        let size = if self.tab >= 4 {
            self.media_height()
        } else if self.tab == 3 && self.folder.is_empty() {
            self.group_ids().len() as i32 * 60
        } else {
            self.ids.len() as i32 * ROW
        };
        (size + 8 - view).max(0)
    }
    fn rebuild(&mut self, reset: bool) {
        self.ids = self.hist.filtered(
            &self.query,
            self.tab == 1,
            if self.tab == 3 { &self.folder } else { "" },
        );
        self.queue.retain(|v| self.hist.get(*v).is_some());
        self.chosen.retain(|v| self.ids.contains(v));
        if reset {
            self.scroll = 0;
            self.cursor = 0;
        }
        self.scroll = self.scroll.clamp(0, self.max_scroll());
        self.cursor = self.cursor.min(self.ids.len().saturating_sub(1));
        self.redraw();
    }
    fn redraw(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
    fn timer(&self, t: usize, ms: u32) {
        unsafe {
            SetTimer(self.hwnd, t, ms, None);
        }
    }
    fn theme(&mut self) {
        self.dark = draw::dark_theme(self.hist.theme);
        let dark = self.dark as i32;
        let color = draw::rgb(if self.dark { 0x494e55 } else { 0xd1d6e3 });
        unsafe {
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&dark as *const i32).cast(),
                4,
            );
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&color as *const u32).cast(),
                4,
            );
        }
        self.redraw();
    }
    fn stop(&self, t: usize) {
        unsafe {
            KillTimer(self.hwnd, t);
        }
    }
    fn toast(&mut self, s: &str) {
        self.notice = s.into();
        self.timer(T_TOAST, 1950);
        self.redraw();
    }
    fn dirty(&mut self) {
        if !self.preview && !self.hist.load_failed {
            self.dirty = true;
            self.timer(T_SAVE, 410);
        }
        self.redraw();
    }
    fn flush(&mut self, wait: bool) {
        if self.preview {
            return;
        }
        if self.writer.as_ref().is_some_and(|j| !j.is_finished()) && !wait {
            self.timer(T_SAVE, 460);
            return;
        }
        if let Some(w) = self.writer.take() {
            if !w.join().unwrap_or(false) {
                self.dirty = true;
            }
        }
        self.stop(T_SAVE);
        if !self.dirty {
            return;
        }
        self.dirty = false;
        if wait {
            if self.hist.save().is_err() {
                self.dirty = true;
                self.toast("Не удалось сохранить историю");
            }
        } else {
            let snapshot = self.hist.clone();
            let h = self.hwnd as usize;
            self.writer = Some(std::thread::spawn(move || {
                let ok = snapshot.save().is_ok();
                if !ok {
                    unsafe {
                        PostMessageW(h as HWND, SAVE_ERR, 0, 0);
                    }
                }
                ok
            }));
        }
    }
    fn remember(&mut self) {
        unsafe {
            let h = GetForegroundWindow();
            if !h.is_null() && h != self.hwnd {
                let mut cls = [0u16; 128];
                let n = GetClassNameW(h, cls.as_mut_ptr(), cls.len() as i32).max(0) as usize;
                let name = String::from_utf16_lossy(&cls[..n]);
                if !matches!(
                    name.as_str(),
                    "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "NotifyIconOverflowWindow"
                        | "TopLevelWindowForOverflowXamlIsland"
                        | "Progman"
                        | "WorkerW"
                        | "#32768"
                ) {
                    self.target = h;
                }
            }
        }
    }
    fn valid(&self) -> bool {
        unsafe {
            !self.target.is_null()
                && IsWindow(self.target) != 0
                && IsWindowVisible(self.target) != 0
                && IsIconic(self.target) == 0
                && self.target != self.hwnd
        }
    }
    fn restore(&mut self) {
        self.typing = false;
        unsafe {
            if GetForegroundWindow() == self.hwnd && self.valid() {
                SetForegroundWindow(self.target);
            }
        }
    }
    fn show(&mut self) {
        self.remember();
        self.visible = true;
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.timer(T_POLL, 120);
        self.timer(T_MIN, 30000);
        self.hover = Act::None;
        self.rebuild(false);
    }
    fn hide(&mut self) {
        self.discover.cancel();
        self.menu = None;
        self.chosen.clear();
        self.pending_move = None;
        self.selecting = false;
        self.pending.clear();
        self.stop(T_PASTE);
        if self.preview {
            unsafe { PostQuitMessage(0) }
            return;
        }
        self.restore();
        self.visible = false;
        self.settings = false;
        self.edit = Edit::Search;
        self.query.clear();
        self.draft.clear();
        self.scroll = 0;
        self.cursor = 0;
        self.hover = Act::None;
        self.stop(T_POLL);
        self.stop(T_MIN);
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
    fn toggle(&mut self) {
        if self.visible {
            self.hide()
        } else {
            self.show()
        }
    }
    fn begin_input(&mut self) {
        self.remember();
        self.typing = true;
        unsafe {
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
        }
        self.redraw();
    }
    fn capture(&mut self) {
        self.stop(T_READ);
        if self.preview || self.hist.paused {
            return;
        }
        let seq = clipboard::sequence();
        if self.seq == seq {
            return;
        }
        let src = clipboard::source_exe();
        if clipboard::sensitive_source(&src)
            || self.hist.excluded.iter().any(|a| {
                a.trim_end_matches(".exe")
                    .eq_ignore_ascii_case(src.trim_end_matches(".exe"))
            })
        {
            self.seq = seq;
            return;
        }
        let result = clipboard::read(self.hwnd);
        if clipboard::sequence() != seq || clipboard::source_exe() != src {
            self.timer(T_READ, 55);
            return;
        }
        match result {
            Err(()) if self.read_tries < 10 => {
                self.read_tries += 1;
                self.timer(T_READ, 40 + self.read_tries as u32 * 15);
            }
            Ok(Some(data)) => {
                self.seq = seq;
                if self.hist.add(data, src) {
                    if self.tab == 0 {
                        self.scroll = 0;
                    }
                    self.rebuild(false);
                    self.dirty();
                }
            }
            _ => self.seq = seq,
        }
    }
    fn poll(&mut self) {
        if let Some(menu) = self.menu.as_ref() {
            if menu.active && unsafe { GetForegroundWindow() } != self.hwnd {
                self.close_menu(false);
            }
            return;
        }
        self.remember();
        let fg = unsafe { GetForegroundWindow() };
        if self.typing && fg != self.hwnd {
            self.typing = false;
            self.redraw();
        }
        let mut pt: POINT = unsafe { zeroed() };
        let mut rect: RECT = unsafe { zeroed() };
        unsafe {
            GetCursorPos(&mut pt);
            GetWindowRect(self.hwnd, &mut rect);
        }
        if pt.x < rect.left || pt.x >= rect.right || pt.y < rect.top || pt.y >= rect.bottom {
            if self.hover != Act::None {
                self.hover = Act::None;
                self.redraw();
            }
            if !self.hist.top
                && !self.settings
                && self.edit == Edit::Search
                && self.tab != 2
                && self.pressed == Act::None
                && down(VK_LBUTTON)
            {
                self.hide();
            }
        }
    }
    fn hit_test(&self, x: i32, y: i32) -> Act {
        self.hits
            .borrow()
            .iter()
            .rev()
            .find(|(r, a)| {
                let in_list = matches!(
                    a,
                    Act::Item(_)
                        | Act::Star(_)
                        | Act::More(_)
                        | Act::Delete(_)
                        | Act::Bar
                        | Act::OpenGroup(_)
                        | Act::DeleteGroup(_)
                        | Act::Gif(_)
                        | Act::Emoji(_)
                        | Act::Attribution(_)
                ) && !matches!(a, Act::Attribution(usize::MAX));
                (!in_list || y >= self.list_top() && y < self.height - 53) && r.has(x, y)
            })
            .map(|v| v.1)
            .unwrap_or_default()
    }
    fn point(&self, l: LPARAM) -> (i32, i32) {
        let convert = |n: i32| (n as i16 as i32 * 96) / self.dpi;
        (convert(l as i32), convert((l >> 16) as i32))
    }
    fn scroll_to(&mut self, y: i32) {
        let t = self.list_top();
        let visible = self.height - t - 53;
        let max = self.max_scroll();
        let len = ((visible as f64).powi(2) / (max + visible) as f64).max(28.) as i32;
        self.scroll = ((y - t - len / 2).clamp(0, visible - len) * max / (visible - len).max(1))
            .clamp(0, max);
        self.redraw();
    }
    fn tick(&mut self, t: usize) {
        match t {
            discover::T_MEDIA => self.receive_media(),
            T_HOTKEY => {
                self.stop(T_HOTKEY);
                self.toggle();
            }
            T_READ => self.capture(),
            T_PASTE => self.paste_tick(),
            T_SAVE => self.flush(false),
            T_POLL => self.poll(),
            T_MIN => self.redraw(),
            T_TOAST => {
                self.notice.clear();
                self.stop(T_TOAST);
                self.redraw();
            }
            _ => {}
        }
    }
    fn key(&mut self, k: u16) {
        if k == VK_ESCAPE {
            if self.edit != Edit::Search {
                self.action(Act::Cancel)
            } else if self.settings {
                self.action(Act::Gear)
            } else if self.typing || !self.query.is_empty() {
                self.action(Act::Erase)
            } else {
                self.hide()
            }
        } else if k == VK_RETURN {
            if self.edit != Edit::Search {
                self.action(Act::Accept)
            } else if !self.settings && self.tab >= 4 {
                self.media_enter();
            } else if !self.settings && !(self.tab == 3 && self.folder.is_empty()) {
                if let Some(&id) = self.ids.get(self.cursor) {
                    self.action(Act::Item(id));
                }
            }
        } else if self.edit == Edit::Search
            && !self.settings
            && self.tab < 4
            && matches!(k, VK_DOWN | VK_UP)
        {
            self.cursor = if k == VK_DOWN {
                (self.cursor + 1).min(self.ids.len().saturating_sub(1))
            } else {
                self.cursor.saturating_sub(1)
            };
            self.scroll = self
                .scroll
                .clamp(
                    ((self.cursor + 1) as i32 * ROW + 10 - (self.height - 53 - self.list_top()))
                        .max(0),
                    self.cursor as i32 * ROW,
                )
                .min(self.max_scroll());
            self.redraw();
        } else if self.typing && down(VK_CONTROL) && k == b'V' as u16 && !self.preview {
            if let Ok(Some(p)) = clipboard::read(self.hwnd) {
                self.limit_confirm = None;
                let numeric = matches!(self.edit, Edit::Limit | Edit::GroupLimit);
                let input = self.input_mut();
                for c in p.text.chars().filter(|c| !c.is_control()).take(100) {
                    if numeric && !c.is_ascii_digit() {
                        continue;
                    }
                    if input.len() + c.len_utf8() > if numeric { 4 } else { 200 } {
                        break;
                    }
                    input.push(c);
                }
                self.rebuild(true);
            }
        } else if self.typing && k == VK_BACK {
            self.limit_confirm = None;
            if down(VK_CONTROL) {
                self.input_mut().clear();
            } else {
                self.input_mut().pop();
            }
            self.rebuild(true)
        }
    }
    fn char_input(&mut self, v: u16) {
        if !self.typing || v < 32 {
            return;
        }
        if (0xd800..=0xdbff).contains(&v) {
            self.high = v;
            return;
        }
        let s = if self.high != 0 {
            let h = self.high;
            self.high = 0;
            String::from_utf16_lossy(&[h, v])
        } else {
            String::from_utf16_lossy(&[v])
        };
        if matches!(self.edit, Edit::Limit | Edit::GroupLimit)
            && (!s.chars().all(|x| x.is_ascii_digit()) || self.draft.len() >= 4)
        {
            return;
        }
        self.limit_confirm = None;
        if self.input().len() < 200 {
            self.input_mut().push_str(&s);
            self.rebuild(true);
        }
    }

    unsafe fn event(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if m == WM_KEYDOWN && w == VK_RETURN as usize && l & (1 << 30) != 0 {
            return Some(0);
        }
        if self.menu.is_some() && self.menu_event(m, w, l) {
            return Some(0);
        }
        let (x, y) = self.point(l);
        match m {
            WM_PAINT => self.paint(),
            WM_ERASEBKGND => return Some(1),
            WM_TIMER => self.tick(w),
            WM_SETTINGCHANGE | WM_THEMECHANGED => self.theme(),
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                let a = self.hit_test(x, y);
                if self.pressed == Act::Bar {
                    self.scroll_to(y);
                }
                if self.hover != a {
                    self.hover = a;
                    self.redraw();
                }
                if a != Act::None {
                    SetCursor(LoadCursorW(
                        null_mut(),
                        if a == Act::Search {
                            IDC_IBEAM
                        } else {
                            IDC_HAND
                        },
                    ));
                }
            }
            WM_MOUSEWHEEL => {
                let delta = (w >> 16) as i16 as i32;
                let step = if delta == 0 {
                    0
                } else {
                    (delta * ROW / 120).abs().max(12) * delta.signum()
                };
                if let Edit::Preview(id) = self.edit {
                    if let Some(it) = self.hist.get(id) {
                        let n = it
                            .data
                            .text
                            .lines()
                            .map(|s| s.chars().count() / 38 + 1)
                            .sum::<usize>()
                            .max(it.data.files.len());
                        self.preview_pos = (self.preview_pos - step)
                            .clamp(0, ((n.min(700) as i32) * 19 - (self.height - 300)).max(0));
                    }
                } else if !self.settings {
                    self.scroll = (self.scroll - step).clamp(0, self.max_scroll());
                }
                self.redraw();
            }
            WM_LBUTTONDOWN => {
                self.remember();
                let a = self.hit_test(x, y);
                if a == Act::None && y < 50 {
                    ReleaseCapture();
                    PostMessageW(
                        self.hwnd,
                        WM_NCLBUTTONDOWN,
                        HTCAPTION as _,
                        GetMessagePos() as isize,
                    );
                    return Some(0);
                }
                self.pressed = a;
                if a == Act::Bar {
                    self.scroll_to(y);
                }
                SetCapture(self.hwnd);
            }
            WM_LBUTTONUP => {
                let a = std::mem::take(&mut self.pressed);
                if GetCapture() == self.hwnd {
                    ReleaseCapture();
                }
                if a == self.hit_test(x, y) && a != Act::Bar {
                    self.action(a);
                }
            }
            WM_RBUTTONUP => {
                self.remember();
                if let Act::Item(id) | Act::Star(id) | Act::More(id) = self.hit_test(x, y) {
                    self.action(Act::More(id));
                } else if y < 52 {
                    self.tray_menu()
                }
            }
            WM_CAPTURECHANGED => self.pressed = Act::None,
            WM_CHAR => self.char_input(w as u16),
            WM_KEYDOWN => self.key(w as u16),
            WM_HOTKEY | hotkey::TOGGLE => self.toggle(),
            WM_CLIPBOARDUPDATE => {
                if !self.hist.paused && !self.preview && self.seq != clipboard::sequence() {
                    self.read_tries = 0;
                    self.timer(T_READ, 32);
                }
            }
            tray::TRAY => match l as u32 {
                WM_LBUTTONUP => self.toggle(),
                WM_RBUTTONUP | WM_CONTEXTMENU => self.tray_menu(),
                _ => {}
            },
            WM_DPICHANGED => {
                self.dpi = (w & 0xffff) as i32;
                if l != 0 {
                    let r = &*(l as *const RECT);
                    SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        r.left,
                        r.top,
                        sc(W, self.dpi),
                        sc(self.height, self.dpi),
                        SWP_NOACTIVATE,
                    );
                }
                self.redraw();
            }
            WM_CLOSE => self.hide(),
            WM_QUERYENDSESSION => {
                self.flush(true);
                return Some(1);
            }
            WM_ENDSESSION if w != 0 => PostQuitMessage(0),
            SAVE_ERR => {
                self.toast("Не удалось сохранить историю");
                self.timer(T_SAVE, 15_000);
            }
            SHOW => self.show(),
            msg if self.taskbar != 0 && msg == self.taskbar && !self.preview => {
                tray::add(self.hwnd, self.hist.paused)
            }
            _ => return None,
        }
        Some(0)
    }
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as _;
    }
    if m == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    let result = APP.with(|cell| {
        if let Ok(mut a) = cell.try_borrow_mut() {
            a.as_mut().and_then(|app| app.event(m, w, l))
        } else {
            if matches!(m, WM_CLIPBOARDUPDATE | WM_HOTKEY | hotkey::TOGGLE) {
                SetTimer(
                    h,
                    if m == WM_CLIPBOARDUPDATE {
                        T_READ
                    } else {
                        T_HOTKEY
                    },
                    55,
                    None,
                );
                return Some(0);
            }
            None
        }
    });
    result.unwrap_or_else(|| DefWindowProcW(h, m, w, l))
}
fn main() {
    unsafe {
        let preview = std::env::args().any(|a| a == "--preview");
        let background = !preview && std::env::args().any(|a| a == "--background");
        let cls = wide(if preview {
            "LentaClipDemo"
        } else {
            "LentaClipPanel"
        });
        let h = FindWindowW(cls.as_ptr(), null());
        if !h.is_null() {
            if !background {
                PostMessageW(h, SHOW, 0, 0);
            }
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let inst = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            hInstance: inst,
            hIcon: tray::icon(),
            lpfnWndProc: Some(wndproc),
            lpszClassName: cls.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..zeroed()
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let dpi = if preview && std::env::args().any(|a| a == "--scale150") {
            144
        } else {
            GetDpiForSystem().max(96) as i32
        };
        let mut r: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0);
        let height = (((r.bottom - r.top) * 96 / dpi) - 32).clamp(546, 596);
        let width = sc(W, dpi);
        let ph = sc(height, dpi);
        let flags = if preview {
            WS_EX_APPWINDOW | WS_EX_TOPMOST
        } else {
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE
        };
        let h = CreateWindowExW(
            flags,
            cls.as_ptr(),
            wide(if preview {
                "Лента — тест панели"
            } else {
                "Лента — буфер обмена"
            })
            .as_ptr(),
            WS_POPUP | WS_BORDER,
            (r.right - width - sc(20, dpi)).max(r.left),
            (r.bottom - ph - sc(16, dpi)).max(r.top),
            width + 2,
            ph + 2,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if h.is_null() {
            return;
        }
        let corner = 2u32;
        DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corner as *const u32).cast(),
            4,
        );
        let mut app = App::new(h, dpi, height, preview);
        app.theme();
        APP.with(|s| *s.borrow_mut() = Some(app));
        APP.with(|s| {
            let mut data = s.borrow_mut();
            let a = data.as_mut().unwrap();
            if !preview {
                tray::add(h, a.hist.paused);
                if AddClipboardFormatListener(h) == 0 {
                    a.hist.paused = true;
                    a.toast("Не удалось подключиться к буферу Windows");
                } else if a.hist.load_failed {
                    a.toast("История не открылась. Запись на паузе");
                } else if a.hist.win_v && !a.win_ok {
                    a.toast("Win + V не работает. Проверьте настройки");
                }
            }
            if !background {
                a.show();
            }
        });
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !preview {
            RemoveClipboardFormatListener(h);
            hotkey::uninstall(h);
            tray::remove(h);
        }
        if let Some(mut app) = APP.with(|c| c.borrow_mut().take()) {
            app.flush(true);
        }
        DestroyWindow(h);
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    #[test]
    fn theme_conventions() {
        assert!(draw::dark_theme(History::default().theme));
        assert!(!draw::dark_theme(1));
    }

    // Run explicitly on a development Windows desktop. This creates only a hidden
    // test window. No clipboard data or user settings are read or written.
    #[test]
    #[ignore]
    fn windows_registration_and_view() {
        unsafe {
            let h = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                wide("STATIC").as_ptr(),
                wide("LentaClip — check").as_ptr(),
                WS_POPUP,
                0,
                0,
                W,
                596,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!h.is_null());
            assert_ne!(AddClipboardFormatListener(h), 0);
            assert_ne!(RemoveClipboardFormatListener(h), 0);
            let (alternate, win_ok) = hotkey::install(h, true);
            hotkey::uninstall(h);
            println!("Win+V registration: {win_ok}, fallback: {alternate}");
            assert!(win_ok);
            let mut app = App::new(h, 96, 596, true);
            assert_eq!(
                app.event(WM_MOUSEACTIVATE, 0, 0),
                Some(MA_NOACTIVATE as isize)
            );
            app.paint();
            let actions = [
                app.hit_test(116, 224),
                app.hit_test(126, 305),
                app.hit_test(148, 381),
            ];
            for a in actions {
                app.action(a)
            }
            assert_eq!(app.demo_result, "Встреча в 15:00 в пятницу.");
            assert!(app.hist.top);
            app.query = "встреча".to_owned();
            app.rebuild(true);
            assert_eq!(app.ids.len(), 1);
            app.action(Act::Tab(2));
            app.action(actions[1]);
            app.action(actions[0]);
            assert_eq!(app.queue.len(), 2);
            app.action(Act::Next);
            assert_eq!(app.queue.len(), 1);
            DestroyWindow(h);
        }
    }
}
