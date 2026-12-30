//! What opens over the money screen: the form, and the lists of budgets and of
//! what comes every month.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Block, Row, Table};

use crate::app::App;
use crate::app::money::form::{Field, Form, Target};
use crate::app::money::lists::{ListKind, MoneyList};
use crate::app::money::savings::missing_text;
use crate::app::mouse::Click;
use crate::money::{display_amount, left_text, signed_amount};
use crate::ui::widgets::{amount_color, clear, draw_input, draw_table, panel};

/// Fields, an empty line, a hint and the borders.
const FORM_HEIGHT: u16 = 10;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(list) = app.money.list.filter(|_| app.form.is_none()) {
        draw_money_list(frame, app, list, area);
    }
    if let Some(form) = &app.form {
        let popup = area.centered(Constraint::Max(58), Constraint::Max(FORM_HEIGHT));
        clear(frame, app, popup);
        draw_form(frame, app, form, popup);
    }
}

/// The list over the screen, as wide as the form that opens from it.
fn draw_money_list(frame: &mut Frame, app: &App, list: MoneyList, area: Rect) {
    let theme = &app.config.theme;
    let (title, hint, widths, rows) = match list.kind {
        ListKind::Recurring => (
            ("定期", "EVERY MONTH"),
            "記録なし nothing comes every month yet · a add",
            vec![
                Constraint::Length(10),
                Constraint::Fill(1),
                Constraint::Length(10),
                Constraint::Length(11),
            ],
            recurring_rows(app),
        ),
        ListKind::Budgets => (
            ("予算", "BUDGETS"),
            "分類なし no categories yet",
            vec![
                Constraint::Fill(1),
                Constraint::Length(12),
                Constraint::Length(13),
                Constraint::Length(15),
            ],
            budget_rows(app),
        ),
        ListKind::Goals => (
            ("貯金", "SAVINGS"),
            "目標なし no goals yet · a add",
            vec![
                Constraint::Fill(1),
                Constraint::Length(10),
                Constraint::Length(13),
                Constraint::Length(4),
                Constraint::Length(16),
            ],
            goal_rows(app),
        ),
    };
    let height = (rows.len() as u16).max(1) + 2;
    let popup = area.centered(Constraint::Max(76), Constraint::Max(height));
    clear(frame, app, popup);
    let inner = panel(frame, app, Some(title), true, popup);
    if rows.is_empty() {
        return frame.render_widget(Line::from(hint).fg(theme.muted), inner);
    }
    let count = rows.len();
    draw_table(
        frame,
        app,
        ("money list", Table::new(rows, widths)),
        (list.row, count),
        Click::Listed,
        inner,
    );
}

fn budget_rows(app: &App) -> Vec<Row<'static>> {
    let theme = &app.config.theme;
    let budgets = app.budgets().into_iter();
    let rows = budgets.map(|budget| {
        let (limit, left) = match budget.limit {
            Some(limit) => (
                format!("of {}", display_amount(limit)),
                left_text(limit, budget.spent),
            ),
            None => ("no budget".to_string(), String::new()),
        };
        Row::new([
            Line::from(budget.category),
            Line::from(display_amount(budget.spent)).right_aligned(),
            Line::from(limit.fg(theme.muted)),
            Line::from(left.fg(theme.accent)).right_aligned(),
        ])
    });
    rows.collect()
}

fn goal_rows(app: &App) -> Vec<Row<'static>> {
    let theme = &app.config.theme;
    let rows = app.goals().into_iter().map(|goal| {
        let missing = missing_text(&goal);
        let target = goal.target.map(display_amount);
        let percent = goal.target.map(|_| format!("{}%", goal.percent()));
        Row::new([
            Line::from(goal.name),
            Line::from(display_amount(goal.saved)).right_aligned(),
            Line::from(
                target
                    .map_or(String::new(), |it| format!("of {it}"))
                    .fg(theme.muted),
            ),
            Line::from(percent.unwrap_or_default()).right_aligned(),
            Line::from(missing.fg(theme.accent)).right_aligned(),
        ])
    });
    rows.collect()
}

fn recurring_rows(app: &App) -> Vec<Row<'_>> {
    let theme = &app.config.theme;
    let rules = app.active_rules().into_iter();
    let rows = rules.map(|(next, rule)| {
        let amount = signed_amount(rule.cents).fg(amount_color(theme, rule.cents));
        Row::new([
            Line::from(next.strftime("next %m-%d").to_string()),
            Line::from(rule.note.as_str()),
            Line::from(rule.category.as_str().fg(theme.muted)),
            Line::from(amount).right_aligned(),
        ])
    });
    rows.collect()
}

fn draw_form(frame: &mut Frame, app: &App, form: &Form, area: Rect) {
    let theme = &app.config.theme;
    let title = match &form.target {
        Target::Entry(Some(entry)) if entry.recurring => ("編集", "EDIT THIS MONTH ONLY"),
        Target::Entry(Some(_)) => ("編集", "EDIT"),
        Target::Entry(None) => ("追加", "ADD"),
        Target::Rule(Some(_)) => ("編集", "EDIT EVERY MONTH"),
        Target::Rule(None) => ("追加", "ADD EVERY MONTH"),
    };
    let inner = panel(frame, app, Some(title), true, area);
    let line = |index: u16| {
        Rect {
            y: inner.y + index,
            height: 1,
            ..inner
        }
        .intersection(inner)
    };

    for (index, field) in (1..).zip(Field::ALL) {
        app.on_click(line(index), Click::Field(field));
        let focused = form.focus == field;
        let (ja, en) = field.labels();
        let [name, value] =
            Layout::horizontal([Constraint::Length(15), Constraint::Fill(1)]).areas(line(index));
        let color = if focused { theme.accent } else { theme.muted };
        frame.render_widget(Line::from(format!("{ja} {en}")).fg(color), name);
        frame.render_widget(Block::new().bg(theme.empty), value);
        draw_input(frame, form.input(field), focused, value);
    }

    let known = app.known_categories();
    let hint = match (&form.error, form.focus) {
        (Some(error), _) => {
            frame.render_widget(Line::from(error.as_str()).fg(theme.accent), line(6));
            return;
        }
        (None, Field::Amount) => format!("{} · + for income", app.config.currency),
        (None, Field::Category) => {
            format!("↑↓ {}", form.matching_categories(&known).join(" "))
        }
        (None, Field::Note) => "optional".to_string(),
        (None, Field::Date) => match form.target {
            Target::Entry(_) => "year-month-day",
            Target::Rule(None) => "the first one, then on this day every month",
            Target::Rule(Some(_)) => "changes from this date on, and not before",
        }
        .to_string(),
    };
    frame.render_widget(Line::from(hint).fg(theme.muted), line(6));
}
