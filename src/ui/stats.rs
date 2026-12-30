//! The stats screen: a year of habits, spending by month and completion.

use std::iter;

use jiff::ToSpan;
use jiff::civil::date;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Bar, BarChart, Block};

use super::WEEKDAYS;
use super::widgets::panel;
use crate::app::App;
use crate::app::mouse::Click;
use crate::money::short_amount;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    // Borders, months, seven weekdays and, with enough room, a legend.
    let legend = area.height >= 22;
    let height = if legend { 12 } else { 10 };
    let [year, rest] =
        Layout::vertical([Constraint::Length(height), Constraint::Fill(1)]).areas(area);
    draw_year(frame, app, legend, year);
    let [spending, completion] = Layout::horizontal([Constraint::Fill(3), Constraint::Fill(2)])
        .spacing(1)
        .areas(rest);
    draw_spending(frame, app, spending);
    draw_completion(frame, app, completion);
}

fn draw_year(frame: &mut Frame, app: &App, legend: bool, area: Rect) {
    let theme = &app.config.theme;
    let habit = app
        .stats
        .habit
        .and_then(|index| app.config.habits.get(index));
    let year = app.stats.year;
    let title = match habit {
        Some(habit) => format!("YEAR IN HABITS · {year}年 · {}", habit.label()),
        None => format!("YEAR IN HABITS · {year}年"),
    };
    let inner = panel(frame, app, Some(("年間", &title)), true, area);
    let first = date(app.stats.year, 1, 1);
    let offset = first.weekday().to_sunday_zero_offset() as u16;
    // Weekdays on the left, then one column per week.
    let grid = Rect {
        x: inner.x + 3,
        y: inner.y + 1,
        width: inner.width.saturating_sub(3),
        height: inner.height.saturating_sub(1).min(7),
    };
    let weeks = (offset + first.days_in_year() as u16).div_ceil(7);
    for (row, weekday) in (0..7).zip(WEEKDAYS) {
        let cell = Rect::new(inner.x, grid.y + row, 2, 1).intersection(inner);
        frame.render_widget(Span::from(weekday).fg(theme.accent), cell);
    }
    let days = first
        .series(1.day())
        .take_while(|day| day.year() == first.year());
    for (index, day) in (offset..).zip(days) {
        let (left, width) = week_column(grid.width, weeks, index / 7);
        let cell = Rect {
            x: grid.x + left,
            y: grid.y + index % 7,
            width,
            height: 1,
        };
        if day.day() == 1 {
            let label = Rect {
                y: inner.y,
                width: 4,
                ..cell
            };
            let month = format!("{}月", day.month());
            let label = label.intersection(inner);
            frame.render_widget(Span::from(month).fg(theme.muted), label);
        }
        if day <= app.today {
            let color = shade(theme.empty, theme.accent, app.share_done(day));
            frame.render_widget(Block::new().bg(color), cell.intersection(grid));
        }
    }
    if legend {
        let line = Rect {
            y: inner.bottom() - 1,
            height: 1,
            ..inner
        };
        let mut spans = vec![Span::from("0 ").fg(theme.muted)];
        for step in 0..=4 {
            let color = shade(theme.empty, theme.accent, f64::from(step) / 4.0);
            spans.push(Span::from("  ").bg(color));
        }
        spans.push(Span::from(" 全部 all done that day").fg(theme.muted));
        frame.render_widget(Line::from(spans), line);
    }
}

/// Where a week starts and how wide it is, so that all weeks together take the
/// whole width.
fn week_column(width: u16, weeks: u16, week: u16) -> (u16, u16) {
    let width = u32::from(width.max(weeks));
    let start = |week: u16| (u32::from(week) * width / u32::from(weeks)) as u16;
    (start(week), start(week + 1) - start(week))
}

/// The width of bars and of the gaps between them that leaves the least of the
/// room empty. Bars are at least `narrowest` wide, if that fits.
fn bar_sizes(room: u16, bars: u16, narrowest: u16) -> (u16, u16) {
    let sizes = (1..=4).map(|gap| ((room + gap) / bars, gap));
    let sizes = sizes.filter(|(slot, gap)| *gap == 1 || *slot >= (3 * gap).max(narrowest + gap));
    let sizes = sizes.map(|(slot, gap)| (slot.saturating_sub(gap).max(1), gap));
    let used = |&(width, gap): &(u16, u16)| bars * (width + gap) - gap;
    // Of equal ones, the last is the one with the wider bars.
    sizes.rev().max_by_key(used).unwrap_or((1, 1))
}

