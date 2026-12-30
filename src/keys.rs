//! Vim-style keys, shared by every screen: counts, `g`, `d` and `ctrl-w` commands.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// High enough for any real jump, low enough for date arithmetic.
const MAX_COUNT: u32 = 9999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// What a key means. Each screen decides what its lines, blocks and panes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    /// `w`, which is for the weekly review on the notes screen, and `b`, which
    /// is for the budgets on the money screen and the boards on the kanban screen
    NextWord,
    PreviousWord,
    /// `0` and `$`
    LineStart,
    LineEnd,
    /// `gg` and `G`
    First,
    Last,
    /// `{` and `}`
    PreviousBlock,
    NextBlock,
    /// `K` and `J`, `ctrl-w` commands and `tab`
    PreviousPane,
    NextPane,
    /// `H` and `gT`
    PreviousTab,
    /// `L`, where a count is how many to move by
    TabAfter,
    /// `gt`, where a count is the number of the tab
    NextTab,
    Toggle,
    /// `a` and `A`
    Add,
    AddFolder,
    /// `e` or `i`
    Edit,
    /// `enter`
    Open,
    /// `r`, and the recurring entries on the money screen
    Rename,
    /// `t`
    Today,
    /// `E`
    EditFile,
    /// `f`
    Filter,
    /// `s`, which is for the savings on the money screen
    Sync,
    /// `+` and `-`
    ZoomIn,
    ZoomOut,
    /// `dd`
    Delete,
    Undo,
    /// `/`, `n` and `N`
    Search,
    SearchNext,
    SearchPrevious,
    /// `p`, for screens where `n` is the next one of something
    Previous,
    /// `m`, to move something with the next keys
    Grab,
    /// `<` and `>`
    MoveBack,
    MoveOn,
    /// `?`
    Help,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub action: Action,
    /// The number typed before the command, as in `3j`.
    pub count: Option<u32>,
}

impl From<Action> for Command {
    fn from(action: Action) -> Self {
        Self {
            action,
            count: None,
        }
    }
}

impl Command {
    /// How many times to repeat the action.
    pub fn times(self) -> u32 {
        self.count.unwrap_or(1)
    }

    /// Moves in a list, or returns none if the command is not a movement.
    pub fn move_in_list(self, row: usize, length: usize) -> Option<usize> {
        let times = self.times() as usize;
        let last = length.saturating_sub(1);
        let line = self.count.map(|line| line as usize - 1);
        let row = match self.action {
            Action::Down => row + times,
            Action::Up => row.saturating_sub(times),
            Action::First => line.unwrap_or(0),
            Action::Last => line.unwrap_or(last),
            _ => return None,
        };
        Some(row.min(last))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prefix {
    G,
    D,
    Window,
}

/// The part of a command typed so far.
#[derive(Debug, Default)]
pub struct Keys {
    count: Option<u32>,
    prefix: Option<Prefix>,
}

impl Keys {
    /// Takes one key, and returns a command once it is complete. A key that
    /// does not fit cancels the command, as in Vim.
    pub fn press(&mut self, key: KeyEvent) -> Option<Command> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.prefix.is_none() && !control {
            match key.code {
                KeyCode::Char(digit @ '0'..='9') if digit != '0' || self.count.is_some() => {
                    self.count = Some(add_digit(self.count, digit));
                    return None;
                }
                KeyCode::Char('g') => {
                    self.prefix = Some(Prefix::G);
                    return None;
                }
                KeyCode::Char('d') => {
                    self.prefix = Some(Prefix::D);
                    return None;
                }
                _ => {}
            }
        }
        if self.prefix.is_none() && control && key.code == KeyCode::Char('w') {
            self.prefix = Some(Prefix::Window);
            return None;
        }

        let Keys { count, prefix } = std::mem::take(self);
        let action = match prefix {
            Some(Prefix::G) => after_g(key.code),
            Some(Prefix::D) => (key.code == KeyCode::Char('d')).then_some(Action::Delete),
            Some(Prefix::Window) => after_window(key.code),
            None if control => None,
            None if key.modifiers.contains(KeyModifiers::SHIFT) => {
                shifted_arrow(key.code).or_else(|| single(key.code))
            }
            None => single(key.code),
        }?;
        Some(Command { action, count })
    }

    /// The unfinished command, to show on screen.
    pub fn pending(&self) -> String {
        let count = self.count.map(|count| count.to_string());
        let prefix = match self.prefix {
            Some(Prefix::G) => "g",
            Some(Prefix::D) => "d",
            Some(Prefix::Window) => "^W",
            None => "",
        };
        count.unwrap_or_default() + prefix
    }
}

/// The number typed so far with one more digit, up to the highest count.
pub fn add_digit(count: Option<u32>, digit: char) -> u32 {
    let digit = digit.to_digit(10).unwrap_or(0);
    (count.unwrap_or(0) * 10 + digit).min(MAX_COUNT)
}

fn shifted_arrow(key: KeyCode) -> Option<Action> {
    Some(match key {
        KeyCode::Left => Action::PreviousTab,
        KeyCode::Right => Action::TabAfter,
        KeyCode::Up => Action::PreviousPane,
        KeyCode::Down => Action::NextPane,
        _ => return None,
    })
}

/// The key for a character of a hint. Special keys use the control characters
/// that stand for them: `\x1b` is escape, `\n` is enter, `\t` is tab and `\x10`
/// is ctrl-p.
pub fn key_for(character: char) -> KeyEvent {
    match character {
        '\t' => KeyCode::Tab.into(),
        '\n' => KeyCode::Enter.into(),
        '\x1b' => KeyCode::Esc.into(),
        '\x10' => KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL),
        character => KeyCode::Char(character).into(),
    }
}

