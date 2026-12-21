use super::*;
use draw::*;
const PAD: i32 = 6;
const STEP: i32 = 30;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Card(u64),
    Assign(u64),
    Exclusions,
    Join,
    Tray(bool),
    Group,
    Bulk,
}
#[derive(Debug)]
pub struct Menu {
    pub kind: Kind,
    area: R,
    rows: Vec<(u32, String)>,
    pos: Option<usize>,
    pressed: Option<usize>,
    offset: i32,
    full: i32,
    pub(super) active: bool,
}
fn height(id: u32) -> i32 {
    if id == 0 {
        9
    } else {
        STEP
    }
}
fn symbol(k: Kind, id: u32) -> &'static str {
    match k {
        Kind::Card(_) => match id {
            1 => "\u{e77f}",
            2 => "\u{e8d2}",
            3 => "\u{e8c8}",
            4 => "\u{e7b3}",
            5 => "\u{e734}",
            9 => "\u{e8b7}",
            _ => "\u{e74d}",
        },
        Kind::Assign(_) | Kind::Bulk => match id {
            10 => "\u{e72b}",
            6 => "\u{e8f4}",
            7 => "\u{e734}",
            _ => "\u{e8b7}",
        },
        Kind::Tray(_) => match id {
            1 => "\u{e77f}",
            2 => "\u{e769}",
            3 => "\u{e713}",
            _ => "\u{e8bb}",
        },
        Kind::Join => match id {
            1 => "\u{e71b}",
            2 => "\u{e75d}",
            3 => "\u{e751}",
            _ => "\u{e8fd}",
        },
        Kind::Exclusions => {
            if id == 1 {
                "\u{e710}"
            } else {
                "\u{e711}"
            }
        }
        Kind::Group => {
            if id == 1 {
                "\u{e713}"
            } else {
                "\u{e74d}"
            }
        }
    }
}
impl Menu {
    fn new(kind: Kind, anchor: R, rows: Vec<(u32, String)>, h: i32) -> Self {
        let full = rows.iter().map(|(n, _)| height(*n)).sum::<i32>();
        let w = match kind {
            Kind::Exclusions | Kind::Group => 278,
            Kind::Join => 195,
            Kind::Assign(_) | Kind::Bulk => 243,
            _ => 228,
        };
        let avail = (h - anchor.1 - anchor.3 - 16).max(anchor.1 - 16).max(221);
        let mh = (full + PAD * 2).min(avail).min(h - 28);
        let x = (anchor.0 + anchor.2 - w).clamp(14, W - 14 - w);
        let y = if anchor.1 + anchor.3 + mh + 15 <= h {
            anchor.1 + anchor.3 + 4
        } else {
            anchor.1 - mh - 4
        };
        Self {
            kind,
            area: R(x, y.clamp(12, h - mh - 12), w, mh),
            rows,
            pos: None,
            pressed: None,
            offset: 0,
            full,
            active: false,
        }
    }
    fn max(&self) -> i32 {
        (self.full + PAD * 2 - self.area.3).max(0)
    }
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.area.expand(-PAD, -PAD).has(x, y) {
            return None;
        }
        let mut t = y - self.area.1 - PAD + self.offset;
        for (i, (id, _)) in self.rows.iter().enumerate() {
            t -= height(*id);
            if t < 0 {
                return (*id != 0).then_some(i);
            }
        }
        None
    }
    fn step(&mut self, delta: i32) {
        if self.rows.is_empty() {
            return;
        }
        let len = self.rows.len() as i32;
        let mut i = self
            .pos
            .map(|j| j as i32)
            .unwrap_or(if delta < 0 { 0 } else { -1 });
        for _ in 0..len {
            i = (i + delta).rem_euclid(len);
            if self.rows[i as usize].0 != 0 {
                self.pos = Some(i as usize);
                let top = self.rows[..i as usize]
                    .iter()
                    .map(|r| height(r.0))
                    .sum::<i32>();
                self.offset = self
                    .offset
                    .min(top)
                    .max(top + STEP + PAD * 2 - self.area.3)
                    .clamp(0, self.max());
                break;
            }
        }
    }
    pub fn draw(&self, c: &mut Canvas) {
        let R(x, y, w, h) = self.area;
        unsafe {
            let dc = CreateCompatibleDC(c.dc);
            let pixel = CreateCompatibleBitmap(c.dc, 1, 1);
            let old = SelectObject(dc, pixel);
            SetPixel(dc, 0, 0, rgb(0x0c1122));
            for (pad, alpha) in [(10, 6), (8, 9), (6, 15), (4, 22), (2, 27), (1, 25)] {
                let v = c.rect(R(x - pad, y - pad + 3, w + pad * 2, h + pad * 2 + 1));
                let d = sc(22 + pad * 2, c.dpi);
                let reg = CreateRoundRectRgn(v.left, v.top, v.right + 1, v.bottom + 1, d, d);
                SaveDC(c.dc);
                SelectClipRgn(c.dc, reg);
                AlphaBlend(
                    c.dc,
                    v.left,
                    v.top,
                    v.right - v.left,
                    v.bottom - v.top,
                    dc,
                    0,
                    0,
                    1,
                    1,
                    BLENDFUNCTION {
                        BlendOp: 0,
                        BlendFlags: 0,
                        SourceConstantAlpha: if c.dark { alpha + 5 } else { alpha / 2 },
                        AlphaFormat: 0,
                    },
                );
                RestoreDC(c.dc, -1);
                DeleteObject(reg);
            }
            SelectObject(dc, old);
            DeleteObject(pixel);
            DeleteDC(dc);
        }
        let (surface, line) = if c.dark {
            (0x303336, 0x565b61)
        } else {
            (PAPER, 0xdbe0eb)
        };
        c.rounded(self.area, 11, surface, line);
        c.clip(self.area.expand(-3, -PAD));
        let mut yy = y + PAD - self.offset;
        for (i, (id, label)) in self.rows.iter().enumerate() {
            let top = yy;
            yy += height(*id);
            if yy <= y + PAD || top >= y + h - PAD {
                continue;
            }
            if *id == 0 {
                c.block(R(x + 13, top + 4, w - 26, 1), BORDER);
                continue;
            }
            let danger = matches!(
                (self.kind, *id),
                (Kind::Card(_), 8) | (Kind::Group, 2) | (Kind::Tray(_), 4)
            );
            let selected = self.pos == Some(i);
            if selected {
                let bg = if danger {
                    if c.dark {
                        0x52373c
                    } else {
                        0xffeaed
                    }
                } else {
                    SOFT
                };
                c.rounded(R(x + PAD, top, w - 2 * PAD, STEP), 6, bg, bg);
            }
            let ink = if danger { RED } else { INK };
            let accent = match (self.kind, *id) {
                (Kind::Card(_), 5) => 0xd69316,
                (Kind::Card(_), 1) => BLUE,
                _ if danger => RED,
                _ if selected => BLUE,
                _ => SUB,
            };
            c.icon(R(x + 11, top, 25, STEP), symbol(self.kind, *id), 15, accent);
            let sub = matches!((self.kind, *id), (Kind::Card(_), 9));
            let hint = match (self.kind, *id) {
                (Kind::Card(_), 3) => "Ctrl+C",
                (Kind::Card(_), 4) => "Пробел",
                _ => "",
            };
            let gap = if sub {
                25
            } else if !hint.is_empty() {
                58
            } else {
                0
            };
            c.text(
                R(x + 43, top - 1, w - 56 - gap, STEP),
                label,
                14,
                if matches!((self.kind, *id), (Kind::Card(_), 1)) {
                    600
                } else {
                    400
                },
                ink,
                LEFT,
            );
            if sub {
                c.icon(R(x + w - 33, top, 21, STEP), "\u{e76c}", 11, SUB)
            }
            if !hint.is_empty() {
                c.text(R(x + w - 73, top, 56, STEP), hint, 12, 400, SUB, RIGHT)
            }
        }
        c.pop();
        if self.max() > 0 {
            let len = ((h - 12) * (h - 12) / self.full).max(16);
            c.rounded(
                R(
                    x + w - 5,
                    y + 6 + self.offset * (h - 12 - len) / self.max(),
                    3,
                    len,
                ),
                1,
                0xc6cbda,
                0xc6cbda,
            );
        }
    }
}

