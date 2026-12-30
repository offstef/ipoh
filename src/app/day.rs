//! The habits and the money of a day, next to its note in the journal.

use jiff::civil::Date;

use super::{App, Tab};
use crate::keys::{Action, Command};
use crate::notes::file_name;

/// A line of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayRow {
    Habit(usize),
    /// What was spent on the day.
    Spent,
    /// An entry, by its row in the month.
    Entry(usize),
}

impl App {
    /// The day of the open note, if its name is a date up to today.
    pub fn journal_day(&self) -> Option<Date> {
        let name = file_name(&self.notes.open.as_ref()?.id);
        let day: Date = name.parse().ok()?;
        (day.to_string() == name && day <= self.today).then_some(day)
    }

    pub fn day_rows(&self, day: Date) -> Vec<DayRow> {
        let habits = (0..self.config.habits.len()).map(DayRow::Habit);
        let month = self.ledger.month(day).into_iter().enumerate();
        let entries = month.filter(|(_, entry)| entry.date == day);
        let entries = entries.map(|(row, _)| DayRow::Entry(row));
        habits.chain([DayRow::Spent]).chain(entries).collect()
    }

    pub(super) fn on_day_command(&mut self, command: Command) {
        if let Some(week) = self.review_week() {
            return self.on_week_command(week, command);
        }
        let Some(day) = self.journal_day() else {
            return;
        };
        let rows = self.day_rows(day);
        if let Some(row) = command.move_in_list(self.notes.day_row, rows.len()) {
            self.notes.day_row = row;
            return;
        }
        let Some(&row) = rows.get(self.notes.day_row) else {
            return;
        };
        match (command.action, row) {
            (Action::Toggle, DayRow::Habit(habit)) => self.toggle_habit(habit, day),
            (Action::Open | Action::Edit, row) => self.open_day_row(day, row),
            _ => {}
        }
    }

    /// Shows the habit or the entry on its own screen.
    fn open_day_row(&mut self, day: Date, row: DayRow) {
        match row {
            DayRow::Habit(habit) => {
                self.show_tab(Tab::Habits);
                (self.habit, self.selected) = (habit, day);
            }
            DayRow::Spent | DayRow::Entry(_) => {
                self.show_tab(Tab::Money);
                self.show_entry(day, row);
            }
        }
    }

    pub(super) fn show_entry(&mut self, day: Date, row: DayRow) {
        let month = self.ledger.month(day);
        // Without an entry on the day, the one before it.
        let first = month.iter().position(|entry| entry.date <= day);
        self.money.row = match row {
            DayRow::Entry(row) => row,
            _ => first.unwrap_or(0),
        };
        self.money.month = day.first_of_month();
        self.money.search.clear();
        self.clamp_money_row();
    }

    /// As on the other screens, a second click marks a habit or opens an entry.
    pub(super) fn click_day_row(&mut self, row: usize, was_selected: bool) {
        if let Some(week) = self.review_week() {
            return self.click_week_row(week, row, was_selected);
        }
        self.notes.day_row = row;
        let day = self.journal_day();
        if let Some(day) = day.filter(|_| was_selected) {
            match self.day_rows(day).get(row) {
                Some(&DayRow::Habit(habit)) => self.toggle_habit(habit, day),
                Some(&row) => self.open_day_row(day, row),
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::notes::Pane;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;
    use crate::money::tests::{add, entry};
    use jiff::civil::date;

    #[test]
    fn a_day_of_the_journal_has_its_habits_and_money() {
        let dir = TempDir::new("day");
        let mut app = app(&dir);
        let day = date(2026, 12, 29);
        for (on, note) in [(30, "Coffee"), (29, "Cinema"), (28, "Tea")] {
            let entry = entry(date(2026, 12, on), -450, "fun", note);
            app.ledger.apply(&add(entry)).unwrap();
        }
        dir.write("notes/journal/2026-12-29.md", "# 2026-12-29\n");
        dir.write("notes/journal/2027-01-01.md", "later\n");
        dir.write("notes/plain.md", "x\n");
        press(&mut app, "3gtj");
        assert_eq!(app.journal_day(), Some(day));
        let habits = [0, 1, 2].map(DayRow::Habit);
        let money = [DayRow::Spent, DayRow::Entry(1)];
        assert_eq!(app.day_rows(day), [&habits[..], &money].concat());

        // The panel comes after the backlinks.
        press(&mut app, "KJJ");
        assert_eq!(app.notes.pane, Pane::Text);
        press(&mut app, "JJj ");
        assert_eq!(app.notes.pane, Pane::Day);
        assert!(app.habit_log.is_done("reading", day));
        type_keys(&mut app, "\n");
        assert_eq!((app.tab, app.habit, app.selected), (Tab::Habits, 1, day));
        press(&mut app, "2LG");
        type_keys(&mut app, "\n");
        assert_eq!(app.tab, Tab::Money);
        assert_eq!(app.selected_entry().unwrap().note, "Cinema");

        // Another note has no such panel.
        press(&mut app, "L");
        assert_eq!(app.notes.pane, Pane::Day);
        type_keys(&mut app, "/plain\n");
        assert_eq!((app.journal_day(), app.notes.pane), (None, Pane::Text));
        press(&mut app, "JJ");
        assert_eq!(app.notes.pane, Pane::Tree);
        app.select_note("journal/2027-01-01");
        assert_eq!(app.journal_day(), None);
    }
}
