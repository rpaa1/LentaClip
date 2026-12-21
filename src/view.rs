use super::*;
use draw::*;

fn elapsed(t: u64) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .saturating_sub(t);
    match secs {
        0..=59 => "сейчас".into(),
        60..=3599 => format!("{} мин", secs / 60),
        3600..=86399 => format!("{} ч", secs / 3600),
        _ => format!("{} дн", secs / 86400),
    }
}
fn display(p: &Payload) -> String {
    if let Some(path) = p.files.first() {
        let single = path.rsplit(['\\', '/']).next().unwrap_or(path);
        if p.files.len() > 1 {
            format!("{}   +{}", single, p.files.len() - 1)
        } else {
            single.into()
        }
    } else if let Some((w, h)) = clipboard::dib_size(&p.dib) {
        format!("Изображение  ·  {w} × {h}")
    } else {
        let s = p
            .text
            .chars()
            .take(200)
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if s.is_empty() {
            "Пробелы и переносы строк".to_string()
        } else {
            s
        }
    }
}
fn source(item: &Item) -> String {
    let src = item.source.strip_suffix(".exe").unwrap_or(&item.source);
    let name = match src.to_ascii_lowercase().as_str() {
        "explorer" => "Проводник",
        "notepad" => "Блокнот",
        "msedge" => "Edge",
        "powerpnt" => "PowerPoint",
        "winword" => "Word",
        "code" => "VS Code",
        "" => "Буфер",
        _ => src,
    };
    let mut s = format!("{}   ·   {}", name, elapsed(item.time));
    if !item.folder.is_empty() {
        s.push_str("   ·   ");
        s.push_str(&item.folder)
    }
    s
}

