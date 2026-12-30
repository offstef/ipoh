//! The finder: type a few letters to jump to a screen, habit, note, card,
//! money entry or setting.
//!
//! For something new to be found, give it a `Place`, add its items to
//! `App::findable`, and say in `App::go_to` how it is shown.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::notes::Pane;
use super::settings::{PANELS, Setting};
use super::{App, Tab};
use crate::input::Input;
use crate::money::{Entry, short_amount, signed_amount};
use crate::notes::{file_name, parent};

/// More than anyone would scroll through.
const MOST: usize = 200;

/// Where an item leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Screen(Tab),
    /// By its index in the config.
    Habit(usize),
    Note(String),
    /// A kanban board or a card, by its id.
    Board(String),
    Card(String),
    Entry(Entry),
    /// A savings goal, by its name.
    Goal(String),
    /// Panel and row.
    Setting(usize, usize),
}

#[derive(Clone, Debug)]
pub struct Item {
    /// The Japanese and English word for what it is.
    pub kind: (&'static str, &'static str),
    pub label: String,
    /// More about it, which can be typed as well.
    pub detail: String,
    pub place: Place,
}

/// The open finder, which takes every key.
pub struct Finder {
    pub input: Input,
    /// Everything there is, as it was when the finder opened.
    items: Vec<Item>,
    /// Indices of the items that match, best first.
    found: Vec<usize>,
    pub row: usize,
}

impl Finder {
    fn new(items: Vec<Item>) -> Self {
        let mut finder = Self {
            input: Input::default(),
            items,
            found: Vec::new(),
            row: 0,
        };
        finder.search();
        finder
    }

    pub fn found(&self) -> impl ExactSizeIterator<Item = &Item> {
        self.found.iter().map(|&index| &self.items[index])
    }

    fn search(&mut self) {
        let typed = self.input.text().to_lowercase();
        let words: Vec<_> = typed.split_whitespace().collect();
        let items = self.items.iter().enumerate();
        let mut found: Vec<_> = items
            .filter_map(|(index, item)| Some((score(item, &words)?, index)))
            .collect();
        // Equal ones stay in their order.
        found.sort_by_key(|&(score, _)| score);
        found.truncate(MOST);
        self.found = found.into_iter().map(|(_, index)| index).collect();
        self.row = 0;
    }

    fn move_by(&mut self, down: bool) {
        let count = self.found.len().max(1);
        self.row = (self.row + if down { 1 } else { count - 1 }) % count;
    }
}

/// How far an item is from the typed words, or none if one of them is missing.
fn score(item: &Item, words: &[&str]) -> Option<usize> {
    let label = item.label.to_lowercase();
    let (ja, en) = item.kind;
    let rest = format!("{} {ja} {en}", item.detail).to_lowercase();
    let scores = words.iter().map(|word| word_score(word, &label, &rest));
    let total = scores.sum::<Option<usize>>()?;
    // Of two with the same words, the shorter name is closer.
    Some(if words.is_empty() {
        0
    } else {
        total * 1000 + label.chars().count().min(999)
    })
}

fn word_score(word: &str, label: &str, rest: &str) -> Option<usize> {
    let starts_word = |text: &str| {
        text.match_indices(word).any(|(index, _)| {
            let before = text[..index].chars().next_back();
            before.is_none_or(|character| !character.is_alphanumeric())
        })
    };
    if label.starts_with(word) {
        Some(0)
    } else if starts_word(label) {
        Some(1)
    } else if label.contains(word) {
        Some(2)
    } else if starts_word(rest) {
        Some(3)
    } else if rest.contains(word) {
        Some(4)
    } else {
        // The letters in order with others in between, but not all over.
        let jumps = jumps(word, label)?;
        (jumps <= word.chars().count()).then_some(5 + jumps)
    }
}

/// How much has to be jumped over to find the letters of a word in order, or
/// none if they are not there. Going on at the start of a word is easier than
/// in the middle of one.
fn jumps(word: &str, text: &str) -> Option<usize> {
    let text: Vec<char> = text.chars().collect();
    let jump = |index: usize| {
        let is_start = index == 0 || !text[index - 1].is_alphanumeric();
        if is_start { 1 } else { 3 }
    };
    // The least for the letters so far, with the last one at each place.
    let mut costs: Vec<Option<usize>> = Vec::new();
    for (number, letter) in word.chars().enumerate() {
        let mut least_before = None;
        let next = (0..text.len()).map(|index| {
            let adjacent = index.checked_sub(1).and_then(|index| *costs.get(index)?);
            let cost = if number == 0 {
                Some(jump(index) - 1)
            } else {
                let after_jump = least_before.map(|cost: usize| cost + jump(index));
                [adjacent, after_jump].into_iter().flatten().min()
            };
            least_before = [least_before, adjacent].into_iter().flatten().min();
            cost.filter(|_| text[index] == letter)
        });
        costs = next.collect();
    }
    costs.into_iter().flatten().min()
}

