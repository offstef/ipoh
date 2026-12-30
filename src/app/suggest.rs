//! What the note editor suggests while typing: notes after `[[`, tags after `#`
//! and things to insert after `/`.

use std::collections::HashMap;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::App;
use super::notes::Pane;
use crate::editor::Trigger;
use crate::markdown::tags;
use crate::notes::{check_name, file_name, parent};

/// More than anyone would look through.
const MOST: usize = 50;

/// What `/` inserts: the name, what it looks like, the lines, and where the
/// cursor goes in the first one.
const INSERTS: [(&str, &str, &str, usize); 3] = [
    (
        "table",
        "| a | b |",
        "|     |     |\n| --- | --- |\n|     |     |",
        2,
    ),
    ("code", "```", "```\n\n```", 3),
    ("checkbox", "- [ ]", "- [ ] ", 6),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    /// Shown on the right, such as the folder of a note.
    pub detail: String,
    /// What goes into the note.
    text: String,
    /// How far into it the cursor goes.
    cursor: usize,
}

pub struct Suggestions {
    trigger: Trigger,
    /// The column where the text to replace starts.
    pub start: usize,
    pub items: Vec<Suggestion>,
    pub row: usize,
}

impl App {
    /// Takes a key for the open suggestions. Returns false if it is not one.
    pub(super) fn on_suggestion_key(&mut self, key: KeyEvent) -> bool {
        let Some(suggestions) = &mut self.notes.suggestions else {
            return false;
        };
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let count = suggestions.items.len();
        match key.code {
            KeyCode::Down => suggestions.row = (suggestions.row + 1) % count,
            KeyCode::Up => suggestions.row = (suggestions.row + count - 1) % count,
            KeyCode::Char('n') if control => suggestions.row = (suggestions.row + 1) % count,
            KeyCode::Char('p') if control => {
                suggestions.row = (suggestions.row + count - 1) % count;
            }
            KeyCode::Char('e') if control => {
                self.notes.dismissed = self.suggestion_place();
                self.notes.suggestions = None;
            }
            KeyCode::Enter | KeyCode::Tab => self.accept_suggestion(None),
            _ => return false,
        }
        true
    }

    /// The line and column that the suggestions are for.
    fn suggestion_place(&self) -> Option<(usize, usize)> {
        let start = self.notes.suggestions.as_ref()?.start;
        Some((self.notes.open.as_ref()?.editor.cursor().0, start))
    }

    /// Puts the selected suggestion, or the one in a row, into the note.
    pub(super) fn accept_suggestion(&mut self, row: Option<usize>) {
        let Some(suggestions) = self.notes.suggestions.take() else {
            return;
        };
        let item = suggestions.items.get(row.unwrap_or(suggestions.row));
        if let (Some(item), Some(open)) = (item, &mut self.notes.open) {
            let start = suggestions.start;
            match suggestions.trigger {
                Trigger::Link => open.editor.complete(start, &item.text, "]]"),
                Trigger::Tag => open.editor.complete(start, &item.text, ""),
                // The `/` goes too.
                Trigger::Insert => {
                    open.editor.put_lines(start - 1, &item.text, item.cursor);
                    if item.text.starts_with('|') {
                        open.editor.keep_apart();
                    }
                }
            }
        }
    }

    /// Looks again after a key was typed in the note.
    pub(super) fn update_suggestions(&mut self, key: KeyEvent) {
        self.notes.suggestions = None;
        let typed = match key.code {
            KeyCode::Char(_) => !key.modifiers.contains(KeyModifiers::CONTROL),
            KeyCode::Backspace => true,
            _ => false,
        };
        if !typed || self.notes.pane != Pane::Text {
            return;
        }
        let Some(open) = &self.notes.open else {
            return;
        };
        let Some((trigger, start, text)) = open.editor.trigger() else {
            self.notes.dismissed = None;
            return;
        };
        if self.notes.dismissed == Some((open.editor.cursor().0, start)) {
            return;
        }
        let mut items = match trigger {
            Trigger::Link => self.suggest_notes(&open.id, &text),
            Trigger::Tag => self.suggest_tags(open.editor.area.lines(), &text),
            Trigger::Insert => self.suggest_inserts(&text),
        };
        items.truncate(MOST);
        if !items.is_empty() {
            self.set_offset("suggestions", 0);
            self.notes.suggestions = Some(Suggestions {
                trigger,
                start,
                items,
                row: 0,
            });
        }
    }

    /// The notes with this text in their name, then those with it in their path,
    /// and last a note that does not exist yet.
    fn suggest_notes(&self, open: &str, text: &str) -> Vec<Suggestion> {
        let search = text.trim().to_lowercase();
        let rank = |id: &str| {
            let name = file_name(id).to_lowercase();
            if name.starts_with(&search) {
                Some(0)
            } else if name.contains(&search) {
                Some(1)
            } else {
                id.to_lowercase().contains(&search).then_some(2)
            }
        };
        let others = self.vault.ids().filter(|&id| id != open);
        let mut found: Vec<_> = others.filter_map(|id| Some((rank(id)?, id))).collect();
        found.sort_by_key(|(rank, id)| (*rank, file_name(id).to_lowercase()));
        let mut items: Vec<_> = found
            .into_iter()
            .take(MOST - 1)
            .map(|(_, id)| {
                // Only the name, if that is enough to find it.
                let name = file_name(id);
                let is_enough = self.vault.resolve(name, open).as_deref() == Some(id);
                suggestion(name, parent(id), if is_enough { name } else { id })
            })
            .collect();
        let name = text.trim();
        if check_name(name).is_ok() && self.vault.resolve(name, open).is_none() {
            items.push(suggestion(name, "new note", name));
        }
        items
    }

