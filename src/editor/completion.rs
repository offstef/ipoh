//! Finding what could be completed at the cursor, and putting it in.

use super::{Editor, Mode};
use crate::markdown::{Block, blocks};

/// What the text before the cursor asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// `[[`
    Link,
    /// `#`
    Tag,
    /// `/` at the start of a line
    Insert,
}

impl Editor {
    /// Puts an empty line before a new table, since Obsidian needs one.
    pub fn keep_apart(&mut self) {
        let (row, column) = self.cursor();
        if row > 0 && !self.area.lines()[row - 1].trim().is_empty() {
            self.jump((row, 0));
            self.area.insert_newline();
            self.jump((row + 1, column));
        }
    }

    /// The text of the cursor's line before and after the cursor.
    pub(super) fn around_cursor(&self) -> (&str, &str) {
        let (row, column) = self.cursor();
        let line = &self.area.lines()[row];
        let index = line.char_indices().nth(column);
        line.split_at(index.map_or(line.len(), |(index, _)| index))
    }

    /// What is being typed that could be completed: its kind, the column where
    /// it starts, and its text so far.
    pub fn trigger(&self) -> Option<(Trigger, usize, String)> {
        if self.mode != Mode::Insert {
            return None;
        }
        let (before, _) = self.around_cursor();
        let block = &blocks(self.area.lines())[self.cursor().0];
        if matches!(block, Block::Code(_) | Block::Fence | Block::Properties)
            || before.matches('`').count() % 2 == 1
        {
            return None;
        }
        let found = |trigger, start: usize| {
            let column = before[..start].chars().count();
            Some((trigger, column, before[start..].to_string()))
        };
        if let Some(start) = before.rfind("[[")
            && !before[start + 2..].contains([']', '[', '|', '#'])
        {
            return found(Trigger::Link, start + 2);
        }
        let word = before.rfind(char::is_whitespace).map_or(0, |index| {
            index + before[index..].chars().next().map_or(1, char::len_utf8)
        });
        if let Some(tag) = before[word..].strip_prefix('#')
            && tag
                .chars()
                .all(|c| c.is_alphanumeric() || "_-/".contains(c))
        {
            return found(Trigger::Tag, word + 1);
        }
        if let Some(name) = before[word..].strip_prefix('/')
            && before[..word].trim().is_empty()
            && name.chars().all(char::is_alphanumeric)
        {
            return found(Trigger::Insert, word + 1);
        }
        None
    }

    /// Replaces what was typed since `start`, and ends it with `close`, which
    /// may be there already.
    pub fn complete(&mut self, start: usize, text: &str, close: &str) {
        let (row, column) = self.cursor();
        self.remove((row, start), (row, column));
        self.area.insert_str(text);
        let is_closed = self.around_cursor().1.starts_with(close);
        if is_closed {
            let (row, column) = self.cursor();
            self.jump((row, column + close.chars().count()));
        } else {
            self.area.insert_str(close);
        }
        self.closing.clear();
        self.typed = true;
    }

    /// Puts lines in place of what was typed since `start`, with the cursor on
    /// one of the characters in the first line.
    pub fn put_lines(&mut self, start: usize, text: &str, cursor: usize) {
        let (row, column) = self.cursor();
        let indent: String = self.slice((row, 0), (row, start));
        self.remove((row, start), (row, column));
        self.area
            .insert_str(text.replace('\n', &format!("\n{indent}")));
        self.jump((row, start + cursor));
        self.closing.clear();
        self.typed = true;
    }
}