impl App {
    pub(super) fn open_finder(&mut self) {
        self.stop_inserting();
        self.notes.suggestions = None;
        self.keys = Default::default();
        self.set_offset("finder", 0);
        self.finder = Some(Finder::new(self.findable()));
    }

    /// Everything that can be found. Of equally good ones, the first come first.
    fn findable(&self) -> Vec<Item> {
        let mut items = self.findable_screens();
        items.extend(self.findable_habits());
        items.extend(self.findable_notes());
        items.extend(self.findable_boards());
        items.extend(self.findable_goals());
        items.extend(self.findable_settings());
        items.extend(self.findable_entries());
        items
    }

    fn findable_screens(&self) -> Vec<Item> {
        let screens = Tab::ALL.map(|tab| {
            let (ja, en) = tab.labels();
            Item {
                kind: ("画面", "screen"),
                label: format!("{ja} {en}"),
                detail: String::new(),
                place: Place::Screen(tab),
            }
        });
        screens.to_vec()
    }

    fn findable_habits(&self) -> impl Iterator<Item = Item> {
        let habits = self.config.habits.iter().enumerate();
        habits.map(|(index, habit)| Item {
            kind: ("習慣", "habit"),
            label: habit.label(),
            detail: format!("streak {}", self.habit_log.streak_text(habit, self.today)),
            place: Place::Habit(index),
        })
    }

    /// The last ones first, since the names of a journal are dates.
    fn findable_notes(&self) -> impl Iterator<Item = Item> {
        let ids: Vec<_> = self.vault.ids().collect();
        ids.into_iter().rev().map(|id| Item {
            kind: ("筆記", "note"),
            label: file_name(id).to_string(),
            detail: parent(id).to_string(),
            place: Place::Note(id.to_string()),
        })
    }

    /// The boards, and the cards with the column that they are in.
    fn findable_boards(&self) -> Vec<Item> {
        let mut boards = Vec::new();
        let mut cards = Vec::new();
        for workspace in &self.boards.workspaces {
            for board in &workspace.boards {
                boards.push(Item {
                    kind: ("看板", "board"),
                    label: board.name.clone(),
                    detail: workspace.name.clone(),
                    place: Place::Board(board.id.clone()),
                });
                for column in &board.columns {
                    cards.extend(column.cards.iter().map(|card| Item {
                        kind: ("看板", "card"),
                        label: card.title.clone(),
                        detail: format!("{} · {} · {}", workspace.name, board.name, column.name),
                        place: Place::Card(card.id.clone()),
                    }));
                }
            }
        }
        boards.extend(cards);
        boards
    }

    fn findable_goals(&self) -> impl Iterator<Item = Item> {
        self.goals().into_iter().map(|goal| Item {
            kind: ("貯金", "goal"),
            detail: format!(
                "{} / {}",
                short_amount(goal.saved),
                goal.target.map_or("no target".to_string(), short_amount)
            ),
            place: Place::Goal(goal.name.clone()),
            label: goal.name,
        })
    }

    fn findable_settings(&self) -> Vec<Item> {
        let panels = (0..PANELS).flat_map(|panel| {
            let settings = self.settings_in(panel).into_iter().enumerate();
            settings.map(move |(row, setting)| (panel, row, setting))
        });
        // The habits are there already.
        let settings = panels.filter(|(.., setting)| !matches!(setting, Setting::Habit(_)));
        let items = settings.map(|(panel, row, setting)| Item {
            kind: ("設定", "setting"),
            label: setting.key().to_string(),
            detail: self.setting_text(setting),
            place: Place::Setting(panel, row),
        });
        items.collect()
    }

    fn findable_entries(&self) -> impl Iterator<Item = Item> {
        self.ledger.all().into_iter().map(|entry| {
            let amount = signed_amount(entry.cents);
            let (label, category) = if entry.note.is_empty() {
                (&entry.category, "")
            } else {
                (&entry.note, entry.category.as_str())
            };
            Item {
                kind: ("家計", "money"),
                label: label.clone(),
                detail: format!("{category} {amount} {}", entry.date)
                    .trim()
                    .to_string(),
                place: Place::Entry(entry.clone()),
            }
        })
    }

