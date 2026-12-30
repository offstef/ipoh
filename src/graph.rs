//! The graph of notes and links, and where to draw each note.

use std::collections::{BTreeMap, BTreeSet};

use crate::keys::Direction;
use crate::notes::{Vault, file_name};

type Point = (f64, f64);

#[derive(Debug, Default)]
pub struct Graph {
    pub notes: Vec<String>,
    /// Pairs of notes, by index, the lower one first.
    pub links: BTreeSet<(usize, usize)>,
    /// Positions from 0 to 1 on both axes, with y going down.
    pub points: Vec<Point>,
}

impl Graph {
    /// The notes in a folder, or all of them for an empty name.
    pub fn new(vault: &Vault, folder: &str) -> Self {
        let inside = |id: &&str| folder.is_empty() || id.starts_with(&format!("{folder}/"));
        let notes: Vec<String> = vault.ids().filter(inside).map(String::from).collect();
        let index: BTreeMap<_, _> = notes.iter().zip(0..).collect();
        let mut links = BTreeSet::new();
        for (id, &from) in &index {
            for target in vault.links_from(id) {
                if let Some(&to) = index.get(&target)
                    && from != to
                {
                    links.insert((from.min(to), from.max(to)));
                }
            }
        }
        let points = layout(notes.len(), &links);
        Self {
            notes,
            links,
            points,
        }
    }

    pub fn neighbors(&self, note: usize) -> BTreeSet<usize> {
        let links = self.links.iter();
        links
            .filter_map(|&(a, b)| match note {
                _ if a == note => Some(b),
                _ if b == note => Some(a),
                _ => None,
            })
            .collect()
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.notes.iter().position(|note| note == id)
    }

    /// The next note with this text in its name.
    pub fn search(&self, text: &str, from: usize, forward: bool) -> Option<usize> {
        let count = self.notes.len();
        (1..=count)
            .map(|step| {
                if forward {
                    (from + step) % count
                } else {
                    (from + count - step) % count
                }
            })
            .find(|&index| file_name(&self.notes[index]).to_lowercase().contains(text))
    }

    /// The closest note in a direction, preferring those straight ahead.
    pub fn next(&self, from: usize, direction: Direction) -> Option<usize> {
        let origin = *self.points.get(from)?;
        let mut best = None;
        for (index, point) in self.points.iter().enumerate() {
            let (x, y) = (point.0 - origin.0, point.1 - origin.1);
            let (ahead, aside) = match direction {
                Direction::Left => (-x, y.abs()),
                Direction::Right => (x, y.abs()),
                Direction::Up => (-y, x.abs()),
                Direction::Down => (y, x.abs()),
            };
            if index == from || ahead <= 0.0 {
                continue;
            }
            let distance = ahead + 2.0 * aside;
            if best.is_none_or(|(_, shortest)| distance < shortest) {
                best = Some((index, distance));
            }
        }
        best.map(|(index, _)| index)
    }
}

/// Places notes so that linked ones are close and the rest keep apart, with the
/// Fruchterman-Reingold method. The same notes always give the same picture.
fn layout(count: usize, links: &BTreeSet<(usize, usize)>) -> Vec<Point> {
    // Start on a spiral, which has no two notes in one place.
    let mut points: Vec<Point> = (0..count)
        .map(|index| {
            let angle = index as f64 * 2.4;
            let radius = ((index as f64 + 0.5) / count as f64).sqrt() / 2.0;
            (radius * angle.cos(), radius * angle.sin())
        })
        .collect();
    let spacing = (1.0 / count.max(1) as f64).sqrt();
    let steps = (20_000_000 / (count * count).max(1)).clamp(30, 300);
    for step in 0..steps {
        let mut moves = vec![(0.0, 0.0); count];
        for a in 0..count {
            for b in a + 1..count {
                let (x, y) = (points[a].0 - points[b].0, points[a].1 - points[b].1);
                let push = spacing * spacing / (x * x + y * y).max(1e-6);
                moves[a].0 += x * push;
                moves[a].1 += y * push;
                moves[b].0 -= x * push;
                moves[b].1 -= y * push;
            }
            // A weak pull to the middle keeps unlinked notes on screen.
            moves[a].0 -= points[a].0 * spacing;
            moves[a].1 -= points[a].1 * spacing;
        }
        for &(a, b) in links {
            let (x, y) = (points[a].0 - points[b].0, points[a].1 - points[b].1);
            let pull = x.hypot(y) / spacing;
            moves[a].0 -= x * pull;
            moves[a].1 -= y * pull;
            moves[b].0 += x * pull;
            moves[b].1 += y * pull;
        }
        let limit = 0.1 * (1.0 - step as f64 / steps as f64);
        for (point, (x, y)) in points.iter_mut().zip(moves) {
            let length = x.hypot(y).max(1e-9);
            point.0 += x / length * length.min(limit);
            point.1 += y / length * length.min(limit);
        }
    }
    let xs = stretch(points.iter().map(|point| point.0));
    let ys = stretch(points.iter().map(|point| point.1));
    xs.into_iter().zip(ys).collect()
}

/// Scales values to go from 0 to 1.
fn stretch(values: impl Iterator<Item = f64> + Clone) -> Vec<f64> {
    let low = values.clone().fold(f64::INFINITY, f64::min);
    let high = values.clone().fold(f64::NEG_INFINITY, f64::max);
    let range = high - low;
    values
        .map(|value| {
            if range > 1e-6 {
                (value - low) / range
            } else {
                0.5
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::TempDir;
    use crate::notes::tests::vault;

    #[test]
    fn links_become_pairs() {
        let dir = TempDir::new("graph");
        let vault = vault(&dir);
        let graph = Graph::new(&vault, "");
        assert_eq!(graph.notes.len(), 4);
        let basics = graph.find("study/computer basics").unwrap();
        assert_eq!(graph.links.len(), 2);
        assert_eq!(graph.neighbors(basics).len(), 2);
        assert_eq!(Graph::new(&vault, "study").notes.len(), 2);
        assert_eq!(graph.search("comp", 0, true), Some(basics));
        assert_eq!(graph.search("nope", 0, true), None);
    }

    #[test]
    fn linked_notes_are_closer_and_all_are_on_screen() {
        let links = BTreeSet::from([(0, 1), (1, 2), (0, 2)]);
        let points = layout(8, &links);
        let distance =
            |a: usize, b: usize| (points[a].0 - points[b].0).hypot(points[a].1 - points[b].1);
        let average = (3..8).map(|other| distance(0, other)).sum::<f64>() / 5.0;
        assert!(distance(0, 1) < average);
        for (x, y) in points {
            assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y));
        }
        assert_eq!(layout(1, &BTreeSet::new()), [(0.5, 0.5)]);
        assert!(layout(0, &BTreeSet::new()).is_empty());
    }

    #[test]
    fn moving_picks_the_note_ahead() {
        let graph = Graph {
            notes: ["middle", "right", "far right", "up"]
                .map(String::from)
                .to_vec(),
            links: BTreeSet::new(),
            points: vec![(0.5, 0.5), (0.7, 0.5), (0.9, 0.5), (0.5, 0.1)],
        };
        assert_eq!(graph.next(0, Direction::Right), Some(1));
        assert_eq!(graph.next(1, Direction::Right), Some(2));
        assert_eq!(graph.next(0, Direction::Up), Some(3));
        assert_eq!(graph.next(3, Direction::Down), Some(0));
        assert_eq!(graph.next(2, Direction::Right), None);
    }
}
