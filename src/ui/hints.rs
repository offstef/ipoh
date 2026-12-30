//! The last line: key hints, a message or a question, and the unfinished command.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::widgets::draw_input;
use crate::app::money::lists::ListKind;
use crate::app::mouse::Click;
use crate::app::notes::Pane;
use crate::app::prompt::PromptKind;
use crate::app::settings::{COLOR_PANEL, Setting};
use crate::app::setup::{HABITS, PALETTE, Setup};
use crate::app::{App, Tab};
use crate::editor::{Editor, Mode};

/// Key, what it does, and the keys a click on it presses.
type Hint = (&'static str, &'static str, &'static str);
const PANEL_HINT: Hint = ("tab", "panel", "\t");
const HABIT_HINTS: [Hint; 4] = [
    ("space", "done", " "),
    ("hjkl", "move", ""),
    PANEL_HINT,
    ("p n", "month", ""),
];
const MATCH_HINTS: [Hint; 4] = [
    ("n", "next match", "n"),
    ("N", "match before", "N"),
    ("esc", "end search", "\x1b"),
    ("e", "edit", "e"),
];
const MONEY_HINTS: [Hint; 9] = [
    ("a", "add", "a"),
    ("e", "edit", "e"),
    ("dd", "delete", "dd"),
    ("u", "undo", "u"),
    ("r", "monthly", "r"),
    ("b", "budgets", "b"),
    ("s", "savings", "s"),
    ("/", "search", "/"),
    ("p n", "month", ""),
];
const RECURRING_HINTS: [Hint; 5] = [
    ("a", "add", "a"),
    ("e", "edit", "e"),
    ("dd", "stop", "dd"),
    ("u", "undo", "u"),
    ("esc", "close", "\x1b"),
];
const BUDGET_HINTS: [Hint; 4] = [
    ("e", "change", "e"),
    ("dd", "remove", "dd"),
    ("u", "undo", "u"),
    ("esc", "close", "\x1b"),
];
const GOAL_HINTS: [Hint; 7] = [
    ("⏎", "put aside", "\n"),
    ("-", "take back", "-"),
    ("a", "new goal", "a"),
    ("e", "change", "e"),
    ("dd", "remove", "dd"),
    ("u", "undo", "u"),
    ("esc", "close", "\x1b"),
];
const TREE_HINTS: [Hint; 8] = [
    ("a", "new", "a"),
    ("A", "folder", "A"),
    ("dd", "delete", "dd"),
    PANEL_HINT,
    ("/", "search", "/"),
    ("r", "rename", "r"),
    ("t", "today", "t"),
    ("w", "last week", "w"),
];
const TEXT_HINTS: [Hint; 4] = [
    ("i", "insert", "i"),
    ("⏎", "follow link", "\n"),
    ("space", "check", " "),
    PANEL_HINT,
];
const BACKLINK_HINTS: [Hint; 2] = [("⏎", "open", "\n"), PANEL_HINT];
const DAY_HINTS: [Hint; 4] = [
    ("space", "done", " "),
    ("⏎", "go there", "\n"),
    ("jk", "move", ""),
    PANEL_HINT,
];
const WEEK_HINTS: [Hint; 4] = [
    ("⏎", "go there", "\n"),
    ("a", "write into the note", "a"),
    ("jk", "move", ""),
    PANEL_HINT,
];
const INSERT_HINTS: [Hint; 4] = [
    ("esc", "back", "\x1b"),
    ("[[", "link", ""),
    ("#", "tag", ""),
    ("/", "insert", ""),
];
const SUGGESTION_HINTS: [Hint; 4] = [
    ("⏎", "choose", "\n"),
    ("↑↓", "move", ""),
    ("ctrl-e", "close", ""),
    ("esc", "back", "\x1b"),
];
const GRAPH_HINTS: [Hint; 6] = [
    ("⏎", "open", "\n"),
    ("hjkl", "move", ""),
    ("f", "folder", "f"),
    ("+", "zoom in", "+"),
    ("-", "zoom out", "-"),
    ("/", "search", "/"),
];
const KANBAN_HINTS: [Hint; 8] = [
    ("a", "add", "a"),
    ("⏎", "open", "\n"),
    ("<", "left", "<"),
    (">", "right", ">"),
    ("m", "pick up", "m"),
    ("b", "arrange", "b"),
    ("dd", "delete", "dd"),
    ("u", "undo", "u"),
];
const CARRY_HINTS: [Hint; 3] = [
    ("hjkl", "move", ""),
    ("⏎", "put down", "\n"),
    ("esc", "put back", "\x1b"),
];
const CARD_HINTS: [Hint; 4] = [
    ("i", "insert", "i"),
    ("space", "check", " "),
    ("dd", "delete line", "dd"),
    ("esc", "save and close", "\x1b"),
];
const TYPING_HINTS: [Hint; 1] = [("esc", "back", "\x1b")];
const ARRANGE_HINTS: [Hint; 9] = [
    ("⏎", "show", "\n"),
    ("a", "add", "a"),
    ("A", "add inside", "A"),
    ("r", "rename", "r"),
    ("<", "up", "<"),
    (">", "down", ">"),
    ("dd", "remove", "dd"),
    ("u", "undo", "u"),
    ("esc", "close", "\x1b"),
];
const STATS_HINTS: [Hint; 3] = [
    ("{", "last year", "{"),
    ("}", "next year", "}"),
    ("tab", "habit", "\t"),
];
const SYNC_HINTS: [Hint; 3] = [
    ("s", "sync", "s"),
    ("e", "remote", "e"),
    ("jk", "changes", ""),
];
const SETTINGS_HINTS: [Hint; 5] = [
    ("e", "change", "e"),
    ("a", "add habit", "a"),
    ("dd", "remove habit", "dd"),
    ("E", "edit file", "E"),
    PANEL_HINT,
];
const COLOR_HINTS: [Hint; 5] = [
    ("e", "change", "e"),
    ("a", "new palette", "a"),
    ("u", "undo", "u"),
    ("E", "edit file", "E"),
    PANEL_HINT,
];
const PICKER_HINTS: [Hint; 5] = [
    ("jk", "preview", ""),
    ("⏎", "keep", "\n"),
    ("a", "new from this", "a"),
    ("dd", "delete", "dd"),
    ("esc", "cancel", "\x1b"),
];
const FORM_HINTS: [Hint; 3] = [
    ("tab", "next", "\t"),
    ("⏎", "save", "\n"),
    ("esc", "back", "\x1b"),
];
const START_HINTS: [Hint; 4] = [
    ("jk", "move", ""),
    ("⏎", "choose", "\n"),
    ("s", "skip", "s"),
    ("q", "quit", "q"),
];
const SETUP_HABIT_HINTS: [Hint; 6] = [
    ("space", "choose", " "),
    ("a", "add your own", "a"),
    ("⏎", "next", "\n"),
    PANEL_HINT,
    ("esc", "back", "\x1b"),
    ("s", "skip", "s"),
];
const SETUP_CURRENCY_HINTS: [Hint; 6] = [
    ("jk", "choose", ""),
    ("a", "another one", "a"),
    ("⏎", "next", "\n"),
    PANEL_HINT,
    ("esc", "back", "\x1b"),
    ("s", "skip", "s"),
];
const SETUP_PALETTE_HINTS: [Hint; 5] = [
    ("jk", "choose", ""),
    ("⏎", "finish", "\n"),
    PANEL_HINT,
    ("esc", "back", "\x1b"),
    ("s", "skip", "s"),
];
const FINDER_HINTS: [Hint; 3] = [
    ("⏎", "go there", "\n"),
    ("↑↓", "move", ""),
    ("esc", "close", "\x1b"),
];
const FIRST_HINTS: [Hint; 3] = [
    ("shift+hl", "screen", "L"),
    ("?", "keys", "?"),
    ("ctrl-p", "find", "\x10"),
];
const HELP_HINTS: [Hint; 2] = [("jk", "scroll", ""), ("esc", "close", "\x1b")];
const QUIT_HINT: [Hint; 1] = [("q", "quit", "q")];

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    // The unfinished command goes on the right, as in Vim.
    let pending = Line::from(format!("{} ", pending_label(app)));
    let [hints, command] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(pending.width() as u16),
    ])
    .areas(area);
    if let Some(prompt) = &app.prompt {
        let label = Line::from(prompt_label(app, &prompt.kind)).fg(theme.accent);
        let [question, text] = Layout::horizontal([
            Constraint::Length(label.width() as u16),
            Constraint::Fill(1),
        ])
        .areas(hints);
        frame.render_widget(label, question);
        draw_input(frame, &prompt.input, true, text);
    } else {
        draw_hints(frame, app, hints);
    }
    frame.render_widget(pending.fg(theme.accent), command);
}

