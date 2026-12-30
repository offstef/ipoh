//! The settings: what they are, their defaults, and reading them.

pub mod file;
pub mod palettes;
pub mod shared;

use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

use ratatui::style::Color;
use serde::Deserialize;

use crate::files;
use crate::money::parse_amount;
use palettes::{COLORS, Palette, built_in, is_built_in};

/// A config file with every default.
const EXAMPLE: &str = include_str!("../config.example.toml");

/// Settings from `config.toml`, which is about this computer, and from
/// `settings.toml` in the data folder, which syncs. Every key is optional.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Folder with the user's text files, a Git repo separate from this code.
    pub data_dir: PathBuf,
    /// Whether to sync when the app opens and closes.
    pub auto_sync: bool,
    /// Whether to show the logo for a moment at the start.
    pub boot_screen: bool,
    /// Whether to make a note about each week that is over.
    pub weekly_review: bool,
    /// Shown before amounts.
    pub currency: String,
    /// Suggested when adding an entry. Others can be typed.
    pub categories: Vec<String>,
    pub habits: Vec<Habit>,
    /// The monthly limits as they are written.
    #[serde(rename = "budgets")]
    pub budget_keys: BTreeMap<String, toml::Value>,
    /// The most to spend in a month, in cents, by category.
    #[serde(skip)]
    pub budgets: BTreeMap<String, i64>,
    #[serde(rename = "theme")]
    pub theme_keys: ThemeKeys,
    /// The user's palettes as they are written, each color by its name.
    #[serde(rename = "palettes")]
    pub palette_keys: BTreeMap<String, BTreeMap<String, Color>>,
    /// The colors in use, from the two above.
    #[serde(skip)]
    pub theme: Theme,
    /// The built-in palettes, then the user's.
    #[serde(skip)]
    pub palettes: Vec<Palette>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Habit {
    /// Identifies the habit in the data files, and is shown on screen.
    pub name: String,
    /// Japanese name, shown before the other one.
    #[serde(default)]
    pub ja: String,
    /// How many days a week are enough, or none for every day.
    #[serde(default)]
    pub goal: Option<u8>,
}

impl Habit {
    pub fn new(name: &str, ja: &str) -> Self {
        Self {
            name: name.to_string(),
            ja: ja.to_string(),
            goal: None,
        }
    }

    /// The goal, if it leaves days to rest.
    pub fn weekly_goal(&self) -> Option<usize> {
        self.goal.filter(|&goal| goal < 7).map(usize::from)
    }

    pub fn label(&self) -> String {
        format!("{} {}", self.ja, self.name)
            .trim_start()
            .to_string()
    }
}

/// The colors of a palette, some of them maybe changed.
#[derive(Clone, Debug)]
pub struct Theme {
    pub palette: Palette,
    pub accent: Color,
    pub background: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    /// Behind days that are not done.
    pub empty: Color,
}

impl Theme {
    /// A color by its name in the config file.
    pub fn color(&self, name: &str) -> Color {
        match name {
            "accent" => self.accent,
            "background" => self.background,
            "text" => self.text,
            "muted" => self.muted,
            "border" => self.border,
            _ => self.empty,
        }
    }

    /// Whether some colors are not those of the palette.
    pub fn is_changed(&self) -> bool {
        self.colors() != self.palette.colors
    }

    /// In the order of `COLORS`.
    pub fn colors(&self) -> [Color; 6] {
        COLORS.map(|name| self.color(name))
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("~/ipoh-data"),
            auto_sync: false,
            boot_screen: true,
            weekly_review: true,
            currency: "€".to_string(),
            categories: ["food", "transport", "rent", "bills", "leisure", "income"]
                .map(String::from)
                .to_vec(),
            habits: vec![
                Habit::new("exercise", "運動"),
                Habit::new("reading", "読書"),
                Habit::new("meditation", "瞑想"),
            ],
            budget_keys: BTreeMap::new(),
            budgets: BTreeMap::new(),
            theme_keys: ThemeKeys::default(),
            palette_keys: BTreeMap::new(),
            theme: Theme::default(),
            palettes: built_in(),
        }
    }
}

