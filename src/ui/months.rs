//! The row of months above the habits and the money.

use jiff::civil::{Date, date};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Span;

use crate::app::App;
use crate::app::mouse::Click;

/// The months of the year, like tabs, between the keys that change them.
pub fn draw(frame: &mut Frame, app: &App, shown: Date, next_key: &'static str, area: Rect) {
    let theme = &app.config.theme;
    let name = |month: i8| {
        let first = date(shown.year(), month, 1);
        first.strftime("%b").to_string().to_uppercase()
    };
    // With English names, then only that of the shown month, then no others.
    let long = |month| format!(" {month}月 {} ", name(month));
    let short = |month| match month == shown.month() {
        true => long(month),
        false => format!("{month}月 "),
    };
    let long: Vec<_> = (1..=12).map(|month| (month, long(month))).collect();
    let short: Vec<_> = (1..=12).map(|month| (month, short(month))).collect();
    let one = vec![short[shown.month() as usize - 1].clone()];

    let year = Span::from(format!("{}年 ", shown.year())).bold();
    let previous = Span::from(" p ◀ ").fg(theme.accent).bold();
    let next = Span::from(format!(" ▶ {next_key} ")).bold();
    let is_last = shown.first_of_month() == app.today.first_of_month();
    let next = next.fg(if is_last { theme.border } else { theme.accent });
    let others = previous.width() + year.width() + next.width();
    let room = usize::from(area.width).saturating_sub(others);
    let width = |months: &[(i8, String)]| -> usize {
        let widths = months.iter().map(|(_, text)| Span::from(text).width());
        widths.sum()
    };
    let months = [long, short].into_iter().find(|it| width(it) <= room);

    app.on_click(area, Click::Months);
    let mut x = area.x;
    let mut put = |span: Span, click: Option<Click>| {
        let cell = Rect {
            x,
            width: span.width() as u16,
            ..area
        };
        x = cell.right();
        let cell = cell.intersection(area);
        frame.render_widget(span, cell);
        if let Some(click) = click {
            app.on_click(cell, click);
        }
    };
    put(previous, Some(Click::Keys("p")));
    put(year, None);
    for (month, text) in months.unwrap_or(one) {
        let is_future = shown.first_of_month().with().month(month).build();
        let is_future = is_future.is_ok_and(|first| first > app.today);
        let span = Span::from(text);
        if month == shown.month() {
            put(span.fg(theme.background).bg(theme.accent).bold(), None);
        } else if is_future {
            put(span.fg(theme.border), None);
        } else {
            put(span.fg(theme.text), Some(Click::Month(month)));
        }
    }
    put(next, Some(Click::Keys(next_key)));
}
