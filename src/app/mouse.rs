//! What the mouse does. Drawing notes down where things are, and a click or the
//! wheel looks up what is under the pointer.

use std::collections::HashMap;

use jiff::ToSpan;
use jiff::civil::Date;
use ratatui::crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use super::money::form::Field;
use super::money::lists::ListKind;
use super::notes::Pane;
use super::{App, Tab};
use crate::editor::Mode;
use crate::keys::{Action, Command, key_for};

/// Something that can be clicked.
#[derive(Clone, Copy, Debug)]
pub enum Click {
    Tab(Tab),
    /// A hint, which presses these keys.
    Keys(&'static str),
    Habit(usize),
    Day(usize, Date),
    Entry(usize),
    Field(Field),
    /// A row of the list over the money screen.
    Listed(usize),
    /// A box of the notes screen.
    Pane(Pane),
    /// A row of the note tree.
    Tree(usize),
    /// The text of the note, drawn in this area.
    Text(Rect),
    /// A row of what the editor suggests.
    Suggestion(usize),
    Backlink(usize),
    /// A line of the day next to a note.
    DayRow(usize),
    Node(usize),
    StatsHabit(usize),
    /// Panel and row.
    Setting(usize, usize),
    /// A row of the list of palettes.
    Palette(usize),
    Change(usize),
    /// A line of the finder.
    Found(usize),
    /// A line of the welcome: its box, or none on the first page, and row.
    Setup(Option<usize>, usize),
    /// A column of a board and a card in it, as they are on screen.
    Card(usize, usize),
    Column(usize),
    /// The text of the open card, drawn in this area.
    CardText(Rect),
    Workspace(usize),
    Board(usize),
    /// A row of the list of boards.
    Arranged(usize),
    /// The row of months, or one of them.
    Months,
    Month(i8),
}

/// What the last drawing put where.
#[derive(Default)]
pub struct Hits {
    clicks: Vec<(Rect, Click)>,
    /// First visible row of each list, so that lists do not jump.
    offsets: HashMap<&'static str, usize>,
}

impl App {
    pub fn forget_hits(&self) {
        self.hits.borrow_mut().clicks.clear();
    }

    /// Notes what an area does when clicked. Later ones lie on top.
    pub fn on_click(&self, area: Rect, click: Click) {
        self.hits.borrow_mut().clicks.push((area, click));
    }

    pub fn offset(&self, list: &'static str) -> usize {
        let hits = self.hits.borrow();
        hits.offsets.get(list).copied().unwrap_or(0)
    }

    pub fn set_offset(&self, list: &'static str, offset: usize) {
        self.hits.borrow_mut().offsets.insert(list, offset);
    }

    pub(super) fn on_mouse(&mut self, event: MouseEvent) {
        let position = Position::new(event.column, event.row);
        let hits = self.hits.borrow();
        let mut under = hits.clicks.iter().rev();
        let click = under.find(|(area, _)| area.contains(position));
        let under = click.copied();
        let click = click.map(|(_, click)| *click);
        drop(hits);
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.message = None;
                self.keys = Default::default();
                self.forget_drag();
                if self.help {
                    self.help = false;
                } else if let Some(click) = click {
                    self.click(click, position);
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => match under {
                Some((area, Click::Card(column, row))) => {
                    let is_after = position.y >= area.y + area.height / 2;
                    self.drag_card_to(column, Some((row, is_after)));
                }
                Some((_, Click::Column(column))) => self.drag_card_to(column, None),
                _ => {}
            },
            MouseEventKind::Up(MouseButton::Left) => self.release_card(),
            MouseEventKind::ScrollUp => self.scroll(click, Action::Up),
            MouseEventKind::ScrollDown => self.scroll(click, Action::Down),
            _ => {}
        }
    }

