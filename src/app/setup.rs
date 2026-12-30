//! The welcome for someone who has no settings and no data yet: it asks for the
//! habits, the currency and the palette, or gets them from another computer.

use std::fs;
use std::path::Path;

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::prompt::{Prompt, PromptKind};
use crate::config::file::ConfigFile;
use crate::config::{Config, Habit, Theme, check_habits};
use crate::keys::{Action, Command};

/// Offered next to the default habits, but not chosen at first.
const MORE_HABITS: [(&str, &str); 4] = [
    ("walk", "散歩"),
    ("water", "水"),
    ("study", "勉強"),
    ("journal", "日記"),
];

const CURRENCIES: [&str; 8] = ["€", "$", "£", "¥", "CHF", "kr", "zł", "₹"];

/// What the first page offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Choose,
    Sync,
    Skip,
}

impl Start {
    pub const ALL: [Start; 3] = [Start::Choose, Start::Sync, Start::Skip];
}

pub const HABITS: usize = 0;
pub const CURRENCY: usize = 1;
pub const PALETTE: usize = 2;
pub const PANELS: usize = 3;

/// The state of the welcome, which takes every key.
pub struct Setup {
    /// The box in use on the second page, or none on the first page.
    pub panel: Option<usize>,
    /// Selected line of the first page.
    pub row: usize,
    /// Selected line of each box. For the last two, it is the choice.
    pub rows: [usize; PANELS],
    /// The habits, and whether each is chosen.
    pub habits: Vec<(Habit, bool)>,
    pub currencies: Vec<String>,
    /// Waiting for the settings of another computer.
    pub is_syncing: bool,
    /// Why that did not work, or what to do now.
    pub note: Option<String>,
}

impl Setup {
    fn new() -> Self {
        let habits = Config::default().habits.into_iter();
        let more = MORE_HABITS.map(|(name, ja)| (Habit::new(name, ja), false));
        Self {
            panel: None,
            row: 0,
            rows: [0; PANELS],
            habits: habits.map(|habit| (habit, true)).chain(more).collect(),
            currencies: CURRENCIES.map(String::from).to_vec(),
            is_syncing: false,
            note: None,
        }
    }

    fn length(&self, panel: usize, palettes: usize) -> usize {
        match panel {
            HABITS => self.habits.len(),
            CURRENCY => self.currencies.len(),
            _ => palettes,
        }
    }

    pub fn chosen_habits(&self) -> Vec<Habit> {
        let chosen = self.habits.iter().filter(|(_, chosen)| *chosen);
        chosen.map(|(habit, _)| habit.clone()).collect()
    }

    pub fn currency(&self) -> &str {
        &self.currencies[self.rows[CURRENCY]]
    }
}

/// Whether there are no settings and no data yet.
fn is_first_time(config: &Config, path: &Path) -> bool {
    // A link to nowhere counts as settings, and so does a folder that cannot be
    // read as data.
    let is_empty = match fs::read_dir(&config.data_dir) {
        Ok(entries) => entries
            .into_iter()
            .all(|entry| entry.is_ok_and(|entry| entry.file_name() == ".DS_Store")),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    };
    is_empty && fs::symlink_metadata(path).is_err()
}

impl App {
    /// Opens the welcome if this is the first time.
    pub fn offer_setup(&mut self) {
        if is_first_time(&self.config, &self.config_path) {
            self.setup = Some(Setup::new());
        }
    }

