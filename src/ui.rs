//! Draws the app: the header, the tabs, the screen and the last line.

mod boot;
mod finder;
mod graph;
mod habits;
mod help;
mod hints;
mod kanban;
mod money;
mod months;
mod notes;
mod settings;
mod setup;
mod stats;
mod sync;
mod widgets;

use jiff::civil::Date;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType};

use crate::app::mouse::Click;
use crate::app::{App, Tab};

/// Sunday first, as in the grids.
const WEEKDAYS: [&str; 7] = ["日", "月", "火", "水", "木", "金", "土"];

pub fn draw(frame: &mut Frame, app: &App) {
    let theme = &app.config.theme;
    frame.render_widget(
        Block::new().style(Style::new().fg(theme.text).bg(theme.background)),
        frame.area(),
    );
    app.forget_hits();
    if app.booting {
        return boot::draw(frame, app);
    }
    if let Some(setup) = &app.setup {
        return setup::draw(frame, app, setup);
    }

    let [header, tabs, body, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    draw_header(frame, app, header);
    draw_tabs(frame, app, tabs);
    draw_body(frame, app, body);
    hints::draw(frame, app, footer);
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let accent = app.config.theme.accent;
    let block = Block::bordered()
        .border_type(BorderType::Thick)
        .border_style(accent);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Line::from(" イポー // IPOH").fg(accent).bold(), inner);
    frame.render_widget(
        Line::from(format!("{} ", date_label(app.today)))
            .fg(accent)
            .right_aligned(),
        inner,
    );
}

/// Drops the English labels when the terminal is too narrow for both.
fn draw_tabs(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.config.theme;
    let labels = |english: bool| {
        Tab::ALL.map(|tab| match tab.labels() {
            (ja, en) if english => Span::from(format!(" {ja} {en} ")),
            (ja, _) => Span::from(format!(" {ja} ")),
        })
    };
    let mut spans = labels(true);
    if spans.iter().map(Span::width).sum::<usize>() > usize::from(area.width) {
        spans = labels(false);
    }
    let mut x = area.x;
    for (tab, span) in Tab::ALL.into_iter().zip(spans) {
        let tab_area = Rect {
            x,
            width: span.width() as u16,
            ..area
        };
        x = tab_area.right();
        let tab_area = tab_area.intersection(area);
        let span = if tab == app.tab {
            span.fg(theme.background).bg(theme.accent).bold()
        } else {
            span.fg(theme.accent)
        };
        frame.render_widget(span, tab_area);
        app.on_click(tab_area, Click::Tab(tab));
    }
}

fn draw_body(frame: &mut Frame, app: &App, area: Rect) {
    let draw_screen = match app.tab {
        Tab::Habits => habits::draw,
        Tab::Money => money::draw,
        Tab::Notes => notes::draw,
        Tab::Graph => graph::draw,
        Tab::Kanban => kanban::draw,
        Tab::Stats => stats::draw,
        Tab::Settings => settings::draw,
        Tab::Sync => sync::draw,
    };
    draw_screen(frame, app, area);
    if let Some(finder) = &app.finder {
        app.forget_hits();
        finder::draw(frame, app, finder, area);
    }
    if app.help {
        // Nothing behind it can be clicked.
        app.forget_hits();
        help::draw(frame, app, area);
    }
}

