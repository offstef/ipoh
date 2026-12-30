//! Every key, over the whole screen. The keys of the screen behind come first.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::widgets::{clear, panel};
use crate::app::{App, Tab};

type Keys = &'static [(&'static str, &'static str)];

/// Which screen the keys are for, or none for every screen.
const SECTIONS: [(Option<Tab>, (&str, &str), Keys); 16] = [
    (
        None,
        ("全画面", "EVERYWHERE"),
        &[
            ("L H", "next or previous screen"),
            ("shift → ←", "the same"),
            ("3gt", "third screen; also gt and gT"),
            ("J K", "next or previous panel"),
            ("tab", "next panel"),
            ("3j", "a number repeats a movement"),
            ("esc", "cancel or close"),
            ("ctrl-p", "find anything and go there"),
            ("?", "this list"),
            ("q", "quit"),
            ("click", "select; again to open or change"),
        ],
    ),
    (
        Some(Tab::Habits),
        ("習慣", "HABITS"),
        &[
            ("h l", "previous or next day"),
            ("k j", "previous or next week"),
            ("w b", "next or previous Sunday"),
            ("0 $", "first or last day of the week"),
            ("gg G", "first or last day of the month"),
            ("15G", "the 15th"),
            ("p n", "previous or next month; also { }"),
            ("t", "today"),
            ("space", "mark or unmark the day"),
        ],
    ),
    (
        Some(Tab::Money),
        ("家計", "MONEY"),
        &[
            ("j k gg G", "move in the list"),
            ("p n", "previous or next month; also { }"),
            ("t", "this month"),
            ("a", "add an entry"),
            ("e enter", "edit the entry"),
            ("dd", "delete the entry"),
            ("u", "undo the last change, or redo it"),
            ("r", "what comes every month"),
            ("b", "budgets"),
            ("s", "savings goals"),
            ("/", "search in every month"),
            ("n N", "next or previous match"),
            ("esc", "end the search"),
        ],
    ),
    (
        Some(Tab::Money),
        ("定期・予算", "EVERY MONTH AND BUDGETS"),
        &[
            ("a", "add one that comes every month"),
            ("e enter", "change it"),
            ("dd", "stop it, or remove the budget"),
            ("u", "undo"),
            ("esc", "close"),
        ],
    ),
    (
        Some(Tab::Money),
        ("貯金", "SAVINGS"),
        &[
            ("a", "add a goal"),
            ("enter +", "put money aside for it"),
            ("-", "take some back"),
            ("e", "change its name or target"),
            ("dd", "remove it"),
            ("u", "undo"),
        ],
    ),
    (
        Some(Tab::Notes),
        ("筆記", "LIST OF NOTES"),
        &[
            ("j k gg G", "move, which shows the note"),
            ("l enter", "go to the text, or open a folder"),
            ("h", "close the folder, or go up to it"),
            ("a A", "new note, new folder"),
            ("r", "rename or move the note"),
            ("e", "write at the end of the note"),
            ("dd", "delete the note"),
            ("u", "bring the note back"),
            ("t", "today's note"),
            ("w", "the review of last week"),
            ("/ n N", "search names and text"),
        ],
    ),
    (
        Some(Tab::Notes),
        ("本文", "TEXT OF A NOTE"),
        &[
            ("i a o", "insert; also I A O"),
            ("esc", "back to moving, and save"),
            ("w b e", "by word; also 0 ^ $"),
            ("d c y", "delete, change or copy"),
            ("dd x p", "delete a line or letter, paste"),
            ("v V", "select letters or lines"),
            ("u ctrl-r", "undo, redo"),
            ("gJ", "join lines"),
            ("space", "check a [ ] box; or click it"),
            ("enter", "follow the [[link]]; or click twice"),
            ("/ n N", "search in the note"),
        ],
    ),
    (
        Some(Tab::Notes),
        ("入力", "WHILE TYPING A NOTE"),
        &[
            ("[[", "link to a note"),
            ("#", "tag"),
            ("/", "insert, at the start of a line"),
            ("↑ ↓", "move in the suggestions"),
            ("enter", "choose; also tab, or a click"),
            ("ctrl-e", "close the suggestions"),
            ("enter", "next list item or table row"),
            ("tab", "next table cell, or an inner list"),
            ("shift-tab", "the other way"),
        ],
    ),
    (
        Some(Tab::Notes),
        ("この日", "THIS DAY, NEXT TO ITS NOTE"),
        &[
            ("j k", "move in the habits and entries"),
            ("space", "mark or unmark the habit"),
            ("enter", "show it on its own screen"),
        ],
    ),
    (
        Some(Tab::Notes),
        ("この週", "THIS WEEK, NEXT TO ITS REVIEW"),
        &[
            ("j k", "move in the habits, money and notes"),
            ("enter", "show it on its own screen"),
            ("a", "write all of it into the note"),
        ],
    ),
    (
        Some(Tab::Graph),
        ("図", "GRAPH"),
        &[
            ("h j k l", "closest note that way"),
            ("enter", "open the note"),
            ("f", "one folder, the next one, or all"),
            ("+ -", "zoom"),
            ("/ n N", "search names"),
        ],
    ),
    (
        Some(Tab::Kanban),
        ("看板", "KANBAN"),
        &[
            ("h l 0 $", "other columns; also J K"),
            ("j k gg G", "move in the column"),
            ("p n", "previous or next board"),
            ("{ }", "previous or next workspace"),
            ("a A", "new card, new column"),
            ("enter e", "open the card, write in it"),
            ("r", "change the title"),
            ("< >", "move the card a column over"),
            ("m", "pick it up; h j k l, then enter"),
            ("drag", "move the card with the mouse"),
            ("dd", "delete the card"),
            ("u", "undo the last change, or redo it"),
            ("b", "arrange workspaces, boards, columns"),
        ],
    ),
    (
        Some(Tab::Kanban),
        ("整理", "WORKSPACES, BOARDS, COLUMNS"),
        &[
            ("a", "add one after this"),
            ("A", "add a board or column inside"),
            ("r e", "rename"),
            ("< >", "move up or down"),
            ("dd", "remove"),
            ("enter", "show it"),
            ("u", "undo"),
        ],
    ),
    (
        Some(Tab::Stats),
        ("統計", "STATS"),
        &[
            ("{ }", "previous or next year; also h l"),
            ("j k", "one habit, or all; also tab"),
            ("t", "this year"),
        ],
    ),
    (
        Some(Tab::Settings),
        ("設定", "SETTINGS"),
        &[
            ("j k gg G", "move in the panel"),
            ("e enter", "change the setting"),
            ("a", "add a habit, or a palette"),
            ("dd", "remove the habit, not its days"),
            ("u", "undo the last change"),
            ("E", "open its file in $EDITOR"),
        ],
    ),
    (
        Some(Tab::Sync),
        ("同期", "SYNC"),
        &[
            ("s", "sync now"),
            ("e", "address of the repository"),
            ("j k", "move in the changes"),
        ],
    ),
];

