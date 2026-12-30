//! Adding, changing and removing habits.

use super::files::parse;
use crate::app::App;
use crate::app::prompt::{Prompt, PromptKind};
use crate::config::Habit;

impl App {
    /// Asks for the Japanese name once the other one is typed.
    pub(in crate::app) fn ask_japanese_name(&mut self, index: Option<usize>, name: &str) {
        let habits = &self.config.habits;
        let offered = self.setup.iter().flat_map(|setup| &setup.habits);
        let is_offered = offered.into_iter().any(|(habit, _)| habit.name == name);
        let is_used = |(other, habit): (usize, &Habit)| habit.name == name && Some(other) != index;
        if name.is_empty() {
            self.message = Some("the name is empty".to_string());
        } else if is_offered || habits.iter().enumerate().any(is_used) {
            self.message = Some(format!("there already is a habit {name}"));
        } else {
            let habit = index.and_then(|index| habits.get(index));
            let ja = habit.map_or("", |habit| &habit.ja).to_string();
            let kind = PromptKind::HabitJa(index, name.to_string());
            self.prompt = Some(Prompt::new(kind, &ja));
        }
    }

    /// Then asks how often is enough.
    pub(in crate::app) fn ask_goal(&mut self, index: Option<usize>, name: String, ja: &str) {
        let habit = index.and_then(|index| self.config.habits.get(index));
        let goal = habit.and_then(|habit| habit.goal);
        let goal = goal.map_or(String::new(), |goal| goal.to_string());
        let kind = PromptKind::HabitGoal(index, name, ja.to_string());
        self.prompt = Some(Prompt::new(kind, &goal));
    }

    pub(in crate::app) fn set_goal(
        &mut self,
        index: Option<usize>,
        name: String,
        ja: String,
        text: &str,
    ) {
        let goal = text.parse().ok().filter(|goal| (1..=7).contains(goal));
        if goal.is_none() && !text.is_empty() {
            self.message = Some("type a number of days from 1 to 7, or nothing".to_string());
            let kind = PromptKind::HabitGoal(index, name, ja);
            self.prompt = Some(Prompt::new(kind, text));
            return;
        }
        let habit = Habit {
            goal,
            ..Habit::new(&name, &ja)
        };
        self.set_habit(index, habit);
    }

    fn set_habit(&mut self, index: Option<usize>, new: Habit) {
        if self.setup.is_some() {
            return self.add_setup_habit(new);
        }
        let name = new.name.as_str();
        let old = index.and_then(|index| self.config.habits.get(index));
        let old = old.map(|habit| habit.name.clone());
        let mut is_renamed = false;
        self.finish_setting(|app, file, habits| {
            match index {
                Some(index) => file.change_habit(habits, index, &new),
                None => file.add_habit(habits, &new),
            }
            // Check the new name before it goes into the data files.
            parse(&file.text())?;
            match old.as_deref() {
                Some(old) if old != name => app.habit_log.rename(old, name)?,
                _ => return Ok(()),
            }
            is_renamed = true;
            Ok(())
        });
        // Do not leave the days under a name that is not in the config.
        if is_renamed && self.settings.undo.take().is_some() {
            // Undoing would need to change the data files back as well.
            self.message = Some("saved".to_string());
        }
        if let Some(old) = old.filter(|_| is_renamed)
            && self.config.habits.iter().any(|habit| habit.name == old)
        {
            self.habit_log.rename(name, &old).ok();
        }
        if index.is_none() {
            self.select_setting(0, usize::MAX);
        }
    }

    pub(super) fn remove_habit(&mut self, index: usize) {
        let count = self.config.habits.len();
        self.finish_setting(|_, file, habits| {
            file.remove_habit(habits, index);
            Ok(())
        });
        if self.config.habits.len() < count {
            self.message = Some("removed, but its days are kept · u to undo".to_string());
        }
    }
}
