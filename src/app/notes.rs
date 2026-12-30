//! What the keys do on the notes screen.

use std::collections::BTreeSet;

use ratatui::layout::Position;

use super::prompt::{Prompt, PromptKind};
use super::suggest::Suggestions;
use super::{App, match_index};
use crate::editor::{Editor, Mode, Register};
use crate::input::Input;
use crate::keys::{Action, Command};
use crate::notes::{Saved, file_name, join, links, parent, target};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Tree,
    Text,
    Backlinks,
    /// Only next to a note for a day, or the review of a week.
    Day,
}

impl Pane {
    const ALL: [Pane; 4] = [Pane::Tree, Pane::Text, Pane::Backlinks, Pane::Day];
}

/// The note in the editor.
pub struct OpenNote {
    pub id: String,
    pub editor: Editor,
    /// The editor's text when it was last the same as the file.
    saved: String,
}

/// The state of the notes screen.
pub struct NotesView {
    pub closed: BTreeSet<String>,
    /// Selected row of the tree.
    pub row: usize,
    /// Selected backlink.
    pub link: usize,
    /// Selected line of the day or week.
    pub day_row: usize,
    /// The notes written in the week of the open review.
    pub written: Vec<String>,
    pub pane: Pane,
    pub open: Option<OpenNote>,
    pub suggestions: Option<Suggestions>,
    /// The line and column where the user closed the suggestions.
    pub(super) dismissed: Option<(usize, usize)>,
    /// Where the last click in the text was, until a key is pressed.
    pub(super) clicked: Option<Position>,
    search: String,
    /// The last deleted note, for `u`.
    deleted: Option<(String, String)>,
}

impl NotesView {
    pub fn new() -> Self {
        Self {
            closed: BTreeSet::new(),
            row: 0,
            link: 0,
            day_row: 0,
            written: Vec::new(),
            pane: Pane::Tree,
            open: None,
            suggestions: None,
            dismissed: None,
            clicked: None,
            search: String::new(),
            deleted: None,
        }
    }

    pub fn is_inserting(&self) -> bool {
        let editor = self.open.as_ref().map(|open| &open.editor);
        self.pane == Pane::Text && editor.is_some_and(|editor| editor.mode == Mode::Insert)
    }
}

impl App {
    /// Reads the notes again, and shows the selected one.
    pub(super) fn refresh_notes(&mut self) {
        if !self.save_note() {
            return;
        }
        if let Err(error) = self.vault.reload() {
            self.message = Some(error);
        }
        let open = self.notes.open.as_ref().map(|open| open.id.clone());
        match open.filter(|id| self.vault.text(id).is_some()) {
            Some(id) => {
                self.reopen_note(&id);
                self.select_note(&id);
            }
            None => {
                self.notes.open = None;
                self.notes.pane = Pane::Tree;
                self.select_row(self.notes.row);
            }
        }
        if let Some(file) = self.vault.unreadable.first() {
            self.message = Some(format!("not a text file, so it is left out: {file}"));
        }
    }

    /// Saves the open note if it changed. Returns false if that failed.
    pub(super) fn save_note(&mut self) -> bool {
        let Some(open) = &mut self.notes.open else {
            return true;
        };
        let text = open.editor.text();
        if text == open.saved {
            return true;
        }
        match self.vault.save(&open.id, &text) {
            Ok(Saved::Done) => open.saved = text,
            Ok(Saved::Copied(copy)) => {
                let id = open.id.clone();
                self.message = Some(format!("{id} changed on disk, your text is in {copy}"));
                self.reopen_note(&id);
            }
            Err(error) => {
                self.message = Some(error);
                return false;
            }
        }
        true
    }

    /// Shows a note in the editor.
    fn reopen_note(&mut self, id: &str) {
        self.load_note(id);
        self.update_week();
    }

    /// Loads a note into the editor, unless it is already there unchanged.
    fn load_note(&mut self, id: &str) {
        let text = self.vault.text(id).unwrap_or_default();
        let register = match &mut self.notes.open {
            Some(open) => {
                if open.id == id && Editor::new(text, Register::default()).text() == open.saved {
                    return;
                }
                std::mem::take(&mut open.editor.register)
            }
            None => Register::default(),
        };
        let editor = Editor::new(text, register);
        self.notes.open = Some(OpenNote {
            id: id.to_string(),
            saved: editor.text(),
            editor,
        });
        self.notes.link = 0;
        self.notes.day_row = 0;
        if self.notes.pane == Pane::Day && !self.has_day_pane() {
            self.notes.pane = Pane::Text;
        }
    }

