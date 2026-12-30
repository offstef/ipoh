//! Making the weekly review, and what the week was like next to it.

use std::collections::BTreeSet;
use std::fs;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use ratatui::crossterm::event::KeyCode;

use super::day::DayRow;
use super::{App, Tab};
use crate::keys::{Action, Command};
use crate::money::{display_amount, left_text};
use crate::notes::file_name;
use crate::review::{self, note_id, template, week_of};
use crate::sync::Repo;

/// A line of the panel, and what it leads to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WeekRow {
    Habit(usize),
    /// What was spent in the week.
    Spent,
    Category(String),
    /// The title of the notes.
    Notes,
    Note(String),
}

/// A line with its name and what is on the right.
pub struct WeekLine {
    pub row: WeekRow,
    pub name: String,
    pub value: String,
}

/// The heading of the first part that `a` puts into the note.
const FIRST_HEADING: &str = "## 習慣 Habits";

impl App {
    /// The first and last day of the week that the open note is about, up to
    /// today.
    pub fn review_week(&self) -> Option<(Date, Date)> {
        let start = week_of(&self.notes.open.as_ref()?.id)?;
        let end = start.saturating_add(6.days()).min(self.today);
        (start <= end).then_some((start, end))
    }

    /// Makes the review of each week that is over, once.
    pub(super) fn check_review(&mut self) {
        let last = review::last_week(self.today);
        // What another computer made may be on its way.
        if !self.config.weekly_review
            || self.reviewed == Some(last)
            || self.sync.is_running()
            || self.is_typing()
        {
            return;
        }
        self.reviewed = Some(last);
        match self.make_reviews() {
            Ok(true) => {
                let text = "the review of last week is in your notes · w opens it there";
                self.message.get_or_insert(text.to_string());
            }
            Ok(false) => {}
            Err(error) => self.message = Some(error),
        }
    }

    fn make_reviews(&mut self) -> Result<bool, String> {
        let folder = self.config.data_dir.clone();
        let done = review::read_done(&folder)?;
        let mut is_new = false;
        for start in review::open_weeks(&done, self.today) {
            let id = note_id(start);
            // It may be there on the disk only, from another program.
            let exists = self.config.notes_dir().join(format!("{id}.md")).exists();
            if !exists {
                if !self.has_happened(start, start.saturating_add(6.days())) {
                    continue;
                }
                self.vault.create(&id, &template(start))?;
                is_new = true;
            }
            review::add_done(&folder, start)?;
        }
        if is_new && let Some(open) = &self.notes.open {
            // The rows of the tree have moved.
            let id = open.id.clone();
            self.select_note(&id);
        }
        Ok(is_new)
    }

    /// Whether there is anything to look back on.
    fn has_happened(&self, start: Date, end: Date) -> bool {
        let mut habits = self.config.habits.iter();
        habits.any(|habit| self.habit_log.count(&habit.name, start, end) > 0)
            || self.entries_in(start, end).next().is_some()
            || !self.written_notes(start, end).is_empty()
    }

    fn entries_in(&self, start: Date, end: Date) -> impl Iterator<Item = &crate::money::Entry> {
        let mut months = vec![end];
        if start.first_of_month() != end.first_of_month() {
            months.push(start);
        }
        let entries = months
            .into_iter()
            .flat_map(|month| self.ledger.month(month));
        entries.filter(move |entry| (start..=end).contains(&entry.date))
    }

    /// Opens the review of the last week that is over, or makes it.
    pub(super) fn open_review(&mut self) {
        let start = review::last_week(self.today);
        let id = note_id(start);
        if self.vault.text(&id).is_none() {
            let made = self.vault.create(&id, &template(start));
            if let Err(error) = made.and_then(|()| review::add_done(&self.config.data_dir, start)) {
                self.message = Some(error);
                return;
            }
        }
        self.select_note(&id);
        self.notes.pane = super::notes::Pane::Text;
    }