/// The unfinished command or the mode of the editor.
fn pending_label(app: &App) -> String {
    let pending = app.keys.pending();
    if app.tab == Tab::Kanban && pending.is_empty() {
        let editor = app.kanban.open.as_ref().map(|open| &open.editor);
        return editor.map_or(String::new(), editor_label);
    }
    if app.tab != Tab::Notes || app.notes.pane != Pane::Text || !pending.is_empty() {
        return pending;
    }
    match &app.notes.open {
        Some(open) => editor_label(&open.editor),
        None => String::new(),
    }
}

fn editor_label(editor: &Editor) -> String {
    match editor.mode {
        _ if editor.is_pending() => editor.pending(),
        Mode::Normal => String::new(),
        Mode::Insert => "INSERT".to_string(),
        Mode::Visual { .. } => "VISUAL".to_string(),
    }
}

fn prompt_label(app: &App, kind: &PromptKind) -> String {
    match kind {
        PromptKind::Search => " /".to_string(),
        PromptKind::Remote => " git remote: ".to_string(),
        PromptKind::NewCurrency => " currency, as shown before amounts: ".to_string(),
        PromptKind::NewPalette(_) => " name of the new palette: ".to_string(),
        PromptKind::NewNote => " new note: ".to_string(),
        PromptKind::NewFolder => " new folder: ".to_string(),
        PromptKind::Rename(_) => " rename: ".to_string(),
        PromptKind::Kanban(question) => app.question_text(*question),
        PromptKind::Budget(category) => format!(" {category} per month (empty for none): "),
        PromptKind::GoalName(None) => " save up for: ".to_string(),
        PromptKind::GoalName(Some(name)) => format!(" rename {name}: "),
        PromptKind::GoalTarget(_, name) => format!(" how much for {name}: "),
        PromptKind::PutAside(goal) => format!(" put aside for {goal}: "),
        PromptKind::TakeBack(goal) => format!(" take back from {goal}: "),
        PromptKind::Setting(Setting::Categories) => " categories, with commas: ".to_string(),
        PromptKind::Setting(setting) => format!(" {}: ", setting.key()),
        PromptKind::HabitName(Some(index)) => {
            let habit = app.config.habits.get(*index);
            format!(" rename {}: ", habit.map_or("", |habit| &habit.name))
        }
        PromptKind::HabitName(None) => " new habit: ".to_string(),
        PromptKind::HabitJa(_, name) => format!(" Japanese for {name} (optional): "),
        PromptKind::HabitGoal(_, name, _) => {
            format!(" days a week for {name} (1 to 7, empty for every day): ")
        }
    }
}

