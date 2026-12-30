//! Notes: Markdown files in folders, with `[[wikilinks]]`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::files;

/// Every note, by its path without `.md`, such as `study/computer basics`.
#[derive(Debug)]
pub struct Vault {
    dir: PathBuf,
    notes: BTreeMap<String, String>,
    folders: BTreeSet<String>,
    /// Files that are not text, which are left alone.
    pub unreadable: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub id: String,
    pub depth: usize,
    /// Whether a folder is open, or none for a note.
    pub open: Option<bool>,
}

/// How saving went.
#[derive(Debug, PartialEq, Eq)]
pub enum Saved {
    Done,
    /// The file had been changed outside the app, so the text went to this note.
    Copied(String),
}

impl Vault {
    /// Reads every `.md` file in `dir`. A missing folder has no notes.
    pub fn load(dir: PathBuf) -> Result<Self, String> {
        let mut vault = Self {
            dir,
            notes: BTreeMap::new(),
            folders: BTreeSet::new(),
            unreadable: Vec::new(),
        };
        vault.read_folder("")?;
        Ok(vault)
    }

    /// Reads the files again, to see changes made outside the app.
    pub fn reload(&mut self) -> Result<(), String> {
        *self = Self::load(self.dir.clone())?;
        Ok(())
    }

