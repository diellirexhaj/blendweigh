//! What changed between two versions of a file.

use crate::kinds::Kind;
use crate::weigh::{Item, Report};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Added,
    Removed,
    Grew,
    Shrank,
    Same,
}

#[derive(Clone, Debug, Serialize)]
pub struct Change {
    pub kind: Kind,
    pub name: String,
    pub what: What,
    pub before: u64,
    pub after: u64,
    /// The part that changed most, with its sizes
    #[serde(skip_serializing_if = "Option::is_none")]
    pub most: Option<(String, u64, u64)>,
    /// Numbers of the items in both files
    #[serde(skip)]
    pub items: [Option<usize>; 2],
}

impl Change {
    pub fn by(&self) -> i64 {
        self.after as i64 - self.before as i64
    }
}

/// The parts of one sort, added up over their names
fn sums(i: &Item) -> BTreeMap<&str, u64> {
    let mut out = BTreeMap::new();
    i.parts.iter().for_each(|p| *out.entry(p.what.as_str()).or_default() += p.bytes);
    out
}

fn most(a: &Item, b: &Item) -> Option<(String, u64, u64)> {
    let (a, b) = (sums(a), sums(b));
    let get = |m: &BTreeMap<&str, u64>, k: &str| m.get(k).copied().unwrap_or(0);
    let all = a.keys().chain(b.keys().filter(|k| !a.contains_key(*k)));
    all.map(|k| (k.to_string(), get(&a, k), get(&b, k))).max_by_key(|(_, a, b)| a.abs_diff(*b)).filter(|(_, a, b)| a != b)
}

/// All items of both files, the biggest change first. Items are the same when their kind, name and
/// library are the same.
pub fn compare(a: &Report, b: &Report) -> Vec<Change> {
    let mut old: HashMap<(Kind, &str, Option<&str>), Vec<usize>> = HashMap::new();
    for (i, item) in a.items.iter().enumerate().rev() {
        old.entry((item.kind, &item.name, item.library.as_deref())).or_default().push(i);
    }
    let mut out = Vec::new();
    for (j, item) in b.items.iter().enumerate() {
        let before = old.get_mut(&(item.kind, item.name.as_str(), item.library.as_deref())).and_then(Vec::pop);
        let size = before.map_or(0, |i| a.items[i].bytes);
        let what = match (before, size.cmp(&item.bytes)) {
            (None, _) => What::Added,
            (_, std::cmp::Ordering::Less) => What::Grew,
            (_, std::cmp::Ordering::Equal) => What::Same,
            (_, std::cmp::Ordering::Greater) => What::Shrank,
        };
        let most = before.filter(|_| what != What::Same).and_then(|i| most(&a.items[i], item));
        out.push(Change { kind: item.kind, name: item.name.clone(), what, before: size, after: item.bytes, most, items: [before, Some(j)] });
    }
    for i in old.into_values().flatten() {
        let item = &a.items[i];
        out.push(Change { kind: item.kind, name: item.name.clone(), what: What::Removed, before: item.bytes, after: 0, most: None, items: [Some(i), None] });
    }
    out.sort_by(|a, b| b.by().abs().cmp(&a.by().abs()).then_with(|| b.after.cmp(&a.after)).then_with(|| (a.kind, &a.name).cmp(&(b.kind, &b.name))));
    out
}
