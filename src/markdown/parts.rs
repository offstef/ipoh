//! Cuts a line into parts that look the same, such as bold text and its marks.

use std::ops::Range;

use super::{Block, Look, Part, Show, Tone, cells, heading, is_delimiter, marker};

/// Cuts a line into parts, in order and without gaps. Tables have their own way
/// of being shown, so their lines come out as they are typed.
pub fn parts(line: &str, block: &Block) -> Vec<Part> {
    let mut parts = Parts {
        line,
        parts: Vec::new(),
    };
    let all = 0..line.len();
    match block {
        Block::Text => parts.text(),
        Block::Heading(level) => {
            let look = heading_look(*level);
            let marks = heading(line).map_or(0, |level| {
                let rest = &line[level..];
                level + rest.len() - rest.trim_start().len()
            });
            parts.push(0..marks, look, Show::Mark);
            parts.inline(marks..line.len(), look);
        }
        Block::Rule | Block::Properties => parts.push(all, Look::tone(Tone::Muted), Show::Text),
        Block::Fence => {
            let start = line.len() - line.trim_start_matches([' ', '\t', '`', '~']).len();
            let look = Look::code(Tone::Muted);
            parts.push(0..start, look, Show::Mark);
            parts.push(start..line.len(), look, Show::Text);
        }
        Block::Code(language) => parts.code(language),
        Block::Table(_) => {
            let look = Look::tone(Tone::Muted);
            let mut end = 0;
            for cell in cells(line) {
                parts.push(end..cell.start, look, Show::Text);
                end = cell.end;
                if is_delimiter(line) {
                    parts.push(cell, look, Show::Text);
                } else {
                    parts.inline(cell, Look::default());
                }
            }
            parts.push(end..line.len(), look, Show::Text);
        }
    }
    parts.parts
}

/// The parts of the text in one cell of a table.
pub fn cell_parts(line: &str, cell: Range<usize>, is_head: bool) -> Vec<Part> {
    let mut parts = Parts {
        line,
        parts: Vec::new(),
    };
    let look = Look {
        bold: is_head,
        ..Look::default()
    };
    parts.inline(cell, look);
    parts.parts
}

fn heading_look(level: usize) -> Look {
    Look {
        tone: match level {
            1 | 2 => Tone::Accent,
            3 => Tone::Text,
            _ => Tone::Muted,
        },
        bold: true,
        underline: level == 1,
        ..Look::default()
    }
}

struct Parts<'a> {
    line: &'a str,
    parts: Vec<Part>,
}

