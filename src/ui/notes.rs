//! The notes screen: folders, the editor and backlinks.

use jiff::civil::Date;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::List;

use super::widgets::{ClickList, amount_color, clear, panel, start_of};
use crate::app::App;
use crate::app::day::DayRow;
use crate::app::mouse::Click;
use crate::app::notes::Pane;
use crate::app::review::{WeekLine, WeekRow};
use crate::editor::layout::Row;
use crate::editor::{Editor, Mode};
use crate::markdown::{Look, Tone};
use crate::money::{display_amount, signed_amount};
use crate::notes::file_name;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let day = app.journal_day();
    let week = app.review_week();
    let week_lines = week.map(|(start, end)| app.week_lines(start, end));
    let day_height = match (day, &week_lines) {
        (Some(day), _) => app.day_rows(day).len() as u16 + 2,
        (_, Some(lines)) => lines.len() as u16 + 2,
        _ => 0,
    };
    let split = |area: Rect, height: u16| -> [Rect; 2] {
        Layout::vertical([Constraint::Fill(1), Constraint::Length(height)]).areas(area)
    };
    let (tree, text, backlinks, day_area) = if area.width >= 98 {
        let [tree, text, backlinks] = Layout::horizontal([
            Constraint::Length(28),
            Constraint::Fill(1),
            // The lines of a week are longer.
            Constraint::Length(if week.is_some() { 38 } else { 26 }),
        ])
        .spacing(1)
        .areas(area);
        let height = day_height.min(backlinks.height.saturating_sub(5));
        let [backlinks, day] = split(backlinks, if height >= 3 { height } else { 0 });
        (tree, text, backlinks, day)
    } else {
        let side = (area.width / 3).min(26);
        let [left, text] = Layout::horizontal([Constraint::Length(side), Constraint::Fill(1)])
            .spacing(1)
            .areas(area);
        // With little room, the tree matters more.
        let height = if left.height >= 12 { 5 } else { 0 };
        let [tree, backlinks] = split(left, height);
        let height = if text.height >= 14 {
            day_height.min(text.height / 2)
        } else {
            0
        };
        let [text, day] = split(text, height);
        (tree, text, backlinks, day)
    };
    for (area, pane) in [
        (tree, Pane::Tree),
        (text, Pane::Text),
        (backlinks, Pane::Backlinks),
        (day_area, Pane::Day),
    ] {
        app.on_click(area, Click::Pane(pane));
    }
    draw_tree(frame, app, tree);
    draw_text(frame, app, text);
    draw_backlinks(frame, app, backlinks);
    if let Some(day) = day.filter(|_| !day_area.is_empty()) {
        draw_day(frame, app, day, day_area);
    }
    if let Some(lines) = week_lines.filter(|_| !day_area.is_empty()) {
        draw_week(frame, app, &lines, day_area);
    }
}

/// A name on the left, and an amount in its color on the right.
fn two_parts(name: &str, amount: String, color: Color, width: usize) -> Line<'static> {
    let room = width.saturating_sub(Span::from(&amount).width());
    let name = start_of(name, room.saturating_sub(1));
    let gap = room.saturating_sub(Span::from(&name).width());
    Line::from(vec![name.into(), " ".repeat(gap).into(), amount.fg(color)])
}

/// What was done, spent and written in the week that the note is about.
fn draw_week(frame: &mut Frame, app: &App, lines: &[WeekLine], area: Rect) {
    let theme = &app.config.theme;
    let focused = app.notes.pane == Pane::Day;
    let inner = panel(frame, app, Some(("この週", "THIS WEEK")), focused, area);
    let width = usize::from(inner.width);
    let rows = lines.iter().enumerate().map(|(index, line)| {
        // The highlight sets its own text color.
        let is_selected = focused && index == app.notes.day_row;
        let color = match line.row {
            _ if is_selected => theme.background,
            WeekRow::Spent | WeekRow::Notes => theme.text,
            _ => theme.accent,
        };
        let shown = two_parts(&line.name, line.value.clone(), color, width);
        match line.row {
            WeekRow::Spent | WeekRow::Notes => shown.bold(),
            _ => shown,
        }
    });
    let list = ClickList {
        name: "day",
        rows: rows.collect(),
        selected: focused.then_some(app.notes.day_row),
        focused,
        click: Click::DayRow,
    };
    list.draw(frame, app, inner);
}

