//! Kanban boards. A workspace is a folder, a board is a folder in it, and a card
//! is a text file in that. So changes to different cards on two computers never
//! touch the same file.

mod page;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::files;
use page::Page;
pub use page::title_and_text;

/// The files with the names and places of a workspace and of a board.
const WORKSPACE: &str = "workspace";
const BOARD: &str = "board";

/// Longer names of files are cut.
const NAME_LENGTH: usize = 40;

/// What there is before anything is saved.
const NEW_WORKSPACES: [(&str, &str); 2] = [("personal", "個人 Personal"), ("work", "仕事 Work")];
const NEW_BOARD: (&str, &str) = ("tasks", "課題 Tasks");
const NEW_COLUMNS: [(&str, &str); 3] = [
    ("to-do", "未着手 To do"),
    ("doing", "進行中 Doing"),
    ("done", "完了 Done"),
];

#[derive(Debug)]
pub struct Boards {
    dir: PathBuf,
    /// Never empty, and neither are the boards and columns in them.
    pub workspaces: Vec<Workspace>,
    /// Files that are not text, which are left alone.
    pub unreadable: Vec<String>,
    undo: Option<Vec<Change>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    /// The name of its folder.
    pub id: String,
    pub name: String,
    order: f64,
    pub boards: Vec<Board>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    /// The path of its folder, such as `work/website`.
    pub id: String,
    pub name: String,
    order: f64,
    pub columns: Vec<Column>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// What the cards call it. It stays when the column gets another name.
    pub id: String,
    pub name: String,
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// The path of its file without `.md`.
    pub id: String,
    pub title: String,
    pub text: String,
    order: f64,
}

/// A workspace, a board in it, or a column in that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Workspace(usize),
    Board(usize, usize),
    Column(usize, usize, usize),
}

/// A column and a place in it.
pub type Place = (usize, usize);

/// A file before and after a change, where none is no file.
#[derive(Clone, Debug)]
struct Change {
    id: String,
    before: Option<String>,
    after: Option<String>,
}

impl Card {
    /// The heading and the text, as they are edited.
    pub fn body(&self) -> String {
        Page::body(&self.title, &self.text)
    }

    /// How many boxes are checked, and how many there are.
    pub fn boxes(&self) -> (usize, usize) {
        let marks = self.text.lines().filter_map(|line| {
            let line = line.trim_start();
            let line = line.strip_prefix(['-', '*', '+'])?.trim_start();
            Some(line.starts_with("[x]") || line.starts_with("[X]"))
                .filter(|&is_checked| is_checked || line.starts_with("[ ]"))
        });
        marks.fold((0, 0), |(checked, all), is_checked| {
            (checked + usize::from(is_checked), all + 1)
        })
    }
}

impl Board {
    fn new(id: String, name: &str, order: f64) -> Self {
        let column = |(id, name): (&str, &str)| Column {
            id: id.to_string(),
            name: name.to_string(),
            cards: Vec::new(),
        };
        Self {
            id,
            name: name.to_string(),
            order,
            columns: NEW_COLUMNS.map(column).to_vec(),
        }
    }

    pub fn card_count(&self) -> usize {
        self.columns.iter().map(|column| column.cards.len()).sum()
    }

    /// The column that a card names, by its id or its name. One that is missing
    /// is added, so that no card is ever hidden.
    fn column_for(&mut self, name: &str) -> &mut Column {
        let wanted = file_name(name);
        let found = |column: &Column| column.id == wanted || file_name(&column.name) == wanted;
        let index = match self.columns.iter().position(found) {
            Some(index) => index,
            None if wanted.is_empty() => 0,
            None => {
                self.columns.push(Column {
                    id: wanted,
                    name: name.to_string(),
                    cards: Vec::new(),
                });
                self.columns.len() - 1
            }
        };
        &mut self.columns[index]
    }
}

impl Workspace {
    fn new(id: &str, name: &str, order: f64) -> Self {
        let board = Board::new(format!("{id}/{}", NEW_BOARD.0), NEW_BOARD.1, 1.0);
        Self {
            id: id.to_string(),
            name: name.to_string(),
            order,
            boards: vec![board],
        }
    }

    pub fn card_count(&self) -> usize {
        self.boards.iter().map(Board::card_count).sum()
    }
}

impl Boards {
    /// Reads every board in `dir`. A missing folder has the ones to start with.
    pub fn load(dir: PathBuf) -> Result<Self, String> {
        let mut boards = Self {
            dir,
            workspaces: Vec::new(),
            unreadable: Vec::new(),
            undo: None,
        };
        for id in boards.names("", true)? {
            if let Some(workspace) = boards.read_workspace(&id)? {
                boards.workspaces.push(workspace);
            }
        }
        if boards.workspaces.is_empty() {
            let new = (1u8..).zip(NEW_WORKSPACES);
            let new = new.map(|(order, (id, name))| Workspace::new(id, name, order.into()));
            boards.workspaces = new.collect();
        }
        boards
            .workspaces
            .sort_by(|a, b| a.order.total_cmp(&b.order));
        Ok(boards)
    }

