//! Reading and writing the data files. Those for a month are named `YYYY-MM.csv`.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::civil::Date;

pub fn month_name(date: Date) -> String {
    date.strftime("%Y-%m").to_string()
}

pub fn month_path(dir: &Path, date: Date) -> PathBuf {
    dir.join(format!("{}.csv", month_name(date)))
}

/// The monthly files in `dir`. A missing folder has none.
pub fn month_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let failed = |error| format!("cannot read {}: {error}", dir.display());
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error)),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry.map_err(failed)?.path();
        if is_month_file(&path) {
            paths.push(path);
        }
    }
    Ok(paths)
}

fn is_month_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "csv")
        && path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| format!("{stem}-01").parse::<Date>().is_ok())
}

/// Reads a file. A missing file is empty.
pub fn read(path: &Path) -> Result<String, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// Writes to a hidden temporary file and renames it, so a crash cannot leave
/// half a file.
pub fn write(path: &Path, text: &str) -> Result<(), String> {
    let save = || {
        // Write through a link instead of replacing it.
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let temporary = path.with_file_name(format!(".{name}.tmp"));
        fs::write(&temporary, text)?;
        fs::rename(&temporary, &path)
    };
    save().map_err(|error: std::io::Error| format!("cannot save {}: {error}", path.display()))
}

/// Reads a CSV file, whose header can be there more than once after a sync.
pub fn read_rows<T>(
    path: &Path,
    header: &[&str],
    parse: impl Fn(&csv::StringRecord) -> Option<T>,
) -> Result<Vec<T>, String> {
    let text = read(path)?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    let mut record = csv::StringRecord::new();
    loop {
        // Stop at a bad row instead of skipping it: the next save would lose it.
        let more = reader
            .read_record(&mut record)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if !more {
            return Ok(rows);
        }
        if record.iter().eq(header.iter().copied()) {
            continue;
        }
        let line = record.position().map_or(0, csv::Position::line);
        let row =
            parse(&record).ok_or_else(|| format!("{} line {line}: bad row", path.display()))?;
        rows.push(row);
    }
}

/// The text of a CSV file.
pub fn format_rows<const N: usize>(
    header: [&str; N],
    rows: impl Iterator<Item = [String; N]>,
) -> Result<String, String> {
    let failed = |error: csv::Error| error.to_string();
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(header).map_err(failed)?;
    for row in rows {
        writer.write_record(row).map_err(failed)?;
    }
    let bytes = writer.into_inner().map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::env;
    use std::process;

    /// A folder that is deleted when the test ends.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            let dir = env::temp_dir().join(format!("ipoh-{}-{name}", process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }

        /// The folder without deleting it at the end, for one inside another.
        pub fn keep(self) -> std::mem::ManuallyDrop<Self> {
            std::mem::ManuallyDrop::new(self)
        }

        pub fn write(&self, name: &str, text: &str) {
            write(&self.0.join(name), text).unwrap();
        }

        pub fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn other_files_are_ignored() {
        let dir = TempDir::new("files");
        assert!(month_files(&dir.0).unwrap().is_empty());
        dir.write("notes.csv", "hello");
        dir.write("2026-12.csv", "");
        dir.write("2026-13.csv", "");
        fs::write(dir.0.join(".2026-12.csv.tmp"), "half a fi").unwrap();
        assert_eq!(month_files(&dir.0).unwrap(), [dir.0.join("2026-12.csv")]);
    }
}
