//! What the keys and the mouse do on the kanban screen.

use std::cell::RefCell;
use std::collections::HashMap;

use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Position, Rect};

use super::prompt::{Prompt, PromptKind};
use super::{App, Tab};
use crate::boards::{Board, Card, Item, Place, title_and_text};
use crate::editor::{Editor, Mode, Register};
use crate::keys::{Action, Command, Keys};

/// The state of the kanban screen.
#[derive(Default)]
pub struct KanbanView {
    /// The id of the board on screen. The first one is, if there is none.
    board: String,
    /// The board that was last shown of each workspace.
    last: HashMap<String, String>,
    pub column: usize,
    pub row: usize,
    /// The card in the editor.
    pub open: Option<OpenCard>,
    /// The card that is being moved.
    pub carry: Option<Carry>,
    /// The selected row, if the list of boards is open.
    pub arrange: Option<usize>,
    /// The first card on screen of each column.
    pub scroll: RefCell<HashMap<String, usize>>,
}

pub struct OpenCard {
    pub id: String,
    pub editor: Editor,
    /// The editor's text when it was last the same as the file.
    saved: String,
}

/// A card on its way to another place. Nothing is saved until it gets there.
#[derive(Clone, Copy, Debug)]
pub struct Carry {
    from: Place,
    /// Counted without the card.
    pub to: Place,
    /// Held with the mouse, and not with the keys.
    by_mouse: bool,
    /// The click also selected it, so it does not open.
    was_selected: bool,
}

/// A question about the boards.
#[derive(Clone, Copy, Debug)]
pub enum Question {
    NewCard,
    /// The new title of the selected card.
    Title,
    /// The name of something new at this place.
    New(Item),
    Name(Item),
    /// Whether to remove it with its cards.
    Remove(Item),
}

impl KanbanView {
    pub fn is_inserting(&self) -> bool {
        let mode = self.open.as_ref().map(|open| open.editor.mode);
        mode == Some(Mode::Insert)
    }

    /// Whether a card is on its way, and not only clicked.
    pub fn is_carrying(&self) -> bool {
        self.carry
            .is_some_and(|carry| !carry.by_mouse || carry.from != carry.to)
    }
}

impl App {
    /// The workspace and the board on screen.
    pub fn board_index(&self) -> (usize, usize) {
        let workspaces = self.boards.workspaces.iter().enumerate();
        let mut boards = workspaces.flat_map(|(w, workspace)| {
            let boards = workspace.boards.iter().enumerate();
            boards.map(move |(b, board)| ((w, b), board))
        });
        let shown = boards.find(|(_, board)| board.id == self.kanban.board);
        shown.map_or((0, 0), |(index, _)| index)
    }

    pub fn board(&self) -> &Board {
        let (workspace, board) = self.board_index();
        &self.boards.workspaces[workspace].boards[board]
    }

    /// The cards in each column, with the carried one where it would go.
    pub fn shown_cards(&self) -> Vec<Vec<&Card>> {
        let columns = self.board().columns.iter();
        let mut columns: Vec<Vec<_>> = columns.map(|it| it.cards.iter().collect()).collect();
        if let Some(Carry { from, to, .. }) = self.kanban.carry {
            let card = columns[from.0].remove(from.1);
            columns[to.0].insert(to.1, card);
        }
        columns
    }

    pub fn selected_card(&self) -> Option<&Card> {
        let column = self.board().columns.get(self.kanban.column)?;
        column.cards.get(self.kanban.row)
    }

    /// Reads the boards again.
    pub(super) fn refresh_boards(&mut self) {
        if !self.save_card() {
            return;
        }
        let selected = self.selected_card().map(|card| card.id.clone());
        self.kanban.carry = None;
        if let Err(error) = self.boards.reload() {
            self.message = Some(error);
        }
        match selected {
            Some(id) => self.select_card(&id),
            None => self.clamp_card(),
        }
        if let Some(open) = &self.kanban.open {
            let id = open.id.clone();
            match self.boards.find(&id) {
                Some(_) => self.open_card(&id),
                None => self.kanban.open = None,
            }
        }
        if let Some(row) = self.kanban.arrange {
            self.kanban.arrange = Some(row.min(self.arranged().len() - 1));
        }
        if let Some(file) = self.boards.unreadable.first() {
            self.message = Some(format!("not a text file, so it is left out: {file}"));
        }
    }

