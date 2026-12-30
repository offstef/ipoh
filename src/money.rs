//! Money entries: one CSV file per month, with one row per entry.

pub mod amount;
pub mod recurring;
pub mod savings;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use jiff::civil::Date;

use crate::files::{self, format_rows, month_name, read_rows};
pub use amount::{
    display_amount, left_text, parse_amount, plain_amount, short_amount, signed_amount,
};
use recurring::{Rule, format_rules, read_rules};
use savings::Savings;

const HEADER: [&str; 4] = ["date", "amount", "category", "note"];
const RULES: &str = "recurring.csv";
const SKIPPED: &str = "skipped.csv";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    pub date: Date,
    /// Negative for spending, positive for income.
    pub cents: i64,
    pub category: String,
    pub note: String,
    /// Whether it comes from a rule, and not from the file of its month.
    pub recurring: bool,
}

/// One change to the entries: adding has no `old`, deleting has no `new`.
#[derive(Clone, Debug)]
pub struct Change {
    pub old: Option<Entry>,
    pub new: Option<Entry>,
}

impl Change {
    pub fn reversed(self) -> Self {
        Self {
            old: self.new,
            new: self.old,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub income: i64,
    /// Positive.
    pub spent: i64,
    /// Spending per category, highest first.
    pub categories: Vec<(String, i64)>,
}

#[derive(Debug)]
pub struct Ledger {
    dir: PathBuf,
    /// Entries by the first day of their month, in the order of the file.
    months: BTreeMap<Date, Vec<Entry>>,
    rules: Vec<Rule>,
    /// Entries of rules that are left out.
    skipped: BTreeSet<Entry>,
    /// The entries of the rules up to today, by the first day of their month.
    added: BTreeMap<Date, BTreeSet<Entry>>,
    today: Date,
    savings: Savings,
}

impl Ledger {
    pub fn load(dir: PathBuf, today: Date) -> Result<Self, String> {
        let mut months = BTreeMap::new();
        for path in files::month_files(&dir)? {
            let entries = read_month(&path)?;
            if let Some(first) = entries.first() {
                months.insert(first.date.first_of_month(), entries);
            }
        }
        let mut ledger = Self {
            rules: read_rules(&dir.join(RULES))?,
            skipped: read_skipped(&dir.join(SKIPPED))?,
            savings: Savings::read(&dir)?,
            dir,
            months,
            added: BTreeMap::new(),
            today,
        };
        ledger.add_recurring();
        Ok(ledger)
    }

    pub fn set_today(&mut self, today: Date) {
        if today != self.today {
            self.today = today;
            self.add_recurring();
        }
    }

    /// Works out the entries of the rules. They are sets, so rules that overlap
    /// after a sync do not add the same entry twice.
    fn add_recurring(&mut self) {
        self.added.clear();
        for entry in self.rules.iter().flat_map(|rule| rule.entries(self.today)) {
            if !self.skipped.contains(&entry) {
                let month = self.added.entry(entry.date.first_of_month());
                month.or_default().insert(entry);
            }
        }
    }

    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// Replaces the rules, unless they were changed outside the app.
    pub fn set_rules(&mut self, old: &[Rule], new: Vec<Rule>) -> Result<(), String> {
        let path = self.dir.join(RULES);
        let on_disk = read_rules(&path)?;
        if on_disk != old {
            self.rules = on_disk;
            self.add_recurring();
            return Err("these were changed outside the app, so nothing was saved".to_string());
        }
        files::write(&path, &format_rules(&new)?)?;
        self.rules = new;
        self.add_recurring();
        Ok(())
    }

    pub fn is_skipped(&self, entry: &Entry) -> bool {
        self.skipped.contains(entry)
    }

    /// Leaves out the entry of a rule, or takes it back in.
    pub fn skip(&mut self, entry: &Entry, skip: bool) -> Result<(), String> {
        let path = self.dir.join(SKIPPED);
        let mut skipped = read_skipped(&path)?;
        if skip {
            skipped.insert(entry.clone());
        } else {
            skipped.remove(entry);
        }
        files::write(&path, &format_entries(&skipped)?)?;
        self.skipped = skipped;
        self.add_recurring();
        Ok(())
    }

    pub fn savings(&self) -> &Savings {
        &self.savings
    }

    /// Changes the savings, and returns them from before and after. The files are
    /// read again first, so changes made outside the app are kept.
    pub fn change_savings(
        &mut self,
        change: impl FnOnce(&mut Savings) -> Result<(), String>,
    ) -> Result<(Savings, Savings), String> {
        let before = Savings::read(&self.dir)?;
        self.savings = before.clone();
        let mut after = before.clone();
        change(&mut after)?;
        after.write(&self.dir, &before)?;
        self.savings = after.clone();
        Ok((before, after))
    }

    /// Replaces the savings, unless they were changed outside the app.
    pub fn set_savings(&mut self, old: &Savings, new: Savings) -> Result<(), String> {
        self.savings = Savings::read(&self.dir)?;
        if self.savings != *old {
            return Err("these were changed outside the app, so nothing was saved".to_string());
        }
        new.write(&self.dir, old)?;
        self.savings = new;
        Ok(())
    }

    /// The entries of the month of `date`, newest first.
    pub fn month(&self, date: Date) -> Vec<&Entry> {
        let month = date.first_of_month();
        let entries = self.months.get(&month).into_iter().flatten().rev();
        let added = self.added.get(&month).into_iter().flatten();
        let mut entries: Vec<_> = entries.chain(added).collect();
        entries.sort_by_key(|entry| Reverse(entry.date));
        entries
    }

    /// Every entry, newest first.
    pub fn all(&self) -> Vec<&Entry> {
        let months: BTreeSet<_> = self.months.keys().chain(self.added.keys()).collect();
        let months = months.into_iter().rev();
        months.flat_map(|&month| self.month(month)).collect()
    }

    /// Every category in use, in alphabetical order.
    pub fn categories(&self) -> BTreeSet<&str> {
        let added = self.added.values().flatten();
        let entries = self.months.values().flatten().chain(added);
        entries.map(|entry| entry.category.as_str()).collect()
    }

    pub fn totals(&self, date: Date) -> Totals {
        let mut totals = Totals::default();
        let mut categories = BTreeMap::new();
        for entry in self.month(date) {
            if entry.cents < 0 {
                totals.spent -= entry.cents;
                *categories.entry(entry.category.clone()).or_default() -= entry.cents;
            } else {
                totals.income += entry.cents;
            }
        }
        totals.categories = categories.into_iter().collect();
        totals.categories.sort_by_key(|&(_, cents)| Reverse(cents));
        totals
    }

    /// What was spent from the start of the month to the end of each day in it.
    pub fn spent_by_day(&self, month: Date) -> Vec<i64> {
        let mut days = vec![0; month.days_in_month() as usize];
        for entry in self.month(month) {
            days[entry.date.day() as usize - 1] -= entry.cents.min(0);
        }
        let mut total = 0;
        for day in &mut days {
            total += *day;
            *day = total;
        }
        days
    }

    /// Saves a change. The files are read again first, so changes made outside
    /// the app are kept.
    pub fn apply(&mut self, change: &Change) -> Result<(), String> {
        let from_rule = |entry: &Option<Entry>| entry.clone().filter(|entry| entry.recurring);
        let in_file = |entry: &Option<Entry>| entry.clone().filter(|entry| !entry.recurring);
        let files = Change {
            old: in_file(&change.old),
            new: in_file(&change.new),
        };
        // Not both at once, since only an entry of a file can be changed.
        if let Some(back) = from_rule(&change.new) {
            // First, so that a crash in between leaves it twice instead of losing it.
            self.skip(&back, false)?;
            let result = self.apply_to_files(&files);
            if result.is_err() {
                self.skip(&back, true)?;
            }
            return result;
        }
        self.apply_to_files(&files)?;
        from_rule(&change.old).map_or(Ok(()), |entry| self.skip(&entry, true))
    }

    fn apply_to_files(&mut self, change: &Change) -> Result<(), String> {
        let Change { old, new } = change;
        let old_month = old.as_ref().map(|entry| entry.date.first_of_month());
        let new_month = new.as_ref().map(|entry| entry.date.first_of_month());

        // Check that the old entry is still there before writing anything.
        let mut entries = match old_month.or(new_month) {
            Some(month) => self.reload(month)?,
            None => return Ok(()),
        };
        let position = match old {
            Some(old) => Some(
                entries
                    .iter()
                    .position(|entry| entry == old)
                    .ok_or("this entry was changed outside the app, so nothing was saved")?,
            ),
            None => None,
        };

        if let Some(position) = position {
            let same_day = old.as_ref().map(|old| old.date) == new.as_ref().map(|new| new.date);
            if let (Some(new), true) = (new, same_day) {
                entries[position] = new.clone();
                return self.save(new.date.first_of_month(), entries);
            }
            entries.remove(position);
        }
        if let (Some(new), Some(month)) = (new, new_month) {
            // Between two months, write the new one first: a crash in between
            // then leaves the entry twice instead of losing it.
            let mut target = if old_month.is_some_and(|old_month| old_month != month) {
                self.reload(month)?
            } else {
                std::mem::take(&mut entries)
            };
            // After the last entry that is not newer, so the file stays sorted.
            let index = target.iter().rposition(|entry| entry.date <= new.date);
            target.insert(index.map_or(0, |index| index + 1), new.clone());
            self.save(month, target)?;
        }
        match old_month {
            Some(month) if new_month != old_month => self.save(month, entries),
            _ => Ok(()),
        }
    }

    fn reload(&mut self, month: Date) -> Result<Vec<Entry>, String> {
        let entries = read_month(&files::month_path(&self.dir, month))?;
        self.months.insert(month, entries.clone());
        Ok(entries)
    }

    fn save(&mut self, month: Date, entries: Vec<Entry>) -> Result<(), String> {
        let path = files::month_path(&self.dir, month);
        files::write(&path, &format_entries(&entries)?)?;
        self.months.insert(month, entries);
        Ok(())
    }
}

fn read_month(path: &Path) -> Result<Vec<Entry>, String> {
    let month = path.file_stem().unwrap_or_default().to_string_lossy();
    read_rows(path, &HEADER, |record| {
        parse_entry(record).filter(|entry| month_name(entry.date) == month)
    })
}

fn read_skipped(path: &Path) -> Result<BTreeSet<Entry>, String> {
    let entries = read_rows(path, &HEADER, parse_entry)?.into_iter();
    let entries = entries.map(|entry| Entry {
        recurring: true,
        ..entry
    });
    Ok(entries.collect())
}

fn parse_entry(record: &csv::StringRecord) -> Option<Entry> {
    let [date, amount, category, note] = record.iter().collect::<Vec<_>>().try_into().ok()?;
    Some(Entry {
        date: date.parse().ok()?,
        cents: parse_amount(amount)?,
        category: category.to_string(),
        note: note.to_string(),
        recurring: false,
    })
}

fn format_entries<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Result<String, String> {
    let rows = entries.into_iter().map(|entry| {
        [
            entry.date.to_string(),
            plain_amount(entry.cents),
            entry.category.clone(),
            entry.note.clone(),
        ]
    });
    format_rows(HEADER, rows)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::files::tests::TempDir;
    use crate::money::recurring::tests::rule;
    use jiff::civil::date;

    pub fn entry(date: Date, cents: i64, category: &str, note: &str) -> Entry {
        Entry {
            date,
            cents,
            category: category.to_string(),
            note: note.to_string(),
            recurring: false,
        }
    }

    pub fn add(entry: Entry) -> Change {
        Change {
            old: None,
            new: Some(entry),
        }
    }

    fn ledger(dir: &TempDir) -> Ledger {
        Ledger::load(dir.0.clone(), date(2026, 12, 30)).unwrap()
    }

    #[test]
    fn spending_adds_up_day_by_day() {
        let dir = TempDir::new("money-by-day");
        let mut ledger = Ledger::load(dir.0.clone(), date(2026, 12, 30)).unwrap();
        for (day, cents) in [(3, -200), (1, -100), (3, -50), (4, 900)] {
            let entry = entry(date(2026, 2, day), cents, "food", "");
            ledger.apply(&add(entry)).unwrap();
        }
        let days = ledger.spent_by_day(date(2026, 2, 1));
        assert_eq!((days.len(), &days[..4]), (28, &[100, 100, 350, 350][..]));
        assert_eq!(days[27], ledger.totals(date(2026, 2, 1)).spent);
    }

    #[test]
    fn entries_are_saved_sorted_and_loaded_again() {
        let dir = TempDir::new("money");
        let mut money = ledger(&dir);
        for new in [
            entry(date(2026, 12, 30), -450, "food", "Coffee, \"big\""),
            entry(date(2026, 12, 1), 160_000, "income", ""),
            entry(date(2026, 12, 30), -450, "food", "コーヒー"),
        ] {
            money.apply(&add(new)).unwrap();
        }
        assert_eq!(
            dir.read("2026-12.csv"),
            "date,amount,category,note\n\
             2026-12-01,1600.00,income,\n\
             2026-12-30,-4.50,food,\"Coffee, \"\"big\"\"\"\n\
             2026-12-30,-4.50,food,コーヒー\n"
        );
        let loaded = ledger(&dir);
        assert_eq!(loaded.all(), money.all());
        assert_eq!(loaded.all()[0].note, "コーヒー");
        let totals = loaded.totals(date(2026, 12, 15));
        assert_eq!((totals.income, totals.spent), (160_000, 900));
        assert_eq!(totals.categories, [("food".to_string(), 900)]);
    }

    #[test]
    fn edits_move_between_months_and_can_be_reversed() {
        let dir = TempDir::new("edit");
        let mut money = ledger(&dir);
        let old = entry(date(2026, 12, 1), -1000, "food", "Lunch");
        let new = entry(date(2026, 11, 30), -1200, "food", "Dinner");
        money.apply(&add(old.clone())).unwrap();
        let change = Change {
            old: Some(old.clone()),
            new: Some(new.clone()),
        };
        money.apply(&change).unwrap();
        assert_eq!(ledger(&dir).all(), [&new]);
        money.apply(&change.reversed()).unwrap();
        assert_eq!(ledger(&dir).all(), [&old]);
        money.apply(&add(old.clone()).reversed()).unwrap();
        assert!(ledger(&dir).all().is_empty());
    }

    #[test]
    fn deleting_one_of_two_equal_entries_keeps_the_other() {
        let dir = TempDir::new("twins");
        let mut money = ledger(&dir);
        let coffee = entry(date(2026, 12, 1), -450, "food", "Coffee");
        money.apply(&add(coffee.clone())).unwrap();
        money.apply(&add(coffee.clone())).unwrap();
        money.apply(&add(coffee.clone()).reversed()).unwrap();
        assert_eq!(ledger(&dir).all(), [&coffee]);
    }

    #[test]
    fn changes_made_outside_the_app_are_kept() {
        let dir = TempDir::new("money-outside");
        let mut money = ledger(&dir);
        let mine = entry(date(2026, 12, 2), -100, "food", "mine");
        money.apply(&add(mine.clone())).unwrap();
        dir.write(
            "2026-12.csv",
            "date,amount,category,note\n2026-12-01,-2,food,theirs\n",
        );
        // The entry on screen is gone from the file, so it cannot be edited.
        assert!(money.apply(&add(mine.clone()).reversed()).is_err());
        assert_eq!(money.all()[0].note, "theirs");
        money.apply(&add(mine)).unwrap();
        assert_eq!(ledger(&dir).all().len(), 2);
    }

    #[test]
    fn bad_rows_are_reported_and_never_overwritten() {
        for row in [
            "<<<<<<< HEAD",
            "2026-12-32,1,food,x",
            "2026-11-01,1,food,x",
            "2026-12-01,abc,food,x",
            "2026-12-01,1,food,x,y",
        ] {
            let dir = TempDir::new("money-bad");
            let mut money = ledger(&dir);
            let text = format!("date,amount,category,note\n{row}\n");
            dir.write("2026-12.csv", &text);
            let error = Ledger::load(dir.0.clone(), date(2026, 12, 30)).unwrap_err();
            assert!(
                error.contains("line 2") || error.contains("line: 2"),
                "{error}"
            );
            let new = entry(date(2026, 12, 2), -100, "food", "");
            assert!(money.apply(&add(new)).is_err());
            assert_eq!(dir.read("2026-12.csv"), text);
        }
    }

    #[test]
    fn recurring_entries_come_on_their_day() {
        let dir = TempDir::new("recurring");
        let mut money = ledger(&dir);
        let rent = rule(date(2026, 10, 31), -80_000, "Flat");
        let tv = rule(date(2026, 12, 30), -999, "TV");
        money.set_rules(&[], vec![rent.clone(), tv]).unwrap();
        assert_eq!(
            dir.read("recurring.csv"),
            "day,start,end,amount,category,note\n\
             31,2026-10-31,,-800.00,rent,Flat\n30,2026-12-30,,-9.99,rent,TV\n"
        );
        let dates = |money: &Ledger| -> Vec<_> {
            let all = money.all();
            all.iter().map(|entry| entry.date.to_string()).collect()
        };
        assert_eq!(dates(&money), ["2026-12-30", "2026-11-30", "2026-10-31"]);
        money.set_today(date(2026, 12, 31));
        assert_eq!(dates(&money).len(), 4);
        assert_eq!(money.totals(date(2026, 12, 1)).spent, 80_999);
        assert_eq!(money.categories().len(), 1);
        // The files of the months stay as they are.
        assert!(!dir.0.join("2026-12.csv").exists());

        // Changing one month writes that entry, and taking it back removes it.
        let old = rent.entry(date(2026, 11, 1)).unwrap();
        let new = entry(date(2026, 11, 30), -85_000, "rent", "Flat");
        let change = Change {
            old: Some(old.clone()),
            new: Some(new.clone()),
        };
        money.apply(&change).unwrap();
        assert_eq!(ledger(&dir).month(date(2026, 11, 1)), [&new]);
        money.apply(&change.reversed()).unwrap();
        assert_eq!(ledger(&dir).month(date(2026, 11, 1)), [&old]);
        money.apply(&add(old.clone()).reversed()).unwrap();
        assert!(ledger(&dir).month(date(2026, 11, 1)).is_empty());
        money.apply(&add(old)).unwrap();
        assert_eq!(ledger(&dir).month(date(2026, 11, 1)).len(), 1);
    }

    #[test]
    fn rules_changed_outside_the_app_are_kept() {
        let dir = TempDir::new("recurring-outside");
        let mut money = ledger(&dir);
        let text = "day,start,end,amount,category,note\n1,2026-12-01,,-5,food,theirs\n";
        dir.write("recurring.csv", text);
        let mine = rule(date(2026, 12, 1), -100, "mine");
        assert!(money.set_rules(&[], vec![mine]).is_err());
        assert_eq!(dir.read("recurring.csv"), text);
        assert_eq!(money.all()[0].note, "theirs");
        for row in ["0,2026-12-01,,-5,food,x", "<<<<<<< HEAD", "1,x,,-5,food,x"] {
            dir.write("recurring.csv", &format!("{row}\n"));
            assert!(Ledger::load(dir.0.clone(), date(2026, 12, 30)).is_err());
        }
    }
}
