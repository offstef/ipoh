//! Syncing the data folder with git. This runs the installed `git`, so it uses
//! the same SSH keys and settings as a shell does.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{fs, io};

use jiff::civil::Date;

use crate::config::Config;
use crate::config::shared::{self, Merged};
use crate::files;

/// Files written on the first sync, unless they exist.
const DEFAULTS: [(&str, &str); 2] = [
    // Rows added on two computers are all kept.
    (".gitattributes", "*.csv merge=union\n"),
    (".gitignore", ".DS_Store\n.*.tmp\n"),
];

/// How git leaves the settings to Ipoh when both sides changed them. Without
/// the driver, which only Ipoh sets, git merges them as text.
const ATTRIBUTE: &str = "/settings.toml merge=ipoh-settings";
const DRIVER: &str = "merge.ipoh-settings.driver=true";

/// Reviews of a week that were started on two computers become one note, with
/// what was written on both.
const REVIEWS: &str = "/notes/reviews/*.md merge=union";

/// When files of the data folder changed, as far as git knows.
pub struct History {
    /// The time and the file of each change, newest first.
    pub commits: Vec<(jiff::Timestamp, String)>,
    /// Files with changes that are not synced yet.
    pub unsynced: HashSet<String>,
}
/// Boards. A card that was changed on both sides gets the lines of both, where
/// Ipoh goes by the last ones.
const BOARDS: &str = "boards/";
const BOARDS_ATTRIBUTE: &str = "/boards/**/*.md merge=union";

/// The settings before a sync, if both sides changed them.
struct Settings {
    base: Option<String>,
    ours: String,
    theirs: String,
    /// As git merges them, if it can.
    text: Option<String>,
}

/// The data folder as a git repository.
#[derive(Clone, Debug)]
pub struct Repo {
    dir: PathBuf,
}

#[derive(Debug)]
pub struct Status {
    pub remote: Option<String>,
    pub branch: String,
    /// Commits to push.
    pub ahead: usize,
    /// When this computer last talked to the remote.
    pub last_sync: Option<jiff::Timestamp>,
    pub changes: Vec<FileChange>,
    /// The last commits, newest first.
    pub log: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct FileChange {
    /// As git shows it: `A` for added, `M` for modified or `D` for deleted.
    pub kind: char,
    pub path: String,
}

/// What a sync did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub files: usize,
    pub pulled: usize,
    pub pushed: usize,
    /// Settings that were changed on both sides, where this one's were kept.
    pub kept: Vec<String>,
}

impl Report {
    pub fn text(&self) -> String {
        if *self == Self::default() {
            return "already up to date".to_string();
        }
        let Self {
            files,
            pulled,
            pushed,
            kept,
        } = self;
        let mut text = format!("synced: {files} files changed, {pulled} pulled, {pushed} pushed");
        if !kept.is_empty() {
            text += &format!(
                " · also changed on another computer, kept as on this one: {}",
                kept.join(", ")
            );
        }
        text
    }
}

impl Repo {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    fn git(&self, arguments: &[&str]) -> Result<String, String> {
        self.git_with(&[], arguments)
    }

