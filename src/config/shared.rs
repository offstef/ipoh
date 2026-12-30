//! The settings that sync, in a file of the data folder: moving them out of the
//! config file, and combining changes made on two computers.

use std::collections::HashSet;
use std::path::Path;

use toml::{Table, Value};
use toml_edit::{Array, ArrayOfTables, Decor, DocumentMut, Item, TableLike, value};

use super::file::set_value;
use super::palettes::is_built_in;
use super::{Config, EXAMPLE};
use crate::files;

/// Its name in the data folder.
pub const FILE: &str = "settings.toml";

/// What stays in the config file, since it is about one computer.
pub const LOCAL_KEYS: [&str; 2] = ["data_dir", "auto_sync"];

const NOTE: &str = "\
# Only for this computer. The other settings are in settings.toml in the data
# folder, and sync with your data.
";

/// Splits the text of a config file into what stays there and what syncs, or
/// returns none if nothing in it syncs. Comments go with the key below them.
pub fn split(text: &str) -> Result<Option<(String, String)>, String> {
    let mut local: DocumentMut = text.parse().map_err(|error| format!("{error}"))?;
    let keys = local.iter().map(|(key, _)| key.to_string());
    let (stay, sync): (Vec<_>, Vec<_>) = keys.partition(|key| LOCAL_KEYS.contains(&key.as_str()));
    if sync.is_empty() {
        return Ok(None);
    }
    let mut shared = local.clone();
    for key in stay {
        shared.remove(&key);
    }
    for key in sync {
        local.remove(&key);
    }
    local.set_trailing("");
    let local = local.to_string();
    let local = local.trim_start().replace(NOTE, "");
    let gap = if local.is_empty() { "" } else { "\n" };
    Ok(Some((
        format!("{NOTE}{gap}{}", local.trim_start()),
        shared.to_string().trim_start().to_string(),
    )))
}

