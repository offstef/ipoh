//! The state of the open app, and which part of it each key goes to.

pub mod day;
pub mod finder;
pub mod graph;
mod habits;
pub mod kanban;
pub mod money;
pub mod mouse;
pub mod notes;
pub mod prompt;
pub mod review;
pub mod settings;
pub mod setup;
pub mod stats;
pub mod suggest;
pub mod sync;

use std::cell::RefCell;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use jiff::{ZonedDateTime, civil::Date};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers, MouseEventKind};

use crate::boards::Boards;
use crate::config::Config;
use crate::editor::Outcome;
use crate::habits::HabitLog;
use crate::keys::{Action, Command, Keys};
use crate::money::Ledger;
use crate::notes::Vault;
use crate::ui;

use finder::Finder;
use graph::GraphView;
use kanban::KanbanView;
use money::MoneyView;
use money::form::Form;
use mouse::Hits;
use notes::{NotesView, Pane};
use prompt::Prompt;
use settings::SettingsView;
use settings::palettes::Picker;
use setup::Setup;
use stats::StatsView;
use sync::SyncView;

/// How long the boot screen stays.
const BOOT_TIME: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Habits,
    Money,
    Notes,
    Graph,
    Kanban,
    Stats,
    Settings,
    Sync,
}

impl Tab {
    pub const ALL: [Tab; 8] = [
        Tab::Habits,
        Tab::Money,
        Tab::Notes,
        Tab::Graph,
        Tab::Kanban,
        Tab::Stats,
        Tab::Settings,
        Tab::Sync,
    ];

    /// The Japanese and English labels.
    pub fn labels(self) -> (&'static str, &'static str) {
        match self {
            Tab::Habits => ("習慣", "HABITS"),
            Tab::Money => ("家計", "MONEY"),
            Tab::Notes => ("筆記", "NOTES"),
            Tab::Graph => ("図", "GRAPH"),
            Tab::Kanban => ("看板", "KANBAN"),
            Tab::Stats => ("統計", "STATS"),
            Tab::Settings => ("設定", "SETTINGS"),
            Tab::Sync => ("同期", "SYNC"),
        }
    }
}

pub struct App {
    pub config: Config,
    pub config_path: PathBuf,
    pub tab: Tab,
    pub today: Date,
    pub habit_log: HabitLog,
    /// Index of the selected habit in the config.
    pub habit: usize,
    /// The selected day, never after today. Its month is the one on screen.
    pub selected: Date,
    pub ledger: Ledger,
    pub money: MoneyView,
    /// The open entry form, which takes every key.
    pub form: Option<Form>,
    pub prompt: Option<Prompt>,
    pub picker: Option<Picker>,
    pub finder: Option<Finder>,
    /// The list of keys is open over the screen.
    pub help: bool,
    pub vault: Vault,
    pub notes: NotesView,
    /// The week that was checked for a review.
    reviewed: Option<Date>,
    pub graph: GraphView,
    pub boards: Boards,
    pub kanban: KanbanView,
    pub stats: StatsView,
    pub sync: SyncView,
    pub settings: SettingsView,
    /// Where things were drawn, for the mouse.
    pub hits: RefCell<Hits>,
    /// The welcome is open instead of the screens.
    pub setup: Option<Setup>,
    /// The boot screen is still showing.
    pub booting: bool,
    /// Open the file of the selected setting in an editor before drawing again.
    edit_config: bool,
    /// An error or result to show until the next key.
    pub message: Option<String>,
    pub keys: Keys,
    quit: bool,
}

