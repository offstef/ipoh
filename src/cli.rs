//! Shortcuts for adding things from a shell, without opening the app.

use jiff::civil::Date;

use crate::config::Config;
use crate::habits::HabitLog;
use crate::money::savings::Deposit;
use crate::money::{Change, Entry, Ledger, display_amount, parse_amount};
use crate::notes::Vault;
use crate::sync::Repo;

/// Releases get their number from `scripts/version.sh`, not from Cargo.toml.
const VERSION: &str = match option_env!("IPOH_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

const HELP: &str = "\
イポー // IPOH: habits, money, notes and boards in the terminal

ipoh                                 open the app, where ? shows every key
ipoh spend AMOUNT CATEGORY [NOTE]    add spending
ipoh earn AMOUNT CATEGORY [NOTE]     add income
ipoh save AMOUNT GOAL                put money aside for a savings goal
ipoh done HABIT                      mark a habit as done today
ipoh note TEXT                       add a line to today's journal
ipoh sync                            sync the data with git
ipoh help                            show this
ipoh version                         show the version";

/// Runs one command and returns what to print.
pub fn run(config: &Config, today: Date, arguments: &[String]) -> Result<String, String> {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words[..] {
        ["help" | "--help" | "-h"] => Ok(HELP.to_string()),
        ["version" | "--version" | "-V"] => Ok(format!("ipoh {VERSION}")),
        ["sync"] => Ok(Repo::new(&config.data_dir).sync()?.text()),
        ["spend", amount, category, ref note @ ..] => {
            add_money(config, today, -1, amount, category, note)
        }
        ["earn", amount, category, ref note @ ..] => {
            add_money(config, today, 1, amount, category, note)
        }
        ["save", amount, ref goal @ ..] if !goal.is_empty() => {
            put_aside(config, today, amount, &goal.join(" "))
        }
        ["done", ref habit @ ..] if !habit.is_empty() => mark_done(config, today, &habit.join(" ")),
        ["note", ref text @ ..] if !text.is_empty() => add_note(config, today, &text.join(" ")),
        _ => Err(format!("unknown command\n\n{HELP}")),
    }
}

fn add_money(
    config: &Config,
    date: Date,
    sign: i64,
    amount: &str,
    category: &str,
    note: &[&str],
) -> Result<String, String> {
    let cents = parse_amount(amount)
        .filter(|&cents| cents > 0)
        .ok_or_else(|| format!("{amount:?} is not an amount such as 4.50"))?;
    let category = category.trim();
    if category.is_empty() {
        return Err("the category is empty".to_string());
    }
    let entry = Entry {
        date,
        cents: sign * cents,
        category: category.to_string(),
        note: note.join(" ").trim().to_string(),
        recurring: false,
    };
    let sign = if sign < 0 { "-" } else { "+" };
    let amount = format!("{sign}{}{}", config.currency, display_amount(cents));
    let done = format!("{date} {amount} {} {}", entry.category, entry.note);
    Ledger::load(config.money_dir(), date)?.apply(&Change {
        old: None,
        new: Some(entry),
    })?;
    Ok(done.trim_end().to_string())
}

fn put_aside(config: &Config, date: Date, amount: &str, name: &str) -> Result<String, String> {
    let cents = parse_amount(amount)
        .filter(|&cents| cents > 0)
        .ok_or_else(|| format!("{amount:?} is not an amount such as 4.50"))?;
    let mut ledger = Ledger::load(config.money_dir(), date)?;
    let goals = ledger.savings().progress();
    let wanted = name.to_lowercase();
    let goal = goals.iter().find(|goal| goal.name.to_lowercase() == wanted);
    let goal = goal.ok_or_else(|| {
        let names: Vec<_> = goals.iter().map(|goal| &*goal.name).collect();
        format!("no savings goal {name:?}, only: {}", names.join(", "))
    })?;
    let deposit = Deposit {
        date,
        goal: goal.name.clone(),
        cents,
    };
    ledger.change_savings(|savings| savings.deposit(deposit))?;
    let currency = &config.currency;
    let saved = display_amount(goal.saved + cents);
    let target = goal.target.map(display_amount);
    let target = target.map_or(String::new(), |target| format!(" of {currency}{target}"));
    Ok(format!(
        "{} · 貯金 saved {currency}{saved}{target}",
        goal.name
    ))
}

fn mark_done(config: &Config, today: Date, name: &str) -> Result<String, String> {
    let wanted = name.to_lowercase();
    let habit = config
        .habits
        .iter()
        .find(|habit| habit.name.to_lowercase() == wanted || habit.ja == name)
        .ok_or_else(|| {
            let names: Vec<_> = config.habits.iter().map(|habit| &*habit.name).collect();
            format!("no habit {name:?}, only: {}", names.join(", "))
        })?;
    let mut log = HabitLog::load(config.habits_dir())?;
    log.set(&habit.name, today, true)?;
    let streak = log.streak_text(habit, today);
    Ok(format!("{} · 連続 streak {streak}", habit.label()))
}

fn add_note(config: &Config, today: Date, line: &str) -> Result<String, String> {
    let mut vault = Vault::load(config.notes_dir())?;
    let id = format!("journal/{today}");
    if vault.text(&id).is_none() {
        vault.create(&id, &format!("# {today}\n"))?;
    }
    let mut text = vault.text(&id).unwrap_or_default().to_string();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("- {}\n", line.trim()));
    vault.save(&id, &text)?;
    Ok(format!("{id}.md"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::TempDir;
    use jiff::civil::date;

    fn ipoh(dir: &TempDir, words: &[&str]) -> Result<String, String> {
        let config = Config {
            data_dir: dir.0.clone(),
            ..Config::default()
        };
        let arguments: Vec<_> = words.iter().map(|word| word.to_string()).collect();
        run(&config, date(2026, 12, 30), &arguments)
    }

    #[test]
    fn commands_add_to_the_files() {
        let dir = TempDir::new("cli");
        let spent = ipoh(&dir, &["spend", "4,50", "food", "Coffee", "to go"]).unwrap();
        assert_eq!(spent, "2026-12-30 -€4.50 food Coffee to go");
        ipoh(&dir, &["earn", "1600", "income"]).unwrap();
        assert_eq!(
            dir.read("money/2026-12.csv"),
            "date,amount,category,note\n2026-12-30,-4.50,food,Coffee to go\n2026-12-30,1600.00,income,\n"
        );
        dir.write("money/goals.csv", "name,target,changed\nJapan trip,2000,\n");
        ipoh(&dir, &["save", "50", "Japan", "trip"]).unwrap();
        let saved = ipoh(&dir, &["save", "0.5", "japan trip"]).unwrap();
        assert_eq!(saved, "Japan trip · 貯金 saved €50.50 of €2,000.00");
        let done = ipoh(&dir, &["done", "Exercise"]).unwrap();
        assert_eq!(done, "運動 exercise · 連続 streak 1");
        ipoh(&dir, &["done", "運動"]).unwrap();
        assert_eq!(
            dir.read("habits/2026-12.csv"),
            "date,habit\n2026-12-30,exercise\n"
        );
        ipoh(&dir, &["note", "one", "idea"]).unwrap();
        ipoh(&dir, &["note", "two"]).unwrap();
        assert_eq!(
            dir.read("notes/journal/2026-12-30.md"),
            "# 2026-12-30\n- one idea\n- two\n"
        );
    }

    #[test]
    fn mistakes_change_nothing() {
        let dir = TempDir::new("cli-bad");
        for words in [
            &["spend", "four", "food"][..],
            &["spend", "-4", "food"],
            &["spend", "0", "food"],
            &["spend", "4"],
            &["spend", "4", " "],
            &["save", "5", "boat"],
            &["save", "x", "boat"],
            &["save", "5"],
            &["done", "sleeping"],
            &["done"],
            &["note"],
            &["dance"],
        ] {
            assert!(ipoh(&dir, words).is_err(), "{words:?}");
        }
        assert!(!dir.0.exists());
        assert!(ipoh(&dir, &["--help"]).unwrap().contains("ipoh spend"));
    }
}
