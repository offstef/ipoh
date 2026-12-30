//! The chart of the spending in a month.

use std::iter;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{self, Canvas};

use crate::app::App;
use crate::money::short_amount;
use crate::ui::widgets::panel;

/// A line that rises with the spending of the month, day by day.
pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let title = format!("TOTAL SPENT ({})", app.config.currency);
    let inner = panel(frame, app, Some(("累計支出", &title)), false, area);
    let month = app.money.month;
    let days = app.ledger.spent_by_day(month);
    let spent = days.last().copied().unwrap_or(0);
    if spent == 0 {
        let hint = Line::from("記録なし nothing spent this month").fg(theme.muted);
        return frame.render_widget(hint, inner);
    }

    let top = round_up(spent);
    let amounts = [top, top / 2, 0].map(short_amount);
    let width = amounts.iter().map(String::len).max().unwrap_or(0) as u16;
    let [left, plot] =
        Layout::horizontal([Constraint::Length(width + 1), Constraint::Fill(1)]).areas(inner);
    let [plot, bottom] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(plot);
    if plot.width < 2 || plot.height < 3 {
        return;
    }
    // An odd height has a line in the middle for the middle amount.
    let plot = Rect {
        y: plot.y + (plot.height + 1) % 2,
        height: plot.height - (plot.height + 1) % 2,
        ..plot
    };
    for (y, amount) in [0, plot.height / 2, plot.height - 1]
        .into_iter()
        .zip(amounts)
    {
        let cell = Rect::new(left.x, plot.y + y, width, 1).intersection(left);
        let amount = Line::from(amount.fg(theme.muted)).right_aligned();
        frame.render_widget(amount, cell);
        let rule = "┈".repeat(usize::from(plot.width));
        let line = Rect::new(plot.x, plot.y + y, plot.width, 1);
        frame.render_widget(Span::from(rule).fg(theme.border), line);
    }

    // The month starts at zero, just left of its first day.
    let end = month.last_of_month();
    let is_now = month == app.today.first_of_month();
    let last = if is_now { app.today.day() } else { end.day() };
    let shown = days.iter().take(last as usize);
    let points: Vec<_> = iter::once(&0)
        .chain(shown)
        .map(|&cents| cents as f64)
        .collect();
    let dot = top as f64 / f64::from(plot.height * 4 - 1);
    let canvas = Canvas::default()
        .marker(Marker::Braille)
        .x_bounds([0.0, f64::from(end.day())])
        .y_bounds([0.0, top as f64])
        .paint(|context| {
            for (day, pair) in (0..).map(f64::from).zip(points.windows(2)) {
                // Two dots thick, since a single one is hard to see.
                for up in [0.0, dot] {
                    let (from, to) = (pair[0] + up, pair[1] + up);
                    let line = canvas::Line::new(day, from, day + 1.0, to, theme.accent);
                    context.draw(&line);
                }
            }
        });
    frame.render_widget(canvas, plot);

    let step = if plot.width >= 60 { 1 } else { 5 };
    let mut free = bottom.x;
    for day in (1..=end.day()).filter(|day| step == 1 || *day == 1 || day % step == 0) {
        let x = plot.x + (u32::from(plot.width - 1) * day as u32 / end.day() as u32) as u16;
        let text = day.to_string();
        let width = text.len() as u16;
        let x = x.min(bottom.right().saturating_sub(width));
        if x >= free {
            let color = if is_now && day == app.today.day() {
                theme.accent
            } else {
                theme.muted
            };
            let cell = Rect::new(x, bottom.y, width, 1).intersection(bottom);
            frame.render_widget(Span::from(text).fg(color), cell);
            free = x + width + 1;
        }
    }
}

/// The end of a scale for an amount: one with a single digit before the zeros.
fn round_up(cents: i64) -> i64 {
    let digit = 10_i64.pow(cents.max(200).ilog10());
    // An even digit, so that half of it is short too.
    let digits = (cents.max(200) as u64).div_ceil(digit as u64) as i64;
    (digits + digits % 2) * digit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_end_in_a_round_amount() {
        for (cents, end) in [
            (1, 200),
            (450, 600),
            (59_169, 60_000),
            (60_000, 60_000),
            (60_001, 80_000),
            (99_999, 100_000),
        ] {
            assert_eq!(round_up(cents), end, "{cents}");
        }
    }
}
