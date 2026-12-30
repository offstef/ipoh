//! Lays out a note for the screen: which characters are on each row. Lines are
//! shown formatted, except the ones being edited, which are shown as typed.

use std::ops::Range;

use ratatui::text::Span;
use unicode_segmentation::UnicodeSegmentation;

use crate::markdown::{
    Block, Look, Part, Show, Tone, blocks, cell_parts, cells, is_delimiter, marker, parts,
};

const TAB: usize = 4;
const SPACES: &str = "                                                                ";

/// What is in one cell of the screen, or in two for a wide character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell<'a> {
    pub text: &'a str,
    pub width: usize,
    /// The character of the line that this stands for.
    pub column: usize,
    pub look: Look,
}

#[derive(Clone, Debug, Default)]
pub struct Row<'a> {
    pub line: usize,
    /// What a wrapped row has before its text, such as the bar of a quote.
    pub lead: Vec<Cell<'a>>,
    pub cells: Vec<Cell<'a>>,
    /// A row of code, which has a background from side to side.
    pub is_code: bool,
}

impl Row<'_> {
    fn lead_width(&self) -> usize {
        self.lead.iter().map(|cell| cell.width).sum()
    }

    /// Where a character starts, or the end of the row if it is after it.
    fn x_of(&self, column: usize) -> usize {
        // In a formatted row, a hidden character is where the next one is.
        let before = self.cells.iter().take_while(|cell| cell.column < column);
        let next = self.cells.iter().find(|cell| cell.column >= column);
        // The cursor can be inside a character made of several.
        let inside = next.is_none_or(|next| next.column > column);
        let width: usize = before.clone().map(|cell| cell.width).sum();
        let last = before.last().filter(|_| inside && next.is_some());
        self.lead_width() + width - last.map_or(0, |cell| cell.width)
    }

    /// The character at a place in the row, or none after its end.
    fn column_at(&self, x: usize) -> Option<usize> {
        let mut end = self.lead_width();
        for cell in &self.cells {
            end += cell.width;
            if x < end {
                return Some(cell.column);
            }
        }
        None
    }
}

/// A place in the note: the line, and the row inside it.
pub type Place = (usize, usize);

struct Table {
    lines: Range<usize>,
    widths: Vec<usize>,
    aligns: Vec<Align>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Document<'a> {
    lines: &'a [String],
    blocks: Vec<Block>,
    tables: Vec<Table>,
    /// The first and last line to show as typed.
    raw: Option<(usize, usize)>,
    width: usize,
    /// Leaves room for a cursor after the last character of a full row.
    typing: bool,
}

impl<'a> Document<'a> {
    /// A width of 0 does not wrap.
    pub fn new(
        lines: &'a [String],
        raw: Option<(usize, usize)>,
        width: usize,
        typing: bool,
    ) -> Self {
        let blocks = blocks(lines);
        let mut document = Self {
            lines,
            tables: Vec::new(),
            raw,
            width: if width == 0 { usize::MAX } else { width },
            typing,
            blocks,
        };
        let mut row = 0;
        while let Some(block) = document.blocks.get(row) {
            row += 1;
            if let Block::Table(range) = block {
                row = range.end;
                document.tables.extend(document.table(range.clone()));
            }
        }
        document
    }

    fn is_raw(&self, line: usize) -> bool {
        self.raw
            .is_some_and(|(first, last)| first <= line && line <= last)
    }

    /// The widths of a table, or none if there is no room for it.
    fn table(&self, lines: Range<usize>) -> Option<Table> {
        let mut widths: Vec<usize> = Vec::new();
        for row in lines.clone() {
            let line = &self.lines[row];
            for (index, cell) in cells(line).into_iter().enumerate() {
                if index == widths.len() {
                    widths.push(1);
                }
                if row != lines.start + 1 {
                    let is_head = row == lines.start;
                    let shown = shown(line, &cell_parts(line, cell, is_head), false);
                    let width = shown.iter().map(|cell| cell.width).sum();
                    widths[index] = widths[index].max(width);
                }
            }
        }
        let frame = 3 * widths.len() + 1;
        if frame + 3 * widths.len() > self.width {
            return None;
        }
        while frame + widths.iter().sum::<usize>() > self.width {
            *widths.iter_mut().max()? -= 1;
        }
        let aligns = aligns(&self.lines[lines.start + 1]);
        Some(Table {
            lines,
            widths,
            aligns,
        })
    }