    pub(super) fn on_setup_key(&mut self, key: KeyEvent) {
        let is_syncing = self.setup.as_ref().is_some_and(|setup| setup.is_syncing);
        if key.code == KeyCode::Char('q') {
            // Nothing is saved, so it opens again the next time.
            self.quit = true;
        } else if is_syncing {
            self.keys = Default::default();
        } else if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
            self.keys = Default::default();
            if let Some(setup) = &mut self.setup {
                setup.panel = None;
            }
        } else if let Some(command) = self.keys.press(key) {
            self.on_setup_command(command);
        }
    }

    pub(super) fn on_setup_command(&mut self, command: Command) {
        let palettes = self.config.palettes.len();
        let Some(setup) = self.setup.as_mut().filter(|setup| !setup.is_syncing) else {
            return;
        };
        if command.action == Action::Sync {
            return self.skip_setup();
        }
        let Some(panel) = setup.panel else {
            if let Some(row) = command.move_in_list(setup.row, Start::ALL.len()) {
                setup.row = row;
            } else if matches!(command.action, Action::Open | Action::Toggle) {
                self.start_setup();
            }
            return;
        };
        let length = setup.length(panel, palettes);
        if let Some(row) = command.move_in_list(setup.rows[panel], length) {
            return self.select_in_setup(panel, row);
        }
        let times = command.times() as usize;
        match command.action {
            Action::NextPane | Action::Right => setup.panel = Some((panel + times) % PANELS),
            Action::PreviousPane | Action::Left => {
                setup.panel = Some((panel + PANELS - times % PANELS) % PANELS);
            }
            Action::Toggle if panel == HABITS => {
                if let Some((_, chosen)) = setup.habits.get_mut(setup.rows[HABITS]) {
                    *chosen = !*chosen;
                }
            }
            Action::Add if panel == HABITS => {
                self.prompt = Some(Prompt::new(PromptKind::HabitName(None), ""));
            }
            Action::Add if panel == CURRENCY => {
                self.prompt = Some(Prompt::new(PromptKind::NewCurrency, ""));
            }
            Action::Open if panel + 1 < PANELS => setup.panel = Some(panel + 1),
            Action::Open => self.finish_setup(),
            _ => {}
        }
    }

    fn start_setup(&mut self) {
        let Some(setup) = &mut self.setup else {
            return;
        };
        setup.note = None;
        match Start::ALL[setup.row] {
            Start::Choose => setup.panel = Some(HABITS),
            Start::Sync => self.prompt = Some(Prompt::new(PromptKind::Remote, "")),
            Start::Skip => self.skip_setup(),
        }
    }

    /// Selects a line. A palette shows at once.
    fn select_in_setup(&mut self, panel: usize, row: usize) {
        if let Some(setup) = &mut self.setup {
            setup.panel = Some(panel);
            setup.rows[panel] = row;
            if panel == PALETTE
                && let Some(palette) = self.config.palettes.get(row)
            {
                self.config.theme = Theme::from(palette.clone());
            }
        }
    }

    /// A click checks a habit, chooses the others, or takes a way to start.
    pub(super) fn click_setup(&mut self, panel: Option<usize>, row: usize) {
        let Some(setup) = self.setup.as_mut().filter(|setup| !setup.is_syncing) else {
            return;
        };
        match panel {
            Some(panel) => {
                self.select_in_setup(panel, row);
                if panel == HABITS {
                    self.on_setup_command(Action::Toggle.into());
                }
            }
            None => {
                setup.row = row;
                self.start_setup();
            }
        }
    }

    /// Adds a habit that was typed, already chosen.
    pub(super) fn add_setup_habit(&mut self, habit: Habit) {
        if let Err(error) = check_habits(std::slice::from_ref(&habit)) {
            self.message = Some(error);
        } else if let Some(setup) = &mut self.setup {
            setup.habits.push((habit, true));
            setup.rows[HABITS] = setup.habits.len() - 1;
        }
    }

    pub(super) fn add_setup_currency(&mut self, text: &str) {
        let Some(setup) = self.setup.as_mut().filter(|_| !text.is_empty()) else {
            return;
        };
        let known = setup.currencies.iter().position(|other| other == text);
        setup.rows[CURRENCY] = known.unwrap_or_else(|| {
            setup.currencies.push(text.to_string());
            setup.currencies.len() - 1
        });
    }

    /// Keeps the defaults. The config file remembers that this was seen.
    fn skip_setup(&mut self) {
        self.setup = None;
        self.config.theme = Theme::default();
        self.close_setup("the settings screen has your habits and colors");
    }

    fn close_setup(&mut self, message: &str) {
        self.setup = None;
        self.keys = Default::default();
        let created = Config::create(&self.config_path, false);
        self.message = Some(created.err().unwrap_or(message.to_string()));
    }

    /// Saves what was chosen, and opens the app.
    fn finish_setup(&mut self) {
        let Some(setup) = &self.setup else {
            return;
        };
        let (habits, currency) = (setup.chosen_habits(), setup.currency().to_string());
        if let Err(error) = self.save_setup(&habits, &currency) {
            self.message = Some(error);
            return;
        }
        self.close_setup("ready · space marks today · ? shows every key");
        if self.sync.result.is_some() {
            // The other computers get these too.
            self.start_sync();
        }
    }

    fn save_setup(&mut self, chosen: &[Habit], currency: &str) -> Result<(), String> {
        let path = self.config.shared_path();
        let mut file = ConfigFile::parse(&Config::text(&path, true)?)?;
        let old = Config::default().habits;
        for (index, habit) in old.iter().enumerate().rev() {
            if !chosen.contains(habit) {
                file.remove_habit(&old, index);
            }
        }
        for habit in chosen.iter().filter(|habit| !old.contains(habit)) {
            file.add_habit(&[], habit);
        }
        file.set("currency", currency);
        file.set_palette(&self.config.theme.palette.name.clone());
        self.save_file(path, &file.text())
    }

    /// Connects to the repository of the user's other computer.
    pub(super) fn sync_setup(&mut self, url: &str) {
        self.set_remote(url);
        let error = self.message.take();
        if error.is_none() {
            self.start_sync();
        }
        if let Some(setup) = &mut self.setup {
            setup.is_syncing = error.is_none();
            setup.note = error;
        }
    }

    /// Goes on once that sync has finished.
    pub(super) fn continue_setup(&mut self) {
        let is_running = self.sync.is_running();
        let Some(setup) = self
            .setup
            .as_mut()
            .filter(|setup| setup.is_syncing && !is_running)
        else {
            return;
        };
        setup.is_syncing = false;
        self.message = None;
        match &self.sync.result {
            Some(Err(error)) => setup.note = Some(error.clone()),
            _ if self.config.shared_path().exists() => {
                self.close_setup("synced, with the settings of your other computer");
            }
            // There may be data already, but the settings were never synced.
            _ => {
                setup.panel = Some(HABITS);
                setup.note = Some("synced, but no settings were there yet".to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::app::tests::{app, type_keys};
    use crate::files::tests::TempDir;
    use crate::sync::Repo;
    use crate::sync::tests::{bare, identify};

    /// The config file is outside the data, as it is for users.
    fn new_app(dir: &TempDir) -> App {
        let mut app = app(&TempDir(dir.0.join("data")).keep());
        app.config_path = dir.0.join("config.toml");
        app.offer_setup();
        app
    }

    #[test]
    fn only_someone_new_is_asked() {
        let dir = TempDir::new("setup-new");
        assert!(new_app(&dir).setup.is_some());
        assert!(!dir.0.exists());
        dir.write("data/.DS_Store", "");
        assert!(new_app(&dir).setup.is_some());
        for name in [
            "config.toml",
            "data/settings.toml",
            "data/notes/a.md",
            "data/.git/HEAD",
        ] {
            dir.write(name, "");
            assert!(new_app(&dir).setup.is_none(), "{name}");
            fs::remove_dir_all(&dir.0).unwrap();
        }
    }

    #[test]
    fn the_choices_are_saved() {
        let dir = TempDir::new("setup");
        let mut app = new_app(&dir);
        // Without reading, with an own one, and with walking.
        type_keys(&mut app, "\nj 2j agym\nジム\n3\n");
        type_keys(&mut app, "agym\n");
        assert!(app.message.as_deref().unwrap().contains("already"));
        type_keys(&mut app, "aa,b\n\n\n");
        assert!(app.message.as_deref().unwrap().contains("commas"));
        type_keys(&mut app, "\naRM\n");
        assert_eq!(app.setup.as_ref().unwrap().currency(), "RM");
        type_keys(&mut app, "\n5j");
        assert_eq!(app.config.theme.palette.name, "ice");
        type_keys(&mut app, "\n");
        assert!(app.setup.is_none(), "{:?}", app.message);
        let settings = dir.read("data/settings.toml");
        let saved = app.config.with_shared(&settings).unwrap();
        for config in [&app.config, &saved] {
            let habits: Vec<_> = config.habits.iter().map(Habit::label).collect();
            assert_eq!(
                habits,
                ["運動 exercise", "瞑想 meditation", "散歩 walk", "ジム gym"]
            );
            assert_eq!(config.habits[3].goal, Some(3));
            assert_eq!(config.currency, "RM");
            assert_eq!(config.theme.palette.name, "ice");
        }
        assert!(settings.contains("# Shown before amounts."));
        assert!(new_app(&dir).setup.is_none());
    }

    #[test]
    fn no_habits_is_a_choice_too() {
        let dir = TempDir::new("setup-none");
        let mut app = new_app(&dir);
        type_keys(&mut app, "\n j j \n\n\n");
        assert!(app.setup.is_none() && app.config.habits.is_empty());
        let saved = app.config.with_shared(&dir.read("data/settings.toml"));
        assert!(saved.unwrap().habits.is_empty());
    }

    #[test]
    fn skipping_keeps_the_defaults_and_is_remembered() {
        for keys in ["s", "2j\n", "\n \tj\tjs"] {
            let dir = TempDir::new("setup-skip");
            let mut app = new_app(&dir);
            type_keys(&mut app, keys);
            assert!(app.setup.is_none(), "{keys:?}");
            assert_eq!(app.config.theme.palette.name, "orange");
            assert_eq!(app.config.habits.len(), 3);
            assert!(!dir.0.join("data").exists());
            assert!(new_app(&dir).setup.is_none());
        }
        let dir = TempDir::new("setup-quit");
        let mut app = new_app(&dir);
        type_keys(&mut app, "\n q");
        assert!(app.quit && !dir.0.exists());
    }

    fn finish(app: &mut App) {
        for _ in 0..2000 {
            app.continue_sync();
            app.continue_setup();
            if !app.sync.is_running() {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the sync did not finish");
    }

    #[test]
    fn a_new_computer_gets_its_settings_from_the_sync() {
        let dir = TempDir::new("setup-sync");
        let url = bare(&dir);
        let mut second = new_app(&TempDir(dir.0.join("two")).keep());
        type_keys(&mut second, "j\n/nowhere.git\n");
        type_keys(&mut second, "s\n");
        finish(&mut second);
        assert!(second.setup.as_ref().unwrap().note.is_some());

        // Nothing is there yet, so the questions follow.
        type_keys(&mut second, &format!("\n{url}\n"));
        identify(&Repo::new(&second.config.data_dir));
        finish(&mut second);
        assert_eq!(second.setup.as_ref().unwrap().panel, Some(HABITS));
        type_keys(&mut second, " \n2j\n\n");
        assert!(second.setup.is_none());
        finish(&mut second);

        let mut third = new_app(&TempDir(dir.0.join("three")).keep());
        type_keys(&mut third, &format!("j\n{url}\n"));
        identify(&Repo::new(&third.config.data_dir));
        finish(&mut third);
        assert!(third.setup.is_none(), "{:?}", third.sync.result);
        assert_eq!(third.config.currency, "£");
        assert_eq!(third.config.habits.len(), 2);
        let settings = "data/settings.toml";
        assert_eq!(
            dir.read(&format!("two/{settings}")),
            dir.read(&format!("three/{settings}"))
        );
        assert!(dir.0.join("three/config.toml").exists());
    }
}
