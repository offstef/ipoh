//! The form for an entry, or for one that comes every month.

use jiff::civil::Date;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::Undo;
use crate::app::App;
use crate::input::Input;
use crate::money::recurring::Rule;
use crate::money::{Change, Entry, parse_amount, plain_amount};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Amount,
    Category,
    Note,
    Date,
}

impl Field {
    pub const ALL: [Field; 4] = [Field::Amount, Field::Category, Field::Note, Field::Date];

    pub fn labels(self) -> (&'static str, &'static str) {
        match self {
            Field::Amount => ("金額", "amount"),
            Field::Category => ("分類", "category"),
            Field::Note => ("メモ", "note"),
            Field::Date => ("日付", "date"),
        }
    }
}

/// What a form adds or edits: none for a new one.
#[derive(Clone)]
pub enum Target {
    Entry(Option<Entry>),
    Rule(Option<Rule>),
}

/// The form to add or edit an entry, or one that comes every month.
pub struct Form {
    pub target: Target,
    pub inputs: [Input; 4],
    pub focus: Field,
    pub error: Option<String>,
    /// What was typed before cycling through the matching categories.
    typed_category: Option<String>,
}

impl Form {
    pub(super) fn empty(target: Target, today: Date) -> Self {
        Self {
            target,
            inputs: [
                Input::default(),
                Input::default(),
                Input::default(),
                Input::new(today.to_string()),
            ],
            focus: Field::Amount,
            error: None,
            typed_category: None,
        }
    }

    pub(super) fn edit(entry: &Entry) -> Self {
        Self::filled(Target::Entry(Some(entry.clone())), entry)
    }

    /// Changes start with the next entry, so the earlier ones stay.
    pub(super) fn edit_rule(rule: &Rule, today: Date) -> Self {
        let next = Entry {
            date: next_change(rule, today),
            cents: rule.cents,
            category: rule.category.clone(),
            note: rule.note.clone(),
            recurring: true,
        };
        Self::filled(Target::Rule(Some(rule.clone())), &next)
    }

    fn filled(target: Target, entry: &Entry) -> Self {
        // Without a sign an amount is spending, so only income shows one.
        let sign = if entry.cents < 0 { "" } else { "+" };
        let amount = plain_amount(entry.cents);
        Self {
            inputs: [
                Input::new(format!("{sign}{}", amount.trim_start_matches('-'))),
                Input::new(&entry.category),
                Input::new(&entry.note),
                Input::new(entry.date.to_string()),
            ],
            ..Self::empty(target, entry.date)
        }
    }

    pub fn input(&self, field: Field) -> &Input {
        &self.inputs[field as usize]
    }

    /// The known categories that start with what was typed.
    pub fn matching_categories<'a>(&self, known: &[&'a str]) -> Vec<&'a str> {
        let typed = self.typed_category.as_deref();
        let typed = typed.unwrap_or(self.input(Field::Category).text());
        let matches = known.iter().filter(|name| name.starts_with(typed));
        matches.copied().collect()
    }

    fn cycle_category(&mut self, known: &[&str], forward: bool) {
        let matches = self.matching_categories(known);
        if matches.is_empty() {
            return;
        }
        let current = self.input(Field::Category).text().to_string();
        let position = matches.iter().position(|name| *name == current);
        let last = matches.len() - 1;
        let index = match position {
            Some(index) if forward => (index + 1) % matches.len(),
            Some(index) => index.checked_sub(1).unwrap_or(last),
            None if forward => 0,
            None => last,
        };
        self.typed_category.get_or_insert(current);
        self.inputs[Field::Category as usize] = Input::new(matches[index]);
    }

    fn move_focus(&mut self, by: usize) {
        self.focus = Field::ALL[(self.focus as usize + by) % Field::ALL.len()];
    }

    /// Checks the fields, and moves to the first one that is wrong.
    fn entry(&mut self, today: Date) -> Result<Entry, String> {
        self.check(today).map_err(|(field, error)| {
            self.focus = field;
            error.to_string()
        })
    }

    fn check(&self, today: Date) -> Result<Entry, (Field, &'static str)> {
        let text = |field| self.input(field).text().trim();
        let amount = text(Field::Amount);
        let cents = match parse_amount(amount) {
            Some(0) => return Err((Field::Amount, "the amount is zero")),
            Some(cents) if amount.starts_with(['+', '-']) => cents,
            Some(cents) => -cents,
            None => return Err((Field::Amount, "type an amount such as 4.50 or +1600")),
        };
        let category = text(Field::Category);
        if category.is_empty() {
            return Err((Field::Category, "type a category"));
        }
        let date = match text(Field::Date).parse::<Date>() {
            Ok(date) if date > today && matches!(self.target, Target::Entry(_)) => {
                return Err((Field::Date, "this date is in the future"));
            }
            Ok(date) => date,
            Err(_) => return Err((Field::Date, "type a date such as 2026-12-30")),
        };
        Ok(Entry {
            date,
            cents,
            category: category.to_string(),
            note: text(Field::Note).to_string(),
            recurring: false,
        })
    }
}