impl App {
    /// Reads the data files.
    pub fn load(config: Config, config_path: PathBuf) -> Result<Self, String> {
        let habit_log = HabitLog::load(config.habits_dir())?;
        let today = ZonedDateTime::now().date();
        let ledger = Ledger::load(config.money_dir(), today)?;
        let vault = Vault::load(config.notes_dir())?;
        let boards = Boards::load(config.boards_dir())?;
        Ok(Self {
            booting: config.boot_screen,
            setup: None,
            edit_config: false,
            sync: SyncView::default(),
            settings: SettingsView::default(),
            hits: RefCell::default(),
            config_path,
            stats: StatsView {
                year: today.year(),
                habit: None,
            },
            config,
            tab: Tab::Habits,
            today,
            habit_log,
            habit: 0,
            selected: today,
            ledger,
            money: MoneyView::new(today),
            form: None,
            prompt: None,
            picker: None,
            finder: None,
            help: false,
            vault,
            notes: NotesView::new(),
            reviewed: None,
            graph: GraphView::default(),
            boards,
            kanban: KanbanView::default(),
            message: None,
            keys: Keys::default(),
            quit: false,
        })
    }

    /// Runs until the user quits, and returns the config as it is then.
    pub fn run(mut self, terminal: &mut DefaultTerminal) -> io::Result<Config> {
        if self.config.auto_sync {
            self.start_sync();
        }
        if self.booting {
            terminal.draw(|frame| ui::draw(frame, &self))?;
            // The key or click that skips the boot screen does nothing else.
            next_event(BOOT_TIME)?;
            self.booting = false;
        }
        while !self.quit {
            // Refreshed each pass so the date rolls over at midnight.
            self.set_today(ZonedDateTime::now().date());
            self.check_review();
            terminal.draw(|frame| ui::draw(frame, &self))?;

            self.continue_sync();
            self.continue_setup();
            let wait = if self.sync.is_running() {
                Duration::from_millis(100)
            } else {
                Duration::from_secs(30)
            };
            match next_event(wait)? {
                // Nobody is typing, so keep what is in the editor.
                None => {
                    self.save_text();
                }
                Some(Event::Key(key)) => self.on_key(key),
                Some(Event::Mouse(event)) => self.on_mouse(event),
                Some(Event::Paste(text)) => self.on_paste(&text),
                Some(_) => {}
            }
            if std::mem::take(&mut self.edit_config) {
                self.open_config(terminal)?;
            }
        }
        Ok(self.config)
    }

    fn set_today(&mut self, today: Date) {
        // Stay on today at midnight, unless another day was selected.
        if self.selected == self.today || self.selected > today {
            self.selected = today;
        }
        if self.money.month == self.today.first_of_month() {
            self.money.month = today.first_of_month();
        }
        self.today = today;
        self.ledger.set_today(today);
    }

