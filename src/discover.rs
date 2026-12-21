//! Local emoji catalogue and explicit GIF requests. Only the UI thread touches the clipboard.
use super::*;
use draw::*;
use media::Gif;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) const T_MEDIA: usize = 17;
const EMOJI_ROW: i32 = 49;
const GIF_ROW: i32 = 130;
const NOTO: usize = usize::MAX;

enum Response {
    Matches(Result<Vec<Gif>, String>),
    Thumb(usize, Vec<u8>),
}

struct Transfer {
    result: Receiver<Result<String, String>>,
    target: HWND,
    pid: u32,
    started: Instant,
}

#[derive(Default)]
pub(super) struct Discover {
    category: usize,
    animated: bool,
    as_link: bool,
    matches: Vec<(Gif, Option<Vec<u8>>)>,
    search: Option<Receiver<Response>>,
    transfer: Option<Transfer>,
    submitted: String,
    error: String,
    fetching: bool,
}
impl Discover {
    pub(super) fn cancel(&mut self) {
        self.transfer = None;
        self.search = None;
        self.fetching = false;
        self.matches.clear();
        self.submitted.clear();
        self.error.clear();
    }
    fn glyphs(&self, q: &str) -> Vec<&'static str> {
        if self.animated {
            if q.trim().is_empty() {
                return media::ANIMATED.to_vec();
            }
            let found = emoji::filtered(q, usize::MAX);
            return media::ANIMATED
                .iter()
                .copied()
                .filter(|s| found.iter().any(|e| e.glyph == *s) || s.contains(q.trim()))
                .collect();
        }
        emoji::filtered(q, self.category)
            .into_iter()
            .map(|e| e.glyph)
            .collect()
    }
}

fn pid(hwnd: HWND) -> u32 {
    let mut p = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut p);
    }
    p
}