    fn panes(&self) -> usize {
        Pane::ALL.len() - usize::from(!self.has_day_pane())
    }

    fn has_day_pane(&self) -> bool {
        self.journal_day().is_some() || self.review_week().is_some()
    }

    /// Selects a row of the tree. A note also opens, once the last one is saved.
    pub(super) fn select_row(&mut self, row: usize) {
        let rows = self.vault.tree(&self.notes.closed);
        self.notes.row = row.min(rows.len().saturating_sub(1));
        if let Some(row) = rows.get(self.notes.row)
            && row.open.is_none()
            && self.save_note()
        {
            self.reopen_note(&row.id);
        }
    }

    pub(super) fn select_note(&mut self, id: &str) {
        if let Some(row) = self.reveal(id) {
            self.select_row(row);
        }
    }

    /// Opens the folders around a note or folder, and returns its row.
    fn reveal(&mut self, id: &str) -> Option<usize> {
        let mut folder = parent(id);
        while !folder.is_empty() {
            self.notes.closed.remove(folder);
            folder = parent(folder);
        }
        let rows = self.vault.tree(&self.notes.closed);
        rows.iter().position(|row| row.id == id)
    }

    pub(super) fn on_notes_command(&mut self, command: Command) {
        let pane = self.notes.pane as usize;
        let times = command.times() as usize;
        let count = self.panes();
        match command.action {
            Action::NextPane => return self.focus_pane(pane + times),
            Action::PreviousPane => return self.focus_pane(pane + count - times % count),
            Action::Today => {
                let name = self.today.to_string();
                return self.open_or_create(&join("journal", &name));
            }
            Action::NextWord => return self.open_review(),
            Action::Search => {
                self.prompt = Some(Prompt::new(PromptKind::Search, ""));
                return;
            }
            Action::SearchNext => return self.find_note(times, true),
            Action::SearchPrevious => return self.find_note(times, false),
            _ => {}
        }
        match self.notes.pane {
            Pane::Tree => self.on_tree_command(command),
            Pane::Text => {
                if command.action == Action::Open {
                    self.follow_link();
                }
            }
            Pane::Backlinks => self.on_backlinks_command(command),
            Pane::Day => self.on_day_command(command),
        }
    }

    pub(super) fn focus_pane(&mut self, pane: usize) {
        self.notes.pane = Pane::ALL[pane % self.panes()];
        if self.notes.open.is_none() {
            self.notes.pane = Pane::Tree;
        }
    }

    fn on_backlinks_command(&mut self, command: Command) {
        let Some(open) = &self.notes.open else {
            return;
        };
        let backlinks = self.vault.backlinks(&open.id);
        if let Some(row) = command.move_in_list(self.notes.link, backlinks.len()) {
            self.notes.link = row;
        } else if command.action == Action::Open
            && let Some(id) = backlinks.get(self.notes.link)
        {
            self.notes.pane = Pane::Text;
            self.select_note(id);
        }
    }

    fn on_tree_command(&mut self, command: Command) {
        let rows = self.vault.tree(&self.notes.closed);
        if let Some(row) = command.move_in_list(self.notes.row, rows.len()) {
            return self.select_row(row);
        }
        let selected = rows.get(self.notes.row);
        // New notes go in the selected folder, or next to the selected note.
        let folder = selected.map_or("", |row| match row.open {
            Some(_) => &row.id,
            None => parent(&row.id),
        });
        let folder = join(folder, "");
        match command.action {
            Action::Add => {
                self.prompt = Some(Prompt::new(PromptKind::NewNote, &folder));
                return;
            }
            Action::AddFolder => {
                self.prompt = Some(Prompt::new(PromptKind::NewFolder, &folder));
                return;
            }
            Action::Undo => return self.restore_note(),
            _ => {}
        }
        let Some(row) = selected else {
            return;
        };
        match (command.action, row.open) {
            (Action::Open | Action::Right, Some(false)) => {
                self.notes.closed.remove(&row.id);
            }
            (Action::Open | Action::Left, Some(true)) => {
                self.notes.closed.insert(row.id.clone());
            }
            (Action::Left, _) => {
                let folder = rows.iter().position(|other| other.id == parent(&row.id));
                if let Some(folder) = folder {
                    self.select_row(folder);
                }
            }
            (Action::Open | Action::Right, None) => self.notes.pane = Pane::Text,
            (Action::Edit, None) => self.write_at_end(),
            (Action::Rename, None) => {
                self.prompt = Some(Prompt::new(PromptKind::Rename(row.id.clone()), &row.id));
            }
            (Action::Rename, Some(_)) => {
                self.message = Some("only notes can be renamed here".to_string());
            }
            (Action::Delete, _) if command.times() > 1 => {
                self.message = Some("dd deletes one note at a time".to_string());
            }
            (Action::Delete, Some(_)) => {
                self.message = self.vault.delete_folder(&row.id).err();
                self.select_row(self.notes.row);
            }
            (Action::Delete, None) => self.delete_note(&row.id),
            _ => {}
        }
    }