    /// The notes that were written in a week: the journal by its dates, and the
    /// others by when they were synced, or by the time of the file before that.
    fn written_notes(&self, start: Date, end: Date) -> Vec<String> {
        let folder = self.config.notes_dir();
        let is_in_week = |day: Date| (start..=end).contains(&day);
        let day_of = |time: Timestamp| time.to_zoned_datetime(TimeZone::system()).date();
        let history = Repo::new(&self.config.data_dir).history("notes", start);
        let synced: BTreeSet<_> = history
            .iter()
            .flat_map(|history| {
                let commits = history.commits.iter();
                let commits = commits.filter(|(time, _)| is_in_week(day_of(*time)));
                commits.map(|(_, path)| path.as_str())
            })
            .collect();
        let is_written = |id: &str| {
            if let Ok(day) = file_name(id).parse::<Date>() {
                return is_in_week(day);
            }
            let path = format!("notes/{id}.md");
            if synced.contains(path.as_str()) {
                return true;
            }
            // A sync also changes the time of the files that it brings.
            let is_new = history
                .as_ref()
                .is_none_or(|it| it.unsynced.contains(&path));
            let time = || {
                fs::metadata(folder.join(format!("{id}.md")))
                    .ok()?
                    .modified()
                    .ok()
            };
            is_new
                && time()
                    .and_then(|time| Timestamp::try_from(time).ok())
                    .is_some_and(|time| is_in_week(day_of(time)))
        };
        let ids = self.vault.ids().filter(|id| week_of(id).is_none());
        ids.filter(|id| is_written(id)).map(String::from).collect()
    }

    /// Looks for the notes of the week when its review opens, since this is too
    /// slow for each drawing.
    pub(super) fn update_week(&mut self) {
        self.notes.written = match self.review_week() {
            Some((start, end)) => self.written_notes(start, end),
            None => Vec::new(),
        };
    }