/// The habits and the money of the day that the note is about.
fn draw_day(frame: &mut Frame, app: &App, day: Date, area: Rect) {
    let theme = &app.config.theme;
    let focused = app.notes.pane == Pane::Day;
    let inner = panel(frame, app, Some(("この日", "THIS DAY")), focused, area);
    let month = app.ledger.month(day);
    let width = usize::from(inner.width);
    let with_amount = |name: String, amount: String, color| two_parts(&name, amount, color, width);
    let lines = app.day_rows(day).into_iter().map(|row| match row {
        DayRow::Habit(index) => {
            let habit = &app.config.habits[index];
            let done = app.habit_log.is_done(&habit.name, day);
            let (mark, color) = if done {
                ("■", theme.accent)
            } else {
                ("□", theme.muted)
            };
            Line::from(format!("{mark} {}", habit.label()).fg(color))
        }
        DayRow::Spent => {
            let entries = month.iter().filter(|entry| entry.date == day);
            let spent: i64 = entries.map(|entry| -entry.cents.min(0)).sum();
            let amount = format!("{}{}", app.config.currency, display_amount(spent));
            with_amount("支出 spent".to_string(), amount, theme.text).bold()
        }
        DayRow::Entry(row) => {
            let entry = month[row];
            let name = if entry.note.is_empty() {
                &entry.category
            } else {
                &entry.note
            };
            let color = amount_color(theme, entry.cents);
            with_amount(name.clone(), signed_amount(entry.cents), color)
        }
    });
    let list = ClickList {
        name: "day",
        rows: lines.collect(),
        selected: focused.then_some(app.notes.day_row),
        focused,
        click: Click::DayRow,
    };
    list.draw(frame, app, inner);
}

fn draw_tree(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let focused = app.notes.pane == Pane::Tree;
    let inner = panel(frame, app, Some(("フォルダ", "FOLDERS")), focused, area);
    let rows = app.vault.tree(&app.notes.closed);
    if rows.is_empty() {
        let hint = [
            Line::from("記録なし no notes yet"),
            Line::from("a new note"),
            Line::from("t today's note"),
        ];
        frame.render_widget(List::new(hint).fg(theme.muted), inner);
        return;
    }
    let lines = rows.iter().map(|row| {
        let marker = match row.open {
            Some(true) => "▾ ",
            Some(false) => "▸ ",
            None => "",
        };
        let indent = "  ".repeat(row.depth);
        Line::from(format!("{indent}{marker}{}", file_name(&row.id)))
    });
    let list = ClickList {
        name: "tree",
        rows: lines.collect(),
        selected: Some(app.notes.row),
        focused,
        click: Click::Tree,
    };
    list.draw(frame, app, inner);
}

fn draw_backlinks(frame: &mut Frame, app: &App, area: Rect) {
    let focused = app.notes.pane == Pane::Backlinks;
    let inner = panel(frame, app, Some(("リンク", "BACKLINKS")), focused, area);
    if let Some(open) = &app.notes.open {
        let backlinks = app.vault.backlinks(&open.id);
        let lines = backlinks.iter().map(|id| Line::from(file_name(id)));
        let list = ClickList {
            name: "backlinks",
            rows: lines.collect(),
            selected: focused.then_some(app.notes.link),
            focused,
            click: Click::Backlink,
        };
        list.draw(frame, app, inner);
    }
}

fn draw_text(frame: &mut Frame, app: &App, area: Rect) {
    let focused = app.notes.pane == Pane::Text;
    let Some(open) = &app.notes.open else {
        panel(frame, app, None, focused, area);
        return;
    };
    let title = format!("{}.md", open.id.replace('/', " / "));
    let inner = panel(frame, app, Some(("", &title)), focused, area);
    if inner.is_empty() {
        return;
    }
    app.on_click(inner, Click::Text(inner));
    let cursor = draw_editor(frame, app, &open.editor, focused, inner);
    if focused && open.editor.mode == Mode::Insert {
        draw_suggestions(frame, app, inner, cursor);
    }
}

/// Draws the text, and returns where the cursor is.
pub fn draw_editor(
    frame: &mut Frame,
    app: &App,
    editor: &Editor,
    focused: bool,
    inner: Rect,
) -> Position {
    let (width, height) = (usize::from(inner.width), usize::from(inner.height));
    let (rows, (y, x)) = editor.draw(width, height, focused);
    let selection = editor.selection();
    for (y, row) in (inner.y..).zip(&rows) {
        draw_row(
            frame,
            app,
            row,
            selection,
            Rect {
                y,
                height: 1,
                ..inner
            },
        );
    }
    let position = Position::new(inner.x + x as u16, inner.y + y as u16);
    if focused {
        if editor.mode == Mode::Insert {
            // The real cursor, so that Japanese input methods open next to it.
            frame.set_cursor_position(position);
        } else {
            let theme = &app.config.theme;
            let style = Style::new().fg(theme.background).bg(theme.text);
            frame.buffer_mut()[position].set_style(style);
        }
    }
    position
}