    /// A click selects. Another one on the same thing opens or changes it.
    fn click(&mut self, click: Click, position: Position) {
        if let Click::Keys(keys) = click {
            for key in keys.chars() {
                self.on_key(key_for(key));
            }
            return;
        }
        if self.finder.is_some() {
            if let Click::Found(row) = click {
                self.choose_found(row);
            }
            return;
        }
        if let Some(picker) = &self.picker {
            if let Click::Palette(row) = click {
                if picker.row == row {
                    self.close_picker(true);
                } else {
                    self.preview_palette(row);
                }
            }
            return;
        }
        if let Some(form) = &mut self.form {
            if let Click::Field(field) = click {
                form.focus = field;
            }
            return;
        }
        if self.prompt.is_some() {
            return;
        }
        if self.setup.is_some() {
            if let Click::Setup(panel, row) = click {
                self.click_setup(panel, row);
            }
            return;
        }
        if let Some(list) = self.money.list {
            if let Click::Listed(row) = click {
                self.select_in_list(row);
                if list.row == row {
                    let action = match list.kind {
                        ListKind::Goals => Action::Open,
                        _ => Action::Edit,
                    };
                    self.on_money_list_command(list, action.into());
                }
            }
            return;
        }
        if self.tab == Tab::Kanban && self.click_over_board(click, position) {
            return;
        }
        if let Click::Suggestion(row) = click {
            return self.accept_suggestion(Some(row));
        }
        self.notes.suggestions = None;
        if !matches!(click, Click::Text(_)) {
            self.stop_inserting();
        }
        match click {
            // These belong to what is open over the screen.
            Click::Keys(_)
            | Click::Suggestion(_)
            | Click::Field(_)
            | Click::Listed(_)
            | Click::Palette(_)
            | Click::Setup(..)
            | Click::Found(_)
            | Click::CardText(_)
            | Click::Arranged(_)
            | Click::Months => {}
            Click::Card(column, row) => self.press_card((column, row)),
            Click::Column(column) => self.press_column(column),
            Click::Workspace(index) => self.show_workspace(index),
            Click::Board(index) => self.show_board((self.board_index().0, index)),
            Click::Month(month) => self.select_month(month),
            Click::Tab(tab) => self.show_tab(tab),
            Click::Habit(habit) => self.habit = habit,
            Click::Day(habit, day) => {
                if (self.habit, self.selected) == (habit, day) {
                    self.toggle_selected();
                }
                (self.habit, self.selected) = (habit, day);
            }
            Click::Entry(row) => {
                if self.money.row == row {
                    self.run_command(Action::Edit.into());
                }
                self.money.row = row;
            }
            Click::Pane(pane) => self.focus_pane(pane as usize),
            Click::Tree(row) => {
                let was_selected = self.notes.pane == Pane::Tree && self.notes.row == row;
                self.notes.pane = Pane::Tree;
                self.select_row(row);
                let rows = self.vault.tree(&self.notes.closed);
                let is_folder = rows.get(row).is_some_and(|row| row.open.is_some());
                if was_selected || is_folder {
                    self.run_command(Action::Open.into());
                }
            }
            Click::Text(area) => self.click_text(area, position),
            Click::Backlink(row) => {
                self.notes.pane = Pane::Backlinks;
                self.notes.link = row;
                self.run_command(Action::Open.into());
            }
            Click::DayRow(row) => {
                let was_selected = self.notes.pane == Pane::Day && self.notes.day_row == row;
                self.notes.pane = Pane::Day;
                self.click_day_row(row, was_selected);
            }
            Click::Node(node) => {
                if self.graph.selected == node {
                    self.run_command(Action::Open.into());
                }
                self.graph.selected = node;
            }
            Click::StatsHabit(habit) => {
                let shown = self.stats.habit == Some(habit);
                self.stats.habit = (!shown).then_some(habit);
            }
            Click::Setting(panel, row) => {
                let selected = (self.settings.panel, self.settings.rows[panel]);
                self.select_setting(panel, row);
                if selected == (panel, row) {
                    self.run_command(Action::Edit.into());
                }
            }
            Click::Change(row) => self.select_change(row),
        }
    }

    /// Clicks while a card or the list of boards is open. Returns false if the
    /// click is for the screen behind.
    fn click_over_board(&mut self, click: Click, position: Position) -> bool {
        if self.kanban.open.is_some() {
            match click {
                Click::CardText(area) => self.click_card_text(area, position),
                Click::Tab(_) => return false,
                _ => self.close_card(),
            }
            return true;
        }
        if let Some(row) = self.kanban.arrange {
            match click {
                Click::Arranged(clicked) if clicked == row => {
                    self.on_arrange_command(row, Action::Open.into());
                }
                Click::Arranged(clicked) => self.kanban.arrange = Some(clicked),
                _ => {}
            }
            return true;
        }
        false
    }

