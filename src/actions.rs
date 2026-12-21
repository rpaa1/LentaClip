use super::*;

fn joined(history: &History, queue: &[u64], sep: &str) -> Option<Payload> {
    if queue.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for id in queue {
        let p = &history.get(*id)?.data;
        if p.text.is_empty() {
            return None;
        }
        parts.push(p.text.as_str());
    }
    let text = parts.join(sep);
    if text.len() > 2 * 1024 * 1024 {
        return None;
    }
    Some(Payload {
        text,
        ..Default::default()
    })
}
impl App {
    fn paste_id(&mut self, id: u64, plain: bool, n: usize) {
        if let Some(item) = self.hist.get(id) {
            self.send(item.data.clone(), plain, n);
        }
    }
    fn consume(&mut self, n: usize) {
        if n > 0 {
            self.queue.drain(..n.min(self.queue.len()));
            self.redraw();
        }
    }
    pub(super) fn send(&mut self, data: Payload, plain: bool, n: usize) {
        if self.preview {
            let s = if data.text.is_empty() {
                "[файл]"
            } else {
                &data.text
            };
            self.demo_result.push_str(s);
            self.consume(n);
            self.toast(&self.demo_result.clone());
            return;
        }
        self.remember();
        self.restore();
        let fg = unsafe { GetForegroundWindow() };
        if !self.valid() || (!fg.is_null() && fg != self.hwnd && fg != self.target) {
            self.toast("Сначала выберите место для вставки");
            return;
        }
        if self.pending.len() >= 12
            || n > 0 && !self.pending.is_empty()
            || (!self.pending.is_empty() && !data.dib.is_empty())
        {
            self.toast("Вставка ещё не закончилась");
            return;
        }
        self.pending.push_back(Paste {
            data,
            plain,
            target: self.target,
            started: Instant::now(),
            from_queue: n,
        });
        if self.pending.len() == 1 {
            self.timer(T_PASTE, 22);
        }
    }
    pub(super) fn paste_tick(&mut self) {
        self.stop(T_PASTE);
        let Some(task) = self.pending.front() else {
            return;
        };
        let fg = unsafe { GetForegroundWindow() };
        if (fg == self.hwnd || fg.is_null()) && task.started.elapsed().as_millis() < 280 {
            self.timer(T_PASTE, 20);
            return;
        }
        if task.started.elapsed().as_millis() > 2300 || fg != task.target {
            self.pending.clear();
            self.toast("Окно сменилось. Выберите запись ещё раз");
            return;
        }
        if let Some(last) = self.last_paste {
            let ms = last.elapsed().as_millis();
            if ms < 125 {
                self.timer(T_PASTE, (125 - ms) as u32);
                return;
            }
        }
        if !clipboard::ready_for_paste() {
            self.timer(T_PASTE, 25);
            return;
        }
        if !clipboard::write(self.hwnd, &task.data, task.plain) {
            if task.started.elapsed().as_millis() < 360 {
                self.timer(T_PASTE, 50);
                return;
            }
            self.pending.clear();
            self.toast("Буфер занят. Нажмите ещё раз");
            return;
        }
        self.seq = clipboard::sequence();
        if unsafe { GetForegroundWindow() } != task.target
            || clipboard::sequence() != self.seq
            || !clipboard::paste_keys()
        {
            self.pending.clear();
            self.toast("Не удалось вставить. Попробуйте Ctrl + V");
            return;
        }
        let n = task.from_queue;
        self.last_paste = Some(Instant::now());
        self.pending.pop_front();
        self.consume(n);
        if !self.pending.is_empty() {
            self.timer(T_PASTE, 125)
        } else if !self.hist.top && self.tab != 2 {
            self.hide()
        }
    }
    fn more(&mut self, id: u64) {
        let Some(it) = self.hist.get(id) else { return };
        let mut opts = vec![(1, "Вставить".into())];
        if !it.data.text.is_empty() {
            opts.push((2, "Вставить как текст".into()))
        }
        opts.extend([
            (3, "Копировать".into()),
            (4, "Предпросмотр".into()),
            (0, String::new()),
            (
                5,
                if it.pinned {
                    "Убрать из избранного"
                } else {
                    "В избранное"
                }
                .into(),
            ),
            (9, "В папку".into()),
            (0, String::new()),
            (8, "Удалить из истории".into()),
        ]);
        self.popup(Kind::Card(id), opts);
    }
    fn assign_menu(&mut self, id: Option<u64>) {
        let mut rows = vec![];
        if id.is_some() {
            rows.push((10, "Назад".to_string()));
        }
        rows.push((6, "Новая папка…".into()));
        if id
            .and_then(|i| self.hist.get(i))
            .is_some_and(|v| !v.folder.is_empty())
        {
            rows.push((7, "В избранное без папки".into()))
        }
        if !self.hist.folders.is_empty() {
            rows.push((0, String::new()));
        }
        for (i, f) in self.hist.folders.iter().enumerate() {
            rows.push((100 + i as u32, f.clone()))
        }
        self.popup(id.map(Kind::Assign).unwrap_or(Kind::Bulk), rows)
    }
    pub fn choose(&mut self, kind: Kind, cmd: u32) {
        match kind {
            Kind::Tray(_) => match cmd {
                1 => self.toggle(),
                2 => self.action(Act::Pause),
                3 => {
                    self.settings = true;
                    self.edit = Edit::Search;
                    self.show()
                }
                4 => self.action(Act::Quit),
                _ => {}
            },
            Kind::Exclusions => match cmd {
                1 => {
                    self.edit = Edit::Exclude;
                    self.draft.clear();
                    self.begin_input()
                }
                v if v >= 2 && (v as usize - 2) < self.hist.excluded.len() => {
                    self.hist.excluded.remove(v as usize - 2);
                    self.dirty()
                }
                _ => {}
            },
            Kind::Join => {
                let sep = match cmd {
                    1 => "",
                    2 => " ",
                    3 => "\r\n",
                    4 => ", ",
                    _ => return,
                };
                if let Some(data) = joined(&self.hist, &self.queue, sep) {
                    self.send(data, true, self.queue.len())
                } else {
                    self.toast("Соединить можно только текст")
                }
            }
            Kind::Group => {
                if cmd == 1 {
                    self.open_limit(true)
                } else if cmd == 2 {
                    if let Some(i) = self
                        .hist
                        .folders
                        .iter()
                        .position(|name| name == &self.folder)
                    {
                        self.group_action(Act::DeleteGroup(i));
                    }
                }
            }
            Kind::Bulk => match cmd {
                6 => self.new_folder(0),
                n if n >= 100 => {
                    if let Some(f) = self.hist.folders.get(n as usize - 100) {
                        self.move_many(f.clone())
                    }
                }
                _ => {}
            },
            Kind::Card(id) | Kind::Assign(id) => {
                if self.hist.get(id).is_none() {
                    self.toast("Запись уже удалена");
                    return;
                }
                match cmd {
                    9 => self.assign_menu(Some(id)),
                    10 => self.more(id),
                    1 => self.paste_id(id, false, 0),
                    2 => self.paste_id(id, true, 0),
                    3 => {
                        if self.preview {
                            self.toast("В деморежиме буфер остаётся как был");
                            return;
                        }
                        if let Some(it) = self.hist.get(id) {
                            if clipboard::write(self.hwnd, &it.data, false) {
                                self.seq = clipboard::sequence();
                                self.toast("Скопировано");
                            } else {
                                self.toast("Не удалось скопировать")
                            }
                        }
                    }
                    4 => {
                        self.edit = Edit::Preview(id);
                        self.preview_pos = 0;
                    }
                    5 => self.action(Act::Star(id)),
                    6 => {
                        self.draft.clear();
                        self.edit = Edit::Folder(id);
                        self.begin_input();
                    }
                    7 => {
                        self.hist.assign(id, String::new());
                        self.dirty();
                    }
                    8 => {
                        self.hist.remove(id);
                        self.dirty();
                    }
                    n if n >= 100 => {
                        if let Some(f) = self.hist.folders.get((n - 100) as usize) {
                            self.request_move(vec![id], Some(f.clone()));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.rebuild(false);
    }
    fn accept(&mut self) {
        let input = self.draft.trim().to_owned();
        match self.edit {
            Edit::Limit => return self.apply_limit(),
            Edit::GroupLimit
            | Edit::Folder(_)
            | Edit::DeleteSelected
            | Edit::DropGroup(_)
            | Edit::ConfirmMove => return self.accept_group(input),
            Edit::Exclude => {
                if input.is_empty()
                    || input.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
                    || input.eq_ignore_ascii_case(".exe")
                {
                    self.toast("Введите имя файла, например brave.exe");
                    return;
                }
                let mut name = input.to_lowercase();
                if !name.ends_with(".exe") {
                    name.push_str(".exe")
                }
                if name.len() > 1024 {
                    self.toast("Слишком длинное имя приложения");
                    return;
                }
                if self.hist.excluded.len() < 512 && !self.hist.excluded.contains(&name) {
                    self.hist.excluded.push(name);
                }
            }
            Edit::Confirm => {
                self.hist.clear_unpinned();
                self.toast("История очищена");
            }
            Edit::Preview(id) => {
                self.edit = Edit::Search;
                self.paste_id(id, self.hist.plain, 0);
                self.redraw();
                return;
            }
            Edit::Search => return,
        }
        self.edit = Edit::Search;
        self.draft.clear();
        self.restore();
        self.dirty();
        self.rebuild(false);
    }
    pub fn action(&mut self, a: Act) {
        self.notice.clear();
        if a != Act::Search && a != Act::Accept && self.typing {
            self.restore();
        }
        match a {
            Act::None | Act::Bar => {}
            Act::Hide => self.hide(),
            Act::Top => {
                self.hist.top = !self.hist.top;
                self.dirty();
            }
            Act::Theme(i) => {
                self.hist.theme = i;
                self.theme();
                self.dirty();
            }
            Act::Plain => {
                self.hist.plain = !self.hist.plain;
                self.dirty();
            }
            Act::Gear => {
                self.pending_move = None;
                self.chosen.clear();
                self.selecting = false;
                if self.edit != Edit::Search {
                    self.edit = Edit::Search;
                } else {
                    self.settings = !self.settings;
                }
                self.rebuild(false);
            }
            Act::Search => self.begin_input(),
            Act::Erase => {
                self.query.clear();
                self.rebuild(true);
                self.restore();
            }
            Act::Tab(i) => {
                if self.tab != i || i == 3 {
                    self.discover.cancel();
                    self.chosen.clear();
                    self.selecting = false;
                    self.folder.clear();
                    self.tab = i;
                    self.query.clear();
                    self.rebuild(true)
                }
            }
            Act::Star(id) => {
                if self.hist.get(id).is_some_and(|it| it.pinned) {
                    self.request_move(vec![id], None);
                } else if self.hist.impact(&[id], Some(""), 0).is_err() {
                    self.toast("В избранном уже 1024 записи");
                } else {
                    self.hist.toggle_pin(id);
                    self.rebuild(false);
                    self.dirty();
                }
            }
            Act::Item(id) if self.selecting => {
                if let Some(i) = self.chosen.iter().position(|v| *v == id) {
                    self.chosen.remove(i);
                } else {
                    self.chosen.push(id);
                }
            }
            Act::Item(id) if self.tab == 2 => {
                if let Some(i) = self.queue.iter().position(|v| *v == id) {
                    self.queue.remove(i);
                } else {
                    self.queue.push(id);
                }
            }
            Act::Item(id) => self.paste_id(id, self.hist.plain || down(VK_SHIFT), 0),
            Act::More(id) => self.more(id),
            Act::Pause => {
                if self.hist.load_failed {
                    self.toast("Не удалось открыть историю. Запись на паузе");
                    return;
                }
                self.hist.paused = !self.hist.paused;
                self.seq = clipboard::sequence();
                if !self.preview {
                    tray::update(self.hwnd, self.hist.paused);
                }
                self.dirty();
            }
            Act::Accept => self.accept(),
            Act::Cancel => {
                self.pending_move = None;
                self.edit = Edit::Search;
                self.restore();
                self.draft.clear();
            }
            Act::Clear => self.edit = Edit::Confirm,
            Act::WinV => {
                let enable = !self.win_ok;
                if self.preview {
                    self.win_ok = enable;
                } else {
                    (self.alt, self.win_ok) = hotkey::install(self.hwnd, enable);
                }
                self.hist.win_v = self.win_ok;
                if enable && !self.win_ok {
                    self.toast("Не удалось включить Win + V")
                }
                self.dirty();
            }
            Act::Startup => {
                let next = !self.startup;
                if self.preview || startup::set(next).is_ok() {
                    self.startup = next;
                } else {
                    self.toast("Не удалось изменить автозапуск")
                }
            }
            Act::Limit => self.open_limit(false),
            Act::Quit => unsafe { PostQuitMessage(0) },
            Act::Exclusions => {
                let mut opts = vec![(1, "Добавить приложение…".into())];
                for (i, f) in self.hist.excluded.iter().enumerate() {
                    opts.push((i as u32 + 2, format!("Убрать  ·  {f}")))
                }
                self.popup(Kind::Exclusions, opts);
            }
            Act::MoveMany => {
                if !self.chosen.is_empty() {
                    self.assign_menu(None)
                }
            }
            Act::GroupMenu
            | Act::OpenGroup(_)
            | Act::DeleteGroup(_)
            | Act::NewFolder
            | Act::BackGroups
            | Act::Delete(_)
            | Act::SelectMode
            | Act::All
            | Act::DeleteMany => self.group_action(a),
            Act::Emoji(_)
            | Act::Category(_)
            | Act::Animated
            | Act::Fetch
            | Act::Gif(_)
            | Act::MediaMode
            | Act::Attribution(_) => self.media_action(a),
            Act::Reset => self.queue.clear(),
            Act::Next => {
                if let Some(&id) = self.queue.first() {
                    self.paste_id(id, self.hist.plain, 1)
                } else {
                    self.toast("Отметьте карточки в нужном порядке")
                }
            }
            Act::Join => {
                if self.queue.is_empty() {
                    self.toast("Отметьте карточки в нужном порядке");
                    return;
                }
                self.popup(
                    Kind::Join,
                    vec![
                        (1, "Без разделителя".into()),
                        (2, "Через пробел".into()),
                        (3, "С новой строки".into()),
                        (4, "Через запятую".into()),
                    ],
                );
            }
        }
        self.redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn join_preserves_order_spaces_and_lines() {
        let mut h = History::default();
        for text in ["Номер", "42", "А"] {
            assert!(h.add(
                Payload {
                    text: text.into(),
                    ..Default::default()
                },
                "test".into()
            ));
        }
        let ids = h.items.iter().map(|it| it.id).collect::<Vec<_>>();
        let q = [ids[2], ids[1], ids[0]];
        assert_eq!(joined(&h, &q, " ").unwrap().text, "Номер 42 А");
        assert_eq!(joined(&h, &q, "").unwrap().text, "Номер42А");
        assert_eq!(joined(&h, &q, "\r\n").unwrap().text, "Номер\r\n42\r\nА");
        h.remove(ids[1]);
        assert!(joined(&h, &q, " ").is_none());
    }
}