    fn read_folder(&mut self, folder: &str) -> Result<(), String> {
        let path = self.dir.join(folder);
        let failed = |error| format!("cannot read {}: {error}", path.display());
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(failed(error)),
        };
        for entry in entries {
            let entry = entry.map_err(failed)?;
            // Hidden files belong to Git, Obsidian and other tools.
            let Some(name) = entry.file_name().to_str().map(String::from) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let id = join(folder, &name);
            // Links to folders are not followed, since they can form a loop.
            if entry.file_type().map_err(failed)?.is_dir() {
                self.read_folder(&id)?;
                self.folders.insert(id);
            } else if let Some(note) = id.strip_suffix(".md") {
                match fs::read_to_string(entry.path()) {
                    Ok(text) => {
                        self.notes.insert(note.to_string(), text);
                    }
                    Err(_) => self.unreadable.push(id),
                }
            }
        }
        Ok(())
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.md"))
    }

    pub fn text(&self, id: &str) -> Option<&str> {
        self.notes.get(id).map(String::as_str)
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.notes.keys().map(String::as_str)
    }

    pub fn create(&mut self, id: &str, text: &str) -> Result<(), String> {
        check_name(id)?;
        self.check_free(id)?;
        files::write(&self.path(id), text)?;
        self.notes.insert(id.to_string(), text.to_string());
        self.add_folders(parent(id));
        Ok(())
    }

    pub fn create_folder(&mut self, id: &str) -> Result<(), String> {
        check_name(id)?;
        fs::create_dir_all(self.dir.join(id))
            .map_err(|error| format!("cannot create {id}: {error}"))?;
        self.add_folders(id);
        Ok(())
    }

    fn add_folders(&mut self, mut folder: &str) {
        while !folder.is_empty() {
            self.folders.insert(folder.to_string());
            folder = parent(folder);
        }
    }

    /// Looks at the disk, because it may ignore upper and lower case.
    fn check_free(&self, id: &str) -> Result<(), String> {
        if self.path(id).exists() {
            return Err(format!("{id} already exists"));
        }
        Ok(())
    }

    /// Saves a note. If the file is not what the app last read or wrote, it is
    /// kept, and the text goes to a new note next to it.
    pub fn save(&mut self, id: &str, text: &str) -> Result<Saved, String> {
        let path = self.path(id);
        let on_disk = files::read(&path)?;
        let expected = self.text(id).unwrap_or_default();
        if on_disk == expected || on_disk == text {
            files::write(&path, text)?;
            self.notes.insert(id.to_string(), text.to_string());
            return Ok(Saved::Done);
        }
        let copy = (1..)
            .map(|number| format!("{id} (copy {number})"))
            .find(|copy| !self.path(copy).exists())
            .ok_or("no free name for a copy")?;
        self.create(&copy, text)?;
        self.notes.insert(id.to_string(), on_disk);
        Ok(Saved::Copied(copy))
    }

    /// Deletes a note and returns its text.
    pub fn delete(&mut self, id: &str) -> Result<String, String> {
        let path = self.path(id);
        let text = files::read(&path)?;
        fs::remove_file(&path).map_err(|error| format!("cannot delete {id}: {error}"))?;
        self.notes.remove(id);
        Ok(text)
    }

    /// Deletes a folder, only if it is empty.
    pub fn delete_folder(&mut self, id: &str) -> Result<(), String> {
        fs::remove_dir(self.dir.join(id)).map_err(|error| match error.kind() {
            ErrorKind::DirectoryNotEmpty => format!("{id} is not empty"),
            _ => format!("cannot delete {id}: {error}"),
        })?;
        self.folders.remove(id);
        Ok(())
    }

    /// Renames or moves a note, and updates the links to it.
    pub fn rename(&mut self, old: &str, new: &str) -> Result<(), String> {
        check_name(new)?;
        // Changing only upper and lower case is fine, even where the disk
        // thinks both names are the same file.
        if old.to_lowercase() != new.to_lowercase() {
            self.check_free(new)?;
        }
        let linking = self.backlinks(old);
        let path = self.path(new);
        let folder = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(folder)
            .and_then(|()| fs::rename(self.path(old), &path))
            .map_err(|error| format!("cannot rename {old}: {error}"))?;

        // Find the links while the old name still resolves.
        let mut changed = Vec::new();
        let others = self.ids().filter(|id| *id != old);
        let name_is_unique = others
            .filter(|id| file_name(id).to_lowercase() == file_name(new).to_lowercase())
            .count()
            == 0;
        for from in linking {
            let text = &self.notes[&from];
            let mut updated = text.clone();
            for range in links(text).into_iter().rev() {
                let target = target(&text[range.clone()]);
                if self.resolve(target, &from).as_deref() == Some(old) {
                    let name = if name_is_unique && !target.contains('/') {
                        file_name(new)
                    } else {
                        new
                    };
                    updated.replace_range(range.start..range.start + target.len(), name);
                }
            }
            changed.push((from, updated));
        }

        if let Some(text) = self.notes.remove(old) {
            self.notes.insert(new.to_string(), text);
        }
        self.add_folders(parent(new));
        for (from, text) in changed {
            let from = if from == old { new } else { from.as_str() };
            self.save(from, &text)?;
        }
        Ok(())
    }

    /// Finds the note that a link points to: by path, or by name, in the same
    /// folder first. Upper and lower case do not matter.
    pub fn resolve(&self, link: &str, from: &str) -> Option<String> {
        let link = link.trim().trim_end_matches(".md").to_lowercase();
        if link.is_empty() {
            return None;
        }
        let matches = self.ids().filter(|id| {
            let id = id.to_lowercase();
            id == link || (!link.contains('/') && file_name(&id) == link)
        });
        matches
            .min_by_key(|id| (parent(id) != parent(from), id.matches('/').count()))
            .map(String::from)
    }

    /// The notes that a note links to, once each.
    pub fn links_from(&self, id: &str) -> BTreeSet<String> {
        let text = self.text(id).unwrap_or_default();
        links(text)
            .into_iter()
            .filter_map(|range| self.resolve(target(&text[range]), id))
            .collect()
    }

    /// The notes that link to a note.
    pub fn backlinks(&self, id: &str) -> Vec<String> {
        self.ids()
            .filter(|from| self.links_from(from).contains(id))
            .map(String::from)
            .collect()
    }

    /// Folders and notes in the order they are shown, folders first.
    pub fn tree(&self, closed: &BTreeSet<String>) -> Vec<TreeRow> {
        let mut rows = Vec::new();
        self.add_rows("", 0, closed, &mut rows);
        rows
    }

    fn add_rows(
        &self,
        folder: &str,
        depth: usize,
        closed: &BTreeSet<String>,
        rows: &mut Vec<TreeRow>,
    ) {
        for id in self.folders.iter().filter(|id| parent(id) == folder) {
            let open = !closed.contains(id);
            rows.push(TreeRow {
                id: id.clone(),
                depth,
                open: Some(open),
            });
            if open {
                self.add_rows(id, depth + 1, closed, rows);
            }
        }
        for id in self.ids().filter(|id| parent(id) == folder) {
            rows.push(TreeRow {
                id: id.to_string(),
                depth,
                open: None,
            });
        }
    }
}

