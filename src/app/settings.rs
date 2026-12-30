//! What the keys do on the settings screen. Changes go to the config file, or to
//! the settings in the data folder if they sync.

mod files;
mod habits;
pub mod palettes;

use std::path::{Path, PathBuf};

use super::money::lists::ListKind;
use super::prompt::{Prompt, PromptKind};
use super::{App, Tab};
use crate::config::home;
use crate::config::palettes::COLORS;
use crate::config::shared::LOCAL_KEYS;
use crate::keys::{Action, Command};
use crate::money::{parse_amount, short_amount};

/// One line of the settings screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Habit(usize),
    Palette,
    Color(&'static str),
    Currency,
    Categories,
    /// All of them, which are changed in a list on the money screen.
    Budgets,
    DataDir,
    AutoSync,
    BootScreen,
    WeeklyReview,
}

impl Setting {
    /// The name in the config file.
    pub fn key(self) -> &'static str {
        match self {
            Setting::Habit(_) => "name",
            Setting::Palette => "palette",
            Setting::Color(name) => name,
            Setting::Currency => "currency",
            Setting::Categories => "categories",
            Setting::Budgets => "budgets",
            Setting::DataDir => "data_dir",
            Setting::AutoSync => "auto_sync",
            Setting::BootScreen => "boot_screen",
            Setting::WeeklyReview => "weekly_review",
        }
    }

    /// Whether it syncs, or is only about this computer.
    fn is_shared(self) -> bool {
        !LOCAL_KEYS.contains(&self.key())
    }
}

pub const PANELS: usize = 4;
/// The panel with the palette and its colors.
pub const COLOR_PANEL: usize = 1;

/// The state of the settings screen.
#[derive(Default)]
pub struct SettingsView {
    pub panel: usize,
    /// The selected line of each panel.
    pub rows: [usize; PANELS],
    /// The changed file and its text from before, for `u`.
    pub(super) undo: Option<(PathBuf, String)>,
}

impl App {
    /// The lines of a panel.
    pub fn settings_in(&self, panel: usize) -> Vec<Setting> {
        match panel {
            0 => (0..self.config.habits.len()).map(Setting::Habit).collect(),
            COLOR_PANEL => [Setting::Palette]
                .into_iter()
                .chain(COLORS.map(Setting::Color))
                .collect(),
            2 => vec![Setting::Currency, Setting::Categories, Setting::Budgets],
            _ => vec![
                Setting::DataDir,
                Setting::AutoSync,
                Setting::BootScreen,
                Setting::WeeklyReview,
            ],
        }
    }

    /// The value as it is shown and typed.
    pub fn setting_text(&self, setting: Setting) -> String {
        let config = &self.config;
        let switch = |on: bool| if on { "on" } else { "off" }.to_string();
        match setting {
            Setting::Habit(index) => config
                .habits
                .get(index)
                .map_or(String::new(), |habit| habit.name.clone()),
            Setting::Palette => {
                let changed = if config.theme.is_changed() {
                    ", changed"
                } else {
                    ""
                };
                format!("{}{changed}", config.theme.palette.name)
            }
            Setting::Color(name) => config.theme.color(name).to_string(),
            Setting::Currency => config.currency.clone(),
            Setting::Categories => config.categories.join(", "),
            Setting::Budgets => {
                let budgets = config.budgets.iter();
                let budgets =
                    budgets.map(|(category, &cents)| format!("{category} {}", short_amount(cents)));
                budgets.collect::<Vec<_>>().join(", ")
            }
            Setting::DataDir => short_path(&config.data_dir),
            Setting::AutoSync => switch(config.auto_sync),
            Setting::BootScreen => switch(config.boot_screen),
            Setting::WeeklyReview => switch(config.weekly_review),
        }
    }

    pub(super) fn select_setting(&mut self, panel: usize, row: usize) {
        self.settings.panel = panel;
        let last = self.settings_in(panel).len().saturating_sub(1);
        self.settings.rows[panel] = row.min(last);
    }