impl App {
    pub(super) fn hit(&self, r: R, a: Act) -> bool {
        self.hits.borrow_mut().push((r, a));
        self.hover == a
    }
    pub(super) fn glyph(&self, c: &mut Canvas, r: R, g: &str, a: Act) {
        let h = self.hit(r, a);
        if h {
            c.rounded(r, 7, SOFT, SOFT)
        }
        c.icon(r, g, 16, if h { BLUE } else { SUB });
    }
    pub(super) fn trash_button(&self, c: &mut Canvas, r: R, action: Act) {
        let hover = self.hit(r, action);
        if hover {
            let b = if self.dark { 0x51383d } else { 0xffeaeb };
            c.rounded(r, 6, b, b);
        }
        c.icon(r, "\u{e74d}", 15, if hover { RED } else { SUB });
    }
    pub(super) fn button(&self, c: &mut Canvas, r: R, t: &str, a: Act, primary: bool) {
        let h = self.hit(r, a);
        let b = match (primary, h) {
            (true, true) => 0x3e43bc,
            (true, false) => BLUE,
            (false, true) => SOFT,
            _ => PAPER,
        };
        c.rounded(r, 8, b, if primary { b } else { BORDER });
        c.text(r, t, 13, 600, if primary { INVERSE } else { INK }, CENTER);
    }
    fn title(&self, c: &mut Canvas) {
        let w = W;
        c.block(R(0, 0, w, 58), PAPER);
        c.icon(R(14, 12, 28, 32), "\u{e77f}", 21, BLUE);
        c.text(R(47, 9, 162, 36), "Буфер обмена", 19, 650, INK, LEFT);
        let pin = R(w - 213, 12, 125, 31);
        let on = self.hist.top;
        let hovered = self.hit(pin, Act::Top);
        let bg = if on {
            if hovered {
                0x4146bf
            } else {
                BLUE
            }
        } else if hovered {
            SOFT
        } else {
            BG
        };
        c.rounded(pin, 8, bg, if on { bg } else { BORDER });
        let t = if on { INVERSE } else { INK };
        c.icon(
            R(pin.0 + 7, 12, 22, 31),
            if on { "\u{e77a}" } else { "\u{e718}" },
            14,
            t,
        );
        c.text(
            R(pin.0 + 30, 11, 90, 32),
            if on {
                "Закреплено"
            } else {
                "Закрепить"
            },
            13,
            600,
            t,
            CENTER,
        );
        self.glyph(
            c,
            R(w - 79, 12, 31, 31),
            if self.settings {
                "\u{e72b}"
            } else {
                "\u{e713}"
            },
            Act::Gear,
        );
        self.glyph(c, R(w - 42, 12, 31, 31), "\u{e711}", Act::Hide);
    }
    fn body(&self, c: &mut Canvas) {
        let h = self.height;
        let bottom = h - 53;
        c.block(R(0, 54, W, 92), PAPER);
        let r = R(16, 58, W - 32, 37);
        let hover = self.hit(r, Act::Search);
        c.rounded(
            r,
            9,
            if self.typing { PAPER } else { BG },
            if hover || self.typing { BLUE } else { BORDER },
        );
        c.icon(
            R(23, 58, 29, 37),
            "\u{e721}",
            15,
            if self.typing { BLUE } else { SUB },
        );
        let placeholder = match self.tab {
            3 if self.folder.is_empty() => "Найти папку",
            4 => "Найти эмодзи",
            5 => "Поиск GIF на Wikimedia Commons",
            _ => "Поиск по истории",
        };
        let text = self.input();
        if text.is_empty() && !self.typing {
            c.text(R(57, 57, W - 120, 38), placeholder, 14, 400, SUB, LEFT)
        } else {
            let s = if self.typing {
                format!("{}│", tail(text, 38))
            } else {
                text.to_owned()
            };
            c.text(R(56, 57, W - 120, 38), &s, 14, 400, INK, LEFT);
        }
        if !text.is_empty() || self.typing {
            self.glyph(c, R(W - 50, 62, 28, 29), "\u{e711}", Act::Erase)
        } else {
            c.text(
                R(W - 142, 58, 113, 37),
                self.shortcut(),
                12,
                500,
                SUB,
                RIGHT,
            );
        }
        c.block(R(0, 145, W, 1), BORDER);
        let count = self.ids.len();
        c.block(R(0, 96, W, 54), PAPER);
        for (i, x, width, icon, name) in [
            (0, 9, 69, "\u{e823}", "История"),
            (1, 78, 85, "\u{e734}", "Избранное"),
            (3, 163, 64, "\u{e8b7}", "Папки"),
            (2, 227, 77, "\u{e8fd}", "Очередь"),
            (4, 304, 70, "\u{e76e}", "Эмодзи"),
            (5, 374, 49, "\u{e714}", "GIF"),
        ] {
            let active = self.tab == i;
            let hover = self.hit(R(x, 99, width, 53), Act::Tab(i));
            let col = if active || hover { BLUE } else { SUB };
            c.icon(R(x, 100, width, 24), icon, 16, col);
            c.text(R(x, 122, width, 22), name, 12, 600, col, CENTER);
            if active {
                c.rounded(R(x + 4, 147, width - 8, 3), 1, BLUE, BLUE)
            }
        }
        c.block(R(0, 150, W, 1), BORDER);
        if self.tab >= 4 {
            self.media_view(c);
            return;
        }
        let top = self.list_top();
        if self.tab == 3 && self.folder.is_empty() {
            self.folders_view(c);
            return;
        }
        if self.tab == 2 {
            c.text(
                R(18, 153, 310, 36),
                &format!("В очереди   ·   {}", self.queue.len()),
                13,
                500,
                SUB,
                LEFT,
            );
            if !self.queue.is_empty() {
                self.button(c, R(W - 92, 158, 76, 28), "Сброс", Act::Reset, false);
            }
        } else {
            self.list_header(c)
        }
        let list = R(0, top, W, bottom - top);
        c.clip(list);
        let start = (self.scroll / ROW).max(0) as usize;
        for (i, id) in self.ids.iter().enumerate().skip(start) {
            let y = top + 8 + i as i32 * ROW - self.scroll;
            if y >= bottom {
                break;
            }
            let Some(it) = self.hist.get(*id) else {
                continue;
            };
            let row = R(14, y, W - 28, ROW - 7);
            let hot = self.hit(row, Act::Item(*id));
            let index = self
                .queue
                .iter()
                .position(|v| v == id)
                .filter(|_| self.tab == 2);
            let checked = self.selecting && self.chosen.contains(id);
            let active = checked || index.is_some() || self.typing && i == self.cursor;
            let col = if active {
                0xf3f3ff
            } else if hot {
                HOT
            } else {
                PAPER
            };
            c.rounded(row, 11, col, if active || hot { 0xa8adf2 } else { BORDER });
            let tile = R(26, y + 13, 43, 43);
            let p = &it.data;
            if self.selecting {
                c.rounded(
                    R(36, y + 23, 22, 22),
                    5,
                    if checked { BLUE } else { PAPER },
                    if checked { BLUE } else { SUB },
                );
                if checked {
                    c.icon(R(36, y + 23, 22, 22), "\u{e73e}", 15, INVERSE)
                }
            } else if let Some(n) = index {
                c.rounded(tile, 10, BLUE, BLUE);
                c.text(tile, &(n + 1).to_string(), 17, 600, INVERSE, CENTER);
            } else if !p.dib.is_empty() {
                c.rounded(tile, 7, BG, BORDER);
                c.image(tile.expand(-1, -1), &p.dib);
            } else {
                let (bg, fg, g) = if !p.files.is_empty() {
                    (0xfff2da, 0xb56c08, "\u{e8b7}")
                } else if p.text.starts_with("https://") || p.text.starts_with("http://") {
                    (0xe2f6f3, 0x138077, "\u{e71b}")
                } else if !p.html.is_empty() || !p.rtf.is_empty() {
                    (0xe5efff, 0x3168b7, "\u{e8a5}")
                } else {
                    (SOFT, BLUE, "\u{e8d2}")
                };
                c.rounded(tile, 9, bg, bg);
                c.icon(tile, g, 19, fg);
            }
            c.text(
                R(
                    81,
                    y + 9,
                    if self.selecting { W - 112 } else { W - 203 },
                    26,
                ),
                &display(p),
                15,
                600,
                INK,
                LEFT,
            );
            c.text(
                R(
                    81,
                    y + 36,
                    if self.selecting { W - 112 } else { W - 203 },
                    22,
                ),
                &source(it),
                12,
                400,
                SUB,
                LEFT,
            );
            if self.selecting {
                continue;
            }
            self.trash_button(c, R(W - 82, y + 18, 29, 32), Act::Delete(*id));
            let st = R(W - 113, y + 18, 30, 32);
            let highlight = self.hit(st, Act::Star(*id));
            c.icon(
                st,
                if it.pinned { "\u{e735}" } else { "\u{e734}" },
                16,
                if it.pinned {
                    0xd69316
                } else if highlight {
                    BLUE
                } else {
                    0x818ba2
                },
            );
            self.glyph(c, R(W - 51, y + 18, 29, 32), "\u{e712}", Act::More(*id));
        }
        if count == 0 {
            let cy = top + (bottom - top) / 2;
            let (g, t, msg) = if !self.query.is_empty() {
                (
                    "\u{e721}",
                    "Ничего не найдено",
                    "Попробуйте другое слово или имя приложения.",
                )
            } else if self.tab == 3 {
                (
                    "\u{e8b7}",
                    "Папка пока пуста",
                    "Откройте меню карточки в истории и выберите «В папку».",
                )
            } else if self.tab == 1 {
                (
                    "\u{e734}",
                    "В избранном пока пусто",
                    "Нажмите звёздочку на карточке, чтобы сохранить её здесь.",
                )
            } else if self.hist.paused {
                (
                    "\u{e769}",
                    "История на паузе",
                    "Нажмите «Возобновить», чтобы снова запоминать то, что вы копируете.",
                )
            } else {
                (
                    "\u{e77f}",
                    "История пока пуста",
                    "Выделите текст, картинку или файл и нажмите Ctrl+C.",
                )
            };
            c.rounded(R(W / 2 - 30, cy - 90, 60, 60), 18, SOFT, SOFT);
            c.icon(R(W / 2 - 30, cy - 90, 60, 60), g, 27, BLUE);
            c.text(R(10, cy - 17, W - 20, 30), t, 18, 600, INK, CENTER);
            c.para(R(47, cy + 20, W - 94, 62), msg, 14, SUB, CENTER);
            if self.hist.paused && !self.hist.load_failed {
                self.button(c, R(127, cy + 69, 178, 32), "Возобновить", Act::Pause, true)
            } else if self.query.is_empty() && self.tab == 0 {
                c.text(
                    R(20, cy + 75, W - 40, 24),
                    "Нажмите на карточку, чтобы вставить",
                    13,
                    500,
                    BLUE,
                    CENTER,
                )
            }
        }
        c.pop();
        let max = self.max_scroll();
        if max > 0 {
            let len = ((list.3 as f64).powi(2) / (max + list.3) as f64).max(28.) as i32;
            let y = top + (list.3 - len) * self.scroll / max;
            c.rounded(R(W - 8, y, 4, len), 2, 0xc6cbda, 0xc6cbda);
            self.hit(R(W - 13, top, 13, list.3), Act::Bar);
        }
        c.block(R(0, bottom, W, 53), PAPER);
        c.block(R(0, bottom, W, 1), BORDER);
        if self.selecting {
            self.selection_bar(c, bottom);
            return;
        }
        if self.tab == 2 {
            let selected = !self.queue.is_empty();
            self.button(
                c,
                R(14, bottom + 10, 190, 33),
                "Вставить следующий",
                Act::Next,
                selected,
            );
            self.button(
                c,
                R(211, bottom + 10, W - 225, 33),
                "Вставить вместе   ▾",
                Act::Join,
                false,
            );
        } else {
            let active = !self.hist.paused;
            let st = if active {
                "Приостановить"
            } else {
                "Возобновить"
            };
            let hover = self.hit(R(11, bottom + 5, 189, 42), Act::Pause);
            c.icon(
                R(16, bottom + 7, 23, 39),
                if active { "\u{e769}" } else { "\u{e768}" },
                14,
                if active { GREEN } else { RED },
            );
            c.text(
                R(43, bottom, 163, 51),
                st,
                13,
                500,
                if hover { BLUE } else { SUB },
                LEFT,
            );
            let hover = self.hit(R(210, bottom + 3, W - 220, 46), Act::Plain);
            c.text(
                R(212, bottom, 155, 51),
                "Без оформления",
                13,
                500,
                if hover { BLUE } else { SUB },
                RIGHT,
            );
            c.switch(W - 51, bottom + 16, self.hist.plain);
        }
    }