    fn delete_note(&mut self, id: &str) {
        self.message = Some(match self.vault.delete(id) {
            Ok(text) => {
                self.notes.open = None;
                self.notes.deleted = Some((id.to_string(), text));
                "deleted, u to undo".to_string()
            }
            Err(error) => error,
        });
        self.select_row(self.notes.row);
    }

    fn restore_note(&mut self) {
        let Some((id, text)) = self.notes.deleted.take() else {
            return;
        };
        match self.vault.create(&id, &text) {
            Ok(()) => self.select_note(&id),
            Err(error) => {
                self.message = Some(error);
                self.notes.deleted = Some((id, text));
            }
        }
    }

    /// Opens a new line at the end of the note, ready to type.
    fn write_at_end(&mut self) {
        if let Some(open) = &mut self.notes.open {
            self.notes.pane = Pane::Text;
            open.editor.start_at_end();
        }
    }

    fn open_or_create(&mut self, id: &str) {
        let existing = self.vault.resolve(id, id);
        let is_new = existing.is_none();
        let id = existing.unwrap_or_else(|| id.to_string());
        if is_new {
            let title = format!("# {}\n", file_name(&id));
            if let Err(error) = self.vault.create(&id, &title) {
                self.message = Some(error);
                return;
            }
            self.message = Some(format!("new note: {id}"));
        }
        self.select_note(&id);
        self.notes.pane = Pane::Text;
        if is_new {
            self.write_at_end();
        }
    }

    /// The note in the link at the cursor, or else in the next one on the line.
    pub(super) fn link_at_cursor(&self, or_next: bool) -> Option<String> {
        let open = self.notes.open.as_ref()?;
        let lines = open.editor.area.lines();
        let (row, column) = open.editor.cursor();
        let line_start: usize = lines[..row].iter().map(|line| line.len() + 1).sum();
        let before: usize = lines[row].chars().take(column).map(char::len_utf8).sum();
        let line_end = line_start + lines[row].len();
        let text = lines.join("\n");
        let link = links(&text)
            .into_iter()
            .find(|link| link.end + 2 > line_start + before && link.start < line_end)
            .filter(|link| or_next || link.start <= line_start + before + 2)?;
        let name = target(&text[link]).trim().trim_end_matches(".md");
        (!name.is_empty()).then(|| name.to_string())
    }

    /// Follows a link. A link to a note that does not exist creates it.
    pub(super) fn follow_link(&mut self) {
        let Some(name) = self.link_at_cursor(true) else {
            self.message = Some("no [[link]] here".to_string());
            return;
        };
        let Some(open) = &self.notes.open else {
            return;
        };
        let name = name.as_str();
        let from = open.id.clone();
        let id = self.vault.resolve(name, &from).unwrap_or_else(|| {
            if name.contains('/') {
                name.to_string()
            } else {
                join(parent(&from), name)
            }
        });
        if self.save_note() {
            self.open_or_create(&id);
        }
    }

    pub(super) fn on_notes_prompt(&mut self, kind: PromptKind, input: &Input) {
        let text = input.text().trim();
        match kind {
            PromptKind::Search => {
                self.notes.search = text.to_lowercase();
                self.find_note(1, true);
            }
            PromptKind::NewNote => {
                let id = text.trim_end_matches(".md");
                if self.vault.text(id).is_some() {
                    self.message = Some(format!("{id} already exists"));
                } else {
                    self.open_or_create(id);
                }
            }
            PromptKind::NewFolder => match self.vault.create_folder(text) {
                Ok(()) => self.notes.row = self.reveal(text).unwrap_or(self.notes.row),
                Err(error) => self.message = Some(error),
            },
            PromptKind::Rename(old) => {
                let new = text.trim_end_matches(".md");
                if new == old || !self.save_note() {
                    return;
                }
                match self.vault.rename(&old, new) {
                    Ok(()) => {
                        self.notes.open = None;
                        self.select_note(new);
                    }
                    Err(error) => self.message = Some(error),
                }
            }
            _ => {}
        }
    }

