//! Money that comes in or goes out every month. `recurring.csv` has one row per
//! rule, and the entries follow from it: they are never written to the files of
//! the months. So two computers that both open a new month cannot add it twice.
//! `skipped.csv` has the entries that were deleted, or changed for one month.

use std::path::Path;

use jiff::ToSpan;
use jiff::civil::Date;

use super::{Entry, parse_amount, plain_amount};
use crate::files::{format_rows, read_rows};

const HEADER: [&str; 6] = ["day", "start", "end", "amount", "category", "note"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// The day of the month, or its last one in shorter months.
    pub day: i8,
    /// No entries before this date.
    pub start: Date,
    /// No entries after this date.
    pub end: Option<Date>,
    pub cents: i64,
    pub category: String,
    pub note: String,
}

impl Rule {
    /// The entry in the month of `date`, if there is one.
    pub fn entry(&self, date: Date) -> Option<Entry> {
        let first = date.first_of_month();
        let day = self.day.min(first.days_in_month());
        let date = first.with().day(day).build().ok()?;
        let is_in_time = self.start <= date && self.end.is_none_or(|end| date <= end);
        is_in_time.then(|| Entry {
            date,
            cents: self.cents,
            category: self.category.clone(),
            note: self.note.clone(),
            recurring: true,
        })
    }

    /// The entries up to a day, oldest first.
    pub fn entries(&self, until: Date) -> impl Iterator<Item = Entry> {
        let until = self.end.map_or(until, |end| end.min(until));
        let months = self.start.first_of_month().series(1.month());
        let months = months.take_while(move |month| *month <= until);
        let entries = months.filter_map(|month| self.entry(month));
        entries.filter(move |entry| entry.date <= until)
    }

    /// The date of the first entry on a day or after it.
    pub fn next(&self, day: Date) -> Option<Date> {
        let day = day.max(self.start);
        let following = day.first_of_month().checked_add(1.month()).ok();
        let entries = [Some(day), following].into_iter().flatten();
        let mut dates = entries.filter_map(|month| Some(self.entry(month)?.date));
        dates.find(|date| *date >= day)
    }

    /// Whether both would add the same entries at some time.
    pub fn overlaps(&self, other: &Rule) -> bool {
        let same = |a: &Rule| (a.day, a.cents, a.category.clone(), a.note.clone());
        let ends_before = |a: &Rule, b: &Rule| a.end.is_some_and(|end| end < b.start);
        same(self) == same(other) && !ends_before(self, other) && !ends_before(other, self)
    }
}

pub fn read_rules(path: &Path) -> Result<Vec<Rule>, String> {
    let mut rules: Vec<Rule> = Vec::new();
    for rule in read_rows(path, &HEADER, parse_rule)? {
        // A sync can leave the same row twice.
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    Ok(rules)
}

fn parse_rule(record: &csv::StringRecord) -> Option<Rule> {
    let [day, start, end, amount, category, note] =
        record.iter().collect::<Vec<_>>().try_into().ok()?;
    let end = match end {
        "" => None,
        end => Some(end.parse().ok()?),
    };
    Some(Rule {
        day: day.parse().ok().filter(|day| (1..=31).contains(day))?,
        start: start.parse().ok()?,
        end,
        cents: parse_amount(amount)?,
        category: category.to_string(),
        note: note.to_string(),
    })
}

pub fn format_rules(rules: &[Rule]) -> Result<String, String> {
    let rows = rules.iter().map(|rule| {
        [
            rule.day.to_string(),
            rule.start.to_string(),
            rule.end.map_or(String::new(), |end| end.to_string()),
            plain_amount(rule.cents),
            rule.category.clone(),
            rule.note.clone(),
        ]
    });
    format_rows(HEADER, rows)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use jiff::civil::date;

    pub fn rule(start: Date, cents: i64, note: &str) -> Rule {
        Rule {
            day: start.day(),
            start,
            end: None,
            cents,
            category: "rent".to_string(),
            note: note.to_string(),
        }
    }

    #[test]
    fn the_day_fits_short_months() {
        let mut rule = rule(date(2026, 12, 31), -100, "");
        let dates = |rule: &Rule, until| -> Vec<_> {
            let entries = rule.entries(until);
            entries.map(|entry| entry.date.to_string()).collect()
        };
        assert_eq!(
            dates(&rule, date(2027, 3, 30)),
            ["2026-12-31", "2027-01-31", "2027-02-28"]
        );
        assert_eq!(rule.next(date(2027, 2, 1)), Some(date(2027, 2, 28)));
        assert_eq!(rule.next(date(2027, 3, 1)), Some(date(2027, 3, 31)));
        assert_eq!(rule.next(date(2020, 3, 1)), Some(date(2026, 12, 31)));
        rule.end = Some(date(2027, 1, 31));
        assert_eq!(dates(&rule, date(2027, 3, 30)).len(), 2);
        assert_eq!(rule.next(date(2027, 2, 1)), None);
        assert!(dates(&rule, date(2026, 12, 30)).is_empty());
        // Starting after that day of the month means the next month.
        rule.day = 1;
        assert_eq!(rule.next(date(2026, 12, 31)), Some(date(2027, 1, 1)));
    }
}