    /// Reads the files again, to see changes made outside the app. Returns
    /// whether there were any.
    pub fn reload(&mut self) -> Result<bool, String> {
        let new = Self::load(self.dir.clone())?;
        let is_changed = new.workspaces != self.workspaces;
        self.workspaces = new.workspaces;
        self.unreadable = new.unreadable;
        Ok(is_changed)
    }

    /// The folders or the `.md` files in a folder, in order.
    fn names(&self, folder: &str, folders: bool) -> Result<BTreeSet<String>, String> {
        let path = self.dir.join(folder);
        let failed = |error| format!("cannot read {}: {error}", path.display());
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeSet::new()),
            Err(error) => return Err(failed(error)),
        };
        let mut names = BTreeSet::new();
        for entry in entries {
            let entry = entry.map_err(failed)?;
            let is_folder = entry.file_type().map_err(failed)?.is_dir();
            let name = entry.file_name();
            let name = name.to_str().filter(|name| !name.starts_with('.'));
            let name = match name {
                Some(name) if is_folder && folders => Some(name),
                Some(name) if !is_folder && !folders => name.strip_suffix(".md"),
                _ => None,
            };
            names.extend(name.map(String::from));
        }
        Ok(names)
    }

    fn read_page(&mut self, id: &str) -> Option<Page> {
        match fs::read_to_string(self.path(id)) {
            Ok(text) => Some(Page::parse(&text)),
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    self.unreadable.push(format!("{id}.md"));
                }
                None
            }
        }
    }

    /// None if nothing of it is left but folders, which Git does not delete.
    fn read_workspace(&mut self, id: &str) -> Result<Option<Workspace>, String> {
        let page = self.read_page(&format!("{id}/{WORKSPACE}"));
        let mut boards = Vec::new();
        for name in self.names(id, true)? {
            boards.extend(self.read_board(format!("{id}/{name}"))?);
        }
        if page.is_none() && boards.is_empty() {
            return Ok(None);
        }
        let page = page.unwrap_or_default();
        let mut workspace = Workspace::new(id, or(&page.title, id), page.order());
        if !boards.is_empty() {
            boards.sort_by(|a, b| a.order.total_cmp(&b.order));
            workspace.boards = boards;
        }
        Ok(Some(workspace))
    }

    fn read_board(&mut self, id: String) -> Result<Option<Board>, String> {
        let cards = self.names(&id, false)?;
        if cards.is_empty() {
            return Ok(None);
        }
        let page = self.read_page(&format!("{id}/{BOARD}"));
        let page = page.unwrap_or_default();
        let mut board = Board::new(id.clone(), or(&page.title, last_part(&id)), page.order());
        let columns = read_columns(&page.text);
        if !columns.is_empty() {
            board.columns = columns;
        }
        for name in cards.iter().filter(|name| *name != BOARD) {
            let id = format!("{id}/{name}");
            if let Some(page) = self.read_page(&id) {
                let column = board.column_for(page.get("column").unwrap_or_default());
                column.cards.push(Card {
                    order: page.order(),
                    title: or(&page.title, name).to_string(),
                    text: page.text,
                    id,
                });
            }
        }
        for column in &mut board.columns {
            column.cards.sort_by(|a, b| a.order.total_cmp(&b.order));
        }
        Ok(Some(board))
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.md"))
    }

    /// Reads the files before a change. If they are not what is on screen, the
    /// change could be for another card than the one selected.
    fn check(&mut self) -> Result<(), String> {
        if self.reload()? {
            return Err("the boards had changed, so they were read again: try again".to_string());
        }
        Ok(())
    }

    /// Writes files, or deletes those with no text, and reads the result.
    fn write(&mut self, mut new: BTreeMap<String, Option<String>>) -> Result<(), String> {
        // The first change also saves what was only on screen until then.
        for workspace in &self.workspaces {
            let id = format!("{}/{WORKSPACE}", workspace.id);
            if !new.contains_key(&id) && !self.path(&id).exists() {
                new.insert(id, Some(self.workspace_text(workspace)?));
            }
            for board in &workspace.boards {
                let id = format!("{}/{BOARD}", board.id);
                if !new.contains_key(&id) && !self.path(&id).exists() {
                    new.insert(id, Some(self.board_text(board)?));
                }
            }
        }
        let mut changes = Vec::new();
        for (id, after) in new {
            let path = self.path(&id);
            let before = match path.exists() {
                true => Some(files::read(&path)?),
                false => None,
            };
            if before != after {
                changes.push(Change { id, before, after });
            }
        }
        if !changes.is_empty() {
            self.apply(&changes)?;
            self.undo = Some(changes);
        }
        self.reload().map(drop)
    }

    /// Makes all of the changes, or none if one fails.
    fn apply(&self, changes: &[Change]) -> Result<(), String> {
        for (index, change) in changes.iter().enumerate() {
            if let Err(error) = self.put(&change.id, change.after.as_deref()) {
                for change in &changes[..index] {
                    self.put(&change.id, change.before.as_deref()).ok();
                }
                return Err(error);
            }
        }
        Ok(())
    }

    fn put(&self, id: &str, text: Option<&str>) -> Result<(), String> {
        let path = self.path(id);
        if let Some(text) = text {
            return files::write(&path, text);
        }
        fs::remove_file(&path).map_err(|error| format!("cannot delete {id}: {error}"))?;
        // This only works on empty folders, so other files in them are safe.
        for folder in path.ancestors().skip(1) {
            if folder == self.dir || fs::remove_dir(folder).is_err() {
                break;
            }
        }
        Ok(())
    }

    /// Takes back the last change, or makes it again. Returns false if there is
    /// none.
    pub fn undo(&mut self) -> Result<bool, String> {
        let Some(changes) = self.undo.take() else {
            return Ok(false);
        };
        let is_same = |change: &Change| {
            let path = self.path(&change.id);
            let text = path.exists().then(|| files::read(&path));
            text.transpose().is_ok_and(|text| text == change.after)
        };
        if !changes.iter().all(is_same) {
            return Err("this was changed outside the app, so it stays".to_string());
        }
        let back = changes.into_iter().map(|change| Change {
            before: change.after,
            after: change.before,
            id: change.id,
        });
        let back: Vec<_> = back.collect();
        self.apply(&back)?;
        self.undo = Some(back);
        self.reload().map(|_| true)
    }

    /// The file as it is on disk, or an empty one.
    fn page(&self, id: &str) -> Result<Page, String> {
        Ok(Page::parse(&files::read(&self.path(id))?))
    }

    fn workspace_text(&self, workspace: &Workspace) -> Result<String, String> {
        let mut page = self.page(&format!("{}/{WORKSPACE}", workspace.id))?;
        page.title.clone_from(&workspace.name);
        page.set_order(workspace.order);
        Ok(page.to_text())
    }

    fn board_text(&self, board: &Board) -> Result<String, String> {
        let mut page = self.page(&format!("{}/{BOARD}", board.id))?;
        page.title.clone_from(&board.name);
        page.set_order(board.order);
        page.text = write_columns(&page.text, &board.columns);
        Ok(page.to_text())
    }

    /// The text of a card at another place, and those of the cards around it if
    /// there is no room between them.
    fn place_card(
        &self,
        mut page: Page,
        (id, column): (&str, &Column),
        row: usize,
    ) -> Result<BTreeMap<String, Option<String>>, String> {
        let others = column.cards.iter().filter(|card| card.id != id);
        let others: Vec<_> = others.collect();
        let orders: Vec<_> = others.iter().map(|card| card.order).collect();
        let (order, moved) = place(&orders, row);
        page.set("column", &column.id);
        page.set_order(order);
        let mut texts = BTreeMap::from([(id.to_string(), Some(page.to_text()))]);
        for (card, order) in others.iter().zip(moved) {
            let mut page = self.page(&card.id)?;
            page.set_order(order);
            texts.insert(card.id.clone(), Some(page.to_text()));
        }
        Ok(texts)
    }

    /// Adds a card with a heading and text, and returns its id.
    pub fn add_card(
        &mut self,
        (workspace, board): (usize, usize),
        (column, row): Place,
        body: &str,
    ) -> Result<String, String> {
        self.check()?;
        self.put_card((workspace, board), (column, row), body)
    }

    fn put_card(
        &mut self,
        (workspace, board): (usize, usize),
        (column, row): Place,
        body: &str,
    ) -> Result<String, String> {
        let (title, text) = title_and_text(body);
        let title = checked(&title)?;
        let board = &self.workspaces[workspace].boards[board];
        let id = self.free_id(&board.id, &title, "card");
        let page = Page {
            title,
            text,
            ..Page::default()
        };
        let texts = self.place_card(page, (&id, &board.columns[column]), row)?;
        self.write(texts)?;
        Ok(id)
    }

    /// Puts a card at a place, counted without the card itself.
    pub fn move_card(
        &mut self,
        (workspace, board): (usize, usize),
        from: Place,
        to: Place,
    ) -> Result<(), String> {
        self.check()?;
        let columns = &self.workspaces[workspace].boards[board].columns;
        let id = columns[from.0].cards[from.1].id.clone();
        let texts = self.place_card(self.page(&id)?, (&id, &columns[to.0]), to.1)?;
        self.write(texts)
    }

    /// Saves the heading and text of a card. If they changed outside the app
    /// since `old`, that is kept, and the new text goes to a card of its own,
    /// whose id is returned.
    pub fn edit_card(&mut self, id: &str, old: &str, body: &str) -> Result<Option<String>, String> {
        self.reload()?;
        let (title, text) = title_and_text(body);
        let title = checked(&title)?;
        let found = self.find(id);
        if let Some((board, (column, row))) = found {
            let card = &self.workspaces[board.0].boards[board.1].columns[column].cards[row];
            if title_and_text(&card.body()) != title_and_text(old) {
                let id = self.put_card(board, (column, row + 1), body)?;
                return Ok(Some(id));
            }
        } else {
            return Err("this card is gone, so u brings the text back".to_string());
        }
        let page = Page {
            title,
            text,
            ..self.page(id)?
        };
        self.write(BTreeMap::from([(id.to_string(), Some(page.to_text()))]))?;
        Ok(None)
    }

    pub fn delete_card(&mut self, id: &str) -> Result<(), String> {
        self.check()?;
        self.write(BTreeMap::from([(id.to_string(), None)]))
    }

    /// Where a card is.
    pub fn find(&self, id: &str) -> Option<((usize, usize), Place)> {
        for (w, workspace) in self.workspaces.iter().enumerate() {
            for (b, board) in workspace.boards.iter().enumerate() {
                for (c, column) in board.columns.iter().enumerate() {
                    if let Some(row) = column.cards.iter().position(|card| card.id == id) {
                        return Some(((w, b), (c, row)));
                    }
                }
            }
        }
        None
    }

    /// The path for a new file or folder, which no other one has.
    fn free_id(&self, folder: &str, name: &str, or: &str) -> String {
        let name = file_name(name);
        let name = if name.is_empty() { or } else { &name };
        let start = if folder.is_empty() {
            name.to_string()
        } else {
            format!("{folder}/{name}")
        };
        let is_free = |id: &String| {
            last_part(id) != BOARD
                && last_part(id) != WORKSPACE
                && !self.path(id).exists()
                && !self.dir.join(id).exists()
        };
        let others = (2..).map(|number| format!("{start}-{number}"));
        let mut ids = std::iter::once(start.clone()).chain(others);
        ids.find(is_free).unwrap_or(start)
    }

    pub fn name(&self, item: Item) -> &str {
        match item {
            Item::Workspace(w) => &self.workspaces[w].name,
            Item::Board(w, b) => &self.workspaces[w].boards[b].name,
            Item::Column(w, b, c) => &self.workspaces[w].boards[b].columns[c].name,
        }
    }

    pub fn card_count(&self, item: Item) -> usize {
        match item {
            Item::Workspace(w) => self.workspaces[w].card_count(),
            Item::Board(w, b) => self.workspaces[w].boards[b].card_count(),
            Item::Column(w, b, c) => self.workspaces[w].boards[b].columns[c].cards.len(),
        }
    }

    /// Adds something new at this place, and what is there now comes after it.
    pub fn add_item(&mut self, item: Item, name: &str) -> Result<(), String> {
        self.check()?;
        let name = checked(name)?;
        match item {
            Item::Workspace(w) => {
                let id = self.free_id("", &name, "workspace-1");
                self.put_workspace(Workspace::new(&id, &name, 0.0), w)
            }
            Item::Board(w, b) => {
                let id = self.free_id(&self.workspaces[w].id, &name, "board-1");
                self.put_board(Board::new(id, &name, 0.0), (w, b))
            }
            Item::Column(w, b, c) => {
                let mut board = self.workspaces[w].boards[b].clone();
                let start = or(&file_name(&name), "column").to_string();
                let is_free = |id: &String| board.columns.iter().all(|column| column.id != *id);
                let others = (2..).map(|number| format!("{start}-{number}"));
                let mut ids = std::iter::once(start.clone()).chain(others);
                let column = Column {
                    id: ids.find(is_free).unwrap_or(start),
                    name,
                    cards: Vec::new(),
                };
                board.columns.insert(c, column);
                self.save_board(&board)
            }
        }
    }

    pub fn rename_item(&mut self, item: Item, name: &str) -> Result<(), String> {
        self.check()?;
        let name = checked(name)?;
        match item {
            Item::Workspace(w) => {
                let mut workspace = self.workspaces[w].clone();
                workspace.name = name;
                let id = format!("{}/{WORKSPACE}", workspace.id);
                let text = self.workspace_text(&workspace)?;
                self.write(BTreeMap::from([(id, Some(text))]))
            }
            Item::Board(w, b) => {
                let mut board = self.workspaces[w].boards[b].clone();
                board.name = name;
                self.save_board(&board)
            }
            Item::Column(w, b, c) => {
                let mut board = self.workspaces[w].boards[b].clone();
                board.columns[c].name = name;
                self.save_board(&board)
            }
        }
    }

    /// Moves it among those next to it, to the place with this index.
    pub fn move_item(&mut self, item: Item, to: usize) -> Result<(), String> {
        self.check()?;
        match item {
            Item::Workspace(w) => self.put_workspace(self.workspaces[w].clone(), to),
            Item::Board(w, b) => self.put_board(self.workspaces[w].boards[b].clone(), (w, to)),
            Item::Column(w, b, c) => {
                let mut board = self.workspaces[w].boards[b].clone();
                let column = board.columns.remove(c);
                board.columns.insert(to, column);
                self.save_board(&board)
            }
        }
    }

    /// Removes it with its cards. One of each has to stay.
    pub fn remove_item(&mut self, item: Item) -> Result<(), String> {
        self.check()?;
        let mut texts = BTreeMap::new();
        let mut remove = |board: &Board| {
            let cards = board.columns.iter().flat_map(|column| &column.cards);
            texts.extend(cards.map(|card| (card.id.clone(), None)));
            texts.insert(format!("{}/{BOARD}", board.id), None);
        };
        let last = |kind: &str| Err(format!("this is the last {kind}, so it stays"));
        match item {
            Item::Workspace(_) if self.workspaces.len() == 1 => return last("workspace"),
            Item::Workspace(w) => {
                let workspace = &self.workspaces[w];
                workspace.boards.iter().for_each(&mut remove);
                texts.insert(format!("{}/{WORKSPACE}", workspace.id), None);
            }
            Item::Board(w, _) if self.workspaces[w].boards.len() == 1 => {
                return last("board of the workspace");
            }
            Item::Board(w, b) => remove(&self.workspaces[w].boards[b]),
            Item::Column(w, b, c) => {
                let mut board = self.workspaces[w].boards[b].clone();
                if !board.columns[c].cards.is_empty() {
                    return Err("this column has cards: move them first".to_string());
                }
                if board.columns.len() == 1 {
                    return last("column of the board");
                }
                board.columns.remove(c);
                return self.save_board(&board);
            }
        }
        // What is only on screen has no file to delete.
        texts.retain(|id, _| self.path(id).exists());
        self.forget(item);
        self.write(texts)
    }

    /// Forgets it, so that its missing files are not written again.
    fn forget(&mut self, item: Item) {
        match item {
            Item::Workspace(w) => drop(self.workspaces.remove(w)),
            Item::Board(w, b) => drop(self.workspaces[w].boards.remove(b)),
            Item::Column(..) => {}
        }
    }

    fn save_board(&mut self, board: &Board) -> Result<(), String> {
        let id = format!("{}/{BOARD}", board.id);
        let text = self.board_text(board)?;
        self.write(BTreeMap::from([(id, Some(text))]))
    }

    fn put_workspace(&mut self, mut workspace: Workspace, to: usize) -> Result<(), String> {
        let others = self.workspaces.iter().filter(|it| it.id != workspace.id);
        let mut others: Vec<_> = others.cloned().collect();
        let orders: Vec<_> = others.iter().map(|it| it.order).collect();
        let (order, moved) = place(&orders, to);
        workspace.order = order;
        let count = moved.len();
        for (other, order) in others.iter_mut().zip(moved) {
            other.order = order;
        }
        let mut texts = BTreeMap::new();
        for it in others.iter().take(count).chain([&workspace]) {
            let text = self.workspace_text(it)?;
            texts.insert(format!("{}/{WORKSPACE}", it.id), Some(text));
        }
        for board in &workspace.boards {
            let text = self.board_text(board)?;
            texts.insert(format!("{}/{BOARD}", board.id), Some(text));
        }
        self.write(texts)
    }

    fn put_board(&mut self, mut board: Board, (w, to): (usize, usize)) -> Result<(), String> {
        let others = self.workspaces[w].boards.iter();
        let mut others: Vec<_> = others.filter(|it| it.id != board.id).cloned().collect();
        let orders: Vec<_> = others.iter().map(|it| it.order).collect();
        let (order, moved) = place(&orders, to);
        board.order = order;
        let count = moved.len();
        for (other, order) in others.iter_mut().zip(moved) {
            other.order = order;
        }
        let mut texts = BTreeMap::new();
        for it in others.iter().take(count).chain([&board]) {
            texts.insert(format!("{}/{BOARD}", it.id), Some(self.board_text(it)?));
        }
        self.write(texts)
    }
}

