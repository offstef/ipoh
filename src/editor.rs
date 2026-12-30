//! The note editor: a text area with Vim's normal, insert and visual modes.

mod completion;
mod insert;
pub mod layout;
mod motions;
mod normal;
mod tables;

use std::cell::Cell;

use ratatui::crossterm::event::KeyEvent;
use ratatui_textarea::{CursorMove, TextArea};

use crate::keys::Command;
use crate::markdown::{Block, blocks, marker};
pub use completion::Trigger;
use layout::{Document, Place, Row};

/// Row and column, counted in characters.
type Position = (usize, usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    /// Selecting from this position to the cursor.
    Visual {
        anchor: Position,
        lines: bool,
    },
}

/// Copied or deleted text.
#[derive(Clone, Debug, Default)]
pub struct Register {
    text: String,
    lines: bool,
}

pub enum Outcome {
    Done,
    /// The key belongs to the app, not to the text.
    Command(Command),
    Pass,
}

/// How the note was last drawn.
#[derive(Clone, Copy, Debug, Default)]
struct View {
    width: usize,
    height: usize,
    /// The first row on screen.
    top: Place,
    /// Nothing is shown as typed while another pane is in use.
    focused: bool,
}

pub struct Editor {
    pub area: TextArea<'static>,
    pub mode: Mode,
    pub register: Register,
    count: Option<u32>,
    operator: Option<(char, Option<u32>)>,
    prefix: Option<char>,
    /// The column that `j` and `k` try to keep.
    goal: usize,
    undo: Vec<Vec<String>>,
    redo: Vec<Vec<String>>,
    line_end: &'static str,
    view: Cell<View>,
    /// The brackets and marks right after the cursor that were added for the
    /// user, who may still type them.
    closing: String,
    /// Something was typed since the table was last lined up.
    typed: bool,
}

impl Editor {
    pub fn new(text: &str, register: Register) -> Self {
        Self {
            area: text_area(text.lines().map(String::from).collect()),
            mode: Mode::Normal,
            register,
            count: None,
            operator: None,
            prefix: None,
            goal: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            line_end: if text.contains("\r\n") { "\r\n" } else { "\n" },
            view: Cell::default(),
            closing: String::new(),
            typed: false,
        }
    }

    /// The text as it is saved, always with an end to the last line.
    pub fn text(&self) -> String {
        if self.area.is_empty() {
            return String::new();
        }
        self.area.lines().join(self.line_end) + self.line_end
    }

    /// The unfinished command, to show on screen.
    pub fn pending(&self) -> String {
        let number = |count: Option<u32>| count.map(|count| count.to_string()).unwrap_or_default();
        let (operator, first) = match self.operator {
            Some((operator, count)) => (operator.to_string(), number(count)),
            None => Default::default(),
        };
        let prefix = self.prefix.map(String::from).unwrap_or_default();
        first + &operator + &number(self.count) + &prefix
    }

    pub fn is_pending(&self) -> bool {
        !self.pending().is_empty()
    }

    pub fn cursor(&self) -> Position {
        let cursor = self.area.cursor();
        (cursor.0, cursor.1)
    }

    /// The selected positions, first and last, both included.
    pub fn selection(&self) -> Option<(Position, Position)> {
        let Mode::Visual { anchor, lines } = self.mode else {
            return None;
        };
        let cursor = self.cursor();
        let (first, last) = (anchor.min(cursor), anchor.max(cursor));
        Some(if lines {
            ((first.0, 0), (last.0, usize::MAX))
        } else {
            (first, last)
        })
    }

    /// Starts inserting on a new line at the end, or on the last one if it is
    /// empty.
    pub fn start_at_end(&mut self) {
        let row = self.last_row();
        let width = self.width(row);
        self.insert_at((row, width));
        if width > 0 {
            self.area.insert_newline();
        }
    }