    /// Shows something that was found.
    fn go_to(&mut self, place: Place) {
        self.money.list = None;
        match place {
            Place::Screen(tab) => self.show_tab(tab),
            Place::Habit(index) => {
                self.show_tab(Tab::Habits);
                self.habit = index;
            }
            Place::Note(id) => {
                self.show_tab(Tab::Notes);
                self.select_note(&id);
                self.focus_pane(Pane::Text as usize);
            }
            Place::Entry(entry) => {
                self.show_tab(Tab::Money);
                self.money.search.clear();
                self.money.select(&self.ledger, &entry);
            }
            Place::Board(id) => {
                self.show_tab(Tab::Kanban);
                self.show_found_board(|app| app.show_board_with_id(&id));
            }
            Place::Card(id) => {
                self.show_tab(Tab::Kanban);
                self.show_found_board(|app| app.select_card(&id));
            }
            Place::Goal(name) => {
                self.show_tab(Tab::Money);
                self.show_goal(&name);
            }
            Place::Setting(panel, row) => {
                self.show_tab(Tab::Settings);
                self.select_setting(panel, row);
            }
        }
    }

    pub(super) fn on_finder_key(&mut self, key: KeyEvent) {
        let Some(finder) = &mut self.finder else {
            return;
        };
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.finder = None,
            KeyCode::Enter => {
                let row = finder.row;
                self.choose_found(row);
            }
            KeyCode::Down | KeyCode::Tab => finder.move_by(true),
            KeyCode::Up | KeyCode::BackTab => finder.move_by(false),
            KeyCode::Char('n' | 'j') if control => finder.move_by(true),
            KeyCode::Char('p' | 'k') if control => finder.move_by(false),
            _ => {
                let before = finder.input.text().to_string();
                finder.input.press(key);
                if finder.input.text() != before {
                    finder.search();
                    self.set_offset("finder", 0);
                }
            }
        }
    }

    pub(super) fn choose_found(&mut self, row: usize) {
        let found = self.finder.as_ref();
        let place = found.and_then(|finder| Some(finder.found().nth(row)?.place.clone()));
        if let Some(place) = place {
            self.finder = None;
            self.go_to(place);
        }
    }

    pub(super) fn scroll_finder(&mut self, down: bool) {
        if let Some(finder) = &mut self.finder {
            let last = finder.found.len().saturating_sub(1);
            finder.row = if down {
                (finder.row + 1).min(last)
            } else {
                finder.row.saturating_sub(1)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;
    use crate::money::tests::{add, entry};
    use jiff::civil::date;

    fn finder_app(dir: &TempDir) -> App {
        dir.write("notes/study/computer basics.md", "# Computer basics\n");
        dir.write("notes/journal/2026-12-29.md", "# 2026-12-29\n");
        dir.write("notes/journal/2026-12-30.md", "# 2026-12-30\n");
        let mut app = app(dir);
        for (month, note) in [(11, "Coffee beans"), (12, "Coffee"), (12, "Cinema")] {
            let entry = entry(date(2026, month, 3), -450, "fun", note);
            app.ledger.apply(&add(entry)).unwrap();
        }
        app
    }

    fn found(app: &App) -> Vec<String> {
        let finder = app.finder.as_ref().unwrap();
        finder.found().map(|item| item.label.clone()).collect()
    }

    #[test]
    fn a_few_letters_lead_to_everything() {
        let dir = TempDir::new("finder");
        let mut app = finder_app(&dir);
        for (typed, expected) in [
            ("readin", "読書 reading"),
            ("瞑", "瞑想 meditation"),
            ("cbas", "computer basics"),
            ("basics study", "computer basics"),
            ("12-3", "2026-12-30"),
            ("coffee", "Coffee"),
            ("coffee 11-03", "Coffee beans"),
            ("CURR", "currency"),
            ("graph", "図 GRAPH"),
            ("palette", "palette"),
        ] {
            press(&mut app, "^p");
            type_keys(&mut app, typed);
            assert_eq!(found(&app)[0], expected, "{typed}: {:?}", found(&app));
            type_keys(&mut app, "\x1b");
            assert!(app.finder.is_none());
        }
        let mut find = |typed: &str| {
            press(&mut app, "^p");
            type_keys(&mut app, &format!("{typed}\n"));
            assert!(app.finder.is_none(), "{typed}");
            let open = app.notes.open.as_ref().map(|open| open.id.clone());
            let entry = app.selected_entry().map(|entry| entry.note.clone());
            (app.tab, app.habit, open, entry, app.settings.panel)
        };
        assert_eq!((find("medit").0, find("medit").1), (Tab::Habits, 2));
        let (tab, _, open, ..) = find("computer");
        assert_eq!(
            (tab, open.as_deref()),
            (Tab::Notes, Some("study/computer basics"))
        );
        let (tab, _, _, entry, _) = find("beans");
        assert_eq!((tab, entry.as_deref()), (Tab::Money, Some("Coffee beans")));
        let (tab, .., panel) = find("auto_sync");
        assert_eq!((tab, panel), (Tab::Settings, 3));
        assert_eq!(find("sync screen").0, Tab::Sync);
    }

    #[test]
    fn the_list_moves_and_nothing_is_fine() {
        let dir = TempDir::new("finder-keys");
        let mut app = finder_app(&dir);
        press(&mut app, "^p");
        assert!(found(&app).len() > 20);
        type_keys(&mut app, "coffee");
        assert_eq!(found(&app), ["Coffee", "Coffee beans"]);
        press(&mut app, "^n^n^p");
        assert_eq!(app.finder.as_ref().unwrap().row, 1);
        type_keys(&mut app, " zzz\n");
        assert!(found(&app).is_empty() && app.finder.is_some());
        press(&mut app, "^n^p^u");
        app.on_paste("beans\n");
        assert_eq!(found(&app), ["Coffee beans"]);
        assert!(!app.quit);
    }

    #[test]
    fn it_opens_while_typing_a_note_and_saves_it() {
        let dir = TempDir::new("finder-typing");
        let mut app = finder_app(&dir);
        type_keys(&mut app, "3gttohello");
        press(&mut app, "^p");
        assert!(app.finder.is_some());
        assert!(dir.read("notes/journal/2026-12-30.md").contains("hello"));
        // In a form it is not there, since the letters belong to the form.
        type_keys(&mut app, "\x1b2gta");
        press(&mut app, "^p");
        assert!(app.finder.is_none() && app.form.is_some());
    }

    #[test]
    fn letters_can_be_apart_but_not_far() {
        assert_eq!(jumps("cbas", "computer basics"), Some(1));
        assert_eq!(jumps("cmp", "computer"), Some(3));
        assert_eq!(jumps("cx", "computer"), None);
        assert_eq!(jumps("rr", "r"), None);
        assert_eq!(word_score("cb", "computer basics", ""), Some(6));
        assert_eq!(word_score("cbas", "coffee beans", ""), None);
    }

    #[test]
    fn cards_and_boards_are_found() {
        let dir = TempDir::new("finder-cards");
        let mut app = app(&dir);
        // One on the personal board and one on the work board.
        type_keys(&mut app, "5gtaBuy a plant\n}laFix the search\n{");
        let selected = |app: &App| app.selected_card().map(|card| card.title.clone());
        type_keys(&mut app, "1gt");
        press(&mut app, "^p");
        type_keys(&mut app, "search");
        assert_eq!(found(&app)[0], "Fix the search");
        let detail = app.finder.as_ref().unwrap().found().next().unwrap();
        assert_eq!(detail.detail, "仕事 Work · 課題 Tasks · 進行中 Doing");
        type_keys(&mut app, "\n");
        assert_eq!(app.tab, Tab::Kanban);
        assert_eq!(selected(&app).as_deref(), Some("Fix the search"));

        // An open card is saved and closed first, also while typing in it.
        type_keys(&mut app, "etyped");
        assert!(app.kanban.is_inserting());
        press(&mut app, "^p");
        type_keys(&mut app, "plant\n");
        assert!(app.kanban.open.is_none());
        assert_eq!(selected(&app).as_deref(), Some("Buy a plant"));
        let card = "boards/work/tasks/fix-the-search.md";
        assert!(dir.read(card).contains("typed"));

        // One that is being moved goes back, and the list of boards closes.
        type_keys(&mut app, "ml");
        press(&mut app, "^p");
        type_keys(&mut app, "tasks work\n");
        assert_eq!(
            (app.board_index(), app.kanban.is_carrying()),
            ((1, 0), false)
        );
        type_keys(&mut app, "b");
        press(&mut app, "^p");
        type_keys(&mut app, "tasks personal\n");
        assert_eq!((app.board_index(), app.kanban.arrange), ((0, 0), None));
        assert_eq!(app.board().columns[0].cards.len(), 1);
    }
}
