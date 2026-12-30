//! The habit log: one CSV file per month, with one row per habit and done day.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use jiff::ToSpan;
use jiff::civil::Date;

use crate::config::Habit;
use crate::files::{self, month_name};

const HEADER: &str = "date,habit";

/// The habits done on each day.
type Days = BTreeMap<Date, BTreeSet<String>>;

#[derive(Debug)]
pub struct HabitLog {
    dir: PathBuf,
    days: Days,
}

impl HabitLog {
    /// Reads every `YYYY-MM.csv` in `dir`. A missing folder is an empty log.
    pub fn load(dir: PathBuf) -> Result<Self, String> {
        let mut days = Days::new();
        for path in files::month_files(&dir)? {
            days.extend(read_month(&path)?);
        }
        Ok(Self { dir, days })
    }

    pub fn is_done(&self, habit: &str, date: Date) -> bool {
        self.days
            .get(&date)
            .is_some_and(|habits| habits.contains(habit))
    }

    /// Marks or unmarks a day and saves its month.
    ///
    /// The file is read again first, so changes made outside the app are kept,
    /// and so are habits that are no longer in the config.
    pub fn set(&mut self, habit: &str, date: Date, done: bool) -> Result<(), String> {
        let path = files::month_path(&self.dir, date);
        let mut month = read_month(&path)?;
        let habits = month.entry(date).or_default();
        if done {
            habits.insert(habit.to_string());
        } else {
            habits.remove(habit);
        }
        files::write(&path, &format_month(&month))?;

        self.days
            .retain(|day, _| day.first_of_month() != date.first_of_month());
        self.days.extend(month);
        Ok(())
    }

    /// Gives a habit's days to a new name, in every file.
    pub fn rename(&mut self, old: &str, new: &str) -> Result<(), String> {
        let mut changed = Vec::new();
        for path in files::month_files(&self.dir)? {
            let mut month = read_month(&path)?;
            if month.values().any(|habits| habits.contains(new)) {
                return Err(format!("{new} already has days of its own"));
            }
            let mut is_changed = false;
            for habits in month.values_mut() {
                if habits.remove(old) {
                    habits.insert(new.to_string());
                    is_changed = true;
                }
            }
            if is_changed {
                changed.push((path, month));
            }
        }
        for (path, month) in changed {
            files::write(&path, &format_month(&month))?;
        }
        *self = Self::load(self.dir.clone())?;
        Ok(())
    }

    /// Days done in a row up to today. Today only counts once it is done, so
    /// the streak does not drop to zero every morning.
    pub fn streak(&self, habit: &str, today: Date) -> usize {
        let mut day = Some(today);
        if !self.is_done(habit, today) {
            day = today.yesterday().ok();
        }
        let mut streak = 0;
        while let Some(date) = day.filter(|&date| self.is_done(habit, date)) {
            streak += 1;
            day = date.yesterday().ok();
        }
        streak
    }

    /// How many days are done in the week of `date`, which starts on Sunday.
    pub fn week_total(&self, habit: &str, date: Date) -> usize {
        let (start, end) = week(date);
        self.count(habit, start, end)
    }

    /// Weeks in a row that reached the goal. This week only counts once it has.
    pub fn week_streak(&self, habit: &str, goal: usize, today: Date) -> usize {
        let reached = |day: &Date| self.week_total(habit, *day) >= goal.max(1);
        let before = |day: Date| day.checked_sub(1.week()).ok();
        let mut day = Some(today);
        if !reached(&today) {
            day = before(today);
        }
        let mut streak = 0;
        while let Some(date) = day.filter(reached) {
            streak += 1;
            day = before(date);
        }
        streak
    }

    /// The streak as it is shown: in days, or in weeks for a weekly goal.
    pub fn streak_text(&self, habit: &Habit, today: Date) -> String {
        match habit.weekly_goal() {
            Some(goal) => format!("{}w", self.week_streak(&habit.name, goal, today)),
            None => self.streak(&habit.name, today).to_string(),
        }
    }

    /// Days done and days to do from `start` to `end`. More than the goal of a
    /// week does not make up for another one.
    pub fn completion(&self, habit: &Habit, start: Date, end: Date) -> (usize, usize) {
        let goal = habit.weekly_goal().unwrap_or(7);
        let (mut done, mut due) = (0, 0);
        let mut day = start;
        while day <= end {
            let last = week(day).1.min(end);
            let days = (last - day).get_days() as usize + 1;
            let done_in_week = self.count(&habit.name, day, last).min(goal);
            done += done_in_week;
            // A part of a week has a part of the goal, rounded down.
            due += done_in_week.max(goal * days / 7);
            let Ok(next) = last.tomorrow() else { break };
            day = next;
        }
        (done, due)
    }

    /// The first day a habit was ever done.
    pub fn first_done(&self, habit: &str) -> Option<Date> {
        let mut days = self.days.iter();
        let first = days.find(|(_, habits)| habits.contains(habit));
        first.map(|(&date, _)| date)
    }

    /// How many days are done from `start` to `end`, both included.
    pub fn count(&self, habit: &str, start: Date, end: Date) -> usize {
        let days = self.days.range(start..=end);
        days.filter(|(_, habits)| habits.contains(habit)).count()
    }

    /// How many days of the month of `date` are done.
    pub fn month_total(&self, habit: &str, date: Date) -> usize {
        self.count(habit, date.first_of_month(), date.last_of_month())
    }
}

/// The Sunday and the Saturday of a week.
fn week(date: Date) -> (Date, Date) {
    let weekday = i64::from(date.weekday().to_sunday_zero_offset());
    (
        date.saturating_sub(weekday.days()),
        date.saturating_add((6 - weekday).days()),
    )
}