impl From<Palette> for Theme {
    fn from(palette: Palette) -> Self {
        let [accent, background, text, muted, border, empty] = palette.colors;
        Self {
            palette,
            accent,
            background,
            text,
            muted,
            border,
            empty,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::from(built_in().swap_remove(0))
    }
}

/// The `[theme]` block as it is written.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeKeys {
    palette: Option<String>,
    accent: Option<Color>,
    background: Option<Color>,
    text: Option<Color>,
    muted: Option<Color>,
    border: Option<Color>,
    empty: Option<Color>,
}

impl ThemeKeys {
    fn theme(&self, palettes: &[Palette]) -> Result<Theme, String> {
        let base = match &self.palette {
            Some(name) => {
                let palette = palettes.iter().find(|palette| palette.name == *name);
                Theme::from(palette.cloned().ok_or_else(|| {
                    let names: Vec<_> = palettes.iter().map(|it| it.name.as_str()).collect();
                    format!("no palette {name:?}, only: {}", names.join(", "))
                })?)
            }
            None => Theme::default(),
        };
        Ok(Theme {
            accent: self.accent.unwrap_or(base.accent),
            background: self.background.unwrap_or(base.background),
            text: self.text.unwrap_or(base.text),
            muted: self.muted.unwrap_or(base.muted),
            border: self.border.unwrap_or(base.border),
            empty: self.empty.unwrap_or(base.empty),
            palette: base.palette,
        })
    }
}

/// Reads one of the user's palettes. Colors it leaves out are the default ones.
fn read_palette(name: &str, keys: &BTreeMap<String, Color>) -> Result<Palette, String> {
    if name.is_empty() || name.trim() != name || name.contains(char::is_control) {
        return Err(format!(
            "palette name {name:?} is empty or has spaces around it"
        ));
    }
    if is_built_in(name) {
        return Err(format!("{name} is a built-in palette, so use another name"));
    }
    if let Some(key) = keys.keys().find(|key| !COLORS.contains(&key.as_str())) {
        let colors = COLORS.join(", ");
        return Err(format!(
            "no color {key:?} in palette {name}, only: {colors}"
        ));
    }
    let default = Theme::default();
    Ok(Palette {
        name: name.to_string(),
        colors: COLORS.map(|color| {
            let own = keys.get(color).copied();
            own.unwrap_or_else(|| default.color(color))
        }),
    })
}

impl Config {
    /// Reads the config file and the settings in the data folder, or uses the
    /// defaults when there are none. Settings in the config file that should
    /// sync, as all were at first, move to the data folder.
    pub fn load(path: &Path) -> Result<Self, String> {
        let at = |path: &Path, error| format!("{}: {error}", path.display());
        let local = files::read(path)?;
        let config = Self::parse(&local).map_err(|error| at(path, error))?;
        let shared_path = config.shared_path();
        let mut shared = files::read(&shared_path)?;
        Self::check_shared(&shared).map_err(|error| at(&shared_path, error))?;
        if let Some((rest, moved)) = shared::split(&local)? {
            let new = if shared.trim().is_empty() {
                moved
            } else {
                let used = shared::used_habits(&config.data_dir);
                shared::add(&moved, &shared, &used)?
            };
            // Some keep the config file where it cannot be changed. Then this
            // happens each time, with the same result.
            let old = path.with_extension("toml.old");
            let _ = files::write(&shared_path, &new)
                .and_then(|()| {
                    if old.exists() {
                        return Ok(());
                    }
                    files::write(&old, &local)
                })
                .and_then(|()| files::write(path, &rest));
            shared = new;
        }
        config.with_shared(&shared)
    }

    pub fn habits_dir(&self) -> PathBuf {
        self.data_dir.join("habits")
    }

    pub fn money_dir(&self) -> PathBuf {
        self.data_dir.join("money")
    }

    pub fn boards_dir(&self) -> PathBuf {
        self.data_dir.join("boards")
    }

