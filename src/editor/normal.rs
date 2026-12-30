//! Normal and visual mode: Vim's commands.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::motions::Reach;
use super::{Editor, Mode, Outcome, Position, Register};
use crate::keys::{Action, Command, add_digit};

impl Editor {
    pub(super) fn press_normal(&mut self, key: KeyEvent) -> Outcome {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return self.press_control(key.code);
        }
        let is_arrow = matches!(
            key.code,
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down
        );
        if is_arrow && key.modifiers.contains(KeyModifiers::SHIFT) {
            self.clear_pending();
            return Outcome::Pass;
        }
        match self.prefix.take() {
            Some('r') => {
                if let KeyCode::Char(character) = key.code {
                    self.replace(character);
                }
                self.clear_pending();
                return Outcome::Done;
            }
            Some(_) => return self.press_after_g(key.code),
            None => {}
        }
        let code = match key.code {
            KeyCode::Char(digit @ '0'..='9') if digit != '0' || self.count.is_some() => {
                self.count = Some(add_digit(self.count, digit));
                return Outcome::Done;
            }
            KeyCode::Char(prefix @ ('g' | 'r')) => {
                self.prefix = Some(prefix);
                return Outcome::Done;
            }
            code => code,
        };

        if let KeyCode::Char(operator @ ('d' | 'c' | 'y')) = code {
            if self.selection().is_some() {
                self.operate_on_selection(operator);
            } else if self
                .operator
                .is_some_and(|(pending, _)| pending == operator)
            {
                let first = self.cursor().0;
                let last = first + self.times() - 1;
                self.operate(operator, (first, 0), (last, 0), Reach::Lines);
            } else if self.operator.is_none() {
                self.operator = Some((operator, self.count.take()));
                return Outcome::Done;
            }
            self.clear_pending();
            return Outcome::Done;
        }

