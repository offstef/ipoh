//! The questions on the last line, and what happens with the answers.

use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::Color;

use super::kanban::Question;
use super::settings::Setting;
use super::{App, Tab};
use crate::input::Input;

/// A question on the last line, which takes every key.
pub struct Prompt {
    pub kind: PromptKind,
    pub input: Input,
}

#[derive(Clone, Debug)]
pub enum PromptKind {
    Search,
    NewNote,
    NewFolder,
    /// Holds the current name.
    Rename(String),
    /// Holds the colors of the new palette.
    NewPalette([Color; 6]),
    /// The address of the git repository for the data.
    Remote,
    /// A currency for the welcome.
    NewCurrency,
    Setting(Setting),
    Kanban(Question),
    /// Holds the category.
    Budget(String),
    /// The savings goal to change, or none for a new one.
    GoalName(Option<String>),
    /// The same, with the name typed before.
    GoalTarget(Option<String>, String),
    /// Holds the goal.
    PutAside(String),
    TakeBack(String),
    /// The habit to rename, or none for a new one.
    HabitName(Option<usize>),
    /// The same, with the name typed before.
    HabitJa(Option<usize>, String),
    /// The same, with both names typed before.
    HabitGoal(Option<usize>, String, String),
}

impl Prompt {
    pub(super) fn new(kind: PromptKind, text: &str) -> Self {
        Self {
            kind,
            input: Input::new(text),
        }
    }
}

impl App {
    pub(super) fn on_prompt_key(&mut self, mut prompt: Prompt, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {}
            KeyCode::Enter => self.on_prompt(prompt),
            // As in Vim, deleting past the start closes the search.
            KeyCode::Backspace if prompt.input.text().is_empty() => {}
            _ => {
                prompt.input.press(key);
                self.prompt = Some(prompt);
            }
        }
    }

    fn on_prompt(&mut self, prompt: Prompt) {
        let text = prompt.input.text();
        match (prompt.kind, self.tab) {
            (PromptKind::Search, Tab::Money) => self.search_money(text),
            (PromptKind::Search, Tab::Graph) => self.search_graph(text),
            (PromptKind::Remote, _) if self.setup.is_some() => self.sync_setup(text),
            (PromptKind::NewCurrency, _) => self.add_setup_currency(text.trim()),
            (PromptKind::Remote, _) => self.set_remote(text),
            (PromptKind::Setting(setting), _) => self.set_setting(setting, text.trim()),
            (PromptKind::Kanban(question), _) => self.answer(question, text),
            (PromptKind::Budget(category), _) => self.set_budget(&category, text.trim()),
            (PromptKind::GoalName(old), _) => self.ask_target(old, text.trim()),
            (PromptKind::GoalTarget(old, name), _) => self.set_goal_target(old, name, text),
            (PromptKind::PutAside(goal), _) => self.put_aside(&goal, text, false),
            (PromptKind::TakeBack(goal), _) => self.put_aside(&goal, text, true),
            (PromptKind::NewPalette(colors), _) => self.add_palette(text.trim(), colors),
            (PromptKind::HabitName(index), _) => self.ask_japanese_name(index, text.trim()),
            (PromptKind::HabitJa(index, name), _) => self.ask_goal(index, name, text.trim()),
            (PromptKind::HabitGoal(index, name, ja), _) => {
                self.set_goal(index, name, ja, text.trim());
            }
            (kind, _) => self.on_notes_prompt(kind, &prompt.input),
        }
    }
}