type Selection = Option<((usize, usize), (usize, usize))>;

fn draw_row(frame: &mut Frame, app: &App, row: &Row, selection: Selection, area: Rect) {
    let theme = &app.config.theme;
    let buffer = frame.buffer_mut();
    if row.is_code {
        buffer.set_style(area, Style::new().bg(theme.empty));
    }
    let mut x = area.x;
    for (index, shown) in row.lead.iter().chain(&row.cells).enumerate() {
        let end = x.saturating_add(shown.width as u16);
        if end > area.right() {
            break;
        }
        if shown.width == 0 {
            continue;
        }
        let place = (row.line, shown.column);
        let is_selected = index >= row.lead.len()
            && selection.is_some_and(|(first, last)| first <= place && place <= last);
        let style = if is_selected {
            Style::new().fg(theme.text).bg(theme.border)
        } else {
            look_style(app, shown.look)
        };
        buffer[(x, area.y)].set_symbol(shown.text);
        // Spaces for a tab take one cell each.
        if shown.text.starts_with(' ') {
            buffer[(x, area.y)].set_symbol(" ");
        }
        for x in x..end {
            buffer[(x, area.y)].set_style(style);
        }
        x = end;
    }
}

/// The colors all come from the palette.
fn look_style(app: &App, look: Look) -> Style {
    let theme = &app.config.theme;
    let mut style = Style::new().fg(match look.tone {
        Tone::Text => theme.text,
        Tone::Accent => theme.accent,
        Tone::Muted => theme.muted,
        Tone::Border => theme.border,
    });
    if look.code {
        style = style.bg(theme.empty);
    }
    if look.marked {
        style = style.fg(theme.background).bg(theme.accent);
    }
    for (is_on, modifier) in [
        (look.bold, Modifier::BOLD),
        (look.italic, Modifier::ITALIC),
        (look.underline, Modifier::UNDERLINED),
        (look.strike, Modifier::CROSSED_OUT),
    ] {
        if is_on {
            style = style.add_modifier(modifier);
        }
    }
    style
}

/// The list of suggestions, below the cursor or above it.
fn draw_suggestions(frame: &mut Frame, app: &App, area: Rect, cursor: Position) {
    const MOST_ROWS: u16 = 8;
    let Some(suggestions) = &app.notes.suggestions else {
        return;
    };
    let theme = &app.config.theme;
    let widths = suggestions.items.iter().map(|item| {
        let detail = Span::from(&item.detail).width();
        Span::from(&item.label).width() + detail + if detail > 0 { 4 } else { 2 }
    });
    let width = (widths.max().unwrap_or(0) as u16)
        .clamp(24, 48)
        .min(area.width);
    let below = area.bottom() - cursor.y - 1;
    let above = cursor.y - area.y;
    let height = (suggestions.items.len() as u16).min(MOST_ROWS);
    let is_below = below >= height || below >= above;
    let height = height.min(if is_below { below } else { above });
    if height == 0 {
        return;
    }
    let popup = Rect {
        x: cursor.x.min(area.right() - width),
        y: if is_below {
            cursor.y + 1
        } else {
            cursor.y - height
        },
        width,
        height,
    };
    clear(frame, app, popup);
    frame
        .buffer_mut()
        .set_style(popup, Style::new().bg(theme.empty));
    let room = usize::from(width).saturating_sub(2);
    let lines = suggestions.items.iter().map(|item| {
        let detail = start_of(&item.detail, room / 2);
        let taken = Span::from(&detail).width();
        let label = start_of(
            &item.label,
            room.saturating_sub(taken + usize::from(taken > 0)),
        );
        let gap = room.saturating_sub(taken + Span::from(&label).width());
        Line::from(format!(" {label}{}{detail} ", " ".repeat(gap)))
    });
    let list = ClickList {
        name: "suggestions",
        rows: lines.collect(),
        selected: Some(suggestions.row),
        focused: true,
        click: Click::Suggestion,
    };
    list.draw(frame, app, popup);
}
