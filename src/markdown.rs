//! Reads Markdown for showing it. Nothing here changes the text: a line is cut
//! into parts, and the formatted view leaves out the ones that are only marks.

mod parts;

use std::ops::Range;

use parts::tag;
pub use parts::{cell_parts, parts};

/// How a part looks. The notes screen turns this into colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub tone: Tone,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Has the background of code.
    pub code: bool,
    /// Is marked, as with a marker pen.
    pub marked: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Text,
    Accent,
    Muted,
    Border,
}

impl Look {
    fn tone(tone: Tone) -> Self {
        Self {
            tone,
            ..Self::default()
        }
    }

    fn code(tone: Tone) -> Self {
        Self {
            code: true,
            ..Self::tone(tone)
        }
    }

    pub fn border() -> Self {
        Self::tone(Tone::Border)
    }
}

/// Bytes of a line that look the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub range: Range<usize>,
    pub look: Look,
    pub show: Show,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Text,
    /// A mark, which the formatted view leaves out.
    Mark,
    /// Something else is shown in its place.
    Instead(&'static str),
}

/// What a line is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Text,
    /// With `#` marks, or with none when the line below underlines it.
    Heading(usize),
    Rule,
    /// The settings that other apps keep at the top of a note.
    Properties,
    /// The first or last line of a block of code.
    Fence,
    /// Holds the language.
    Code(String),
    /// Holds the first line and the end of its table.
    Table(Range<usize>),
}

/// What every line is.
pub fn blocks(lines: &[String]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::with_capacity(lines.len());
    if lines.first().is_some_and(|line| line == "---")
        && let Some(end) = lines.iter().skip(1).position(|line| line == "---")
    {
        blocks.resize(end + 2, Block::Properties);
    }
    while let Some(line) = lines.get(blocks.len()) {
        let row = blocks.len();
        if let Some((mark, length, language)) = fence(line) {
            let is_end = |line: &String| {
                fence(line).is_some_and(|(other, count, rest)| {
                    other == mark && count >= length && rest.is_empty()
                })
            };
            let rest = &lines[row + 1..];
            let end = rest.iter().position(is_end);
            blocks.push(Block::Fence);
            let code = Block::Code(language.to_lowercase());
            blocks.resize(row + 1 + end.unwrap_or(rest.len()), code);
            if end.is_some() {
                blocks.push(Block::Fence);
            }
        } else if is_table_start(lines, row) {
            let rest = lines[row..].iter();
            let end = row + rest.take_while(|line| line.contains('|')).count();
            blocks.resize(end, Block::Table(row..end));
        } else if let Some(level) = heading(line) {
            blocks.push(Block::Heading(level));
        } else if let Some(level) = underline(line)
            && blocks.last() == Some(&Block::Text)
            && is_paragraph(&lines[row - 1])
        {
            blocks[row - 1] = Block::Heading(level);
            blocks.push(Block::Rule);
        } else if is_rule(line) {
            blocks.push(Block::Rule);
        } else {
            blocks.push(Block::Text);
        }
    }
    blocks
}

/// The character, length and language of the line around a block of code.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let line = line.trim();
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = line.trim_start_matches(mark);
    let length = line.len() - rest.len();
    (length >= 3 && !rest.contains('`')).then_some((mark, length, rest.trim()))
}

fn heading(line: &str) -> Option<usize> {
    let rest = line.trim_start_matches('#');
    let level = line.len() - rest.len();
    ((1..=6).contains(&level) && rest.starts_with(' ')).then_some(level)
}

/// The level of the heading above a line of `=` or `-`.
fn underline(line: &str) -> Option<usize> {
    let line = line.trim_end();
    match line.chars().next()? {
        '=' if line.chars().all(|c| c == '=') => Some(1),
        '-' if line.chars().all(|c| c == '-') => Some(2),
        _ => None,
    }
}

fn is_paragraph(line: &str) -> bool {
    !line.trim().is_empty() && marker(line).trim().is_empty()
}

fn is_rule(line: &str) -> bool {
    let line = line.trim();
    let mark = line.chars().next();
    let count = line.chars().filter(|&c| Some(c) == mark).count();
    mark.is_some_and(|c| "-*_".contains(c))
        && count >= 3
        && line.chars().all(|c| Some(c) == mark || c == ' ')
}

fn is_table_start(lines: &[String], row: usize) -> bool {
    // The head may have more cells while a new column is being typed.
    lines[row].contains('|') && lines.get(row + 1).is_some_and(|next| is_delimiter(next))
}

