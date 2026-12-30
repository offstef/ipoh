//! The weekly reviews: a note for each week that is over. What it starts with
//! only depends on the week, so two computers that both make it have the same
//! file. The numbers of the week are not in it, but next to it on screen.
//!
//! `reviews.csv` has the weeks that got one, so that a deleted review does not
//! come back.

use std::path::Path;

use jiff::ToSpan;
use jiff::civil::Date;

use crate::files::{self, format_rows, read_rows};
use crate::notes::file_name;

pub const FOLDER: &str = "reviews";
const PREFIX: &str = "week ";
const LOG: &str = "reviews.csv";
const HEADER: [&str; 1] = ["week"];

/// The note for the week that starts on a Sunday.
pub fn note_id(start: Date) -> String {
    format!("{FOLDER}/{PREFIX}{start}")
}

pub fn template(start: Date) -> String {
    format!("# 週報 Week of {start}\n\n## 良かった事 What went well\n\n## 来週 Next week\n\n")
}

/// The first day of the week that a note is about.
pub fn week_of(id: &str) -> Option<Date> {
    let day = file_name(id).strip_prefix(PREFIX)?;
    let start: Date = day.parse().ok()?;
    let is_sunday = start.weekday().to_sunday_zero_offset() == 0;
    (start.to_string() == day && is_sunday).then_some(start)
}

/// The Sunday that started the last week that is over.
pub fn last_week(today: Date) -> Date {
    let weekday = i64::from(today.weekday().to_sunday_zero_offset());
    today.saturating_sub((weekday + 7).days())
}

/// The weeks to look at: those since the last review, or only the last one.
pub fn open_weeks(done: &[Date], today: Date) -> Vec<Date> {
    let last = last_week(today);
    let Some(&newest) = done.iter().max() else {
        return vec![last];
    };
    // Nobody wants a pile of them after a long break.
    let weeks = (0..4).map(|weeks: i64| last.saturating_sub(weeks.weeks()));
    let mut weeks: Vec<_> = weeks.take_while(|week| *week > newest).collect();
    weeks.reverse();
    weeks
}

pub fn read_done(data_dir: &Path) -> Result<Vec<Date>, String> {
    read_rows(&data_dir.join(LOG), &HEADER, |record| {
        record.get(0)?.parse().ok()
    })
}

pub fn add_done(data_dir: &Path, week: Date) -> Result<(), String> {
    let mut weeks = read_done(data_dir)?;
    weeks.push(week);
    weeks.sort();
    weeks.dedup();
    let rows = weeks.iter().map(|week| [week.to_string()]);
    files::write(&data_dir.join(LOG), &format_rows(HEADER, rows)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn weeks_start_on_sunday() {
        // 27 December 2026 is a Sunday.
        assert_eq!(last_week(date(2026, 12, 26)), date(2026, 12, 13));
        for day in [27, 28, 30] {
            assert_eq!(last_week(date(2026, 12, day)), date(2026, 12, 20));
        }
        assert_eq!(last_week(date(2027, 1, 3)), date(2026, 12, 27));
        let id = note_id(date(2026, 12, 20));
        assert_eq!(week_of(&id), Some(date(2026, 12, 20)));
        for id in [
            "week 2026-12-21",
            "2026-12-20",
            "week 1",
            "weekly 2026-12-20",
        ] {
            assert_eq!(week_of(id), None, "{id}");
        }
    }

    #[test]
    fn missed_weeks_are_made_up_for() {
        let today = date(2026, 12, 30);
        assert_eq!(open_weeks(&[], today), [date(2026, 12, 20)]);
        assert_eq!(open_weeks(&[date(2026, 12, 20)], today), []);
        assert_eq!(
            open_weeks(&[date(2026, 12, 6)], today),
            [date(2026, 12, 13), date(2026, 12, 20)]
        );
        assert_eq!(open_weeks(&[date(2025, 1, 5)], today).len(), 4);
    }
}