    pub fn notes_dir(&self) -> PathBuf {
        self.data_dir.join("notes")
    }

    /// Where the settings that sync are.
    pub fn shared_path(&self) -> PathBuf {
        self.data_dir.join(shared::FILE)
    }

    /// The settings in `text`, with what is about this computer from `self`.
    pub fn with_shared(&self, text: &str) -> Result<Self, String> {
        Self::check_shared(text)?;
        Ok(Self {
            data_dir: self.data_dir.clone(),
            auto_sync: self.auto_sync,
            ..Self::parse(text)?
        })
    }

    /// Finds mistakes in the text of the settings that sync.
    pub fn check_shared(text: &str) -> Result<(), String> {
        let keys: toml::Table = toml::from_str(text).map_err(|error| error.to_string())?;
        if let Some(key) = shared::LOCAL_KEYS
            .iter()
            .find(|&&key| keys.contains_key(key))
        {
            return Err(format!(
                "{key} is only for one computer, so it goes in the config file"
            ));
        }
        Self::parse(text).map(drop).map_err(|error| {
            if error.contains("unknown field") {
                // Another computer may already have a setting that is new.
                format!(
                    "{error}\nif a newer Ipoh wrote this, update this one: {}",
                    last_line(&error)
                )
            } else {
                error
            }
        })
    }

    /// The text of the config file or, if `is_shared`, of the settings that
    /// sync. When there is none, this is its part of the example.
    pub fn text(path: &Path, is_shared: bool) -> Result<String, String> {
        if path.exists() {
            return files::read(path);
        }
        let (local, shared) = shared::split(EXAMPLE)?.unwrap_or_default();
        Ok(if is_shared { shared } else { local })
    }

    /// `$XDG_CONFIG_HOME/ipoh/config.toml`, or `~/.config/ipoh/config.toml`.
    pub fn path() -> Result<PathBuf, String> {
        let folder = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute());
        let folder = match folder {
            Some(folder) => folder,
            None => home()?.join(".config"),
        };
        Ok(folder.join("ipoh/config.toml"))
    }

    /// Creates one of the files from the example, if there is none yet.
    pub fn create(path: &Path, is_shared: bool) -> Result<(), String> {
        if path.exists() {
            return Ok(());
        }
        files::write(path, &Self::text(path, is_shared)?)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        Self::parse_in(text, &home()?)
    }

    fn parse_in(text: &str, home: &Path) -> Result<Self, String> {
        let mut config: Config = toml::from_str(text).map_err(|error| error.to_string())?;
        check_habits(&config.habits)?;
        for (category, limit) in &config.budget_keys {
            let cents = read_budget(limit)
                .ok_or_else(|| format!("the budget for {category:?} is not an amount above 0"))?;
            config.budgets.insert(category.clone(), cents);
        }
        for (name, keys) in &config.palette_keys {
            config.palettes.push(read_palette(name, keys)?);
        }
        config.theme = config.theme_keys.theme(&config.palettes)?;
        if let Ok(rest) = config.data_dir.strip_prefix("~") {
            config.data_dir = home.join(rest);
        }
        Ok(config)
    }
}

/// Errors of the config parser span several lines, and the last says why.
pub fn last_line(error: &str) -> &str {
    error.lines().last().unwrap_or_default()
}

pub fn home() -> Result<PathBuf, String> {
    // The defaults point to the user's data, which tests must never reach.
    if cfg!(test) {
        return Ok(PathBuf::from("/nowhere/home"));
    }
    env::home_dir().ok_or("cannot find your home folder".to_string())
}

/// Reads `400`, `12.5` or `"12.50"` as cents.
fn read_budget(limit: &toml::Value) -> Option<i64> {
    let text = match limit {
        toml::Value::String(text) => text.clone(),
        limit => limit.to_string(),
    };
    // Whole amounts in a float are written as `400.0`.
    parse_amount(&text).filter(|&cents| cents > 0)
}