    /// What the panel shows, in both parts of each line.
    pub fn week_lines(&self, start: Date, end: Date) -> Vec<WeekLine> {
        let line = |row, name: String, value| WeekLine { row, name, value };
        let habits = self.config.habits.iter().enumerate().map(|(index, habit)| {
            let done = self.habit_log.count(&habit.name, start, end);
            let goal = habit.weekly_goal().unwrap_or(7);
            let streak = self.habit_log.streak_text(habit, end);
            let value = format!("{done}/{goal} · 連続 {streak}");
            line(WeekRow::Habit(index), habit.label(), value)
        });
        let mut lines: Vec<_> = habits.collect();

        let spent = |category: Option<&str>, start: Date| -> i64 {
            let entries = self.entries_in(start, end);
            let entries = entries.filter(|entry| category.is_none_or(|it| it == entry.category));
            entries.map(|entry| -entry.cents.min(0)).sum()
        };
        let total = format!(
            "{}{}",
            self.config.currency,
            display_amount(spent(None, start))
        );
        lines.push(line(WeekRow::Spent, "支出 spent".to_string(), total));
        let mut names = self.known_categories();
        for name in self.config.budgets.keys() {
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        for name in names {
            let in_week = spent(Some(name), start);
            let limit = self.config.budgets.get(name).copied();
            if in_week == 0 && limit.is_none() {
                continue;
            }
            let mut value = display_amount(in_week);
            if let Some(limit) = limit {
                // Budgets are for a month, so this is how it was at that time.
                let in_month = spent(Some(name), end.first_of_month());
                value += &format!(" · {}", left_text(limit, in_month));
            }
            lines.push(line(
                WeekRow::Category(name.to_string()),
                name.to_string(),
                value,
            ));
        }

        let notes = &self.notes.written;
        let count = notes.len().to_string();
        lines.push(line(WeekRow::Notes, "筆記 notes".to_string(), count));
        lines.extend(notes.iter().map(|id| {
            line(
                WeekRow::Note(id.clone()),
                file_name(id).to_string(),
                String::new(),
            )
        }));
        lines
    }

    pub(super) fn on_week_command(&mut self, (start, end): (Date, Date), command: Command) {
        let lines = self.week_lines(start, end);
        if let Some(row) = command.move_in_list(self.notes.day_row, lines.len()) {
            self.notes.day_row = row;
            return;
        }
        match command.action {
            Action::Open | Action::Edit => {
                if let Some(line) = lines.get(self.notes.day_row) {
                    self.open_week_row(end, line.row.clone());
                }
            }
            Action::Add => self.write_week(&lines, end),
            _ => {}
        }
    }

    fn open_week_row(&mut self, end: Date, row: WeekRow) {
        match row {
            WeekRow::Habit(habit) => {
                self.show_tab(Tab::Habits);
                (self.habit, self.selected) = (habit, end);
            }
            WeekRow::Spent | WeekRow::Category(_) => {
                self.show_tab(Tab::Money);
                self.show_entry(end, DayRow::Spent);
            }
            WeekRow::Notes => {}
            WeekRow::Note(id) => {
                self.notes.pane = super::notes::Pane::Text;
                self.select_note(&id);
            }
        }
    }

    pub(super) fn click_week_row(&mut self, week: (Date, Date), row: usize, was_selected: bool) {
        self.notes.day_row = row;
        if was_selected {
            self.on_week_command(week, Action::Open.into());
        }
    }

    /// Puts the lines at the end of the note, to keep them as they are now.
    fn write_week(&mut self, lines: &[WeekLine], end: Date) {
        let Some(open) = &self.notes.open else {
            return;
        };
        if open.editor.text().contains(FIRST_HEADING) {
            self.message = Some("these are in the note already".to_string());
            return;
        }
        let mut text = format!("\n{FIRST_HEADING}\n");
        let month = end.strftime("%B");
        for line in lines {
            let WeekLine { row, name, value } = line;
            text += &match row {
                WeekRow::Habit(_) => format!("- {name}: {}\n", value.replace("連続", "streak")),
                WeekRow::Spent => format!("\n## 家計 Money\n- **{name}: {value}**\n"),
                WeekRow::Category(name) if self.config.budgets.contains_key(name) => {
                    format!("- {name}: {value} in {month}\n")
                }
                WeekRow::Category(_) => format!("- {name}: {value}\n"),
                WeekRow::Notes => "\n## 筆記 Notes\n".to_string(),
                WeekRow::Note(id) => {
                    let is_found = self.vault.resolve(name, &open.id).as_ref() == Some(id);
                    format!("- [[{}]]\n", if is_found { name } else { id })
                }
            };
        }
        if let Some(open) = &mut self.notes.open {
            open.editor.start_at_end();
            open.editor.paste_text(text.trim_end());
            open.editor.press(KeyCode::Esc.into());
        }
        if self.save_note() {
            self.message = Some("added to the note".to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::app::notes::Pane;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;
    use crate::money::tests::{add, entry};
    use crate::sync::tests::{bare, identify};
    use jiff::civil::date;

    const NOTE: &str = "notes/reviews/week 2026-12-20.md";

    /// Sets when a file was last changed.
    fn touch(dir: &TempDir, name: &str, day: Date) {
        let time = day
            .at(12, 0, 0, 0)
            .to_zoned_datetime(TimeZone::system())
            .unwrap();
        let seconds = time.timestamp().as_second() as u64;
        let file = File::options().write(true).open(dir.0.join(name)).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    fn week_app(dir: &TempDir) -> App {
        for (name, day) in [
            ("notes/study/cpu.md", 22),
            ("notes/old.md", 12),
            ("notes/new.md", 28),
            ("notes/journal/2026-12-21.md", 29),
        ] {
            dir.write(name, "x\n");
            touch(dir, name, date(2026, 12, day));
        }
        let mut app = app(dir);
        for day in [19, 20, 21, 25, 26, 27] {
            let day = date(2026, 12, day);
            app.habit_log.set("reading", day, true).unwrap();
        }
        for (day, cents, category) in [
            (3, -30_000, "food"),
            (20, -5_000, "food"),
            (26, -2_050, "fun"),
            (26, 90_000, "income"),
            (27, -4_000, "food"),
        ] {
            let entry = entry(date(2026, 12, day), cents, category, "");
            app.ledger.apply(&add(entry)).unwrap();
        }
        app.config.budgets.insert("food".to_string(), 40_000);
        app
    }

    fn lines(app: &App) -> Vec<String> {
        let (start, end) = app.review_week().unwrap();
        let lines = app.week_lines(start, end).into_iter();
        lines
            .map(|line| format!("{} {}", line.name, line.value))
            .collect()
    }

    #[test]
    fn the_week_is_next_to_its_note() {
        let dir = TempDir::new("review");
        let mut app = week_app(&dir);
        app.check_review();
        assert!(app.message.as_deref().unwrap().contains("review"));
        assert_eq!(dir.read(NOTE), template(date(2026, 12, 20)));
        press(&mut app, "3gtw");
        let shown = [
            "運動 exercise 0/7 · 連続 0",
            "読書 reading 4/7 · 連続 2",
            "瞑想 meditation 0/7 · 連続 0",
            "支出 spent €70.50",
            "food 50.00 · 50.00 left",
            "fun 20.50",
            "筆記 notes 2",
            "2026-12-21 ",
            "cpu ",
        ];
        assert_eq!(lines(&app), shown);

        // The panel comes after the backlinks, and adds to what was typed.
        type_keys(&mut app, "2jofine\x1b");
        press(&mut app, "JJa");
        assert_eq!(app.notes.pane, Pane::Day);
        let text = dir.read(NOTE);
        assert!(
            text.starts_with("# 週報 Week of 2026-12-20\n\n## 良かった事 What went well\nfine\n"),
            "{text}"
        );
        assert!(
            text.ends_with(
                "\n## 習慣 Habits\n- 運動 exercise: 0/7 · streak 0\n- 読書 reading: 4/7 · streak 2\n\
                 - 瞑想 meditation: 0/7 · streak 0\n\n## 家計 Money\n- **支出 spent: €70.50**\n\
                 - food: 50.00 · 50.00 left in December\n- fun: 20.50\n\n\
                 ## 筆記 Notes\n- [[2026-12-21]]\n- [[cpu]]\n"
            ),
            "{text}"
        );
        press(&mut app, "a");
        assert_eq!(dir.read(NOTE), text);

        type_keys(&mut app, "G\n");
        assert_eq!(app.notes.open.as_ref().unwrap().id, "study/cpu");
        press(&mut app, "KwJJgg");
        type_keys(&mut app, "j\n");
        assert_eq!((app.tab, app.habit), (Tab::Habits, 1));
        assert_eq!(app.selected, date(2026, 12, 26));
    }

    #[test]
    fn it_is_made_once_and_never_over_something() {
        let dir = TempDir::new("review-once");
        dir.write(NOTE, "mine\n");
        let mut app = week_app(&dir);
        app.check_review();
        assert_eq!(dir.read(NOTE), "mine\n");
        assert_eq!(dir.read("reviews.csv"), "week\n2026-12-20\n");
        // One that is deleted stays so, also after opening the app again.
        app.vault.delete("reviews/week 2026-12-20").unwrap();
        for _ in 0..2 {
            app = week_app(&dir);
            app.check_review();
            assert!(app.vault.text("reviews/week 2026-12-20").is_none());
        }
        // The next one comes with the next Sunday, but not while typing.
        app.set_today(date(2027, 1, 3));
        type_keys(&mut app, "3gta");
        app.check_review();
        assert!(app.vault.text("reviews/week 2026-12-27").is_none());
        type_keys(&mut app, "\x1b");
        app.check_review();
        assert!(app.vault.text("reviews/week 2026-12-27").is_some());
        // Nothing happened in the week after that.
        app.set_today(date(2027, 1, 10));
        app.check_review();
        assert!(app.vault.text("reviews/week 2027-01-03").is_none());
    }

    #[test]
    fn it_can_be_switched_off_and_needs_something_to_look_back_on() {
        let dir = TempDir::new("review-off");
        let mut app = week_app(&dir);
        app.config.weekly_review = false;
        app.check_review();
        assert!(!dir.0.join(NOTE).exists());
        let empty = TempDir::new("review-empty");
        let mut app = crate::app::tests::app(&empty);
        app.check_review();
        assert!(!empty.0.exists());
    }

    #[test]
    fn two_computers_make_one_review() {
        let dir = TempDir::new("review-sync");
        let url = bare(&dir);
        let folders = ["one", "two"].map(|name| TempDir(dir.0.join(name)).keep());
        let repos = folders.each_ref().map(|folder| Repo::new(&folder.0));
        for repo in &repos {
            repo.set_remote(&url).unwrap();
            identify(repo);
        }
        // Each has other days, so their numbers differ. Both write something
        // before they sync.
        for (index, folder) in folders.iter().enumerate() {
            let mut app = app(folder);
            let day = date(2026, 12, 21 + index as i8);
            app.habit_log.set("reading", day, true).unwrap();
            app.check_review();
            // Boards sync by rules of their own, which should not get in the way.
            type_keys(&mut app, ["5gtaone card\n", "5gtatwo card\n"][index]);
            press(&mut app, "3gtw");
            type_keys(&mut app, ["2jofrom one\x1b", "4jofrom two\x1b"][index]);
        }
        for repo in [&repos[0], &repos[1], &repos[0], &repos[1]] {
            repo.sync().unwrap();
        }
        // Git keeps both texts, even if a heading between them comes twice.
        let text = folders[0].read(NOTE);
        assert_eq!(text.matches("# 週報 Week of").count(), 1, "{text}");
        for written in ["\nfrom one\n", "\nfrom two\n"] {
            assert_eq!(text.matches(written).count(), 1, "{text}");
        }
        assert!(!text.contains("<<<"), "{text}");
        for folder in &folders {
            assert_eq!(folder.read(NOTE), text);
            assert_eq!(folder.read("reviews.csv"), "week\n2026-12-20\n");
            let files = fs::read_dir(folder.0.join("notes/reviews")).unwrap();
            assert_eq!(files.count(), 1);
            let mut app = app(folder);
            assert_eq!(app.board().columns[0].cards.len(), 2);
            press(&mut app, "3gtw");
            assert!(lines(&app)[1].starts_with("読書 reading 2/7"));
        }
        // Later changes to the same line are both kept, too.
        folders[0].write(NOTE, &text.replace("from one", "one more"));
        folders[1].write(NOTE, &text.replace("from one", "two more"));
        for repo in [&repos[0], &repos[1], &repos[0]] {
            repo.sync().unwrap();
        }
        let text = folders[0].read(NOTE);
        assert!(
            text.contains("one more\n") && text.contains("two more\n"),
            "{text}"
        );
    }

    #[test]
    fn synced_notes_count_when_they_were_synced() {
        let dir = TempDir::new("review-history");
        let mut app = week_app(&dir);
        let repo = Repo::new(&dir.0);
        repo.set_remote(&bare(
            &TempDir(dir.0.join("../review-history-remote")).keep(),
        ))
        .unwrap();
        identify(&repo);
        repo.sync().unwrap();
        // All were synced now, and one changed again since.
        touch(&dir, "notes/old.md", date(2026, 12, 23));
        dir.write("notes/new.md", "again\n");
        touch(&dir, "notes/new.md", date(2026, 12, 24));
        app.vault.reload().unwrap();
        let written = app.written_notes(date(2026, 12, 20), date(2026, 12, 26));
        assert_eq!(written, ["journal/2026-12-21", "new"]);
        let _ = fs::remove_dir_all(dir.0.join("../review-history-remote"));
    }
}