    /// Runs git with more settings.
    fn git_with(&self, settings: &[&str], arguments: &[&str]) -> Result<String, String> {
        let mut command = Command::new("git");
        command
            .arg("-C")
            .arg(&self.dir)
            // Show Japanese file names as they are, and never open an editor or
            // ask for a passphrase on top of the app.
            .args(["-c", "core.quotePath=false", "-c", "core.editor=true"])
            .args(["-c", "commit.gpgSign=false"])
            .args(settings.iter().flat_map(|&setting| ["-c", setting]))
            .args(arguments)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "false")
            .env("SSH_ASKPASS", "false")
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .stdin(Stdio::null());
        #[cfg(test)]
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null");
        let output = command.output().map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => "git is not installed".to_string(),
            _ => format!("git: {error}"),
        })?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        let error = String::from_utf8_lossy(&output.stderr);
        let lines: Vec<_> = error
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("hint:"))
            .collect();
        Err(format!("git {}: {}", arguments[0], lines.join("\n")))
    }

    /// Whether the data folder is a repository of its own. A repository around
    /// it, such as one for dotfiles, does not count.
    fn exists(&self) -> bool {
        if !self.dir.is_dir() {
            return false;
        }
        let Ok(top) = self.git(&["rev-parse", "--show-toplevel"]) else {
            return false;
        };
        match (
            fs::canonicalize(top.trim_end()),
            fs::canonicalize(&self.dir),
        ) {
            (Ok(top), Ok(dir)) => top == dir,
            _ => false,
        }
    }

    fn remote(&self) -> Option<String> {
        let url = self.git(&["remote", "get-url", "origin"]).ok()?;
        Some(url.trim_end().to_string())
    }

    fn branch(&self) -> Result<String, String> {
        let branch = self.git(&["symbolic-ref", "--short", "HEAD"]);
        branch
            .map(|branch| branch.trim_end().to_string())
            .map_err(|_| "no branch is checked out in the data folder".to_string())
    }

    fn has_ref(&self, name: &str) -> bool {
        self.git(&["rev-parse", "--verify", "--quiet", name])
            .is_ok()
    }

    /// Counts commits in a range such as `a..b`.
    fn count(&self, range: &str) -> Result<usize, String> {
        let count = self.git(&["rev-list", "--count", range, "--"])?;
        Ok(count.trim_end().parse().unwrap_or(0))
    }

    /// Commits that the remote does not have, as far as this computer knows.
    fn ahead(&self, branch: &str) -> Result<usize, String> {
        let upstream = format!("refs/remotes/origin/{branch}");
        match (self.has_ref("HEAD"), self.has_ref(&upstream)) {
            (false, _) => Ok(0),
            (true, true) => self.count(&format!("{upstream}..HEAD")),
            (true, false) => self.count("HEAD"),
        }
    }

    /// The state of the repository without using the network, or none if the
    /// data folder is not a repository.
    pub fn status(&self) -> Result<Option<Status>, String> {
        if !self.exists() {
            return Ok(None);
        }
        let branch = self.branch()?;
        let files = self.git(&[
            "status",
            "--porcelain",
            "--no-renames",
            "--untracked-files=all",
            "-z",
        ])?;
        let changes = files.split('\0').filter_map(|file| {
            let (state, path) = file.split_at_checked(3)?;
            let kind = state.trim_start().chars().next()?;
            Some(FileChange {
                kind: if kind == '?' { 'A' } else { kind },
                path: path.to_string(),
            })
        });
        let log = if self.has_ref("HEAD") {
            self.git(&[
                "log",
                "-n50",
                "--date=format:%m-%d %H:%M",
                "--format=%ad  %s",
            ])?
        } else {
            String::new()
        };
        let fetched = fs::metadata(self.dir.join(".git/FETCH_HEAD"));
        Ok(Some(Status {
            remote: self.remote(),
            ahead: self.ahead(&branch)?,
            branch,
            last_sync: fetched
                .and_then(|file| file.modified())
                .ok()
                .and_then(|time| time.try_into().ok()),
            changes: changes.collect(),
            log: log.lines().map(String::from).collect(),
        }))
    }

    /// What changed in a folder since a day, or none without a repository.
    pub fn history(&self, folder: &str, since: Date) -> Option<History> {
        if !self.exists() {
            return None;
        }
        let since = format!("--since={since}T00:00:00");
        let format = "--format=\u{1}%at";
        let log = [
            "log",
            &since,
            format,
            "--name-only",
            "--diff-filter=AM",
            "--",
            folder,
        ];
        // Without any commit yet, this fails.
        let log = self.git(&log).unwrap_or_default();
        let mut commits = Vec::new();
        let mut time = None;
        for line in log.lines().filter(|line| !line.is_empty()) {
            if let Some(second) = line.strip_prefix('\u{1}') {
                let second = second.parse().ok();
                time = second.and_then(|second| jiff::Timestamp::from_second(second).ok());
            } else if let Some(time) = time {
                commits.push((time, line.to_string()));
            }
        }
        let files = [
            "status",
            "--porcelain",
            "--no-renames",
            "--untracked-files=all",
            "-z",
        ];
        let files = self.git(&files).unwrap_or_default();
        let unsynced = files.split('\0').filter_map(|file| file.get(3..));
        Some(History {
            commits,
            unsynced: unsynced.map(String::from).collect(),
        })
    }

    /// Adds a rule for how git merges files, only on this computer.
    fn add_attribute(&self, line: &str) -> Result<(), String> {
        let path = self.git(&["rev-parse", "--git-path", "info/attributes"])?;
        let path = self.dir.join(path.trim_end());
        let attributes = files::read(&path)?;
        if attributes.lines().any(|other| other == line) {
            return Ok(());
        }
        let gap = if attributes.is_empty() || attributes.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        files::write(&path, &format!("{attributes}{gap}{line}\n"))
    }

    /// What changed in a file since the last commit, line by line.
    pub fn diff(&self, change: &FileChange) -> Vec<String> {
        if change.kind == 'A' {
            let text = fs::read(self.dir.join(&change.path)).unwrap_or_default();
            let text = String::from_utf8_lossy(&text);
            return text.lines().map(|line| format!("+{line}")).collect();
        }
        match self.git(&[
            "diff",
            "HEAD",
            "--no-color",
            "--no-ext-diff",
            "--",
            &change.path,
        ]) {
            // The lines before the first @@ only repeat the name.
            Ok(diff) => diff
                .lines()
                .skip_while(|line| !line.starts_with("@@"))
                .map(String::from)
                .collect(),
            Err(error) => vec![error],
        }
    }

    /// Makes the data folder a repository if needed, and sets where it syncs.
    pub fn set_remote(&self, url: &str) -> Result<(), String> {
        if url.is_empty() || url.starts_with('-') {
            return Err("that is not an address of a git repository".to_string());
        }
        fs::create_dir_all(&self.dir)
            .map_err(|error| format!("{}: {error}", self.dir.display()))?;
        if !self.exists() {
            self.git(&["init", "--quiet", "--initial-branch=main"])?;
        }
        let action = if self.remote().is_some() {
            "set-url"
        } else {
            "add"
        };
        self.git(&["remote", action, "origin", url]).map(drop)
    }

    /// The first step: gets the remote's commits, without changing any file.
    pub fn fetch(&self) -> Result<(), String> {
        if !self.exists() || self.remote().is_none() {
            return Err("no remote is set up for the data folder".to_string());
        }
        self.git(&["fetch", "--quiet", "origin"]).map(drop)
    }

    /// The second step: commits the local changes, and puts them after the
    /// remote's. On a conflict, everything goes back to how it was.
    pub fn merge(&self) -> Result<Report, String> {
        let branch = self.branch()?;
        // A mistake in the settings would keep the other computers from starting.
        let settings = files::read(&self.dir.join(shared::FILE))?;
        Config::check_shared(&settings)
            .map_err(|error| format!("{} has a mistake\n{error}", shared::FILE))?;
        for (name, text) in DEFAULTS {
            let path = self.dir.join(name);
            if !path.exists() {
                files::write(&path, text)?;
            }
        }
        self.git(&["add", "--all"])?;
        let staged = self.git(&["diff", "--cached", "--name-only", "--no-renames", "-z"])?;
        let files: Vec<_> = staged.split_terminator('\0').collect();
        let message = match files[..] {
            [] => None,
            [file] => Some(format!("sync: {file}")),
            _ => Some(format!("sync: {} files", files.len())),
        };
        if let Some(message) = message {
            self.git(&["commit", "--quiet", "-m", &message])?;
        }
        let mut report = Report {
            files: files.len(),
            ..Report::default()
        };
        let upstream = format!("refs/remotes/origin/{branch}");
        if self.has_ref(&upstream) {
            report.pulled = self.count(&format!("HEAD..{upstream}"))?;
        }
        let settings = match report.pulled {
            0 => None,
            _ => self.changed_settings(&upstream)?,
        };
        if report.pulled > 0 {
            self.add_attribute(REVIEWS)?;
        }
        let driver = settings.is_some().then_some(DRIVER);
        if report.pulled > 0
            && let Err(error) = self.rebase(driver, &upstream)
        {
            let conflicts = self.git(&["diff", "--name-only", "--diff-filter=U", "-z"]);
            let conflicts = conflicts.unwrap_or_default();
            self.git(&["rebase", "--abort"])?;
            if conflicts.is_empty() {
                return Err(error);
            }
            let conflicts: Vec<_> = conflicts.split_terminator('\0').collect();
            return Err(format!(
                "衝突 conflict in {}\nNothing was overwritten. To choose what to keep, run in {}:\ngit pull --rebase origin {branch}",
                conflicts.join(", "),
                self.dir.display(),
            ));
        }
        if let Some(settings) = settings {
            report.kept = self.save_settings(&settings)?;
        }
        report.pushed = self.ahead(&branch)?;
        Ok(report)
    }

    /// Puts the local commits after the remote's. A card that one side deleted
    /// and the other changed stays.
    fn rebase(&self, driver: Option<&str>, upstream: &str) -> Result<(), String> {
        self.add_attribute(BOARDS_ATTRIBUTE)?;
        let mut settings: Vec<_> = driver.into_iter().collect();
        // Cards are short and alike, so Git could take a new one for a deleted
        // one with another name, and put changes in the wrong card.
        if self.has_deleted_cards(upstream) {
            settings.push("merge.renames=false");
        }
        let mut result = self.git_with(&settings, &["rebase", "--quiet", upstream]);
        while let Err(error) = result {
            let conflicts = self.git(&["diff", "--name-only", "--diff-filter=U", "-z"])?;
            let conflicts: Vec<_> = conflicts.split_terminator('\0').collect();
            let is_card = |path: &&str| path.starts_with(BOARDS) && self.dir.join(path).is_file();
            if conflicts.is_empty() || !conflicts.iter().all(is_card) {
                return Err(error);
            }
            self.git(&[&["add", "--"], &conflicts[..]].concat())?;
            result = self.git_with(&settings, &["rebase", "--continue"]);
        }
        Ok(())
    }

    fn has_deleted_cards(&self, upstream: &str) -> bool {
        for range in [format!("{upstream}...HEAD"), format!("HEAD...{upstream}")] {
            let range = [
                "diff",
                "--name-only",
                "--no-renames",
                "--diff-filter=D",
                &range,
            ];
            // Without a common commit, nothing was deleted.
            let deleted = self.git(&[&range[..], &["--", BOARDS]].concat());
            if deleted.is_ok_and(|deleted| !deleted.is_empty()) {
                return true;
            }
        }
        false
    }

    /// The settings of both sides, if both changed them in a way that Ipoh can
    /// combine.
    fn changed_settings(&self, upstream: &str) -> Result<Option<Settings>, String> {
        let show = |commit: &str| {
            self.git(&["show", &format!("{commit}:{}", shared::FILE)])
                .ok()
        };
        let (Some(ours), Some(theirs)) = (show("HEAD"), show(upstream)) else {
            return Ok(None);
        };
        let ancestor = self.git(&["merge-base", "HEAD", upstream]).ok();
        let ancestor = ancestor.map(|commit| commit.trim_end().to_string());
        let base = ancestor.as_deref().and_then(show);
        let is_changed = |text: &String| Some(text) != base.as_ref();
        let is_valid = |text: &str| Config::check_shared(text).is_ok();
        if ours == theirs
            || !is_changed(&ours)
            || !is_changed(&theirs)
            || !is_valid(&ours)
            || !is_valid(&theirs)
        {
            return Ok(None);
        }
        self.add_attribute(ATTRIBUTE)?;
        // This keeps the comments of both, but older versions of git lack it.
        let text = ancestor.filter(|_| base.is_some()).and_then(|ancestor| {
            let at = |commit: &str| format!("{commit}:{}", shared::FILE);
            let (ours, base, theirs) = (at("HEAD"), at(&ancestor), at(upstream));
            let merge = ["merge-file", "--object-id", "-p", &ours, &base, &theirs];
            self.git(&merge).ok()
        });
        Ok(Some(Settings {
            base,
            ours,
            theirs,
            text,
        }))
    }

    /// Commits the settings of both sides in one, and returns those that both
    /// had changed.
    fn save_settings(&self, settings: &Settings) -> Result<Vec<String>, String> {
        let Settings {
            base,
            ours,
            theirs,
            text,
        } = settings;
        // The habit files of both sides are here by now.
        let used = shared::used_habits(&self.dir);
        let merged = shared::merge(base.as_deref(), ours, theirs, &used);
        let mut merged = merged.unwrap_or_else(|_| Merged {
            text: ours.clone(),
            kept: vec![shared::FILE.to_string()],
        });
        if let Some(text) = text
            && shared::is_same(text, &merged.text)
        {
            merged.text.clone_from(text);
        }
        files::write(&self.dir.join(shared::FILE), &merged.text)?;
        self.git(&["add", "--", shared::FILE])?;
        if self.git(&["diff", "--cached", "--quiet"]).is_err() {
            self.git(&["commit", "--quiet", "-m", "sync: combine settings"])?;
        }
        Ok(merged.kept)
    }

    /// The last step. It never forces, so it cannot remove anything there.
    pub fn push(&self) -> Result<(), String> {
        let branch = self.branch()?;
        let branch = format!("refs/heads/{branch}");
        self.git(&["push", "--quiet", "--set-upstream", "origin", &branch])
            .map(drop)
    }

    /// All steps, one after the other.
    pub fn sync(&self) -> Result<Report, String> {
        self.fetch()?;
        let report = self.merge()?;
        if report.pushed > 0 {
            self.push()?;
        }
        Ok(report)
    }
}