/// Habit names go into CSV files as they are, one per row.
pub fn check_habits(habits: &[Habit]) -> Result<(), String> {
    for (index, habit) in habits.iter().enumerate() {
        let name = &habit.name;
        if name.is_empty() || name.trim() != name {
            return Err(format!(
                "habit name {name:?} is empty or has spaces around it"
            ));
        }
        if name.contains([',', '"']) || name.contains(char::is_control) {
            return Err(format!(
                "habit name {name:?} cannot have commas, quotes or line breaks"
            ));
        }
        if habit.goal.is_some_and(|goal| !(1..=7).contains(&goal)) {
            return Err(format!(
                "the goal of {name} has to be from 1 to 7 days a week"
            ));
        }
        if habits[..index].iter().any(|other| other.name == *name) {
            return Err(format!("habit name {name:?} is used twice"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Config, String> {
        Config::parse_in(text, Path::new("/home/me"))
    }

    #[test]
    fn empty_config_uses_defaults() {
        let config = parse("").unwrap();
        assert_eq!(config.data_dir, Path::new("/home/me/ipoh-data"));
        assert_eq!(config.theme.accent, Color::Rgb(255, 128, 0));
    }

    #[test]
    fn one_key_can_be_changed_alone() {
        let config = parse("[theme]\naccent = \"#00FF00\"").unwrap();
        assert_eq!(config.theme.accent, Color::Rgb(0, 255, 0));
        assert_eq!(config.theme.text, Color::Rgb(255, 255, 255));
    }

    #[test]
    fn a_palette_can_be_changed_in_part() {
        let theme = parse("[theme]\npalette = \"paper\"\ntext = \"#000000\"")
            .unwrap()
            .theme;
        assert_eq!(theme.palette.name, "paper");
        assert_eq!(theme.text, Color::Rgb(0, 0, 0));
        assert_eq!(theme.accent, theme.palette.colors[0]);
        assert!(theme.is_changed() && !Theme::default().is_changed());
        let error = parse("[theme]\npalette = \"beige\"").unwrap_err();
        assert!(error.contains("sakura"), "{error}");
    }

    #[test]
    fn palettes_can_be_added() {
        let text = "[theme]\npalette = \"my own\"\n[palettes.\"my own\"]\naccent = \"#010203\"";
        let config = parse(text).unwrap();
        assert_eq!(config.theme.accent, Color::Rgb(1, 2, 3));
        assert_eq!(config.theme.text, Theme::default().text);
        assert!(!config.theme.is_changed());
        assert_eq!(config.palettes.last(), Some(&config.theme.palette));
        for (text, reason) in [
            ("[palettes.ice]", "built-in"),
            ("[palettes.\" \"]", "empty"),
            ("[palettes.a]\nacent = \"#010203\"", "acent"),
            ("[palettes.a]\naccent = \"x\"", "accent"),
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn mistakes_are_reported() {
        assert!(parse("data_dri = \"~/x\"").is_err());
        assert!(parse("[theme]\naccent = \"orangeish\"").is_err());
    }

    #[test]
    fn habits_replace_the_defaults() {
        let config =
            parse("[[habits]]\nname = \"gym\"\nja = \"ジム\"\n[[habits]]\nname = \"walk\"");
        let labels: Vec<_> = config.unwrap().habits.iter().map(Habit::label).collect();
        assert_eq!(labels, ["ジム gym", "walk"]);
        let goal = |goal| parse(&format!("[[habits]]\nname = \"gym\"\ngoal = {goal}"));
        assert_eq!(goal("3").unwrap().habits[0].weekly_goal(), Some(3));
        assert_eq!(goal("7").unwrap().habits[0].weekly_goal(), None);
        assert!(goal("0").is_err() && goal("8").is_err() && goal("-1").is_err());
        assert!(parse("habits = []").unwrap().habits.is_empty());
    }

    #[test]
    fn budgets_are_amounts() {
        let text = "[budgets]\nfood = 400\nfun = 12.5\nrent = \"800,05\"\nx = 3.0";
        let budgets = parse(text).unwrap().budgets;
        assert_eq!(
            budgets.into_values().collect::<Vec<_>>(),
            [40_000, 1250, 80_005, 300]
        );
        for limit in ["-4", "0", "true", "\"a lot\"", "1.234", "[]"] {
            let error = parse(&format!("[budgets]\nfood = {limit}")).unwrap_err();
            assert!(error.contains("food"), "{error}");
        }
    }

    #[test]
    fn habit_names_that_would_break_the_data_are_reported() {
        for name in ["", " gym", "a,b", "a\\nb"] {
            assert!(parse(&format!("[[habits]]\nname = \"{name}\"")).is_err());
        }
        assert!(parse("[[habits]]\nname = \"a\"\n[[habits]]\nname = \"a\"").is_err());
    }

    #[test]
    fn example_file_matches_the_defaults() {
        let mut example = parse(include_str!("../config.example.toml")).unwrap();
        // Written out in the example, so that it is easy to change.
        assert_eq!(example.theme_keys.palette.take().unwrap(), "orange");
        assert_eq!(format!("{example:?}"), format!("{:?}", parse("").unwrap()));
    }

    #[test]
    fn settings_move_to_the_data_folder_once() {
        let dir = crate::files::tests::TempDir::new("config-move");
        let path = dir.0.join("config.toml");
        let data = format!("data_dir = \"{}/data\"\n", dir.0.display());
        let old = format!(
            "{data}auto_sync = true\ncurrency = \"$\" # dollars\n[[habits]]\nname = \"gym\"\n"
        );
        dir.write("config.toml", &old);
        let config = Config::load(&path).unwrap();
        assert!(config.auto_sync && config.currency == "$");
        assert_eq!(config.habits, [Habit::new("gym", "")]);
        let settings = "currency = \"$\" # dollars\n[[habits]]\nname = \"gym\"\n";
        assert_eq!(dir.read("data/settings.toml"), settings);
        assert_eq!(dir.read("config.toml.old"), old);
        let rest = dir.read("config.toml");
        assert!(rest.contains(&data) && !rest.contains("currency"), "{rest}");
        assert!(Config::load(&path).unwrap().auto_sync);
        assert_eq!(dir.read("config.toml"), rest);

        // One that is written there later joins the others.
        dir.write("config.toml", &format!("{rest}[budgets]\nfood = 4\n"));
        let config = Config::load(&path).unwrap();
        assert_eq!((config.budgets["food"], config.habits.len()), (400, 1));
        assert_eq!(dir.read("config.toml"), rest);
        assert_eq!(dir.read("config.toml.old"), old);
        assert!(dir.read("data/settings.toml").starts_with(settings));

        for (text, reason) in [("auto_sync = true", "one computer"), ("new = 1", "newer")] {
            dir.write("data/settings.toml", text);
            let error = Config::load(&path).unwrap_err();
            assert!(
                error.contains("settings.toml") && error.contains(reason),
                "{error}"
            );
        }
    }

    #[test]
    fn a_missing_config_creates_nothing() {
        let dir = crate::files::tests::TempDir::new("config-none");
        assert!(Config::load(&dir.0.join("config.toml")).is_ok());
        assert!(!dir.0.exists());
    }

    #[test]
    fn a_config_that_cannot_change_still_works() {
        let dir = crate::files::tests::TempDir::new("config-fixed");
        let text = format!("data_dir = {:?}\ncurrency = \"$\"\n", dir.0.join("data"));
        dir.write("fixed/config.toml", &text);
        // In the way of saving there, also for root, which can write anywhere.
        std::fs::create_dir_all(dir.0.join("fixed/.config.toml.old.tmp")).unwrap();
        for _ in 0..2 {
            let config = Config::load(&dir.0.join("fixed/config.toml")).unwrap();
            assert_eq!(config.currency, "$");
        }
        assert_eq!(dir.read("fixed/config.toml"), text);
        assert_eq!(dir.read("data/settings.toml"), "currency = \"$\"\n");
    }
}
