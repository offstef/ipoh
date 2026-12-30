//! The savings goals over the money screen: adding, changing and removing them,
//! and putting money aside.

use jiff::Timestamp;

use super::Undo;
use super::lists::{ListKind, MoneyList};
use crate::app::App;
use crate::app::prompt::{Prompt, PromptKind};
use crate::keys::{Action, Command};
use crate::money::savings::{Deposit, Progress, Savings, check_name};
use crate::money::{display_amount, parse_amount, plain_amount};

impl App {
    pub fn goals(&self) -> Vec<Progress> {
        self.ledger.savings().progress()
    }

    /// Opens the list of goals on one of them.
    pub(in crate::app) fn show_goal(&mut self, name: &str) {
        self.open_money_list(ListKind::Goals);
        let row = self.goals().iter().position(|goal| goal.name == name);
        self.select_in_list(row.unwrap_or(0));
    }

    pub(super) fn on_goal_command(&mut self, list: MoneyList, command: Command) {
        let goal = self.goals().into_iter().nth(list.row);
        let Some(goal) = goal.filter(|_| command.action != Action::Add) else {
            match command.action {
                Action::Add | Action::Edit | Action::Open => {
                    self.prompt = Some(Prompt::new(PromptKind::GoalName(None), ""));
                }
                Action::Undo => self.undo_money(),
                _ => {}
            }
            return;
        };
        match command.action {
            Action::Open | Action::Toggle | Action::ZoomIn => {
                self.prompt = Some(Prompt::new(PromptKind::PutAside(goal.name), ""));
            }
            Action::ZoomOut => {
                self.prompt = Some(Prompt::new(PromptKind::TakeBack(goal.name), ""));
            }
            Action::Edit => {
                let kind = PromptKind::GoalName(Some(goal.name.clone()));
                self.prompt = Some(Prompt::new(kind, &goal.name));
            }
            Action::Delete if command.times() > 1 => {
                self.message = Some("dd removes one goal at a time".to_string());
            }
            Action::Delete => self.change_savings("removed, u to undo", |savings| {
                savings.remove_goal(&goal.name, Timestamp::now());
                Ok(())
            }),
            Action::Undo => self.undo_money(),
            _ => {}
        }
    }

    /// Asks for the target once the name is typed.
    pub(in crate::app) fn ask_target(&mut self, old: Option<String>, name: &str) {
        let goals = self.goals();
        let find = |name: &str| goals.iter().find(|goal| goal.name == name);
        if let Err(error) = check_name(name) {
            self.message = Some(error);
        } else if old.as_deref() != Some(name) && find(name).is_some() {
            self.message = Some(format!("there already is a goal {name}"));
        } else {
            let target = old.as_deref().and_then(find).and_then(|goal| goal.target);
            let target = target.map_or(String::new(), plain_amount);
            let kind = PromptKind::GoalTarget(old, name.to_string());
            self.prompt = Some(Prompt::new(kind, target.trim_end_matches(".00")));
        }
    }

    pub(in crate::app) fn set_goal_target(
        &mut self,
        old: Option<String>,
        name: String,
        text: &str,
    ) {
        let Some(target) = amount(text) else {
            self.message = Some("type an amount such as 2000".to_string());
            let kind = PromptKind::GoalTarget(old, name);
            self.prompt = Some(Prompt::new(kind, text));
            return;
        };
        let is_new = old.is_none();
        let now = Timestamp::now();
        let message = if is_new {
            "saved · enter puts money aside"
        } else {
            "saved, u to undo"
        };
        self.change_savings(message, |savings| match &old {
            Some(old) => savings.change_goal(old, &name, target, now),
            None => savings.add_goal(&name, target, now),
        });
        if is_new {
            self.select_in_list(usize::MAX);
        }
    }