/// Whether this is the line of dashes below the head of a table.
pub fn is_delimiter(line: &str) -> bool {
    let cells = cells(line);
    line.contains('|')
        && !cells.is_empty()
        && cells.into_iter().all(|cell| {
            let dashes = &line[cell];
            let dashes = dashes.strip_prefix(':').unwrap_or(dashes);
            let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
            !dashes.is_empty() && dashes.chars().all(|c| c == '-')
        })
}

/// Where the text of each cell in a line of a table is, without the spaces
/// around it.
pub fn cells(line: &str) -> Vec<Range<usize>> {
    let start = line.len() - line.trim_start().len();
    let end = line.trim_end().len();
    let start = start + usize::from(line[start..].starts_with('|'));
    let mut cells = Vec::new();
    let mut from = start;
    let mut escaped = false;
    for (index, character) in line.char_indices().take_while(|&(index, _)| index < end) {
        if index < start {
            continue;
        }
        if character == '|' && !escaped {
            cells.push(from..index);
            from = index + 1;
        }
        escaped = character == '\\' && !escaped;
    }
    if from < end {
        cells.push(from..end);
    }
    let trim = |cell: Range<usize>| {
        let text = &line[cell.clone()];
        let trimmed = text.trim_start();
        // An empty cell is after its first space, where typing would go.
        if trimmed.is_empty() {
            let at = cell.start + text.chars().next().map_or(0, char::len_utf8);
            return at..at;
        }
        let start = cell.end - trimmed.len();
        start..start + trimmed.trim_end().len()
    };
    cells.into_iter().map(trim).collect()
}

/// The indent and marks before the text of a quote or a list item.
pub fn marker(line: &str) -> &str {
    let mut length = line.len() - line.trim_start().len();
    while let Some(rest) = line[length..].strip_prefix('>') {
        length = line.len() - rest.trim_start().len();
    }
    let rest = &line[length..];
    let bullet = if ["- ", "* ", "+ "].iter().any(|mark| rest.starts_with(mark)) {
        2
    } else {
        number(rest).map_or(0, |(digits, _)| digits + 2)
    };
    let text = &rest[bullet..];
    let is_box = bullet > 0
        && ["[ ] ", "[x] ", "[X] "]
            .iter()
            .any(|mark| text.starts_with(mark) || text == mark.trim_end());
    let checkbox = if is_box { text.len().min(4) } else { 0 };
    &line[..length + bullet + checkbox]
}

/// The digits and the value at the start of `12. text` or `12) text`.
pub fn number(text: &str) -> Option<(usize, u64)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &text[digits..];
    let is_number = (1..=9).contains(&digits) && (rest.starts_with(". ") || rest.starts_with(") "));
    is_number
        .then(|| text[..digits].parse().ok())
        .flatten()
        .map(|value| (digits, value))
}