fn setup_hints(setup: &Setup) -> &'static [Hint] {
    match setup.panel {
        _ if setup.is_syncing => &QUIT_HINT,
        None => &START_HINTS,
        Some(HABITS) => &SETUP_HABIT_HINTS,
        Some(PALETTE) => &SETUP_PALETTE_HINTS,
        Some(_) => &SETUP_CURRENCY_HINTS,
    }
}

/// The message, or else as many key hints as fit.
fn draw_hints(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    if let Some(message) = &app.message {
        let line = Line::from(format!(" {message}")).fg(theme.accent);
        return frame.render_widget(line, area);
    }
    let screen: &[Hint] = match app.tab {
        _ if let Some(setup) = &app.setup => setup_hints(setup),
        _ if app.help => &HELP_HINTS,
        _ if app.finder.is_some() => &FINDER_HINTS,
        _ if app.picker.is_some() => &PICKER_HINTS,
        _ if app.form.is_some() => &FORM_HINTS,
        _ if let Some(list) = app.money.list => match list.kind {
            ListKind::Recurring => &RECURRING_HINTS,
            ListKind::Budgets => &BUDGET_HINTS,
            ListKind::Goals => &GOAL_HINTS,
        },
        Tab::Habits => &HABIT_HINTS,
        Tab::Money if !app.money.search.is_empty() => &MATCH_HINTS,
        Tab::Money => &MONEY_HINTS,
        Tab::Graph => &GRAPH_HINTS,
        Tab::Kanban if app.kanban.is_inserting() => &TYPING_HINTS,
        Tab::Kanban if app.kanban.open.is_some() => &CARD_HINTS,
        Tab::Kanban if app.kanban.arrange.is_some() => &ARRANGE_HINTS,
        Tab::Kanban if app.kanban.is_carrying() => &CARRY_HINTS,
        Tab::Kanban => &KANBAN_HINTS,
        Tab::Stats => &STATS_HINTS,
        Tab::Settings if app.settings.panel == COLOR_PANEL => &COLOR_HINTS,
        Tab::Settings => &SETTINGS_HINTS,
        Tab::Sync => &SYNC_HINTS,
        Tab::Notes => match app.notes.pane {
            Pane::Tree => &TREE_HINTS,
            Pane::Text if app.notes.suggestions.is_some() => &SUGGESTION_HINTS,
            Pane::Text if app.notes.is_inserting() => &INSERT_HINTS,
            Pane::Text => &TEXT_HINTS,
            Pane::Backlinks => &BACKLINK_HINTS,
            Pane::Day if app.review_week().is_some() => &WEEK_HINTS,
            Pane::Day => &DAY_HINTS,
        },
    };
    // First, so that it stays when the terminal is narrow.
    let is_over = app.setup.is_some()
        || app.help
        || app.finder.is_some()
        || app.picker.is_some()
        || app.form.is_some()
        || app.money.list.is_some()
        || app.tab == Tab::Kanban
            && (app.kanban.open.is_some()
                || app.kanban.arrange.is_some()
                || app.kanban.is_carrying());
    let (first, last): (&[Hint], &[Hint]) = if is_over || app.notes.is_inserting() {
        (&[], &[])
    } else {
        (&FIRST_HINTS, &QUIT_HINT)
    };
    let hints = first.iter().chain(screen).chain(last);
    let mut x = area.x + 1;
    for (index, (key, meaning, keys)) in hints.enumerate() {
        let separator = if index > 0 { " · " } else { "" };
        let hint = Span::from(format!("{separator}{key} {meaning}")).fg(theme.muted);
        let hint_area = Rect {
            x,
            width: hint.width() as u16,
            ..area
        };
        if hint_area.right() > area.right() {
            break;
        }
        frame.render_widget(hint, hint_area);
        if !keys.is_empty() {
            app.on_click(hint_area, Click::Keys(keys));
        }
        x = hint_area.right();
    }
}
