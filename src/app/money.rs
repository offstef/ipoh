//! What the keys do on the money screen.

pub mod form;
pub mod lists;
pub mod savings;

use jiff::ToSpan;
use jiff::civil::Date;

use super::prompt::{Prompt, PromptKind};
use super::{App, match_index};
use crate::keys::{Action, Command};
use crate::money::recurring::Rule;
use crate::money::savings::Savings;
use crate::money::{Change, Entry, Ledger};
use form::Form;
use lists::{ListKind, MoneyList};

/// The state of the money screen.
pub struct MoneyView {
    /// First day of the shown month.
    pub month: Date,
    /// Selected entry, counted from the newest.
    pub row: usize,
    /// Empty when there is no search.
    pub search: String,
    /// The change that `u` takes back.
    undo: Option<Undo>,
    /// The open list over the screen, which takes every key.
    pub list: Option<MoneyList>,
}

/// A change that was made, and can be reversed.
#[derive(Clone)]
enum Undo {
    Entry(Change),
    /// All rules, before and after.
    Rules(Vec<Rule>, Vec<Rule>),
    /// All goals and what is put aside, before and after.
    Savings(Savings, Savings),
}

impl MoneyView {
    pub fn new(today: Date) -> Self {
        Self {
            month: today.first_of_month(),
            row: 0,
            search: String::new(),
            undo: None,
            list: None,
        }
    }

    /// Shows an entry and selects it.
    pub(super) fn select(&mut self, ledger: &Ledger, entry: &Entry) {
        self.month = entry.date.first_of_month();
        let entries = ledger.month(self.month);
        let row = entries.iter().position(|other| *other == entry);
        self.row = row.unwrap_or(0);
    }
}

impl App {
    /// The categories in the config, then any others in use.
    pub fn known_categories(&self) -> Vec<&str> {
        let config = self.config.categories.iter().map(String::as_str);
        let mut known: Vec<_> = config.collect();
        for category in self.ledger.categories() {
            if !known.contains(&category) {
                known.push(category);
            }
        }
        known
    }

    fn undo_money(&mut self) {
        match self.money.undo.clone() {
            Some(Undo::Entry(change)) => self.change_money(change.reversed(), "undone, u to redo"),
            Some(Undo::Rules(before, after)) => {
                let result = self.change_rules(after, before, "undone, u to redo");
                if let Err(error) = result {
                    self.message = Some(error);
                }
            }
            Some(Undo::Savings(before, after)) => self.undo_savings(before, after),
            None => {}
        }
    }

    pub(super) fn on_money_command(&mut self, command: Command) {
        let times = command.times() as usize;
        let months = i64::from(command.times());
        let count = self.ledger.month(self.money.month).len();
        let last = count.saturating_sub(1);
        let row = self.money.row.min(last);
        let go_to = |default| command.count.map_or(default, |line| line as usize - 1);
        self.money.row = match command.action {
            Action::Down => row + times,
            Action::Up => row.saturating_sub(times),
            Action::First => go_to(0),
            Action::Last => go_to(last),
            _ => row,
        }
        .min(last);

        match command.action {
            Action::PreviousBlock | Action::Previous => self.move_month((-months).months()),
            Action::NextBlock => self.move_month(months.months()),
            Action::Add => self.open_empty_form(),
            Action::Edit | Action::Open => {
                self.form = self.selected_entry().map(Form::edit);
            }
            Action::Delete if times > 1 => {
                self.message = Some("dd deletes one entry at a time".to_string());
            }
            Action::Delete => {
                if let Some(entry) = self.selected_entry().cloned() {
                    let message = if entry.recurring {
                        "deleted for this month only, u to undo"
                    } else {
                        "deleted, u to undo"
                    };
                    let change = Change {
                        old: Some(entry),
                        new: None,
                    };
                    self.change_money(change, message);
                }
            }
            Action::Undo => self.undo_money(),
            Action::Rename => self.open_money_list(ListKind::Recurring),
            Action::PreviousWord => self.open_money_list(ListKind::Budgets),
            Action::Sync => self.open_money_list(ListKind::Goals),
            Action::Search => self.prompt = Some(Prompt::new(PromptKind::Search, "")),
            // As in Vim while there is a search, and the next month otherwise.
            Action::SearchNext if self.money.search.is_empty() => {
                self.move_month(months.months());
            }
            Action::Today => self.show_month(self.today),
            Action::SearchNext => self.find_money(times, true),
            Action::SearchPrevious => self.find_money(times, false),
            _ => {}
        }
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        let entries = self.ledger.month(self.money.month);
        entries.get(self.money.row).copied()
    }

