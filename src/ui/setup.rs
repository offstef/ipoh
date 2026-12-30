//! The welcome: how to start, then the habits, the currency and the palette.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use super::boot::LOGO;
use super::widgets::{ClickList, panel};
use super::{draw_header, hints};
use crate::app::App;
use crate::app::mouse::Click;
use crate::app::setup::{CURRENCY, HABITS, PALETTE, PANELS, Setup, Start};

const TITLES: [(&str, &str); PANELS] = [
    ("習慣", "HABITS"),
    ("通貨", "CURRENCY"),
    ("配色", "PALETTE"),
];

pub fn draw(frame: &mut Frame, app: &App, setup: &Setup) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    draw_header(frame, app, header);
    match setup.panel {
        None => draw_start(frame, app, setup, body),
        Some(focused) => draw_choices(frame, app, setup, focused, body),
    }
    hints::draw(frame, app, footer);
}

fn draw_start(frame: &mut Frame, app: &App, setup: &Setup, area: Rect) {
    let theme = &app.config.theme;
    let inner = panel(frame, app, Some(("ようこそ", "WELCOME")), true, area);
    let logo: &[&str] = if inner.height >= 20 && inner.width >= 44 {
        &LOGO
    } else {
        &[]
    };
    let mut intro: Vec<_> = logo
        .iter()
        .map(|line| Line::from(*line).fg(theme.accent).centered())
        .collect();
    if !logo.is_empty() {
        intro.push(Line::default());
    }
    intro.push(
        Line::from("Habits, money, notes and boards, in text files that are yours.").centered(),
    );
    let folder = crate::app::settings::short_path(&app.config.data_dir);
    intro.push(
        Line::from(format!("They go in {folder}."))
            .fg(theme.muted)
            .centered(),
    );

    let rows = Start::ALL.map(|start| {
        Line::from(match start {
            Start::Choose => "始める  Choose my habits, currency and colors",
            Start::Sync => "同期    Get everything from my other computer",
            Start::Skip => "後で    Skip, and use the defaults",
        })
    });
    let width = rows.iter().map(Line::width).max().unwrap_or(0) as u16;
    let heights = [intro.len() as u16, 1, rows.len() as u16, 1, 4];
    let total = heights.iter().sum();
    let middle = inner.centered_vertically(Constraint::Max(total));
    let [top, _, list, _, below] = Layout::vertical(heights.map(Constraint::Max)).areas(middle);
    frame.render_widget(Paragraph::new(intro), top);
    ClickList {
        name: "setup start",
        rows: rows.to_vec(),
        selected: Some(setup.row),
        focused: true,
        click: |row| Click::Setup(None, row),
    }
    .draw(
        frame,
        app,
        list.centered_horizontally(Constraint::Max(width)),
    );
    let note = if setup.is_syncing {
        "同期中 syncing…"
    } else if let Some(note) = &setup.note {
        note
    } else if Start::ALL[setup.row] == Start::Sync {
        "It asks for the address of the Git repository that your data syncs with."
    } else {
        "You can change all of this later on the settings screen."
    };
    let color = if setup.is_syncing || setup.note.is_some() {
        theme.accent
    } else {
        theme.muted
    };
    let note = Paragraph::new(note).wrap(Wrap { trim: true });
    frame.render_widget(note.centered().fg(color), below);
}

fn draw_choices(frame: &mut Frame, app: &App, setup: &Setup, focused: usize, area: Rect) {
    let theme = &app.config.theme;
    let note = setup.note.as_deref().unwrap_or(match focused {
        HABITS => "Which habits do you want to keep up?",
        CURRENCY => "Which currency is your money in?",
        _ => "Which colors do you like?",
    });
    let longest = setup.habits.len().max(app.config.palettes.len()) as u16;
    let preview = if area.height >= longest + 14 {
        area.height - longest - 4
    } else {
        0
    };
    let [text, boxes, preview] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(preview),
    ])
    .areas(area);
    frame.render_widget(Line::from(format!(" {note}")).fg(theme.muted), text);
    if boxes.width >= 70 {
        let boxes: [Rect; PANELS] = Layout::horizontal([
            Constraint::Fill(3),
            Constraint::Fill(2),
            Constraint::Fill(3),
        ])
        .spacing(1)
        .areas(boxes);
        for (index, area) in boxes.into_iter().enumerate() {
            draw_box(frame, app, setup, index, area);
        }
    } else {
        draw_box(frame, app, setup, focused, boxes);
    }
    if !preview.is_empty() {
        draw_preview(frame, app, setup, preview);
    }
}