    /// The rows of a line. There is always at least one.
    pub fn rows(&self, line: usize) -> Vec<Row<'a>> {
        let text: &'a str = &self.lines[line];
        let block = &self.blocks[line];
        let raw = self.is_raw(line);
        let row = |cells| Row {
            line,
            lead: Vec::new(),
            cells,
            is_code: matches!(block, Block::Code(_) | Block::Fence),
        };
        if !raw {
            if *block == Block::Rule {
                let dash = Cell {
                    text: "─",
                    width: 1,
                    column: 0,
                    look: Look::border(),
                };
                return vec![row(vec![dash; self.width.min(1000)])];
            }
            let table = self.tables.iter().find(|table| table.lines.contains(&line));
            if let Some(table) = table {
                return vec![row(table_row(text, table, line - table.lines.start))];
            }
        }
        let cells = shown(text, &parts(text, block), raw);
        let marks = match block {
            Block::Text => marker(text).chars().count(),
            _ => 0,
        };
        let marks = cells.iter().take_while(|cell| cell.column < marks);
        let mut lead: Vec<_> = marks
            .map(|cell| {
                let text = if cell.text == "▎" {
                    "▎"
                } else {
                    &SPACES[..cell.width]
                };
                Cell { text, ..*cell }
            })
            .collect();
        if lead.iter().map(|cell| cell.width).sum::<usize>() > self.width / 2 {
            lead.clear();
        }
        let lead_width: usize = lead.iter().map(|cell| cell.width).sum();
        let mut rows = Vec::new();
        for (index, range) in wrap(&cells, self.width, lead_width).into_iter().enumerate() {
            rows.push(Row {
                lead: if index > 0 { lead.clone() } else { Vec::new() },
                ..row(cells[range].to_vec())
            });
        }
        let last = &rows[rows.len() - 1];
        let used = last.lead_width() + last.cells.iter().map(|cell| cell.width).sum::<usize>();
        if raw && self.typing && used >= self.width {
            rows.push(Row {
                lead,
                ..row(Vec::new())
            });
        }
        rows
    }

    /// The row of a line that a character is on, and where on it.
    pub fn locate(&self, (line, column): (usize, usize)) -> (Place, usize) {
        let rows = self.rows(line);
        let is_after = |row: &Row| row.cells.first().is_some_and(|cell| cell.column > column);
        let mut index = rows.iter().skip(1).take_while(|row| !is_after(row)).count();
        // The extra row is only for the end of the line.
        if rows[index].cells.is_empty() && column < self.lines[line].chars().count() {
            index = index.saturating_sub(1);
        }
        let x = rows[index].x_of(column);
        ((line, index), x.min(self.width - 1))
    }

    /// The character at a place on the screen.
    pub fn column_at(&self, (line, row): Place, x: usize) -> usize {
        let rows = self.rows(line);
        let row = row.min(rows.len() - 1);
        let end = self.lines[line].chars().count();
        rows[row].column_at(x).unwrap_or_else(|| {
            let next = rows.get(row + 1).and_then(|next| next.cells.first());
            next.map_or(end, |next| next.column.saturating_sub(1))
        })
    }

    /// The place some rows further down, or up, and how many rows were left.
    pub fn walk(&self, (mut line, row): Place, by: isize) -> Place {
        let count = self.rows(line).len();
        let mut row = row.min(count - 1);
        let mut left = by.unsigned_abs();
        if by < 0 {
            while left > row && line > 0 {
                left -= row + 1;
                line -= 1;
                row = self.rows(line).len() - 1;
            }
            return (line, row.saturating_sub(left));
        }
        let mut count = count;
        while row + left >= count && line + 1 < self.lines.len() {
            left -= count - row;
            line += 1;
            row = 0;
            count = self.rows(line).len();
        }
        (line, (row + left).min(count - 1))
    }

    pub fn end(&self) -> Place {
        let last = self.lines.len() - 1;
        (last, self.rows(last).len() - 1)
    }

    /// The rows from a place down.
    pub fn page(&self, (line, row): Place, height: usize) -> Vec<Row<'a>> {
        let rows = (line..self.lines.len()).flat_map(|line| self.rows(line));
        rows.skip(row).take(height).collect()
    }
}