/// The number that puts something at an index among others, and new numbers for
/// them if there is no room. Usually only the one that moves needs a new one.
fn place(others: &[f64], index: usize) -> (f64, Vec<f64>) {
    let index = index.min(others.len());
    let before = index.checked_sub(1).map(|index| others[index]);
    let order = match (before, others.get(index)) {
        (None, None) => 1.0,
        (Some(before), None) => before.floor() + 1.0,
        (None, Some(after)) => after.ceil() - 1.0,
        (Some(before), Some(after)) => {
            let whole = before.floor() + 1.0;
            if whole < *after {
                whole
            } else {
                before / 2.0 + after / 2.0
            }
        }
    };
    let fits = order.is_finite()
        && before.is_none_or(|before| before < order)
        && others.get(index).is_none_or(|after| order < *after)
        // Numbers that people can read.
        && order.to_string().len() <= 12;
    if fits {
        return (order, Vec::new());
    }
    let number = |index: usize| index as f64 + 1.0;
    let moved = (0..others.len()).map(|other| number(other + usize::from(other >= index)));
    (number(index), moved.collect())
}

/// The columns in the text of a board, as `- id: name`.
fn read_columns(text: &str) -> Vec<Column> {
    let mut columns: Vec<Column> = Vec::new();
    for (id, name) in text.lines().filter_map(read_column) {
        match columns.iter_mut().find(|column| column.id == id) {
            // A sync can keep the names of both computers.
            Some(column) => column.name = name,
            None => columns.push(Column {
                id,
                name,
                cards: Vec::new(),
            }),
        }
    }
    columns
}