/// The tags in some lines, in order, leaving out code.
pub fn tags(lines: &[String]) -> Vec<&str> {
    let mut found = Vec::new();
    for (line, block) in lines.iter().zip(blocks(lines)) {
        if matches!(block, Block::Code(_) | Block::Fence | Block::Properties) {
            continue;
        }
        for part in parts(line, &block) {
            let text = &line[part.range];
            if part.look.code {
                continue;
            }
            let words = text.split_whitespace();
            // A tag is a part of its own in the text, but a heading can hold one.
            found.extend(words.filter(|word| word.starts_with('#')).filter_map(tag));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(String::from).collect()
    }

    /// The line as the formatted view shows it.
    fn shown(line: &str) -> String {
        let block = &blocks(&[line.to_string()])[0];
        let parts = parts(line, block);
        let mut end = 0;
        for part in &parts {
            assert_eq!(part.range.start, end, "{line}: {parts:?}");
            end = part.range.end;
        }
        assert_eq!(end, line.len(), "{line}");
        let shown = parts.iter().map(|part| match part.show {
            Show::Text => &line[part.range.clone()],
            Show::Mark => "",
            Show::Instead(text) => text,
        });
        shown.collect()
    }

    fn look(line: &str, text: &str) -> Look {
        let parts = parts(line, &blocks(&[line.to_string()])[0]);
        let part = parts.iter().find(|part| &line[part.range.clone()] == text);
        part.unwrap_or_else(|| panic!("{text} in {parts:?}")).look
    }

    #[test]
    fn marks_are_left_out() {
        for (line, expected) in [
            ("# 題 one", "題 one"),
            ("#tag", "#tag"),
            ("a **b** *c* _d_ ~~e~~ ==f==", "a b c d e f"),
            ("***both***", "both"),
            ("**運動**する", "運動する"),
            ("*a **b** c*", "a b c"),
            ("*a **b***", "a b"),
            ("**a *b* c**", "a b c"),
            ("snake_case_name 2 * 3 * 4", "snake_case_name 2 * 3 * 4"),
            ("** a** **b", "** a** **b"),
            ("`**a**` ``b`c``", "**a** b`c"),
            ("**a `**` b**", "a ** b"),
            ("[[note]] [[note|text]] [[a#b]]", "note text a#b"),
            ("[[]] [x] [[a", "[[]] [x] [[a"),
            ("[text](https://a.b/c_(d)) x", "text x"),
            ("![[a.png]] ![a](b)", "![[a.png]] ![a](b)"),
            (r"\*a\* \\ \n", r"*a* \ \n"),
            ("- a", "• a"),
            ("  * [ ] a", "  □ a"),
            ("- [x] a", "■ a"),
            ("- [y] a", "• [y] a"),
            ("12. a", "12. a"),
            ("> > a", "▎ ▎ a"),
            ("> - a", "▎ • a"),
            ("-a", "-a"),
            ("", ""),
        ] {
            assert_eq!(shown(line), expected, "{line}");
        }
    }

    #[test]
    fn parts_have_their_look() {
        assert!(look("a **b**", "b").bold);
        assert!(look("***b***", "b").italic && look("***b***", "b").bold);
        assert!(look("**[a](b)**", "a").bold && look("**[a](b)**", "a").underline);
        assert_eq!(look("[[a|b]]", "b").tone, Tone::Accent);
        assert_eq!(look("a #tag/one b", "#tag/one").tone, Tone::Muted);
        assert_eq!(look("- [x] a", "a").tone, Tone::Muted);
        assert_eq!(look("see https://a.b.", "https://a.b").tone, Tone::Accent);
        assert!(look("`a`", "a").code);
    }

    #[test]
    fn code_has_a_little_color() {
        let line = r#"let a = "b // c"; // d"#;
        let parts = parts(line, &Block::Code("rust".to_string()));
        let find = |text: &str| {
            let part = parts.iter().find(|part| &line[part.range.clone()] == text);
            part.unwrap_or_else(|| panic!("{text} in {parts:?}")).look
        };
        assert!(find("let").bold);
        assert_eq!(find(r#""b // c""#).tone, Tone::Accent);
        assert_eq!(find("// d").tone, Tone::Muted);
    }

    #[test]
    fn lines_know_their_block() {
        let text = "---\na: b\n---\nTitle\n---\n\n---\n```rust\n# a\n~~~\n```\n\
            | a | b |\n|---|:-:|\n| 1 | 2 |\n\n- a\n---\n~~~\n```";
        let code = |language: &str| Block::Code(language.to_string());
        let mut expected = vec![Block::Properties; 3];
        expected.extend([Block::Heading(2), Block::Rule, Block::Text, Block::Rule]);
        expected.extend([Block::Fence, code("rust"), code("rust"), Block::Fence]);
        expected.extend(vec![Block::Table(11..14); 3]);
        expected.extend([
            Block::Text,
            Block::Text,
            Block::Rule,
            Block::Fence,
            code(""),
        ]);
        assert_eq!(blocks(&lines(text)), expected);
        // Dashes alone are not a table, and an open list of settings is not one.
        assert_eq!(blocks(&lines("---\na")), [Block::Rule, Block::Text]);
        assert_eq!(
            blocks(&lines("a | b\n---")),
            [Block::Heading(2), Block::Rule]
        );
    }

    #[test]
    fn cells_are_found_between_bars() {
        let texts = |line: &'static str| -> Vec<&str> {
            cells(line).into_iter().map(|cell| &line[cell]).collect()
        };
        assert_eq!(texts("| a | 日本 |"), ["a", "日本"]);
        assert_eq!(texts("a|b"), ["a", "b"]);
        assert_eq!(texts(r"| [[a\|b]] |  | c"), [r"[[a\|b]]", "", "c"]);
        assert_eq!(cells("|  |  |"), [2..2, 5..5]);
        assert_eq!(cells("||")[0], 1..1);
    }

    #[test]
    fn markers_are_the_start_of_an_item() {
        for (line, expected) in [
            ("- a", "- "),
            ("  1) a", "  1) "),
            ("- [ ] a", "- [ ] "),
            ("- [ ]", "- [ ]"),
            ("> - [x] a", "> - [x] "),
            ("  a", "  "),
            ("1.a", ""),
        ] {
            assert_eq!(marker(line), expected, "{line}");
        }
    }

    #[test]
    fn tags_are_found_outside_code() {
        let text = "# Title #work\n#a-b text#no `#no` #2026 #日本\n```\n#no\n```";
        assert_eq!(tags(&lines(text)), ["work", "a-b", "日本"]);
    }
}