/// Room for the keys, and for a whole line with the gap after it.
const KEY_WIDTH: usize = 10;
const COLUMN_WIDTH: u16 = 46;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    clear(frame, app, area);
    let inner = panel(frame, app, Some(("操作", "KEYS")), true, area);
    let rank = |tab: Option<Tab>| match tab {
        Some(tab) if tab == app.tab => 0,
        None => 1,
        _ => 2,
    };
    let mut sections = SECTIONS;
    sections.sort_by_key(|(tab, ..)| rank(*tab));

    let columns = usize::from(inner.width / COLUMN_WIDTH).max(1);
    // Title, keys and an empty line.
    let heights: Vec<_> = sections.iter().map(|(.., keys)| keys.len() + 2).collect();
    let height = column_height(&heights, columns);
    let last = (height - 1).saturating_sub(usize::from(inner.height));
    let scroll = app.offset("help").min(last);
    app.set_offset("help", scroll);

    let width = inner.width / columns as u16;
    let (mut column, mut top) = (0, 0);
    for ((_, (ja, en), keys), length) in sections.into_iter().zip(heights) {
        if top + length > height {
            (column, top) = (column + 1, 0);
        }
        let title = Line::from(format!("{ja} {en}").fg(theme.accent).bold());
        let keys = keys.iter().map(|(key, meaning)| {
            let gap = KEY_WIDTH.saturating_sub(Span::from(*key).width());
            Line::from(vec![
                (*key).into(),
                " ".repeat(gap).into(),
                meaning.fg(theme.muted),
            ])
        });
        for (row, line) in (top..).zip(std::iter::once(title).chain(keys)) {
            let Some(y) = row.checked_sub(scroll) else {
                continue;
            };
            if y < usize::from(inner.height) {
                let line_area = Rect {
                    x: inner.x + column * width,
                    y: inner.y + y as u16,
                    width: width.saturating_sub(1),
                    height: 1,
                };
                frame.render_widget(line, line_area.intersection(inner));
            }
        }
        top += length;
    }
}

/// The least height at which the sections, in order and in one piece each, fit
/// in the columns.
fn column_height(sections: &[usize], columns: usize) -> usize {
    let fits = |height: usize| {
        let (mut used, mut top) = (1, 0);
        for section in sections {
            if top + section > height {
                (used, top) = (used + 1, 0);
            }
            top += section;
        }
        used <= columns
    };
    let least = sections.iter().copied().max().unwrap_or(1);
    let mut heights = least..=sections.iter().sum();
    heights.find(|&height| fits(height)).unwrap_or(least)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_share_the_columns() {
        assert_eq!(column_height(&[3, 4, 5], 1), 12);
        assert_eq!(column_height(&[3, 4, 5], 2), 7);
        assert_eq!(column_height(&[3, 4, 5], 9), 5);
    }

    #[test]
    fn every_line_fits_its_column() {
        for (_, _, keys) in SECTIONS {
            for (key, meaning) in keys {
                let (key, meaning) = (Span::from(*key).width(), Span::from(*meaning).width());
                assert!(key < KEY_WIDTH && KEY_WIDTH + meaning < COLUMN_WIDTH as usize);
            }
        }
    }
}