/// The folder of a note, or an empty string at the top.
pub fn parent(id: &str) -> &str {
    id.rsplit_once('/').map_or("", |(parent, _)| parent)
}

pub fn file_name(id: &str) -> &str {
    id.rsplit_once('/').map_or(id, |(_, name)| name)
}

pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}

/// Names must work as links and on every system.
pub fn check_name(id: &str) -> Result<(), String> {
    for part in id.split('/') {
        if part.is_empty() || part.trim() != part || part.starts_with('.') {
            return Err(format!("{id:?} is not a good name"));
        }
        let wrong = |c: char| c.is_control() || "[]#|^\\:*?\"<>".contains(c);
        if let Some(character) = part.chars().find(|&c| wrong(c)) {
            return Err(format!("a name cannot have {character:?}"));
        }
    }
    Ok(())
}

/// Where the inside of every `[[link]]` is, leaving out code.
pub fn links(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = 0;
    let mut in_block = false;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            in_block = !in_block;
        } else if !in_block {
            find_links(line, start, &mut found);
        }
        start += line.len();
    }
    found
}

fn find_links(line: &str, start: usize, found: &mut Vec<Range<usize>>) {
    let mut index = 0;
    while let Some(next) = line[index..].find(['`', '[']) {
        index += next;
        let rest = &line[index..];
        if let Some(code) = rest.strip_prefix('`') {
            // Code goes on to the next backtick. A lone one is just text.
            index += 1 + code.find('`').map_or(0, |end| end + 1);
        } else if let Some(link) = rest.strip_prefix("[[") {
            match link.find("]]") {
                Some(end) if end > 0 && !link[..end].contains('[') => {
                    found.push(start + index + 2..start + index + 2 + end);
                    index += end + 4;
                }
                _ => index += 1,
            }
        } else {
            index += 1;
        }
    }
}