    fn clamp_card(&mut self) {
        let columns = &self.board().columns;
        let column = self.kanban.column.min(columns.len() - 1);
        let last = columns[column].cards.len().saturating_sub(1);
        self.kanban.row = self.kanban.row.min(last);
        self.kanban.column = column;
    }

    /// Selects a card on any board, and shows that board.
    pub(super) fn select_card(&mut self, id: &str) {
        if let Some((board, (column, row))) = self.boards.find(id) {
            self.show_board(board);
            (self.kanban.column, self.kanban.row) = (column, row);
        }
        self.clamp_card();
    }

    pub(super) fn show_board(&mut self, (workspace, board): (usize, usize)) {
        if (workspace, board) == self.board_index() && !self.kanban.board.is_empty() {
            return;
        }
        self.kanban.carry = None;
        let workspace = &self.boards.workspaces[workspace];
        self.kanban.board.clone_from(&workspace.boards[board].id);
        let last = self.kanban.board.clone();
        self.kanban.last.insert(workspace.id.clone(), last);
        (self.kanban.column, self.kanban.row) = (0, 0);
    }

    /// Closes what is open over the board first. A card that cannot be saved
    /// stays open.
    pub(super) fn show_found_board(&mut self, show: impl FnOnce(&mut Self)) {
        self.close_card();
        if self.kanban.open.is_none() {
            self.kanban.arrange = None;
            show(self);
        }
    }

    pub(super) fn show_board_with_id(&mut self, id: &str) {
        for (w, workspace) in self.boards.workspaces.iter().enumerate() {
            if let Some(b) = workspace.boards.iter().position(|board| board.id == id) {
                return self.show_board((w, b));
            }
        }
    }

    /// Shows the board of a workspace that was last on screen.
    pub(super) fn show_workspace(&mut self, index: usize) {
        let workspace = &self.boards.workspaces[index];
        let last = self.kanban.last.get(&workspace.id);
        let board = workspace.boards.iter().position(|it| Some(&it.id) == last);
        self.show_board((index, board.unwrap_or(0)));
    }

    /// Says what went wrong, if anything did.
    fn report(&mut self, result: Result<(), String>) -> bool {
        let is_done = result.is_ok();
        if let Err(error) = result {
            self.message = Some(error);
        }
        self.clamp_card();
        is_done
    }

    pub(super) fn on_kanban_command(&mut self, command: Command) {
        if self.kanban.open.is_some() {
            return;
        }
        let times = command.times() as usize;
        let (workspace, board) = self.board_index();
        let boards = self.boards.workspaces[workspace].boards.len();
        let workspaces = self.boards.workspaces.len();
        let (column, row) = (self.kanban.column, self.kanban.row);
        let columns = self.board().columns.len();
        let cards = self.board().columns[column].cards.len();
        let id = self.selected_card().map(|card| card.id.clone());
        match command.action {
            Action::SearchNext => self.show_board((workspace, (board + times) % boards)),
            Action::Previous => {
                let back = boards - times % boards;
                self.show_board((workspace, (board + back) % boards));
            }
            Action::NextBlock => self.show_workspace((workspace + times) % workspaces),
            Action::PreviousBlock => {
                let back = workspaces - times % workspaces;
                self.show_workspace((workspace + back) % workspaces);
            }
            Action::NextPane => self.kanban.column = (column + times) % columns,
            Action::PreviousPane => {
                self.kanban.column = (column + columns - times % columns) % columns;
            }
            Action::PreviousWord => self.open_arrange(),
            Action::Add => self.ask(Question::NewCard, ""),
            Action::AddFolder => {
                self.ask(
                    Question::New(Item::Column(workspace, board, column + 1)),
                    "",
                );
            }
            Action::Undo => {
                let result = self.boards.undo();
                if result == Ok(false) {
                    self.message = Some("nothing to undo".to_string());
                }
                self.report(result.map(drop));
            }
            Action::Rename => {
                if let Some(card) = self.selected_card() {
                    let title = card.title.clone();
                    self.ask(Question::Title, &title);
                }
            }
            Action::Open | Action::Edit => {
                if let Some(id) = id {
                    self.open_card(&id);
                    if let Some(open) = &mut self.kanban.open
                        && command.action == Action::Edit
                    {
                        open.editor.start_at_end();
                    }
                }
            }
            Action::Delete if command.times() > 1 => {
                self.message = Some("dd deletes one card at a time".to_string());
            }
            Action::Delete => {
                if let Some(id) = id {
                    let result = self.boards.delete_card(&id);
                    if self.report(result) {
                        self.message = Some("deleted, u to undo".to_string());
                    }
                }
            }
            Action::Grab if id.is_some() => {
                self.kanban.carry = Some(Carry {
                    from: (column, row),
                    to: (column, row),
                    by_mouse: false,
                    was_selected: false,
                });
            }
            Action::MoveBack | Action::MoveOn if id.is_some() => {
                let to = match command.action {
                    Action::MoveOn => (column + times).min(columns - 1),
                    _ => column.saturating_sub(times),
                };
                if to != column {
                    // Below the others, as a card that arrives there.
                    let end = self.board().columns[to].cards.len();
                    self.move_card((column, row), (to, end));
                }
            }
            _ => {
                if let Some(place) = move_in_columns(command, (column, row), columns, cards) {
                    (self.kanban.column, self.kanban.row) = place;
                }
            }
        }
        self.clamp_card();
    }

