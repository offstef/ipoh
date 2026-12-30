//! The sync screen: the state of the data repository, and what changed.

use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{List, Paragraph, Wrap};

use super::widgets::{ClickList, panel};
use crate::app::App;
use crate::app::mouse::Click;
use crate::sync::{Status, without_password};

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let Some(status) = &app.sync.status else {
        return draw_setup(frame, app, area);
    };
    let halves = Layout::horizontal([Constraint::Fill(1); 2]).spacing(1);
    let [left, right] = halves.areas(area);
    let [state, log] = Layout::vertical([Constraint::Max(12), Constraint::Fill(1)]).areas(left);
    let count = status.changes.len() as u16 + 2;
    let height = count.clamp(3, (area.height / 2).max(3));
    let [changes, diff] =
        Layout::vertical([Constraint::Length(height), Constraint::Fill(1)]).areas(right);
    draw_status(frame, app, status, state);
    draw_changes(frame, app, status, changes);

    let theme = &app.config.theme;
    let inner = panel(frame, app, Some(("履歴", "LOG")), false, log);
    let lines = status.log.iter().map(|line| Line::from(line.as_str()));
    frame.render_widget(List::new(lines).fg(theme.muted), inner);

    let inner = panel(frame, app, Some(("差分", "DIFF")), false, diff);
    let lines = app.sync.diff.iter().take(inner.height.into()).map(|line| {
        let color = match line.chars().next() {
            Some('+') => theme.accent,
            Some('-') => theme.muted,
            _ => theme.border,
        };
        Line::from(line.replace('\t', "    ")).fg(color)
    });
    frame.render_widget(Text::from_iter(lines), inner);
}

/// How the running or last sync goes.
fn result_text<'a>(app: &App) -> Text<'a> {
    let theme = &app.config.theme;
    match &app.sync.result {
        _ if app.sync.is_running() => Text::from("同期中 syncing…").fg(theme.accent),
        Some(Ok(report)) => Text::from(report.text()).fg(theme.accent),
        Some(Err(error)) => Text::from(error.clone()).fg(theme.text),
        None => Text::from("s sync now").fg(theme.muted),
    }
}

fn draw_setup(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let inner = panel(frame, app, Some(("準備", "SET UP")), true, area);
    let folder = app.config.data_dir.display();
    let mut text = Text::from(vec![
        Line::from(format!("{folder} is not a git repository yet.")),
        Line::default(),
        Line::from("1. Create an empty private repository on your git host."),
        Line::from("2. Press e and enter its address, such as git@host:you/data."),
        Line::from("3. Press s to sync."),
        Line::default(),
        Line::from("Do the same on your other computers. Keep it private: it holds")
            .fg(theme.muted),
        Line::from("your notes and money.").fg(theme.muted),
        Line::default(),
    ]);
    if app.sync.result.is_some() || app.sync.is_running() {
        text.extend(result_text(app));
    }
    frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
}

fn draw_status(frame: &mut Frame, app: &App, status: &Status, area: Rect) {
    let theme = &app.config.theme;
    let inner = panel(frame, app, Some(("状態", "STATUS")), true, area);
    let remote = status.remote.as_deref().map(without_password);
    let last_sync = status.last_sync.map(|time| {
        let time = time.to_zoned_datetime(TimeZone::system());
        time.strftime("%Y-%m-%d %H:%M").to_string()
    });
    let auto = if app.config.auto_sync { "on" } else { "off" };
    let rows = [
        ("remote", remote.unwrap_or("none, press e".to_string())),
        ("branch", status.branch.clone()),
        ("last sync", last_sync.unwrap_or("never".to_string())),
        ("to push", format!("{} commits", status.ahead)),
        ("auto_sync", auto.to_string()),
    ];
    let mut text = Text::from_iter(rows.into_iter().map(|(name, value)| {
        Line::from(vec![
            Span::from(format!("{name:<11}")).fg(theme.muted),
            value.into(),
        ])
    }));
    text.push_line(Line::default());
    text.extend(result_text(app));
    frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
}

fn draw_changes(frame: &mut Frame, app: &App, status: &Status, area: Rect) {
    let theme = &app.config.theme;
    let title = format!("CHANGES · {}", status.changes.len());
    let inner = panel(frame, app, Some(("変更", &title)), false, area);
    if status.changes.is_empty() {
        let none = Line::from("なし none since the last sync").fg(theme.muted);
        return frame.render_widget(none, inner);
    }
    let lines = status.changes.iter().map(|change| {
        Line::from(vec![
            format!("{} ", change.kind).fg(theme.accent),
            change.path.as_str().into(),
        ])
    });
    let list = ClickList {
        name: "changes",
        rows: lines.collect(),
        selected: Some(app.sync.row),
        focused: false,
        click: Click::Change,
    };
    list.draw(frame, app, inner);
}