/// The first entry that a change to a rule is for.
fn next_change(rule: &Rule, today: Date) -> Date {
    let has_entries = rule.entries(today).next().is_some();
    let next = today.tomorrow().ok().and_then(|day| rule.next(day));
    next.filter(|_| has_entries).unwrap_or(rule.start)
}

impl App {
    pub(in crate::app) fn open_empty_form(&mut self) {
        self.form = Some(Form::empty(Target::Entry(None), self.today));
    }

    pub(in crate::app) fn on_form_key(&mut self, mut form: Form, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        form.error = None;
        let cycle = match key.code {
            KeyCode::Down => Some(true),
            KeyCode::Up => Some(false),
            KeyCode::Char('n') if control => Some(true),
            KeyCode::Char('p') if control => Some(false),
            _ => None,
        };
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Enter => match self.save_form(&mut form) {
                Ok(()) => return,
                Err(error) => form.error = Some(error),
            },
            KeyCode::Tab => form.move_focus(1),
            KeyCode::BackTab => form.move_focus(Field::ALL.len() - 1),
            _ => match cycle {
                Some(forward) if form.focus == Field::Category => {
                    form.cycle_category(&self.known_categories(), forward);
                }
                Some(_) => {}
                None => {
                    if form.inputs[form.focus as usize].press(key) && form.focus == Field::Category
                    {
                        form.typed_category = None;
                    }
                }
            },
        }
        self.form = Some(form);
    }

    fn save_form(&mut self, form: &mut Form) -> Result<(), String> {
        let entry = form.entry(self.today)?;
        let old = match &form.target {
            Target::Entry(old) => old.clone(),
            Target::Rule(old) => return self.save_rule(old.clone(), entry),
        };
        if let Some(old) = &old
            && old.recurring
            && *old
                == (Entry {
                    recurring: true,
                    ..entry.clone()
                })
        {
            return Ok(());
        }
        let change = Change {
            old,
            new: Some(entry.clone()),
        };
        self.ledger.apply(&change)?;
        self.money.undo = Some(Undo::Entry(change));
        self.money.select(&self.ledger, &entry);
        self.message = Some("saved".to_string());
        Ok(())
    }

    /// Saves a rule that starts on the date of an entry. An old one ends before
    /// that, so its earlier entries stay as they are.
    fn save_rule(&mut self, old: Option<Rule>, entry: Entry) -> Result<(), String> {
        let start = entry.date;
        let same_date = |rule: &&Rule| next_change(rule, self.today) == start;
        let new = Rule {
            // The 31st stays the 31st, also when the next entry is on the 28th.
            day: old
                .as_ref()
                .filter(same_date)
                .map_or(start.day(), |rule| rule.day),
            start,
            end: old
                .as_ref()
                .and_then(|rule| rule.end)
                .filter(|&end| end >= start),
            cents: entry.cents,
            category: entry.category,
            note: entry.note,
        };
        let before = self.ledger.rules().to_vec();
        let mut after = before.clone();
        let mut skipped = Vec::new();
        if let Some(old) = old {
            let index = before.iter().position(|rule| *rule == old);
            let index = index.ok_or("this was changed outside the app, so nothing was saved")?;
            let has_begun = old.entries(self.today).next().is_some();
            let same = Rule {
                start,
                ..old.clone()
            };
            if has_begun && start > old.start && new == same {
                return Ok(());
            }
            after.remove(index);
            let last = start.yesterday().unwrap_or(start);
            let ended = Rule {
                end: Some(old.end.map_or(last, |end| end.min(last))),
                ..old.clone()
            };
            if has_begun && ended.entries(last).next().is_some() {
                after.insert(index, ended);
            }
            // What was left out or changed for one month stays so.
            let left_out = old
                .entries(self.today)
                .filter(|entry| self.ledger.is_skipped(entry));
            skipped.extend(left_out.filter_map(|entry| new.entry(entry.date)));
        }
        if after.iter().any(|rule| rule.overlaps(&new)) {
            return Err("the same one is there already".to_string());
        }
        after.push(new);
        for entry in skipped {
            self.ledger.skip(&entry, true)?;
        }
        self.change_rules(before, after, "saved, u to undo")
    }
}