fn read_month(path: &Path) -> Result<Days, String> {
    let text = files::read(path)?;
    let month = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut days = Days::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line == HEADER {
            continue;
        }
        // Stop at a bad row instead of skipping it: the next save would lose it.
        let (date, habit) = parse_row(line, &month)
            .ok_or_else(|| format!("{} line {}: bad row {line:?}", path.display(), index + 1))?;
        days.entry(date).or_default().insert(habit.to_string());
    }
    Ok(days)
}

fn parse_row<'a>(line: &'a str, month: &str) -> Option<(Date, &'a str)> {
    let (date, habit) = line.split_once(',')?;
    let date: Date = date.parse().ok()?;
    (month_name(date) == month && !habit.is_empty()).then_some((date, habit))
}

fn format_month(days: &Days) -> String {
    let mut text = format!("{HEADER}\n");
    for (date, habits) in days {
        for habit in habits {
            text.push_str(&format!("{date},{habit}\n"));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::TempDir;
    use jiff::civil::date;

    fn load(dir: &TempDir) -> HabitLog {
        HabitLog::load(dir.0.clone()).unwrap()
    }

    #[test]
    fn marks_are_saved_sorted_and_loaded_again() {
        let dir = TempDir::new("save");
        let mut log = load(&dir);
        log.set("reading", date(2026, 12, 30), true).unwrap();
        log.set("exercise", date(2026, 12, 30), true).unwrap();
        log.set("reading", date(2026, 12, 2), true).unwrap();
        log.set("reading", date(2027, 1, 1), true).unwrap();
        assert_eq!(
            dir.read("2026-12.csv"),
            "date,habit\n2026-12-02,reading\n2026-12-30,exercise\n2026-12-30,reading\n"
        );
        assert!(load(&dir).is_done("reading", date(2027, 1, 1)));

        log.set("reading", date(2026, 12, 30), false).unwrap();
        let log = load(&dir);
        assert!(!log.is_done("reading", date(2026, 12, 30)));
        assert!(log.is_done("exercise", date(2026, 12, 30)));
        assert!(log.is_done("reading", date(2026, 12, 2)));
    }

    #[test]
    fn saving_keeps_changes_made_outside_the_app() {
        let dir = TempDir::new("outside");
        let mut log = load(&dir);
        dir.write("2026-12.csv", "date,habit\r\n2026-12-01,old habit\r\n");
        log.set("reading", date(2026, 12, 2), true).unwrap();
        assert!(log.is_done("old habit", date(2026, 12, 1)));
        assert!(dir.read("2026-12.csv").contains("2026-12-01,old habit\n"));
    }

    #[test]
    fn bad_rows_are_reported_and_never_overwritten() {
        for row in [
            "<<<<<<< HEAD",
            "2026-12-32,x",
            "2026-11-01,x",
            "2026-12-01,",
        ] {
            let dir = TempDir::new("bad");
            let mut log = load(&dir);
            let text = format!("date,habit\n{row}\n");
            dir.write("2026-12.csv", &text);
            let error = HabitLog::load(dir.0.clone()).unwrap_err();
            assert!(error.contains("2026-12.csv line 2"), "{error}");
            assert!(log.set("reading", date(2026, 12, 2), true).is_err());
            assert_eq!(dir.read("2026-12.csv"), text);
        }
    }

    #[test]
    fn streak_crosses_months_and_survives_the_morning() {
        let dir = TempDir::new("streak");
        let mut log = load(&dir);
        for day in [date(2026, 12, 30), date(2026, 12, 31), date(2027, 1, 1)] {
            log.set("reading", day, true).unwrap();
        }
        assert_eq!(log.streak("reading", date(2027, 1, 1)), 3);
        assert_eq!(log.streak("reading", date(2027, 1, 2)), 3);
        assert_eq!(log.streak("reading", date(2027, 1, 3)), 0);
        assert_eq!(log.month_total("reading", date(2026, 12, 5)), 2);
    }

    #[test]
    fn a_weekly_goal_leaves_days_to_rest() {
        let dir = TempDir::new("goal");
        let mut log = load(&dir);
        // Three times in the weeks from 13 and 20 December, and once more on
        // Sunday the 27th. Four times in the week before, with one too few in
        // the one before that.
        for day in [1, 3, 6, 7, 8, 9, 14, 16, 18, 20, 23, 26, 27] {
            log.set("gym", date(2026, 12, day), true).unwrap();
        }
        let streak = |log: &HabitLog, day| log.week_streak("gym", 3, date(2026, 12, day));
        assert_eq!((streak(&log, 26), streak(&log, 30)), (3, 3));
        log.set("gym", date(2026, 12, 29), true).unwrap();
        log.set("gym", date(2026, 12, 30), true).unwrap();
        assert_eq!(streak(&log, 30), 4);
        // The week goes on in the next year.
        assert_eq!(log.week_streak("gym", 3, date(2027, 1, 2)), 4);
        assert_eq!(log.week_streak("gym", 3, date(2027, 1, 10)), 0);

        let mut gym = Habit::new("gym", "");
        let (start, end) = (date(2026, 12, 6), date(2026, 12, 26));
        assert_eq!(log.streak_text(&gym, date(2026, 12, 30)), "2");
        assert_eq!(log.completion(&gym, start, end), (10, 21));
        gym.goal = Some(3);
        assert_eq!(log.streak_text(&gym, date(2026, 12, 30)), "4w");
        assert_eq!(log.completion(&gym, start, end), (9, 9));
        // On Monday nothing is late yet.
        let monday = date(2026, 12, 21);
        assert_eq!(log.completion(&gym, start, monday), (7, 7));
        gym.goal = Some(4);
        assert_eq!(log.completion(&gym, start, end), (10, 12));
    }
}