/// The note in a link such as `note#heading|shown text`.
pub fn target(link: &str) -> &str {
    let end = link.find(['#', '|']).unwrap_or(link.len());
    // In a table, the bar has a backslash before it.
    link[..end].trim_end_matches('\\').trim_end()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::files::tests::TempDir;

    pub fn vault(dir: &TempDir) -> Vault {
        for (name, text) in [
            ("journal/2026-12-30.md", "[[computer basics]]\n"),
            ("study/LLM inference.md", "See [[Computer Basics|this]].\n"),
            (
                "study/computer basics.md",
                "# Computer basics\n[[LLM inference]] [[missing]]\n- [ ] memory\n",
            ),
            ("ideas.md", "Nothing yet\n"),
            (".obsidian/x.md", "hidden"),
        ] {
            dir.write(name, text);
        }
        Vault::load(dir.0.clone()).unwrap()
    }

    #[test]
    fn links_are_found_outside_code() {
        let text =
            "[[a]] `[[no]]` [[b|c]]\n```\n[[no]]\n```\n[[]] [x] [[d#e]] ` [[[f]] [[h\\|i]] [[g";
        let found: Vec<_> = links(text)
            .into_iter()
            .map(|range| target(&text[range]))
            .collect();
        assert_eq!(found, ["a", "b", "d", "f", "h"]);
    }

    #[test]
    fn notes_load_with_links_both_ways() {
        let dir = TempDir::new("vault");
        let vault = vault(&dir);
        let rows = vault.tree(&BTreeSet::from(["journal".to_string()]));
        let rows: Vec<_> = rows
            .iter()
            .map(|row| (row.id.as_str(), row.depth, row.open))
            .collect();
        assert_eq!(
            rows,
            [
                ("journal", 0, Some(false)),
                ("study", 0, Some(true)),
                ("study/LLM inference", 1, None),
                ("study/computer basics", 1, None),
                ("ideas", 0, None),
            ]
        );
        assert_eq!(
            vault.backlinks("study/computer basics"),
            ["journal/2026-12-30", "study/LLM inference"]
        );
        assert!(vault.backlinks("ideas").is_empty());
    }

    #[test]
    fn links_prefer_the_same_folder() {
        let dir = TempDir::new("resolve");
        for name in ["a/x.md", "b/x.md", "x.md", "b/c/y.md"] {
            dir.write(name, "");
        }
        let vault = Vault::load(dir.0.clone()).unwrap();
        for (link, from, expected) in [
            ("x", "a/other", Some("a/x")),
            ("X", "b/other", Some("b/x")),
            ("x", "c/other", Some("x")),
            ("a/x", "b/other", Some("a/x")),
            ("y", "x", Some("b/c/y")),
            ("z", "x", None),
            ("", "x", None),
        ] {
            assert_eq!(vault.resolve(link, from).as_deref(), expected, "{link}");
        }
    }

    #[test]
    fn renaming_updates_links() {
        let dir = TempDir::new("rename");
        let mut vault = vault(&dir);
        vault
            .rename("study/computer basics", "study/cpu/CPU")
            .unwrap();
        assert_eq!(dir.read("journal/2026-12-30.md"), "[[CPU]]\n");
        assert_eq!(dir.read("study/LLM inference.md"), "See [[CPU|this]].\n");
        assert!(!dir.0.join("study/computer basics.md").exists());
        assert!(vault.folders.contains("study/cpu"));
        // Another note has this name, so the links need the folder.
        vault.rename("study/cpu/CPU", "archive/ideas").unwrap();
        assert_eq!(dir.read("journal/2026-12-30.md"), "[[archive/ideas]]\n");
        assert!(vault.rename("archive/ideas", "ideas").is_err());
        vault.rename("archive/ideas", "archive/Ideas").unwrap();
        assert_eq!(vault.backlinks("archive/Ideas").len(), 2);
        assert_eq!(Vault::load(dir.0.clone()).unwrap().notes, vault.notes);
    }

    #[test]
    fn a_note_can_link_to_itself_and_be_renamed() {
        let dir = TempDir::new("self");
        dir.write("a.md", "[[a]] [[a#top]]");
        let mut vault = Vault::load(dir.0.clone()).unwrap();
        vault.rename("a", "b").unwrap();
        assert_eq!(dir.read("b.md"), "[[b]] [[b#top]]");
    }

    #[test]
    fn saving_never_overwrites_an_outside_change() {
        let dir = TempDir::new("conflict");
        let mut vault = vault(&dir);
        assert_eq!(vault.save("ideas", "one\n").unwrap(), Saved::Done);
        dir.write("ideas.md", "theirs\n");
        let copy = "ideas (copy 1)".to_string();
        assert_eq!(vault.save("ideas", "mine\n").unwrap(), Saved::Copied(copy));
        assert_eq!(dir.read("ideas.md"), "theirs\n");
        assert_eq!(dir.read("ideas (copy 1).md"), "mine\n");
        assert_eq!(vault.text("ideas"), Some("theirs\n"));
    }

    #[test]
    fn names_stay_inside_the_folder() {
        let dir = TempDir::new("names");
        let mut vault = vault(&dir);
        for name in [
            "", "/etc/x", "../x", "a//b", ".hidden", "a/", " a", "a|b", "a]]", "a\nb",
        ] {
            assert!(vault.create(name, "").is_err(), "{name:?}");
            assert!(vault.create_folder(name).is_err(), "{name:?}");
            assert!(vault.rename("ideas", name).is_err(), "{name:?}");
        }
        assert!(vault.create("ideas", "").is_err());
        vault.create("日記/今日", "はい").unwrap();
        assert_eq!(dir.read("日記/今日.md"), "はい");
    }

    #[test]
    fn files_that_are_not_text_are_left_alone() {
        let dir = TempDir::new("binary");
        dir.write("ok.md", "");
        fs::write(dir.0.join("bad.md"), [0xff, 0xfe]).unwrap();
        let vault = Vault::load(dir.0.clone()).unwrap();
        assert_eq!(vault.unreadable, ["bad.md"]);
        assert_eq!(vault.ids().collect::<Vec<_>>(), ["ok"]);
    }

    #[test]
    fn deleting() {
        let dir = TempDir::new("delete-note");
        let mut vault = vault(&dir);
        assert!(vault.delete_folder("journal").is_err());
        assert_eq!(
            vault.delete("journal/2026-12-30").unwrap(),
            "[[computer basics]]\n"
        );
        vault.delete_folder("journal").unwrap();
        assert!(!dir.0.join("journal").exists());
    }
}
