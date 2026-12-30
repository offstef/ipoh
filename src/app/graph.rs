//! What the keys do on the graph screen.

use super::notes::Pane;
use super::prompt::{Prompt, PromptKind};
use super::{App, Tab};
use crate::graph::Graph;
use crate::keys::{Action, Command, Direction};

/// The state of the graph screen.
#[derive(Default)]
pub struct GraphView {
    pub graph: Graph,
    /// Index of the selected note.
    pub selected: usize,
    /// The folder shown, or an empty string for all notes.
    pub folder: String,
    /// How many times larger than the whole graph, in powers of 1.5.
    pub zoom: i32,
    search: String,
}

impl App {
    /// Draws the graph again from the files, keeping the selected note.
    pub(super) fn refresh_graph(&mut self) {
        let old = self.graph.graph.notes.get(self.graph.selected).cloned();
        let open = self.notes.open.as_ref().map(|open| open.id.clone());
        self.build_graph();
        let selected = open.or(old).and_then(|id| self.graph.graph.find(&id));
        self.graph.selected = selected.unwrap_or(0);
    }

    fn build_graph(&mut self) {
        self.graph.graph = Graph::new(&self.vault, &self.graph.folder);
        if self.graph.graph.notes.is_empty() && !self.graph.folder.is_empty() {
            self.graph.folder.clear();
            self.graph.graph = Graph::new(&self.vault, "");
        }
    }

    pub(super) fn on_graph_command(&mut self, command: Command) {
        let times = command.times() as usize;
        let count = self.graph.graph.notes.len();
        if count == 0 {
            return;
        }
        match command.action {
            Action::Left => self.move_in_graph(Direction::Left, times),
            Action::Right => self.move_in_graph(Direction::Right, times),
            Action::Up => self.move_in_graph(Direction::Up, times),
            Action::Down => self.move_in_graph(Direction::Down, times),
            Action::NextWord => self.graph.selected = (self.graph.selected + times) % count,
            Action::PreviousWord => {
                self.graph.selected = (self.graph.selected + count - times % count) % count;
            }
            Action::First => self.graph.selected = 0,
            Action::Last => self.graph.selected = count - 1,
            Action::ZoomIn => self.graph.zoom = (self.graph.zoom + 1).min(8),
            Action::ZoomOut => self.graph.zoom = (self.graph.zoom - 1).max(0),
            Action::Filter => self.next_folder(),
            Action::Open => {
                let id = self.graph.graph.notes[self.graph.selected].clone();
                self.show_tab(Tab::Notes);
                self.select_note(&id);
                self.notes.pane = Pane::Text;
            }
            Action::Search => self.prompt = Some(Prompt::new(PromptKind::Search, "")),
            Action::SearchNext => self.find_in_graph(true),
            Action::SearchPrevious => self.find_in_graph(false),
            _ => {}
        }
    }

    fn move_in_graph(&mut self, direction: Direction, times: usize) {
        for _ in 0..times {
            match self.graph.graph.next(self.graph.selected, direction) {
                Some(next) => self.graph.selected = next,
                None => break,
            }
        }
    }

    /// Goes through the folders at the top, and then all notes again.
    fn next_folder(&mut self) {
        let mut folders: Vec<_> = self
            .vault
            .ids()
            .filter_map(|id| id.split_once('/'))
            .map(|(folder, _)| folder)
            .collect();
        folders.dedup();
        let current = folders.iter().position(|&name| name == self.graph.folder);
        let next = folders.get(current.map_or(0, |index| index + 1));
        self.graph.folder = next.map_or(String::new(), |name| name.to_string());
        let id = self.graph.graph.notes[self.graph.selected].clone();
        self.build_graph();
        self.graph.selected = self.graph.graph.find(&id).unwrap_or(0);
    }

    pub(super) fn search_graph(&mut self, text: &str) {
        self.graph.search = text.to_lowercase();
        self.find_in_graph(true);
    }

    fn find_in_graph(&mut self, forward: bool) {
        let GraphView {
            graph,
            selected,
            search,
            ..
        } = &mut self.graph;
        if search.is_empty() {
            return;
        }
        match graph.search(search, *selected, forward) {
            Some(index) => *selected = index,
            None => self.message = Some(format!("not found: {search}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Tab;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;

    #[test]
    fn the_graph_follows_the_notes() {
        let dir = TempDir::new("graph-app");
        dir.write("notes/study/a.md", "[[b]]");
        dir.write("notes/study/b.md", "");
        dir.write("notes/c.md", "");
        let mut app = app(&dir);
        press(&mut app, "4gt");
        assert_eq!(app.graph.graph.notes.len(), 3);
        type_keys(&mut app, "/B\n");
        let selected = |app: &crate::app::App| app.graph.graph.notes[app.graph.selected].clone();
        assert_eq!(selected(&app), "study/b");
        press(&mut app, "f");
        assert_eq!(app.graph.graph.notes.len(), 2);
        assert_eq!(selected(&app), "study/b");
        press(&mut app, "f+++-");
        assert_eq!((app.graph.graph.notes.len(), app.graph.zoom), (3, 2));
        press(&mut app, "99h99l99j99k5w2bggG");
        type_keys(&mut app, "/a\n\n");
        assert_eq!(app.tab, Tab::Notes);
        assert_eq!(app.notes.open.as_ref().unwrap().id, "study/a");
    }

    #[test]
    fn no_notes_is_fine() {
        let dir = TempDir::new("graph-empty");
        let mut app = app(&dir);
        type_keys(&mut app, "4gthjklf+/\n\n");
        assert_eq!(app.tab, Tab::Graph);
    }
}
