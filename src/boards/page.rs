//! The text files of the boards: a few `key: value` lines between `---`, a
//! heading and text. Anything else that is in a file stays there.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    /// The lines between the `---`.
    pub lines: Vec<String>,
    pub title: String,
    /// Without empty lines around it.
    pub text: String,
}

impl Page {
    /// Reads a file. This accepts anything, since a sync joins the lines of two
    /// computers, and people write these files too.
    pub fn parse(text: &str) -> Self {
        let mut lines = Vec::new();
        let mut body = text.trim_start_matches('\u{feff}');
        let mut rest = body.split_inclusive('\n');
        if rest.next().is_some_and(|line| line.trim_end() == "---") {
            let mut length = body.find('\n').map_or(body.len(), |end| end + 1);
            for line in rest {
                length += line.len();
                if line.trim_end() == "---" {
                    body = &body[length..];
                    break;
                }
                lines.push(line.trim_end().to_string());
            }
            // Without the second line, it is all text.
            if body.len() == text.trim_start_matches('\u{feff}').len() {
                lines.clear();
            }
        }
        let (title, text) = title_and_text(body);
        Self { lines, title, text }
    }

    /// The last value for a key, which after a sync is that of the computer that
    /// synced last.
    pub fn get(&self, key: &str) -> Option<&str> {
        let values = self.lines.iter().rev().filter_map(|line| value(line, key));
        let value = values.map(|value| value.trim_matches('"')).next()?;
        (!value.is_empty()).then_some(value)
    }

    pub fn order(&self) -> f64 {
        let order = self.get("order").and_then(|order| order.parse().ok());
        order
            .filter(|order: &f64| order.is_finite())
            .unwrap_or(f64::INFINITY)
    }

    pub fn set_order(&mut self, order: f64) {
        if order.is_finite() && order != self.order() {
            self.set("order", &order.to_string());
        }
    }

    pub fn set(&mut self, key: &str, new: &str) {
        if self.get(key) == Some(new) {
            return;
        }
        let is_key = |line: &String| value(line, key).is_some();
        let place = self.lines.iter().position(is_key);
        self.lines.retain(|line| !is_key(line));
        let place = place.unwrap_or(self.lines.len()).min(self.lines.len());
        self.lines.insert(place, format!("{key}: {new}"));
    }

    /// The heading and the text, as they are edited.
    pub fn body(title: &str, text: &str) -> String {
        if text.is_empty() {
            format!("# {title}\n")
        } else {
            format!("# {title}\n\n{text}\n")
        }
    }

    pub fn to_text(&self) -> String {
        let body = Self::body(&self.title, &self.text);
        if self.lines.is_empty() {
            return body;
        }
        format!("---\n{}\n---\n{body}", self.lines.join("\n"))
    }
}

/// The value in a line, if it is for this key.
fn value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let (name, value) = line.split_once(':')?;
    (name.trim() == key).then_some(value.trim())
}

/// The first line that is not empty, with or without the mark of a heading, and
/// the rest.
pub fn title_and_text(body: &str) -> (String, String) {
    let body = body.replace("\r\n", "\n");
    let body = body.trim_start_matches(|character: char| character.is_whitespace());
    let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
    let title = first.strip_prefix("# ").unwrap_or(first).trim();
    let title = if title == "#" { "" } else { title };
    // Spaces at the start of the first line of text can matter.
    let start = rest.len() - rest.trim_start().len();
    let start = rest[..start].rfind('\n').map_or(0, |end| end + 1);
    (title.to_string(), rest[start..].trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_keeps_what_it_does_not_know() {
        let text = "---\ncolumn: doing\ndue: 2027-01-05\norder: 2.5\n---\n# #1 Fix it\n\n  - [ ] a\n\n# b\n";
        let mut page = Page::parse(text);
        assert_eq!((page.title.as_str(), page.order()), ("#1 Fix it", 2.5));
        assert_eq!(page.text, "  - [ ] a\n\n# b");
        assert_eq!(page.to_text(), text);
        page.set("column", "done");
        page.set_order(3.0);
        let changed = text.replace("doing", "done").replace("2.5", "3");
        assert_eq!(page.to_text(), changed);
    }

    #[test]
    fn files_written_by_hand_are_read() {
        let page = Page::parse("just a line\r\nmore\r\n");
        assert_eq!((&*page.title, &*page.text), ("just a line", "more"));
        assert_eq!((page.get("column"), page.order()), (None, f64::INFINITY));
        for text in ["", "---", "---\n", "---\n---", "\n\n", "#", "---\n:\n---\n"] {
            assert_eq!(Page::parse(text).get("column"), None, "{text:?}");
        }
        let page = Page::parse("---\nno end\n# Title\n");
        assert_eq!((&*page.title, &*page.text), ("---", "no end\n# Title"));
        let page = Page::parse("---\norder: many\ncolumn: \"To do\"\n---\nx");
        assert_eq!(page.get("column"), Some("To do"));
        assert_eq!(page.order(), f64::INFINITY);
    }

    #[test]
    fn the_last_of_two_values_counts() {
        let text = "---\ncolumn: a\norder: 1\ncolumn: b\norder: 2\n---\n# x\n";
        let mut page = Page::parse(text);
        assert_eq!((page.get("column"), page.order()), (Some("b"), 2.0));
        page.set("column", "c");
        page.set_order(3.0);
        assert_eq!(page.to_text(), "---\ncolumn: c\norder: 3\n---\n# x\n");
    }
}