impl Parts<'_> {
    fn push(&mut self, range: Range<usize>, look: Look, show: Show) {
        if range.is_empty() {
            return;
        }
        if let Some(last) = self.parts.last_mut()
            && show == Show::Text
            && (last.show, last.look) == (show, look)
        {
            last.range.end = range.end;
        } else {
            self.parts.push(Part { range, look, show });
        }
    }

    /// A line of a paragraph, a list or a quote.
    fn text(&mut self) {
        let line = self.line;
        let marks = marker(line);
        let accent = Look::tone(Tone::Accent);
        let mut look = Look::default();
        let mut index = 0;
        while let Some(mark) = marks[index..].chars().next() {
            let rest = &marks[index..];
            let (length, mark_look, show) = match mark {
                '>' => {
                    look.tone = Tone::Muted;
                    (1, accent, Show::Instead("▎"))
                }
                '-' | '*' | '+' if rest.len() > 2 => (2, accent, Show::Mark),
                '-' | '*' | '+' => (1, accent, Show::Instead("•")),
                '[' if rest.starts_with("[ ]") => (3, accent, Show::Instead("□")),
                '[' => {
                    look.tone = Tone::Muted;
                    (3, look, Show::Instead("■"))
                }
                '0'..='9' => (rest.trim_end().len(), accent, Show::Text),
                _ => (mark.len_utf8(), Look::default(), Show::Text),
            };
            self.push(index..index + length, mark_look, show);
            index += length;
        }
        self.inline(index..line.len(), look);
    }

    /// Text with bold, links and so on.
    fn inline(&mut self, range: Range<usize>, look: Look) {
        let line = &self.line[..range.end];
        let mut index = range.start;
        while let Some(next) = line[index..].chars().next() {
            let rest = &line[index..];
            let before = line[range.start..index].chars().next_back();
            let taken = match next {
                '\\' => self.escape(index, rest, look),
                '`' => self.inline_code(index, rest),
                '[' => self.link(index, rest, look),
                '!' if rest.starts_with("![") => self.picture(index, rest),
                '*' | '_' | '~' | '=' => self.emphasis(index, rest, before, look),
                '#' if before.is_none_or(char::is_whitespace) => {
                    let length = tag(rest).map(|tag| tag.len() + 1);
                    if let Some(length) = length {
                        let look = Look::tone(Tone::Muted);
                        self.push(index..index + length, look, Show::Text);
                    }
                    length
                }
                'h' if rest.starts_with("http://") || rest.starts_with("https://") => {
                    let length = rest.find(|c: char| c.is_whitespace() || "<>|".contains(c));
                    let address = &rest[..length.unwrap_or(rest.len())];
                    let length = address.trim_end_matches(['.', ',', ')', ':', ';']).len();
                    self.push(index..index + length, link_look(look), Show::Text);
                    Some(length)
                }
                _ => None,
            };
            index += taken.unwrap_or_else(|| {
                // A run of marks that means nothing here is all just text.
                let length = if "*_~=`".contains(next) {
                    run_length(rest, next)
                } else {
                    next.len_utf8()
                };
                self.push(index..index + length, look, Show::Text);
                length
            });
        }
    }

    fn escape(&mut self, index: usize, rest: &str, look: Look) -> Option<usize> {
        rest[1..]
            .starts_with(|c: char| c.is_ascii_punctuation())
            .then(|| {
                self.push(index..index + 1, look, Show::Mark);
                self.push(index + 1..index + 2, look, Show::Text);
                2
            })
    }

    fn inline_code(&mut self, index: usize, rest: &str) -> Option<usize> {
        let (ticks, length) = code_span(rest)?;
        let look = Look::code(Tone::Text);
        self.push(index..index + ticks, look, Show::Mark);
        self.push(index + ticks..index + length - ticks, look, Show::Text);
        self.push(index + length - ticks..index + length, look, Show::Mark);
        Some(length)
    }

    /// `[[note|text]]` or `[text](address)`.
    fn link(&mut self, index: usize, rest: &str, look: Look) -> Option<usize> {
        let look = link_look(look);
        if let Some(inside) = rest.strip_prefix("[[") {
            let end = inside.find("]]").filter(|&end| end > 0)?;
            let inside = &inside[..end];
            if inside.contains('[') {
                return None;
            }
            let look = Look {
                underline: false,
                ..look
            };
            let shown = match inside.find('|') {
                Some(bar) if bar + 1 < end => bar + 1,
                _ => 0,
            };
            self.push(index..index + 2 + shown, look, Show::Mark);
            self.push(index + 2 + shown..index + 2 + end, look, Show::Text);
            self.push(index + 2 + end..index + end + 4, look, Show::Mark);
            return Some(end + 4);
        }
        let (text, length) = web_link(rest)?;
        self.push(index..index + 1, look, Show::Mark);
        self.inline(index + 1..index + text, look);
        self.push(index + text..index + length, look, Show::Mark);
        Some(length)
    }

    /// Pictures are not shown yet, so they stay as they are typed.
    fn picture(&mut self, index: usize, rest: &str) -> Option<usize> {
        let length = if rest.starts_with("![[") {
            rest.find("]]")? + 2
        } else {
            web_link(&rest[1..])?.1 + 1
        };
        self.push(index..index + length, Look::tone(Tone::Muted), Show::Text);
        Some(length)
    }

    fn emphasis(
        &mut self,
        index: usize,
        rest: &str,
        before: Option<char>,
        look: Look,
    ) -> Option<usize> {
        let mark = rest.chars().next()?;
        let run = run_length(rest, mark);
        let is_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        if mark == '_' && is_word(before) {
            return None;
        }
        let look = match (mark, run) {
            ('*' | '_', 1) => Look {
                italic: true,
                ..look
            },
            ('*' | '_', 2) => Look { bold: true, ..look },
            ('*' | '_', 3) => Look {
                bold: true,
                italic: true,
                ..look
            },
            ('~', 2) => Look {
                strike: true,
                ..look
            },
            ('=', 2) => Look {
                marked: true,
                ..look
            },
            _ => return None,
        };
        let inside = &rest[run..];
        if inside.starts_with(char::is_whitespace) {
            return None;
        }
        let end = run + closing(inside, mark, run)?;
        self.push(index..index + run, look, Show::Mark);
        self.inline(index + run..index + end, look);
        self.push(index + end..index + end + run, look, Show::Mark);
        Some(end + run)
    }

    /// Colors code a little: comments, texts in quotes and common words.
    fn code(&mut self, language: &str) {
        const WORDS: &str = " as async await break case catch class const continue def do done \
            elif else end enum export extends false False fi finally fn for from func function if \
            impl import in interface is lambda let loop match mod mut new nil None not null or \
            package pass private pub public raise return select self static struct super switch \
            then this throw trait true True try type use var where while with yield \
            SELECT FROM WHERE AND OR ORDER BY GROUP INSERT INTO UPDATE DELETE CREATE TABLE JOIN ON ";
        let comment = match language {
            "python" | "py" | "sh" | "bash" | "zsh" | "shell" | "fish" | "toml" | "yaml"
            | "yml" | "ruby" | "rb" | "r" | "make" | "makefile" | "dockerfile" | "nix" => "#",
            "sql" | "lua" | "haskell" | "hs" => "--",
            "" | "text" | "txt" | "md" | "markdown" | "json" | "html" | "xml" => "\n",
            _ => "//",
        };
        let line = self.line;
        let is_plain = matches!(language, "" | "text" | "txt" | "md" | "markdown");
        if is_plain {
            return self.push(0..line.len(), Look::code(Tone::Text), Show::Text);
        }
        let mut index = 0;
        let mut before = None;
        while let Some(next) = line[index..].chars().next() {
            let rest = &line[index..];
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            let (length, look) = if rest.starts_with(comment)
                && (comment != "#" || before.is_none_or(char::is_whitespace))
            {
                (rest.len(), Look::code(Tone::Muted))
            } else if let Some(length) = quoted(rest) {
                (length, Look::code(Tone::Accent))
            } else if is_word(next) {
                let length = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
                let bold = WORDS.contains(&format!(" {} ", &rest[..length]));
                let look = Look {
                    bold,
                    ..Look::code(Tone::Text)
                };
                (length, look)
            } else {
                (next.len_utf8(), Look::code(Tone::Text))
            };
            self.push(index..index + length, look, Show::Text);
            before = rest[..length].chars().next_back();
            index += length;
        }
    }
}

