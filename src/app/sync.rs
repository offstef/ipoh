//! What the keys do on the sync screen, and syncing in the background.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use super::prompt::{Prompt, PromptKind};
use super::{App, Tab};
use crate::files;
use crate::habits::HabitLog;
use crate::keys::{Action, Command};
use crate::money::Ledger;
use crate::sync::{Repo, Report, Status};

/// The state of the sync screen.
#[derive(Default)]
pub struct SyncView {
    /// None until it is read, or if there is no repository yet.
    pub status: Option<Status>,
    /// Selected change.
    pub row: usize,
    pub diff: Vec<String>,
    /// How the last sync went.
    pub result: Option<Result<Report, String>>,
    job: Option<Job>,
}

/// The network steps run in a thread, so the app stays usable. The step that
/// changes files runs between them, when nobody is typing.
enum Job {
    Fetch(Receiver<Result<(), String>>),
    Push(Receiver<Result<(), String>>, Report),
}

impl SyncView {
    pub fn is_running(&self) -> bool {
        self.job.is_some()
    }
}

fn in_background(
    repo: Repo,
    step: fn(&Repo) -> Result<(), String>,
) -> Receiver<Result<(), String>> {
    let (sender, receiver) = channel();
    // Nobody listens any more if the app was closed meanwhile.
    thread::spawn(move || sender.send(step(&repo)).ok());
    receiver
}

impl App {
    fn repo(&self) -> Repo {
        Repo::new(&self.config.data_dir)
    }

    pub(super) fn refresh_sync(&mut self) {
        self.sync.status = self.repo().status().unwrap_or_else(|error| {
            self.message = Some(error);
            None
        });
        self.select_change(self.sync.row);
    }

    pub(super) fn select_change(&mut self, row: usize) {
        let changes = self.sync.status.as_ref().map(|status| &status.changes);
        let count = changes.map_or(0, Vec::len);
        self.sync.row = row.min(count.saturating_sub(1));
        let change = changes.and_then(|changes| changes.get(self.sync.row));
        self.sync.diff = change.map_or(Vec::new(), |change| self.repo().diff(change));
    }

    pub(super) fn on_sync_command(&mut self, command: Command) {
        let changes = self.sync.status.as_ref().map(|status| status.changes.len());
        if let Some(row) = command.move_in_list(self.sync.row, changes.unwrap_or(0)) {
            return self.select_change(row);
        }
        match command.action {
            Action::Sync => self.start_sync(),
            Action::Edit => {
                let status = self.sync.status.as_ref();
                let remote = status.and_then(|status| status.remote.as_deref());
                let prompt = Prompt::new(PromptKind::Remote, remote.unwrap_or_default());
                self.prompt = Some(prompt);
            }
            _ => {}
        }
    }

    pub(super) fn set_remote(&mut self, url: &str) {
        self.message = self.repo().set_remote(url.trim()).err();
        self.sync.result = None;
        self.refresh_sync();
    }

    pub(super) fn start_sync(&mut self) {
        if self.sync.job.is_none() {
            self.sync.result = None;
            self.sync.job = Some(Job::Fetch(in_background(self.repo(), Repo::fetch)));
        }
    }

    /// Whether something is open that the files should not change under.
    pub(super) fn is_typing(&self) -> bool {
        self.form.is_some()
            || self.prompt.is_some()
            || self.picker.is_some()
            || self.finder.is_some()
            || self.notes.is_inserting()
            || self.kanban.is_inserting()
            || self.kanban.carry.is_some()
    }

    /// Goes on with the sync if a step has finished.
    pub(super) fn continue_sync(&mut self) {
        let is_typing = self.is_typing();
        let Some(job) = &self.sync.job else {
            return;
        };
        let (receiver, pushed) = match job {
            Job::Fetch(_) if is_typing => return,
            Job::Fetch(receiver) => (receiver, None),
            Job::Push(receiver, report) => (receiver, Some(report.clone())),
        };
        let step = match receiver.try_recv() {
            Ok(step) => step,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the sync stopped".to_string()),
        };
        let is_first = pushed.is_none();
        let report = match (step, pushed) {
            (Err(error), _) => Err(error),
            (Ok(()), Some(report)) => Ok(report),
            (Ok(()), None) => self.merge_files(),
        };
        match report {
            Ok(report) if is_first && report.pushed > 0 => {
                let receiver = in_background(self.repo(), Repo::push);
                self.sync.job = Some(Job::Push(receiver, report));
            }
            report => {
                if self.tab != Tab::Sync {
                    self.message = Some(match &report {
                        Ok(report) => report.text(),
                        Err(_) => "sync failed, see the sync screen".to_string(),
                    });
                }
                self.sync.job = None;
                self.sync.result = Some(report);
                self.refresh_sync();
            }
        }
    }

