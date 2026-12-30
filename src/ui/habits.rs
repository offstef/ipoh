//! The habit screen: one calendar month per habit.

use std::ops::Range;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Block;

use super::widgets::panel;
use super::{WEEKDAYS, months};
use crate::app::App;
use crate::app::mouse::Click;
use crate::config::Habit;

/// Weeks in the longest month, so every month takes the same space.
const WEEKS: u16 = 6;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let habits = &app.config.habits;
    if habits.is_empty() {
        let hint = Line::from(" 習慣なし no habits yet: add one on the settings screen");
        frame.render_widget(hint.fg(theme.muted), area);
        return;
    }

    let line = Constraint::Length(1);
    let [top, summary, grids] = Layout::vertical([line, line, Constraint::Fill(1)]).areas(area);
    months::draw(frame, app, app.selected, "n", top);

    let (columns, visible_rows) = arrange(grids, habits.len());
    // Scroll by whole rows of grids, so the selected habit is always visible.
    let row = app.habit / columns;
    let last_row = habits.len().div_ceil(columns) - visible_rows;
    let lowest = row.saturating_sub(visible_rows - 1);
    let first_row = app.offset("habits").min(last_row).clamp(lowest, row);
    app.set_offset("habits", first_row);
    let first = first_row * columns;
    let shown = first..habits.len().min(first + visible_rows * columns);
    draw_summary(frame, app, &shown, summary);

    let rows = Layout::vertical(vec![Constraint::Fill(1); visible_rows]).split(grids);
    let cells = rows.iter().flat_map(|row| {
        let columns = Layout::horizontal(vec![Constraint::Fill(1); columns]);
        columns.spacing(1).split(*row).to_vec()
    });
    let cells: Vec<Rect> = cells.collect();
    // The same for every grid, though some may be a cell larger than others.
    let width = cells.iter().map(|cell| cell.width).min().unwrap_or(0);
    let height = cells.iter().map(|cell| cell.height).min().unwrap_or(0);
    let size = Size::fit(width, height);
    for (index, panel) in shown.zip(cells) {
        app.on_click(panel, Click::Habit(index));
        draw_habit(frame, app, &habits[index], index, size, panel);
    }
}

/// How many grids go side by side, and how many rows of them are visible.
fn arrange(area: Rect, habits: usize) -> (usize, usize) {
    let width_of = |columns: usize| (usize::from(area.width) + 1) / columns;
    let height = usize::from(area.height);
    let smallest = Size::SMALLEST;
    let fitting = (1..=habits)
        .filter(|&columns| width_of(columns) > usize::from(smallest.width()))
        .map(|columns| (columns, habits.div_ceil(columns)))
        .filter(|&(_, rows)| height / rows >= usize::from(smallest.height()));
    let best = fitting.max_by_key(|&(columns, rows)| {
        Size::fit(width_of(columns) as u16 - 1, (height / rows) as u16).score()
    });
    best.unwrap_or_else(|| {
        // Not everything fits, so as many as possible.
        let columns = (usize::from(area.width) + 1) / usize::from(smallest.width() + 1);
        let columns = columns.clamp(1, habits);
        let rows = height / usize::from(smallest.height());
        (columns, rows.clamp(1, habits.div_ceil(columns)))
    })
}

/// How large to draw the days.
#[derive(Clone, Copy)]
struct Size {
    /// Odd, so that numbers are centered. One column is the gap to the next day.
    day_width: u16,
    /// Lines per week. If there are several, one is the gap to the next week.
    week_height: u16,
}

impl Size {
    const SMALLEST: Size = Size {
        day_width: 3,
        week_height: 1,
    };

    /// The largest days for a grid of this size, without odd proportions.
    fn fit(width: u16, height: u16) -> Self {
        let day_width = (width.saturating_sub(3) / 7).max(3);
        let week_height = (height.saturating_sub(4) / WEEKS).max(1);
        let day_width = day_width.min(4 * week_height + 3);
        Size {
            day_width: day_width - (day_width + 1) % 2,
            week_height: week_height.min(day_width.div_ceil(2)),
        }
    }

    /// Better sizes are higher. Text cells are about twice as tall as wide.
    fn score(self) -> (u16, u16) {
        let side = self.day_width.min(2 * self.week_height + 1);
        (side, self.day_width * self.week_height)
    }

    /// Width of the days, without the gap after the last one.
    fn days_width(self) -> u16 {
        7 * self.day_width - 1
    }

    /// Width of a grid: the days, then a border and a space on each side.
    fn width(self) -> u16 {
        self.days_width() + 4
    }

    /// Height of a grid: borders, weekdays, weeks and totals.
    fn height(self) -> u16 {
        2 + 1 + WEEKS * self.week_height + 1
    }
}