impl App {
    pub fn popup(&mut self, kind: Kind, rows: Vec<(u32, String)>) {
        let a = match kind {
            Kind::Card(id) | Kind::Assign(id) => Act::More(id),
            Kind::Exclusions => Act::Exclusions,
            Kind::Join => Act::Join,
            Kind::Group => Act::GroupMenu,
            Kind::Bulk => Act::MoveMany,
            _ => Act::Gear,
        };
        let anchor = self
            .hits
            .borrow()
            .iter()
            .find(|(_, action)| *action == a)
            .map(|v| v.0)
            .unwrap_or(R(W - 54, 15, 32, 32));
        self.remember();
        self.typing = false;
        self.hover = a;
        self.pressed = Act::None;
        let mut menu = Menu::new(kind, anchor, rows, self.height);
        unsafe {
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
            menu.active = GetForegroundWindow() == self.hwnd;
        }
        self.menu = Some(menu);
        self.notice.clear();
        self.redraw()
    }
    pub fn close_menu(&mut self, restore: bool) -> Option<Kind> {
        let previous = self.menu.take()?;
        self.hover = Act::None;
        self.pressed = Act::None;
        if restore {
            self.restore()
        }
        self.redraw();
        if previous.kind == Kind::Tray(true) {
            self.hide();
        }
        Some(previous.kind)
    }
    pub fn menu_event(&mut self, m: u32, w: WPARAM, l: LPARAM) -> bool {
        let (x, y) = self.point(l);
        let Some(p) = self.menu.as_mut() else {
            return false;
        };
        let at = p.at(x, y);
        let mut pick = None;
        match m {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                if !p.area.has(x, y) {
                    self.close_menu(true);
                    return true;
                }
                p.pressed = at;
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if at.is_some() && at == p.pressed.take() {
                    pick = at.map(|i| p.rows[i].0)
                }
            }
            WM_MOUSEMOVE => {
                if at == p.pos {
                    return true;
                }
                p.pos = at;
            }
            WM_MOUSEWHEEL => {
                p.offset =
                    (p.offset - ((w >> 16) as i16 as i32).signum() * STEP * 3).clamp(0, p.max());
                p.pos = None;
            }
            WM_KEYDOWN => match w as u16 {
                VK_ESCAPE => {
                    self.close_menu(true);
                    return true;
                }
                VK_UP => p.step(-1),
                VK_DOWN => p.step(1),
                VK_HOME => {
                    p.pos = None;
                    p.step(1)
                }
                VK_END => {
                    p.pos = None;
                    p.step(-1)
                }
                VK_RETURN => {
                    pick = p
                        .pos
                        .or_else(|| p.rows.iter().position(|x| x.0 != 0))
                        .map(|i| p.rows[i].0)
                }
                VK_SPACE if matches!(p.kind, Kind::Card(_)) => pick = Some(4),
                VK_RIGHT if matches!(p.kind, Kind::Card(_)) => pick = Some(9),
                VK_LEFT if matches!(p.kind, Kind::Assign(_)) => pick = Some(10),
                67 if down(VK_CONTROL) && matches!(p.kind, Kind::Card(_)) => pick = Some(3),
                _ => {}
            },
            WM_CHAR => return true,
            _ => return false,
        }
        if let Some(n) = pick {
            let k = p.kind;
            let submenu = matches!((k, n), (Kind::Card(_), 9) | (Kind::Assign(_), 10));
            self.close_menu(!submenu);
            self.choose(k, n);
        }
        self.redraw();
        true
    }
    pub fn tray_menu(&mut self) {
        let hidden = !self.visible;
        if hidden {
            self.show()
        }
        self.popup(
            Kind::Tray(hidden),
            vec![
                (
                    1,
                    if hidden {
                        "Открыть Ленту"
                    } else {
                        "Скрыть панель"
                    }
                    .into(),
                ),
                (
                    2,
                    if self.hist.paused {
                        "Возобновить историю"
                    } else {
                        "Пауза"
                    }
                    .into(),
                ),
                (3, "Параметры".into()),
                (0, String::new()),
                (4, "Выйти".into()),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fits_above_or_below() {
        for y in [0, 130, 345, 483, 565] {
            let m = Menu::new(
                Kind::Card(1),
                R(381, y, 30, 32),
                (0..8).map(|i| (i, String::new())).collect(),
                596,
            );
            assert!(
                m.area.0 >= 0
                    && m.area.0 + m.area.2 <= W
                    && m.area.1 + m.area.3 <= 596
                    && m.area.1 >= 0
            );
        }
    }
    #[test]
    fn keyboard_skips_dividers_and_scrolls() {
        let mut m = Menu::new(
            Kind::Exclusions,
            R(17, 350, 390, 30),
            (0..200).map(|i| (i, String::new())).collect(),
            546,
        );
        m.step(1);
        assert_eq!(m.pos, Some(1));
        m.step(-1);
        assert_eq!(m.pos, Some(199));
        assert_eq!(m.offset, m.max());
    }
}