    /// In the text, finds the next place in the note. Elsewhere, finds the next
    /// note with the text in its name or contents.
    fn find_note(&mut self, times: usize, forward: bool) {
        let search = self.notes.search.clone();
        if search.is_empty() {
            return;
        }
        let missing = Some(format!("not found: {search}"));
        if self.notes.pane == Pane::Text {
            if let Some(open) = &mut self.notes.open {
                for _ in 0..times {
                    if !open.editor.find(&search, forward) {
                        self.message = missing;
                        return;
                    }
                }
            }
            return;
        }
        let contains = |text: &str| text.to_lowercase().contains(&search);
        let all: Vec<_> = self.vault.ids().map(String::from).collect();
        let matches: Vec<_> = (0..all.len())
            .filter(|&index| {
                contains(&all[index]) || self.vault.text(&all[index]).is_some_and(contains)
            })
            .collect();
        if matches.is_empty() {
            self.message = missing;
            return;
        }
        let open = self.notes.open.as_ref().map(|open| &open.id);
        let current = all.iter().position(|id| Some(id) == open);
        let after = matches.partition_point(|&index| current.is_some_and(|open| index <= open));
        let before = matches.partition_point(|&index| current.is_some_and(|open| index < open));
        let index = match_index(matches.len(), (before, after), times, forward);
        self.select_note(&all[matches[index]]);
        if let Some(open) = &mut self.notes.open {
            open.editor.find(&search, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Tab;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;
    use crate::notes::tests::vault;

    fn notes_app(dir: &TempDir) -> App {
        vault(&TempDir(dir.0.join("notes")).keep());
        let mut app = app(dir);
        press(&mut app, "3gt");
        assert_eq!(app.tab, Tab::Notes);
        app
    }

    fn open(app: &App) -> &str {
        app.notes.open.as_ref().map_or("", |open| &open.id)
    }

    #[test]
    fn moving_in_the_tree_opens_notes() {
        let dir = TempDir::new("tree");
        let mut app = notes_app(&dir);
        for (keys, expected) in [
            ("j", "journal/2026-12-30"),
            ("2j", "study/LLM inference"),
            ("G", "ideas"),
            ("k", "study/computer basics"),
            ("h", "study/computer basics"),
        ] {
            press(&mut app, keys);
            assert_eq!(open(&app), expected, "{keys}");
        }
        // On the study folder: close it, and the notes in it are gone.
        press(&mut app, "hj");
        assert_eq!(open(&app), "ideas");
        press(&mut app, "kl");
        press(&mut app, "jl");
        assert_eq!(app.notes.pane, Pane::Text);
        assert_eq!(open(&app), "study/LLM inference");
    }

    #[test]
    fn insert_mode_takes_every_key() {
        let dir = TempDir::new("insert");
        let mut app = notes_app(&dir);
        type_keys(&mut app, "Gloq gt 1/\t.");
        assert!(app.notes.is_inserting());
        assert_eq!(dir.read("notes/ideas.md"), "Nothing yet\n");
        type_keys(&mut app, "\x1b");
        assert_eq!(dir.read("notes/ideas.md"), "Nothing yet\nq gt 1/ .\n");
        type_keys(&mut app, "dd");
        assert_eq!(dir.read("notes/ideas.md"), "Nothing yet\n");
        // Text copied in one note can go in another.
        press(&mut app, "^Whggjl");
        assert_eq!(open(&app), "journal/2026-12-30");
        press(&mut app, "p");
        assert!(
            dir.read("notes/journal/2026-12-30.md")
                .ends_with("q gt 1/ .\n")
        );
        press(&mut app, "gt");
        assert_eq!(app.tab, Tab::Graph);
    }

    #[test]
    fn opening_a_note_does_not_change_it() {
        let dir = TempDir::new("untouched");
        dir.write("notes/a.md", "no line end");
        let mut app = app(&dir);
        press(&mut app, "3gtljk^Whgtq");
        assert!(app.quit);
        assert_eq!(dir.read("notes/a.md"), "no line end");
    }

    #[test]
    fn links_can_be_followed_and_create_notes() {
        let dir = TempDir::new("follow");
        let mut app = notes_app(&dir);
        type_keys(&mut app, "jl\n");
        assert_eq!(open(&app), "study/computer basics");
        type_keys(&mut app, "\n");
        assert!(app.message.as_deref().unwrap().contains("no [[link]]"));
        type_keys(&mut app, "j$\n");
        assert_eq!(open(&app), "study/missing");
        type_keys(&mut app, "hello\x1b");
        assert_eq!(dir.read("notes/study/missing.md"), "# missing\nhello\n");
        // Its only backlink is the note we came from.
        type_keys(&mut app, "\t\n");
        assert_eq!(open(&app), "study/computer basics");
    }

    #[test]
    fn notes_and_folders_are_created_renamed_and_deleted() {
        let dir = TempDir::new("manage");
        let mut app = notes_app(&dir);
        type_keys(&mut app, "Aplans\n");
        type_keys(&mut app, "ggAold/x\n");
        assert!(dir.0.join("notes/journal/old/x").is_dir());
        type_keys(&mut app, "Gaidea two\ntext\x1b");
        assert_eq!(dir.read("notes/idea two.md"), "# idea two\ntext\n");
        press(&mut app, "^Wh");
        type_keys(&mut app, "r two\n");
        assert_eq!(open(&app), "idea two two");
        type_keys(&mut app, "dd");
        assert!(!dir.0.join("notes/idea two two.md").exists());
        type_keys(&mut app, "u");
        assert_eq!(dir.read("notes/idea two two.md"), "# idea two\ntext\n");
        type_keys(&mut app, "ggdd");
        assert!(app.message.as_deref().unwrap().contains("not empty"));
        type_keys(&mut app, "a../../x\n");
        assert!(app.message.is_some());
    }

    #[test]
    fn today_opens_the_journal() {
        let dir = TempDir::new("today");
        let mut app = app(&dir);
        press(&mut app, "3gtt");
        type_keys(&mut app, "woke up\x1b");
        let path = "notes/journal/2026-12-30.md";
        assert_eq!(dir.read(path), "# 2026-12-30\nwoke up\n");
        press(&mut app, "t");
        assert_eq!(dir.read(path), "# 2026-12-30\nwoke up\n");
        assert!(!app.notes.is_inserting());
    }

    #[test]
    fn search_looks_in_names_and_text() {
        let dir = TempDir::new("search-notes");
        let mut app = notes_app(&dir);
        type_keys(&mut app, "/COMPUTER\n");
        assert_eq!(open(&app), "journal/2026-12-30");
        type_keys(&mut app, "n");
        assert_eq!(open(&app), "study/LLM inference");
        type_keys(&mut app, "n");
        assert_eq!(open(&app), "study/computer basics");
        type_keys(&mut app, "n");
        assert_eq!(open(&app), "journal/2026-12-30");
        type_keys(&mut app, "N");
        assert_eq!(open(&app), "study/computer basics");
        type_keys(&mut app, "l/memory\n");
        let editor = &app.notes.open.as_ref().unwrap().editor;
        assert_eq!(editor.cursor(), (2, 6));
        type_keys(&mut app, "/nothing here\n");
        assert!(app.message.is_some());
    }

    #[test]
    fn outside_changes_are_shown_or_kept_apart() {
        let dir = TempDir::new("outside-notes");
        let mut app = notes_app(&dir);
        press(&mut app, "Ggt");
        dir.write("notes/ideas.md", "theirs\n");
        press(&mut app, "gT");
        let text = |app: &App| app.notes.open.as_ref().unwrap().editor.text();
        assert_eq!(text(&app), "theirs\n");
        dir.write("notes/ideas.md", "theirs again\n");
        press(&mut app, "lx");
        assert!(app.message.as_deref().unwrap().contains("ideas (copy 1)"));
        assert_eq!(dir.read("notes/ideas (copy 1).md"), "heirs\n");
        assert_eq!(text(&app), "theirs again\n");
    }

    #[test]
    fn quitting_waits_for_a_failed_save() {
        let dir = TempDir::new("quit");
        let mut app = notes_app(&dir);
        type_keys(&mut app, "Gloq");
        std::fs::remove_dir_all(dir.0.join("notes")).unwrap();
        std::fs::write(dir.0.join("notes"), "in the way").unwrap();
        press(&mut app, "^c");
        assert!(!app.quit && app.message.is_some());
        press(&mut app, "^c");
        assert!(app.quit);
    }
}