fn draw_habit(frame: &mut Frame, app: &App, habit: &Habit, index: usize, size: Size, area: Rect) {
    let selected = index == app.habit;
    let theme = &app.config.theme;
    let inner = panel(frame, app, Some((&habit.ja, &habit.name)), selected, area);

    // Two columns wide, like the kanji and the day numbers, and centered in the day.
    let margin = (size.day_width - 3) / 2;
    let left = inner.x + inner.width.saturating_sub(size.days_width()) / 2;
    let top = inner.y + area.height.saturating_sub(size.height()) / 2;
    let slot = |column: u16, line: u16| Rect {
        x: left + column * size.day_width + margin,
        y: top + line,
        width: 2,
        height: 1,
    };

    for (column, weekday) in (0..).zip(WEEKDAYS) {
        let cell = slot(column, 0).intersection(inner);
        frame.render_widget(Span::from(weekday).fg(theme.accent), cell);
    }

    let first = app.selected.first_of_month();
    let offset = first.weekday().to_sunday_zero_offset() as u16;
    for (place, date) in (offset..).zip(first.series(jiff::ToSpan::day(1))) {
        if date.month() != first.month() {
            break;
        }
        let done = app.habit_log.is_done(&habit.name, date);
        let mut style = if done {
            Style::new().fg(theme.background).bg(theme.accent)
        } else if date > app.today {
            Style::new().fg(theme.muted)
        } else {
            Style::new().fg(theme.text).bg(theme.empty)
        };
        if date == app.today {
            style = style.bold().underlined();
        }

        let day = slot(place % 7, 1 + place / 7 * size.week_height);
        let fill = Rect {
            x: day.x - margin,
            width: size.day_width - 1,
            height: (size.week_height - 1).max(1),
            ..day
        };
        let number = Rect {
            y: day.y + (fill.height - 1) / 2,
            ..day
        };
        if date <= app.today {
            // With the gaps after it, so that small days are easy to hit.
            let cell = Rect {
                width: size.day_width,
                height: size.week_height,
                ..fill
            };
            app.on_click(cell.intersection(area), Click::Day(index, date));
        }
        let fill_style = style.not_underlined();
        frame.render_widget(Block::new().style(fill_style), fill.intersection(inner));
        frame.render_widget(
            Span::styled(format!("{:>2}", date.day()), style),
            number.intersection(inner),
        );

        if selected && date == app.selected {
            // On narrow days the brackets fall in the gaps, outside the fill.
            let brackets = if margin > 0 {
                fill_style.bold()
            } else {
                Style::new().fg(theme.text).bold()
            };
            for (x, bracket) in [(number.x - 1, "["), (number.x + 2, "]")] {
                let cell = Rect {
                    x,
                    width: 1,
                    ..number
                };
                frame.render_widget(Span::styled(bracket, brackets), cell.intersection(area));
            }
        }
    }

    draw_totals(frame, app, habit, inner);
}

fn draw_totals(frame: &mut Frame, app: &App, habit: &Habit, inner: Rect) {
    let theme = &app.config.theme;
    let line = Rect {
        y: inner.bottom().saturating_sub(1),
        height: 1,
        ..inner
    }
    .intersection(inner);
    // Days so far this month, or all of them in a past month.
    let days = app.selected.last_of_month().min(app.today).day();
    let total = app.habit_log.month_total(&habit.name, app.selected);
    let total = format!("{total}/{days}");
    let streak = app.habit_log.streak_text(habit, app.today);
    let (long, short) = (format!("連続 streak {streak}"), format!("連続 {streak}"));
    // With a weekly goal, the days done in the week of the selected day come first.
    let texts = match habit.weekly_goal() {
        Some(goal) => {
            let week = app.habit_log.week_total(&habit.name, app.selected);
            let week = format!("週 week {week}/{goal}");
            vec![
                (long.clone(), format!("{week} · {total}")),
                (long, week.clone()),
                (short, week.replace(" week", "")),
            ]
        }
        None => vec![(long, total.clone()), (short, total)],
    };
    let width = |text: &str| Span::from(text).width();
    let fits = |(label, total): &&(String, String)| {
        width(label) + 1 + width(total) <= usize::from(line.width)
    };
    let fitting = texts.iter().find(fits).or(texts.last());
    let (label, total) = fitting.cloned().unwrap_or_default();
    // Colors go on the text, not the line: both lines cover the same area.
    let label = Line::from(label.fg(theme.accent));
    let total = Line::from(total.fg(theme.text));
    frame.render_widget(label, line);
    frame.render_widget(total.right_aligned(), line);
}

fn draw_summary(frame: &mut Frame, app: &App, shown: &Range<usize>, area: Rect) {
    let theme = &app.config.theme;
    let habits = &app.config.habits;
    let done = habits
        .iter()
        .filter(|habit| app.habit_log.is_done(&habit.name, app.today))
        .count();
    let line = Line::from(vec![
        " 今日 TODAY ".fg(theme.accent),
        format!("{done}/{}", habits.len()).bold(),
        " done".into(),
    ]);
    let end = Rect {
        x: area.x + line.width() as u16,
        ..area
    };
    frame.render_widget(line, area);
    if app.selected.first_of_month() != app.today.first_of_month() {
        let back = Line::from(" · t back to today").fg(theme.accent);
        let cell = Rect {
            width: back.width() as u16,
            ..end
        };
        let cell = cell.intersection(area);
        frame.render_widget(back, cell);
        app.on_click(cell, Click::Keys("t"));
    }
    if shown.len() < habits.len() {
        let (first, last) = (shown.start + 1, shown.end);
        let more = format!("{first}-{last} of {} · tab for more ", habits.len());
        // The color goes on the text, since the line covers the whole area.
        let more = Line::from(more.fg(theme.muted));
        // Only next to the rest, never over it.
        if more.width() + 34 <= usize::from(area.width) {
            frame.render_widget(more.right_aligned(), area);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grids_fill_any_window() {
        let arrange = |width, height, habits| arrange(Rect::new(0, 0, width, height), habits);
        assert_eq!(arrange(183, 40, 5), (3, 2));
        assert_eq!(arrange(80, 17, 3), (3, 1));
        assert_eq!(arrange(50, 60, 3), (1, 3));
        assert_eq!(arrange(80, 17, 9), (3, 1));
        assert_eq!(arrange(1, 1, 4), (1, 1));
        for habits in 1..30 {
            for (width, height) in [(80, 17), (120, 25), (183, 40), (300, 80)] {
                let (columns, rows) = arrange(width, height, habits);
                let size = Size::fit((width + 1) / columns as u16 - 1, height / rows as u16);
                assert!(columns as u16 * (size.width() + 1) <= width + 1);
                assert!(rows as u16 * size.height() <= height);
            }
        }
    }
}