        if let Some((target, reach)) = self.motion(code) {
            self.apply_motion(target, reach);
            return Outcome::Done;
        }
        let outcome = if self.operator.is_none() {
            self.press_command(code)
        } else {
            Outcome::Done
        };
        self.clear_pending();
        outcome
    }

    pub(super) fn press_control(&mut self, code: KeyCode) -> Outcome {
        let times = self.times();
        self.clear_pending();
        let page = self.view.get().height as isize;
        match code {
            KeyCode::Char('w') => return Outcome::Pass,
            KeyCode::Char('r') => self.repeat(times, Self::redo),
            KeyCode::Char('d') => self.scroll((page / 2).max(1)),
            KeyCode::Char('u') => self.scroll(-(page / 2).max(1)),
            KeyCode::Char('f') => self.scroll(page.max(1)),
            KeyCode::Char('b') => self.scroll(-page.max(1)),
            _ => {}
        }
        self.go_to(self.cursor());
        Outcome::Done
    }

    pub(super) fn press_after_g(&mut self, code: KeyCode) -> Outcome {
        let count = self.count;
        match code {
            KeyCode::Char('g') => {
                let row = count.map_or(0, |line| line as usize - 1);
                self.apply_motion((row.min(self.last_row()), 0), Reach::Lines);
            }
            KeyCode::Char('j') => {
                let times = self.times();
                self.repeat(times, |editor| editor.move_row(1));
                self.go_to(self.cursor());
            }
            KeyCode::Char('k') => {
                let times = self.times();
                self.repeat(times, |editor| editor.move_row(-1));
                self.go_to(self.cursor());
            }
            // `J` alone goes to the next pane, so joining lines is `gJ`.
            KeyCode::Char('J') if self.mode == Mode::Normal => {
                self.join(self.times().max(2) - 1);
            }
            KeyCode::Char(tab @ ('t' | 'T')) => {
                self.clear_pending();
                let action = if tab == 't' {
                    Action::NextTab
                } else {
                    Action::PreviousTab
                };
                return Outcome::Command(Command { action, count });
            }
            _ => {}
        }
        self.clear_pending();
        Outcome::Done
    }

    pub(super) fn press_command(&mut self, code: KeyCode) -> Outcome {
        let (row, column) = self.cursor();
        let width = self.width(row);
        let times = self.times();
        let visual = self.selection().is_some();
        let app = |action| {
            Outcome::Command(Command {
                action,
                count: None,
            })
        };
        match code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.go_to((row, column));
            }
            KeyCode::Char(kind @ ('v' | 'V')) => {
                let lines = kind == 'V';
                self.mode = match self.mode {
                    Mode::Visual { lines: old, .. } if old == lines => Mode::Normal,
                    Mode::Visual { anchor, .. } => Mode::Visual { anchor, lines },
                    _ => Mode::Visual {
                        anchor: (row, column),
                        lines,
                    },
                };
                self.go_to((row, column));
            }
            KeyCode::Char('x') | KeyCode::Delete if visual => self.operate_on_selection('d'),
            KeyCode::Char('s') if visual => self.operate_on_selection('c'),
            KeyCode::Char('o') if visual => {
                if let Mode::Visual { anchor, lines } = self.mode {
                    let cursor = (row, column);
                    self.mode = Mode::Visual {
                        anchor: cursor,
                        lines,
                    };
                    self.go_to(anchor);
                }
            }
            KeyCode::Char('/') => return app(Action::Search),
            KeyCode::Char('n') => return app(Action::SearchNext),
            KeyCode::Char('N') => return app(Action::SearchPrevious),
            _ if visual => {}

            KeyCode::Char('i') => self.insert_at((row, column)),
            KeyCode::Char('a') => self.insert_at((row, (column + 1).min(width))),
            KeyCode::Char('I') => self.insert_at((row, self.indent(row))),
            KeyCode::Char('A') => self.insert_at((row, width)),
            KeyCode::Char('o') => {
                self.insert_at((row, width));
                if let Some(table) = self.table() {
                    self.new_table_row(&table);
                } else {
                    let (_, next) = self.next_marker(row);
                    self.area.insert_newline();
                    self.area.insert_str(next);
                    self.renumber(row + 1);
                }
            }
            KeyCode::Char('O') => {
                self.insert_at((row, 0));
                self.area.insert_newline();
                self.jump((row, 0));
            }
            KeyCode::Char('x') | KeyCode::Delete => {
                let end = (row, (column + times).min(width));
                self.operate('d', (row, column), end, Reach::Before);
            }
            KeyCode::Char('X') => {
                let start = (row, column.saturating_sub(times));
                self.operate('d', start, (row, column), Reach::Before);
            }
            KeyCode::Char('s') => {
                let end = (row, (column + times).min(width));
                self.operate('c', (row, column), end, Reach::Before);
            }
            KeyCode::Char('D') => self.operate('d', (row, column), (row, width), Reach::Before),
            KeyCode::Char('C') => self.operate('c', (row, column), (row, width), Reach::Before),
            KeyCode::Char('Y') => {
                self.operate('y', (row, 0), (row + times - 1, 0), Reach::Lines);
            }
            KeyCode::Char('S') => {
                self.operate('c', (row, 0), (row + times - 1, 0), Reach::Lines);
            }
            KeyCode::Char('p') => self.paste(times, true),
            KeyCode::Char('P') => self.paste(times, false),
            KeyCode::Char('u') => self.repeat(times, Self::undo),
            KeyCode::Char(' ') => {
                self.toggle_checkbox(row);
            }
            KeyCode::Enter => return app(Action::Open),
            KeyCode::Char(tab @ ('H' | 'L')) => {
                let action = if tab == 'H' {
                    Action::PreviousTab
                } else {
                    Action::TabAfter
                };
                let count = self.count;
                return Outcome::Command(Command { action, count });
            }
            _ => return Outcome::Pass,
        }
        Outcome::Done
    }

    pub(super) fn apply_motion(&mut self, target: Position, reach: Reach) {
        if let Some((operator, _)) = self.operator {
            let cursor = self.cursor();
            self.operate(operator, cursor.min(target), cursor.max(target), reach);
        } else {
            let vertical = reach == Reach::Lines;
            self.go_to(target);
            if !vertical {
                self.goal = self.cursor().1;
            }
        }
        self.clear_pending();
    }

    pub(super) fn operate_on_selection(&mut self, operator: char) {
        let Some((first, last)) = self.selection() else {
            return;
        };
        let reach = if matches!(self.mode, Mode::Visual { lines: true, .. }) {
            Reach::Lines
        } else {
            Reach::Through
        };
        self.mode = Mode::Normal;
        self.operate(operator, first, last, reach);
    }

    /// Runs `d`, `c` or `y` on a part of the text.
    pub(super) fn operate(
        &mut self,
        operator: char,
        first: Position,
        last: Position,
        reach: Reach,
    ) {
        let last_row = last.0.min(self.last_row());
        let (start, end) = match reach {
            Reach::Before => (first, last),
            Reach::Through => (first, (last_row, (last.1 + 1).min(self.width(last_row)))),
            Reach::Lines => ((first.0, 0), (last_row, self.width(last_row))),
        };
        let lines = reach == Reach::Lines;
        if start == end && !lines && operator != 'c' {
            return;
        }
        self.register = Register {
            text: self.slice(start, end),
            lines,
        };
        match operator {
            'y' => self.go_to(if lines {
                (first.0, self.cursor().1)
            } else {
                start
            }),
            'c' => {
                self.begin_change();
                self.start_inserting();
                self.remove(start, end);
            }
            _ => self.change(|editor| {
                if !lines {
                    editor.remove(start, end);
                    editor.go_to(start);
                    return;
                }
                if last_row < editor.last_row() {
                    editor.remove(start, (last_row + 1, 0));
                } else if first.0 > 0 {
                    editor.remove((first.0 - 1, editor.width(first.0 - 1)), end);
                } else {
                    editor.remove(start, end);
                }
                let row = first.0.min(editor.last_row());
                editor.go_to((row, editor.indent(row)));
            }),
        }
        self.goal = self.cursor().1;
    }

    pub(super) fn replace(&mut self, character: char) {
        let (row, column) = self.cursor();
        let end = column + self.times();
        if end > self.width(row) || self.mode != Mode::Normal {
            return;
        }
        self.change(|editor| {
            editor.remove((row, column), (row, end));
            let text: String = std::iter::repeat_n(character, end - column).collect();
            editor.area.insert_str(text);
            editor.jump((row, end - 1));
        });
    }

    pub(super) fn join(&mut self, times: usize) {
        self.change(|editor| {
            for _ in 0..times {
                let row = editor.cursor().0;
                if row == editor.last_row() {
                    break;
                }
                let width = editor.width(row);
                let next = &editor.area.lines()[row + 1];
                let indent = next.chars().take_while(|c| c.is_whitespace()).count();
                let space = if width > 0 && next.chars().count() > indent {
                    " "
                } else {
                    ""
                };
                editor.remove((row, width), (row + 1, indent));
                editor.area.insert_str(space);
                editor.go_to((row, width));
            }
        });
    }

    pub(super) fn paste(&mut self, times: usize, after: bool) {
        let Register { text, lines } = self.register.clone();
        if text.is_empty() && !lines {
            return;
        }
        let (row, column) = self.cursor();
        let width = self.width(row);
        self.change(|editor| {
            if lines {
                let text = vec![text; times].join("\n");
                let target = if after {
                    editor.jump((row, width));
                    editor.area.insert_str(format!("\n{text}"));
                    row + 1
                } else {
                    editor.jump((row, 0));
                    editor.area.insert_str(format!("{text}\n"));
                    row
                };
                editor.go_to((target, editor.indent(target)));
            } else {
                let column = if after {
                    (column + 1).min(width)
                } else {
                    column
                };
                editor.jump((row, column));
                editor.area.insert_str(text.repeat(times));
                let (row, column) = editor.cursor();
                editor.go_to((row, column.saturating_sub(1)));
            }
        });
        self.goal = self.cursor().1;
    }
}