    /// Shows a month of the selected year, on the same day if it has one.
    fn select_month(&mut self, month: i8) {
        if self.tab == Tab::Money {
            self.move_month(i64::from(month - self.money.month.month()).months());
        } else {
            self.move_selected(i64::from(month - self.selected.month()).months());
        }
    }

    /// Leaves insert or visual mode, and saves.
    pub(super) fn stop_inserting(&mut self) {
        if let Some(open) = &mut self.notes.open
            && open.editor.mode != Mode::Normal
        {
            open.editor.press(KeyCode::Esc.into());
            self.save_note();
        }
        if let Some(open) = &mut self.kanban.open
            && open.editor.mode != Mode::Normal
        {
            open.editor.press(KeyCode::Esc.into());
            self.save_card();
        }
    }

    /// A click on a checkbox checks it, and a second one on a link follows it.
    fn click_text(&mut self, area: Rect, position: Position) {
        let was_focused = self.notes.pane == Pane::Text;
        let again = self.notes.clicked.replace(position) == Some(position);
        let on_link = was_focused && self.link_at_cursor(false).is_some();
        let Some(open) = &mut self.notes.open else {
            return;
        };
        let editor = &mut open.editor;
        let x = usize::from(position.x - area.x);
        let y = usize::from(position.y - area.y);
        let (target, is_box) = editor.at(x, y);
        if matches!(editor.mode, Mode::Visual { .. }) {
            editor.press(KeyCode::Esc.into());
        }
        let is_typing = editor.mode == Mode::Insert;
        if is_box {
            editor.toggle_checkbox(target.0);
            if !is_typing {
                self.save_note();
            }
        } else if again && on_link && !is_typing {
            self.notes.clicked = None;
            return self.follow_link();
        } else {
            editor.click(target);
        }
        self.focus_pane(Pane::Text as usize);
    }

    /// The wheel moves like `j` and `k`, scrolls a note, or zooms the graph.
    fn scroll(&mut self, under: Option<Click>, action: Action) {
        if self.help {
            return self.scroll_help(action.into());
        }
        if self.finder.is_some() {
            return self.scroll_finder(action == Action::Down);
        }
        if let Some(picker) = &self.picker {
            let row = match action {
                Action::Up => picker.row.saturating_sub(1),
                _ => picker.row + 1,
            };
            return self.preview_palette(row);
        }
        if self.form.is_some() || self.prompt.is_some() {
            return;
        }
        let command = Command::from(action);
        if self.setup.is_some() {
            return self.on_setup_command(command);
        }
        if let Some(list) = self.money.list {
            return self.on_money_list_command(list, command);
        }
        if let (Some(Click::Suggestion(_)), Some(suggestions)) =
            (under, &mut self.notes.suggestions)
        {
            let last = suggestions.items.len() - 1;
            suggestions.row = match action {
                Action::Up => suggestions.row.saturating_sub(1),
                _ => (suggestions.row + 1).min(last),
            };
            return;
        }
        if self.tab == Tab::Kanban {
            return self.scroll_board(under, command);
        }
        match (self.tab, under) {
            (Tab::Notes, Some(Click::Text(_) | Click::Pane(Pane::Text))) => {
                if let Some(open) = &mut self.notes.open {
                    open.editor
                        .scroll(if action == Action::Up { -3 } else { 3 });
                }
            }
            // Moving in the tree opens notes, which must not end the typing.
            (Tab::Notes, _) if self.notes.is_inserting() => {}
            (Tab::Notes, Some(Click::Tree(_) | Click::Pane(Pane::Tree))) => {
                self.notes.pane = Pane::Tree;
                self.run_command(command);
            }
            (Tab::Notes, Some(Click::DayRow(_) | Click::Pane(Pane::Day))) => {
                self.notes.pane = Pane::Day;
                self.run_command(command);
            }
            (Tab::Graph, _) => self.run_command(match action {
                Action::Up => Action::ZoomIn.into(),
                _ => Action::ZoomOut.into(),
            }),
            (Tab::Settings, Some(Click::Setting(panel, _))) => {
                self.settings.panel = panel;
                self.run_command(command);
            }
            (Tab::Habits | Tab::Money, Some(Click::Months | Click::Month(_))) => {
                self.run_command(match action {
                    Action::Up => Action::PreviousBlock.into(),
                    _ => Action::NextBlock.into(),
                });
            }
            (Tab::Habits | Tab::Money | Tab::Sync, _) => self.run_command(command),
            _ => {}
        }
    }