    /// Saves a card at a place, counted without it.
    fn move_card(&mut self, from: Place, to: Place) {
        if from != to {
            let id = self.board().columns[from.0].cards[from.1].id.clone();
            let result = self.boards.move_card(self.board_index(), from, to);
            self.report(result);
            self.select_card(&id);
        }
    }

    pub(super) fn on_carry_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.kanban.carry = None;
                self.keys = Keys::default();
            }
            KeyCode::Enter | KeyCode::Char('m' | ' ') => self.drop_card(),
            _ => {
                if let Some(command) = self.keys.press(key) {
                    self.on_carry_command(command);
                }
            }
        }
    }

    pub(super) fn on_carry_command(&mut self, command: Command) {
        let command = Command {
            action: match command.action {
                Action::MoveBack => Action::Left,
                Action::MoveOn => Action::Right,
                action => action,
            },
            ..command
        };
        let columns = self.board().columns.iter();
        let lengths: Vec<_> = columns.map(|column| column.cards.len()).collect();
        if let Some(carry) = &mut self.kanban.carry {
            // How many places there are in a column for this card.
            let places = |column: usize| lengths[column] + usize::from(column != carry.from.0);
            let count = places(carry.to.0);
            if let Some((column, row)) = move_in_columns(command, carry.to, lengths.len(), count) {
                carry.to = (column, row.min(places(column) - 1));
            }
        }
    }

    fn drop_card(&mut self) {
        if let Some(Carry { from, to, .. }) = self.kanban.carry.take() {
            self.move_card(from, to);
        }
    }

    /// A press on a card selects it, and holds it until the button is released.
    pub(super) fn press_card(&mut self, place: Place) {
        if self.kanban.carry.is_some() {
            return self.drop_card();
        }
        let was_selected = place == (self.kanban.column, self.kanban.row);
        (self.kanban.column, self.kanban.row) = place;
        self.kanban.carry = Some(Carry {
            from: place,
            to: place,
            by_mouse: true,
            was_selected,
        });
    }

    /// A press on the rest of a column selects it, or puts down a card there.
    pub(super) fn press_column(&mut self, column: usize) {
        if self.kanban.carry.is_some() {
            self.drag_card_to(column, None);
            return self.drop_card();
        }
        self.kanban.column = column;
        self.clamp_card();
    }

    /// Puts the carried card before or after a row on screen, or at the end.
    pub(super) fn drag_card_to(&mut self, column: usize, row: Option<(usize, bool)>) {
        let Some(carry) = &self.kanban.carry else {
            return;
        };
        if row.is_some_and(|(row, _)| (column, row) == carry.to) {
            return;
        }
        let others = self.board().columns[column].cards.len();
        let others = others - usize::from(column == carry.from.0);
        let row = row.map_or(others, |(row, is_after)| {
            let is_below = column == carry.to.0 && row > carry.to.1;
            row - usize::from(is_below) + usize::from(is_after)
        });
        if let Some(carry) = &mut self.kanban.carry {
            carry.to = (column, row.min(others));
        }
    }

    /// The button was released: the card is there, or was only clicked.
    pub(super) fn release_card(&mut self) {
        let Some(carry) = self.kanban.carry.filter(|carry| carry.by_mouse) else {
            return;
        };
        if carry.from == carry.to {
            self.kanban.carry = None;
            if carry.was_selected {
                self.run_command(Action::Open.into());
            }
        } else {
            self.drop_card();
        }
    }

    /// Puts back a card that the mouse holds, if its button was released where
    /// nobody saw it.
    pub(super) fn forget_drag(&mut self) {
        self.kanban.carry = self.kanban.carry.filter(|carry| !carry.by_mouse);
    }

    /// Loads a card into the editor, unless it is already there unchanged.
    fn open_card(&mut self, id: &str) {
        let Some((board, (column, row))) = self.boards.find(id) else {
            return;
        };
        let card = &self.boards.workspaces[board.0].boards[board.1].columns[column].cards[row];
        let body = card.body();
        let register = match &mut self.kanban.open {
            Some(open) if open.id == id && title_and_text(&open.saved) == title_and_text(&body) => {
                return;
            }
            Some(open) => std::mem::take(&mut open.editor.register),
            None => Register::default(),
        };
        let editor = Editor::new(&body, register);
        self.kanban.open = Some(OpenCard {
            id: id.to_string(),
            saved: editor.text(),
            editor,
        });
    }

    /// Saves the open card if it changed. Returns false if that failed.
    pub(super) fn save_card(&mut self) -> bool {
        let Some(open) = &mut self.kanban.open else {
            return true;
        };
        let text = open.editor.text();
        if text == open.saved {
            return true;
        }
        match self.boards.edit_card(&open.id, &open.saved, &text) {
            Ok(None) => open.saved = text,
            Ok(Some(id)) => {
                self.message = Some("this card changed on disk, so yours is a new one".to_string());
                self.select_card(&id);
                self.open_card(&id);
            }
            Err(error) => {
                self.message = Some(error);
                return false;
            }
        }
        true
    }

    /// Saves and closes the open card. If saving fails it stays open.
    pub(super) fn close_card(&mut self) {
        if self.save_card() {
            self.kanban.open = None;
        }
    }

    /// Gives a key to the open card. Returns false if it is for the app.
    pub(super) fn on_card_key(&mut self, key: KeyEvent) -> Option<Command> {
        use crate::editor::Outcome;

        let open = self.kanban.open.as_mut()?;
        let is_idle = open.editor.mode == Mode::Normal && !open.editor.is_pending();
        if is_idle && matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) {
            self.close_card();
            return None;
        }
        match open.editor.press(key) {
            Outcome::Done => {
                if !self.kanban.is_inserting() {
                    self.save_card();
                }
                None
            }
            Outcome::Command(command) => Some(command),
            Outcome::Pass => self.keys.press(key),
        }
    }

    pub(super) fn click_card_text(&mut self, area: Rect, position: Position) {
        let Some(open) = &mut self.kanban.open else {
            return;
        };
        let x = usize::from(position.x.saturating_sub(area.x));
        let y = usize::from(position.y.saturating_sub(area.y));
        let (target, is_box) = open.editor.at(x, y);
        if matches!(open.editor.mode, Mode::Visual { .. }) {
            open.editor.press(KeyCode::Esc.into());
        }
        if is_box {
            open.editor.toggle_checkbox(target.0);
            if !self.kanban.is_inserting() {
                self.save_card();
            }
        } else {
            open.editor.click(target);
        }
    }

    /// The workspaces with their boards, and the columns of the one on screen.
    pub fn arranged(&self) -> Vec<Item> {
        let shown = self.board_index();
        let mut items = Vec::new();
        for (w, workspace) in self.boards.workspaces.iter().enumerate() {
            items.push(Item::Workspace(w));
            for (b, board) in workspace.boards.iter().enumerate() {
                items.push(Item::Board(w, b));
                if (w, b) == shown {
                    let columns = 0..board.columns.len();
                    items.extend(columns.map(|c| Item::Column(w, b, c)));
                }
            }
        }
        items
    }

    fn open_arrange(&mut self) {
        let (w, b) = self.board_index();
        self.select_arranged(Item::Board(w, b));
    }

    fn select_arranged(&mut self, item: Item) {
        let row = self.arranged().iter().position(|it| *it == item);
        self.kanban.arrange = Some(row.unwrap_or(0));
    }

    pub(super) fn on_arrange_key(&mut self, row: usize, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.keys = Keys::default();
            self.kanban.arrange = None;
        } else if let Some(command) = self.keys.press(key) {
            self.on_arrange_command(row, command);
        }
    }

    pub(super) fn on_arrange_command(&mut self, row: usize, command: Command) {
        let items = self.arranged();
        if let Some(row) = command.move_in_list(row, items.len()) {
            self.kanban.arrange = Some(row);
            return;
        }
        let Some(&item) = items.get(row) else {
            return;
        };
        match command.action {
            Action::Help => self.open_help(),
            Action::Quit | Action::PreviousWord => self.kanban.arrange = None,
            Action::Undo => {
                let result = self.boards.undo().map(drop);
                self.report(result);
                self.kanban.arrange = Some(row.min(self.arranged().len() - 1));
            }
            Action::Add => {
                let new = match item {
                    Item::Workspace(w) => Item::Workspace(w + 1),
                    Item::Board(w, b) => Item::Board(w, b + 1),
                    Item::Column(w, b, c) => Item::Column(w, b, c + 1),
                };
                self.ask(Question::New(new), "");
            }
            Action::AddFolder => {
                let new = match item {
                    Item::Workspace(w) => Item::Board(w, self.boards.workspaces[w].boards.len()),
                    Item::Board(w, b) | Item::Column(w, b, _) => {
                        let board = &self.boards.workspaces[w].boards[b];
                        Item::Column(w, b, board.columns.len())
                    }
                };
                self.ask(Question::New(new), "");
            }
            Action::Rename | Action::Edit => {
                let name = self.boards.name(item).to_string();
                self.ask(Question::Name(item), &name);
            }
            Action::Open => match item {
                Item::Workspace(w) => {
                    self.show_workspace(w);
                    self.select_arranged(item);
                }
                Item::Board(w, b) => {
                    self.show_board((w, b));
                    self.kanban.arrange = None;
                }
                Item::Column(_, _, c) => {
                    self.kanban.column = c;
                    self.kanban.arrange = None;
                    self.clamp_card();
                }
            },
            Action::MoveBack | Action::MoveOn => self.move_arranged(item, command),
            Action::Delete => {
                let is_column = matches!(item, Item::Column(..));
                if self.boards.card_count(item) > 0 && !is_column {
                    self.ask(Question::Remove(item), "");
                } else {
                    self.remove_item(item);
                }
            }
            _ => {}
        }
    }

    fn move_arranged(&mut self, item: Item, command: Command) {
        let times = command.times() as usize;
        let workspaces = &self.boards.workspaces;
        let (index, count) = match item {
            Item::Workspace(w) => (w, workspaces.len()),
            Item::Board(w, b) => (b, workspaces[w].boards.len()),
            Item::Column(w, b, c) => (c, workspaces[w].boards[b].columns.len()),
        };
        let to = match command.action {
            Action::MoveOn => (index + times).min(count - 1),
            _ => index.saturating_sub(times),
        };
        if to == index {
            return;
        }
        self.keep_board();
        let result = self.boards.move_item(item, to);
        if self.report(result) {
            self.select_arranged(match item {
                Item::Workspace(_) => Item::Workspace(to),
                Item::Board(w, _) => Item::Board(w, to),
                Item::Column(w, b, _) => Item::Column(w, b, to),
            });
        }
    }

    /// The first board is on screen until one is chosen, also if it moves.
    fn keep_board(&mut self) {
        self.kanban.board = self.board().id.clone();
    }

    fn remove_item(&mut self, item: Item) {
        let row = self.kanban.arrange.unwrap_or(0);
        let result = self.boards.remove_item(item);
        if self.report(result) {
            self.message = Some("removed, u to undo".to_string());
        }
        self.kanban.arrange = Some(row.min(self.arranged().len() - 1));
    }

    fn ask(&mut self, question: Question, text: &str) {
        self.prompt = Some(Prompt::new(PromptKind::Kanban(question), text));
    }

    pub fn question_text(&self, question: Question) -> String {
        let kind = |item| match item {
            Item::Workspace(_) => "workspace",
            Item::Board(..) => "board",
            Item::Column(..) => "column",
        };
        match question {
            Question::NewCard => {
                let column = &self.board().columns[self.kanban.column];
                format!(" new card in {}: ", column.name)
            }
            Question::Title => " title: ".to_string(),
            Question::New(item) => format!(" new {}: ", kind(item)),
            Question::Name(item) => format!(" name of the {}: ", kind(item)),
            Question::Remove(item) => {
                let count = self.boards.card_count(item);
                let cards = if count == 1 { "card" } else { "cards" };
                let name = self.boards.name(item);
                format!(" remove {name} with its {count} {cards}? y or n: ")
            }
        }
    }

    pub(super) fn answer(&mut self, question: Question, text: &str) {
        match question {
            Question::NewCard => {
                let column = self.kanban.column;
                let end = self.board().columns[column].cards.len();
                let body = format!("# {}\n", text.trim());
                let result = self
                    .boards
                    .add_card(self.board_index(), (column, end), &body);
                if let Ok(id) = &result {
                    self.select_card(id);
                }
                self.report(result.map(drop));
            }
            Question::Title => {
                if let Some(card) = self.selected_card() {
                    let (id, old) = (card.id.clone(), card.body());
                    let new = format!("# {}\n\n{}\n", text.trim(), card.text);
                    let result = self.boards.edit_card(&id, &old, &new);
                    self.report(result.map(drop));
                }
            }
            Question::New(item) => {
                self.keep_board();
                let result = self.boards.add_item(item, text);
                if !self.report(result) {
                    return;
                }
                match item {
                    _ if self.kanban.arrange.is_some() => self.select_arranged(item),
                    Item::Column(_, _, c) => {
                        self.kanban.column = c;
                        self.clamp_card();
                    }
                    _ => {}
                }
            }
            Question::Name(item) => {
                let result = self.boards.rename_item(item, text);
                self.report(result);
            }
            Question::Remove(item) => {
                if matches!(text.trim().to_lowercase().as_str(), "y" | "yes") {
                    self.remove_item(item);
                }
            }
        }
    }

    /// Whether keys go to a card that is being moved.
    pub(super) fn is_carrying_here(&self) -> bool {
        self.tab == Tab::Kanban && self.kanban.carry.is_some()
    }
}