/// Hides a password or token in an address such as `https://me:token@host`.
pub fn without_password(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let host_end = rest.find('/').unwrap_or(rest.len());
    match rest[..host_end].rfind('@') {
        // A name alone can be a token too, except for SSH.
        Some(at) if scheme != "ssh" => format!("{scheme}://***{}", &rest[at..]),
        _ => url.to_string(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::boards::tests::titles;
    use crate::boards::{Boards, Item};
    use crate::files::tests::TempDir;

    /// An empty bare repository to sync with.
    pub fn bare(dir: &TempDir) -> String {
        let path = dir.0.join("remote.git");
        fs::create_dir_all(&path).unwrap();
        let repo = Repo::new(&path);
        repo.git(&["init", "--quiet", "--bare", "--initial-branch=main"])
            .unwrap();
        path.display().to_string()
    }

    /// Sets the name for commits, since tests do not read the user's config.
    pub fn identify(repo: &Repo) {
        repo.git(&["config", "user.name", "Test"]).unwrap();
        repo.git(&["config", "user.email", "test@example.com"])
            .unwrap();
    }

    fn computer(dir: &TempDir, name: &str, url: &str) -> Repo {
        let repo = Repo::new(&dir.0.join(name));
        repo.set_remote(url).unwrap();
        identify(&repo);
        repo
    }

    #[test]
    fn two_computers_keep_all_rows() {
        let dir = TempDir::new("sync-two");
        let url = bare(&dir);
        let (a, b) = (computer(&dir, "a", &url), computer(&dir, "b", &url));
        // Both start the same month before their first sync.
        dir.write("a/habits/2026-12.csv", "date,habit\n2026-12-01,exercise\n");
        dir.write("b/habits/2026-12.csv", "date,habit\n2026-12-02,reading\n");
        dir.write("b/notes/日記.md", "hello\n");
        let report = a.sync().unwrap();
        assert_eq!((report.files, report.pulled, report.pushed), (3, 0, 1));
        let report = b.sync().unwrap();
        assert_eq!((report.files, report.pulled, report.pushed), (4, 1, 1));
        assert_eq!(a.sync().unwrap().pulled, 1);
        for name in ["a", "b"] {
            let text = dir.read(&format!("{name}/habits/2026-12.csv"));
            assert_eq!(text.matches("date,habit").count(), 1, "{text}");
            assert!(text.contains("12-01,exercise") && text.contains("12-02,reading"));
            assert_eq!(dir.read(&format!("{name}/notes/日記.md")), "hello\n");
        }
        assert_eq!(a.sync().unwrap(), Report::default());
    }

    #[test]
    fn settings_of_two_computers_are_combined() {
        let dir = TempDir::new("sync-settings");
        let url = bare(&dir);
        let (a, b) = (computer(&dir, "a", &url), computer(&dir, "b", &url));
        // Both had settings before the first sync.
        dir.write(
            "a/settings.toml",
            "# a\ncurrency = \"$\"\n[budgets]\nfood = 1\n",
        );
        dir.write("b/settings.toml", "# b\n[budgets]\nfun = 2\n");
        a.sync().unwrap();
        assert_eq!(b.sync().unwrap().kept, [""; 0]);
        a.sync().unwrap();
        let text = dir.read("a/settings.toml");
        assert_eq!(text, dir.read("b/settings.toml"));
        for part in ["currency = \"$\"", "food = 1", "fun = 2", "# b"] {
            assert!(text.contains(part), "{text}");
        }

        // Several commits on one side, then the same setting on both.
        for budget in [5, 6] {
            let text = text.replace("fun = 2", &format!("fun = {budget}"));
            dir.write("b/settings.toml", &text);
            b.merge().unwrap();
        }
        let text = text.replace("fun = 2", "fun = 7 # more") + "gifts = 3\n";
        dir.write("a/settings.toml", &text);
        dir.write("a/notes/x.md", "x\n");
        a.sync().unwrap();
        let report = b.sync().unwrap();
        assert_eq!(report.kept, ["budgets.fun"]);
        assert!(report.text().contains("budgets.fun"));
        a.sync().unwrap();
        let text = dir.read("a/settings.toml");
        assert_eq!(text, dir.read("b/settings.toml"));
        assert!(
            text.contains("fun = 6") && text.contains("gifts = 3"),
            "{text}"
        );
        assert_eq!(dir.read("b/notes/x.md"), "x\n");
        assert_eq!(a.sync().unwrap(), Report::default());
        assert_eq!(b.sync().unwrap(), Report::default());

        // A conflict in a note leaves the settings alone too.
        dir.write("a/notes/x.md", "a\n");
        dir.write("b/notes/x.md", "b\n");
        dir.write("a/settings.toml", "currency = \"1\"\n");
        dir.write("b/settings.toml", "currency = \"2\"\n");
        a.sync().unwrap();
        assert!(b.sync().unwrap_err().contains("notes/x.md"));
        assert_eq!(dir.read("b/settings.toml"), "currency = \"2\"\n");
        // A mistake stays on this computer.
        dir.write("a/settings.toml", "currency = 1\n");
        assert!(a.sync().unwrap_err().contains("settings.toml"));
        assert_eq!(a.status().unwrap().unwrap().changes.len(), 1);
    }

    #[test]
    fn boards_of_two_computers_are_combined() {
        let dir = TempDir::new("sync-boards");
        let url = bare(&dir);
        let (a, b) = (computer(&dir, "a", &url), computer(&dir, "b", &url));
        let load = |name: &str| Boards::load(dir.0.join(name).join("boards")).unwrap();
        let sync = || {
            for repo in [&a, &b, &a] {
                repo.sync().unwrap();
            }
            assert_eq!(load("a").workspaces, load("b").workspaces);
        };
        const TASKS: (usize, usize) = (0, 0);
        // Both start before their first sync, also with the same card.
        for (name, titles) in [("a", ["one", "two"]), ("b", ["three", "two"])] {
            let mut boards = load(name);
            for title in titles {
                boards.add_card(TASKS, (0, 9), title).unwrap();
            }
        }
        sync();
        assert_eq!(titles(&load("a"))[0], ["one", "three", "two"]);

        // Different cards move, and so does one, to different places.
        let (mut first, mut second) = (load("a"), load("b"));
        first.move_card(TASKS, (0, 0), (1, 0)).unwrap();
        second.move_card(TASKS, (0, 1), (1, 0)).unwrap();
        first.move_card(TASKS, (0, 1), (1, 0)).unwrap();
        second.move_card(TASKS, (0, 1), (2, 0)).unwrap();
        // The last one to sync decides, and a new title joins a new place.
        first.rename_item(Item::Column(0, 0, 1), "Now").unwrap();
        second.rename_item(Item::Board(0, 0), "Plans").unwrap();
        sync();
        let boards = load("a");
        assert_eq!(titles(&boards), [vec![], vec!["one", "three"], vec!["two"]]);
        assert_eq!(boards.name(Item::Board(0, 0)), "Plans");
        assert_eq!(boards.name(Item::Column(0, 0, 1)), "Now");

        // One moves a card, and the other changes its title.
        let (mut first, mut second) = (load("a"), load("b"));
        first.move_card(TASKS, (2, 0), (0, 0)).unwrap();
        let id = "personal/tasks/two";
        second.edit_card(id, "# two\n", "# 二\n\nmore\n").unwrap();
        sync();
        assert_eq!(titles(&load("a"))[0], ["二"]);

        // One deletes cards that the other changes, and adds similar ones.
        for (deletes, edits) in [("a", "b"), ("b", "a")] {
            let (mut first, mut second) = (load(deletes), load(edits));
            second.move_card(TASKS, (0, 0), (2, 0)).unwrap();
            first.delete_card(id).unwrap();
            first.add_card(TASKS, (0, 0), "tw2").unwrap();
            sync();
            assert_eq!(titles(&load("a"))[2], ["二"], "{deletes} deletes");
            assert_eq!(titles(&load("a"))[0], ["tw2"]);
            let mut boards = load("a");
            boards.delete_card("personal/tasks/tw2").unwrap();
            boards.move_card(TASKS, (2, 0), (0, 0)).unwrap();
            sync();
        }

        // A conflict in a note still stops the sync, with the boards as they were.
        dir.write("a/notes/x.md", "a\n");
        dir.write("b/notes/x.md", "b\n");
        load("a").move_card(TASKS, (0, 0), (1, 0)).unwrap();
        load("b").delete_card(id).unwrap();
        a.sync().unwrap();
        let error = b.sync().unwrap_err();
        assert!(error.contains("notes/x.md"), "{error}");
        assert_eq!(load("b").find(id), None);
        assert!(b.status().unwrap().unwrap().changes.is_empty());
    }

    #[test]
    fn a_conflict_changes_nothing() {
        let dir = TempDir::new("sync-conflict");
        let url = bare(&dir);
        let (a, b) = (computer(&dir, "a", &url), computer(&dir, "b", &url));
        dir.write("a/notes/x.md", "one\n");
        a.sync().unwrap();
        b.sync().unwrap();
        dir.write("a/notes/x.md", "from a\n");
        dir.write("b/notes/x.md", "from b\n");
        a.sync().unwrap();
        for _ in 0..2 {
            let error = b.sync().unwrap_err();
            assert!(error.contains("conflict in notes/x.md"), "{error}");
            assert_eq!(dir.read("b/notes/x.md"), "from b\n");
            let status = b.status().unwrap().unwrap();
            assert_eq!((status.ahead, status.changes.len()), (1, 0));
        }
        a.sync().unwrap();
        assert_eq!(dir.read("a/notes/x.md"), "from a\n");
    }

    #[test]
    fn status_lists_changes() {
        let dir = TempDir::new("sync-status");
        let url = bare(&dir);
        let repo = Repo::new(&dir.0.join("a"));
        assert!(repo.status().unwrap().is_none());
        assert!(repo.sync().is_err());
        let repo = computer(&dir, "a", &url);
        dir.write("a/old.md", "1\n");
        dir.write("a/gone.md", "1\n");
        repo.sync().unwrap();
        dir.write("a/old.md", "2\n");
        dir.write("a/新しい.md", "3\n");
        fs::remove_file(dir.0.join("a/gone.md")).unwrap();
        let status = repo.status().unwrap().unwrap();
        assert_eq!(status.branch, "main");
        assert_eq!(status.remote.as_deref(), Some(&*url));
        assert!(status.last_sync.is_some());
        assert_eq!(status.log.len(), 1);
        let changes: Vec<_> = status
            .changes
            .iter()
            .map(|change| (change.kind, &*change.path))
            .collect();
        assert_eq!(
            changes,
            [('D', "gone.md"), ('M', "old.md"), ('A', "新しい.md")]
        );
        assert_eq!(repo.diff(&status.changes[1])[1..], ["-1", "+2"]);
        assert_eq!(repo.diff(&status.changes[2]), ["+3"]);
    }

    #[test]
    fn a_repository_around_the_data_is_left_alone() {
        let dir = TempDir::new("sync-nested");
        let url = bare(&dir);
        computer(&dir, "outer", &url);
        dir.write("outer/data/x.md", "x");
        let repo = Repo::new(&dir.0.join("outer/data"));
        assert!(repo.status().unwrap().is_none());
        assert!(repo.sync().is_err());
        assert!(!dir.0.join("outer/data/.gitignore").exists());
    }

    #[test]
    fn a_remote_that_is_gone_is_an_error() {
        let dir = TempDir::new("sync-gone");
        let repo = computer(&dir, "a", "/nowhere/at/all.git");
        dir.write("a/x.md", "x");
        assert!(repo.sync().unwrap_err().starts_with("git fetch:"));
        assert!(repo.set_remote("--upload-pack=x").is_err());
        let url = bare(&dir);
        repo.set_remote(&url).unwrap();
        assert_eq!(repo.sync().unwrap().pushed, 1);
    }

    #[test]
    fn passwords_are_hidden() {
        for (url, shown) in [
            ("git@example.org:me/data", "git@example.org:me/data"),
            ("ssh://git@example.org/data", "ssh://git@example.org/data"),
            ("https://example.org/me@x", "https://example.org/me@x"),
            (
                "https://me:secret@example.org/x",
                "https://***@example.org/x",
            ),
            ("https://token@example.org/x", "https://***@example.org/x"),
        ] {
            assert_eq!(without_password(url), shown);
        }
    }
}