fn single(key: KeyCode) -> Option<Action> {
    Some(match key {
        KeyCode::Char('h') | KeyCode::Left => Action::Left,
        KeyCode::Char('l') | KeyCode::Right => Action::Right,
        KeyCode::Char('k') | KeyCode::Up => Action::Up,
        KeyCode::Char('j') | KeyCode::Down => Action::Down,
        KeyCode::Char('H') => Action::PreviousTab,
        KeyCode::Char('L') => Action::TabAfter,
        KeyCode::Char('K') => Action::PreviousPane,
        KeyCode::Char('J') => Action::NextPane,
        KeyCode::Char('w') => Action::NextWord,
        KeyCode::Char('b') => Action::PreviousWord,
        KeyCode::Char('0' | '^') => Action::LineStart,
        KeyCode::Char('$') => Action::LineEnd,
        KeyCode::Char('G') => Action::Last,
        KeyCode::Char('{' | '[') => Action::PreviousBlock,
        KeyCode::Char('}' | ']') => Action::NextBlock,
        KeyCode::BackTab => Action::PreviousPane,
        KeyCode::Tab => Action::NextPane,
        KeyCode::Char(' ') => Action::Toggle,
        KeyCode::Char('a') => Action::Add,
        KeyCode::Char('A') => Action::AddFolder,
        KeyCode::Char('e' | 'i') => Action::Edit,
        KeyCode::Char('E') => Action::EditFile,
        KeyCode::Char('r') => Action::Rename,
        KeyCode::Char('t') => Action::Today,
        KeyCode::Char('f') => Action::Filter,
        KeyCode::Char('s') => Action::Sync,
        KeyCode::Char('+' | '=') => Action::ZoomIn,
        KeyCode::Char('-') => Action::ZoomOut,
        KeyCode::Enter => Action::Open,
        KeyCode::Char('u') => Action::Undo,
        KeyCode::Char('/') => Action::Search,
        KeyCode::Char('n') => Action::SearchNext,
        KeyCode::Char('N') => Action::SearchPrevious,
        KeyCode::Char('p') => Action::Previous,
        KeyCode::Char('m') => Action::Grab,
        KeyCode::Char('<') => Action::MoveBack,
        KeyCode::Char('>') => Action::MoveOn,
        KeyCode::Char('?') => Action::Help,
        KeyCode::Char('q') => Action::Quit,
        _ => return None,
    })
}

fn after_g(key: KeyCode) -> Option<Action> {
    match key {
        KeyCode::Char('g') => Some(Action::First),
        KeyCode::Char('t') => Some(Action::NextTab),
        KeyCode::Char('T') => Some(Action::PreviousTab),
        _ => None,
    }
}

fn after_window(key: KeyCode) -> Option<Action> {
    match key {
        KeyCode::Char('h' | 'k' | 'W') | KeyCode::Left | KeyCode::Up => Some(Action::PreviousPane),
        KeyCode::Char('l' | 'j' | 'w') | KeyCode::Right | KeyCode::Down => Some(Action::NextPane),
        _ => None,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Turns `3j` or `^Wl` into key events. `^` followed by a letter is ctrl.
    pub fn events(text: &str) -> Vec<KeyEvent> {
        let mut events = Vec::new();
        let mut chars = text.chars().peekable();
        while let Some(key) = chars.next() {
            events.push(match chars.next_if(|_| key == '^') {
                Some(letter) => KeyEvent::new(
                    KeyCode::Char(letter.to_ascii_lowercase()),
                    KeyModifiers::CONTROL,
                ),
                None => KeyCode::Char(key).into(),
            });
        }
        events
    }

    fn commands(text: &str) -> Vec<(Action, Option<u32>)> {
        let mut keys = Keys::default();
        events(text)
            .into_iter()
            .filter_map(|key| keys.press(key))
            .map(|command| (command.action, command.count))
            .collect()
    }

    #[test]
    fn counts_apply_to_one_command() {
        assert_eq!(
            commands("12jj"),
            [(Action::Down, Some(12)), (Action::Down, None)]
        );
        assert_eq!(commands("10l"), [(Action::Right, Some(10))]);
        assert_eq!(commands("0"), [(Action::LineStart, None)]);
        assert_eq!(commands("99999999999j"), [(Action::Down, Some(MAX_COUNT))]);
    }

    #[test]
    fn prefixes_make_two_key_commands() {
        assert_eq!(
            commands("gg3gtgT^Wl^W^w"),
            [
                (Action::First, None),
                (Action::NextTab, Some(3)),
                (Action::PreviousTab, None),
                (Action::NextPane, None),
                (Action::NextPane, None),
            ]
        );
    }

    #[test]
    fn a_wrong_key_cancels_the_command() {
        assert_eq!(commands("3gxj"), [(Action::Down, None)]);
        assert_eq!(commands("5zj"), [(Action::Down, None)]);
        let mut keys = Keys::default();
        keys.press(KeyCode::Char('5').into());
        keys.press(KeyCode::Char('g').into());
        assert_eq!(keys.pending(), "5g");
        assert_eq!(keys.press(KeyCode::Esc.into()), None);
        assert_eq!(keys.pending(), "");
    }

    #[test]
    fn shift_with_a_movement_key_changes_the_tab_or_pane() {
        let actions = [
            Action::PreviousTab,
            Action::NextPane,
            Action::PreviousPane,
            Action::TabAfter,
        ];
        assert_eq!(commands("HJKL"), actions.map(|action| (action, None)));
        let arrow = KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT);
        let command = Keys::default().press(arrow).unwrap();
        assert_eq!(command.action, Action::TabAfter);
    }

    #[test]
    fn control_keys_are_not_plain_keys() {
        assert_eq!(commands("^q^j^3"), []);
    }
}