    pub(super) fn move_month(&mut self, by: jiff::Span) {
        if let Ok(month) = self.money.month.checked_add(by) {
            self.show_month(month);
        }
    }

    /// Shows the month of a day, which also ends a search.
    fn show_month(&mut self, day: Date) {
        let month = day.min(self.today).first_of_month();
        self.money.search.clear();
        if month != self.money.month {
            self.money.month = month;
            self.money.row = 0;
        }
    }

    fn change_money(&mut self, change: Change, message: &str) {
        self.message = match self.ledger.apply(&change) {
            Ok(()) => {
                if let Some(entry) = &change.new {
                    self.money.select(&self.ledger, entry);
                }
                self.money.undo = Some(Undo::Entry(change));
                Some(message.to_string())
            }
            Err(error) => Some(error),
        };
        self.clamp_money_row();
    }

    /// Keeps the selected row inside the month after entries have gone.
    pub(super) fn clamp_money_row(&mut self) {
        let count = self.ledger.month(self.money.month).len();
        self.money.row = self.money.row.min(count.saturating_sub(1));
    }

    pub(super) fn search_money(&mut self, text: &str) {
        self.money.search = text.to_lowercase();
        self.find_money(1, true);
    }

    /// Selects the next older or newer entry that has the search text, in any
    /// month.
    fn find_money(&mut self, times: usize, older: bool) {
        let text = &self.money.search;
        if text.is_empty() {
            return;
        }
        let all = self.ledger.all();
        let matches: Vec<_> = (0..all.len())
            .filter(|&index| {
                let entry = all[index];
                entry.note.to_lowercase().contains(text)
                    || entry.category.to_lowercase().contains(text)
            })
            .collect();
        if matches.is_empty() {
            self.message = Some(format!("not found: {text}"));
            return;
        }
        // Entries are newest first, so the shown month starts after all newer ones.
        let start = all.partition_point(|entry| entry.date > self.money.month.last_of_month());
        let has_selection = self.selected_entry().is_some();
        let current = start + self.money.row;
        let older_than = |index: &usize| *index > current || (*index == current && !has_selection);
        let first_older = matches.iter().position(older_than);
        let first_older = first_older.unwrap_or(matches.len());
        let first_newer = matches.partition_point(|&index| index < current);
        let around = (first_newer, first_older);
        let index = match_index(matches.len(), around, times, older);
        let entry = all[matches[index]].clone();
        // Equal entries cannot be told apart by value, so set the row by position.
        let month = entry.date.last_of_month();
        let start = all.partition_point(|entry| entry.date > month);
        self.money.month = month.first_of_month();
        self.money.row = matches[index] - start;
    }
}

#[cfg(test)]
mod tests {
    use super::form::Field;
    use super::*;
    use crate::app::Tab;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;
    use crate::input::Input;
    use crate::money::tests::{add, entry};
    use jiff::civil::date;
    use ratatui::crossterm::event::KeyCode;

    fn money_app(dir: &TempDir) -> App {
        let mut app = app(dir);
        app.tab = Tab::Money;
        for new in [
            entry(date(2026, 11, 3), -700, "food", "Coffee beans"),
            entry(date(2026, 12, 1), 160_000, "income", "Salary"),
            entry(date(2026, 12, 29), -3820, "food", "Supermarket"),
            entry(date(2026, 12, 30), -450, "food", "Coffee"),
        ] {
            app.ledger.apply(&add(new)).unwrap();
        }
        app
    }

    fn note(app: &App) -> &str {
        &app.selected_entry().unwrap().note
    }

    #[test]
    fn adding_spending_and_income() {
        let dir = TempDir::new("form");
        let mut app = app(&dir);
        app.tab = Tab::Money;
        type_keys(&mut app, "a4.50\tfood\tq gt\n");
        assert!(app.form.is_none());
        let spent = entry(date(2026, 12, 30), -450, "food", "q gt");
        assert_eq!(app.selected_entry(), Some(&spent));
        type_keys(&mut app, "a+1600\tincome\n");
        assert_eq!(app.selected_entry().unwrap().cents, 160_000);
        type_keys(&mut app, "a5\tfood\x1b");
        assert!(app.form.is_none());
        assert_eq!(app.ledger.all().len(), 2);
    }