    /// The wheel goes through the cards of the column under the pointer, or
    /// through the boards.
    fn scroll_board(&mut self, under: Option<Click>, command: Command) {
        let is_up = command.action == Action::Up;
        if let Some(open) = &mut self.kanban.open {
            return open.editor.scroll(if is_up { -3 } else { 3 });
        }
        if let Some(row) = self.kanban.arrange {
            return self.on_arrange_command(row, command);
        }
        if self.kanban.carry.is_some() {
            return self.on_carry_command(command);
        }
        let command = match under {
            Some(Click::Card(column, _) | Click::Column(column)) => {
                if self.kanban.column != column {
                    return self.press_column(column);
                }
                command
            }
            Some(Click::Board(_)) if is_up => Action::Previous.into(),
            Some(Click::Board(_)) => Action::SearchNext.into(),
            Some(Click::Workspace(_)) if is_up => Action::PreviousBlock.into(),
            Some(Click::Workspace(_)) => Action::NextBlock.into(),
            _ => return,
        };
        self.run_command(command);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyModifiers;
    use ratatui::{Terminal, backend::TestBackend};

    use super::*;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;
    use crate::money::tests::{add, entry};
    use jiff::civil::date;

    /// Draws the app, and finds a text on the screen.
    fn find(app: &App, text: &str) -> Position {
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        terminal.draw(|frame| crate::ui::draw(frame, app)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        for y in 0..32 {
            for x in 0..120 {
                let rest = (x..120).map(|x| buffer[(x, y)].symbol());
                if rest.collect::<String>().starts_with(text) {
                    return Position::new(x, y);
                }
            }
        }
        panic!("{text} is not on the screen");
    }

    fn mouse(app: &mut App, kind: MouseEventKind, position: Position) {
        app.on_mouse(MouseEvent {
            kind,
            column: position.x,
            row: position.y,
            modifiers: KeyModifiers::NONE,
        });
    }

    fn click(app: &mut App, text: &str) {
        let position = find(app, text);
        mouse(app, MouseEventKind::Down(MouseButton::Left), position);
    }

    fn scroll_down(app: &mut App, text: &str) {
        let position = find(app, text);
        mouse(app, MouseEventKind::ScrollDown, position);
    }

    #[test]
    fn tabs_days_and_hints() {
        let dir = TempDir::new("mouse");
        let mut app = app(&dir);
        click(&mut app, "22");
        let day = date(2026, 12, 22);
        assert_eq!((app.habit, app.selected), (0, day));
        assert!(!app.habit_log.is_done("exercise", day));
        click(&mut app, "22");
        assert!(app.habit_log.is_done("exercise", day));
        click(&mut app, "reading");
        assert_eq!((app.habit, app.selected), (1, day));
        click(&mut app, "31");
        assert_eq!((app.habit, app.selected), (0, day));
        click(&mut app, "reading");
        click(&mut app, "space done");
        assert!(app.habit_log.is_done("reading", day));
        scroll_down(&mut app, "TODAY");
        assert_eq!(app.selected, date(2026, 12, 29));
        click(&mut app, "3月");
        assert_eq!(app.selected, date(2026, 3, 29));
        scroll_down(&mut app, "12月");
        assert_eq!(app.selected, date(2026, 4, 29));
        click(&mut app, "p ◀");
        click(&mut app, "▶ n");
        assert_eq!(app.selected, date(2026, 4, 29));
        click(&mut app, "t back");
        assert_eq!(app.selected, date(2026, 12, 30));
        for tab in Tab::ALL {
            click(&mut app, tab.labels().1);
            assert_eq!(app.tab, tab);
        }
    }

    #[test]
    fn the_welcome() {
        let dir = TempDir::new("mouse-setup");
        let mut app = app(&dir);
        app.offer_setup();
        click(&mut app, "Choose my");
        click(&mut app, "reading");
        click(&mut app, "散");
        click(&mut app, "£");
        click(&mut app, "sakura");
        scroll_down(&mut app, "sakura");
        assert_eq!(app.config.theme.palette.name, "crimson");
        click(&mut app, "⏎ finish");
        assert!(app.setup.is_none());
        let habits: Vec<_> = app.config.habits.iter().map(|it| &*it.name).collect();
        assert_eq!(habits, ["exercise", "meditation", "walk"]);
        assert_eq!(app.config.currency, "£");
    }

    #[test]
    fn the_finder() {
        let dir = TempDir::new("mouse-finder");
        dir.write("notes/plans.md", "one\n");
        let mut app = app(&dir);
        click(&mut app, "ctrl-p find");
        scroll_down(&mut app, "HABITS");
        assert_eq!(app.finder.as_ref().unwrap().row, 1);
        type_keys(&mut app, "pla");
        click(&mut app, "plans");
        assert_eq!((app.tab, app.finder.is_some()), (Tab::Notes, false));
        click(&mut app, "ctrl-p find");
        click(&mut app, "esc close");
        assert!(app.finder.is_none());
    }

    #[test]
    fn money_rows_and_the_form() {
        let dir = TempDir::new("mouse-money");
        let mut app = app(&dir);
        for note in ["tea", "cake"] {
            let entry = entry(app.today, -450, "food", note);
            app.ledger.apply(&add(entry)).unwrap();
        }
        click(&mut app, "MONEY");
        app.money.row = 0;
        let other = app.ledger.month(app.money.month)[1].note.clone();
        click(&mut app, &other);
        assert_eq!((app.money.row, app.form.is_some()), (1, false));
        click(&mut app, &other);
        assert!(app.form.is_some());
        // The form takes the clicks, but the screen behind it does not.
        click(&mut app, "HABITS");
        assert_eq!(app.tab, Tab::Money);
        click(&mut app, "メ");
        assert_eq!(app.form.as_ref().unwrap().focus, Field::Note);
        click(&mut app, "esc back");
        assert!(app.form.is_none());
        click(&mut app, "a add");
        assert!(app.form.is_some());
        type_keys(&mut app, "\x1b");
        let month = |app: &App| app.money.month.month();
        click(&mut app, "3月");
        scroll_down(&mut app, "12月");
        click(&mut app, "▶ n");
        assert_eq!(month(&app), 5);
        // A search takes over `n`, and the row of months says so.
        type_keys(&mut app, "/tea\n");
        assert_eq!(month(&app), 12);
        find(&app, "▶ }");
        click(&mut app, "esc end search");
        type_keys(&mut app, "2pn");
        assert_eq!(month(&app), 11);
        click(&mut app, "t today");
        assert_eq!(month(&app), 12);
    }

    #[test]
    fn notes_text_and_links() {
        let dir = TempDir::new("mouse-notes");
        dir.write("notes/alpha.md", "one two\nthree\n");
        dir.write("notes/zoo/beta.md", "see [[alpha]]\n");
        let mut app = app(&dir);
        click(&mut app, "NOTES");
        click(&mut app, "alpha");
        click(&mut app, "two");
        let cursor = |app: &App| app.notes.open.as_ref().unwrap().editor.cursor();
        assert_eq!((app.notes.pane, cursor(&app)), (Pane::Text, (0, 4)));
        type_keys(&mut app, "i");
        click(&mut app, "hree");
        type_keys(&mut app, "x");
        click(&mut app, "zoo");
        assert_eq!(dir.read("notes/alpha.md"), "one two\ntxhree\n");
        assert!(app.notes.closed.contains("zoo"));
        click(&mut app, "zoo");
        click(&mut app, "beta");
        assert_eq!(app.notes.open.as_ref().unwrap().id, "zoo/beta");
        scroll_down(&mut app, "FOLDERS");
        assert_eq!(app.notes.pane, Pane::Tree);
    }

    #[test]
    fn formatted_text_takes_clicks() {
        let dir = TempDir::new("mouse-markdown");
        dir.write(
            "notes/a.md",
            "top\n- [ ] **運動** now\nsee [[b|にっき]] end\n",
        );
        dir.write("notes/b.md", "other\n");
        let mut app = app(&dir);
        click(&mut app, "NOTES");
        // Checking does not move the cursor, so the line stays formatted.
        click(&mut app, "□ ");
        assert!(dir.read("notes/a.md").contains("- [x] **運動**"));
        click(&mut app, "■ ");
        assert!(dir.read("notes/a.md").contains("- [ ] **運動**"));
        click(&mut app, "now");
        let cursor = |app: &App| app.notes.open.as_ref().unwrap().editor.cursor();
        assert_eq!(cursor(&app), (1, 13));
        let link = find(&app, "に");
        for id in ["a", "b"] {
            mouse(&mut app, MouseEventKind::Down(MouseButton::Left), link);
            assert_eq!(app.notes.open.as_ref().unwrap().id, id);
        }
        type_keys(&mut app, "A [[nn");
        scroll_down(&mut app, "new note");
        assert!(app.notes.is_inserting());
        click(&mut app, "new note");
        type_keys(&mut app, "\x1b");
        assert_eq!(dir.read("notes/b.md"), "other [[nn]]\n");
    }

    #[test]
    fn shift_moves_between_screens_and_panes() {
        let dir = TempDir::new("mouse-panes");
        dir.write("notes/a.md", "one\n");
        let mut app = app(&dir);
        press(&mut app, "JJK");
        assert_eq!((app.tab, app.habit), (Tab::Habits, 1));
        press(&mut app, "2L");
        assert_eq!(app.tab, Tab::Notes);
        for (key, pane) in [("J", Pane::Text), ("J", Pane::Backlinks), ("K", Pane::Text)] {
            press(&mut app, key);
            assert_eq!(app.notes.pane, pane, "{key}");
        }
        // Screens change from inside a note as well.
        press(&mut app, "4L");
        assert_eq!(app.tab, Tab::Settings);
        press(&mut app, "J");
        assert_eq!(app.settings.panel, 1);
        click(&mut app, "currency");
        assert_eq!((app.settings.panel, app.prompt.is_some()), (2, false));
        click(&mut app, "currency");
        assert!(app.prompt.is_some());
        type_keys(&mut app, "\x1b");
        click(&mut app, "palette");
        click(&mut app, "palette");
        click(&mut app, "sakura");
        assert_eq!(app.config.theme.palette.name, "sakura");
        scroll_down(&mut app, "sakura");
        assert_eq!(app.config.theme.palette.name, "crimson");
        click(&mut app, "esc cancel");
        assert_eq!(app.config.theme.palette.name, "orange");
    }

    #[test]
    fn graph_and_stats() {
        let dir = TempDir::new("mouse-graph");
        dir.write("notes/first.md", "[[second]]\n");
        dir.write("notes/second.md", "\n");
        let mut app = app(&dir);
        click(&mut app, "STATS");
        click(&mut app, "reading");
        assert_eq!(app.stats.habit, Some(1));
        click(&mut app, "GRAPH");
        click(&mut app, "second");
        assert_eq!(app.graph.selected, 1);
        click(&mut app, "second");
        assert_eq!(app.notes.open.as_ref().unwrap().id, "second");
    }

    #[test]
    fn the_list_of_keys_scrolls_and_closes() {
        let dir = TempDir::new("mouse-help");
        let mut app = app(&dir);
        click(&mut app, "? keys");
        assert!(app.help);
        // Those of the screen are first, and the rest is below.
        find(&app, "mark or unmark the day");
        type_keys(&mut app, "3j");
        let line = app.offset("help");
        scroll_down(&mut app, "KEYS");
        assert!(app.offset("help") >= line && !app.habit_log.is_done("exercise", app.today));
        // A click closes it, and does nothing to the screen behind.
        click(&mut app, "MONEY");
        assert_eq!((app.help, app.tab), (false, Tab::Habits));
        type_keys(&mut app, "2gtr?");
        assert!(app.help);
        type_keys(&mut app, "?");
        assert!(!app.help && app.money.list.is_some());
        type_keys(&mut app, "\x1b3gta?\x1b?q");
        assert!(!app.help);
    }

    #[test]
    fn lists_over_the_money_screen() {
        let dir = TempDir::new("mouse-lists");
        let mut app = app(&dir);
        type_keys(&mut app, "2gtr");
        for note in ["one", "two"] {
            type_keys(&mut app, &format!("a5\tfun\t{note}\n"));
        }
        click(&mut app, "next 01-30  two");
        assert_eq!(app.money.list.unwrap().row, 1);
        assert!(app.form.is_none());
        click(&mut app, "next 01-30  two");
        assert!(app.form.is_some());
        click(&mut app, "esc back");
        click(&mut app, "esc close");
        assert!(app.money.list.is_none());
        click(&mut app, "b budgets");
        click(&mut app, "transport");
        click(&mut app, "transport");
        assert!(app.prompt.is_some());
        type_keys(&mut app, "\x1b\x1bsatrip\n90\nabike\n60\n\x1b");
        click(&mut app, "SAVINGS");
        click(&mut app, "bike");
        assert!(app.prompt.is_none());
        click(&mut app, "bike");
        type_keys(&mut app, "20\n");
        assert_eq!(app.goals()[1].saved, 2000);
    }

    #[test]
    fn the_day_next_to_its_note() {
        let dir = TempDir::new("mouse-day");
        let mut app = app(&dir);
        let coffee = entry(app.today, -450, "food", "Coffee");
        app.ledger.apply(&add(coffee)).unwrap();
        type_keys(&mut app, "3gtt\x1b");
        click(&mut app, "□");
        assert_eq!(app.notes.pane, Pane::Day);
        assert!(!app.habit_log.is_done("exercise", app.today));
        click(&mut app, "□");
        assert!(app.habit_log.is_done("exercise", app.today));
        click(&mut app, "■");
        scroll_down(&mut app, "□");
        assert_eq!(app.notes.day_row, 1);
        click(&mut app, "Coffee");
        assert_eq!(app.tab, Tab::Notes);
        click(&mut app, "Coffee");
        assert_eq!(app.tab, Tab::Money);
    }

    #[test]
    fn cards_are_dragged() {
        use crate::boards::tests::titles;

        let dir = TempDir::new("mouse-kanban");
        let mut app = app(&dir);
        click(&mut app, "KANBAN");
        for title in ["alpha", "beta", "gamma"] {
            type_keys(&mut app, &format!("a{title}\n"));
        }
        let left = MouseButton::Left;
        let drag = |app: &mut App, from: &str, to: Position| {
            click(app, from);
            // The screen is drawn after each move, as in the app.
            for _ in 0..3 {
                mouse(app, MouseEventKind::Drag(left), to);
                find(app, from);
            }
            mouse(app, MouseEventKind::Up(left), to);
        };
        let doing = find(&app, "Doing");
        drag(&mut app, "alpha", Position::new(doing.x, 20));
        assert_eq!(
            titles(&app.boards)[..2],
            [vec!["beta", "gamma"], vec!["alpha"]]
        );
        let alpha = find(&app, "alpha");
        drag(&mut app, "gamma", alpha);
        assert_eq!(titles(&app.boards)[1], ["gamma", "alpha"]);
        let gamma = find(&app, "gamma");
        drag(&mut app, "alpha", gamma);
        assert_eq!(titles(&app.boards)[1], ["alpha", "gamma"]);
        // Down again, past the middle of the other one.
        let below = Position::new(gamma.x, gamma.y + 3);
        drag(&mut app, "alpha", below);
        assert_eq!(titles(&app.boards)[1], ["gamma", "alpha"]);

        // A click selects, and a second one opens.
        let release = |app: &mut App, text: &str| {
            click(app, text);
            let position = find(app, text);
            mouse(app, MouseEventKind::Up(left), position);
        };
        release(&mut app, "beta");
        assert!(app.kanban.open.is_none());
        release(&mut app, "beta");
        assert!(app.kanban.open.is_some());
        click(&mut app, "beta");
        click(&mut app, "Personal");
        assert!(app.kanban.open.is_none());

        // Picked up with the keys, and put down with a click.
        type_keys(&mut app, "m");
        click(&mut app, "Done");
        assert_eq!(titles(&app.boards)[2], ["beta"]);
        release(&mut app, "gamma");
        scroll_down(&mut app, "gamma");
        assert_eq!(app.kanban.row, 1);
        click(&mut app, "Work");
        assert_eq!(app.board().id, "work/tasks");
        scroll_down(&mut app, "Work");
        assert_eq!(app.board().id, "personal/tasks");
        click(&mut app, "b arrange");
        click(&mut app, "仕");
        click(&mut app, "esc close");
        assert_eq!(app.board().id, "personal/tasks");
        assert_eq!(app.boards.card_count(crate::boards::Item::Board(0, 0)), 3);
    }
}
