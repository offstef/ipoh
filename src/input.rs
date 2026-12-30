//! A single line of text that can be edited.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Debug, Default)]
pub struct Input {
    text: String,
    /// Byte position of the cursor, always between two characters.
    cursor: usize,
}

impl Input {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            cursor: text.len(),
            text,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn before_cursor(&self) -> &str {
        &self.text[..self.cursor]
    }

    /// Edits the text. Returns false if the key does nothing here.
    pub fn press(&mut self, key: KeyEvent) -> bool {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('u') if control => {
                self.text.drain(..self.cursor);
                self.cursor = 0;
            }
            KeyCode::Char('w') if control => {
                let kept = self.before_cursor().trim_end();
                let start = kept.rfind(char::is_whitespace).map_or(0, |index| {
                    index + kept[index..].chars().next().map_or(1, char::len_utf8)
                });
                self.text.drain(start..self.cursor);
                self.cursor = start;
            }
            KeyCode::Char(character) if !control => {
                self.text.insert(self.cursor, character);
                self.cursor += character.len_utf8();
            }
            KeyCode::Backspace => {
                if let Some(character) = self.before_cursor().chars().next_back() {
                    self.cursor -= character.len_utf8();
                    self.text.remove(self.cursor);
                }
            }
            KeyCode::Delete => {
                if self.cursor < self.text.len() {
                    self.text.remove(self.cursor);
                }
            }
            KeyCode::Left => {
                let previous = self.before_cursor().chars().next_back();
                self.cursor -= previous.map_or(0, char::len_utf8);
            }
            KeyCode::Right => {
                let next = self.text[self.cursor..].chars().next();
                self.cursor += next.map_or(0, char::len_utf8);
            }
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_in_the_middle_of_japanese_text() {
        let mut input = Input::new("運動だ");
        for key in [
            KeyCode::Left,
            KeyCode::Backspace,
            KeyCode::Char('転'),
            KeyCode::End,
            KeyCode::Backspace,
        ] {
            assert!(input.press(key.into()));
        }
        assert_eq!(input.text(), "運転");
        input.press(KeyCode::Home.into());
        input.press(KeyCode::Backspace.into());
        input.press(KeyCode::Delete.into());
        assert_eq!((input.text(), input.before_cursor()), ("転", ""));
        assert!(!input.press(KeyCode::Tab.into()));
    }

    #[test]
    fn control_keys_delete_a_word_or_everything_before() {
        let control = |key| KeyEvent::new(KeyCode::Char(key), KeyModifiers::CONTROL);
        let mut input = Input::new("one two  ");
        input.press(control('w'));
        assert_eq!(input.text(), "one ");
        input.press(control('u'));
        assert_eq!(input.text(), "");
        input.press(control('w'));
        assert!(!input.press(control('x')));
    }
}