    pub(super) fn on_settings_command(&mut self, command: Command) {
        let panel = self.settings.panel;
        let row = self.settings.rows[panel];
        let settings = self.settings_in(panel);
        if let Some(row) = command.move_in_list(row, settings.len()) {
            return self.select_setting(panel, row);
        }
        let selected = settings.get(row).copied();
        match command.action {
            Action::NextPane => self.settings.panel = (panel + 1) % PANELS,
            Action::PreviousPane => self.settings.panel = (panel + PANELS - 1) % PANELS,
            Action::Edit | Action::Open | Action::Toggle => match selected {
                Some(setting) => self.edit_setting(setting),
                None => self.prompt = Some(Prompt::new(PromptKind::HabitName(None), "")),
            },
            Action::Add if panel == COLOR_PANEL => self.ask_palette_name(),
            Action::Add => self.prompt = Some(Prompt::new(PromptKind::HabitName(None), "")),
            Action::Delete if command.times() > 1 => {
                self.message = Some("dd removes one habit at a time".to_string());
            }
            Action::Delete => match selected {
                Some(Setting::Habit(index)) => self.remove_habit(index),
                _ => self.message = Some("only habits can be removed".to_string()),
            },
            Action::Undo => self.undo_setting(),
            Action::EditFile => self.edit_config = true,
            _ => {}
        }
    }

    pub(super) fn undo_setting(&mut self) {
        if let Some((path, text)) = self.settings.undo.take() {
            let result = self.save_file(path, &text);
            self.message = Some(result.err().unwrap_or("undone".to_string()));
        }
    }

    /// Takes the typed budget of a category. Nothing removes it.
    pub(super) fn set_budget(&mut self, category: &str, text: &str) {
        let cents = parse_amount(text).filter(|&cents| cents > 0);
        if cents.is_none() && !text.is_empty() {
            self.message = Some("type an amount such as 400, or nothing for no budget".to_string());
            return;
        }
        self.finish_setting(|_, file, _| {
            file.set_budget(category, cents);
            Ok(())
        });
    }

    pub(super) fn edit_setting(&mut self, setting: Setting) {
        let text = self.setting_text(setting);
        let kind = match setting {
            Setting::AutoSync | Setting::BootScreen | Setting::WeeklyReview => {
                let on = text == "off";
                return self.finish_setting_in(setting.is_shared(), |_, file, _| {
                    file.set(setting.key(), on);
                    Ok(())
                });
            }
            Setting::Palette => return self.open_picker(),
            Setting::Budgets => {
                self.show_tab(Tab::Money);
                return self.open_money_list(ListKind::Budgets);
            }
            Setting::Habit(index) => PromptKind::HabitName(Some(index)),
            setting => PromptKind::Setting(setting),
        };
        self.prompt = Some(Prompt::new(kind, &text));
    }

    /// Takes the typed value of a setting.
    pub(super) fn set_setting(&mut self, setting: Setting, text: &str) {
        self.finish_setting_in(setting.is_shared(), |_, file, _| {
            match setting {
                Setting::Color(name) => file.set_color(name, text),
                Setting::Categories => {
                    let names = text.split(',').map(str::trim);
                    let names: Vec<_> = names.filter(|name| !name.is_empty()).collect();
                    file.set_categories(&names);
                }
                Setting::DataDir if !text.starts_with(['/', '~']) => {
                    return Err("type a full path, or one that starts with ~/".to_string());
                }
                _ => file.set(setting.key(), text),
            }
            Ok(())
        });
    }
}