/// The names in the habit files of a data folder.
pub fn used_habits(data_dir: &Path) -> HashSet<String> {
    let files = files::month_files(&data_dir.join("habits")).unwrap_or_default();
    let texts = files.iter().filter_map(|path| files::read(path).ok());
    texts
        .flat_map(|text| {
            let rows = text.lines().filter_map(|row| row.split_once(','));
            rows.map(|(_, name)| name.trim().to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Settings from two computers in one text.
#[derive(Debug)]
pub struct Merged {
    pub text: String,
    /// Settings that both had changed, where `ours` was kept.
    pub kept: Vec<String>,
}

/// Combines the changes that `ours` and `theirs` made to `base`. Without a
/// `base` they are compared to the defaults, so that a new computer does not
/// bring those back. Default habits that are in use count as added.
pub fn merge(
    base: Option<&str>,
    ours: &str,
    theirs: &str,
    used: &HashSet<String>,
) -> Result<Merged, String> {
    let (our_values, their_values) = (values(ours)?, values(theirs)?);
    let base = match base.map(values) {
        Some(Ok(base)) => base,
        _ => defaults_without(used),
    };
    let mut kept = Vec::new();
    let mut merged = merge_tables("", &base, &our_values, &their_values, &mut kept);
    keep_palette_in_use(&mut merged, [&our_values, &their_values, &base]);
    let text = finish(ours, theirs, &our_values, &merged)?;
    Ok(Merged { text, kept })
}

/// Adds the settings that were `moved` out of a config file to the text of
/// those that sync. They win over the ones that are there.
pub fn add(moved: &str, text: &str, used: &HashSet<String>) -> Result<String, String> {
    let old = values(text)?;
    // What the moved ones leave out stays as it is, instead of the default.
    let new = values_or(moved, old.clone())?;
    let sources = [&new, &old];
    let mut merged = merge_tables("", &defaults_without(used), &new, &old, &mut Vec::new());
    keep_palette_in_use(&mut merged, sources);
    finish(text, moved, &old, &merged)
}

fn defaults_without(habits: &HashSet<String>) -> Table {
    let mut defaults = defaults();
    if let Some(Value::Array(list)) = defaults.get_mut("habits") {
        list.retain(|habit| !habits.contains(name_of(habit)));
    }
    defaults
}

/// The merged values in the text that had the `old` ones.
fn finish(text: &str, other: &str, old: &Table, merged: &Table) -> Result<String, String> {
    let new = write(text, other, old, merged)
        .ok()
        .filter(|text| values(text).is_ok_and(|values| values == *merged));
    let new = match new {
        Some(new) => new,
        // Without the comments, but with the right values.
        None => toml::to_string(merged).map_err(|error| error.to_string())?,
    };
    Config::check_shared(&new)?;
    Ok(new)
}

/// Whether two texts have the same settings.
pub fn is_same(one: &str, other: &str) -> bool {
    matches!((values(one), values(other)), (Ok(one), Ok(other)) if one == other)
}

fn defaults() -> Table {
    let mut example: Table = toml::from_str(EXAMPLE).expect("the example is valid");
    for key in LOCAL_KEYS {
        example.remove(key);
    }
    example
}

/// The settings in a text, with the defaults for those it leaves out.
fn values(text: &str) -> Result<Table, String> {
    values_or(text, defaults())
}

fn values_or(text: &str, defaults: Table) -> Result<Table, String> {
    let mut values: Table = toml::from_str(text).map_err(|error| error.to_string())?;
    for (key, default) in defaults {
        match (values.get_mut(&key), default) {
            (Some(Value::Table(own)), Value::Table(default)) => {
                for (key, default) in default {
                    own.entry(key).or_insert(default);
                }
            }
            (Some(_), _) => {}
            (None, default) => drop(values.insert(key, default)),
        }
    }
    Ok(values)
}

fn name_of(habit: &Value) -> &str {
    habit.get("name").and_then(Value::as_str).unwrap_or("")
}

fn merge_tables(
    path: &str,
    base: &Table,
    ours: &Table,
    theirs: &Table,
    kept: &mut Vec<String>,
) -> Table {
    let mut merged = Table::new();
    for key in ours.keys().chain(theirs.keys()) {
        if merged.contains_key(key) {
            continue;
        }
        let path = if path.is_empty() {
            key.clone()
        } else {
            format!("{path}.{key}")
        };
        let sides = [base.get(key), ours.get(key), theirs.get(key)];
        if let Some(value) = merge_values(&path, sides, kept) {
            merged.insert(key.clone(), value);
        }
    }
    merged
}

fn merge_values(
    path: &str,
    [base, ours, theirs]: [Option<&Value>; 3],
    kept: &mut Vec<String>,
) -> Option<Value> {
    if ours == theirs || theirs == base {
        return ours.cloned();
    }
    if ours == base {
        return theirs.cloned();
    }
    // One removed what the other changed, and the change is worth more.
    let (Some(ours), Some(theirs)) = (ours, theirs) else {
        return ours.or(theirs).cloned();
    };
    let none = Value::Array(Vec::new());
    match (path, ours, theirs) {
        ("habits", Value::Array(ours), Value::Array(theirs)) => {
            let base = base.unwrap_or(&none).as_array()?;
            Some(Value::Array(merge_habits([base, ours, theirs], kept)))
        }
        ("categories", Value::Array(ours), Value::Array(theirs)) => {
            let base = base.unwrap_or(&none).as_array()?;
            let stays = |it: &&Value| {
                let is_new = !base.contains(it);
                is_new || (ours.contains(it) && theirs.contains(it))
            };
            let new = theirs.iter().filter(|it| !ours.contains(it));
            let names = ours.iter().chain(new).filter(stays);
            Some(Value::Array(names.cloned().collect()))
        }
        // The colors next to a palette are changes to that one.
        ("theme", Value::Table(our), Value::Table(their))
            if our.get("palette") != their.get("palette") =>
        {
            kept.push(path.to_string());
            Some(ours.clone())
        }
        (_, Value::Table(ours), Value::Table(theirs)) => {
            let none = Table::new();
            let base = base.and_then(Value::as_table).unwrap_or(&none);
            let merged = merge_tables(path, base, ours, theirs, kept);
            Some(Value::Table(merged))
        }
        _ => {
            kept.push(path.to_string());
            Some(ours.clone())
        }
    }
}

/// Habits are the same one if they have the same name.
fn merge_habits(sides: [&Vec<Value>; 3], kept: &mut Vec<String>) -> Vec<Value> {
    let [base, ours, theirs] = sides;
    let names = |habits: &[Value]| -> Vec<String> {
        habits.iter().map(|it| name_of(it).to_string()).collect()
    };
    // Their order counts if only they changed it.
    let (first, second) = if names(ours) == names(base) {
        (theirs, ours)
    } else {
        (ours, theirs)
    };
    let mut order = names(first);
    for name in names(second) {
        if !order.contains(&name) {
            order.push(name);
        }
    }
    let habits = order.iter().filter_map(|name| {
        let sides = sides.map(|habits| habits.iter().find(|it| name_of(it) == name));
        merge_values(&format!("habits.{name}"), sides, kept)
    });
    habits.collect()
}

/// One computer may have deleted the palette that the other uses.
fn keep_palette_in_use<const N: usize>(merged: &mut Table, sources: [&Table; N]) {
    let name = merged.get("theme").and_then(|theme| theme.get("palette"));
    let Some(name) = name.and_then(Value::as_str).map(String::from) else {
        return;
    };
    let find = |table: &Table| table.get("palettes")?.get(&name).cloned();
    if is_built_in(&name) || find(merged).is_some() {
        return;
    }
    let Some(palette) = sources.into_iter().find_map(find) else {
        return;
    };
    let palettes = merged.entry("palettes");
    let palettes = palettes.or_insert(Value::Table(Table::new()));
    if let Value::Table(palettes) = palettes {
        palettes.insert(name, palette);
    }
}

/// Our text with the merged values. What comes from the other text brings its
/// comments along.
fn write(ours: &str, theirs: &str, old: &Table, merged: &Table) -> Result<String, String> {
    let parse = |text: &str| -> Result<DocumentMut, String> {
        text.parse().map_err(|error| format!("{error}"))
    };
    let (mut document, theirs) = (parse(ours)?, parse(theirs)?);
    if old.get("habits") != merged.get("habits") {
        write_habits(&mut document, &theirs, old, merged)?;
    }
    let without_habits = |table: &Table| {
        let mut table = table.clone();
        table.remove("habits");
        table
    };
    let (old, merged) = (without_habits(old), without_habits(merged));
    write_table(
        document.as_table_mut(),
        false,
        &old,
        &merged,
        Some(theirs.as_table()),
    )?;
    Ok(document.to_string())
}

fn write_table(
    target: &mut dyn TableLike,
    is_inline: bool,
    old: &Table,
    merged: &Table,
    theirs: Option<&dyn TableLike>,
) -> Result<(), String> {
    for key in old.keys().filter(|key| !merged.contains_key(*key)) {
        target.remove(key);
    }
    for (key, new) in merged {
        if old.get(key) == Some(new) {
            continue;
        }
        let their_item = theirs.and_then(|theirs| theirs.get(key));
        if let (Some(Value::Table(old)), Value::Table(new)) = (old.get(key), new)
            && let Some(item) = target.get_mut(key)
        {
            let is_inline = item.is_inline_table();
            if let Some(table) = item.as_table_like_mut() {
                let theirs = their_item.and_then(Item::as_table_like);
                write_table(table, is_inline, old, new, theirs)?;
                continue;
            }
        }
        if !new.is_table() && target.contains_key(key) {
            set_value(target.entry(key).or_insert(Item::None), plain(new)?);
            continue;
        }
        let is_theirs = their_item.is_some_and(|item| is_value(item, new));
        let mut item = match their_item {
            Some(item) if is_theirs => item.clone(),
            _ => Item::Value(plain(new)?),
        };
        if is_inline {
            item = Item::Value(item.into_value().map_err(|_| "not a value")?);
        } else if new.is_table() {
            let mut table = item.into_table().map_err(|_| "not a table")?;
            table.set_position(None);
            for (_, item) in table.iter_mut() {
                if let Some(table) = item.as_table_mut() {
                    table.set_position(None);
                }
            }
            item = Item::Table(table);
        }
        target.insert(key, item);
        if !is_inline
            && let Some(their_key) = theirs.and_then(|theirs| theirs.key(key))
            && let Some(mut own) = target.key_mut(key)
        {
            *own.leaf_decor_mut() = their_key.leaf_decor().clone();
        }
    }
    Ok(())
}

fn write_habits(
    document: &mut DocumentMut,
    theirs: &DocumentMut,
    old: &Table,
    merged: &Table,
) -> Result<(), String> {
    let list = |table: &Table| -> Vec<Value> {
        let habits = table.get("habits").and_then(Value::as_array);
        habits.cloned().unwrap_or_default()
    };
    let (old, merged) = (list(old), list(merged));
    if merged.is_empty() {
        document["habits"] = value(Array::new());
        return Ok(());
    }
    let (our_blocks, their_blocks) = (blocks(document.get("habits")), blocks(theirs.get("habits")));
    let find = |blocks: &[toml_edit::Table], name: &str| {
        let is_it =
            |block: &&toml_edit::Table| block.get("name").and_then(Item::as_str) == Some(name);
        blocks.iter().find(is_it).cloned()
    };
    let mut new = ArrayOfTables::new();
    for habit in &merged {
        let Value::Table(values) = habit else {
            return Err("a habit is not a table".to_string());
        };
        let name = name_of(habit);
        let their_block = find(&their_blocks, name);
        let old = old.iter().find(|it| name_of(it) == name);
        let mut block = match (find(&our_blocks, name), old, &their_block) {
            (Some(mut block), Some(Value::Table(old)), theirs) => {
                let theirs = theirs.as_ref().map(|block| block as &dyn TableLike);
                write_table(&mut block, false, old, values, theirs)?;
                block
            }
            (_, _, Some(block)) => block.clone(),
            _ => {
                let block = Item::Value(plain(habit)?).into_table();
                block.map_err(|_| "a habit is not a table")?
            }
        };
        block.set_position(None);
        new.push(block);
    }
    if let (Some(old_first), Some(first)) = (our_blocks.first(), new.get_mut(0)) {
        // The comment above the first block is about all of them.
        first.set_position(old_first.position());
        let name = |block: &toml_edit::Table| {
            let name = block.get("name").and_then(Item::as_str);
            name.unwrap_or_default().to_string()
        };
        let is_moved = name(first) != name(old_first);
        if is_moved {
            *first.decor_mut() = old_first.decor().clone();
            let moved = new.iter_mut().skip(1);
            for block in moved.filter(|block| name(block) == name(old_first)) {
                *block.decor_mut() = Decor::new("\n", "");
            }
        }
    }
    document["habits"] = Item::ArrayOfTables(new);
    Ok(())
}

/// The habits of a file as blocks, also if they are written in one line.
fn blocks(item: Option<&Item>) -> Vec<toml_edit::Table> {
    match item {
        Some(Item::ArrayOfTables(blocks)) => blocks.iter().cloned().collect(),
        Some(Item::Value(toml_edit::Value::Array(habits))) => habits
            .iter()
            .filter_map(|habit| habit.as_inline_table())
            .map(|habit| habit.clone().into_table())
            .collect(),
        _ => Vec::new(),
    }
}

/// A value as it is written by default.
fn plain(value: &Value) -> Result<toml_edit::Value, String> {
    let value = value.to_string().parse::<toml_edit::Value>();
    value.map_err(|error| error.to_string())
}

fn is_value(item: &Item, value: &Value) -> bool {
    let Ok(item) = item.clone().into_value() else {
        return false;
    };
    let item = toml::from_str::<Table>(&format!("x = {}", item.to_string().trim()));
    item.is_ok_and(|table| table.get("x") == Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(base: Option<&str>, ours: &str, theirs: &str) -> (Config, Merged) {
        let used = HashSet::from(["reading".to_string()]);
        let merged = merge(base, ours, theirs, &used).unwrap();
        let config = Config::parse(&merged.text).unwrap();
        (config, merged)
    }

    fn habits(config: &Config) -> Vec<String> {
        config.habits.iter().map(|it| it.name.clone()).collect()
    }

    #[test]
    fn a_config_file_is_split() {
        let text = "# mine\ndata_dir = \"/x\" # here\n\n# money\ncurrency = \"$\"\n[theme]\npalette = \"ice\"\n# end\n";
        let (local, shared) = split(text).unwrap().unwrap();
        assert_eq!(local, format!("{NOTE}\n# mine\ndata_dir = \"/x\" # here\n"));
        assert_eq!(
            shared,
            "# money\ncurrency = \"$\"\n[theme]\npalette = \"ice\"\n# end\n"
        );
        assert_eq!(split(&local).unwrap(), None);
        // The note is not added again when something new is moved.
        let (again, _) = split(&format!("{local}currency = \"$\"")).unwrap().unwrap();
        assert_eq!(again, local);
        assert_eq!(split("currency = \"$\"").unwrap().unwrap().0, NOTE);
        assert_eq!(split("").unwrap(), None);
    }

    #[test]
    fn the_example_splits_without_losing_anything() {
        let (local, shared) = split(EXAMPLE).unwrap().unwrap();
        for line in EXAMPLE.lines() {
            let has = |text: &str| text.lines().any(|other| other == line);
            assert!(has(&local) != has(&shared) || line.len() < 2, "{line}");
        }
        assert!(is_same(&shared, "") && Config::check_shared(&shared).is_ok());
    }

    #[test]
    fn different_changes_are_all_kept() {
        let base = "currency = \"€\"\n[[habits]]\nname = \"gym\"\n[[habits]]\nname = \"old\"\n[budgets]\nfood = 400\nfun = 10\n";
        let ours = "# ours\ncurrency = \"$\" # dollars\n[[habits]]\nname = \"gym\"\ngoal = 3\n[[habits]]\nname = \"walk\"\n[budgets]\nfood = 500\nfun = 10\n";
        let theirs = "currency = \"€\"\ncategories = [\"food\", \"gifts\"]\n[[habits]]\nname = \"gym\"\nja = \"ジム\"\n[[habits]]\nname = \"old\"\n# theirs\n[[habits]]\nname = \"swim\"\n[budgets]\nfood = 400\nrent = 800 # flat\n[palettes.own]\naccent = \"#010203\"\n[theme]\npalette = \"own\"\n";
        for (one, two) in [(ours, theirs), (theirs, ours)] {
            let (config, merged) = merged(Some(base), one, two);
            assert_eq!(merged.kept, [""; 0]);
            assert_eq!(config.currency, "$");
            assert_eq!(config.categories, ["food", "gifts"]);
            let mut names = habits(&config);
            names.sort();
            assert_eq!(names, ["gym", "swim", "walk"]);
            let gym = &config.habits[0];
            assert_eq!((gym.label().as_str(), gym.goal), ("ジム gym", Some(3)));
            let budgets: Vec<_> = config.budgets.into_iter().collect();
            assert_eq!(budgets, [("food".into(), 50_000), ("rent".into(), 80_000)]);
            assert_eq!(config.theme.palette.name, "own");
            for comment in ["# theirs", "# flat"] {
                assert!(merged.text.contains(comment), "{}", merged.text);
            }
        }
        let text = merged(Some(base), ours, theirs).1.text;
        assert!(
            text.contains("# ours") && text.contains("# dollars"),
            "{text}"
        );
    }

    #[test]
    fn the_same_setting_keeps_ours_and_says_so() {
        let ours = "currency = \"$\"\n[theme]\npalette = \"ice\"\n[budgets]\nfood = 1\n";
        let theirs = "currency = \"£\"\n[theme]\npalette = \"neon\"\n[budgets]\nfood = 2\n";
        let (config, merged) = merged(Some(""), ours, theirs);
        assert_eq!(merged.text, ours);
        assert_eq!(config.currency, "$");
        let mut kept = merged.kept;
        kept.sort();
        assert_eq!(kept, ["budgets.food", "currency", "theme"]);
    }

    #[test]
    fn a_new_computer_does_not_bring_back_defaults() {
        let (_, example) = split(EXAMPLE).unwrap().unwrap();
        let used = "currency = \"$\"\ncategories = [\"food\"]\n[[habits]]\nname = \"gym\"\n[theme]\npalette = \"ice\"\n";
        let new = example.replace("boot_screen = true", "boot_screen = false");
        for (ours, theirs) in [(used, new.as_str()), (&new, used)] {
            let (config, merged) = merged(None, ours, theirs);
            assert_eq!(merged.kept, [""; 0]);
            assert_eq!((config.currency.as_str(), config.boot_screen), ("$", false));
            assert_eq!(config.categories, ["food"]);
            assert_eq!(config.theme.palette.name, "ice");
            // "reading" has days in the data.
            let mut names = habits(&config);
            names.sort();
            assert_eq!(names, ["gym", "reading"]);
        }
    }

    #[test]
    fn moved_settings_are_added_to_the_others() {
        let text =
            "# all\ncurrency = \"$\" # dollars\n[[habits]]\nname = \"gym\"\n[budgets]\nfun = 2\n";
        let used = HashSet::from(["reading".to_string()]);
        let new = add(
            "# new\ncurrency = \"£\"\n[budgets]\nfood = 1\n",
            text,
            &used,
        )
        .unwrap();
        // The default habits were removed, although they have days.
        assert_eq!(new, text.replace('$', "£") + "food = 1\n");
        let new = add("[[habits]]\nname = \"walk\"\n", text, &used).unwrap();
        let mut names = habits(&Config::parse(&new).unwrap());
        names.sort();
        assert_eq!(names, ["gym", "walk"]);
        assert!(new.contains("# dollars"));
        assert_eq!(add("", text, &used).unwrap(), text);
    }

    #[test]
    fn a_change_wins_over_a_removal() {
        let own = "[palettes.own]\naccent = \"#010203\"\n";
        let base = format!("[[habits]]\nname = \"gym\"\n[budgets]\nfood = 1\n{own}");
        let ours = "habits = []\n";
        let theirs = format!(
            "[[habits]]\nname = \"gym\"\ngoal = 2\n[budgets]\nfood = 2\n[theme]\npalette = \"own\"\n{own}"
        );
        for (one, two) in [(ours, theirs.as_str()), (&theirs, ours)] {
            let (config, _) = merged(Some(&base), one, two);
            assert_eq!(habits(&config), ["gym"]);
            assert_eq!(config.budgets["food"], 200);
            // Deleted by one, but in use on the other.
            assert_eq!(config.theme.accent, ratatui::style::Color::Rgb(1, 2, 3));
        }
        let (config, _) = merged(Some("[[habits]]\nname = \"a\""), ours, "");
        assert_eq!(config.habits.len(), 3);
    }

    #[test]
    fn one_line_tables_work_too() {
        let base = "habits = [{ name = \"a\" }]\nbudgets = { food = 1 }\n";
        let ours = "habits = [{ name = \"a\" }, { name = \"b\" }]\nbudgets = { food = 1, fun = 2 }\npalettes = { x = { text = \"#010101\" } }\n";
        let theirs = "budgets.food = 1\nbudgets.rent = 3\n[[habits]]\nname = \"a\"\n[[habits]]\nname = \"c\"\n[palettes.y]\ntext = \"#020202\"\n";
        for (one, two) in [(ours, theirs), (theirs, ours)] {
            let (config, merged) = merged(Some(base), one, two);
            assert_eq!(merged.kept, [""; 0]);
            assert_eq!((config.habits.len(), config.budgets.len()), (3, 3));
            assert_eq!(config.palettes.len(), 10);
        }
    }

    #[test]
    fn their_order_counts_if_only_they_moved_habits() {
        let list = |names: &[&str]| -> String {
            let block = |name: &&str| format!("[[habits]]\nname = \"{name}\"\n");
            format!("# all\n{}", names.iter().map(block).collect::<String>())
        };
        let ours = list(&["a", "b", "c"]) + "goal = 2\n";
        let (config, merged) = merged(
            Some(&list(&["a", "b", "c"])),
            &ours,
            &list(&["c", "a", "b"]),
        );
        assert_eq!(habits(&config), ["c", "a", "b"]);
        assert_eq!(config.habits[0].goal, Some(2));
        assert!(
            merged.text.starts_with("# all\n[[habits]]\nname = \"c\""),
            "{}",
            merged.text
        );
        assert_eq!(merged.text.matches("# all").count(), 1);
    }
}
