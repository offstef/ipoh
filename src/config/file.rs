//! Changes to the text of the config file, keeping its comments and layout.

use ratatui::style::Color;
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, TableLike, Value, value};

use super::Habit;
use super::palettes::{COLORS, built_in};

pub struct ConfigFile {
    document: DocumentMut,
}

impl ConfigFile {
    pub fn parse(text: &str) -> Result<Self, String> {
        let document = text.parse().map_err(|error| format!("{error}"))?;
        Ok(Self { document })
    }

    pub fn text(&self) -> String {
        self.document.to_string()
    }

    pub fn set(&mut self, key: &str, new: impl Into<Value>) {
        set(self.document.as_table_mut(), key, new);
    }

    /// Sets the palette, without the colors that were changed in the last one.
    pub fn set_palette(&mut self, name: &str) {
        let theme = self.document.entry("theme");
        let theme = theme.or_insert(Item::Table(Table::new()));
        if let Some(theme) = theme.as_table_like_mut() {
            for color in COLORS {
                theme.remove(color);
            }
            set(theme, "palette", name);
        }
    }

    /// Adds a palette and uses it.
    pub fn add_palette(&mut self, name: &str, colors: [Color; 6]) {
        let mut block = Table::new();
        for (key, color) in COLORS.iter().zip(colors) {
            block[key] = value(color.to_string());
        }
        let mut all = Table::new();
        // Leaves out a `[palettes]` line with nothing under it.
        all.set_implicit(true);
        let palettes = self.document.entry("palettes");
        let palettes = palettes.or_insert(Item::Table(all));
        let is_inline = palettes.is_inline_table();
        if let Some(palettes) = palettes.as_table_like_mut() {
            // An inline table can only hold others like it.
            let block = if is_inline {
                value(block.into_inline_table())
            } else {
                Item::Table(block)
            };
            palettes.insert(name, block);
        }
        self.set_palette(name);
    }

    /// Removes one of the user's palettes, and stops using it.
    pub fn remove_palette(&mut self, name: &str) {
        if let Some(palettes) = self.palettes() {
            palettes.remove(name);
        }
        if self.palette() == Some(name) {
            self.set_palette(&built_in()[0].name);
        }
    }

    /// The name of the palette in use.
    fn palette(&self) -> Option<&str> {
        self.document.get("theme")?.get("palette")?.as_str()
    }

    fn palettes(&mut self) -> Option<&mut dyn TableLike> {
        self.document.get_mut("palettes")?.as_table_like_mut()
    }

    /// Changes a color of the palette in use if it is the user's. A built-in
    /// one stays as it is, with the color next to its name.
    pub fn set_color(&mut self, name: &str, color: &str) {
        let palette = self.palette().unwrap_or_default().to_string();
        if let Some(palettes) = self.palettes()
            && let Some(palette) = palettes.get_mut(&palette)
            && let Some(palette) = palette.as_table_like_mut()
        {
            set(palette, name, color);
            if let Some(theme) = self.document["theme"].as_table_like_mut() {
                theme.remove(name);
            }
            return;
        }
        let theme = self.document.entry("theme");
        let theme = theme.or_insert(Item::Table(Table::new()));
        if let Some(theme) = theme.as_table_like_mut() {
            set(theme, name, color);
        }
    }

    pub fn set_categories(&mut self, names: &[&str]) {
        self.set("categories", names.iter().copied().collect::<Array>());
    }

    /// Sets the budget of a category, or removes it.
    pub fn set_budget(&mut self, category: &str, cents: Option<i64>) {
        let budgets = self.document.entry("budgets");
        let budgets = budgets.or_insert(Item::Table(Table::new()));
        if let Some(budgets) = budgets.as_table_like_mut() {
            match cents {
                Some(cents) if cents % 100 == 0 => set(budgets, category, cents / 100),
                Some(cents) => set(budgets, category, cents as f64 / 100.0),
                None => {
                    budgets.remove(category);
                }
            }
        }
    }

    /// The habits as `[[habits]]` blocks. If the file has none, these are the
    /// `current` ones, since the defaults would otherwise go away.
    fn habits(&mut self, current: &[Habit]) -> &mut ArrayOfTables {
        let item = self.document.entry("habits").or_insert(Item::None);
        if !item.is_array_of_tables() {
            let mut blocks = ArrayOfTables::new();
            for habit in current {
                blocks.push(habit_block(habit));
            }
            *item = Item::ArrayOfTables(blocks);
        }
        item.as_array_of_tables_mut()
            .expect("the item was just made an array of tables")
    }

    pub fn add_habit(&mut self, current: &[Habit], habit: &Habit) {
        self.habits(current).push(habit_block(habit));
    }

    pub fn change_habit(&mut self, current: &[Habit], index: usize, habit: &Habit) {
        if let Some(block) = self.habits(current).get_mut(index) {
            set(block, "name", habit.name.as_str());
            if habit.ja.is_empty() {
                block.remove("ja");
            } else {
                set(block, "ja", habit.ja.as_str());
            }
            match habit.goal {
                Some(goal) => set(block, "goal", i64::from(goal)),
                None => drop(block.remove("goal")),
            }
        }
    }

    pub fn remove_habit(&mut self, current: &[Habit], index: usize) {
        let blocks = self.habits(current);
        if index >= blocks.len() {
            return;
        }
        // The comment above the first block is about all of them.
        let decor = (index == 0).then(|| blocks.get(0).map(|block| block.decor().clone()));
        blocks.remove(index);
        if let (Some(Some(decor)), Some(first)) = (decor, blocks.get_mut(0)) {
            *first.decor_mut() = decor;
        }
        if blocks.is_empty() {
            // Without this, the default habits would come back.
            self.document["habits"] = value(Array::new());
        }
    }
}

