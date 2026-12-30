//! The money screen: totals, entries, and spending by category and by day.

mod chart;
mod popups;
mod savings;

use std::cmp::Reverse;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Row, Table};

use super::months;
use super::widgets::{amount_color, draw_table, label, panel};
use crate::app::App;
use crate::app::money::lists::Budget;
use crate::app::mouse::Click;
use crate::money::{Totals, display_amount, left_text, short_amount, signed_amount};

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let totals = app.ledger.totals(app.money.month);
    let [months, top, rest] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(area);
    draw_months(frame, app, months);
    draw_totals(frame, app, &totals, top);

    // The chart goes below everything if there is room, or else below the
    // categories.
    let is_wide = area.width >= 70;
    let chart_height = match rest.height {
        height if height >= 24 => height * 2 / 5,
        height if height >= 20 && !is_wide => 8,
        _ => 0,
    };
    let [rest, chart] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(chart_height)]).areas(rest);
    if chart_height > 0 {
        chart::draw(frame, app, chart);
    }

    if !is_wide {
        draw_entries(frame, app, rest);
    } else {
        let side = (area.width * 2 / 5).clamp(26, 48);
        let [entries, categories] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(side)])
                .spacing(1)
                .areas(rest);
        draw_entries(frame, app, entries);
        let below = if chart_height == 0 && rest.height >= 14 {
            8
        } else {
            0
        };
        let [categories, chart] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(below)]).areas(categories);
        let height = savings::height(app, categories.height);
        let [categories, goals] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(height)]).areas(categories);
        draw_categories(frame, app, categories);
        if height > 0 {
            savings::draw(frame, app, goals);
        }
        if below > 0 {
            chart::draw(frame, app, chart);
        }
    }

    popups::draw(frame, app, area);
}

fn draw_months(frame: &mut Frame, app: &App, area: Rect) {
    let month = app.money.month;
    // During a search, `n` is the next match.
    let next = if app.money.search.is_empty() {
        "n"
    } else {
        "}"
    };
    months::draw(frame, app, month, next, area);
    let today = Line::from("t today ").fg(app.config.theme.accent);
    // The row of months is up to 80 wide, unless it is far wider.
    if month != app.today.first_of_month() && area.width >= 92 {
        let cell = Rect {
            x: area.right() - today.width() as u16,
            width: today.width() as u16,
            ..area
        };
        frame.render_widget(today, cell);
        app.on_click(cell, Click::Keys("t"));
    }
}

fn draw_totals(frame: &mut Frame, app: &App, totals: &Totals, area: Rect) {
    let theme = &app.config.theme;
    let balance = totals.income - totals.spent;
    let boxes = [
        ("収入", "income", totals.income, theme.text),
        ("支出", "spent", totals.spent, theme.accent),
        ("残高", "balance", balance, theme.text),
    ];
    let areas: [Rect; 3] = Layout::horizontal([Constraint::Fill(1); 3])
        .spacing(1)
        .areas(area);
    for ((ja, en, cents, color), area) in boxes.into_iter().zip(areas) {
        let inner = panel(frame, app, None, false, area);
        let sign = if cents < 0 { "-" } else { "" };
        let currency = &app.config.currency;
        let amount = Line::from(
            format!("{sign}{currency}{}", display_amount(cents))
                .fg(color)
                .bold(),
        );
        let room = usize::from(inner.width).saturating_sub(amount.width() + 1);
        frame.render_widget(label(ja, en, room), inner);
        frame.render_widget(amount.right_aligned(), inner);
    }
}

fn draw_entries(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let entries = app.ledger.month(app.money.month);
    let inner = panel(frame, app, Some(("取引", "TRANSACTIONS")), true, area);
    if entries.is_empty() {
        let hint = Line::from("記録なし nothing this month · a add").fg(theme.muted);
        frame.render_widget(hint, inner);
        return;
    }
    let amounts: Vec<_> = entries
        .iter()
        .map(|entry| signed_amount(entry.cents))
        .collect();
    let amount_width = amounts.iter().map(String::len).max().unwrap_or(0) as u16;
    let rows = entries.iter().zip(&amounts).map(|(entry, amount)| {
        let color = amount_color(theme, entry.cents);
        Row::new([
            Line::from(entry.date.strftime("%m-%d").to_string()),
            Line::from(vec![
                entry.note.as_str().into(),
                if entry.recurring { " ↻" } else { "" }.fg(theme.muted),
            ]),
            Line::from(entry.category.as_str().fg(theme.muted)),
            Line::from(amount.as_str().fg(color)).alignment(Alignment::Right),
        ])
    });
    let widths = [
        Constraint::Length(5),
        Constraint::Fill(1),
        Constraint::Length(10),
        Constraint::Length(amount_width),
    ];
    draw_table(
        frame,
        app,
        ("money", Table::new(rows, widths)),
        (app.money.row, entries.len()),
        Click::Entry,
        inner,
    );
}

