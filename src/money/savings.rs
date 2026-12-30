//! Savings goals. `goals.csv` has a target for each, and `savings.csv` has what
//! was put aside for it. That is not spending, so it is in no total of a month.
//!
//! After a sync, `goals.csv` can have two rows for a goal. The one that was
//! changed last counts, and one without a target means that it was removed.

use std::path::Path;

use jiff::Timestamp;
use jiff::civil::Date;

use super::{parse_amount, plain_amount};
use crate::files::{self, format_rows, read_rows};

const GOALS: &str = "goals.csv";
const GOALS_HEADER: [&str; 3] = ["name", "target", "changed"];
const DEPOSITS: &str = "savings.csv";
const DEPOSITS_HEADER: [&str; 3] = ["date", "goal", "amount"];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Goal {
    name: String,
    /// None if the goal was removed.
    target: Option<i64>,
    /// None if a person wrote the row.
    changed: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deposit {
    pub date: Date,
    pub goal: String,
    /// Negative if it was taken back.
    pub cents: i64,
}

/// What is in the two files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Savings {
    goals: Vec<Goal>,
    deposits: Vec<Deposit>,
}

/// How far a goal is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub name: String,
    pub saved: i64,
    /// None if another computer removed or renamed the goal meanwhile. It stays
    /// on screen, so that no money is forgotten.
    pub target: Option<i64>,
}

impl Progress {
    pub fn is_reached(&self) -> bool {
        self.target.is_some_and(|target| self.saved >= target)
    }

    /// From 0 to 100, rounded down so that 100 means done.
    pub fn percent(&self) -> i64 {
        let target = i128::from(self.target.unwrap_or(1).max(1));
        (i128::from(self.saved.max(0)) * 100 / target).min(100) as i64
    }
}

impl Savings {
    pub fn read(dir: &Path) -> Result<Self, String> {
        let mut goals: Vec<Goal> = Vec::new();
        for goal in read_rows(&dir.join(GOALS), &GOALS_HEADER, parse_goal)? {
            match goals.iter_mut().find(|other| other.name == goal.name) {
                Some(other) if goal.changed >= other.changed => *other = goal,
                Some(_) => {}
                None => goals.push(goal),
            }
        }
        let deposits = read_rows(&dir.join(DEPOSITS), &DEPOSITS_HEADER, parse_deposit)?;
        Ok(Self { goals, deposits })
    }

    /// Writes the files that differ from `old`.
    pub fn write(&self, dir: &Path, old: &Self) -> Result<(), String> {
        // Goals first, so that a crash in between shows money without a target
        // instead of hiding a goal.
        if self.goals != old.goals {
            let rows = self.goals.iter().map(|goal| {
                [
                    goal.name.clone(),
                    goal.target.map_or(String::new(), plain_amount),
                    goal.changed.map_or(String::new(), |time| time.to_string()),
                ]
            });
            files::write(&dir.join(GOALS), &format_rows(GOALS_HEADER, rows)?)?;
        }
        if self.deposits != old.deposits {
            let rows = self.deposits.iter().map(|deposit| {
                [
                    deposit.date.to_string(),
                    deposit.goal.clone(),
                    plain_amount(deposit.cents),
                ]
            });
            files::write(&dir.join(DEPOSITS), &format_rows(DEPOSITS_HEADER, rows)?)?;
        }
        Ok(())
    }

    /// The goals in the order they were added.
    pub fn progress(&self) -> Vec<Progress> {
        let mut all: Vec<Progress> = Vec::new();
        let goals = self.goals.iter().filter(|goal| goal.target.is_some());
        all.extend(goals.map(|goal| Progress {
            name: goal.name.clone(),
            saved: 0,
            target: goal.target,
        }));
        for deposit in &self.deposits {
            match all.iter_mut().find(|goal| goal.name == deposit.goal) {
                Some(goal) => goal.saved += deposit.cents,
                None => all.push(Progress {
                    name: deposit.goal.clone(),
                    saved: deposit.cents,
                    target: None,
                }),
            }
        }
        all.retain(|goal| goal.target.is_some() || goal.saved != 0);
        all
    }

    fn has(&self, name: &str) -> bool {
        self.progress().iter().any(|goal| goal.name == name)
    }

    fn put(&mut self, name: &str, target: Option<i64>, now: Timestamp) {
        let goal = Goal {
            name: name.to_string(),
            target,
            changed: Some(now),
        };
        match self.goals.iter_mut().find(|other| other.name == name) {
            Some(other) => *other = goal,
            None => self.goals.push(goal),
        }
    }

    pub fn add_goal(&mut self, name: &str, target: i64, now: Timestamp) -> Result<(), String> {
        check_name(name)?;
        if self.has(name) {
            return Err(format!("there already is a goal {name}"));
        }
        // It may have been removed before, and then it goes to the end.
        self.goals.retain(|goal| goal.name != name);
        self.put(name, Some(target), now);
        Ok(())
    }

    /// Changes the name and the target. What was put aside stays with it.
    pub fn change_goal(
        &mut self,
        old: &str,
        name: &str,
        target: i64,
        now: Timestamp,
    ) -> Result<(), String> {
        check_name(name)?;
        if old == name {
            self.put(name, Some(target), now);
            return Ok(());
        }
        if self.has(name) {
            return Err(format!("there already is a goal {name}"));
        }
        self.goals.retain(|goal| goal.name != name);
        self.put(old, None, now);
        let index = self.goals.iter().position(|goal| goal.name == old);
        // In the same place of the list.
        let new = Goal {
            name: name.to_string(),
            target: Some(target),
            changed: Some(now),
        };
        self.goals.insert(index.unwrap_or(self.goals.len()), new);
        for deposit in self.deposits.iter_mut().filter(|it| it.goal == old) {
            deposit.goal = name.to_string();
        }
        Ok(())
    }

