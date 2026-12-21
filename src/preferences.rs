use super::*;
use draw::*;

fn parse_limit(s: &str) -> Option<usize> {
    let s = s.trim();
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<usize>().ok().filter(|n| (1..=1000).contains(n))
}

fn removal_notice(n: usize) -> String {
    let noun = match (n % 100, n % 10) {
        (11..=14, _) => "старых записей",
        (_, 1) => "старую запись",
        (_, 2..=4) => "старые записи",
        _ => "старых записей",
    };
    format!("Лента удалит {n} {noun}.")
}

impl App {
    pub(super) fn options(&self, c: &mut Canvas) {
        let h = self.height;
        c.block(R(0, 56, W, 1), BORDER);
        c.text(R(19, 65, 63, 32), "Тема", 15, 600, INK, LEFT);
        for (i, (x, width, caption)) in [
            (83, 96, "Darcula"),
            (184, 95, "Светлая"),
            (284, 132, "Системная"),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                c,
                R(x, 66, width, 31),
                caption,
                Act::Theme(i as u8),
                self.hist.theme == i as u8,
            );
        }

        // Both groups grow together on taller screens. The shortcut has a
        // second line, and the footer stays clear of the final setting.
        let row = ((h - 273) / 7).clamp(35, 46);
        let mut y = 106;
        c.rounded(R(15, y, W - 30, row * 4 + 10), 12, PAPER, BORDER);
        for (a, label, active) in [
            (Act::WinV, "Открывать по Win + V", self.win_ok),
            (Act::Startup, "Запускать при входе в Windows", self.startup),
            (Act::Top, "Закрепить поверх окон", self.hist.top),
            (Act::Plain, "Вставлять без оформления", self.hist.plain),
            (Act::Pause, "Записывать историю", !self.hist.paused),
        ] {
            if a == Act::Pause {
                y += 10;
                c.rounded(R(15, y, W - 30, 3 * row), 12, PAPER, BORDER);
            } else if a != Act::WinV {
                c.block(R(29, y, W - 58, 1), BORDER);
            }
            let height = if a == Act::WinV { row + 10 } else { row };
            let hot = self.hit(R(16, y, W - 32, height), a);
            let color = if hot { BLUE } else { INK };
            if a == Act::WinV {
                let alt = if self.alt.is_empty() {
                    "Можно открыть значком в трее".into()
                } else {
                    format!("Запасное сочетание   {}", self.alt)
                };
                c.text(
                    R(29, y + height / 2 - 21, W - 105, 22),
                    label,
                    14,
                    600,
                    color,
                    LEFT,
                );
                c.text(R(29, y + height / 2, W - 105, 19), &alt, 12, 400, SUB, LEFT);
            } else {
                c.text(R(29, y, W - 105, height), label, 14, 600, color, LEFT);
            }
            c.switch(W - 66, y + (height - 20) / 2, active);
            y += height;
        }
        for (a, label, n, icon) in [
            (Act::Limit, "Лимит истории", self.hist.limit(), "\u{e76c}"),
            (
                Act::Exclusions,
                "Исключённые приложения",
                self.hist.excluded.len(),
                "\u{e70d}",
            ),
        ] {
            let hot = self.hit(R(16, y, W - 32, row), a);
            c.block(R(29, y, W - 58, 1), BORDER);
            c.text(
                R(29, y, W - 126, row),
                label,
                14,
                600,
                if hot { BLUE } else { INK },
                LEFT,
            );
            c.text(R(W - 106, y, 48, row), &n.to_string(), 14, 600, BLUE, RIGHT);
            c.icon(
                R(W - 50, y, 22, row),
                icon,
                12,
                if hot { BLUE } else { SUB },
            );
            y += row;
        }
        let info = y + (h - 93 - y - 36) / 2;
        c.text(
            R(20, info, W - 40, 18),
            "Лента шифрует историю на этом ПК. Фильтр может",
            13,
            400,
            SUB,
            LEFT,
        );
        c.text(
            R(20, info + 18, W - 40, 18),
            "пропустить пароль. Для секретных данных включите паузу.",
            13,
            400,
            SUB,
            LEFT,
        );
        self.button(
            c,
            R(15, h - 93, W - 30, 33),
            "Очистить историю, сохранив избранное",
            Act::Clear,
            false,
        );
        self.button(
            c,
            R(15, h - 51, W - 30, 36),
            "Выйти из Ленты",
            Act::Quit,
            false,
        );
    }

    pub(super) fn limit_dialog(&self, c: &mut Canvas) {
        let y = (self.height - 328) / 2 + 12;
        let w = W - 68;
        c.rounded(R(15, y, W - 30, 328), 13, PAPER, BORDER);
        c.text(R(34, y + 16, w, 34), "Лимит истории", 19, 650, INK, LEFT);
        let count = self.hist.items.iter().filter(|i| !i.pinned).count();
        c.text(
            R(34, y + 50, w, 23),
            &format!("Записей вне избранного   {count} из {}", self.hist.limit()),
            14,
            400,
            SUB,
            LEFT,
        );
        let field = R(34, y + 89, w, 44);
        let hot = self.hit(field, Act::Search);
        let proposed = parse_limit(&self.draft);
        let invalid = !self.draft.is_empty() && proposed.is_none();
        let frame = if invalid {
            RED
        } else if self.typing || hot {
            BLUE
        } else {
            BORDER
        };
        c.rounded(field, 8, BG, frame);
        let input = self
            .draft
            .char_indices()
            .rev()
            .nth(15)
            .map_or(self.draft.as_str(), |(i, _)| &self.draft[i..]);
        let caret = if self.typing { "│" } else { "" };
        c.text(
            R(45, field.1, w - 140, 44),
            &format!("{input}{caret}"),
            17,
            600,
            INK,
            LEFT,
        );
        c.text(
            R(34 + w - 125, field.1, 112, 44),
            "от 1 до 1000",
            13,
            500,
            SUB,
            RIGHT,
        );
        let drop = proposed.map(|n| self.hist.count_to_trim(n)).unwrap_or(0);
        let confirm = drop > 0 && self.limit_confirm == proposed;
        let (title, detail, color) = if invalid {
            (
                "Введите целое число от 1 до 1000".into(),
                "Используйте только цифры.",
                RED,
            )
        } else if drop > 0 {
            (
                removal_notice(drop),
                "В избранном всё останется. Восстановить удалённые записи не получится.",
                RED,
            )
        } else {
            ("Избранное не входит в лимит".into(), "При заполнении истории новые записи заменят самые старые. Для недавних записей доступно до 32 МБ.", BLUE)
        };
        c.text(R(34, y + 149, w, 24), &title, 14, 600, color, LEFT);
        c.para(R(34, y + 180, w, 72), detail, 14, SUB, LEFT);
        self.button(c, R(34, y + 267, 138, 39), "Отмена", Act::Cancel, false);
        let accept = if confirm {
            "Удалить и сохранить"
        } else if drop > 0 {
            "Продолжить"
        } else {
            "Сохранить"
        };
        self.button(c, R(182, y + 267, W - 216, 39), accept, Act::Accept, true);
    }

    pub(super) fn apply_limit(&mut self) {
        if self.hist.load_failed {
            self.toast("История недоступна. Файл не изменён");
            return;
        }
        let Some(n) = parse_limit(&self.draft) else {
            self.limit_confirm = None;
            self.toast("Введите целое число от 1 до 1000");
            if !self.typing {
                self.begin_input();
            }
            return;
        };
        if self.hist.count_to_trim(n) > 0 && self.limit_confirm != Some(n) {
            self.limit_confirm = Some(n);
            self.redraw();
            return;
        }
        self.limit_confirm = None;
        self.hist.set_limit(n);
        self.edit = Edit::Search;
        self.draft.clear();
        self.restore();
        self.rebuild(false);
        self.dirty();
        self.toast("Лимит истории изменён");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_limit_is_an_integer_in_range() {
        for invalid in [
            "",
            " ",
            "0",
            "1001",
            "-5",
            "5.4",
            "1 00",
            "+4",
            "999999999999999999999999",
        ] {
            assert_eq!(parse_limit(invalid), None);
        }
        assert_eq!(parse_limit("1"), Some(1));
        assert_eq!(parse_limit(" 200 "), Some(200));
        assert_eq!(parse_limit("1000"), Some(1000));
    }

    #[test]
    fn warning_counts_older_items_in_russian() {
        assert_eq!(removal_notice(1), "Лента удалит 1 старую запись.");
        assert_eq!(removal_notice(22), "Лента удалит 22 старые записи.");
        assert_eq!(removal_notice(114), "Лента удалит 114 старых записей.");
    }
}