/// Moves among columns with this many cards in the current one.
fn move_in_columns(
    command: Command,
    (column, row): Place,
    columns: usize,
    cards: usize,
) -> Option<Place> {
    let times = command.times() as usize;
    Some(match command.action {
        Action::Left => (column.saturating_sub(times), row),
        Action::Right => ((column + times).min(columns - 1), row),
        Action::LineStart => (0, row),
        Action::LineEnd => (columns - 1, row),
        _ => (column, command.move_in_list(row, cards)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{app, press, type_keys};
    use crate::boards::tests::titles;
    use crate::files::tests::TempDir;

    fn kanban_app(dir: &TempDir) -> App {
        let mut app = app(dir);
        type_keys(&mut app, "5gtaone\natwo\nathree\n");
        assert_eq!((app.tab, app.message.take()), (Tab::Kanban, None));
        app
    }

    fn selected(app: &App) -> &str {
        app.selected_card().map_or("", |card| &card.title)
    }

    #[test]
    fn cards_are_added_moved_and_deleted() {
        let dir = TempDir::new("kanban-cards");
        let mut app = kanban_app(&dir);
        assert_eq!(selected(&app), "three");
        type_keys(&mut app, "k>");
        assert_eq!(
            titles(&app.boards),
            [vec!["one", "three"], vec!["two"], vec![]]
        );
        assert_eq!(selected(&app), "two");
        type_keys(&mut app, "9>u");
        assert_eq!(titles(&app.boards)[1], ["two"]);
        type_keys(&mut app, "0ggm");
        // Nothing is saved until it is put down.
        type_keys(&mut app, "ljll\x1b");
        assert_eq!(titles(&app.boards)[0], ["one", "three"]);
        type_keys(&mut app, "mlj\n");
        assert_eq!(titles(&app.boards)[1], ["two", "one"]);
        type_keys(&mut app, "mkm");
        assert_eq!(titles(&app.boards)[1], ["one", "two"]);
        assert_eq!(selected(&app), "one");
        type_keys(&mut app, "ddu");
        assert_eq!(titles(&app.boards)[1], ["one", "two"]);
        type_keys(&mut app, "ru no\n");
        assert_eq!(titles(&app.boards)[1][0], "oneu no");
        type_keys(&mut app, "$dd<>mrx\x1b");
        assert_eq!(app.boards.card_count(Item::Board(0, 0)), 3);
        // The text of an empty name is refused.
        type_keys(&mut app, "a \n");
        assert!(app.message.is_some());
    }

    #[test]
    fn a_card_opens_in_the_editor() {
        let dir = TempDir::new("kanban-text");
        let mut app = kanban_app(&dir);
        type_keys(&mut app, "ggeq gt\n- [ ] box");
        assert!(app.kanban.is_inserting());
        type_keys(&mut app, "\x1b");
        let path = "boards/personal/tasks/one.md";
        assert!(dir.read(path).ends_with("# one\n\nq gt\n- [ ] box\n"));
        type_keys(&mut app, " \x1b");
        assert!(dir.read(path).ends_with("- [x] box\n"));
        assert!(app.kanban.open.is_none() && !app.quit);
        type_keys(&mut app, "\nAx\x1bq");
        assert_eq!(selected(&app), "onex");
        // Leaving the screen saves too, and what was written elsewhere stays.
        type_keys(&mut app, "\n");
        dir.write(path, "---\ncolumn: done\n---\n# theirs\n");
        type_keys(&mut app, "x");
        assert_eq!(titles(&app.boards)[2], ["theirs", "onex"]);
        assert_eq!(selected(&app), "onex");
        type_keys(&mut app, "ggdG\x1b");
        assert!(app.kanban.open.is_some() && app.message.is_some());
        type_keys(&mut app, "ugt");
        assert_eq!(app.tab, Tab::Stats);
        assert_eq!(titles(&app.boards)[2], ["theirs", "onex"]);
    }

    #[test]
    fn workspaces_and_boards_are_switched_and_arranged() {
        let dir = TempDir::new("kanban-arrange");
        let mut app = kanban_app(&dir);
        type_keys(&mut app, "}ajob\n");
        assert!(dir.0.join("boards/work/tasks/job.md").exists());
        type_keys(&mut app, "baSite\nALater\n\x1b");
        assert_eq!(app.board().name, "課題 Tasks");
        type_keys(&mut app, "n");
        assert_eq!((&*app.board().name, app.board().columns.len()), ("Site", 4));
        // Each workspace comes back with its last board.
        type_keys(&mut app, "{}");
        assert_eq!(app.board().name, "Site");
        type_keys(&mut app, "b<r2\n\x1b");
        assert_eq!((app.board_index(), &*app.board().name), ((1, 0), "Site2"));
        type_keys(&mut app, "AIdeas\n");
        assert_eq!(app.board().columns[1].name, "Ideas");
        assert_eq!(app.kanban.column, 1);
        type_keys(&mut app, "bjj>");
        assert_eq!(app.board().columns[2].name, "Ideas");
        type_keys(&mut app, "dd\x1b");
        assert_eq!(app.board().columns.len(), 4);
        // A board with cards asks first.
        type_keys(&mut app, "nbdd");
        assert!(
            app.question_text(Question::Remove(Item::Board(1, 1)))
                .contains("1 card?")
        );
        type_keys(&mut app, "\n");
        assert_eq!(app.boards.workspaces[1].boards.len(), 2);
        type_keys(&mut app, "ddy\n");
        assert_eq!(app.boards.workspaces[1].boards.len(), 1);
        type_keys(&mut app, "uggaSchool\n\n\x1b");
        assert_eq!(app.boards.workspaces[1].boards.len(), 1);
        assert_eq!(app.boards.workspaces[2].boards.len(), 2);
        assert_eq!(app.board().id, "school/tasks");
        assert!(app.kanban.arrange.is_none());
    }

    #[test]
    fn keys_without_a_card_do_nothing() {
        let dir = TempDir::new("kanban-empty");
        let mut app = app(&dir);
        press(&mut app, "5gt<>mddruekjGG{}pnJK0$\n");
        type_keys(&mut app, "\n\x1b");
        assert!(!dir.0.exists() && app.kanban.open.is_none());
    }
}