/// People can leave out the id.
fn read_column(line: &str) -> Option<(String, String)> {
    let line = line.strip_prefix("- ")?.trim();
    if let Some((id, name)) = line.split_once(": ")
        && !id.is_empty()
        && file_name(id) == id
    {
        return Some((id.to_string(), name.trim().to_string()));
    }
    let id = file_name(line);
    (!id.is_empty()).then(|| (id, line.to_string()))
}

/// Puts the columns where they were in the text, and keeps the rest.
fn write_columns(text: &str, columns: &[Column]) -> String {
    let mut lines: Vec<_> = text.lines().map(String::from).collect();
    let is_column = |line: &String| read_column(line).is_some();
    let place = lines.iter().position(is_column);
    lines.retain(|line| !is_column(line));
    let place = place.unwrap_or(lines.len());
    let columns = columns.iter();
    let columns = columns.map(|column| format!("- {}: {}", column.id, column.name));
    lines.splice(place..place, columns);
    lines.join("\n")
}

/// A name for a file: letters and digits of any language, and `-` between them.
fn file_name(name: &str) -> String {
    let mut result = String::new();
    for character in name.to_lowercase().chars() {
        if character.is_alphanumeric() {
            result.push(character);
        } else if !result.is_empty() && !result.ends_with('-') {
            result.push('-');
        }
    }
    let result: String = result.chars().take(NAME_LENGTH).collect();
    result.trim_end_matches('-').to_string()
}

