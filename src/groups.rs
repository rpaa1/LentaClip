use super::*;
use draw::*;

#[derive(PartialEq)]
pub(super) struct MovePlan {
    ids: Vec<u64>,
    target: Option<String>,
    unpinned: Vec<u64>,
    deleted: Vec<u64>,
}

fn records(n: usize) -> String {
    let noun = match (n % 100, n % 10) {
        (11..=14, _) => "записей",
        (_, 1) => "запись",
        (_, 2..=4) => "записи",
        _ => "записей",
    };
    format!("{n} {noun}")
}

impl App {
    pub(super) fn group_ids(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        self.hist
            .folders
            .iter()
            .enumerate()
            .filter(|(_, s)| s.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect()
    }
    fn quota(&self, f: &str) -> String {
        let limit = self.hist.folder_limit(f);
        let n = self.hist.folder_count(f);
        if limit > 0 {
            format!("{} / {}", n, limit)
        } else {
            format!("{}  ·  без лимита", n)
        }
    }
    pub(super) fn folders_view(&self, c: &mut Canvas) {
        let all = self.group_ids();
        let t = self.list_top();
        let b = self.height - 53;
        c.text(
            R(18, 154, 226, 36),
            &format!("Мои папки   ·   {}", all.len()),
            14,
            600,
            INK,
            LEFT,
        );
        self.button(
            c,
            R(W - 147, 157, 131, 30),
            "+  Новая папка",
            Act::NewFolder,
            true,
        );
        c.clip(R(0, t, W, b - t));
        if all.is_empty() {
            let y = (t + b) / 2 - 50;
            c.icon(R(16, y, W - 32, 39), "\u{e8b7}", 31, BLUE);
            c.text(
                R(16, y + 47, W - 32, 27),
                if self.query.is_empty() {
                    "Создайте первую папку"
                } else {
                    "Такой папки нет"
                },
                17,
                600,
                INK,
                CENTER,
            );
            c.para(
                R(56, y + 81, W - 112, 55),
                "Например, «Адреса». Чтобы добавить запись, нажмите «…» на карточке и выберите «В папку».",
                13,
                SUB,
                CENTER,
            );
        }
        for (n, i) in all.iter().copied().enumerate() {
            let y = t + 5 + 60 * n as i32 - self.scroll;
            if y + 54 < t {
                continue;
            }
            if y >= b {
                break;
            }
            let r = R(14, y, W - 28, 54);
            let over = self.hit(r, Act::OpenGroup(i));
            c.rounded(r, 10, if over { HOT } else { PAPER }, BORDER);
            c.icon(R(24, y + 5, 38, 44), "\u{e8b7}", 22, 0xd69316);
            let f = &self.hist.folders[i];
            c.text(R(70, y + 4, W - 164, 23), f, 15, 600, INK, LEFT);
            c.text(
                R(70, y + 27, W - 164, 20),
                &self.quota(f),
                12,
                400,
                SUB,
                LEFT,
            );
            self.trash_button(c, R(W - 86, y + 10, 34, 34), Act::DeleteGroup(i));
            c.icon(R(W - 50, y + 5, 30, 44), "\u{e76c}", 13, SUB);
        }
        c.pop();
        c.block(R(0, b, W, 53), PAPER);
        c.text(
            R(8, b, W - 16, 52),
            if matches!(self.hover, Act::DeleteGroup(_)) {
                "Удалить папку и оставить записи в избранном"
            } else {
                "Откройте папку, чтобы задать лимит"
            },
            13,
            400,
            SUB,
            CENTER,
        );
    }
    pub(super) fn list_header(&self, c: &mut Canvas) {
        if self.selecting {
            self.button(
                c,
                R(14, 158, 108, 28),
                if self.ids.iter().all(|i| self.chosen.contains(i)) {
                    "Снять все"
                } else {
                    "Выбрать все"
                },
                Act::All,
                false,
            );
            c.text(
                R(126, 153, 180, 37),
                &format!("Выбрано {}", self.chosen.len()),
                13,
                600,
                BLUE,
                CENTER,
            );
        } else if self.tab == 3 {
            self.glyph(c, R(10, 157, 30, 30), "\u{e72b}", Act::BackGroups);
            c.text(R(43, 153, 150, 37), &self.folder, 14, 600, INK, LEFT);
            let n = self.hist.folder_count(&self.folder);
            let max = self.hist.folder_limit(&self.folder);
            let quota = if max == 0 {
                format!("{n} / ∞")
            } else {
                format!("{n} / {max}")
            };
            self.button(
                c,
                R(196, 157, 104, 29),
                &format!("{quota}   ▾"),
                Act::GroupMenu,
                false,
            );
        } else {
            c.text(
                R(18, 153, 270, 37),
                &format!(
                    "{}   ·   {}",
                    if self.tab == 1 {
                        "Избранное"
                    } else {
                        "Недавние"
                    },
                    self.ids.len()
                ),
                13,
                600,
                SUB,
                LEFT,
            );
        }
        self.button(
            c,
            R(W - 114, 157, 99, 29),
            if self.selecting {
                "Отмена"
            } else {
                "Выбрать"
            },
            Act::SelectMode,
            false,
        );
    }
    pub(super) fn selection_bar(&self, c: &mut Canvas, y: i32) {
        let active = !self.chosen.is_empty();
        self.button(c, R(14, y + 10, 193, 33), "В папку…", Act::MoveMany, active);
        let del = R(216, y + 10, W - 230, 33);
        let hover = self.hit(del, Act::DeleteMany);
        let b = if !active {
            BG
        } else if self.dark {
            if hover {
                0x653c42
            } else {
                0x52363b
            }
        } else {
            0xffe5e8
        };
        c.rounded(del, 8, b, b);
        let col = if active { RED } else { SUB };
        c.icon(R(248, y + 10, 27, 33), "\u{e74d}", 15, col);
        c.text(
            R(280, y + 10, 125, 33),
            &format!("Удалить ({})", self.chosen.len()),
            14,
            600,
            col,
            LEFT,
        );
    }
    pub(super) fn new_folder(&mut self, id: u64) {
        self.draft.clear();
        self.edit = Edit::Folder(id);
        self.begin_input()
    }
    pub(super) fn open_limit(&mut self, folder: bool) {
        self.limit_confirm = None;
        self.draft.clear();
        self.edit = if folder {
            Edit::GroupLimit
        } else {
            Edit::Limit
        };
        self.begin_input()
    }
    pub(super) fn move_many(&mut self, name: String) {
        self.request_move(self.chosen.clone(), Some(name));
    }
    pub(super) fn request_move(&mut self, ids: Vec<u64>, target: Option<String>) {
        let quota = target
            .as_deref()
            .map_or(0, |name| self.hist.folder_limit(name));
        let (unpinned, deleted) = match self.hist.impact(&ids, target.as_deref(), quota) {
            Ok(changes) if !ids.is_empty() => changes,
            Ok(_) => return,
            Err(e) => {
                self.pending_move = None;
                if self.edit == Edit::ConfirmMove {
                    self.edit = Edit::Search;
                }
                self.toast(e);
                return;
            }
        };
        let plan = MovePlan {
            ids,
            target,
            unpinned,
            deleted,
        };
        if (!plan.deleted.is_empty() || (plan.target.is_some() && !plan.unpinned.is_empty()))
            && !(self.edit == Edit::ConfirmMove && self.pending_move.as_ref() == Some(&plan))
        {
            self.pending_move = Some(plan);
            self.edit = Edit::ConfirmMove;
            self.redraw();
            return;
        }
        self.pending_move = None;
        let confirmed = self.edit == Edit::ConfirmMove;
        self.edit = Edit::Search;
        if let Some(name) = &plan.target {
            if let Err(e) = self.hist.assign_many(&plan.ids, name) {
                self.toast(e);
                return;
            }
        } else {
            self.hist.toggle_pin(plan.ids[0]);
        }
        let bulk = self.selecting;
        if bulk {
            self.chosen.clear();
            self.selecting = false;
            self.toast("Готово");
        } else if confirmed {
            self.toast("Готово");
        }
        self.dirty();
        self.rebuild(bulk);
    }
    pub(super) fn group_action(&mut self, a: Act) {
        match a {
            Act::NewFolder => self.new_folder(0),
            Act::DeleteGroup(i) if self.hist.folders.get(i).is_some() => {
                self.edit = Edit::DropGroup(i);
                self.hover = Act::None;
            }
            Act::OpenGroup(i) => {
                if let Some(f) = self.hist.folders.get(i) {
                    self.folder = f.clone();
                    self.query.clear();
                    self.rebuild(true)
                }
            }
            Act::BackGroups => {
                self.folder.clear();
                self.query.clear();
                self.rebuild(true)
            }
            Act::GroupMenu => self.popup(
                Kind::Group,
                vec![
                    (1, "Лимит папки".into()),
                    (0, String::new()),
                    (2, "Удалить папку".into()),
                ],
            ),
            Act::Delete(id) => {
                self.hist.remove(id);
                self.dirty();
                self.rebuild(false);
                self.toast("Запись удалена из Ленты")
            }
            Act::SelectMode => {
                self.selecting = !self.selecting;
                self.chosen.clear()
            }
            Act::All => {
                if self.ids.iter().all(|id| self.chosen.contains(id)) {
                    self.chosen.retain(|i| !self.ids.contains(i))
                } else {
                    for id in &self.ids {
                        if !self.chosen.contains(id) {
                            self.chosen.push(*id)
                        }
                    }
                }
            }
            Act::DeleteMany => {
                if !self.chosen.is_empty() {
                    self.edit = Edit::DeleteSelected
                }
            }
            _ => {}
        }
    }
    pub(super) fn accept_group(&mut self, s: String) {
        match self.edit {
            Edit::ConfirmMove => {
                if let Some(plan) = &self.pending_move {
                    self.request_move(plan.ids.clone(), plan.target.clone());
                }
                return;
            }
            Edit::Folder(id) => {
                let ids = if id != 0 {
                    vec![id]
                } else if self.selecting {
                    self.chosen.clone()
                } else {
                    vec![]
                };
                if !ids.is_empty() {
                    if let Err(e) = self.hist.impact(&ids, Some(&s), 0) {
                        self.toast(e);
                        return;
                    }
                }
                if !self.hist.create_folder(s.clone()) {
                    self.toast(if s.is_empty() {
                        "Введите название папки"
                    } else if self
                        .hist
                        .folders
                        .iter()
                        .any(|f| f.to_lowercase() == s.to_lowercase())
                    {
                        "Такая папка уже есть. Назовите её иначе"
                    } else {
                        "Не удалось создать папку"
                    });
                    return;
                }
                if !ids.is_empty() {
                    if let Err(e) = self.hist.assign_many(&ids, &s) {
                        self.hist.drop_folder(&s);
                        self.toast(e);
                        return;
                    }
                    self.selecting = false;
                    self.chosen.clear();
                } else {
                    self.query.clear();
                    self.folder = s;
                    self.tab = 3;
                }
            }
            Edit::DeleteSelected => {
                self.hist.items.retain(|i| !self.chosen.contains(&i.id));
                self.selecting = false;
                self.chosen.clear();
                self.toast("Выбранные записи удалены");
            }
            Edit::GroupLimit => {
                let Ok(n @ 0..=1000) = s.parse::<usize>() else {
                    self.toast("Введите число от 0 до 1000");
                    return;
                };
                if self.hist.count_folder_trim(&self.folder, n) > 0 && self.limit_confirm != Some(n)
                {
                    self.limit_confirm = Some(n);
                    self.redraw();
                    return;
                }
                self.hist.set_folder_limit(&self.folder, n);
            }
            Edit::DropGroup(i) => {
                let from_list = self.folder.is_empty();
                if let Some(name) = self.hist.folders.get(i).cloned() {
                    self.hist.drop_folder(&name);
                    if !from_list {
                        self.folder.clear();
                        self.query.clear();
                    }
                    self.dirty();
                    self.toast("Папка удалена");
                }
                self.edit = Edit::Search;
                self.restore();
                self.draft.clear();
                self.rebuild(!from_list);
                return;
            }
            _ => return,
        }
        self.restore();
        self.draft.clear();
        self.edit = Edit::Search;
        self.dirty();
        self.rebuild(true);
    }
    pub(super) fn group_dialog(&self, c: &mut Canvas) {
        if let Edit::DropGroup(i) = self.edit {
            let Some(name) = self.hist.folders.get(i) else {
                return;
            };
            let y = (self.height - 202) / 2;
            c.rounded(R(16, y, W - 32, 202), 12, PAPER, BORDER);
            c.icon(R(32, y + 14, 26, 36), "\u{e74d}", 19, RED);
            c.text(
                R(67, y + 14, W - 96, 36),
                "Удалить папку?",
                18,
                600,
                INK,
                LEFT,
            );
            c.text(R(34, y + 56, W - 68, 26), name, 16, 600, INK, LEFT);
            c.text(
                R(34, y + 84, W - 68, 25),
                "Все записи останутся в избранном.",
                14,
                400,
                SUB,
                LEFT,
            );
            // Keep confirmation away from the trash column in case of a double click.
            let confirm = R(34, y + 141, 180, 38);
            let fill = match (self.dark, self.hit(confirm, Act::Accept)) {
                (true, true) => 0x673d43,
                (true, false) => 0x51383d,
                (false, true) => 0xffd8dc,
                (false, false) => 0xffeaeb,
            };
            c.rounded(confirm, 8, fill, fill);
            c.text(confirm, "Удалить папку", 14, 600, RED, CENTER);
            self.button(
                c,
                R(225, y + 141, W - 259, 38),
                "Отмена",
                Act::Cancel,
                false,
            );
            return;
        }
        if self.edit == Edit::ConfirmMove {
            let Some(p) = &self.pending_move else { return };
            c.rounded(R(15, 86, W - 30, 330), 12, PAPER, BORDER);
            let title = if p.target.is_some() {
                "Папка заполнена"
            } else {
                "Убрать из избранного?"
            };
            c.text(R(33, 102, W - 66, 36), title, 18, 600, INK, LEFT);
            let detail = if let Some(name) = &p.target {
                format!("Добавить {} в папку «{}»? Чтобы освободить место, Лента вернёт в историю {} из этой папки, начиная с самых старых.", records(p.ids.len()), name.chars().take(24).collect::<String>(), records(p.unpinned.len()))
            } else {
                "Запись вернётся в общую историю. Если места не хватит, Лента удалит самые старые записи.".into()
            };
            c.para(R(33, 151, W - 66, 98), &detail, 14, INK, LEFT);
            if !p.deleted.is_empty() {
                let warning = format!("В истории не хватит места. Лента удалит {} навсегда. Файлы на диске останутся.", records(p.deleted.len()));
                c.para(R(33, 256, W - 66, 82), &warning, 14, RED, LEFT);
            }
            self.button(c, R(33, 355, 162, 36), "Отмена", Act::Cancel, false);
            self.button(
                c,
                R(205, 355, 194, 36),
                if p.deleted.is_empty() {
                    "Переместить"
                } else {
                    "Подтвердить удаление"
                },
                Act::Accept,
                true,
            );
            return;
        }
        let (title,desc,button)=match self.edit{
        Edit::GroupLimit=>("Лимит папки",format!("«{}»  ·  {}\nУкажите от 1 до 1000 записей или 0, чтобы снять лимит. При заполнении папки старые записи вернутся в историю.",self.folder.chars().take(26).collect::<String>(),self.quota(&self.folder)),if self.limit_confirm.is_some(){"Подтвердить"}else{"Сохранить"}),
        _=>("Удалить записи?",format!("Лента удалит {} из истории, папок и избранного. Файлы на диске останутся.",records(self.chosen.len())),"Удалить")
    };
        c.rounded(R(15, 86, W - 30, 348), 12, PAPER, BORDER);
        c.text(R(33, 102, W - 66, 36), title, 18, 600, INK, LEFT);
        c.para(R(33, 151, W - 66, 96), &desc, 14, SUB, LEFT);
        if self.edit == Edit::GroupLimit {
            let r = R(33, 251, W - 66, 42);
            self.hit(r, Act::Search);
            c.rounded(r, 8, BG, BLUE);
            c.text(
                r.expand(-10, 0),
                &format!("{}{}", self.draft, if self.typing { "│" } else { "" }),
                15,
                500,
                INK,
                LEFT,
            );
            if let Some(n) = self.limit_confirm {
                let deletes = self
                    .hist
                    .impact(&[], Some(&self.folder), n)
                    .map_or(0, |(_, removed)| removed.len());
                let moved = records(self.hist.count_folder_trim(&self.folder, n));
                let warning = if deletes > 0 {
                    format!("Лента вернёт в историю {moved}. Чтобы освободить место, она удалит {} навсегда.", records(deletes))
                } else {
                    format!("Лента вернёт в историю {moved}. Ничего не удалится.")
                };
                c.para(R(33, 302, W - 66, 52), &warning, 13, RED, LEFT);
            }
        }
        self.button(c, R(33, 372, 162, 36), "Отмена", Act::Cancel, false);
        self.button(c, R(205, 372, 194, 36), button, Act::Accept, true);
    }
}

#[cfg(test)]
mod tests {
    use super::records;
    #[test]
    fn counts_in_dialogs() {
        for (n, s) in [
            (1, "1 запись"),
            (12, "12 записей"),
            (22, "22 записи"),
            (101, "101 запись"),
            (111, "111 записей"),
            (1000, "1000 записей"),
        ] {
            assert_eq!(records(n), s);
        }
    }
}

#[cfg(test)]
mod folder_ui_tests {
    use super::*;

