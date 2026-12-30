//! The settings screen: what is in the two files with settings, ready to change.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::Block;

use super::widgets::{ClickList, clear, end_of, panel};
use crate::app::App;
use crate::app::mouse::Click;
use crate::app::settings::palettes::Picker;
use crate::app::settings::{Setting, short_path};

const TITLES: [(&str, &str); 4] = [
    ("習慣", "HABITS"),
    ("外観", "APPEARANCE"),
    ("家計", "MONEY"),
    ("ファイル", "FILES"),
];

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    // As tall as the colors or habits, but never pushing the rest away.
    let rows = app.config.habits.len().max(7) as u16;
    let height = (rows + 2).min(area.height.saturating_sub(7));
    let [top, bottom, path, _] = Layout::vertical([
        Constraint::Length(height),
        Constraint::Length(6),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    let halves = Layout::horizontal([Constraint::Fill(1); 2]).spacing(1);
    let [top_left, top_right] = halves.areas(top);
    let [bottom_left, bottom_right] = halves.areas(bottom);
    for (index, area) in [top_left, top_right, bottom_left, bottom_right]
        .into_iter()
        .enumerate()
    {
        draw_panel(frame, app, index, area);
    }
    let theme = &app.config.theme;
    let (file, is_shared) = app.selected_file();
    let about = if is_shared {
        "syncs with your data"
    } else {
        "only for this computer"
    };
    let text = format!(" {} · {about}", short_path(&file));
    frame.render_widget(Line::from(text).fg(theme.muted), path);
    if let Some(picker) = &app.picker {
        draw_picker(frame, app, picker, area);
    }
}

fn draw_picker(frame: &mut Frame, app: &App, picker: &Picker, area: Rect) {
    let palettes = &app.config.palettes;
    let height = Constraint::Max(palettes.len() as u16 + 2);
    let popup = area.centered(Constraint::Max(34), height);
    clear(frame, app, popup);
    let inner = panel(frame, app, Some(("配色", "PALETTE")), true, popup);
    let rows = palettes
        .iter()
        .map(|palette| Line::from(palette.name.as_str()));
    let list = ClickList {
        name: "palettes",
        rows: rows.collect(),
        selected: Some(picker.row),
        focused: true,
        click: Click::Palette,
    };
    list.draw(frame, app, inner);
    // Over the list, since its highlight would hide the colors.
    let shown = palettes.iter().skip(app.offset("palettes"));
    for (y, palette) in (inner.top()..inner.bottom()).zip(shown) {
        for (index, color) in (0..).zip(palette.colors) {
            let x = inner.right().saturating_sub(12) + 2 * index;
            let sample = Rect::new(x, y, 2, 1).intersection(inner);
            frame.render_widget(Block::new().bg(color), sample);
        }
    }
}

fn draw_panel(frame: &mut Frame, app: &App, index: usize, area: Rect) {
    let theme = &app.config.theme;
    let focused = app.settings.panel == index;
    let inner = panel(frame, app, Some(TITLES[index]), focused, area);
    let settings = app.settings_in(index);
    if settings.is_empty() {
        let hint = Line::from("no habits yet · a add habit").fg(theme.muted);
        return frame.render_widget(hint, inner);
    }
    let width = usize::from(inner.width);
    let rows = settings.iter().enumerate().map(|(row, &setting)| {
        let name = match setting {
            Setting::Habit(index) => app.config.habits[index].ja.as_str(),
            setting => setting.key(),
        };
        // The highlight sets its own text color.
        let is_selected = focused && row == app.settings.rows[index];
        let name = if is_selected {
            Span::from(name)
        } else {
            Span::from(name).fg(theme.muted)
        };
        let is_color = matches!(setting, Setting::Color(_));
        let room = width.saturating_sub(name.width() + 2 + if is_color { 3 } else { 0 });
        let mut text = app.setting_text(setting);
        if let Setting::Habit(index) = setting
            && let Some(goal) = app.config.habits[index].goal
        {
            text += &format!(" {goal}/week");
        }
        let value = Span::from(end_of(&text, room));
        let gap = room.saturating_sub(value.width()) + 2;
        Line::from(vec![name, " ".repeat(gap).into(), value])
    });
    let name = ["habits list", "colors", "money settings", "files"][index];
    let list = ClickList {
        name,
        rows: rows.collect(),
        selected: focused.then_some(app.settings.rows[index]),
        focused,
        click: |row| Click::Setting(index, row),
    };
    list.draw(frame, app, inner);

    // Over the list, since its highlight would hide the color.
    let shown = settings.iter().skip(app.offset(name));
    for (y, setting) in (inner.top()..inner.bottom()).zip(shown) {
        if let Setting::Color(name) = setting {
            let sample = Rect::new(inner.right().saturating_sub(2), y, 2, 1);
            let sample = sample.intersection(inner);
            frame.render_widget(Block::new().bg(theme.color(name)), sample);
        }
    }
}