    /// Puts an amount aside for a goal, or takes it back.
    pub(in crate::app) fn put_aside(&mut self, goal: &str, text: &str, take_back: bool) {
        let Some(cents) = amount(text) else {
            self.message = Some("type an amount such as 50".to_string());
            return;
        };
        let was_reached = self.is_reached(goal);
        let deposit = Deposit {
            date: self.today,
            goal: goal.to_string(),
            cents: if take_back { -cents } else { cents },
        };
        self.change_savings("saved, u to undo", |savings| savings.deposit(deposit));
        if self.is_reached(goal) && !was_reached {
            self.message = Some(format!("達成 goal reached: {goal}"));
        }
    }

    fn is_reached(&self, name: &str) -> bool {
        let goals = self.goals();
        goals
            .iter()
            .any(|goal| goal.name == name && goal.is_reached())
    }

    fn change_savings(
        &mut self,
        message: &str,
        change: impl FnOnce(&mut Savings) -> Result<(), String>,
    ) {
        self.message = Some(match self.ledger.change_savings(change) {
            Ok((before, after)) => {
                self.money.undo = Some(Undo::Savings(before, after));
                message.to_string()
            }
            Err(error) => error,
        });
    }

    pub(super) fn undo_savings(&mut self, before: Savings, after: Savings) {
        self.message = Some(match self.ledger.set_savings(&after, before.clone()) {
            Ok(()) => {
                self.money.undo = Some(Undo::Savings(after, before));
                "undone, u to redo".to_string()
            }
            Err(error) => error,
        });
    }
}

fn amount(text: &str) -> Option<i64> {
    parse_amount(text.trim()).filter(|&cents| cents > 0)
}

/// How much is missing, or that nothing is.
pub fn missing_text(goal: &Progress) -> String {
    match goal.target {
        Some(target) if goal.saved < target => {
            format!("{} to go", display_amount(target - goal.saved))
        }
        Some(_) => "達成 reached".to_string(),
        None => "no target".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Tab;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;

    #[test]
    fn money_is_put_aside_for_goals() {
        let dir = TempDir::new("goals");
        let mut app = app(&dir);
        type_keys(&mut app, "2gts\nJapan trip\nx\n");
        assert!(app.prompt.is_some());
        app.on_key(ratatui::crossterm::event::KeyCode::Backspace.into());
        type_keys(&mut app, "2000\nabike\n300\n");
        assert_eq!(app.money.list.unwrap().row, 1);
        type_keys(&mut app, "\n120.5\n+30\n-0.5\n");
        let saved = |app: &crate::app::App| app.goals()[1].saved;
        assert_eq!(saved(&app), 15_000);
        type_keys(&mut app, "-151\n");
        assert!(app.message.as_deref().unwrap().contains("only 150.00"));
        type_keys(&mut app, "u");
        assert_eq!(saved(&app), 15_050);
        type_keys(&mut app, "u");
        // It is not spending.
        assert_eq!(app.ledger.all().len(), 0);
        type_keys(&mut app, "\n150\n");
        assert!(app.message.as_deref().unwrap().contains("reached"));

        type_keys(&mut app, "e red\n\n");
        assert_eq!(app.goals()[1].name, "bike red");
        assert_eq!(saved(&app), 30_000);
        type_keys(&mut app, "dd");
        assert_eq!(app.goals().len(), 1);
        type_keys(&mut app, "u");
        assert_eq!(saved(&app), 30_000);
        type_keys(&mut app, "aJapan trip\n");
        assert!(app.message.as_deref().unwrap().contains("already"));
        type_keys(&mut app, "\x1b1gt");

        press(&mut app, "^p");
        type_keys(&mut app, "bike\n");
        assert_eq!((app.tab, app.money.list.unwrap().row), (Tab::Money, 1));
        // A change from elsewhere is kept, and stops the undo.
        type_keys(&mut app, "\n1\n");
        let path = "money/savings.csv";
        let text = dir.read(path) + "2026-12-30,Japan trip,7.00\n";
        dir.write(path, &text);
        type_keys(&mut app, "u");
        assert_eq!((app.goals()[0].saved, dir.read(path)), (700, text));
    }
}
