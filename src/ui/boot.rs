//! The boot screen, shown for a moment when the app starts.

use ratatui::Frame;
use ratatui::layout::Constraint;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::app::App;

/// イポー in blocks.
pub const LOGO: [&str; 6] = [
    "      ▄█          ██   ▄▀▀▄                ",
    "    ▄██▀     ▄▄▄▄▄██▄▄▄▀▄▄▀                ",
    " ▄███▀       ▀▀▀▀▀██▀▀▀▀     ▄▄▄▄▄▄▄▄▄▄▄▄  ",
    "▀▀ ██          ▄  ██  ▄      ▀▀▀▀▀▀▀▀▀▀▀▀  ",
    "   ██        ▄█▀  ██  ▀█▄                  ",
    "   ██       ▀▀  ▀██▀    ▀▀                 ",
];

pub fn draw(frame: &mut Frame, app: &App) {
    let theme = &app.config.theme;
    let habits = app.config.habits.len();
    let entries = app.ledger.all().len();
    let notes = app.vault.ids().count();
    let ok = |text: String| Line::from(vec!["[ OK ] ".fg(theme.accent), text.into()]);
    let steps = [
        ok("config.toml loaded".to_string()),
        ok(format!("{habits} habits ready")),
        ok(format!("{entries} money entries read")),
        ok(format!("{notes} notes indexed")),
    ];
    let width = steps.iter().map(Line::width).max().unwrap_or(0) as u16;

    let area = frame.area();
    let show_logo = area.height >= 18 && area.width >= 44;
    let mut lines: Vec<Line> = Vec::new();
    if show_logo {
        let logo = LOGO.map(|line| Line::from(line).fg(theme.accent).centered());
        lines.extend(logo);
    } else {
        lines.push(Line::from("イポー").fg(theme.accent).bold().centered());
    }
    lines.push(Line::default());
    lines.push(Line::from("I P O H").bold().centered());
    lines.push(Line::default());
    let height = lines.len() as u16;
    let total = height + steps.len() as u16 + 2;
    let area = area.centered_vertically(Constraint::Max(total));
    frame.render_widget(Paragraph::new(lines), area);

    let mut list = area;
    list.y = (area.y + height).min(area.bottom());
    list.height = area.bottom() - list.y;
    let hint = Line::from("any key to skip").fg(theme.muted).centered();
    let hint_area = ratatui::layout::Rect {
        y: area.bottom().saturating_sub(1),
        height: 1,
        ..area
    };
    frame.render_widget(
        Paragraph::new(steps.to_vec()),
        list.centered_horizontally(Constraint::Max(width)),
    );
    frame.render_widget(hint, hint_area.intersection(area));
}
