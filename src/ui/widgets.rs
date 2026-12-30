//! What several screens draw with: boxes, lists, popups and lines of text.

use std::ops::Range;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Clear, List, ListState, Padding, Paragraph, Table, TableState,
};

use crate::app::App;
use crate::app::mouse::Click;
use crate::config::Theme;
use crate::input::Input;

/// Draws a box with a title, and returns the area inside. The box in use
/// stands out.
pub fn panel(
    frame: &mut Frame,
    app: &App,
    title: Option<(&str, &str)>,
    focused: bool,
    area: Rect,
) -> Rect {
    let theme = &app.config.theme;
    let mut block = Block::bordered()
        .border_style(theme.border)
        .padding(Padding::horizontal(1));
    if focused {
        block = block
            .border_type(BorderType::Thick)
            .border_style(theme.accent);
    }
    if let Some((ja, en)) = title {
        let title = format!("{ja} {en}");
        block = block.title(
            Line::from(format!(" {} ", title.trim()))
                .fg(theme.accent)
                .bold(),
        );
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

/// A list that keeps its place while the selected row is on screen. Each row can
/// be clicked.
pub struct ClickList<'a, F: Fn(usize) -> Click> {
    /// Its place is kept under this name.
    pub name: &'static str,
    pub rows: Vec<Line<'a>>,
    pub selected: Option<usize>,
    /// Whether its box is in use.
    pub focused: bool,
    pub click: F,
}

impl<F: Fn(usize) -> Click> ClickList<'_, F> {
    pub fn draw(self, frame: &mut Frame, app: &App, area: Rect) {
        let count = self.rows.len();
        let list = List::new(self.rows).highlight_style(row_style(app, self.focused));
        let mut state = ListState::default()
            .with_offset(app.offset(self.name))
            .with_selected(self.selected);
        frame.render_stateful_widget(list, area, &mut state);
        app.set_offset(self.name, state.offset());
        click_rows(app, area, state.offset()..count, self.click);
    }
}

/// The same for a table.
pub fn draw_table(
    frame: &mut Frame,
    app: &App,
    (name, table): (&'static str, Table),
    (selected, count): (usize, usize),
    click: impl Fn(usize) -> Click,
    area: Rect,
) {
    let table = table
        .column_spacing(2)
        .row_highlight_style(row_style(app, true));
    let mut state = TableState::new()
        .with_offset(app.offset(name))
        .with_selected(selected);
    frame.render_stateful_widget(table, area, &mut state);
    app.set_offset(name, state.offset());
    click_rows(app, area, state.offset()..count, click);
}

/// Makes the lines of an area clickable, for the rows from the first shown one.
fn click_rows(app: &App, area: Rect, rows: Range<usize>, click: impl Fn(usize) -> Click) {
    for (y, row) in (area.top()..area.bottom()).zip(rows) {
        let line = Rect {
            y,
            height: 1,
            ..area
        };
        app.on_click(line, click(row));
    }
}

/// The highlight of a list, which stands out while its box is in use.
pub fn row_style(app: &App, focused: bool) -> Style {
    let theme = &app.config.theme;
    if focused {
        Style::new().fg(theme.background).bg(theme.accent)
    } else {
        Style::new().bg(theme.empty)
    }
}

/// Empties an area to draw a popup in. Wide characters that would stick into it
/// from the left are removed too.
pub fn clear(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    frame.render_widget(Clear, area);
    let style = Style::new().fg(theme.text).bg(theme.background);
    frame.render_widget(Block::new().style(style), area);
    if area.x > 0 {
        for y in area.top()..area.bottom() {
            let cell = &mut frame.buffer_mut()[(area.x - 1, y)];
            if Span::raw(cell.symbol()).width() > 1 {
                cell.set_symbol(" ");
            }
        }
    }
}

/// Both languages, or only Japanese when they do not fit.
pub fn label(ja: &str, en: &str, width: usize) -> Line<'static> {
    let full = Line::from(format!("{ja} {en}"));
    if full.width() <= width {
        full
    } else {
        Line::from(ja.to_string())
    }
}

/// Draws a line of text that is being typed. Long text scrolls to the cursor.
pub fn draw_input(frame: &mut Frame, input: &Input, focused: bool, area: Rect) {
    let cursor = Line::from(input.before_cursor()).width() as u16;
    let scroll = (cursor + 1).saturating_sub(area.width);
    frame.render_widget(Paragraph::new(input.text()).scroll((0, scroll)), area);
    if focused && !area.is_empty() {
        // The real cursor, so that Japanese input methods open next to it.
        frame.set_cursor_position((area.x + cursor - scroll, area.y));
    }
}

/// Spending stands out from income.
pub fn amount_color(theme: &Theme, cents: i64) -> Color {
    if cents < 0 { theme.accent } else { theme.text }
}

/// The start of a text that is too long.
pub fn start_of(text: &str, width: usize) -> String {
    if Span::from(text).width() <= width {
        return text.to_string();
    }
    let mut start = text.to_string();
    while !start.is_empty() && Span::from(&start).width() + 1 > width {
        start.pop();
    }
    start + "…"
}

/// The end of a text that is too long, since that is where paths differ.
pub fn end_of(text: &str, width: usize) -> String {
    if Span::from(text).width() <= width {
        return text.to_string();
    }
    let mut rest = text;
    while !rest.is_empty() && Span::from(rest).width() + 1 > width {
        rest = &rest[rest.chars().next().map_or(0, char::len_utf8)..];
    }
    format!("…{rest}")
}
