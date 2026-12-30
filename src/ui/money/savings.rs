//! The savings goals next to the entries, with how far each one is.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::{categories, draw_share};
use crate::app::App;
use crate::app::money::savings::missing_text;
use crate::app::mouse::Click;
use crate::money::short_amount;
use crate::ui::widgets::{panel, start_of};

/// The lines to take from the categories, so that those keep their bars.
pub fn height(app: &App, room: u16) -> u16 {
    let goals = app.goals().len() as u16;
    if goals == 0 || room < 12 {
        return 0;
    }
    let categories = categories(app).len() as u16;
    let free = room.saturating_sub(categories * 2 + 2);
    // Each goal has two lines and a gap, two lines, or one. The borders are two.
    let heights = [goals * 3 + 1, goals * 2 + 2, goals + 2];
    let fitting = heights.into_iter().find(|&height| height <= free);
    fitting.unwrap_or((goals + 2).min(room * 2 / 5))
}

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let inner = panel(frame, app, Some(("貯金", "SAVINGS")), false, area);
    app.on_click(area, Click::Keys("s"));
    let goals = app.goals();
    let room = usize::from(inner.height);
    let step = match goals.len() {
        count if room + 1 >= count * 3 => 3,
        count if room >= count * 2 => 2,
        _ => 1,
    };
    let shown = if goals.len() > room {
        // The last line says how many do not fit.
        room.saturating_sub(1)
    } else {
        goals.len()
    };
    for (goal, y) in goals.iter().take(shown).zip((inner.y..).step_by(step)) {
        let line = Rect {
            y,
            height: 1,
            ..inner
        };
        let width = usize::from(line.width);
        let missing = missing_text(goal);
        let mut text = match goal.target {
            Some(_) => format!("{}% · {missing}", goal.percent()),
            None => missing,
        };
        let whole = goal.target.unwrap_or(i64::MAX);
        if step == 1 {
            // The name is on the bar too.
            let name_room = width.saturating_sub(Span::from(&text).width() + 2);
            let name = start_of(&goal.name, name_room);
            let gap = (name_room + 1).saturating_sub(Span::from(&name).width());
            text = format!("{name}{}{text}", " ".repeat(gap));
            draw_share(frame, app, goal.saved, whole, &text, line);
            continue;
        }
        let saved = short_amount(goal.saved);
        let amount = match goal.target {
            Some(target) => format!("{saved} / {}", short_amount(target)),
            None => saved,
        };
        let name_room = width.saturating_sub(amount.len() + 1);
        frame.render_widget(Span::from(start_of(&goal.name, name_room)), line);
        frame.render_widget(Line::from(amount).right_aligned(), line);
        let bar = Rect { y: y + 1, ..line }.intersection(inner);
        draw_share(frame, app, goal.saved, whole, &text, bar);
    }
    if shown < goals.len() && room > 0 {
        let more = Line::from(format!("+{} more", goals.len() - shown)).fg(theme.muted);
        let last = Rect {
            y: inner.bottom() - 1,
            height: 1,
            ..inner
        };
        frame.render_widget(more, last);
    }
}