/// How many times a mark is repeated at the start.
fn run_length(text: &str, mark: char) -> usize {
    text.len() - text.trim_start_matches(mark).len()
}

fn link_look(look: Look) -> Look {
    Look {
        tone: Tone::Accent,
        underline: true,
        ..look
    }
}

/// The length of a text in quotes at the start. A lone `'`, as in the lifetimes
/// of Rust, is not one.
fn quoted(text: &str) -> Option<usize> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut escaped = false;
    for (index, character) in text.char_indices().skip(1) {
        if character == quote && !escaped {
            return Some(index + 1);
        }
        if quote == '\'' && ",<>&".contains(character) {
            return None;
        }
        escaped = character == '\\' && !escaped;
    }
    None
}

/// The number of backticks and the whole length of the code at the start.
fn code_span(text: &str) -> Option<(usize, usize)> {
    let ticks = run_length(text, '`');
    let mut index = ticks;
    while let Some(next) = text[index..].find('`') {
        index += next;
        let run = run_length(&text[index..], '`');
        index += run;
        if run == ticks {
            return Some((ticks, index));
        }
    }
    None
}

/// Where the text ends in `[text](address)`, and the length of all of it.
fn web_link(text: &str) -> Option<(usize, usize)> {
    let middle = text.find("](")?;
    let inside = text.get(1..middle)?;
    if inside.is_empty() || inside.contains(['[', ']']) {
        return None;
    }
    let mut depth = 0;
    for (index, character) in text[middle + 1..].char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some((middle, middle + index + 2));
        }
    }
    None
}

/// Where the marks that end bold text and the like start.
fn closing(text: &str, mark: char, run: usize) -> Option<usize> {
    let mut index = 0;
    // How many marks started something inside.
    let mut open = 0;
    while let Some(next) = text[index..].chars().next() {
        let rest = &text[index..];
        if next == '\\' {
            index += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
        } else if next == '`' {
            let ticks = run_length(rest, '`');
            index += code_span(rest).map_or(ticks, |(_, length)| length);
        } else if next == mark {
            let count = run_length(rest, mark);
            let before = text[..index].chars().next_back();
            let after = rest[count..].chars().next();
            let ends_word = mark != '_' || !after.is_some_and(char::is_alphanumeric);
            let ends = before.is_some_and(|c| !c.is_whitespace()) && ends_word;
            // In `*a **b***`, the last mark is the one that ends this.
            if ends && (count == run || (open > 0 && count == open + run)) {
                return Some(index + count - run);
            }
            open = if ends && count == open { 0 } else { count };
            index += count;
        } else {
            index += next.len_utf8();
        }
    }
    None
}

/// The tag after a `#`. As in Obsidian, one of only digits does not count.
pub fn tag(text: &str) -> Option<&str> {
    let text = text.strip_prefix('#')?;
    let is_part = |c: char| c.is_alphanumeric() || "_-/".contains(c);
    let end = text.find(|c| !is_part(c)).unwrap_or(text.len());
    let is_tag = text[..end].chars().any(|c| !c.is_ascii_digit());
    is_tag.then_some(&text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lifetime_is_not_a_text() {
        assert_eq!(quoted("'a, 'b"), None);
    }
}