/// The characters of a line, as they are shown.
fn shown<'a>(line: &'a str, parts: &[Part], raw: bool) -> Vec<Cell<'a>> {
    let mut cells = Vec::new();
    let mut column = parts
        .first()
        .map_or(0, |part| line[..part.range.start].chars().count());
    let mut x = 0;
    for part in parts {
        let text = &line[part.range.clone()];
        let mut look = part.look;
        match part.show {
            Show::Text => {}
            _ if raw => {
                look = Look {
                    tone: Tone::Muted,
                    code: look.code,
                    ..Look::default()
                }
            }
            Show::Mark => {
                column += text.chars().count();
                continue;
            }
            Show::Instead(other) => {
                cells.push(Cell {
                    text: other,
                    width: 1,
                    column,
                    look,
                });
                x += 1;
                column += text.chars().count();
                continue;
            }
        }
        for character in text.graphemes(true) {
            let (shown, width) = if character == "\t" {
                let width = TAB - x % TAB;
                (&SPACES[..width], width)
            } else if character.contains(char::is_control) {
                // Never sent to the terminal, which could obey it.
                ("\u{fffd}", 1)
            } else {
                (character, Span::raw(character).width())
            };
            cells.push(Cell {
                text: shown,
                width,
                column,
                look,
            });
            x += width;
            column += character.chars().count();
        }
    }
    cells
}

/// How each column of a table is aligned, from the line below its head.
pub fn aligns(line: &str) -> Vec<Align> {
    let align = |cell: Range<usize>| match (line[cell.clone()].starts_with(':'), &line[cell]) {
        (true, dashes) if dashes.len() > 1 && dashes.ends_with(':') => Align::Center,
        (false, dashes) if dashes.ends_with(':') => Align::Right,
        _ => Align::Left,
    };
    cells(line).into_iter().map(align).collect()
}

/// How much space goes before and after a text.
pub fn padding(align: Align, room: usize) -> (usize, usize) {
    match align {
        Align::Left => (0, room),
        Align::Center => (room / 2, room - room / 2),
        Align::Right => (room, 0),
    }
}

fn table_row<'a>(line: &'a str, table: &Table, row: usize) -> Vec<Cell<'a>> {
    let ranges = cells(line);
    let is_rule = row == 1 && is_delimiter(line);
    let mut out = Vec::new();
    let mut column = 0;
    let push = |out: &mut Vec<Cell<'a>>, text: &'static str, count: usize, column: usize| {
        let cell = Cell {
            text,
            width: 1,
            column,
            look: Look::border(),
        };
        out.extend(std::iter::repeat_n(cell, count));
    };
    for (index, &width) in table.widths.iter().enumerate() {
        let range = ranges.get(index).cloned();
        let start = range.as_ref().map(|range| range.start);
        let from = start.map_or(column, |start| line[..start].chars().count());
        let bar = match (is_rule, index) {
            (false, _) => "│",
            (true, 0) => "├",
            (true, _) => "┼",
        };
        push(&mut out, bar, 1, from);
        if is_rule {
            push(&mut out, "─", width + 2, from);
            continue;
        }
        let mut text = range.map_or(Vec::new(), |range| {
            column = line[..range.end].chars().count();
            shown(line, &cell_parts(line, range, row == 0), false)
        });
        let mut used: usize = text.iter().map(|cell| cell.width).sum();
        if used > width {
            while used > width - 1 {
                used -= text.pop().map_or(used, |cell| cell.width);
            }
            let last = text.last().copied();
            text.push(Cell {
                text: "…",
                width: 1,
                column: last.map_or(from, |last| last.column),
                look: Look::border(),
            });
            used += 1;
        }
        let align = table.aligns.get(index).copied().unwrap_or(Align::Left);
        let (before, after) = padding(align, width - used);
        push(&mut out, " ", before + 1, from);
        out.append(&mut text);
        push(&mut out, " ", after + 1, column);
    }
    push(&mut out, if is_rule { "┤" } else { "│" }, 1, column);
    out
}

/// Cuts a line into rows, between words where possible. Rows after the first
/// have less room, for what is before their text.
fn wrap(cells: &[Cell], width: usize, lead: usize) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut used = 0;
    // The last place where the row could end.
    let mut cut = None;
    let mut index = 0;
    while index < cells.len() {
        let room = if rows.is_empty() { width } else { width - lead };
        let cell = &cells[index];
        if index > start && can_break(cells[index - 1].text, cell.text) {
            cut = Some(index);
        }
        // Spaces at the end of a row stay on it, even past the side.
        let is_space = cell.text.starts_with(char::is_whitespace);
        if used + cell.width > room && index > start && !is_space {
            let end = cut.take().unwrap_or(index);
            rows.push(start..end);
            start = end;
            index = end;
            used = 0;
            continue;
        }
        used += cell.width;
        index += 1;
    }
    rows.push(start..cells.len());
    rows
}