    fn on_key(&mut self, key: KeyEvent) {
        let had_message = self.message.take().is_some();
        self.forget_drag();
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            // A second time quits even if the note cannot be saved.
            self.quit = self.save_text() || had_message;
        } else if self.help {
            self.on_help_key(key);
        } else if self.finder.is_some() {
            self.on_finder_key(key);
        } else if self.picker.is_some() {
            self.on_picker_key(key);
        } else if let Some(form) = self.form.take() {
            self.on_form_key(form, key);
        } else if let Some(prompt) = self.prompt.take() {
            self.on_prompt_key(prompt, key);
        } else if self.setup.is_some() {
            self.on_setup_key(key);
        } else if is_finder_key(key) && self.notes.suggestions.is_none() {
            self.open_finder();
        } else if let Some(list) = self.money.list {
            self.on_money_list_key(list, key);
        } else if self.is_carrying_here() {
            self.on_carry_key(key);
        } else if let Some(row) = self.kanban.arrange {
            self.on_arrange_key(row, key);
        } else if key.code == KeyCode::Esc && self.tab == Tab::Money {
            self.keys = Keys::default();
            self.money.search.clear();
        } else if let Some(command) = self.command_for(key) {
            self.run_command(command);
        }
    }

    /// Pasted text goes where typed text would, but works no commands.
    fn on_paste(&mut self, text: &str) {
        if self.help || self.picker.is_some() {
            return;
        }
        if self.form.is_some() || self.prompt.is_some() || self.finder.is_some() {
            for character in text.trim_end().chars() {
                let character = if character.is_control() {
                    ' '
                } else {
                    character
                };
                self.on_key(KeyCode::Char(character).into());
            }
        } else if self.tab == Tab::Notes
            && self.notes.pane == Pane::Text
            && let Some(open) = &mut self.notes.open
        {
            open.editor.paste_text(text);
            self.notes.suggestions = None;
            if !self.notes.is_inserting() {
                self.save_note();
            }
        } else if self.tab == Tab::Kanban
            && let Some(open) = &mut self.kanban.open
        {
            open.editor.paste_text(text);
            if !self.kanban.is_inserting() {
                self.save_card();
            }
        }
    }

    /// Gives the key to the note editor first, if it is in use.
    fn command_for(&mut self, key: KeyEvent) -> Option<Command> {
        if self.tab == Tab::Kanban && self.kanban.open.is_some() && self.keys.pending().is_empty() {
            return self.on_card_key(key);
        }
        if self.tab == Tab::Notes
            && self.notes.pane == Pane::Text
            && self.keys.pending().is_empty()
            && self.notes.open.is_some()
        {
            self.notes.clicked = None;
            if self.on_suggestion_key(key) {
                return None;
            }
            let open = self.notes.open.as_mut()?;
            match open.editor.press(key) {
                Outcome::Done => {
                    if !self.notes.is_inserting() {
                        self.save_note();
                    }
                    self.update_suggestions(key);
                    return None;
                }
                Outcome::Command(command) => return Some(command),
                Outcome::Pass => {}
            }
        }
        self.keys.press(key)
    }

    fn run_command(&mut self, command: Command) {
        match command.action {
            Action::Quit => self.quit = self.save_text(),
            Action::Help => self.open_help(),
            Action::NextTab => self.next_tab(command.count),
            Action::PreviousTab => self.previous_tab(command.times()),
            Action::TabAfter => {
                let index = self.tab as usize + command.times() as usize;
                self.show_tab(Tab::ALL[index % Tab::ALL.len()]);
            }
            _ => match self.tab {
                Tab::Habits => self.on_habit_command(command),
                Tab::Money => self.on_money_command(command),
                Tab::Notes => self.on_notes_command(command),
                Tab::Graph => self.on_graph_command(command),
                Tab::Kanban => self.on_kanban_command(command),
                Tab::Stats => self.on_stats_command(command),
                Tab::Settings => self.on_settings_command(command),
                Tab::Sync => self.on_sync_command(command),
            },
        }
    }

    fn open_help(&mut self) {
        self.help = true;
        self.set_offset("help", 0);
    }

    fn on_help_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Esc | KeyCode::Char('q' | '?')) {
            self.keys = Keys::default();
            self.help = false;
        } else if let Some(command) = self.keys.press(key) {
            self.scroll_help(command);
        }
    }

    /// Drawing stops at the last line.
    fn scroll_help(&mut self, command: Command) {
        let line = self.offset("help");
        if let Some(line) = command.move_in_list(line, usize::MAX) {
            self.set_offset("help", line);
        }
    }

    /// As in Vim, `3gt` goes to the third tab, not three tabs ahead.
    fn next_tab(&mut self, number: Option<u32>) {
        let index = match number {
            Some(number) => number as usize - 1,
            None => (self.tab as usize + 1) % Tab::ALL.len(),
        };
        if let Some(&tab) = Tab::ALL.get(index) {
            self.show_tab(tab);
        }
    }

    fn previous_tab(&mut self, times: u32) {
        let tabs = Tab::ALL.len();
        self.show_tab(Tab::ALL[(self.tab as usize + tabs - times as usize % tabs) % tabs]);
    }

    /// Saves the open note and the open card. Returns false if that failed.
    fn save_text(&mut self) -> bool {
        self.save_note() && self.save_card()
    }

    fn show_tab(&mut self, tab: Tab) {
        self.save_text();
        self.kanban.carry = None;
        self.tab = tab;
        if tab == Tab::Kanban {
            self.refresh_boards();
        }
        if matches!(tab, Tab::Notes | Tab::Graph) {
            self.refresh_notes();
        }
        if tab == Tab::Graph {
            self.refresh_graph();
        }
        if tab == Tab::Sync {
            self.refresh_sync();
        }
    }
}

/// `ctrl-p`, as in many editors.
fn is_finder_key(key: KeyEvent) -> bool {
    key.code == KeyCode::Char('p') && key.modifiers.contains(KeyModifiers::CONTROL)
}