/// A color between two others. Named colors cannot be mixed, so those only
/// tell some from none.
fn shade(empty: Color, full: Color, share: f64) -> Color {
    let (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) = (empty, full) else {
        return if share > 0.0 { full } else { empty };
    };
    let mix = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * share).round() as u8;
    Color::Rgb(mix(r1, r2), mix(g1, g2), mix(b1, b2))
}

fn draw_spending(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let title = format!("SPENDING BY MONTH ({})", app.config.currency);
    let inner = panel(frame, app, Some(("月別支出", &title)), false, area);
    // As many months as fit, up to now or the end of the year.
    let last = if app.stats.year == app.today.year() {
        app.today.month()
    } else {
        12
    };
    let spent: Vec<_> = (1..=last)
        .map(|month| app.ledger.totals(date(app.stats.year, month, 1)).spent)
        .collect();
    let labels: Vec<_> = spent
        .iter()
        // Whole amounts are enough here, and leave room for more months.
        .map(|cents| short_amount(cents / 100 * 100))
        .collect();
    let width = labels.iter().map(String::len).max().unwrap_or(0).max(4) as u16;
    let fitting = ((inner.width + 1) / (width + 1)).max(1);
    // The whole year if it fits, with room for the months to come.
    let shown = if fitting >= 12 {
        12
    } else {
        fitting.min(last as u16)
    };
    let (width, gap) = bar_sizes(inner.width, shown, width);
    let first = spent.len().saturating_sub(usize::from(shown));
    let months = spent.iter().copied().zip(labels);
    let months = months.chain(iter::repeat((0, String::new())));
    let bars: Vec<_> = (1..=12)
        .zip(months)
        .skip(first)
        .take(usize::from(shown))
        .map(|(month, (cents, label))| {
            Bar::default()
                .value(cents.unsigned_abs())
                .text_value(if cents == 0 { String::new() } else { label })
                .label(Line::from(format!("{month}月")).fg(theme.text))
        })
        .collect();
    let chart = BarChart::vertical(bars)
        .bar_width(width)
        .bar_gap(gap)
        .bar_style(theme.accent)
        .value_style((theme.background, theme.accent));
    frame.render_widget(chart, inner);
}

fn draw_completion(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let inner = panel(frame, app, Some(("達成率", "COMPLETION")), false, area);
    let habits = &app.config.habits;
    let step = if usize::from(inner.height) + 1 >= habits.len() * 3 {
        3
    } else if usize::from(inner.height) >= habits.len() * 2 {
        2
    } else {
        1
    };
    let lines = (inner.y..inner.bottom()).step_by(step);
    for ((index, habit), y) in habits.iter().enumerate().zip(lines) {
        let row = Rect {
            y,
            height: step as u16,
            ..inner
        };
        app.on_click(row.intersection(inner), Click::StatsHabit(index));
        let line = Rect {
            y,
            height: 1,
            ..inner
        };
        let (done, days) = app.completion(habit);
        let percent = done * 100 / days.max(1);
        let value = Line::from(format!("{percent}%").fg(theme.text));
        let name = Rect {
            width: line.width.saturating_sub(value.width() as u16 + 1),
            ..line
        };
        frame.render_widget(Span::from(habit.label()), name);
        frame.render_widget(value.right_aligned(), line);
        if step > 1 {
            let bar = Rect { y: y + 1, ..line }.intersection(inner);
            frame.render_widget(Block::new().bg(theme.empty), bar);
            let filled = (usize::from(bar.width) * done / days.max(1)) as u16;
            let filled = Rect {
                width: filled,
                ..bar
            };
            frame.render_widget(Block::new().bg(theme.accent), filled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weeks_fill_the_width() {
        for weeks in [53, 54] {
            for width in weeks..300 {
                let mut end = 0;
                for week in 0..weeks {
                    let (left, size) = week_column(width, weeks, week);
                    assert!(size > 0 && left == end);
                    end = left + size;
                }
                assert_eq!(end, width);
            }
        }
    }

    #[test]
    fn bars_leave_little_room_empty() {
        assert_eq!(bar_sizes(47, 12, 4), (3, 1));
        assert_eq!(bar_sizes(46, 8, 5), (4, 1));
        assert_eq!(bar_sizes(47, 8, 5), (5, 1));
        for room in 90..200 {
            let (width, gap) = bar_sizes(room, 12, 5);
            let used = 12 * (width + gap) - gap;
            assert!(
                used <= room && width >= 5 && room - used < 12,
                "{room}: {width} {gap}"
            );
        }
    }
}