/// Whether a row can end between two characters. Japanese has no spaces, so
/// most places are fine there, but not before a comma or after a bracket.
fn can_break(before: &str, after: &str) -> bool {
    let first = |text: &str| text.chars().next().unwrap_or(' ');
    let (last, next) = (first(before), first(after));
    if next.is_whitespace() {
        return false;
    }
    if last.is_whitespace() {
        return true;
    }
    if "、。，．・：；？！」』）】〕〉》ー々…ぁぃぅぇぉっゃゅょァィゥェォッャュョ,.)]!?:;"
        .contains(next)
        || "「『（【〔〈《([".contains(last)
    {
        return false;
    }
    let is_wide = |text: &str| Span::raw(text).width() > 1;
    is_wide(before) || is_wide(after) || ("-/".contains(last) && next.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.split('\n').map(String::from).collect()
    }

    fn drawn(document: &Document) -> Vec<String> {
        let rows = document.page((0, 0), 100);
        let draw = |row: &Row| -> String {
            let cells = row.lead.iter().chain(&row.cells);
            cells.map(|cell| cell.text).collect()
        };
        rows.iter().map(draw).collect()
    }

    fn formatted(text: &str, width: usize) -> Vec<String> {
        drawn(&Document::new(&lines(text), None, width, false))
    }

    #[test]
    fn lines_wrap_between_words() {
        for (text, width, expected) in [
            ("one two three", 8, vec!["one two ", "three"]),
            ("one two", 3, vec!["one ", "two"]),
            ("abcdefgh", 3, vec!["abc", "def", "gh"]),
            ("日本語です", 5, vec!["日本", "語で", "す"]),
            ("日本。語", 4, vec!["日", "本。", "語"]),
            ("a **bold word** b", 7, vec!["a bold ", "word b"]),
            ("- one two", 6, vec!["• one ", "  two"]),
            ("> one two", 6, vec!["▎ one ", "▎ two"]),
            ("      a b c d", 8, vec!["      a ", "b c d"]),
            ("", 5, vec![""]),
            ("日", 1, vec!["日"]),
        ] {
            assert_eq!(formatted(text, width), expected, "{text}");
        }
    }

    #[test]
    fn only_the_edited_line_shows_its_marks() {
        let lines = lines("# a\n**b** c\n[[d|e]]");
        let document = Document::new(&lines, Some((1, 1)), 20, false);
        assert_eq!(drawn(&document), ["a", "**b** c", "e"]);
    }

    #[test]
    fn tables_get_a_frame() {
        let table = "| a | 日本 |\n|--:|---|\n| **b** | c |\n| long | [[x\\|y]] |";
        assert_eq!(
            formatted(table, 40),
            [
                "│    a │ 日本 │",
                "├──────┼──────┤",
                "│    b │ c    │",
                "│ long │ y    │",
            ]
        );
        assert_eq!(formatted(table, 13)[3], "│ lo… │ y   │");
        // With no room at all, it is shown as typed.
        assert_eq!(formatted(table, 12)[0], "| a | 日本 |");
    }

    #[test]
    fn every_character_has_one_place() {
        let text = "- [ ] **運動** する [[日記|にっき]] and か\u{3099} words\n> a\tb\n| 表 | b |\n|---|---|\n\n```\nx\n```";
        let lines = lines(text);
        for width in 1..60 {
            for raw in 0..lines.len() {
                let document = Document::new(&lines, Some((raw, raw)), width, true);
                let mut previous = None;
                for column in 0..=lines[raw].chars().count() {
                    let (place, x) = document.locate((raw, column));
                    assert!(x < width);
                    // The mark after か is part of the same character.
                    let is_inside = lines[raw].chars().nth(column) == Some('\u{3099}');
                    if width > 2 && !is_inside {
                        // Spaces past the side all share the last cell.
                        assert!(previous <= Some((place, x)), "{width} {column}");
                        let found = document.column_at(place, x);
                        let next = lines[raw].chars().nth(column);
                        let is_past = next.is_some_and(char::is_whitespace);
                        assert!(found == column || is_past, "{width} {column} {found}");
                    }
                    previous = Some((place, x));
                }
            }
        }
    }

    #[test]
    fn walking_goes_row_by_row() {
        let lines = lines("one two three\n\nfour five");
        let document = Document::new(&lines, None, 6, false);
        let places = [(0, 0), (0, 1), (0, 2), (1, 0), (2, 0), (2, 1)];
        for (from, &start) in places.iter().enumerate() {
            for (to, &end) in places.iter().enumerate() {
                assert_eq!(document.walk(start, to as isize - from as isize), end);
            }
        }
        assert_eq!(document.walk((1, 0), 99), document.end());
        assert_eq!(document.walk((1, 0), -99), (0, 0));
        assert_eq!(document.page((0, 1), 3).len(), 3);
    }

    #[test]
    fn control_characters_never_reach_the_terminal() {
        assert_eq!(formatted("a\u{1b}[31mb", 20), ["a\u{fffd}[31mb"]);
    }
}
