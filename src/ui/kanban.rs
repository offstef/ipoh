//! The kanban screen: the columns of a board, and what opens over them.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Block;
use unicode_segmentation::UnicodeSegmentation;

use super::notes::draw_editor;
use super::widgets::{ClickList, clear, panel, row_style, start_of};
use crate::app::App;
use crate::app::kanban::OpenCard;
use crate::app::mouse::Click;
use crate::boards::{Card, Item};

/// The least width of a column, before some are left out.
const COLUMN_WIDTH: u16 = 24;
/// Lines of a title on a card.
const TITLE_LINES: usize = 3;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let line = Constraint::Length(1);
    let [workspaces, boards, columns] =
        Layout::vertical([line, line, Constraint::Fill(1)]).areas(area);
    let (workspace, board) = app.board_index();
    let all = &app.boards.workspaces;
    let names = all.iter().map(|it| it.name.as_str()).collect();
    let switcher = Switcher {
        keys: ("{", "}"),
        names,
        selected: workspace,
        click: Click::Workspace,
    };
    switcher.draw(frame, app, workspaces);
    let names = all[workspace].boards.iter();
    let switcher = Switcher {
        keys: ("p", "n"),
        names: names.map(|it| it.name.as_str()).collect(),
        selected: board,
        click: Click::Board,
    };
    let end = switcher.draw(frame, app, boards);
    let rest = Rect {
        x: end,
        width: boards.right().saturating_sub(end),
        ..boards
    };
    draw_columns(frame, app, rest, columns);
    if let Some(open) = &app.kanban.open {
        draw_card_text(frame, app, open, columns);
    } else if let Some(row) = app.kanban.arrange {
        draw_arrange(frame, app, row, area);
    }
}

/// Names in a row, like tabs, between the keys that change them.
struct Switcher<'a> {
    keys: (&'static str, &'static str),
    names: Vec<&'a str>,
    selected: usize,
    click: fn(usize) -> Click,
}

impl Switcher<'_> {
    /// Returns where it ends.
    fn draw(self, frame: &mut Frame, app: &App, area: Rect) -> u16 {
        let theme = &app.config.theme;
        let (back, on) = self.keys;
        let color = if self.names.len() > 1 {
            theme.accent
        } else {
            theme.border
        };
        let previous = Span::from(format!(" {back} ◀ ")).fg(color).bold();
        let next = Span::from(format!(" ▶ {on} ")).fg(color).bold();
        let room = usize::from(area.width).saturating_sub(previous.width() + next.width());
        let names = self.names.iter();
        let names = names.map(|name| format!(" {} ", start_of(name, room.saturating_sub(2))));
        let names: Vec<_> = names.collect();
        // The selected one has to fit, so the first ones can be left out.
        let width = |names: &[String]| -> usize {
            let widths = names.iter().map(|name| Span::from(name).width());
            widths.sum()
        };
        let first = (0..=self.selected)
            .find(|&first| width(&names[first..=self.selected]) <= room)
            .unwrap_or(self.selected);

        let mut x = area.x;
        let mut put = |span: Span, click: Click| {
            let cell = Rect {
                x,
                width: span.width() as u16,
                ..area
            };
            x = cell.right();
            let cell = cell.intersection(area);
            frame.render_widget(span, cell);
            app.on_click(cell, click);
        };
        put(previous, Click::Keys(back));
        let mut used = 0;
        for (index, name) in names.iter().enumerate().skip(first) {
            used += Span::from(name).width();
            if used > room {
                break;
            }
            let span = Span::from(name.as_str());
            let span = if index == self.selected {
                span.fg(theme.background).bg(theme.accent).bold()
            } else {
                span.fg(theme.text)
            };
            put(span, (self.click)(index));
        }
        put(next, Click::Keys(on));
        x
    }
}