    /// The tags in all notes, those used most first.
    fn suggest_tags(&self, lines: &[String], text: &str) -> Vec<Suggestion> {
        let search = text.to_lowercase();
        let open = self.notes.open.as_ref().map(|open| open.id.as_str());
        let others = self.vault.ids().filter(|&id| Some(id) != open);
        let texts = others.filter_map(|id| self.vault.text(id));
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut count = |lines: &[String]| {
            for tag in tags(lines) {
                if tag != text && tag.to_lowercase().starts_with(&search) {
                    *counts.entry(tag.to_string()).or_default() += 1;
                }
            }
        };
        count(lines);
        for text in texts.filter(|text| text.contains('#')) {
            count(&text.lines().map(String::from).collect::<Vec<_>>());
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by(|(a, times), (b, others)| others.cmp(times).then(a.cmp(b)));
        let items = counts.into_iter().map(|(tag, times)| Suggestion {
            label: format!("#{tag}"),
            detail: times.to_string(),
            text: tag,
            cursor: 0,
        });
        items.collect()
    }

    fn suggest_inserts(&self, text: &str) -> Vec<Suggestion> {
        let today = self.today.to_string();
        let items = INSERTS.map(|(label, detail, lines, cursor)| Suggestion {
            cursor,
            ..suggestion(label, detail, lines)
        });
        let date = Suggestion {
            cursor: today.len(),
            ..suggestion("today", &today, &today)
        };
        let search = text.to_lowercase();
        let items = items.into_iter().chain([date]);
        items
            .filter(|item| item.label.starts_with(&search))
            .collect()
    }
}

fn suggestion(label: &str, detail: &str, text: &str) -> Suggestion {
    Suggestion {
        label: label.to_string(),
        detail: detail.to_string(),
        text: text.to_string(),
        cursor: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;

    /// An app that is typing in an empty note, next to some others.
    fn typing(dir: &TempDir) -> App {
        for (name, text) in [
            ("a", ""),
            ("ideas", "#work #work/later #home"),
            ("study/Rust book", "#work\n`#no`"),
            ("study/book list", ""),
            ("old/ideas", ""),
        ] {
            dir.write(&format!("notes/{name}.md"), text);
        }
        let mut app = app(dir);
        press(&mut app, "3gt");
        app.select_note("a");
        type_keys(&mut app, "li");
        app
    }

    fn labels(app: &App) -> Vec<&str> {
        let suggestions = app.notes.suggestions.as_ref();
        let items = suggestions.map(|suggestions| suggestions.items.iter());
        items
            .into_iter()
            .flatten()
            .map(|item| item.label.as_str())
            .collect()
    }

    #[test]
    fn links_complete_to_notes() {
        let dir = TempDir::new("suggest-links");
        let mut app = typing(&dir);
        type_keys(&mut app, "[");
        assert!(labels(&app).is_empty());
        type_keys(&mut app, "[");
        assert_eq!(labels(&app), ["book list", "ideas", "ideas", "Rust book"]);
        type_keys(&mut app, "BOOK");
        assert_eq!(labels(&app), ["book list", "Rust book", "BOOK"]);
        app.on_key(KeyCode::Down.into());
        type_keys(&mut app, "\n [[ideas");
        // The one in another folder needs its path.
        app.on_key(KeyCode::Down.into());
        type_keys(&mut app, "\t [[study/x\n.");
        assert!(app.notes.is_inserting() && labels(&app).is_empty());
        type_keys(&mut app, "\x1b");
        let text = "[[Rust book]] [[old/ideas]] [[study/x]].\n";
        assert_eq!(dir.read("notes/a.md"), text);
        // A new note is only made by following the link.
        assert!(!dir.0.join("notes/study/x.md").exists());
    }

    #[test]
    fn tags_and_inserts_complete() {
        let dir = TempDir::new("suggest-tags");
        let mut app = typing(&dir);
        type_keys(&mut app, "#");
        assert_eq!(labels(&app), ["#work", "#home", "#work/later"]);
        type_keys(&mut app, "h\t #new\n/");
        assert_eq!(labels(&app), ["table", "code", "checkbox", "today"]);
        type_keys(&mut app, "to\n\n/ch\na\n\n/ta\nx\ty\x1b");
        let text = "#home #new\n2026-12-30\n- [ ] a\n\n\
            | x   | y   |\n| --- | --- |\n|     |     |\n";
        assert_eq!(dir.read("notes/a.md"), text);
    }

    #[test]
    fn suggestions_can_be_closed() {
        let dir = TempDir::new("suggest-close");
        let mut app = typing(&dir);
        type_keys(&mut app, "[[i");
        press(&mut app, "^e");
        assert!(labels(&app).is_empty() && app.notes.is_inserting());
        type_keys(&mut app, "d");
        assert!(labels(&app).is_empty());
        type_keys(&mut app, "]] [[i");
        assert!(!labels(&app).is_empty());
        app.on_key(KeyCode::Left.into());
        assert!(labels(&app).is_empty());
        type_keys(&mut app, "J");
        // Escape leaves insert mode at once, as always.
        type_keys(&mut app, "\x1b");
        assert!(!app.notes.is_inserting() && labels(&app).is_empty());
        assert_eq!(dir.read("notes/a.md"), "[[id]] [[Ji]]\n");
    }
}
