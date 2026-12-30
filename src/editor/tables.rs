//! Tables: moving between their cells, and lining them up.

use std::ops::Range;

use ratatui::text::Span;

use super::layout::{Align, aligns, padding};
use super::{Editor, Mode};
use crate::markdown::{Block, blocks, cells};

impl Editor {
    /// The lines of the table that the cursor is in.
    pub(super) fn table(&self) -> Option<Range<usize>> {
        match blocks(self.area.lines()).swap_remove(self.cursor().0) {
            Block::Table(lines) => Some(lines),
            _ => None,
        }
    }

    /// Lines up the table if something was typed in it.
    pub(super) fn settle(&mut self) {
        if std::mem::take(&mut self.typed)
            && self.mode == Mode::Insert
            && let Some(table) = self.table()
        {
            self.align_table(table);
        }
    }

    /// Where a cell starts in its line, and its length.
    pub(super) fn cell(&self, row: usize, index: usize) -> (usize, usize) {
        let line = &self.area.lines()[row];
        let cells = cells(line);
        match cells.get(index).or(cells.last()) {
            Some(cell) => (
                line[..cell.start].chars().count(),
                line[cell.clone()].chars().count(),
            ),
            None => (0, 0),
        }
    }

    pub(super) fn cell_at_cursor(&self) -> usize {
        let (row, column) = self.cursor();
        let count = cells(&self.area.lines()[row]).len();
        let before = (0..count).take_while(|&index| self.cell(row, index).0 <= column);
        before.last().unwrap_or(0)
    }

    pub(super) fn align_table(&mut self, table: Range<usize>) {
        let (row, column) = self.cursor();
        let index = self.cell_at_cursor();
        let offset = column.saturating_sub(self.cell(row, index).0);
        let lines = aligned(&self.area.lines()[table.clone()]);
        for (row, line) in table.zip(lines) {
            self.replace_line(row, &line);
        }
        let (start, length) = self.cell(row, index);
        self.jump((row, start + offset.min(length)));
    }

    pub(super) fn next_cell(&mut self, table: &Range<usize>, forward: bool) {
        self.settle();
        let mut row = self.cursor().0;
        let index = self.cell_at_cursor();
        let last = cells(&self.area.lines()[row]).len().saturating_sub(1);
        // The line of dashes is skipped.
        let index = match (forward, index) {
            (true, index) if index < last && row != table.start + 1 => index + 1,
            (true, _) => {
                row += if row == table.start { 2 } else { 1 };
                if row >= table.end {
                    return self.new_table_row(table);
                }
                0
            }
            (false, index) if index > 0 && row != table.start + 1 => index - 1,
            (false, _) if row == table.start => return,
            (false, _) => {
                row -= if row == table.start + 2 { 2 } else { 1 };
                usize::MAX
            }
        };
        let (start, length) = self.cell(row, index);
        self.jump((row, start + length));
    }

    /// Adds a row after the one of the cursor, or after the head.
    pub(super) fn new_table_row(&mut self, table: &Range<usize>) {
        let row = self.cursor().0.max(table.start + 1);
        let columns = cells(&self.area.lines()[table.start]).len();
        self.jump((row, self.width(row)));
        self.area
            .insert_str(format!("\n|{}", "  |".repeat(columns)));
        self.align_table(table.start..table.end + 1);
        self.typed = false;
        self.jump((row + 1, self.cell(row + 1, 0).0));
    }

    pub(super) fn replace_line(&mut self, row: usize, text: &str) {
        if self.area.lines()[row] != text {
            self.remove((row, 0), (row, self.width(row)));
            self.area.insert_str(text);
        }
    }
}

/// The same table, with every column as wide as its longest cell. The text of
/// the cells does not change.
fn aligned(lines: &[String]) -> Vec<String> {
    let rows: Vec<Vec<&str>> = lines
        .iter()
        .map(|line| cells(line).into_iter().map(|cell| &line[cell]).collect())
        .collect();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let aligns = lines.get(1).map_or(Vec::new(), |line| aligns(line));
    let cell = |row: usize, column: usize| rows[row].get(column).copied().unwrap_or_default();
    let widths: Vec<usize> = (0..columns)
        .map(|column| {
            let others = (0..rows.len()).filter(|&row| row != 1);
            let widths = others.map(|row| Span::raw(cell(row, column)).width());
            widths.max().unwrap_or(0).max(3)
        })
        .collect();
    let first = lines.first().map_or("", String::as_str);
    let indent = &first[..first.len() - first.trim_start().len()];
    let row = |row: usize| {
        let mut line = format!("{indent}|");
        for (column, &width) in widths.iter().enumerate() {
            let text = cell(row, column);
            let text = if row == 1 {
                let start = if text.starts_with(':') { ":" } else { "" };
                let end = if text.len() > 1 && text.ends_with(':') {
                    ":"
                } else {
                    ""
                };
                let dashes = "-".repeat(width - start.len() - end.len());
                format!("{start}{dashes}{end}")
            } else {
                let align = aligns.get(column).copied().unwrap_or(Align::Left);
                let (before, after) = padding(align, width - Span::raw(text).width());
                format!("{}{text}{}", " ".repeat(before), " ".repeat(after))
            };
            line.push_str(&format!(" {text} |"));
        }
        line
    };
    (0..rows.len()).map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_line_up() {
        let table = ["|a|日本語|", "|--:|:-:|", "| long | b", "||c|d|"].map(String::from);
        let expected = [
            "|    a | 日本語 |     |",
            "| ---: | :----: | --- |",
            "| long |   b    |     |",
            "|      |   c    | d   |",
        ];
        assert_eq!(aligned(&table), expected);
        assert_eq!(aligned(&expected.map(String::from)), expected);
    }
}