/// The match that `n` or `N` goes to, starting over after the last one. `before`
/// is how many matches are before the current place, and `after` is the index of
/// the first one after it.
fn match_index(
    count: usize,
    (before, after): (usize, usize),
    times: usize,
    forward: bool,
) -> usize {
    let steps = (times - 1) % count;
    if forward {
        (after + steps) % count
    } else {
        (before + 2 * count - 1 - steps) % count
    }
}

/// Waits for a key, a click or the wheel. A terminal also reports each move of
/// the mouse with no button held, and those are not worth drawing for.
fn next_event(wait: Duration) -> io::Result<Option<Event>> {
    let end = Instant::now() + wait;
    while event::poll(end.saturating_duration_since(Instant::now()))? {
        match event::read()? {
            Event::Key(key) if !key.is_press() => {}
            Event::Mouse(mouse)
                if !matches!(
                    mouse.kind,
                    MouseEventKind::Down(_)
                        | MouseEventKind::Drag(_)
                        | MouseEventKind::Up(_)
                        | MouseEventKind::ScrollUp
                        | MouseEventKind::ScrollDown
                ) => {}
            event => return Ok(Some(event)),
        }
    }
    Ok(None)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::files::tests::TempDir;
    use crate::keys::key_for;
    use crate::keys::tests::events;
    use jiff::civil::date;

    pub fn app(dir: &TempDir) -> App {
        let config = Config {
            data_dir: dir.0.clone(),
            ..Config::default()
        };
        let mut app = App::load(config, dir.0.join("config.toml")).unwrap();
        app.today = date(2026, 12, 30);
        app.selected = app.today;
        app.ledger.set_today(app.today);
        app.money = MoneyView::new(app.today);
        app.stats.year = 2026;
        app.booting = false;
        app
    }

    pub fn press(app: &mut App, keys: &str) {
        for key in events(keys) {
            app.on_key(key);
        }
    }

    /// Types keys: `\x1b` is escape, `\n` is enter and `\t` is tab.
    pub fn type_keys(app: &mut App, text: &str) {
        for key in text.chars() {
            app.on_key(key_for(key));
        }
    }

    #[test]
    fn keys_switch_tabs_and_quit() {
        let mut app = app(&TempDir::new("tabs"));
        for (number, tab) in (1..).zip(Tab::ALL) {
            press(&mut app, &format!("{number}gt"));
            assert_eq!(app.tab, tab);
        }
        press(&mut app, "gt");
        assert_eq!(app.tab, Tab::Habits);
        press(&mut app, "gT");
        assert_eq!(app.tab, Tab::Sync);
        press(&mut app, "2gT");
        assert_eq!(app.tab, Tab::Stats);
        press(&mut app, "2HL3L");
        assert_eq!(app.tab, Tab::Sync);
        press(&mut app, "LH2H");
        assert_eq!(app.tab, Tab::Stats);
        press(&mut app, "9gt0gt");
        assert_eq!(app.tab, Tab::Settings);
        assert!(!app.quit);
        app.on_key(KeyCode::Char('q').into());
        assert!(app.quit);
    }

    #[test]
    fn pasting_types_but_runs_nothing() {
        let dir = TempDir::new("paste");
        let mut app = app(&dir);
        app.on_paste("q ");
        assert!(!app.quit && !app.habit_log.is_done("exercise", app.today));
        type_keys(&mut app, "3gta");
        app.on_paste("pasted\n");
        type_keys(&mut app, "\n");
        app.on_paste("- (a\n- b");
        type_keys(&mut app, "\x1b");
        assert_eq!(dir.read("notes/pasted.md"), "# pasted\n- (a\n- b\n");
    }

    #[test]
    fn midnight_moves_the_selection_only_from_today() {
        let mut app = app(&TempDir::new("midnight"));
        app.set_today(date(2026, 12, 31));
        assert_eq!(app.selected, date(2026, 12, 31));
        press(&mut app, "h");
        app.set_today(date(2027, 1, 1));
        assert_eq!(app.selected, date(2026, 12, 30));
    }
}