fn draw_box(frame: &mut Frame, app: &App, setup: &Setup, index: usize, area: Rect) {
    let theme = &app.config.theme;
    let focused = setup.panel == Some(index);
    let inner = panel(frame, app, Some(TITLES[index]), focused, area);
    let (name, rows): (_, Vec<Line>) = match index {
        HABITS => {
            let rows = setup
                .habits
                .iter()
                .enumerate()
                .map(|(row, (habit, chosen))| {
                    let mark = if *chosen { "■" } else { "□" };
                    let goal = habit
                        .goal
                        .map_or(String::new(), |goal| format!(" {goal}/week"));
                    let text = format!("{mark} {}{goal}", habit.label());
                    let is_selected = focused && row == setup.rows[HABITS];
                    // The highlight sets its own text color.
                    match (is_selected, chosen) {
                        (true, _) => Line::from(text),
                        (_, true) => Line::from(text.fg(theme.accent)),
                        (_, false) => Line::from(text.fg(theme.muted)),
                    }
                });
            ("setup habits", rows.collect())
        }
        CURRENCY => {
            let rows = setup
                .currencies
                .iter()
                .map(|text| Line::from(text.as_str()));
            ("setup currencies", rows.collect())
        }
        _ => {
            let palettes = app.config.palettes.iter();
            let rows = palettes.map(|palette| Line::from(palette.name.as_str()));
            ("setup palettes", rows.collect())
        }
    };
    let selected = (focused || index != HABITS).then_some(setup.rows[index]);
    ClickList {
        name,
        rows,
        selected,
        focused,
        click: |row| Click::Setup(Some(index), row),
    }
    .draw(frame, app, inner);
    if index == PALETTE {
        // Over the list, since its highlight would hide the colors.
        let shown = app.config.palettes.iter().skip(app.offset(name));
        for (y, palette) in (inner.top()..inner.bottom()).zip(shown) {
            for (index, color) in (0..).zip(palette.colors) {
                let x = inner.right().saturating_sub(12) + 2 * index;
                let sample = Rect::new(x, y, 2, 1).intersection(inner);
                frame.render_widget(Block::new().bg(color), sample);
            }
        }
    }
}

/// What the choices look like together, with invented days and amounts.
fn draw_preview(frame: &mut Frame, app: &App, setup: &Setup, area: Rect) {
    let theme = &app.config.theme;
    let inner = panel(frame, app, Some(("見本", "PREVIEW")), false, area);
    let halves = Layout::horizontal([Constraint::Fill(1); 2]).spacing(4);
    let [left, right] = halves.areas(inner);
    let habits = setup.chosen_habits();
    let step = if usize::from(left.height) + 1 >= habits.len() * 2 {
        2
    } else {
        1
    };
    let labels = habits.iter().map(|habit| Span::from(habit.label()).width());
    let label_width = (labels.max().unwrap_or(0) as u16 + 2).min(left.width / 2);
    let days = left.width.saturating_sub(label_width) / 3;
    for ((index, habit), y) in (0..)
        .zip(&habits)
        .zip((left.top()..left.bottom()).step_by(step))
    {
        let name = Rect::new(left.x, y, label_width.saturating_sub(1), 1);
        frame.render_widget(Line::from(habit.label()), name);
        for day in 0..days {
            let is_done = (day * 7 + index * 5) % 11 > 3;
            let color = if is_done { theme.accent } else { theme.empty };
            let cell = Rect::new(left.x + label_width + 3 * day, y, 2, 1);
            frame.render_widget(Block::new().bg(color), cell.intersection(left));
        }
    }

    let currency = setup.currency();
    let lines = [
        ("収入 income", "1,600.00", theme.text),
        ("支出 spent", "842.50", theme.accent),
        ("残高 balance", "757.50", theme.text),
    ];
    for ((name, amount, color), y) in lines
        .into_iter()
        .zip((right.top()..right.bottom()).step_by(2))
    {
        let line = Rect::new(right.x, y, right.width, 1);
        frame.render_widget(Line::from(name).fg(theme.muted), line);
        let amount = Line::from(format!("{currency}{amount}")).fg(color).bold();
        frame.render_widget(amount.right_aligned(), line);
    }
}
