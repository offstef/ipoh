//! The two files with the settings: changing them, and using the result.

use std::path::PathBuf;
use std::{env, io, process};

use ratatui::DefaultTerminal;

use super::{PANELS, Setting};
use crate::app::App;
use crate::config::file::ConfigFile;
use crate::config::{Config, Habit, last_line};
use crate::{files, terminal};

impl App {
    /// The file with the selected setting, and whether it syncs.
    pub fn selected_file(&self) -> (PathBuf, bool) {
        let panel = self.settings.panel;
        let selected = self
            .settings_in(panel)
            .get(self.settings.rows[panel])
            .copied();
        let is_shared = selected.is_none_or(Setting::is_shared);
        (self.file_with(is_shared), is_shared)
    }

    fn file_with(&self, is_shared: bool) -> PathBuf {
        if is_shared {
            self.config.shared_path()
        } else {
            self.config_path.clone()
        }
    }

    /// Changes the settings that sync, uses the result and says how it went.
    pub(super) fn finish_setting(
        &mut self,
        change: impl FnOnce(&mut Self, &mut ConfigFile, &[Habit]) -> Result<(), String>,
    ) {
        self.finish_setting_in(true, change);
    }

    pub(super) fn finish_setting_in(
        &mut self,
        is_shared: bool,
        change: impl FnOnce(&mut Self, &mut ConfigFile, &[Habit]) -> Result<(), String>,
    ) {
        self.message = Some(match self.change_file(is_shared, change) {
            Ok(before) => {
                self.settings.undo = Some(before);
                "saved · u to undo".to_string()
            }
            Err(error) => error,
        });
    }

    /// Changes one of the files, and returns it with its text from before.
    fn change_file(
        &mut self,
        is_shared: bool,
        change: impl FnOnce(&mut Self, &mut ConfigFile, &[Habit]) -> Result<(), String>,
    ) -> Result<(PathBuf, String), String> {
        self.settings.undo = None;
        let current =
            Config::load(&self.config_path).map_err(|error| last_line(&error).to_string())?;
        if current.habits != self.config.habits || current.data_dir != self.config.data_dir {
            // The selected line may be another habit now.
            self.use_config(current)?;
            return Err("the config file had changed, so it was loaded: try again".to_string());
        }
        let path = self.file_with(is_shared);
        let text = Config::text(&path, is_shared)?;
        let mut file = ConfigFile::parse(&text)?;
        change(self, &mut file, &current.habits)?;
        self.save_file(path.clone(), &file.text())?;
        Ok((path, text))
    }

    /// Writes one of the files and uses it, or puts the old text back.
    pub(in crate::app) fn save_file(&mut self, path: PathBuf, text: &str) -> Result<(), String> {
        let is_shared = path != self.config_path;
        let old_settings = files::read(&self.config.shared_path())?;
        // Settings to take along to a data folder that has none.
        let mut moving = None;
        let config = if is_shared {
            self.config.with_shared(text)
        } else {
            parse(text).and_then(|config| {
                let mut settings = files::read(&config.shared_path())?;
                if settings.is_empty() && !old_settings.is_empty() {
                    moving = Some((config.shared_path(), old_settings.clone()));
                    settings = old_settings;
                }
                config.with_shared(&settings)
            })
        };
        let config = config.map_err(|error| last_line(&error).to_string())?;
        let before = Config::text(&path, is_shared)?;
        files::write(&path, text)?;
        self.use_config(config)
            .inspect_err(|_| drop(files::write(&path, &before)))?;
        match moving {
            Some((path, text)) => files::write(&path, &text),
            None => Ok(()),
        }
    }

    /// Hands the terminal to the user's editor, then loads the config again.
    pub(in crate::app) fn open_config(&mut self, screen: &mut DefaultTerminal) -> io::Result<()> {
        let (path, is_shared) = self.selected_file();
        if let Err(error) = Config::create(&path, is_shared) {
            self.message = Some(error);
            return Ok(());
        }
        let editor = ["VISUAL", "EDITOR"]
            .into_iter()
            .find_map(|name| env::var(name).ok().filter(|editor| !editor.is_empty()));
        let editor = editor.unwrap_or("vi".to_string());
        terminal::leave()?;
        // Through a shell, since the variable can hold arguments too.
        let result = process::Command::new("sh")
            .args(["-c", &format!("{editor} \"$1\""), "sh"])
            .arg(&path)
            .status();
        terminal::enter()?;
        screen.clear()?;
        self.message = match result {
            Ok(status) if status.success() => match self.reload_config() {
                Ok(()) => Some("settings loaded".to_string()),
                Err(error) => Some(first_line(&error)),
            },
            Ok(_) => Some(format!("{editor} did not work, so set $EDITOR")),
            Err(error) => Some(error.to_string()),
        };
        Ok(())
    }

    fn reload_config(&mut self) -> Result<(), String> {
        self.use_config(Config::load(&self.config_path)?)
    }

    /// Changes the config. A new data folder is read first, so that a mistake in
    /// it changes nothing.
    pub(in crate::app) fn use_config(&mut self, config: Config) -> Result<(), String> {
        if config.data_dir == self.config.data_dir {
            self.config = config;
            let habits = self.config.habits.len();
            self.habit = self.habit.min(habits.saturating_sub(1));
            self.stats.habit = self.stats.habit.filter(|&habit| habit < habits);
        } else {
            if self.sync.is_running() {
                return Err("a sync is running, so try again after it".to_string());
            }
            if !self.save_text() {
                return Err(self.message.take().unwrap_or_default());
            }
            let new = Self::load(config, self.config_path.clone())?;
            *self = Self {
                tab: self.tab,
                settings: std::mem::take(&mut self.settings),
                booting: false,
                ..new
            };
        }
        for panel in 0..PANELS {
            let last = self.settings_in(panel).len().saturating_sub(1);
            self.settings.rows[panel] = self.settings.rows[panel].min(last);
        }
        Ok(())
    }
}

/// Reads the text of a file, with a short error if it has a mistake.
pub fn parse(text: &str) -> Result<Config, String> {
    Config::parse(text).map_err(|error| last_line(&error).to_string())
}

/// Enough of an error for the last line of the screen.
fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_string()
}