    fn dialog(&self, c: &mut Canvas) {
        if self.edit == Edit::Limit {
            return self.limit_dialog(c);
        }
        if matches!(
            self.edit,
            Edit::GroupLimit | Edit::DropGroup(_) | Edit::DeleteSelected | Edit::ConfirmMove
        ) {
            return self.group_dialog(c);
        }
        let h = self.height;
        let y = 86;
        c.rounded(R(14, y, W - 28, h - y - 17), 12, PAPER, BORDER);
        let title = match self.edit {
            Edit::Folder(_) => "Новая папка",
            Edit::Exclude => "Исключить приложение",
            Edit::Confirm => "Очистить историю?",
            Edit::Preview(_) => "Предпросмотр",
            _ => "",
        };
        c.text(R(31, y + 15, W - 62, 34), title, 18, 650, INK, LEFT);
        if let Edit::Preview(id) = self.edit {
            if let Some(item) = self.hist.get(id) {
                c.text(R(31, y + 50, W - 62, 22), &source(item), 13, 400, SUB, LEFT);
                let r = R(31, y + 88, W - 62, h - 260);
                let p = &item.data;
                if !p.dib.is_empty() {
                    c.image(r, &p.dib)
                } else {
                    let text = if p.files.is_empty() {
                        p.text.chars().take(4096).collect::<String>()
                    } else {
                        p.files.join("\n")
                    };
                    c.clip(r);
                    c.para(
                        R(r.0, r.1 - self.preview_pos, r.2, 12000),
                        &text,
                        15,
                        INK,
                        LEFT,
                    );
                    c.pop();
                }
            }
            self.button(c, R(31, h - 72, 153, 36), "Назад", Act::Cancel, false);
            self.button(
                c,
                R(195, h - 72, W - 226, 36),
                "Вставить",
                Act::Accept,
                true,
            );
            return;
        }
        let info=match self.edit{
        Edit::Folder(_)=>"Как назвать папку? Лимит можно задать позже.",
        Edit::Exclude=>"Введите имя файла, например brave.exe. Лента перестанет запоминать новые копирования из этой программы.",
        _=>"Лента удалит все записи, кроме избранных. Файлы на диске останутся.",
    };
        c.para(R(31, y + 62, W - 62, 64), info, 14, SUB, LEFT);
        if self.edit != Edit::Confirm {
            let r = R(31, y + 137, W - 62, 41);
            self.hit(r, Act::Search);
            c.rounded(r, 7, BG, BLUE);
            c.text(
                r.expand(-11, 0),
                &format!(
                    "{}{}",
                    tail(&self.draft, 32),
                    if self.typing { "│" } else { "" }
                ),
                15,
                400,
                INK,
                LEFT,
            );
        }
        self.button(c, R(31, y + 209, 150, 37), "Отмена", Act::Cancel, false);
        self.button(
            c,
            R(193, y + 209, W - 224, 37),
            if self.edit == Edit::Confirm {
                "Очистить"
            } else {
                "Сохранить"
            },
            Act::Accept,
            true,
        );
    }
    pub unsafe fn paint(&self) {
        let mut ps = zeroed();
        let dc = BeginPaint(self.hwnd, &mut ps);
        if dc.is_null() {
            return;
        }
        let mut bounds: RECT = zeroed();
        GetClientRect(self.hwnd, &mut bounds);
        let mem = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, bounds.right, bounds.bottom);
        let prev = SelectObject(mem, bmp);
        let mut c = Canvas::new(mem, self.dpi, self.dark);
        self.hits.borrow_mut().clear();
        c.block(R(0, 0, W + 2, self.height + 2), BG);
        self.title(&mut c);
        if self.edit != Edit::Search {
            self.dialog(&mut c)
        } else if self.settings {
            self.options(&mut c)
        } else {
            self.body(&mut c)
        }
        if !self.notice.is_empty() {
            let y = self.height - 103;
            c.rounded(R(26, y, W - 52, 39), 9, INK, INK);
            c.text(R(33, y, W - 66, 39), &self.notice, 13, 600, PAPER, CENTER);
        }
        if let Some(ref menu) = self.menu {
            menu.draw(&mut c)
        }
        drop(c);
        BitBlt(dc, 0, 0, bounds.right, bounds.bottom, mem, 0, 0, SRCCOPY);
        SelectObject(mem, prev);
        DeleteObject(bmp);
        DeleteDC(mem);
        EndPaint(self.hwnd, &ps);
    }
}
fn tail(s: &str, n: usize) -> &str {
    s.char_indices()
        .rev()
        .nth(n - 1)
        .map(|(i, _)| &s[i..])
        .unwrap_or(s)
}
