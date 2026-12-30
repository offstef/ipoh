//! The list of palettes, and making new ones.

use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::Color;

use super::COLOR_PANEL;
use crate::app::App;
use crate::app::prompt::{Prompt, PromptKind};
use crate::config::Theme;
use crate::config::palettes::is_built_in;
use crate::keys::Action;

/// The list of palettes, which takes every key. The selected one shows at once.
pub struct Picker {
    pub row: usize,
    /// The colors to go back to.
    before: Theme,
}

impl App {
    pub(super) fn open_picker(&mut self) {
        let theme = &self.config.theme;
        let palettes = &self.config.palettes;
        let current = palettes.iter().position(|it| it.name == theme.palette.name);
        self.picker = Some(Picker {
            row: current.unwrap_or(0),
            before: theme.clone(),
        });
    }

    /// Selects a palette of the list and shows it.
    pub(in crate::app) fn preview_palette(&mut self, row: usize) {
        if let Some(picker) = &mut self.picker {
            picker.row = row.min(self.config.palettes.len() - 1);
            self.config.theme = Theme::from(self.config.palettes[picker.row].clone());
        }
    }

    pub(in crate::app) fn close_picker(&mut self, keep: bool) {
        if let Some(picker) = self.picker.take() {
            self.config.theme = picker.before;
            if keep {
                let name = self.config.palettes[picker.row].name.clone();
                self.finish_setting(|_, file, _| {
                    file.set_palette(&name);
                    Ok(())
                });
            }
        }
    }

    pub(in crate::app) fn on_picker_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter | KeyCode::Char(' ') => return self.close_picker(true),
            KeyCode::Esc | KeyCode::Char('q') => return self.close_picker(false),
            _ => {}
        }
        let row = self.picker.as_ref().map_or(0, |picker| picker.row);
        let Some(command) = self.keys.press(key) else {
            return;
        };
        if let Some(row) = command.move_in_list(row, self.config.palettes.len()) {
            return self.preview_palette(row);
        }
        match command.action {
            Action::Add => {
                self.ask_palette_name();
                self.close_picker(false);
            }
            Action::Delete => {
                let name = self.config.palettes[row].name.clone();
                if is_built_in(&name) {
                    self.message = Some("only your own palettes can be deleted".to_string());
                } else if command.times() > 1 {
                    self.message = Some("dd deletes one palette at a time".to_string());
                } else {
                    self.close_picker(false);
                    self.finish_setting(|_, file, _| {
                        file.remove_palette(&name);
                        Ok(())
                    });
                }
            }
            _ => {}
        }
    }

    /// Asks for the name of a palette with the colors on screen.
    pub(super) fn ask_palette_name(&mut self) {
        let kind = PromptKind::NewPalette(self.config.theme.colors());
        self.prompt = Some(Prompt::new(kind, ""));
    }

    pub(in crate::app) fn add_palette(&mut self, name: &str, colors: [Color; 6]) {
        let mut palettes = self.config.palettes.iter();
        if palettes.any(|palette| palette.name == name) {
            self.message = Some(format!("there already is a palette {name}"));
            return;
        }
        self.finish_setting(|_, file, _| {
            file.add_palette(name, colors);
            Ok(())
        });
        if self.config.theme.palette.name == name {
            // Ready to change the first color.
            self.select_setting(COLOR_PANEL, 1);
            self.message = Some(format!("{name} is saved · e changes a color"));
        }
    }
}