    #[test]
    fn mistakes_keep_the_form_open_on_the_wrong_field() {
        let dir = TempDir::new("mistakes");
        let mut app = app(&dir);
        app.tab = Tab::Money;
        type_keys(&mut app, "afour\n");
        for (field, keys) in [
            (Field::Amount, "\u{1}4\n"),
            (Field::Category, "food\n"),
            (Field::Date, ""),
        ] {
            let form = app.form.as_mut().unwrap();
            assert_eq!(form.focus, field);
            assert!(form.error.is_some());
            if field == Field::Amount {
                form.inputs[0] = Input::default();
                form.inputs[3] = Input::new("2027-01-01");
            }
            type_keys(&mut app, keys.trim_start_matches('\u{1}'));
        }
        assert!(app.ledger.all().is_empty());
    }

    #[test]
    fn categories_complete_from_what_was_typed() {
        let dir = TempDir::new("complete");
        let mut app = money_app(&dir);
        app.config.categories = ["food", "transport", "travel"].map(String::from).to_vec();
        type_keys(&mut app, "a1\ttr");
        let category = |app: &App| {
            let form = app.form.as_ref().unwrap();
            form.input(Field::Category).text().to_string()
        };
        for expected in ["transport", "travel", "transport"] {
            app.on_key(KeyCode::Down.into());
            assert_eq!(category(&app), expected);
        }
        app.on_key(KeyCode::Up.into());
        assert_eq!(category(&app), "travel");
        assert_eq!(
            app.known_categories(),
            ["food", "transport", "travel", "income"]
        );
    }

    #[test]
    fn editing_keeps_income_as_income() {
        let dir = TempDir::new("edit-form");
        let mut app = money_app(&dir);
        type_keys(&mut app, "Ge\n");
        assert_eq!(app.selected_entry().unwrap().cents, 160_000);
        type_keys(&mut app, "gge\t\t!\n");
        assert_eq!(note(&app), "Coffee!");
        assert_eq!(app.ledger.all().len(), 4);
        type_keys(&mut app, "u");
        assert_eq!(note(&app), "Coffee");
    }

    #[test]
    fn deleting_can_be_undone_and_redone() {
        let dir = TempDir::new("delete");
        let mut app = money_app(&dir);
        type_keys(&mut app, "jdd");
        assert_eq!(app.ledger.all().len(), 3);
        assert_eq!(note(&app), "Salary");
        type_keys(&mut app, "u");
        assert_eq!(note(&app), "Supermarket");
        type_keys(&mut app, "u");
        assert_eq!(app.ledger.all().len(), 3);
        type_keys(&mut app, "2dd");
        assert_eq!(app.ledger.all().len(), 3);
    }

    #[test]
    fn rows_and_months_move_like_vim() {
        let dir = TempDir::new("rows");
        let mut app = money_app(&dir);
        for (keys, expected) in [
            ("j", "Supermarket"),
            ("9j", "Salary"),
            ("2k", "Coffee"),
            ("G", "Salary"),
            ("2gg", "Supermarket"),
            ("{", "Coffee beans"),
            ("5}", "Coffee"),
        ] {
            press(&mut app, keys);
            assert_eq!(note(&app), expected, "{keys}");
        }
        press(&mut app, "3{");
        assert!(app.selected_entry().is_none());
        press(&mut app, "jGdde");
        assert!(app.form.is_none());
    }

    #[test]
    fn search_goes_through_every_month_and_wraps() {
        let dir = TempDir::new("search");
        let mut app = money_app(&dir);
        type_keys(&mut app, "/COFFEE\n");
        assert_eq!(note(&app), "Coffee beans");
        type_keys(&mut app, "n");
        assert_eq!(note(&app), "Coffee");
        type_keys(&mut app, "N");
        assert_eq!(note(&app), "Coffee beans");
        type_keys(&mut app, "N");
        assert_eq!(note(&app), "Coffee");
        type_keys(&mut app, "2n");
        assert_eq!(note(&app), "Coffee");
        type_keys(&mut app, "/tea\n");
        assert!(app.message.as_deref().unwrap().contains("tea"));
        assert_eq!(note(&app), "Coffee");
        // From an empty month, the next older match is not skipped.
        app.money.month = date(2027, 1, 1);
        type_keys(&mut app, "/coffee\n");
        assert_eq!(note(&app), "Coffee");
    }