fn date_label(date: Date) -> String {
    let weekday = WEEKDAYS[date.weekday().to_sunday_zero_offset() as usize];
    format!("{} {weekday}", date.strftime("%Y.%m.%d"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{app as test_app, type_keys};
    use crate::files::tests::TempDir;
    use crate::money::tests::{add, entry};
    use jiff::civil::date;
    use ratatui::{Terminal, backend::TestBackend};

    fn app(name: &str) -> (App, TempDir) {
        let dir = TempDir::new(name);
        (test_app(&dir), dir)
    }

    fn render_app(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal.backend().to_string()
    }

    fn render(width: u16, height: u16) -> String {
        render_app(&app(&format!("ui-{width}x{height}")).0, width, height)
    }

    #[test]
    fn date_has_a_kanji_weekday() {
        assert_eq!(date_label(date(2026, 12, 30)), "2026.12.30 水");
        assert_eq!(date_label(date(2027, 1, 3)), "2027.01.03 日");
    }

    #[test]
    fn wide_terminal_shows_both_languages() {
        let screen = render(120, 30);
        assert!(screen.contains("HABITS") && screen.contains("SYNC"));
    }

    #[test]
    fn narrow_terminal_still_fits_every_tab() {
        let screen = render(80, 24);
        assert!(!screen.contains("SYNC"));
        assert!(screen.contains('同'));
    }

    #[test]
    fn tiny_terminal_does_not_panic() {
        render(1, 1);
        render(10, 4);
    }

    #[test]
    fn every_size_draws() {
        let (mut app, dir) = app("sizes");
        // Saving a budget loads the config again.
        dir.write("config.toml", &format!("data_dir = {:?}\n", dir.0));
        app.ledger
            .apply(&add(entry(app.today, -450, "food", "コーヒー")))
            .unwrap();
        let text = "# 題\n[[a|リンク]] and a long line that wraps #tag\n- [x] done\n> quote\n```rust\nfn a() {}\n```\n|a|b|\n|-|-|\n|日本|c|\n---\n\nend";
        app.vault.create("日記/a", text).unwrap();
        for keys in [
            "1gt",
            "2gt",
            "3gt",
            "4gt",
            "+",
            "3gtjl",
            "Vj",
            "\x1bA",
            " [[",
            "\x1bo/",
            "ta\n長い\t",
            "\x1b2gtsatrip\n900\n\n5\n",
            "\x1b",
            "2gtra5\tfun\n",
            "e",
            "\x1b\x1bb\n9\n",
            "\x1ba",
            "\x1b?j",
            "\x1b3gtt",
            "\x1bJJ",
            "Kw",
            "JJ",
            "5gt",
            "aA card with a long title 長い題\n",
            "m",
            "l",
            "\n\n",
            "Gotext\n- [ ] box",
            "\x1b\x1bb",
            "ddAnew\n",
            "\x1b",
            "6gt",
            "j",
            "7gt",
            "\te",
            "\x1b8gt",
            "\x10",
            "e",
            "zzz\x1b",
            "e",
        ] {
            type_keys(&mut app, keys);
            assert_eq!(app.config.data_dir, dir.0);
            for width in (1..130).step_by(6) {
                for height in 1..36 {
                    render_app(&app, width, height);
                }
            }
        }
    }

    #[test]
    fn the_welcome_draws_at_every_size() {
        let dir = TempDir::new("setup-ui");
        let mut app = test_app(&dir);
        app.offer_setup();
        assert!(render_app(&app, 80, 24).contains("Skip"));
        for keys in ["j", "k\n", "a", "\x1b\t", "\t"] {
            type_keys(&mut app, keys);
            for width in (1..190).step_by(6) {
                for height in 1..50 {
                    render_app(&app, width, height);
                }
            }
        }
        let screen = render_app(&app, 183, 47);
        for text in ["PALETTE", "€842.50", "exercise", "⏎ finish"] {
            assert!(screen.contains(text), "{text}\n{screen}");
        }
        assert!(!render_app(&app, 60, 24).contains("CURRENCY"));
    }

    #[test]
    fn money_shows_months_and_a_chart() {
        let (mut app, _dir) = app("money-chart");
        type_keys(&mut app, "2gt");
        assert!(render_app(&app, 80, 24).contains("nothing spent"));
        for (day, cents) in [(2, -45_000), (10, -9_000), (10, 160_000)] {
            let entry = entry(date(2026, 12, day), cents, "rent", "");
            app.ledger.apply(&add(entry)).unwrap();
        }
        for (width, height) in [(80, 24), (60, 40), (183, 47)] {
            let screen = render_app(&app, width, height);
            for text in ["TOTAL SPENT", "600", "300", "12月", "▶ n"] {
                assert!(screen.contains(text), "{text}\n{screen}");
            }
        }
    }

    #[test]
    fn categories_keep_their_bars_next_to_savings() {
        let (mut app, _dir) = app("money-savings");
        type_keys(&mut app, "2gt");
        for (category, limit) in [("food", 30_000), ("fun", 6_000), ("bills", 7_000)] {
            let entry = entry(date(2026, 12, 2), -5_000, category, "");
            app.ledger.apply(&add(entry)).unwrap();
            app.config.budgets.insert(category.to_string(), limit);
        }
        type_keys(&mut app, "satrip\n2000\n\n500\nabike\n300\n\x1b");
        for (height, goal) in [(32, "25% · 1,500.00 to go"), (36, "25% · 1,500.00 to go")] {
            let screen = render_app(&app, 120, height);
            for text in [
                "250.00 left",
                "10.00 left",
                "20.00 left",
                "trip",
                goal,
                "bike",
            ] {
                assert!(screen.contains(text), "{height} {text}\n{screen}");
            }
        }
        assert!(render_app(&app, 120, 36).contains("s savings"));
    }

    #[test]
    fn the_sync_screen_draws_at_every_size() {
        let dir = TempDir::new("sync-ui");
        let mut app = test_app(&dir);
        type_keys(&mut app, "8gt");
        assert!(render_app(&app, 80, 24).contains("SET UP"));
        type_keys(&mut app, "e/nowhere.git\n");
        dir.write("notes/new.md", "one\n\ttwo\n");
        type_keys(&mut app, "8gt");
        for width in (1..130).step_by(6) {
            for height in 1..36 {
                render_app(&app, width, height);
            }
        }
        let screen = render_app(&app, 80, 24);
        for text in ["/nowhere.git", "A notes/new.md", "+one"] {
            assert!(screen.contains(text), "{screen}");
        }
    }

    #[test]
    fn the_boot_screen_draws_at_every_size() {
        let dir = TempDir::new("boot");
        let mut app = test_app(&dir);
        app.booting = true;
        for width in 1..90 {
            for height in 1..30 {
                render_app(&app, width, height);
            }
        }
        assert!(render_app(&app, 80, 24).contains("[ OK ]"));
    }

    #[test]
    fn all_grids_fit_a_small_terminal() {
        let screen = render(80, 24);
        for name in ["exercise", "reading", "meditation"] {
            assert!(screen.contains(name));
        }
        // 31 December 2026 is a Thursday, in the last week with days.
        assert!(screen.contains("27 28 29[30]31"), "{screen}");
        assert!(screen.contains("streak 0"));
    }

    #[test]
    fn the_selected_habit_scrolls_into_view() {
        let (mut app, _dir) = app("scroll");
        assert!(!render_app(&app, 40, 20).contains("meditation"));
        app.habit = 2;
        assert!(render_app(&app, 40, 20).contains("meditation"));
    }
}
