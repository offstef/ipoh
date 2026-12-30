//! What the keys do on the stats screen.

use jiff::civil::{Date, date};

use super::App;
use crate::config::Habit;
use crate::keys::{Action, Command};

/// The state of the stats screen.
pub struct StatsView {
    pub year: i16,
    /// One habit for the year grid, or none for all together.
    pub habit: Option<usize>,
}

impl App {
    pub(super) fn on_stats_command(&mut self, command: Command) {
        let times = command.times() as usize;
        let years = command.times() as i16;
        let habits = self.config.habits.len() + 1;
        let current = self.stats.habit.map_or(0, |habit| habit + 1);
        let show = |index: usize| (index % habits).checked_sub(1);
        match command.action {
            Action::PreviousBlock | Action::Left => {
                self.stats.year = (self.stats.year - years).max(1);
            }
            Action::NextBlock | Action::Right => {
                self.stats.year = (self.stats.year + years).min(self.today.year());
            }
            Action::Today => self.stats.year = self.today.year(),
            Action::NextPane | Action::Down => self.stats.habit = show(current + times),
            Action::PreviousPane | Action::Up => {
                self.stats.habit = show(current + habits - times % habits);
            }
            _ => {}
        }
    }

    /// Days done and days to do in the shown year. Counting starts at the
    /// first time a habit was done, and stops today.
    pub fn completion(&self, habit: &Habit) -> (usize, usize) {
        let year = self.stats.year;
        let start = match self.habit_log.first_done(&habit.name) {
            Some(first) => first.max(date(year, 1, 1)),
            None => return (0, 0),
        };
        let end = date(year, 12, 31).min(self.today);
        if start > end {
            return (0, 0);
        }
        self.habit_log.completion(habit, start, end)
    }

    /// How much of the habits was done on a day, from 0 to 1.
    pub fn share_done(&self, day: Date) -> f64 {
        let habits = &self.config.habits;
        let shown = match self.stats.habit {
            Some(habit) => habits.get(habit..=habit).unwrap_or_default(),
            None => habits,
        };
        let done = shown
            .iter()
            .filter(|habit| self.habit_log.is_done(&habit.name, day));
        done.count() as f64 / shown.len().max(1) as f64
    }
}

#[cfg(test)]
mod tests {
    use crate::app::tests::{app, press};
    use crate::config::Habit;
    use crate::files::tests::TempDir;
    use jiff::civil::date;

    #[test]
    fn completion_counts_from_the_first_time() {
        let dir = TempDir::new("stats");
        let mut app = app(&dir);
        for day in [date(2025, 12, 31), date(2026, 12, 29), date(2026, 12, 30)] {
            app.habit_log.set("reading", day, true).unwrap();
        }
        app.habit_log
            .set("exercise", date(2026, 12, 27), true)
            .unwrap();
        press(&mut app, "6gt");
        assert_eq!(app.completion(&Habit::new("exercise", "")), (1, 4));
        assert_eq!(app.completion(&Habit::new("reading", "")), (2, 364));
        assert_eq!(app.completion(&Habit::new("meditation", "")), (0, 0));
        assert!((app.share_done(date(2026, 12, 30)) - 1.0 / 3.0).abs() < 1e-9);
        press(&mut app, "{");
        assert_eq!(app.completion(&Habit::new("reading", "")), (1, 1));
        assert_eq!(app.completion(&Habit::new("exercise", "")), (0, 0));
        press(&mut app, "9}jj");
        assert_eq!((app.stats.year, app.stats.habit), (2026, Some(1)));
        assert_eq!(app.share_done(date(2026, 12, 30)), 1.0);
        press(&mut app, "2j");
        assert_eq!(app.stats.habit, None);
        press(&mut app, "k");
        assert_eq!(app.stats.habit, Some(2));
        press(&mut app, "9999{");
        assert_eq!(app.stats.year, 1);
    }
}