    pub fn go_to(&mut self, (row, column): Position) {
        let row = row.min(self.last_row());
        let limit = match self.mode {
            Mode::Normal => self.width(row).saturating_sub(1),
            _ => self.width(row),
        };
        self.jump((row, column.min(limit)));
    }

    /// Puts the cursor where the mouse clicked.
    pub fn click(&mut self, position: Position) {
        self.clear_pending();
        self.settle();
        self.go_to(position);
        self.goal = self.cursor().1;
    }

    /// The note as it was last drawn.
    fn document(&self) -> Document<'_> {
        let view = self.view.get();
        let row = self.cursor().0;
        let edited = match self.selection() {
            Some((first, last)) => (first.0, last.0),
            None => (row, row),
        };
        let raw = view.focused.then_some(edited);
        let typing = self.mode == Mode::Insert;
        Document::new(self.area.lines(), raw, view.width, typing)
    }

    /// The rows to draw, and where the cursor is among them. Scrolls so that it
    /// is on screen.
    pub fn draw(&self, width: usize, height: usize, focused: bool) -> (Vec<Row<'_>>, Position) {
        let mut view = View {
            width,
            height,
            focused,
            ..self.view.get()
        };
        self.view.set(view);
        let document = self.document();
        let (cursor, x) = document.locate(self.cursor());
        let highest = document.walk(cursor, -(height.saturating_sub(1) as isize));
        view.top = document.walk(view.top.min(document.end()), 0);
        view.top = view.top.min(cursor).max(highest);
        self.view.set(view);
        let rows = document.page(view.top, height);
        let first = (0..height).find(|&y| document.walk(view.top, y as isize) == cursor);
        (rows, (first.unwrap_or(0), x))
    }

    /// The character at a place on the screen, and whether that is on the box
    /// of a formatted checkbox.
    pub fn at(&self, x: usize, y: usize) -> (Position, bool) {
        let document = self.document();
        let place = document.walk(self.view.get().top, y as isize);
        let line = place.0;
        let column = document.column_at(place, x);
        let is_box = self.checkbox(line).is_some_and(|(start, _)| {
            let is_edited = self.view.get().focused && self.cursor().0 == line;
            place.1 == 0 && column == start && !is_edited
        });
        ((line, column), is_box)
    }

    /// Scrolls by rows. The cursor stays on screen.
    pub fn scroll(&mut self, rows: isize) {
        let mut view = self.view.get();
        let document = self.document();
        let page = view.height.saturating_sub(1) as isize;
        let lowest = document.walk(document.end(), -page);
        view.top = document.walk(view.top, rows).min(lowest);
        let bottom = document.walk(view.top, page);
        let (cursor, x) = document.locate(self.cursor());
        let target = cursor.clamp(view.top, bottom);
        let column = document.column_at(target, x);
        self.view.set(view);
        if target != cursor {
            self.go_to((target.0, column));
        }
    }

    /// Moves by rows of the screen, which are parts of a line if it is wrapped.
    fn move_row(&mut self, by: isize) {
        let last = self.last_row();
        // The line of the cursor is shown as typed, so the target will be too.
        let typing = self.mode == Mode::Insert;
        let width = self.view.get().width;
        let document = Document::new(self.area.lines(), Some((0, last)), width, typing);
        let (place, x) = document.locate(self.cursor());
        let target = document.walk(place, by);
        if target != place {
            let column = document.column_at(target, x);
            self.go_to((target.0, column));
        }
    }

    /// Moves to the next or previous place with this text, ignoring case.
    pub fn find(&mut self, text: &str, forward: bool) -> bool {
        let text = text.to_lowercase();
        if text.is_empty() {
            return false;
        }
        let mut found = Vec::new();
        for (row, line) in self.area.lines().iter().enumerate() {
            let line = line.to_lowercase();
            for (index, _) in line.match_indices(&text) {
                found.push((row, line[..index].chars().count()));
            }
        }
        let cursor = self.cursor();
        let target = if forward {
            found.iter().find(|&&position| position > cursor)
        } else {
            found.iter().rev().find(|&&position| position < cursor)
        };
        let wrapped = if forward { found.first() } else { found.last() };
        match target.or(wrapped) {
            Some(&position) => {
                self.go_to(position);
                self.goal = self.cursor().1;
                true
            }
            None => false,
        }
    }

    /// The column of the `[ ]` in a line, and whether it is checked.
    fn checkbox(&self, row: usize) -> Option<(usize, bool)> {
        let line = &self.area.lines()[row];
        let marks = marker(line).trim_end();
        let is_checked = !marks.ends_with("[ ]");
        let start = marks.strip_suffix(['x', 'X', ' ', ']']).and_then(|_| {
            let start = marks.rfind('[')?;
            (marks.len() == start + 3).then_some(start)
        })?;
        let is_text = blocks(self.area.lines())[row] == Block::Text;
        is_text.then(|| (line[..start].chars().count(), is_checked))
    }

    /// Checks or unchecks the `- [ ]` box on a line.
    pub fn toggle_checkbox(&mut self, row: usize) -> bool {
        let Some((start, is_checked)) = self.checkbox(row) else {
            return false;
        };
        let cursor = self.cursor();
        self.change(|editor| {
            editor.remove((row, start + 1), (row, start + 2));
            editor.area.insert_str(if is_checked { " " } else { "x" });
            editor.jump(cursor);
        });
        true
    }

    /// Puts in text from the clipboard of the terminal as it is.
    pub fn paste_text(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.closing.clear();
        if self.mode == Mode::Insert {
            self.typed = true;
            self.area.insert_str(text);
            return;
        }
        self.clear_pending();
        self.mode = Mode::Normal;
        self.change(|editor| {
            editor.area.insert_str(text);
            editor.go_to(editor.cursor());
        });
        self.goal = self.cursor().1;
    }

    pub fn press(&mut self, key: KeyEvent) -> Outcome {
        if self.mode == Mode::Insert {
            self.press_insert(key);
            return Outcome::Done;
        }
        self.press_normal(key)
    }

    fn times(&self) -> usize {
        let first = self.operator.and_then(|(_, count)| count).unwrap_or(1);
        (first * self.count.unwrap_or(1)).min(9999) as usize
    }

    fn repeat(&mut self, times: usize, mut action: impl FnMut(&mut Self)) {
        for _ in 0..times {
            action(self);
        }
    }

    fn clear_pending(&mut self) {
        self.count = None;
        self.operator = None;
        self.prefix = None;
    }

    fn last_row(&self) -> usize {
        self.area.lines().len() - 1
    }

    /// The number of characters in a line.
    fn width(&self, row: usize) -> usize {
        self.area.lines()[row].chars().count()
    }

    /// The column of the first character that is not a space.
    fn indent(&self, row: usize) -> usize {
        let line = &self.area.lines()[row];
        let indent = line.chars().take_while(|c| c.is_whitespace()).count();
        indent.min(self.width(row).saturating_sub(1))
    }

    fn jump(&mut self, (row, column): Position) {
        let limit = |value: usize| u16::try_from(value).unwrap_or(u16::MAX);
        self.area
            .move_cursor(CursorMove::Jump(limit(row), limit(column)));
    }

    fn slice(&self, start: Position, end: Position) -> String {
        let lines = &self.area.lines()[start.0..=end.0];
        let mut text = String::new();
        for (row, line) in (start.0..).zip(lines) {
            let from = if row == start.0 { start.1 } else { 0 };
            let to = if row == end.0 { end.1 } else { usize::MAX };
            if row > start.0 {
                text.push('\n');
            }
            text.extend(line.chars().skip(from).take(to.saturating_sub(from)));
        }
        text
    }

    /// Deletes from `start` up to `end`, and leaves the cursor at `start`.
    fn remove(&mut self, start: Position, end: Position) {
        self.jump(start);
        if start != end {
            self.area.start_selection();
            self.jump(end);
            self.area.cut();
        }
    }

    fn start_inserting(&mut self) {
        self.mode = Mode::Insert;
        self.closing.clear();
        self.typed = false;
    }

    fn insert_at(&mut self, position: Position) {
        self.begin_change();
        self.start_inserting();
        self.jump(position);
    }

    /// Makes one change that `u` takes back as a whole.
    fn change(&mut self, action: impl FnOnce(&mut Self)) {
        self.begin_change();
        action(self);
        self.end_change();
    }

    fn begin_change(&mut self) {
        self.undo.push(self.area.lines().to_vec());
    }

    fn end_change(&mut self) {
        if self
            .undo
            .last()
            .is_some_and(|lines| lines == self.area.lines())
        {
            self.undo.pop();
        } else {
            self.redo.clear();
        }
    }

    fn undo(&mut self) {
        if let Some(lines) = self.undo.pop() {
            self.redo.push(self.area.lines().to_vec());
            self.restore(lines, TextArea::undo);
        }
    }

    fn redo(&mut self) {
        if let Some(lines) = self.redo.pop() {
            self.undo.push(self.area.lines().to_vec());
            self.restore(lines, TextArea::redo);
        }
    }

    /// Steps through the text area's own history, which has one step for each
    /// typed character, until the text is as it was.
    fn restore(&mut self, lines: Vec<String>, step: fn(&mut TextArea<'static>) -> bool) {
        while self.area.lines() != lines {
            if !step(&mut self.area) {
                self.area = text_area(lines);
                break;
            }
        }
        self.go_to(self.cursor());
    }
}

