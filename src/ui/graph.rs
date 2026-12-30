//! The graph screen: notes as dots, with lines for links.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Line as CanvasLine};

use crate::app::App;
use crate::app::mouse::Click;
use crate::notes::file_name;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let graph = &app.graph.graph;
    let Some(&selected) = graph.points.get(app.graph.selected) else {
        let hint = Line::from(" 記録なし no notes yet: add some on the notes screen");
        frame.render_widget(hint.fg(theme.muted), area);
        return;
    };
    let [top, area] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    frame.render_widget(Line::from(summary(app)).fg(theme.muted), top);
    // Room at the sides for names, and at the bottom for the name of the last row.
    let inner = Rect {
        x: area.x + area.width / 12,
        width: area.width - area.width / 12 * 2,
        height: area.height.saturating_sub(2),
        ..area
    };
    if inner.width < 2 || inner.height < 2 {
        return;
    }

    // Zooming in keeps the selected note in the middle.
    let scale = 1.5_f64.powi(app.graph.zoom);
    let center = if app.graph.zoom == 0 {
        (0.5, 0.5)
    } else {
        selected
    };
    let place = |point: (f64, f64)| {
        (
            (point.0 - center.0) * scale + 0.5,
            (point.1 - center.1) * scale + 0.5,
        )
    };
    let size = (f64::from(inner.width - 1), f64::from(inner.height - 1));
    let left = f64::from(inner.x - area.x);

    // One unit is one cell, so that lines meet the dots.
    let canvas = Canvas::default()
        .marker(Marker::Braille)
        .x_bounds([-0.5, f64::from(area.width) - 0.5])
        .y_bounds([0.5 - f64::from(area.height), 0.5])
        .paint(|context| {
            for with_selected in [false, true] {
                for &(a, b) in &graph.links {
                    if (a == app.graph.selected || b == app.graph.selected) != with_selected {
                        continue;
                    }
                    let (from, to) = (place(graph.points[a]), place(graph.points[b]));
                    context.draw(&CanvasLine {
                        x1: from.0 * size.0 + left,
                        y1: -from.1 * size.1,
                        x2: to.0 * size.0 + left,
                        y2: -to.1 * size.1,
                        color: if with_selected {
                            theme.accent
                        } else {
                            theme.border
                        },
                    });
                }
                context.layer();
            }
        });
    frame.render_widget(canvas, area);

    // The selected note and its links first, so that their names win.
    let neighbors = graph.neighbors(app.graph.selected);
    let mut order: Vec<_> = (0..graph.notes.len()).collect();
    order.sort_by_key(|index| (*index != app.graph.selected, !neighbors.contains(index)));
    let mut taken: Vec<Rect> = Vec::new();
    let mut labels = Vec::new();
    for index in order {
        let (x, y) = place(graph.points[index]);
        let column = (x * size.0 + left).round();
        let row = (y * size.1).round();
        if column < 0.0 || row < 0.0 || column >= area.width.into() || row >= area.height.into() {
            continue;
        }
        let (column, row) = (area.x + column as u16, area.y + row as u16);
        let is_selected = index == app.graph.selected;
        let color = if is_selected {
            theme.accent
        } else {
            theme.muted
        };
        frame.render_widget(Span::from("●").fg(color), Rect::new(column, row, 1, 1));
        taken.push(Rect::new(column, row, 1, 1));
        // A dot is small, so the cells beside it count too.
        let around = Rect::new(column.saturating_sub(1), row, 3, 1);
        app.on_click(around.intersection(area), Click::Node(index));

        let name = Span::from(file_name(&graph.notes[index]));
        let width = (name.width() as u16).min(area.width);
        let label = Rect {
            x: column
                .saturating_sub(width / 2)
                .clamp(area.x, area.right() - width),
            y: row + 1,
            width,
            height: 1,
        };
        labels.push((index, label, name, neighbors.contains(&index)));
    }
    for (index, label, name, is_neighbor) in labels {
        let is_selected = index == app.graph.selected;
        let crowded = taken.iter().any(|other| other.intersects(label));
        if label.y >= area.bottom() || (crowded && !is_selected) {
            continue;
        }
        let style = match (is_selected, is_neighbor) {
            (true, _) => Style::new().fg(theme.background).bg(theme.accent),
            (_, true) => Style::new().fg(theme.text).bg(theme.background),
            _ => Style::new().fg(theme.muted).bg(theme.background),
        };
        frame.render_widget(name.style(style), label);
        taken.push(label);
        app.on_click(label, Click::Node(index));
    }
}

/// What the graph shows.
fn summary(app: &App) -> String {
    let graph = &app.graph.graph;
    let folder = if app.graph.folder.is_empty() {
        "全部 all"
    } else {
        &app.graph.folder
    };
    format!(
        " {folder} · {} notes · {} links ",
        graph.notes.len(),
        graph.links.len()
    )
}