    pub fn remove_goal(&mut self, name: &str, now: Timestamp) {
        self.put(name, None, now);
        self.deposits.retain(|deposit| deposit.goal != name);
    }

    /// Puts money aside, or takes some back.
    pub fn deposit(&mut self, deposit: Deposit) -> Result<(), String> {
        let progress = self.progress();
        let goal = progress.iter().find(|goal| goal.name == deposit.goal);
        let goal = goal.ok_or_else(|| format!("no goal {}", deposit.goal))?;
        if deposit.cents < 0 && goal.saved + deposit.cents < 0 {
            let saved = plain_amount(goal.saved);
            return Err(format!("only {saved} is put aside for {}", goal.name));
        }
        let last = self.deposits.iter().rposition(|it| it.date <= deposit.date);
        let index = last.map_or(0, |index| index + 1);
        self.deposits.insert(index, deposit);
        Ok(())
    }
}

pub fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.contains(char::is_control) {
        return Err("type a name for the goal".to_string());
    }
    Ok(())
}

fn parse_goal(record: &csv::StringRecord) -> Option<Goal> {
    let [name, target, changed] = record.iter().collect::<Vec<_>>().try_into().ok()?;
    let target = match target {
        "" => None,
        target => Some(parse_amount(target).filter(|&cents| cents > 0)?),
    };
    let changed = match changed {
        "" => None,
        changed => Some(changed.parse().ok()?),
    };
    Some(Goal {
        name: Some(name).filter(|name| !name.is_empty())?.to_string(),
        target,
        changed,
    })
}

fn parse_deposit(record: &csv::StringRecord) -> Option<Deposit> {
    let [date, goal, amount] = record.iter().collect::<Vec<_>>().try_into().ok()?;
    Some(Deposit {
        date: date.parse().ok()?,
        goal: Some(goal).filter(|goal| !goal.is_empty())?.to_string(),
        cents: parse_amount(amount)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::TempDir;
    use jiff::civil::date;

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(1_798_000_000 + second).unwrap()
    }

    fn deposit(goal: &str, cents: i64) -> Deposit {
        Deposit {
            date: date(2026, 12, 30),
            goal: goal.to_string(),
            cents,
        }
    }

    fn shown(savings: &Savings) -> Vec<(String, i64, Option<i64>)> {
        let goals = savings.progress().into_iter();
        goals.map(|it| (it.name, it.saved, it.target)).collect()
    }

    #[test]
    fn goals_are_saved_changed_and_removed() {
        let dir = TempDir::new("savings");
        let mut savings = Savings::default();
        savings.add_goal("Trip, far", 200_000, at(0)).unwrap();
        savings.add_goal("bike", 50_000, at(0)).unwrap();
        assert!(savings.add_goal("bike", 1, at(1)).is_err());
        assert!(savings.add_goal(" ", 1, at(1)).is_err());
        savings.deposit(deposit("bike", 20_050)).unwrap();
        savings.deposit(deposit("bike", -50)).unwrap();
        assert!(savings.deposit(deposit("bike", -20_001)).is_err());
        assert!(savings.deposit(deposit("boat", 1)).is_err());
        savings.write(&dir.0, &Savings::default()).unwrap();
        assert_eq!(
            dir.read("savings.csv"),
            "date,goal,amount\n2026-12-30,bike,200.50\n2026-12-30,bike,-0.50\n"
        );
        assert!(
            dir.read("goals.csv")
                .starts_with("name,target,changed\n\"Trip, far\",2000.00,2026")
        );
        let mut savings = Savings::read(&dir.0).unwrap();
        assert_eq!(savings.progress()[1].percent(), 40);

        savings
            .change_goal("Trip, far", "旅行", 100, at(2))
            .unwrap();
        assert!(savings.change_goal("旅行", "bike", 100, at(2)).is_err());
        savings
            .change_goal("bike", "red bike", 20_000, at(3))
            .unwrap();
        assert_eq!(
            shown(&savings),
            [
                ("旅行".to_string(), 0, Some(100)),
                ("red bike".to_string(), 20_000, Some(20_000))
            ]
        );
        assert!(savings.progress()[1].is_reached());
        savings.remove_goal("red bike", at(4));
        assert_eq!(shown(&savings).len(), 1);
        savings.add_goal("red bike", 5, at(5)).unwrap();
        assert_eq!(shown(&savings)[1], ("red bike".to_string(), 0, Some(5)));
    }

    #[test]
    fn the_last_change_counts_after_a_sync() {
        let dir = TempDir::new("savings-merged");
        // One changed the target, which git put before the old row. The other
        // removed the boat and wrote one by hand.
        dir.write(
            "goals.csv",
            "name,target,changed\ntrip,2500.00,2026-12-30T10:00:00Z\nname,target,changed\n\
             trip,2000.00,2026-12-01T10:00:00Z\nboat,,2026-12-30T10:00:00Z\n\
             boat,900.00,2026-12-01T10:00:00Z\nmine,10,\n",
        );
        dir.write("savings.csv", "date,goal,amount\n2026-12-30,boat,5\n");
        let savings = Savings::read(&dir.0).unwrap();
        assert_eq!(
            shown(&savings),
            [
                ("trip".to_string(), 0, Some(250_000)),
                ("mine".to_string(), 0, Some(1000)),
                // Put aside before the other computer knew.
                ("boat".to_string(), 500, None),
            ]
        );
        for row in ["trip,x,", "trip,-5,", ",5,", "<<<<<<< HEAD"] {
            dir.write("goals.csv", &format!("{row}\n"));
            assert!(Savings::read(&dir.0).is_err(), "{row}");
        }
    }
}
