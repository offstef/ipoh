//! Insert mode: what typed keys do, and how lists and brackets go on.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui_textarea::CursorMove;

use super::{Editor, Mode};
use crate::markdown::{Block, blocks, cells, marker, number};

impl Editor {
    pub(super) fn press_insert(&mut self, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if !matches!(key.code, KeyCode::Char(_) | KeyCode::Backspace) || control {
            self.closing.clear();
        }
        let is_move = matches!(
            key.code,
            KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End
        );
        match key.code {
            KeyCode::Esc => {
                self.settle();
                self.mode = Mode::Normal;
                let (row, column) = self.cursor();
                self.go_to((row, column.saturating_sub(1)));
                self.goal = self.cursor().1;
                self.end_change();
                return;
            }
            KeyCode::Up | KeyCode::Down => {
                self.settle();
                self.move_row(if key.code == KeyCode::Up { -1 } else { 1 });
                return;
            }
            KeyCode::Char('w') if control => {
                self.area.delete_word();
            }
            KeyCode::Char('u') if control => {
                self.area.delete_line_by_head();
            }
            KeyCode::Char(_) if control => return,
            KeyCode::Enter => return self.new_line(),
            KeyCode::Left => self.area.move_cursor(CursorMove::Back),
            KeyCode::Right => self.area.move_cursor(CursorMove::Forward),
            KeyCode::Home => self.area.move_cursor(CursorMove::Head),
            KeyCode::End => self.area.move_cursor(CursorMove::End),
            KeyCode::Char(character) => self.type_character(character),
            KeyCode::Tab => return self.press_tab(true),
            KeyCode::BackTab => return self.press_tab(false),
            KeyCode::Backspace => {
                let (before, after) = self.around_cursor();
                let is_pair = self.closing.chars().next().is_some_and(|close| {
                    before.ends_with(opening(close)) && after.starts_with(close)
                });
                if is_pair {
                    self.closing.remove(0);
                    self.area.delete_next_char();
                } else if self.cursor().1 == 0 {
                    self.closing.clear();
                }
                self.area.delete_char();
            }
            KeyCode::Delete => {
                self.area.delete_next_char();
            }
            _ => return,
        }
        self.typed |= !is_move;
    }

    /// Types a character. Brackets and `**` close themselves, and typing what
    /// closes them goes past it.
    pub(super) fn type_character(&mut self, character: char) {
        let (before, after) = self.around_cursor();
        let is_free = after
            .chars()
            .next()
            .is_none_or(|next| next.is_whitespace() || ")]}*,.;:!?|".contains(next));
        // `***` opens with three, as long as there is nothing inside.
        let is_third = character == '*'
            && self.closing.starts_with("**")
            && before.ends_with("**")
            && after.starts_with("**");
        if !is_third && self.closing.starts_with(character) && after.starts_with(character) {
            self.closing.remove(0);
            return self.area.move_cursor(CursorMove::Forward);
        }
        let close = match character {
            '(' if is_free => ")",
            '[' if is_free => "]",
            '{' if is_free => "}",
            '*' if is_third => "*",
            '*' if is_free && !after.starts_with('*') => {
                // An even number of `**` before means that this one opens.
                let is_opening = before.strip_suffix('*').is_some_and(|rest| {
                    !rest.ends_with('*') && rest.matches("**").count() % 2 == 0
                });
                let block = &blocks(self.area.lines())[self.cursor().0];
                let is_code =
                    matches!(block, Block::Code(_)) || before.matches('`').count() % 2 == 1;
                if is_opening && !is_code { "**" } else { "" }
            }
            _ => "",
        };
        self.area.insert_char(character);
        if !close.is_empty() {
            let cursor = self.cursor();
            self.area.insert_str(close);
            self.jump(cursor);
            self.closing.insert_str(0, close);
        }
    }

    /// Starts a new line, and goes on with a list or a table. An empty item or
    /// row ends it.
    pub(super) fn new_line(&mut self) {
        let (row, column) = self.cursor();
        if let Some(table) = self.table() {
            let line = &self.area.lines()[row];
            let is_empty = cells(line).iter().all(|cell| cell.is_empty());
            if is_empty && row + 1 == table.end {
                self.replace_line(row, "");
                self.jump((row, 0));
                self.typed = false;
            } else {
                self.new_table_row(&table);
            }
            return;
        }
        self.typed = true;
        let (length, next) = self.next_marker(row);
        if !next.trim().is_empty() && self.width(row) == length && column == length {
            self.area.delete_line_by_head();
        } else {
            self.area.insert_newline();
            if column >= length {
                self.area.insert_str(next);
                self.renumber(row + 1);
            }
        }
    }

    /// The length of the indent and list marker of a line, and what the next
    /// line starts with.
    pub(super) fn next_marker(&self, row: usize) -> (usize, String) {
        let line = &self.area.lines()[row];
        let marks = match blocks(self.area.lines())[row] {
            Block::Text => marker(line),
            _ => &line[..line.len() - line.trim_start().len()],
        };
        let start = marks.len() - marks.trim_start_matches([' ', '\t', '>']).len();
        let (before, item) = marks.split_at(start);
        let mut next = match number(item) {
            Some((digits, value)) => format!("{before}{}{}", value + 1, &item[digits..]),
            None => marks.to_string(),
        };
        if let Some(checkbox) = next.rfind('[') {
            next.replace_range(checkbox.., "[ ] ");
        }
        (marks.chars().count(), next)
    }

    /// Counts on in the items after a new one, if they now repeat a number.
    pub(super) fn renumber(&mut self, row: usize) {
        let cursor = self.cursor();
        let item = |line: &str| {
            let indent = line.len() - line.trim_start().len();
            number(&line[indent..]).map(|(digits, value)| (indent, digits, value))
        };
        let Some((indent, _, mut last)) = item(&self.area.lines()[row]) else {
            return;
        };
        for next in row + 1..self.area.lines().len() {
            let line = &self.area.lines()[next];
            if line.len() - line.trim_start().len() > indent {
                continue;
            }
            match item(line) {
                Some((other, digits, value)) if other == indent && value == last => {
                    last += 1;
                    let start = (next, line[..indent].chars().count());
                    self.remove(start, (next, start.1 + digits));
                    self.area.insert_str(last.to_string());
                }
                _ => break,
            }
        }
        self.jump(cursor);
    }

    /// Goes to the next cell of a table, or moves a list item in or out.
    pub(super) fn press_tab(&mut self, forward: bool) {
        if let Some(table) = self.table() {
            return self.next_cell(&table, forward);
        }
        self.typed = true;
        let (row, column) = self.cursor();
        let line = &self.area.lines()[row];
        let is_text = blocks(self.area.lines())[row] == Block::Text;
        let item = marker(line).trim_start();
        if !is_text || item.is_empty() || item.starts_with('>') {
            if forward {
                self.area.insert_tab();
            }
            return;
        }
        // An inner list starts below the text of the outer one.
        let step = item.find(' ').map_or(2, |space| space + 1);
        if forward {
            let indent = if line.starts_with('\t') {
                "\t".to_string()
            } else {
                " ".repeat(step)
            };
            self.jump((row, 0));
            self.area.insert_str(&indent);
            self.jump((row, column + indent.len()));
        } else {
            let spaces = line.chars().take_while(|&c| c == ' ').count().min(step);
            let length = if line.starts_with('\t') { 1 } else { spaces };
            self.remove((row, 0), (row, length));
            self.jump((row, column.saturating_sub(length)));
        }
    }
}

fn opening(close: char) -> char {
    match close {
        ')' => '(',
        ']' => '[',
        '}' => '{',
        other => other,
    }
}