/// Those with spending or a budget, highest first.
fn categories(app: &App) -> Vec<Budget> {
    let budgets = app.budgets().into_iter();
    let budgets = budgets.filter(|it| it.spent > 0 || it.limit.is_some());
    let mut categories: Vec<_> = budgets.collect();
    categories.sort_by_key(|it| Reverse(it.spent));
    categories
}

fn draw_categories(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let inner = panel(frame, app, Some(("分類", "BY CATEGORY")), false, area);
    let mut categories = categories(app);
    let count = categories.len() as u16;
    // With room to spare, bars get their own line and a gap below.
    let step = match inner.height {
        height if height + 1 >= count * 3 => 3,
        height if height >= count * 2 => 2,
        _ => 1,
    };
    let highest = categories.iter().map(|it| it.spent).max().unwrap_or(0);
    let room = usize::from(inner.height);
    if step == 1 && categories.len() > room && room > 0 {
        // The last line stands for all that do not fit.
        let rest = categories.split_off(room - 1);
        categories.push(Budget {
            category: format!("+{} more", rest.len()),
            spent: rest.iter().map(|it| it.spent).sum(),
            limit: None,
        });
    }
    for (budget, y) in categories
        .iter()
        .zip((inner.y..inner.bottom()).step_by(step))
    {
        let line = Rect {
            y,
            height: 1,
            ..inner
        };
        let name = Span::from(budget.category.as_str());
        let spent = display_amount(budget.spent);
        let of_limit = budget
            .limit
            .map(|limit| format!("{spent} / {}", short_amount(limit)));
        let fits = |text: &String| name.width() + 1 + text.len() <= usize::from(inner.width);
        let amount = Line::from(of_limit.filter(fits).unwrap_or(spent).fg(theme.text));
        let name_area = Rect {
            width: line.width.saturating_sub(amount.width() as u16 + 1),
            ..line
        };
        frame.render_widget(name, name_area);
        frame.render_widget(amount.right_aligned(), line);
        if step > 1 {
            let bar = Rect { y: y + 1, ..line }.intersection(inner);
            draw_bar(frame, app, budget, highest, bar);
        }
    }
}

/// How much of the budget is spent, with what is left on the right. Without a
/// budget, the bar compares the category with the highest one.
fn draw_bar(frame: &mut Frame, app: &App, budget: &Budget, highest: i64, bar: Rect) {
    match budget.limit {
        Some(limit) => {
            let text = left_text(limit, budget.spent);
            draw_share(frame, app, budget.spent, limit, &text, bar);
        }
        None => {
            let filled = filled_part(budget.spent, highest, bar);
            frame.render_widget(Block::new().bg(app.config.theme.accent), filled);
        }
    }
}

/// The part of a bar for an amount of the whole. Any amount shows.
fn filled_part(part: i64, whole: i64, bar: Rect) -> Rect {
    let whole = whole.max(1);
    let filled = i128::from(bar.width) * i128::from(part.clamp(0, whole)) / i128::from(whole);
    Rect {
        width: (filled as u16).max(u16::from(part > 0)),
        ..bar
    }
    .intersection(bar)
}

/// A bar filled in part, with a text on the right.
fn draw_share(frame: &mut Frame, app: &App, part: i64, whole: i64, text: &str, bar: Rect) {
    let theme = &app.config.theme;
    let filled = filled_part(part, whole, bar);
    frame.render_widget(Block::new().bg(theme.empty), bar);
    let text = Line::from(format!("{text} ").fg(theme.text));
    frame.render_widget(text.right_aligned(), bar);
    // Over the text, which has to stay readable on both colors.
    let style = Style::new().fg(theme.background).bg(theme.accent);
    frame.buffer_mut().set_style(filled, style);
}