fn draw_columns(frame: &mut Frame, app: &App, note: Rect, area: Rect) {
    let theme = &app.config.theme;
    let board = app.board();
    let count = board.columns.len();
    let shown = app.shown_cards();
    let selected = match app.kanban.carry {
        Some(carry) => carry.to,
        None => (app.kanban.column, app.kanban.row),
    };
    let visible = usize::from(area.width / COLUMN_WIDTH).clamp(1, count);
    let lowest = (selected.0 + 1).saturating_sub(visible);
    let first = app.offset("kanban").min(count - visible);
    let first = first.clamp(lowest, selected.0);
    app.set_offset("kanban", first);
    if visible < count {
        let more = format!("columns {}-{} of {count} ", first + 1, first + visible);
        let more = Line::from(more.fg(theme.muted));
        if more.width() < usize::from(note.width) {
            frame.render_widget(more.right_aligned(), note);
        }
    }
    let cells = Layout::horizontal(vec![Constraint::Fill(1); visible])
        .spacing(1)
        .split(area);
    for (index, &cell) in (first..).zip(cells.iter()) {
        app.on_click(cell, Click::Column(index));
        let cards = &shown[index];
        let number = cards.len().to_string();
        let width = usize::from(cell.width).saturating_sub(5 + number.len());
        let name = start_of(&board.columns[index].name, width);
        let is_selected = index == selected.0;
        let inner = panel(frame, app, Some((&name, &number)), is_selected, cell);
        let row = is_selected.then_some(selected.1);
        let key = format!("{}/{}", board.id, board.columns[index].id);
        draw_cards(frame, app, (index, cards), (row, &key), inner);
    }
}

/// Draws the cards of a column as filled blocks with a gap between them.
fn draw_cards(
    frame: &mut Frame,
    app: &App,
    (column, cards): (usize, &[&Card]),
    (selected, key): (Option<usize>, &str),
    area: Rect,
) {
    let theme = &app.config.theme;
    if area.is_empty() {
        return;
    }
    if cards.is_empty() {
        let hint = match selected {
            Some(_) => "なし no cards · a add",
            None => "なし no cards",
        };
        return frame.render_widget(Line::from(hint).fg(theme.muted), area);
    }
    let width = usize::from(area.width).saturating_sub(2);
    let lines: Vec<_> = cards.iter().map(|card| card_lines(card, width)).collect();
    // Without the gap after the last one.
    let height = |first: usize, last: usize| -> usize {
        let heights = lines[first..=last].iter().map(|lines| lines.len() + 1);
        heights.sum::<usize>() - 1
    };
    let room = usize::from(area.height);
    let last = cards.len() - 1;
    let mut scroll = app.kanban.scroll.borrow_mut();
    let mut first = scroll.get(key).copied().unwrap_or(0).min(last);
    if let Some(selected) = selected.map(|row| row.min(last)) {
        first = first.min(selected);
        while first < selected && height(first, selected) > room {
            first += 1;
        }
    }
    // Nothing stays empty below while there are cards above.
    while first > 0 && height(first - 1, last) <= room {
        first -= 1;
    }
    scroll.insert(key.to_string(), first);

    let mut y = area.y;
    let mut below = 0;
    for (row, lines) in lines.iter().enumerate().skip(first) {
        if y >= area.bottom() {
            below += 1;
            continue;
        }
        let card = Rect {
            y,
            height: lines.len() as u16,
            ..area
        };
        let with_gap = Rect {
            height: card.height + 1,
            ..card
        };
        app.on_click(with_gap.intersection(area), Click::Card(column, row));
        let is_selected = selected == Some(row);
        let style = if is_selected {
            row_style(app, true)
        } else {
            Style::new().fg(theme.text).bg(theme.empty)
        };
        let shown = card.intersection(area);
        frame.render_widget(Block::new().style(style), shown);
        for (index, line) in lines.iter().enumerate() {
            let place = Rect {
                x: card.x + 1,
                y: card.y + index as u16,
                width: width as u16,
                height: 1,
            };
            let mut span = Span::styled(line.text.as_str(), style);
            if line.is_detail && !is_selected {
                span = span.fg(theme.muted);
            }
            if is_selected && app.kanban.is_carrying() {
                span = span.bold().underlined();
            }
            frame.render_widget(span, place.intersection(shown));
        }
        y = card.bottom() + 1;
    }
    // On the borders, where they cover no card.
    for (hidden, mark, y) in [(first, "▴", area.y - 1), (below, "▾", area.bottom())] {
        if hidden > 0 {
            let more = Span::from(format!(" {mark} {hidden} ")).fg(theme.accent);
            let width = more.width() as u16;
            let place = Rect {
                x: area.right().saturating_sub(width),
                y,
                width,
                height: 1,
            };
            if place.x > area.x {
                frame.render_widget(more, place);
            }
        }
    }
}

struct CardLine {
    text: String,
    is_detail: bool,
}

