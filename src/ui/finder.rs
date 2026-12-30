//! The finder: what is typed, over what matches it.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::Block;

use super::widgets::{ClickList, clear, draw_input, panel, start_of};
use crate::app::App;
use crate::app::finder::{Finder, Item};
use crate::app::mouse::Click;

pub fn draw(frame: &mut Frame, app: &App, finder: &Finder, area: Rect) {
    let theme = &app.config.theme;
    // As high for few matches as for many, so that it does not jump.
    let popup = area.centered(
        Constraint::Max((area.width * 2 / 3).max(72)),
        Constraint::Max((area.height * 2 / 3).max(16)),
    );
    clear(frame, app, popup);
    let inner = panel(frame, app, Some(("検索", "FIND")), true, popup);
    let [input, _, list] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    frame.render_widget(Block::new().bg(theme.empty), input);
    draw_input(frame, &finder.input, true, input);
    if finder.found().len() == 0 {
        let none = Line::from("なし nothing found").fg(theme.muted);
        return frame.render_widget(none, list);
    }
    let width = usize::from(list.width);
    let rows = finder.found().enumerate().map(|(row, item)| {
        let line = item_line(item, width);
        // The highlight sets its own text color.
        if row == finder.row {
            Line::from(line.concat())
        } else {
            let [kind, label, gap, detail] = line;
            Line::from(vec![
                kind.fg(theme.accent),
                label.into(),
                gap.into(),
                detail.fg(theme.muted),
            ])
        }
    });
    ClickList {
        name: "finder",
        rows: rows.collect(),
        selected: Some(finder.row),
        focused: true,
        click: Click::Found,
    }
    .draw(frame, app, list);
}

/// What it is, its name, a gap, and more about it on the right.
fn item_line(item: &Item, width: usize) -> [String; 4] {
    const KIND_WIDTH: usize = 14;
    let (ja, en) = item.kind;
    let kind = format!("{ja} {en}");
    let kind = if width >= 48 {
        let gap = KIND_WIDTH.saturating_sub(Span::from(&kind).width());
        kind + &" ".repeat(gap)
    } else {
        format!("{ja} ")
    };
    let room = width.saturating_sub(Span::from(&kind).width());
    let label = start_of(&item.label, room);
    let rest = room.saturating_sub(Span::from(&label).width() + 2);
    let detail = if rest >= 6 {
        start_of(&item.detail, rest)
    } else {
        String::new()
    };
    let used = Span::from(&label).width() + Span::from(&detail).width();
    [kind, label, " ".repeat(room.saturating_sub(used)), detail]
}