/// A path with `~` for the home folder.
pub fn short_path(path: &Path) -> String {
    match home()
        .ok()
        .and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf))
    {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Tab;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;
    use ratatui::style::Color;

    /// Writes a config file that uses the test's folder.
    fn settings_app(dir: &TempDir) -> crate::app::App {
        let text = format!("# mine\ndata_dir = {:?} # here\n", dir.0);
        dir.write("config.toml", &text);
        let mut app = app(dir);
        press(&mut app, "7gt");
        app
    }

    fn message(app: &crate::app::App) -> &str {
        app.message.as_deref().unwrap_or_default()
    }

    #[test]
    fn values_are_saved_and_used_at_once() {
        let dir = TempDir::new("settings");
        let mut app = settings_app(&dir);
        type_keys(&mut app, "\tje");
        for _ in 0..7 {
            app.on_key(ratatui::crossterm::event::KeyCode::Backspace.into());
        }
        type_keys(&mut app, "#00ff00\n");
        assert_eq!(app.config.theme.accent, Color::Rgb(0, 255, 0));
        type_keys(&mut app, "ex\n");
        assert_eq!(app.config.theme.accent, Color::Rgb(0, 255, 0));
        assert!(!message(&app).contains("saved"));
        type_keys(&mut app, "\tje, gifts, , \n");
        assert_eq!(app.config.categories.last().unwrap(), "gifts");
        type_keys(&mut app, "\tj ");
        assert!(app.config.auto_sync);
        type_keys(&mut app, "j\n");
        assert!(!app.config.boot_screen);
        assert_eq!((app.tab, app.settings.panel), (Tab::Settings, 3));
        let text = dir.read("config.toml");
        assert!(
            text.starts_with("# mine\n") && text.contains("# here"),
            "{text}"
        );
        assert!(text.contains("auto_sync = true") && !text.contains("#00ff00"));
        let text = dir.read("settings.toml");
        assert!(text.contains("#00ff00") && text.contains("boot_screen = false"));
        assert!(!text.contains("auto_sync") && !text.contains("data_dir"));
        assert!(app.selected_file().1);
        type_keys(&mut app, "je");
        assert!(!app.config.weekly_review);
        assert!(dir.read("settings.toml").contains("weekly_review = false"));
        type_keys(&mut app, "2k");
        assert_eq!(app.selected_file(), (dir.0.join("config.toml"), false));
    }

    #[test]
    fn palettes_show_at_once_and_can_be_kept() {
        let dir = TempDir::new("settings-palettes");
        let mut app = settings_app(&dir);
        type_keys(&mut app, "\tj\n");
        for _ in 0..7 {
            app.on_key(ratatui::crossterm::event::KeyCode::Backspace.into());
        }
        type_keys(&mut app, "#00ff00\n");
        assert_eq!(app.setting_text(super::Setting::Palette), "orange, changed");
        type_keys(&mut app, "ggeG");
        assert_eq!(app.config.theme.palette.name, "paper");
        type_keys(&mut app, "\x1b");
        assert_eq!(app.config.theme.accent, Color::Rgb(0, 255, 0));
        type_keys(&mut app, "e2j\n");
        assert_eq!(app.setting_text(super::Setting::Palette), "neon");
        let text = dir.read("settings.toml");
        assert!(
            text.contains("palette = \"neon\"") && !text.contains("\naccent ="),
            "{text}"
        );
        type_keys(&mut app, "u");
        assert_eq!(app.config.theme.accent, Color::Rgb(0, 255, 0));
    }

    #[test]
    fn palettes_can_be_made_and_deleted() {
        let dir = TempDir::new("settings-own-palettes");
        let mut app = settings_app(&dir);
        let palette = |app: &crate::app::App| app.setting_text(super::Setting::Palette);
        // From one in the list, which itself stays the same.
        type_keys(&mut app, "\te2jaice\n");
        assert!(message(&app).contains("already"));
        type_keys(&mut app, "e2jamy neon\n");
        assert_eq!(palette(&app), "my neon");
        assert_eq!(app.config.theme.colors(), app.config.palettes[2].colors);
        type_keys(&mut app, "e");
        for _ in 0..7 {
            app.on_key(ratatui::crossterm::event::KeyCode::Backspace.into());
        }
        type_keys(&mut app, "#010203\n");
        assert_eq!(palette(&app), "my neon");
        assert_eq!(app.config.palettes[8].colors[0], Color::Rgb(1, 2, 3));
        // From the colors in use.
        type_keys(&mut app, "aother\n");
        assert_eq!(app.config.theme.accent, Color::Rgb(1, 2, 3));
        assert_eq!(app.config.palettes.len(), 10);
        let saved = crate::config::Config::load(&app.config_path).unwrap();
        assert_eq!(saved.palettes, app.config.palettes);

        type_keys(&mut app, "ggeggdd");
        assert!(message(&app).contains("only your own"));
        type_keys(&mut app, "G");
        assert_eq!(app.config.theme.palette.name, "other");
        type_keys(&mut app, "kdd");
        assert_eq!(
            (palette(&app).as_str(), app.config.palettes.len()),
            ("other", 9)
        );
        type_keys(&mut app, "edd");
        assert_eq!(
            (palette(&app).as_str(), app.config.palettes.len()),
            ("orange", 8)
        );
        type_keys(&mut app, "u");
        assert_eq!(palette(&app), "other");
    }

    #[test]
    fn renaming_a_habit_keeps_its_days() {
        let dir = TempDir::new("settings-habits");
        let mut app = settings_app(&dir);
        let today = app.today;
        app.habit_log.set("exercise", today, true).unwrap();
        type_keys(&mut app, "e s\n\n\n");
        assert_eq!(app.config.habits[0].label(), "運動 exercise s");
        assert!(app.habit_log.is_done("exercise s", today));
        assert!(dir.read("habits/2026-12.csv").contains("exercise s"));
        // A name that cannot be used changes nothing.
        type_keys(&mut app, "e,\n\n\n");
        assert!(message(&app).contains("commas"), "{}", message(&app));
        assert!(app.habit_log.is_done("exercise s", today));
        type_keys(&mut app, "areading\n");
        assert!(message(&app).contains("already"));

        type_keys(&mut app, "awalk\n散歩\n9\n");
        assert_eq!(app.config.habits.len(), 3);
        app.on_key(ratatui::crossterm::event::KeyCode::Backspace.into());
        type_keys(&mut app, "3\n");
        assert_eq!(app.config.habits[3].label(), "散歩 walk");
        assert_eq!(app.config.habits[3].goal, Some(3));
        assert_eq!(app.settings.rows[0], 3);
        type_keys(&mut app, "ggdd");
        assert_eq!(app.config.habits.len(), 3);
        assert!(dir.read("habits/2026-12.csv").contains("exercise s"));
        type_keys(&mut app, "u");
        assert_eq!(app.config.habits[0].name, "exercise s");
        type_keys(&mut app, "ggdddddddd");
        assert!(app.config.habits.is_empty());
        type_keys(&mut app, "dde\x1b");
    }

    #[test]
    fn another_data_folder_is_loaded() {
        let dir = TempDir::new("settings-dir");
        let mut app = settings_app(&dir);
        dir.write("b/notes/there.md", "x\n");
        type_keys(&mut app, "\t\t\te/b\n");
        assert_eq!(app.vault.text("there"), Some("x\n"));
        assert_eq!(app.tab, Tab::Settings);
        dir.write("b/c/habits/2026-12.csv", "broken\n");
        type_keys(&mut app, "e/c\n");
        assert_eq!(app.config.data_dir, dir.0.join("b"));
        assert!(!dir.read("config.toml").contains("b/c"));
        assert!(!dir.0.join("b/c/settings.toml").exists());

        // The settings come along, unless the other folder has its own.
        type_keys(&mut app, "\x1b\taswim\n\n\n\t\t\te/d\n");
        assert_eq!(app.config.data_dir, dir.0.join("b/d"));
        assert_eq!(app.config.habits.last().unwrap().name, "swim");
        assert_eq!(dir.read("b/settings.toml"), dir.read("b/d/settings.toml"));
        dir.write("b/d/e/settings.toml", "currency = \"$\"\n");
        type_keys(&mut app, "e/e\n");
        assert_eq!(app.config.currency, "$");
        assert_eq!(app.config.habits.len(), 3);
        type_keys(&mut app, "u");
        assert_eq!(app.config.habits.len(), 4);
    }

    #[test]
    fn a_file_changed_elsewhere_is_not_overwritten() {
        let dir = TempDir::new("settings-outside");
        let mut app = settings_app(&dir);
        let text = "[[habits]]\nname = \"new\"\n";
        dir.write("settings.toml", text);
        type_keys(&mut app, "e x\n\n\n");
        assert_eq!(app.config.habits[0].name, "new");
        assert_eq!(dir.read("settings.toml"), text);
        for name in ["settings.toml", "config.toml"] {
            dir.write(name, "broken");
            type_keys(&mut app, "e x\n\n\n");
            assert!(!message(&app).contains("saved"));
            assert_eq!(dir.read(name), "broken");
        }
    }
}