/// Sets the value of a key, which may be new.
fn set(table: &mut dyn TableLike, key: &str, new: impl Into<Value>) {
    set_value(table.entry(key).or_insert(Item::None), new.into());
}

/// Replaces a value, but keeps the spaces and comment around it.
pub fn set_value(item: &mut Item, mut new: Value) {
    if let Some(old) = item.as_value() {
        *new.decor_mut() = old.decor().clone();
    }
    *item = Item::Value(new);
}

fn habit_block(habit: &Habit) -> Table {
    let mut block = Table::new();
    block["name"] = value(&habit.name);
    if !habit.ja.is_empty() {
        block["ja"] = value(&habit.ja);
    }
    if let Some(goal) = habit.goal {
        block["goal"] = value(i64::from(goal));
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, EXAMPLE};

    fn names(text: &str) -> Vec<String> {
        let config = Config::parse(text).unwrap_or_else(|error| panic!("{error}\n{text}"));
        config.habits.iter().map(Habit::label).collect()
    }

    #[test]
    fn comments_stay() {
        let mut file = ConfigFile::parse(EXAMPLE).unwrap();
        file.set("currency", "$");
        file.set("auto_sync", true);
        file.set_color("accent", "#00FF00");
        file.set_palette("ice");
        file.set_categories(&["a", "b c"]);
        let before = EXAMPLE;
        let expected = before
            .replace("\"€\"", "\"$\"")
            .replace("auto_sync = false", "auto_sync = true")
            .replace("palette = \"orange\"", "palette = \"ice\"");
        let start = expected.find("categories = ").unwrap();
        let end = start + expected[start..].find('\n').unwrap();
        let expected = [
            &expected[..start],
            "categories = [\"a\", \"b c\"]",
            &expected[end..],
        ];
        assert_eq!(file.text(), expected.concat());
    }

    #[test]
    fn habits_change_in_any_kind_of_file() {
        let example = EXAMPLE;
        for text in [
            "",
            "currency = \"$\"\n",
            "[theme]\naccent = \"#00FF00\" # green\n",
            example,
        ] {
            let current = Config::parse(text).unwrap().habits;
            let mut file = ConfigFile::parse(text).unwrap();
            file.add_habit(&current, &Habit::new("walk", ""));
            file.change_habit(&current, 1, &Habit::new("books", "本"));
            file.change_habit(&current, 2, &Habit::new("sit", ""));
            file.remove_habit(&current, 0);
            assert_eq!(names(&file.text()), ["本 books", "sit", "walk"]);
            let goal = |file: &ConfigFile| Config::parse(&file.text()).unwrap().habits[1].goal;
            for new in [Some(3), Some(4), None] {
                let sit = Habit {
                    goal: new,
                    ..Habit::new("sit", "")
                };
                file.change_habit(&current, 1, &sit);
                assert_eq!(goal(&file), new);
            }
            for _ in 0..3 {
                file.remove_habit(&current, 0);
            }
            assert_eq!(names(&file.text()), [""; 0]);
            file.add_habit(&[], &Habit::new("walk", "散歩"));
            assert_eq!(names(&file.text()), ["散歩 walk"]);
            if text.contains("green") {
                assert!(file.text().contains("# green"));
            }
        }
    }

    #[test]
    fn budgets_change_in_any_kind_of_file() {
        for text in [
            "",
            "budgets = { food = 3 }\n",
            "[budgets]\nfood = 3 # not much\n[theme]\n",
            EXAMPLE,
        ] {
            let mut file = ConfigFile::parse(text).unwrap();
            file.set_budget("food", Some(40_000));
            file.set_budget("eating out", Some(1205));
            let budgets = Config::parse(&file.text()).unwrap().budgets;
            assert_eq!((budgets["food"], budgets["eating out"]), (40_000, 1205));
            assert_eq!(text.contains("not much"), file.text().contains("not much"));
            file.set_budget("food", None);
            assert_eq!(Config::parse(&file.text()).unwrap().budgets.len(), 1);
        }
    }

    #[test]
    fn palettes_change_in_any_kind_of_file() {
        let colors = [Color::Rgb(1, 2, 3); 6];
        for text in [
            "",
            "[theme]\naccent = \"#00FF00\"\n",
            "palettes = { old = { text = \"#FFFFFF\" } }\n",
            "[palettes.old]\ntext = \"#FFFFFF\" # white\n",
            EXAMPLE,
        ] {
            let mut file = ConfigFile::parse(text).unwrap();
            file.add_palette("my own", colors);
            file.set_color("text", "#040506");
            let config = Config::parse(&file.text()).unwrap();
            assert_eq!(config.theme.palette.name, "my own");
            assert_eq!(config.theme.accent, Color::Rgb(1, 2, 3));
            assert_eq!(config.theme.text, Color::Rgb(4, 5, 6));
            assert!(!config.theme.is_changed(), "{}", file.text());
            file.remove_palette("my own");
            let after = Config::parse(&file.text()).unwrap();
            assert_eq!(after.theme.palette.name, "orange");
            assert_eq!(after.palettes.len() + 1, config.palettes.len());
            assert_eq!(text.contains("# white"), file.text().contains("# white"));
        }
    }

    #[test]
    fn inline_tables_work_too() {
        let text = "habits = [{ name = \"a\" }]\ntheme = { text = \"#FFFFFF\" }\n";
        let current = Config::parse(text).unwrap().habits;
        let mut file = ConfigFile::parse(text).unwrap();
        file.set_color("accent", "#00FF00");
        file.change_habit(&current, 0, &Habit::new("b", ""));
        assert_eq!(names(&file.text()), ["b"]);
        assert!(file.text().contains("#00FF00"));
    }
}
