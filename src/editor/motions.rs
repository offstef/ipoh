//! Where Vim's motions go, such as `w` and `}`.

use ratatui::crossterm::event::KeyCode;

use super::{Editor, Position};

/// What a motion covers when an operator such as `d` uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Up to the target, without it.
    Before,
    /// Up to the target, with it.
    Through,
    /// Whole lines.
    Lines,
}

impl Editor {
    pub(super) fn motion(&self, code: KeyCode) -> Option<(Position, Reach)> {
        let lines = self.area.lines();
        let (row, column) = self.cursor();
        let times = self.times();
        let has_count = self.count.is_some() || self.operator.is_some_and(|(_, c)| c.is_some());
        let last = self.last_row();
        let walk = |step: fn(&[String], Position) -> Position| {
            (0..times).fold((row, column), |position, _| step(lines, position))
        };
        Some(match code {
            KeyCode::Char('h') | KeyCode::Left | KeyCode::Backspace => {
                ((row, column.saturating_sub(times)), Reach::Before)
            }
            KeyCode::Char('l') | KeyCode::Right => {
                ((row, (column + times).min(self.width(row))), Reach::Before)
            }
            KeyCode::Char('j') | KeyCode::Down => {
                (((row + times).min(last), self.goal), Reach::Lines)
            }
            KeyCode::Char('k') | KeyCode::Up => {
                ((row.saturating_sub(times), self.goal), Reach::Lines)
            }
            // As in Vim, `cw` leaves the space after the word.
            KeyCode::Char('w')
                if self.operator.is_some_and(|(operator, _)| operator == 'c')
                    && char_at(lines, (row, column)).is_some_and(|c| !c.is_whitespace()) =>
            {
                let start = (row, column.wrapping_sub(1));
                let end = (0..times).fold(start, |position, _| word_end(lines, position));
                (end, Reach::Through)
            }
            KeyCode::Char('w') => {
                let mut target = walk(next_word);
                // As in Vim, `dw` on the last word of a line keeps the line end.
                if self.operator.is_some() && target.0 > row {
                    let before = &lines[target.0];
                    let indent = before.chars().take_while(|c| c.is_whitespace()).count();
                    if target.1 <= indent {
                        target = (target.0 - 1, self.width(target.0 - 1));
                    }
                }
                (target, Reach::Before)
            }
            KeyCode::Char('b') => (walk(previous_word), Reach::Before),
            KeyCode::Char('e') => (walk(word_end), Reach::Through),
            KeyCode::Char('0') | KeyCode::Home => ((row, 0), Reach::Before),
            KeyCode::Char('^') => ((row, self.indent(row)), Reach::Before),
            KeyCode::Char('$') | KeyCode::End => {
                let row = (row + times - 1).min(last);
                ((row, self.width(row).saturating_sub(1)), Reach::Through)
            }
            KeyCode::Char('G') => {
                let row = if has_count { times - 1 } else { last };
                ((row.min(last), 0), Reach::Lines)
            }
            KeyCode::Char('}') => (walk(next_blank_line), Reach::Before),
            KeyCode::Char('{') => (walk(previous_blank_line), Reach::Before),
            _ => return None,
        })
    }
}

/// Characters of the same kind make a word. Japanese has no spaces between
/// words, so a change of script counts as one.
fn kind(character: char) -> u8 {
    match character {
        c if c.is_whitespace() => 0,
        '\u{3041}'..='\u{309f}' => 1,
        '\u{30a0}'..='\u{30ff}' => 2,
        '\u{3400}'..='\u{9fff}' | '々' => 3,
        c if c.is_alphanumeric() || c == '_' => 4,
        _ => 5,
    }
}

fn char_at(lines: &[String], (row, column): Position) -> Option<char> {
    lines[row].chars().nth(column)
}

/// The next character, going on to the next line. Empty lines count as one.
fn step_forward(lines: &[String], (row, column): Position) -> Option<Position> {
    if column.wrapping_add(1) < lines[row].chars().count() {
        Some((row, column.wrapping_add(1)))
    } else if row + 1 < lines.len() {
        Some((row + 1, 0))
    } else {
        None
    }
}

fn step_back(lines: &[String], (row, column): Position) -> Option<Position> {
    if column > 0 {
        Some((row, column - 1))
    } else if row > 0 {
        Some((row - 1, lines[row - 1].chars().count().saturating_sub(1)))
    } else {
        None
    }
}

fn kind_at(lines: &[String], position: Position) -> u8 {
    char_at(lines, position).map_or(0, kind)
}

fn next_word(lines: &[String], start: Position) -> Position {
    let first = kind_at(lines, start);
    let mut position = start;
    let mut left = first == 0;
    while let Some(next) = step_forward(lines, position) {
        let kind = kind_at(lines, next);
        left |= kind != first || next.0 != position.0;
        position = next;
        let empty_line = lines[next.0].is_empty();
        if (left && kind != 0) || empty_line {
            return position;
        }
    }
    (position.0, lines[position.0].chars().count())
}

fn word_end(lines: &[String], start: Position) -> Position {
    let Some(mut position) = step_forward(lines, start) else {
        return start;
    };
    while kind_at(lines, position) == 0 {
        match step_forward(lines, position) {
            Some(next) => position = next,
            None => return position,
        }
    }
    let kind = kind_at(lines, position);
    while let Some(next) = step_forward(lines, position) {
        if next.0 != position.0 || kind_at(lines, next) != kind {
            break;
        }
        position = next;
    }
    position
}

fn previous_word(lines: &[String], start: Position) -> Position {
    let Some(mut position) = step_back(lines, start) else {
        return start;
    };
    while kind_at(lines, position) == 0 && !lines[position.0].is_empty() {
        match step_back(lines, position) {
            Some(previous) => position = previous,
            None => return position,
        }
    }
    let kind = kind_at(lines, position);
    while let Some(previous) = step_back(lines, position) {
        if previous.0 != position.0 || kind_at(lines, previous) != kind {
            break;
        }
        position = previous;
    }
    position
}

fn next_blank_line(lines: &[String], (row, _): Position) -> Position {
    let text = (row..lines.len()).find(|&row| !lines[row].is_empty());
    let blank = text.and_then(|text| (text..lines.len()).find(|&row| lines[row].is_empty()));
    match blank {
        Some(row) => (row, 0),
        None => (lines.len() - 1, lines[lines.len() - 1].chars().count()),
    }
}

fn previous_blank_line(lines: &[String], (row, _): Position) -> Position {
    let text = (0..=row).rev().find(|&row| !lines[row].is_empty());
    let blank = text.and_then(|text| (0..text).rev().find(|&row| lines[row].is_empty()));
    (blank.unwrap_or(0), 0)
}