/// Holds the text. The notes screen draws it.
fn text_area(lines: Vec<String>) -> TextArea<'static> {
    let mut area = TextArea::new(lines);
    area.set_max_histories(10_000);
    area
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};

    /// Types keys: `\x1b` is escape, `\n` is enter and `^r` is ctrl-r.
    fn type_keys(editor: &mut Editor, keys: &str) {
        let mut keys = keys.chars().peekable();
        while let Some(key) = keys.next() {
            let control = (key == '^').then(|| keys.next_if(char::is_ascii_lowercase));
            editor.press(match (key, control.flatten()) {
                (_, Some(letter)) => KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL),
                ('\x1b', _) => KeyCode::Esc.into(),
                ('\n', _) => KeyCode::Enter.into(),
                ('\t', _) => KeyCode::Tab.into(),
                ('\x08', _) => KeyCode::Backspace.into(),
                (key, _) => KeyCode::Char(key).into(),
            });
        }
    }

    fn after(text: &str, keys: &str) -> (String, Position) {
        let mut editor = Editor::new(text, Register::default());
        type_keys(&mut editor, keys);
        (editor.area.lines().join("\n"), editor.cursor())
    }

    #[test]
    fn motions() {
        let text = "one two-three\n\n  運動する now\nlast";
        for (keys, cursor) in [
            ("l", (0, 1)),
            ("99l", (0, 12)),
            ("w", (0, 4)),
            ("2w", (0, 7)),
            ("4w", (1, 0)),
            ("5w", (2, 2)),
            ("6w", (2, 4)),
            ("e", (0, 2)),
            ("$", (0, 12)),
            ("$j", (1, 0)),
            ("$2j", (2, 9)),
            ("$2jk2k", (0, 12)),
            ("G", (3, 0)),
            ("3G", (2, 0)),
            ("3G^", (2, 2)),
            ("Gb", (2, 7)),
            ("Ggg", (0, 0)),
            ("G2b", (2, 4)),
            ("}", (1, 0)),
            ("2}", (3, 3)),
            ("G{", (1, 0)),
            ("G2{", (0, 0)),
            ("G99w", (3, 3)),
        ] {
            assert_eq!(after(text, keys), (text.to_string(), cursor), "{keys}");
        }
    }

    #[test]
    fn edits() {
        for (text, keys, expected) in [
            ("one two", "dw", "two"),
            ("one two\nthree", "wdw", "one \nthree"),
            ("one two", "cwsix\x1b", "six two"),
            ("one two", "wcwsix\x1b", "one six"),
            ("one two three", "d2w", "three"),
            ("one two three", "2dw", "three"),
            ("one two", "de", " two"),
            ("one two", "$db", "one o"),
            ("one two", "wD", "one "),
            ("one two", "wCsix\x1b", "one six"),
            ("a\nb\nc", "jdd", "a\nc"),
            ("a\nb\nc", "2dd", "c"),
            ("a\nb\nc", "Gdd", "a\nb"),
            ("a\nb\nc", "5dd", ""),
            ("a\nb\nc", "dj", "c"),
            ("a\nb\nc", "jdG", "a"),
            ("a\nb\nc", "Gdgg", ""),
            ("a\nb", "ddp", "b\na"),
            ("a\nb", "yyjp", "a\nb\na"),
            ("a\nb", "yyjP", "a\na\nb"),
            ("a", "yy3p", "a\na\na\na"),
            ("ab", "xp", "ba"),
            ("abc", "2x", "c"),
            ("abc", "$X", "ac"),
            ("abc", "2rx", "xxc"),
            ("abc", "9rx", "abc"),
            ("a\n  b\nc", "3gJ", "a b c"),
            ("a\n\nb", "gJ", "a\nb"),
            ("ab", "ix\x1b", "xab"),
            ("ab", "ax\x1b", "axb"),
            (" ab", "Ix\x1b", " xab"),
            ("ab", "Ax\x1b", "abx"),
            ("a", "ob\x1b", "a\nb"),
            ("a", "Ob\x1b", "b\na"),
            ("a\nb", "ccx\x1b", "x\nb"),
            ("one two", "vey", "one two"),
            ("one two", "ved", " two"),
            ("one two", "wvbd", "wo"),
            ("a\nb\nc", "Vjd", "c"),
            ("a\nb\nc", "jVcx\x1b", "a\nx\nc"),
            ("one", "dq", "one"),
            ("", "ddxgJp", "\n"),
            ("運動する", "dw", "する"),
        ] {
            assert_eq!(after(text, keys).0, expected, "{text:?} {keys:?}");
        }
    }

    #[test]
    fn undo_takes_back_whole_changes() {
        let mut editor = Editor::new("one two\n", Register::default());
        type_keys(&mut editor, "dwAab\ncd\x1bx");
        assert_eq!(editor.text(), "twoab\nc\n");
        type_keys(&mut editor, "u");
        assert_eq!(editor.text(), "twoab\ncd\n");
        type_keys(&mut editor, "u");
        assert_eq!(editor.text(), "two\n");
        type_keys(&mut editor, "u5u");
        assert_eq!(editor.text(), "one two\n");
        type_keys(&mut editor, "^r^r");
        assert_eq!(editor.text(), "twoab\ncd\n");
        type_keys(&mut editor, "ux5^r");
        assert_eq!(editor.text(), "tw\n");
    }

    #[test]
    fn lists_go_on_until_an_empty_item() {
        assert_eq!(after("- a", "A\nb\n\nc\x1b").0, "- a\n- b\nc");
        assert_eq!(after("  - [x] a", "ob\x1b").0, "  - [x] a\n  - [ ] b");
        assert_eq!(after("- a", "i\n\x1b").0, "\n- a");
        assert_eq!(after("9. a", "A\nb\n\nc\x1b").0, "9. a\n10. b\nc");
        assert_eq!(after("> a", "A\nb\n\nc\x1b").0, "> a\n> b\nc");
        // The items after a new one count on.
        let list = "1. a\n   - x\n2. b\n3. c\n\n4. d";
        let expected = "1. a\n2. n\n   - x\n3. b\n4. c\n\n4. d";
        assert_eq!(after(list, "on\x1b").0, expected);
        // Code is not a list.
        assert_eq!(after("```\n - a", "jA\nb\x1b").0, "```\n - a\n b");
        assert_eq!(after("- a", "A\n\tb\x1b").0, "- a\n  - b");
        assert_eq!(after("1. a", "A\n\tb\x1b").0, "1. a\n   2. b");
    }

    #[test]
    fn checkboxes_toggle() {
        assert_eq!(after("  - [ ] a", "$ "), ("  - [x] a".to_string(), (0, 8)));
        assert_eq!(after("- [x] a", " ").0, "- [ ] a");
        assert_eq!(after("- a", " ").0, "- a");
    }

    #[test]
    fn brackets_and_bold_close_themselves() {
        for (text, keys, expected) in [
            ("", "i(", "()"),
            ("", "i(a)b", "(a)b"),
            ("", "i[[a]]b", "[[a]]b"),
            ("", "i[](", "[]()"),
            ("", "i- [ ] a", "- [ ] a"),
            ("", "i**a** b", "**a** b"),
            ("", "i***a*** b", "***a*** b"),
            ("", "i**a", "**a**"),
            ("", "i* a", "* a"),
            ("", "i*a* b", "*a* b"),
            ("", "i(\x08", ""),
            ("", "i**\x08", "**"),
            ("", "i[[a\x08\x08", "[]"),
            ("", "i((a))", "((a))"),
            // Not in front of a word, and only what was added is skipped.
            ("word", "i(", "(word"),
            ("a)", "$i)", "a))"),
            ("**a", "A**", "**a**"),
            ("`a", "A**", "`a**"),
        ] {
            assert_eq!(after(text, keys).0, expected, "{text:?} {keys:?}");
        }
    }

    #[test]
    fn tables_line_up_while_typing() {
        let table = "| a | b |\n|---|---|\n| c | d |";
        // Only typing changes a table, not moving through it.
        assert_eq!(after(table, "i\x1b").0, table);
        assert_eq!(after(table, "jjA\x1bko\x1b").1.0, 2);
        assert_eq!(
            after(table, "llilong \tx\ty\x1b").0,
            "| long a | bx  |\n| ------ | --- |\n| cy     | d   |"
        );
        let (text, cursor) = after(table, "jj$i\te\tf\n\nend\x1b");
        assert_eq!(
            text,
            "| a   | b   |\n| --- | --- |\n| c   | d   |\n| e   | f   |\nend"
        );
        assert_eq!(cursor, (4, 2));
        let (text, cursor) = after("|日本|b|\n|-|-|", "A\nx");
        assert_eq!(text, "| 日本 | b   |\n| ---- | --- |\n| x     |     |");
        assert_eq!(cursor, (2, 3));
        let (text, _) = after(table, "A c |\x1b");
        assert!(text.starts_with("| a   | b   | c   |\n| --- | --- | --- |\n| c"));
    }

    #[test]
    fn a_change_to_a_table_is_undone_as_one() {
        let table = "| a | b |\n|---|---|\n| c | d |";
        assert_eq!(after(table, "llilong\t\t\t\t\x1bu").0, table);
    }

    #[test]
    fn typing_can_be_completed() {
        for (text, keys, expected) in [
            ("", "i[[", Some((Trigger::Link, 2, ""))),
            ("", "i日 [[a b", Some((Trigger::Link, 4, "a b"))),
            ("", "i[[a]]", None),
            ("", "i[[a#b", None),
            ("", "i`[[a", None),
            ("```\n", "ji[[a", None),
            ("", "ix #a-b", Some((Trigger::Tag, 3, "a-b"))),
            ("", "ix#a", None),
            ("", "i# ", None),
            ("", "i  /ta", Some((Trigger::Insert, 3, "ta"))),
            ("", "ia /ta", None),
            ("", "i/usr/bin", None),
            ("", "i[[a\x1b", None),
        ] {
            let mut editor = Editor::new(text, Register::default());
            if text.starts_with("```") {
                editor.area.move_cursor(CursorMove::End);
                editor.area.insert_newline();
            }
            type_keys(&mut editor, keys);
            let found = editor.trigger();
            let found = found
                .as_ref()
                .map(|(kind, at, text)| (*kind, *at, text.as_str()));
            assert_eq!(found, expected, "{keys:?}");
        }
    }

    #[test]
    fn completing_closes_only_once() {
        let mut editor = Editor::new("", Register::default());
        type_keys(&mut editor, "i[[no");
        editor.complete(2, "note", "]]");
        type_keys(&mut editor, " [[");
        editor.complete(11, "b", "]]");
        assert_eq!(
            (editor.text(), editor.cursor()),
            ("[[note]] [[b]]\n".into(), (0, 14))
        );
        let mut editor = Editor::new("  /", Register::default());
        type_keys(&mut editor, "A");
        editor.put_lines(2, "```\n\n```", 3);
        type_keys(&mut editor, "rust\x1bu");
        assert_eq!(editor.text(), "  /\n");
    }

    #[test]
    fn the_cursor_is_always_on_screen() {
        let text = "# 題\n\n- [ ] **運動** する [[日記|にっき]] and more words\n\n\
            | a | b |\n|---|---|\n| 長い | d |\n\n```\ncode\n```\n> quote that wraps\nend";
        for (width, height) in [(1, 1), (8, 3), (20, 5), (80, 40)] {
            let mut editor = Editor::new(text, Register::default());
            editor.draw(width, height, true);
            for keys in [
                "99l", "j", "^d", "gj", "gk", "$", "G", "^u", "^b", "w", "A", "\x1b", "Vk",
            ] {
                type_keys(&mut editor, keys);
                for focused in [true, false] {
                    let (rows, (y, x)) = editor.draw(width, height, focused);
                    assert!(y < height && x < width && rows.len() <= height);
                    assert_eq!(rows[y].line, editor.cursor().0, "{width} {keys}");
                }
            }
            assert_eq!(editor.text(), text.to_string() + "\n");
        }
    }

    #[test]
    fn a_click_finds_the_character_below_formatting() {
        let mut editor = Editor::new("top\n- [ ] **運動** x\n", Register::default());
        editor.draw(40, 9, true);
        assert_eq!(editor.at(0, 1), ((1, 2), true));
        // `□ 運動 x`, where each kanji is two cells wide.
        assert_eq!(editor.at(2, 1), ((1, 8), false));
        assert_eq!(editor.at(5, 1), ((1, 9), false));
        assert_eq!(editor.at(7, 1), ((1, 13), false));
        assert_eq!(editor.at(30, 1), ((1, 14), false));
        assert!(editor.toggle_checkbox(1));
        assert_eq!(
            (editor.text(), editor.cursor()),
            ("top\n- [x] **運動** x\n".into(), (0, 0))
        );
    }

    #[test]
    fn pasted_text_stays_as_it_is() {
        let mut editor = Editor::new("", Register::default());
        type_keys(&mut editor, "i- a\n");
        editor.paste_text("- (b\r\n- c");
        type_keys(&mut editor, "\x1b");
        assert_eq!(editor.text(), "- a\n- - (b\n- c\n");
        editor.paste_text("x");
        type_keys(&mut editor, "u");
        assert_eq!(editor.text(), "- a\n- - (b\n- c\n");
    }

    #[test]
    fn text_keeps_its_line_ends() {
        for text in ["", "a\n", "a\r\nb\r\n", "a\n\n"] {
            assert_eq!(Editor::new(text, Register::default()).text(), text);
        }
    }

    #[test]
    fn finding_wraps_around() {
        let mut editor = Editor::new("Tea\ntea tea", Register::default());
        let mut find = |forward| {
            assert!(editor.find("TEA", forward));
            editor.cursor()
        };
        assert_eq!(find(true), (1, 0));
        assert_eq!(find(true), (1, 4));
        assert_eq!(find(true), (0, 0));
        assert_eq!(find(false), (1, 4));
        assert!(!editor.find("coffee", true));
    }
}