    struct HiddenWindow(HWND);

    impl Drop for HiddenWindow {
        fn drop(&mut self) {
            unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn filtered_folder_trash_targets_real_index_and_preserves_favourites() {
        // No message loop or global shortcuts. Preview mode keeps all data in memory.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                wide("STATIC").as_ptr(),
                wide("LentaClip folder controls test").as_ptr(),
                WS_POPUP,
                0,
                0,
                W,
                596,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        assert!(!hwnd.is_null());
        let window = HiddenWindow(hwnd);
        let mut app = App::new(window.0, 96, 596, true);
        app.hist = History::default();
        for name in ["Личное", "Адреса"] {
            assert!(app.hist.add(
                Payload {
                    text: format!("Запись из папки «{name}»"),
                    ..Default::default()
                },
                "test.exe".into(),
            ));
            let id = app.hist.items[0].id;
            app.hist.assign(id, name.into());
        }
        app.hist.set_folder_limit("Адреса", 10);
        let kept = app.hist.filtered("", true, "Личное")[0];
        let moved = app.hist.filtered("", true, "Адреса")[0];
        let favourites = app.hist.filtered("", true, "");
        app.action(Act::Tab(3));

        // The first visible row is folder 1, not folder 0.
        let filter = |app: &mut App| {
            app.query = "АДРЕС".into();
            app.rebuild(true);
            assert_eq!(app.group_ids(), [1]);
            unsafe { app.paint() };
        };
        filter(&mut app);
        let title = app.hit_test(98, app.list_top() + 20);
        assert_eq!(title, Act::OpenGroup(1));
        app.action(title);
        assert_eq!(app.folder, "Адреса");
        assert_eq!(app.ids, [moved]);
        app.action(Act::BackGroups);

        for confirm in [false, true] {
            filter(&mut app);
            let trash = app.hit_test(W - 68, app.list_top() + 32);
            assert_eq!(trash, Act::DeleteGroup(1));
            app.action(trash);
            assert_eq!(app.edit, Edit::DropGroup(1));
            assert_eq!(app.hist.folders, ["Личное", "Адреса"]);
            unsafe { app.paint() };
            let y = (app.height - 202) / 2 + 160;
            let action = app.hit_test(if confirm { 120 } else { 304 }, y);
            assert_eq!(action, if confirm { Act::Accept } else { Act::Cancel });
            assert_ne!(app.hit_test(W - 68, y), Act::Accept);
            app.action(action);
            assert_eq!(app.edit, Edit::Search);
            assert!(app.folder.is_empty());
            assert_eq!(app.query, "АДРЕС");
            if !confirm {
                assert_eq!(app.hist.folders, ["Личное", "Адреса"]);
                assert_eq!(app.hist.folder_limit("Адреса"), 10);
                assert_eq!(app.hist.get(moved).unwrap().folder, "Адреса");
            }
        }
        assert_eq!(app.hist.folders, ["Личное"]);
        assert_eq!(app.hist.get(kept).unwrap().folder, "Личное");
        assert!(app.hist.get(moved).unwrap().folder.is_empty());
        assert_eq!(app.hist.filtered("", true, ""), favourites);
        assert_eq!(app.hist.items.len(), 2);
    }
}