/// The title, and then how many boxes are checked or how the text starts.
fn card_lines(card: &Card, width: usize) -> Vec<CardLine> {
    let title = wrap(&card.title, width, TITLE_LINES).into_iter();
    let mut lines: Vec<_> = title
        .map(|text| CardLine {
            text,
            is_detail: false,
        })
        .collect();
    let (checked, boxes) = card.boxes();
    let detail = if boxes > 0 {
        let mark = if checked == boxes { "■" } else { "□" };
        format!("{mark} {checked}/{boxes}")
    } else {
        let text = card.text.lines().find(|line| !line.trim().is_empty());
        let marks = ['#', '>', '-', '*', ' '];
        text.unwrap_or_default()
            .trim_start_matches(marks)
            .to_string()
    };
    if !detail.is_empty() {
        lines.push(CardLine {
            text: start_of(&detail, width),
            is_detail: true,
        });
    }
    lines
}

/// Breaks a text between words, or in them if they are too long.
fn wrap(text: &str, width: usize, most: usize) -> Vec<String> {
    let width_of = |text: &str| Span::from(text).width();
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_word_bounds() {
        let is_long = width_of(word) > width;
        let parts: Vec<_> = if is_long {
            word.graphemes(true).collect()
        } else {
            vec![word]
        };
        for part in parts {
            if width_of(&line) + width_of(part) <= width {
                line += part;
            } else {
                lines.push(std::mem::take(&mut line));
                // A space between two lines is not needed.
                line += part.trim_start();
            }
        }
    }
    lines.push(line);
    if lines.len() > most {
        lines.truncate(most);
        if let Some(last) = lines.last_mut() {
            while !last.is_empty() && width_of(last) >= width {
                last.pop();
            }
            *last = format!("{}…", last.trim_end());
        }
    }
    lines
}

/// The open card, over its board.
fn draw_card_text(frame: &mut Frame, app: &App, open: &OpenCard, area: Rect) {
    let popup = area.centered(Constraint::Max(84), Constraint::Max(area.height * 4 / 5));
    clear(frame, app, popup);
    let column = app.boards.find(&open.id).map(|((w, b), (c, _))| {
        let item = Item::Column(w, b, c);
        app.boards.name(item)
    });
    let title = Some((column.unwrap_or_default(), ""));
    let inner = panel(frame, app, title, true, popup);
    if inner.is_empty() {
        return;
    }
    app.on_click(popup, Click::CardText(inner));
    draw_editor(frame, app, &open.editor, true, inner);
}

/// The list of workspaces, boards and columns.
fn draw_arrange(frame: &mut Frame, app: &App, row: usize, area: Rect) {
    let theme = &app.config.theme;
    let items = app.arranged();
    let height = items.len() as u16 + 2;
    let popup = area.centered(Constraint::Max(60), Constraint::Max(height));
    clear(frame, app, popup);
    let title = ("整理", "WORKSPACES, BOARDS AND COLUMNS");
    let inner = panel(frame, app, Some(title), true, popup);
    let width = usize::from(inner.width);
    let shown = app.board_index();
    let rows = items.iter().enumerate().map(|(index, &item)| {
        let (indent, mark) = match item {
            Item::Workspace(_) => ("", ""),
            Item::Board(w, b) if (w, b) == shown => ("  ", "▾ "),
            Item::Board(..) => ("  ", "▸ "),
            Item::Column(..) => ("      ", ""),
        };
        let count = app.boards.card_count(item).to_string();
        let room = width.saturating_sub(count.len() + 1);
        let name = format!("{indent}{mark}{}", app.boards.name(item));
        let name = start_of(&name, room);
        let gap = room.saturating_sub(Span::from(&name).width()) + 1;
        let name = Span::from(name);
        // The highlight brings its own color.
        let (name, count) = match item {
            _ if index == row => (name, Span::from(count)),
            Item::Workspace(_) => (name.fg(theme.accent).bold(), count.fg(theme.muted)),
            Item::Board(..) => (name, count.fg(theme.muted)),
            Item::Column(..) => (name.fg(theme.muted), count.fg(theme.muted)),
        };
        Line::from(vec![name, " ".repeat(gap).into(), count])
    });
    let list = ClickList {
        name: "arrange",
        rows: rows.collect(),
        selected: Some(row),
        focused: true,
        click: Click::Arranged,
    };
    list.draw(frame, app, inner);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_wrap_between_words() {
        assert_eq!(wrap("one two three", 8, 3), ["one two ", "three"]);
        assert_eq!(wrap("abcdefgh", 3, 3), ["abc", "def", "gh"]);
        assert_eq!(wrap("長い題", 4, 3), ["長い", "題"]);
        assert_eq!(wrap("a b c d", 1, 3).len(), 3);
        for width in 0..12 {
            for line in wrap("some 日本語 words, andaverylongone, and more", width, 2) {
                assert!(
                    Span::from(&line).width() <= width.max(2),
                    "{width} {line:?}"
                );
            }
        }
    }
}
