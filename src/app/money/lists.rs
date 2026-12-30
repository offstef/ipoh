//! The lists over the money screen: what comes every month, the budgets, and the
//! savings goals.

use jiff::civil::Date;
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::Undo;
use super::form::{Form, Target};
use crate::app::App;
use crate::app::prompt::{Prompt, PromptKind};
use crate::keys::{Action, Command};
use crate::money::plain_amount;
use crate::money::recurring::Rule;

/// A list over the money screen, with its selected row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoneyList {
    pub kind: ListKind,
    pub row: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Recurring,
    Budgets,
    Goals,
}

/// A category in a month.
pub struct Budget {
    pub category: String,
    pub spent: i64,
    pub limit: Option<i64>,
}

impl App {
    pub(in crate::app) fn open_money_list(&mut self, kind: ListKind) {
        self.keys = Default::default();
        self.money.list = Some(MoneyList { kind, row: 0 });
    }

    fn list_length(&self, kind: ListKind) -> usize {
        match kind {
            ListKind::Recurring => self.active_rules().len(),
            ListKind::Budgets => self.budgets().len(),
            ListKind::Goals => self.goals().len(),
        }
    }

    pub(in crate::app) fn select_in_list(&mut self, row: usize) {
        if let Some(list) = self.money.list {
            let last = self.list_length(list.kind).saturating_sub(1);
            let row = row.min(last);
            self.money.list = Some(MoneyList { row, ..list });
        }
    }

    pub(in crate::app) fn on_money_list_key(&mut self, list: MoneyList, key: KeyEvent) {
        if matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) {
            self.keys = Default::default();
            self.money.list = None;
        } else if let Some(command) = self.keys.press(key) {
            self.on_money_list_command(list, command);
        }
    }

    pub(in crate::app) fn on_money_list_command(&mut self, list: MoneyList, command: Command) {
        if command.action == Action::Help {
            return self.run_command(command);
        }
        let length = self.list_length(list.kind);
        if let Some(row) = command.move_in_list(list.row, length) {
            return self.select_in_list(row);
        }
        match list.kind {
            ListKind::Recurring => self.on_recurring_command(list.row, command),
            ListKind::Budgets => self.on_budget_command(list.row, command),
            ListKind::Goals => self.on_goal_command(list, command),
        }
        // There may be fewer rows now.
        self.select_in_list(list.row);
    }

    /// What was spent in the shown month and the budget, for every category
    /// that is not only income.
    pub fn budgets(&self) -> Vec<Budget> {
        let totals = self.ledger.totals(self.money.month);
        let all = self.ledger.all();
        let is_income = |category: &str| {
            let mut entries = all.iter().filter(|entry| entry.category == category);
            let first = entries.next();
            first.is_some_and(|first| first.cents > 0) && entries.all(|entry| entry.cents > 0)
        };
        let mut names = self.known_categories();
        for name in self.config.budgets.keys() {
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        let budgets = names.into_iter().map(|name| {
            let spent = totals.categories.iter().find(|(other, _)| other == name);
            Budget {
                spent: spent.map_or(0, |(_, cents)| *cents),
                limit: self.config.budgets.get(name).copied(),
                category: name.to_string(),
            }
        });
        let budgets = budgets.filter(|it| it.limit.is_some() || !is_income(&it.category));
        budgets.collect()
    }

    fn on_budget_command(&mut self, row: usize, command: Command) {
        let Some(budget) = self.budgets().into_iter().nth(row) else {
            return;
        };
        match command.action {
            Action::Edit | Action::Open | Action::Add => {
                let limit = budget.limit.map_or(String::new(), plain_amount);
                let limit = limit.trim_end_matches(".00");
                self.prompt = Some(Prompt::new(PromptKind::Budget(budget.category), limit));
            }
            Action::Delete if command.times() > 1 => {
                self.message = Some("dd removes one budget at a time".to_string());
            }
            Action::Delete if budget.limit.is_some() => self.set_budget(&budget.category, ""),
            Action::Undo => self.undo_setting(),
            _ => {}
        }
    }

    fn on_recurring_command(&mut self, row: usize, command: Command) {
        let rule = self
            .active_rules()
            .get(row)
            .map(|(_, rule)| (*rule).clone());
        match (command.action, rule) {
            (Action::Add, _) | (Action::Edit | Action::Open, None) => {
                self.form = Some(Form::empty(Target::Rule(None), self.today));
            }
            (Action::Edit | Action::Open, Some(rule)) => {
                self.form = Some(Form::edit_rule(&rule, self.today));
            }
            (Action::Delete, _) if command.times() > 1 => {
                self.message = Some("dd stops one at a time".to_string());
            }
            (Action::Delete, Some(rule)) => self.stop_rule(&rule),
            (Action::Undo, _) => self.undo_money(),
            _ => {}
        }
    }

    pub(in crate::app) fn change_rules(
        &mut self,
        before: Vec<Rule>,
        after: Vec<Rule>,
        message: &str,
    ) -> Result<(), String> {
        let result = self.ledger.set_rules(&before, after.clone());
        self.clamp_money_row();
        result?;
        self.money.undo = Some(Undo::Rules(before, after));
        self.message = Some(message.to_string());
        Ok(())
    }

    /// The rules with entries to come, by the date of the next one.
    pub fn active_rules(&self) -> Vec<(Date, &Rule)> {
        let tomorrow = self.today.tomorrow().unwrap_or(self.today);
        let rules = self.ledger.rules().iter();
        let mut rules: Vec<_> = rules
            .filter_map(|rule| Some((rule.next(tomorrow)?, rule)))
            .collect();
        rules.sort_by_key(|(next, _)| *next);
        rules
    }

    /// Ends a rule today, or removes it if it has no entries yet.
    fn stop_rule(&mut self, rule: &Rule) {
        let before = self.ledger.rules().to_vec();
        let mut after = before.clone();
        if rule.entries(self.today).next().is_some() {
            for other in after.iter_mut().filter(|other| *other == rule) {
                other.end = Some(self.today);
            }
        } else {
            after.retain(|other| other != rule);
        }
        let message = "stopped, but earlier entries are kept, u to undo";
        if let Err(error) = self.change_rules(before, after, message) {
            self.message = Some(error);
        }
    }
}
