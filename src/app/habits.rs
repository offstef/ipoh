//! What the keys do on the habit screen.

use jiff::civil::Date;
use jiff::{Span, ToSpan};

use super::App;
use crate::keys::{Action, Command};

impl App {
    /// On the grid, a line is a week, a block is a month and a pane is a habit.
    pub(super) fn on_habit_command(&mut self, command: Command) {
        let times = i64::from(command.times());
        let weekday = i64::from(self.selected.weekday().to_sunday_zero_offset());
        let habits = self.config.habits.len();
        match command.action {
            Action::Left => self.move_selected((-times).days()),
            Action::Right => self.move_selected(times.days()),
            Action::Up => self.move_selected((-times).weeks()),
            Action::Down => self.move_selected(times.weeks()),
            Action::NextWord => self.move_selected((7 * times - weekday).days()),
            Action::PreviousWord => {
                // From inside a week, the first step is to its own Sunday.
                let weeks = if weekday > 0 { times - 1 } else { times };
                self.move_selected((-7 * weeks - weekday).days());
            }
            Action::LineStart => self.move_selected((-weekday).days()),
            Action::LineEnd => self.move_selected((6 - weekday + 7 * (times - 1)).days()),
            Action::First => self.select_day(command.count.unwrap_or(1)),
            Action::Last => self.select_day(command.count.unwrap_or(31)),
            Action::PreviousBlock | Action::Previous => self.move_selected((-times).months()),
            Action::NextBlock | Action::SearchNext => self.move_selected(times.months()),
            Action::NextPane => self.move_habit(times as usize),
            Action::PreviousPane if habits > 0 => {
                self.move_habit(habits - times as usize % habits);
            }
            Action::Today => self.selected = self.today,
            Action::Toggle => self.toggle_selected(),
            _ => {}
        }
    }

    /// Selects a day of the shown month, or its last day if it is shorter.
    fn select_day(&mut self, day: u32) {
        let first = self.selected.first_of_month();
        let last = first.last_of_month();
        let date = first.saturating_add((i64::from(day) - 1).days());
        self.selected = date.min(last).min(self.today);
    }

    pub(super) fn move_selected(&mut self, by: Span) {
        if let Ok(date) = self.selected.checked_add(by) {
            self.selected = date.min(self.today);
        }
    }

    fn move_habit(&mut self, by: usize) {
        if !self.config.habits.is_empty() {
            self.habit = (self.habit + by) % self.config.habits.len();
        }
    }

    pub(super) fn toggle_selected(&mut self) {
        self.toggle_habit(self.habit, self.selected);
    }

    pub(super) fn toggle_habit(&mut self, habit: usize, day: Date) {
        if let Some(habit) = self.config.habits.get(habit) {
            let done = self.habit_log.is_done(&habit.name, day);
            self.message = self.habit_log.set(&habit.name, day, !done).err();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::tests::{app, press};
    use crate::files::tests::TempDir;
    use jiff::civil::date;
    use ratatui::crossterm::event::KeyCode;

    #[test]
    fn days_and_months_move_but_stop_at_today() {
        let mut app = app(&TempDir::new("move"));
        press(&mut app, "lj]");
        assert_eq!(app.selected, date(2026, 12, 30));
        press(&mut app, "hk");
        assert_eq!(app.selected, date(2026, 12, 22));
        press(&mut app, "[");
        assert_eq!(app.selected, date(2026, 11, 22));
        press(&mut app, "jj]");
        assert_eq!(app.selected, date(2026, 12, 30));

        app.selected = date(2026, 10, 31);
        press(&mut app, "]");
        assert_eq!(app.selected, date(2026, 11, 30));
    }

    #[test]
    fn space_marks_the_selected_habit_and_tab_changes_it() {
        let mut app = app(&TempDir::new("toggle"));
        app.on_key(KeyCode::Tab.into());
        press(&mut app, "h ");
        assert!(app.habit_log.is_done("reading", date(2026, 12, 29)));
        assert!(!app.habit_log.is_done("exercise", date(2026, 12, 29)));
        press(&mut app, " ");
        assert!(!app.habit_log.is_done("reading", date(2026, 12, 29)));

        app.on_key(KeyCode::BackTab.into());
        app.on_key(KeyCode::BackTab.into());
        assert_eq!(app.habit, 2);
        app.on_key(KeyCode::Tab.into());
        assert_eq!(app.habit, 0);
    }

    #[test]
    fn a_failed_save_is_shown_and_the_day_stays_unmarked() {
        let dir = TempDir::new("fail");
        let mut app = app(&dir);
        std::fs::write(&dir.0, "a file where the folder should be").unwrap();
        press(&mut app, " ");
        assert!(app.message.is_some());
        assert!(!app.habit_log.is_done("exercise", app.today));
        std::fs::remove_file(&dir.0).unwrap();
        press(&mut app, "h");
        assert!(app.message.is_none());
    }

    #[test]
    fn an_empty_habit_list_is_fine() {
        let mut app = app(&TempDir::new("none"));
        app.config.habits.clear();
        for key in [KeyCode::Tab, KeyCode::BackTab, KeyCode::Char(' ')] {
            app.on_key(key.into());
        }
    }

    #[test]
    fn vim_motions_move_around_the_grid() {
        let mut app = app(&TempDir::new("vim"));
        // From Wednesday 16 December 2026, in a week from the 13th to the 19th.
        for (keys, day) in [
            ("3h", 13),
            ("2k", 2),
            ("0", 13),
            ("^", 13),
            ("$", 19),
            ("2$", 26),
            ("w", 20),
            ("2w", 27),
            ("b", 13),
            ("bb", 6),
            ("2b", 6),
            ("gg", 1),
            ("9G", 9),
            ("9gg", 9),
            ("G", 30),
            ("99j", 30),
        ] {
            app.selected = date(2026, 12, 16);
            press(&mut app, keys);
            assert_eq!(app.selected, date(2026, 12, day), "{keys}");
        }

        press(&mut app, "2{");
        assert_eq!(app.selected, date(2026, 10, 30));
        press(&mut app, "G");
        assert_eq!(app.selected, date(2026, 10, 31));
        press(&mut app, "}");
        assert_eq!(app.selected, date(2026, 11, 30));

        press(&mut app, "^Wl");
        assert_eq!(app.habit, 1);
        press(&mut app, "2^Wh");
        assert_eq!(app.habit, 2);
    }
}