    fn merge_files(&mut self) -> Result<Report, String> {
        if !self.save_text() {
            return Err(self.message.take().unwrap_or_default());
        }
        let report = self.repo().merge()?;
        if report.pulled > 0 {
            self.habit_log = HabitLog::load(self.config.habits_dir())?;
            self.ledger = Ledger::load(self.config.money_dir(), self.today)?;
            self.clamp_money_row();
            self.refresh_notes();
            self.refresh_boards();
            let settings = files::read(&self.config.shared_path())?;
            self.use_config(self.config.with_shared(&settings)?)?;
            // Going back would also undo what came from the other computer.
            self.settings.undo = None;
            if self.tab == Tab::Graph {
                self.refresh_graph();
            }
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::app::tests::{app, press, type_keys};
    use crate::files::tests::TempDir;
    use crate::sync::tests::{bare, identify};

    fn finish(app: &mut App) {
        for _ in 0..2000 {
            app.continue_sync();
            if !app.sync.is_running() {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the sync did not finish");
    }

    #[test]
    fn syncing_from_the_app() {
        let dir = TempDir::new("sync-app");
        let url = bare(&dir);
        let one = TempDir(dir.0.join("one")).keep();
        let two = TempDir(dir.0.join("two")).keep();
        one.write("notes/a.md", "from one\n");
        two.write(
            "money/2026-12.csv",
            "date,amount,category,note\n2026-12-01,-3.00,food,\n",
        );
        let mut first = app(&one);
        let mut second = app(&two);
        for app in [&mut first, &mut second] {
            press(app, "8gts");
            finish(app);
            assert!(matches!(app.sync.result, Some(Err(_))));
            type_keys(app, &format!("e{url}\n"));
            assert_eq!(app.message, None);
            identify(&app.repo());
            press(app, "s");
            finish(app);
            assert!(
                matches!(app.sync.result, Some(Ok(_))),
                "{:?}",
                app.sync.result
            );
        }
        assert_eq!(second.vault.text("a"), Some("from one\n"));

        // The files wait until the typing is over.
        press(&mut first, "3gtggl");
        press(&mut first, "8gts3gt");
        type_keys(&mut first, "li");
        thread::sleep(Duration::from_millis(500));
        first.continue_sync();
        assert!(first.sync.is_running());
        assert_eq!(first.ledger.all().len(), 0);
        type_keys(&mut first, "\x1b");
        finish(&mut first);
        assert_eq!(first.ledger.all().len(), 1);
        assert!(first.message.as_deref().unwrap().contains("synced"));
    }

    #[test]
    fn a_new_computer_gets_the_settings() {
        let dir = TempDir::new("sync-app-settings");
        let url = bare(&dir);
        let one = TempDir(dir.0.join("one")).keep();
        let two = TempDir(dir.0.join("two")).keep();
        one.write(
            "settings.toml",
            "[[habits]]\nname = \"gym\"\ngoal = 3\n[theme]\npalette = \"ice\"\n",
        );
        let (mut first, mut second) = (app(&one), app(&two));
        for app in [&mut first, &mut second] {
            app.set_remote(&url);
            identify(&app.repo());
            press(app, "8gts");
            finish(app);
            assert!(
                matches!(app.sync.result, Some(Ok(_))),
                "{:?}",
                app.sync.result
            );
        }
        assert_eq!(second.config.habits.len(), 1);
        assert_eq!(second.config.habits[0].goal, Some(3));
        assert_eq!(second.config.theme.palette.name, "ice");
        assert_eq!(second.config.data_dir, two.0);
    }

    #[test]
    fn a_new_month_is_not_added_twice() {
        let dir = TempDir::new("sync-recurring");
        let url = bare(&dir);
        let one = TempDir(dir.0.join("one")).keep();
        let two = TempDir(dir.0.join("two")).keep();
        let (mut first, mut second) = (app(&one), app(&two));
        let sync = |app: &mut App| {
            press(app, "8gts");
            finish(app);
            assert!(
                matches!(app.sync.result, Some(Ok(_))),
                "{:?}",
                app.sync.result
            );
        };
        for app in [&mut first, &mut second] {
            app.set_remote(&url);
            identify(&app.repo());
        }
        type_keys(&mut first, "2gtra800\trent\tFlat\n\x1b");
        sync(&mut first);
        sync(&mut second);
        assert_eq!(second.ledger.all().len(), 1);

        // Both are open in the new year, before either syncs.
        let january = jiff::civil::date(2027, 1, 30);
        for app in [&mut first, &mut second] {
            app.set_today(january);
            assert_eq!(app.ledger.all().len(), 2);
        }
        // Each also adds something, and one changes the rent of that month.
        type_keys(&mut first, "2gta3\tfood\n");
        type_keys(&mut second, "2gta4\tfood\n");
        type_keys(&mut second, "2ggpne\t\t!\n");
        for _ in 0..2 {
            sync(&mut first);
            sync(&mut second);
        }
        for app in [&first, &second] {
            let entries = app.ledger.month(january);
            let rent = entries.iter().filter(|entry| entry.category == "rent");
            assert_eq!((entries.len(), rent.count()), (3, 1), "{entries:?}");
        }

        // Both stop it, on different days, so the file has it twice.
        type_keys(&mut first, "2gtrdd\x1b");
        second.set_today(january.tomorrow().unwrap());
        type_keys(&mut second, "2gtrdd\x1b");
        for _ in 0..2 {
            sync(&mut first);
            sync(&mut second);
        }
        assert_eq!(first.ledger.rules().len(), 2);
        for app in [&first, &second] {
            assert_eq!(app.ledger.all().len(), 4);
        }
    }
}