fn owned_name(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.strip_prefix("lenta-")
        .and_then(|s| s.strip_suffix(".gif"))
        .is_some_and(|stamp| stamp.len() == 32 && stamp.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn store_file(bytes: &[u8]) -> std::io::Result<String> {
    use std::os::windows::fs::MetadataExt;
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(std::io::ErrorKind::NotFound)?);
    if !base.is_absolute() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let app = base.join("LentaClip");
    let dir = app.join("GIF");
    for folder in [&app, &dir] {
        fs::create_dir_all(folder)?;
        if fs::symlink_metadata(folder)?.file_attributes() & 0x400 != 0 {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
    }
    // Keep file drops usable while the target app reads them. Sweep only our own
    // timestamped regular files, never links, subdirectories or user-named files.
    for entry in fs::read_dir(&dir)?.flatten() {
        let path = entry.path();
        if !owned_name(&path) {
            continue;
        }
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if meta.is_file()
                && meta.file_attributes() & 0x400 == 0
                && meta
                    .modified()
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|d| d.as_secs() > 86400)
            {
                let _ = fs::remove_file(&path);
            }
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = dir.join(format!("lenta-{now:032x}.gif"));
    let name = path
        .to_str()
        .ok_or(std::io::ErrorKind::InvalidData)?
        .to_owned();
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let result = f.write_all(bytes);
    drop(f);
    if let Err(e) = result {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(name)
}
fn clean_url(url: &str, source: bool) -> bool {
    if url.len() > 2048
        || url.chars().any(|c| {
            c.is_control() || c.is_whitespace() || matches!(c, '\\' | '?' | '#' | '"' | '<' | '>')
        })
    {
        return false;
    }
    if source {
        url.starts_with("https://commons.wikimedia.org/wiki/File:")
            || url == "https://googlefonts.github.io/noto-emoji-animation/"
    } else {
        (url.starts_with("https://upload.wikimedia.org/wikipedia/commons/")
            || url.starts_with("https://fonts.gstatic.com/s/e/notoemoji/latest/"))
            && url.to_ascii_lowercase().ends_with(".gif")
    }
}
impl App {
    pub(super) fn media_height(&self) -> i32 {
        if self.tab == 4 {
            self.discover.glyphs(&self.query).len().div_ceil(8) as i32 * EMOJI_ROW
        } else {
            self.discover.matches.len().div_ceil(3) as i32 * GIF_ROW
        }
    }
    pub(super) fn media_enter(&mut self) {
        if self.tab == 5 {
            self.action(Act::Fetch)
        } else if !self.discover.animated && !self.discover.glyphs(&self.query).is_empty() {
            self.action(Act::Emoji(0))
        } else if self.discover.animated {
            self.toast("Выберите эмодзи для анимации")
        }
    }
    fn fetch_gifs(&mut self) {
        if self.preview {
            self.toast("Поиск GIF доступен в обычном режиме");
            return;
        }
        if self.discover.fetching {
            self.toast("Уже ищем GIF…");
            return;
        }
        let term = self.query.trim().to_string();
        if term.is_empty() {
            self.begin_input();
            self.toast("Введите запрос и нажмите Enter");
            return;
        }
        if term.chars().count() > 100 || term.chars().any(char::is_control) {
            self.toast("Сократите запрос до 100 знаков");
            return;
        }
        self.discover.cancel();
        self.discover.submitted = term.clone();
        self.scroll = 0;
        let (tx, rx) = mpsc::channel();
        let task = thread::Builder::new()
            .name("LentaClip GIF".into())
            .spawn(move || {
                let list = media::search(&term);
                let Ok(rows) = list else {
                    let _ = tx.send(Response::Matches(list));
                    return;
                };
                if tx.send(Response::Matches(Ok(rows.clone()))).is_err() {
                    return;
                }
                // Two workers, maximum 12 images. Do not queue work for non-visible queries.
                thread::scope(|scope| {
                    for start in 0..2 {
                        let rows = &rows;
                        let tx = &tx;
                        scope.spawn(move || {
                            for i in (start..rows.len()).step_by(2) {
                                let dib = media::thumbnail(&rows[i]).unwrap_or_default();
                                if tx.send(Response::Thumb(i, dib)).is_err() {
                                    break;
                                }
                            }
                        });
                    }
                });
            });
        if task.is_err() {
            self.toast("Не удалось запустить поиск");
            return;
        }
        self.discover.fetching = true;
        self.discover.search = Some(rx);
        self.timer(T_MEDIA, 45);
    }
    fn send_gif(&mut self, g: Gif) {
        if !clean_url(&g.url, false) {
            self.toast("Ссылка на GIF не подходит");
            return;
        }
        if self.discover.as_link {
            self.send(
                Payload {
                    text: g.url,
                    ..Default::default()
                },
                true,
                0,
            );
            return;
        }
        if self.preview {
            self.toast("Загрузка GIF доступна в обычном режиме");
            return;
        }
        if self.discover.transfer.is_some() {
            self.toast("GIF уже загружается");
            return;
        }
        self.remember();
        self.restore();
        let target = self.target;
        let fg = unsafe { GetForegroundWindow() };
        if !self.valid() || (!fg.is_null() && fg != self.hwnd && fg != target) {
            self.toast("Сначала выберите место для вставки");
            return;
        }
        let (tx, rx) = mpsc::channel();
        let task = thread::Builder::new()
            .name("LentaClip Download".into())
            .spawn(move || {
                let result = media::download(&g.url).and_then(|bytes| {
                    store_file(&bytes).map_err(|_| "Не удалось сохранить GIF".to_string())
                });
                let _ = tx.send(result);
            });
        if task.is_err() {
            self.toast("Не удалось начать загрузку");
            return;
        }
        self.discover.transfer = Some(Transfer {
            result: rx,
            target,
            pid: pid(target),
            started: Instant::now(),
        });
        self.timer(T_MEDIA, 45);
        self.toast("Загружаем GIF…");
    }
    pub(super) fn receive_media(&mut self) {
        if !self.visible || self.tab < 4 || self.settings {
            self.discover.cancel();
            self.stop(T_MEDIA);
            return;
        }
        while let Some(rx) = &self.discover.search {
            match rx.try_recv() {
                Ok(Response::Matches(res)) => {
                    self.discover.fetching = false;
                    match res {
                        Ok(list) => {
                            self.discover.matches = list.into_iter().map(|g| (g, None)).collect()
                        }
                        Err(e) => self.discover.error = e,
                    }
                    self.scroll = 0;
                }
                Ok(Response::Thumb(i, dib)) => {
                    if let Some((_, d)) = self.discover.matches.get_mut(i) {
                        *d = Some(dib)
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.discover.search = None;
                    if self.discover.fetching {
                        self.discover.fetching = false;
                        self.discover.error = "Поиск прервался. Попробуйте ещё раз".into();
                    }
                }
            }
            self.redraw();
        }
        if let Some(task) = self.discover.transfer.take() {
            let fg = unsafe { GetForegroundWindow() };
            if (fg == self.hwnd || fg.is_null())
                && task.started.elapsed().as_millis() < 280
                && !self.typing
            {
                self.discover.transfer = Some(task);
            } else if self.target != task.target
                || !self.valid()
                || fg != task.target
                || task.pid == 0
                || pid(fg) != task.pid
            {
                self.toast("Окно сменилось. Выберите GIF ещё раз");
            } else {
                match task.result.try_recv() {
                    Ok(Ok(path)) => {
                        // Pin the target to the original HWND even if focus changes
                        // between this check and the application's queued Ctrl+V.
                        let old_len = self.pending.len();
                        self.send(
                            Payload {
                                files: vec![path],
                                ..Default::default()
                            },
                            false,
                            0,
                        );
                        if self.pending.len() > old_len
                            && self.pending.back().is_some_and(|p| p.target != task.target)
                        {
                            self.pending.pop_back();
                            self.toast("Окно сменилось. Выберите GIF ещё раз");
                        } else if self.pending.len() > old_len {
                            self.notice.clear();
                            self.redraw();
                        }
                    }
                    Ok(Err(err)) => self.toast(&err),
                    Err(TryRecvError::Empty) => self.discover.transfer = Some(task),
                    Err(TryRecvError::Disconnected) => self.toast("Загрузка GIF прервалась"),
                }
            }
        }
        if self.discover.search.is_none() && self.discover.transfer.is_none() {
            self.stop(T_MEDIA);
        }
    }
    pub(super) fn media_action(&mut self, a: Act) {
        match a {
            Act::Category(i) if i < emoji::CATEGORIES.len() => {
                self.discover.category = i;
                self.query.clear();
                self.scroll = 0;
            }
            Act::Animated => {
                self.discover.transfer = None;
                self.discover.animated = !self.discover.animated;
                self.query.clear();
                self.scroll = 0;
            }
            Act::MediaMode => {
                self.discover.transfer = None;
                self.discover.as_link = !self.discover.as_link;
            }
            Act::Fetch => self.fetch_gifs(),
            Act::Emoji(i) => {
                if let Some(&glyph) = self.discover.glyphs(&self.query).get(i) {
                    if self.discover.animated {
                        if let Some(g) = media::animated(glyph) {
                            self.send_gif(g)
                        }
                    } else {
                        self.send(
                            Payload {
                                text: glyph.into(),
                                ..Default::default()
                            },
                            true,
                            0,
                        )
                    }
                }
            }
            Act::Gif(i) => {
                if let Some((g, _)) = self.discover.matches.get(i) {
                    self.send_gif(g.clone())
                }
            }
            Act::Attribution(i) => {
                if self.preview {
                    self.toast("В деморежиме буфер остаётся как был");
                    return;
                }
                let source = if i == NOTO {
                    media::animated("😀").map(|g| g.source)
                } else {
                    self.discover.matches.get(i).map(|(g, _)| g.source.clone())
                };
                if let Some(url) = source.filter(|s| clean_url(s, true)) {
                    if clipboard::write(
                        self.hwnd,
                        &Payload {
                            text: url,
                            ..Default::default()
                        },
                        true,
                    ) {
                        self.seq = clipboard::sequence();
                        self.toast("Ссылка на источник скопирована");
                    } else {
                        self.toast("Не удалось скопировать ссылку")
                    }
                }
            }
            _ => {}
        }
        self.redraw();
    }

    fn media_empty(&self, c: &mut Canvas, icon: &str, title: &str, msg: &str) {
        let y = (self.list_top() + self.height - 53) / 2;
        c.rounded(R(W / 2 - 28, y - 80, 56, 56), 16, SOFT, SOFT);
        c.icon(R(W / 2 - 28, y - 80, 56, 56), icon, 24, BLUE);
        c.text(R(12, y - 12, W - 24, 29), title, 17, 600, INK, CENTER);
        c.para(R(38, y + 25, W - 76, 77), msg, 14, SUB, CENTER);
    }
    fn media_mode(&self, c: &mut Canvas, x: i32) {
        let link = self.discover.as_link;
        let area = R(x, 156, 161, 29);
        c.rounded(area, 8, PAPER, BORDER);
        for (i, t) in ["Файл GIF", "Ссылка"].iter().enumerate() {
            let r = R(x + 2 + 79 * i as i32, 158, 78, 25);
            let active = link == (i == 1);
            if active {
                c.rounded(r, 6, SOFT, SOFT)
            } else if self.hit(r, Act::MediaMode) {
                c.rounded(r, 6, HOT, HOT)
            }
            c.text(r, t, 12, 600, if active { BLUE } else { SUB }, CENTER);
        }
    }
    fn emoji_grid(&self, c: &mut Canvas, top: i32, bottom: i32) {
        let d = &self.discover;
        if d.animated {
            c.text(
                R(17, 154, 229, 33),
                "Анимации Google Noto",
                14,
                600,
                INK,
                LEFT,
            );
            self.media_mode(c, W - 176);
        } else {
            let mut x = 12;
            for (i, (&label, width)) in emoji::CATEGORIES
                .iter()
                .zip([68, 64, 70, 60, 80, 61])
                .enumerate()
            {
                let r = R(x, 156, width, 29);
                let hovered = self.hit(r, Act::Category(i));
                let active = d.category == i && self.query.trim().is_empty();
                if hovered || active {
                    let fill = if active { SOFT } else { PAPER };
                    c.rounded(r, 8, fill, fill)
                }
                c.text(
                    r,
                    label,
                    13,
                    if active { 600 } else { 500 },
                    if active || hovered { BLUE } else { SUB },
                    CENTER,
                );
                x += width + 1;
            }
        }
        let list = d.glyphs(&self.query);
        c.clip(R(0, top, W, bottom - top));
        let base = R(14, top + 4 - self.scroll, W - 28, self.media_height());
        if list.is_empty() {
            self.media_empty(
                c,
                "\u{e721}",
                "Таких эмодзи нет",
                "Попробуйте другое слово на русском или английском.",
            );
        } else {
            c.rounded(base, 12, PAPER, BORDER);
            for (i, glyph) in list.iter().enumerate() {
                let y = base.1 + (i as i32 / 8) * EMOJI_ROW;
                if y >= bottom {
                    break;
                }
                if y + EMOJI_ROW <= top {
                    continue;
                }
                let r = R(17 + (i as i32 % 8) * 50, y + 2, 48, 45);
                let hover = self.hit(r, Act::Emoji(i));
                if hover || self.typing && i == 0 && !d.animated {
                    c.rounded(r, 9, SOFT, SOFT)
                }
                emoji::render(c, r, glyph, 26);
            }
        }
        c.pop();
        self.button(
            c,
            R(14, bottom + 10, 150, 33),
            if d.animated {
                "Обычные эмодзи"
            } else {
                "Анимации GIF"
            },
            Act::Animated,
            false,
        );
        if d.animated {
            let source = R(184, bottom + 9, W - 202, 35);
            let hover = self.hit(source, Act::Attribution(NOTO));
            c.text(
                source,
                if d.transfer.is_some() {
                    "Загружаем GIF…"
                } else {
                    "Ссылка на источник"
                },
                13,
                500,
                if hover { BLUE } else { SUB },
                RIGHT,
            );
        } else {
            c.text(
                R(174, bottom + 9, W - 191, 35),
                &format!("{}   ·   Нажмите, чтобы вставить", list.len()),
                13,
                500,
                SUB,
                RIGHT,
            );
        }
    }
    fn gif_grid(&self, c: &mut Canvas, top: i32, bottom: i32) {
        let d = &self.discover;
        self.button(
            c,
            R(14, 156, 111, 29),
            if d.fetching {
                "Поиск…"
            } else {
                "Найти GIF"
            },
            Act::Fetch,
            true,
        );
        c.text(R(130, 155, 119, 31), "Вставить как", 13, 500, SUB, RIGHT);
        self.media_mode(c, W - 176);
        c.clip(R(0, top, W, bottom - top));
        if d.fetching {
            self.media_empty(c, "\u{e895}", "Ищем GIF…", "Wikimedia Commons")
        } else if !d.error.is_empty() {
            self.media_empty(c, "\u{e7ba}", "Не удалось найти GIF", &d.error)
        } else if d.submitted.is_empty() {
            self.media_empty(c,"\u{e721}","Поиск GIF","Попробуйте «кот» или «танец». Лента отправит запрос на Wikimedia Commons, когда вы нажмёте Enter или «Найти GIF».")
        } else if d.matches.is_empty() {
            self.media_empty(
                c,
                "\u{e721}",
                "По этому запросу ничего нет",
                "Попробуйте другое слово, например на английском.",
            );
        }
        for (i, (g, dib)) in d.matches.iter().enumerate() {
            let y = top + 4 - self.scroll + (i as i32 / 3) * GIF_ROW;
            if y >= bottom {
                break;
            }
            if y + GIF_ROW < top {
                continue;
            }
            let x = 14 + (i % 3) as i32 * 137;
            let rect = R(x, y, 130, GIF_ROW - 7);
            let hot = self.hit(rect, Act::Gif(i));
            c.rounded(
                rect,
                10,
                if hot { HOT } else { PAPER },
                if hot { BLUE } else { BORDER },
            );
            let thumb = R(x + 6, y + 5, 118, 82);
            match dib {
                Some(bytes) if !bytes.is_empty() => c.image(thumb, bytes),
                Some(_) => c.text(thumb, "GIF", 17, 600, BLUE, CENTER),
                None => c.text(thumb, "…", 20, 600, SUB, CENTER),
            }
            c.text(R(x + 8, y + 90, 85, 26), &g.title, 12, 500, INK, LEFT);
            self.glyph(
                c,
                R(x + 96, y + 90, 28, 26),
                "\u{e71b}",
                Act::Attribution(i),
            );
        }
        c.pop();
        let note = if d.transfer.is_some() {
            "Загружаем GIF…".into()
        } else if d.submitted.is_empty() || d.fetching {
            "Wikimedia Commons".into()
        } else {
            format!("{} GIF   ·   {}", d.matches.len(), d.submitted)
        };
        c.text(R(15, bottom + 8, 204, 37), &note, 13, 500, SUB, LEFT);
        c.icon(R(224, bottom + 8, 23, 37), "\u{e71b}", 14, BLUE);
        c.text(
            R(249, bottom + 8, W - 261, 37),
            "Ссылка на источник",
            13,
            500,
            SUB,
            LEFT,
        );
    }
    pub(super) fn media_view(&self, c: &mut Canvas) {
        let top = self.list_top();
        let bottom = self.height - 53;
        c.block(R(0, bottom, W, 53), PAPER);
        c.block(R(0, bottom, W, 1), BORDER);
        if self.tab == 4 {
            self.emoji_grid(c, top, bottom)
        } else {
            self.gif_grid(c, top, bottom)
        }
        let max = self.max_scroll();
        if max > 0 {
            let size = bottom - top;
            let len = (size * size / (size + max)).max(28);
            let y = top + (size - len) * self.scroll.clamp(0, max) / max;
            let hover = self.hit(R(W - 12, top, 12, size), Act::Bar);
            let fill = if hover { BLUE } else { 0xb7bece };
            c.rounded(R(W - 8, y, 4, len), 2, fill, fill);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_controlled_cache_names() {
        assert!(owned_name(Path::new(
            "lenta-00000000000000000000000000000001.gif"
        )));
        assert!(!owned_name(Path::new("lenta-my.gif")));
        assert!(!owned_name(Path::new(
            "lenta-00000000000000000000000000000001.png"
        )));
    }
    #[test]
    fn gif_links_must_be_known_https_sources() {
        let g = media::animated("😀").unwrap();
        assert!(clean_url(&g.url, false) && clean_url(&g.source, true));
        assert!(!clean_url(
            "https://fonts.gstatic.com@other/s/e/notoemoji/latest/aa/512.gif",
            false
        ));
        assert!(!clean_url(
            "https://commons.wikimedia.org/wiki/File:test.gif\nhttps://example.com",
            true
        ));
    }
}