    #[test]
    fn recurring_entries_are_added_changed_and_stopped() {
        let dir = TempDir::new("rules");
        let mut app = app(&dir);
        app.tab = Tab::Money;
        // Every month on the 5th, from October.
        type_keys(&mut app, "ra800\trent\tFlat\t");
        let date_input = |app: &mut App, date: &str| {
            app.form.as_mut().unwrap().inputs[3] = Input::new(date);
        };
        date_input(&mut app, "2026-10-05");
        type_keys(&mut app, "\n");
        assert_eq!(app.ledger.all().len(), 3);
        assert_eq!(app.active_rules()[0].0, date(2027, 1, 5));
        type_keys(&mut app, "a800\trent\tFlat\t");
        date_input(&mut app, "2026-12-05");
        type_keys(&mut app, "\n");
        assert!(app.form.as_ref().unwrap().error.is_some());
        type_keys(&mut app, "\x1b");

        // One month alone: left out in December, dearer in November.
        type_keys(&mut app, "\x1bdd");
        assert!(app.selected_entry().is_none());
        type_keys(&mut app, "pe\n");
        assert!(app.selected_entry().unwrap().recurring);
        type_keys(&mut app, "e\t\t!\n");
        assert_eq!((note(&app), app.ledger.all().len()), ("Flat!", 2));
        assert!(!app.selected_entry().unwrap().recurring);

        // A change is for the entries to come.
        type_keys(&mut app, "re\t\t B\n");
        assert_eq!(app.ledger.rules().len(), 2);
        assert_eq!(app.active_rules().len(), 1);
        assert_eq!(app.ledger.all().len(), 2);
        type_keys(&mut app, "u");
        assert_eq!(app.ledger.rules().len(), 1);
        // Unless it says otherwise, and then what was left out stays so.
        type_keys(&mut app, "e\t\t B");
        date_input(&mut app, "2026-10-05");
        type_keys(&mut app, "\n");
        let notes: Vec<_> = app.ledger.all().iter().map(|it| it.note.clone()).collect();
        assert_eq!(notes, ["Flat!", "Flat B"]);

        type_keys(&mut app, "dd");
        assert!(app.active_rules().is_empty());
        assert_eq!(app.ledger.all().len(), 2);
        app.set_today(date(2027, 3, 1));
        assert_eq!(app.ledger.all().len(), 2);
        type_keys(&mut app, "u\x1b");
        assert_eq!(app.ledger.all().len(), 4);
        assert!(app.money.list.is_none());
    }

    #[test]
    fn budgets_are_set_and_removed_in_a_list() {
        let dir = TempDir::new("budgets");
        dir.write("config.toml", &format!("data_dir = {:?}\n", dir.0));
        let mut app = money_app(&dir);
        // The salary is not something to limit.
        assert_eq!(app.budgets().len(), 5);
        type_keys(&mut app, "b\n50\nje20.5\n");
        assert_eq!(app.config.budgets["food"], 5000);
        assert_eq!(app.config.budgets["transport"], 2050);
        assert_eq!(
            (app.budgets()[0].spent, app.budgets()[0].limit),
            (4270, Some(5000))
        );
        type_keys(&mut app, "ex\n");
        assert_eq!(app.config.budgets["transport"], 2050);
        type_keys(&mut app, "dd");
        assert_eq!(app.config.budgets.len(), 1);
        type_keys(&mut app, "u");
        assert_eq!(app.config.budgets.len(), 2);
        type_keys(&mut app, "\x1b");
        assert!(app.money.list.is_none());
        // The settings screen leads here too.
        press(&mut app, "7gtJJ2je");
        assert_eq!(app.tab, Tab::Money);
        assert_eq!(app.money.list.unwrap().kind, ListKind::Budgets);
    }

    #[test]
    fn a_rule_that_has_not_begun_can_move() {
        let dir = TempDir::new("rules-later");
        let mut app = app(&dir);
        app.tab = Tab::Money;
        type_keys(&mut app, "ra5\tfun\t\t");
        app.form.as_mut().unwrap().inputs[3] = Input::new("2027-01-31");
        type_keys(&mut app, "\ne");
        app.form.as_mut().unwrap().inputs[3] = Input::new("2027-03-31");
        type_keys(&mut app, "\n");
        assert_eq!(app.ledger.rules().len(), 1);
        assert_eq!(app.active_rules()[0].0, date(2027, 3, 31));
        // The 31st stays, though the next entry is on the 30th.
        app.set_today(date(2027, 4, 1));
        type_keys(&mut app, "e\t\tx\n");
        let rules = app.ledger.rules();
        assert_eq!((rules.len(), rules[1].day), (2, 31));
        assert_eq!(rules[1].start, date(2027, 4, 30));
        type_keys(&mut app, "2dd");
        assert_eq!(app.active_rules().len(), 1);
    }
}