fn checked(name: &str) -> Result<String, String> {
    match name.trim() {
        "" => Err("the name is empty".to_string()),
        name => Ok(name.to_string()),
    }
}

fn or<'a>(text: &'a str, default: &'a str) -> &'a str {
    if text.is_empty() { default } else { text }
}

fn last_part(id: &str) -> &str {
    Path::new(id)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(id)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::files::tests::TempDir;

    const TASKS: (usize, usize) = (0, 0);

    fn boards(dir: &TempDir) -> Boards {
        Boards::load(dir.0.clone()).unwrap()
    }

    /// The titles in each column of the first board.
    pub fn titles(boards: &Boards) -> Vec<Vec<&str>> {
        let columns = boards.workspaces[0].boards[0].columns.iter();
        let titles = columns.map(|column| column.cards.iter().map(|card| &*card.title).collect());
        titles.collect()
    }

    fn names(boards: &Boards) -> Vec<(&str, Vec<&str>)> {
        let workspaces = boards.workspaces.iter();
        let names = workspaces.map(|workspace| {
            let boards = workspace.boards.iter().map(|board| &*board.name);
            (&*workspace.name, boards.collect())
        });
        names.collect()
    }

    #[test]
    fn nothing_is_written_until_something_changes() {
        let dir = TempDir::new("boards-new");
        let mut boards = boards(&dir);
        assert_eq!(names(&boards).len(), 2);
        assert!(!dir.0.exists());
        let id = boards.add_card(TASKS, (0, 0), "Water the plants").unwrap();
        assert_eq!(id, "personal/tasks/water-the-plants");
        assert_eq!(
            dir.read("personal/tasks/water-the-plants.md"),
            "---\ncolumn: to-do\norder: 1\n---\n# Water the plants\n"
        );
        assert_eq!(
            dir.read("work/tasks/board.md"),
            "---\norder: 1\n---\n# 課題 Tasks\n\n- to-do: 未着手 To do\n- doing: 進行中 Doing\n- done: 完了 Done\n"
        );
        assert_eq!(
            dir.read("work/workspace.md"),
            "---\norder: 2\n---\n# 仕事 Work\n"
        );
        assert!(boards.undo().unwrap());
        assert!(!dir.0.join("personal").exists() && !dir.0.join("work").exists());
        assert!(boards.undo().unwrap());
        assert_eq!(titles(&boards)[0], ["Water the plants"]);
    }

    #[test]
    fn moving_a_card_changes_only_its_file() {
        let dir = TempDir::new("boards-move");
        let mut boards = boards(&dir);
        for (row, title) in ["a", "b", "c", "d"].iter().enumerate() {
            boards.add_card(TASKS, (0, row), title).unwrap();
        }
        let read = |name: &str| dir.read(&format!("personal/tasks/{name}.md"));
        let before = ["b", "c", "d"].map(read);
        boards.move_card(TASKS, (0, 0), (0, 2)).unwrap();
        assert_eq!(titles(&boards)[0], ["b", "c", "a", "d"]);
        boards.move_card(TASKS, (0, 2), (1, 0)).unwrap();
        assert_eq!(titles(&boards)[..2], [vec!["b", "c", "d"], vec!["a"]]);
        assert_eq!(["b", "c", "d"].map(read), before);
        assert!(boards.undo().unwrap());
        assert_eq!(titles(&boards)[0], ["b", "c", "a", "d"]);
        // Always between the same two, until there is no room.
        for _ in 0..60 {
            boards.move_card(TASKS, (0, 2), (0, 1)).unwrap();
            assert!(read("a").len() < 60 && read("c").len() < 60);
        }
        assert_eq!(titles(&boards)[0], ["b", "c", "a", "d"]);
    }

    #[test]
    fn files_written_by_hand_are_shown() {
        let dir = TempDir::new("boards-hand");
        dir.write("home/garden/a.md", "Plant tomatoes\n");
        dir.write("home/garden/b.md", "---\ncolumn: Doing\n---\n");
        dir.write("home/garden/c.md", "---\ncolumn: In review\n---\n# c\n");
        dir.write("home/garden/.d.md.tmp", "half");
        fs::write(dir.0.join("home/garden/e.md"), [0xff, 0xfe]).unwrap();
        fs::create_dir_all(dir.0.join("empty/empty")).unwrap();
        let mut boards = boards(&dir);
        assert_eq!(boards.unreadable, ["home/garden/e.md"]);
        assert_eq!(names(&boards), [("home", vec!["garden"])]);
        assert_eq!(
            titles(&boards),
            [vec!["Plant tomatoes"], vec!["b"], vec![], vec!["c"]]
        );
        // Cards without a number get one when it is needed.
        boards.add_card(TASKS, (0, 0), "first").unwrap();
        boards.add_card(TASKS, (0, 2), "last").unwrap();
        assert_eq!(titles(&boards)[0], ["first", "Plant tomatoes", "last"]);
        assert!(
            dir.read("home/garden/board.md")
                .contains("- in-review: In review")
        );
        let text = "about this board\n\n- One\n- two: Two: too\n- Two\n\nend";
        dir.write("home/garden/board.md", text);
        boards.reload().unwrap();
        let columns = &boards.workspaces[0].boards[0].columns;
        let columns: Vec<_> = columns.iter().map(|it| (&*it.id, &*it.name)).collect();
        assert_eq!(columns[..2], [("one", "One"), ("two", "Two")]);
        boards.rename_item(Item::Column(0, 0, 0), "1").unwrap();
        let text = dir.read("home/garden/board.md");
        assert!(text.contains("- one: 1\n- two: Two\n"), "{text}");
        assert!(text.ends_with("\n\nend\n") && text.starts_with("---\n") | text.starts_with("# "));
    }

    #[test]
    fn everything_can_be_arranged() {
        let dir = TempDir::new("boards-arrange");
        let mut boards = boards(&dir);
        boards.add_item(Item::Workspace(1), "学校 School").unwrap();
        boards.add_item(Item::Board(0, 1), "Tasks").unwrap();
        boards.add_item(Item::Board(0, 0), "board").unwrap();
        assert!(dir.0.join("personal/board-2/board.md").exists());
        let all = |boards: &Boards| {
            let names = names(boards).into_iter();
            let names = names.map(|(name, boards)| format!("{name}: {}", boards.join(", ")));
            names.collect::<Vec<_>>()
        };
        assert_eq!(
            all(&boards),
            [
                "個人 Personal: board, 課題 Tasks, Tasks",
                "学校 School: 課題 Tasks",
                "仕事 Work: 課題 Tasks"
            ]
        );
        boards.move_item(Item::Workspace(2), 0).unwrap();
        boards.move_item(Item::Board(1, 0), 2).unwrap();
        boards.rename_item(Item::Board(1, 2), "Plans").unwrap();
        boards.rename_item(Item::Workspace(0), "Job").unwrap();
        assert_eq!(
            all(&boards)[..2],
            ["Job: 課題 Tasks", "個人 Personal: 課題 Tasks, Tasks, Plans"]
        );

        // A column keeps its cards under any name.
        let id = boards.add_card((0, 0), (1, 0), "x").unwrap();
        boards.rename_item(Item::Column(0, 0, 1), "Now").unwrap();
        boards.add_item(Item::Column(0, 0, 0), "Doing").unwrap();
        boards.move_item(Item::Column(0, 0, 2), 0).unwrap();
        assert_eq!(boards.find(&id), Some(((0, 0), (0, 0))));
        let columns = |boards: &Boards| {
            let columns = boards.workspaces[0].boards[0].columns.iter();
            columns
                .map(|it| format!("{} {}", it.id, it.name))
                .collect::<Vec<_>>()
        };
        let expected = [
            "doing Now",
            "doing-2 Doing",
            "to-do 未着手 To do",
            "done 完了 Done",
        ];
        assert_eq!(columns(&boards), expected);
        assert!(boards.remove_item(Item::Column(0, 0, 0)).is_err());
        boards.remove_item(Item::Column(0, 0, 1)).unwrap();
        assert_eq!(columns(&boards).len(), 3);

        assert!(boards.remove_item(Item::Board(0, 0)).is_err());
        dir.write("work/tasks/photo.txt", "not ours");
        boards.remove_item(Item::Workspace(0)).unwrap();
        assert_eq!((boards.workspaces.len(), boards.find(&id)), (2, None));
        assert_eq!(dir.read("work/tasks/photo.txt"), "not ours");
        boards.undo().unwrap();
        assert_eq!(boards.find(&id), Some(((0, 0), (0, 0))));
        boards.remove_item(Item::Board(1, 1)).unwrap();
        assert!(!dir.0.join("personal/tasks-2").exists());
        for name in ["", "  "] {
            assert!(boards.add_item(Item::Workspace(0), name).is_err());
        }
    }

    #[test]
    fn changes_from_outside_are_kept() {
        let dir = TempDir::new("boards-outside");
        let mut boards = boards(&dir);
        let id = boards.add_card(TASKS, (0, 0), "a").unwrap();
        let path = format!("{id}.md");
        dir.write(&path, "---\ncolumn: done\ndue: soon\n---\n# a\n");
        assert!(boards.move_card(TASKS, (0, 0), (1, 0)).is_err());
        assert_eq!(titles(&boards)[2], ["a"]);
        // The text is still the same, so it can be saved.
        assert_eq!(
            boards
                .edit_card(&id, "# a\n", "# b\n\n- [x] c\n- [ ] d\n")
                .unwrap(),
            None
        );
        let text = "---\ncolumn: done\ndue: soon\n---\n# b\n\n- [x] c\n- [ ] d\n";
        assert_eq!(dir.read(&path), text);
        assert_eq!(
            boards.workspaces[0].boards[0].columns[2].cards[0].boxes(),
            (1, 2)
        );
        dir.write(&path, &text.replace("# b", "# theirs"));
        assert!(boards.undo().is_err());
        let copy = boards.edit_card(&id, "# b\n", "# mine\n").unwrap();
        assert_eq!(copy.as_deref(), Some("personal/tasks/mine"));
        assert_eq!(titles(&boards)[2], ["theirs", "mine"]);
        assert!(boards.edit_card(&id, "# theirs\n", "\n").is_err());
    }

    #[test]
    fn names_of_files() {
        for (name, file) in [
            ("Call the bank!", "call-the-bank"),
            ("../../etc/passwd", "etc-passwd"),
            ("日本語 テスト", "日本語-テスト"),
            ("?!", ""),
        ] {
            assert_eq!(file_name(name), file);
        }
        assert!(file_name(&"long ".repeat(50)).len() <= NAME_LENGTH);
    }
}
