//! Learn the user (Link 1.4, SPEC §5.7): one ranking order for every
//! searchable list in the suite, and the local frecency and alias stores it
//! reads.
//!
//! Order: an exact alias, then the title (exact, prefix, word prefix), then a
//! keyword or alias prefix, then the title containing the query; within each of
//! those, higher frecency first, then the provider's score, then the title.
//! Frecency is local, per profile, clearable, never synced, and decays with a
//! 14-day half-life. `spec/vectors/rank.json` pins all of it for the Qt, Dart
//! and TypeScript implementations.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;

use serde_json::{json, Value};

use crate::search::SearchItem;

/// The frecency half-life when none is chosen.
pub const DEFAULT_HALF_LIFE_DAYS: f64 = 14.0;
/// The most keys a [`Frecency`] store keeps; the least used are forgotten first.
pub const MAX_ENTRIES: usize = 512;
/// The highest value one key can reach, so a burst of use can't pin a row forever.
pub const MAX_SCORE: f64 = 100.0;

/// How a candidate matched, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// The query is one of its aliases (the user's or the provider's).
    Alias,
    /// The query is its title.
    Title,
    /// Its title starts with the query.
    Prefix,
    /// A word of its title starts with the query ("chrome" in "Google Chrome").
    WordPrefix,
    /// A keyword or alias starts with the query.
    Keyword,
    /// Its title contains the query anywhere.
    Contains,
    /// The query is empty: everything matches, ordered by use.
    All,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Alias => "alias",
            Tier::Title => "title",
            Tier::Prefix => "prefix",
            Tier::WordPrefix => "word",
            Tier::Keyword => "keyword",
            Tier::Contains => "contains",
            Tier::All => "all",
        }
    }
}

/// Lower case, trimmed, inner whitespace collapsed to one space: how queries, titles, keywords and aliases compare.
pub fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// What the ranking reads of one row.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub title: &'a str,
    pub keywords: &'a [String],
    /// The user's aliases for it and the provider's, together.
    pub aliases: &'a [String],
    /// The provider's own score, 0-100 (0 when none).
    pub score: u8,
    /// Its current frecency ([`Frecency::value`]), 0 when never picked.
    pub frecency: f64,
}

/// How `query` matches `c`, or `None`.
pub fn tier(query: &str, c: &Candidate) -> Option<Tier> {
    let q = normalize(query);
    tier_normalized(&q, c)
}

fn tier_normalized(q: &str, c: &Candidate) -> Option<Tier> {
    if q.is_empty() {
        return Some(Tier::All);
    }
    if c.aliases.iter().any(|a| normalize(a) == q) {
        return Some(Tier::Alias);
    }
    let title = normalize(c.title);
    if title == q {
        return Some(Tier::Title);
    }
    if title.starts_with(q) {
        return Some(Tier::Prefix);
    }
    if word_prefix(&title, q) {
        return Some(Tier::WordPrefix);
    }
    if c.keywords.iter().chain(c.aliases.iter()).any(|k| normalize(k).starts_with(q)) {
        return Some(Tier::Keyword);
    }
    if title.contains(q) {
        return Some(Tier::Contains);
    }
    None
}

/// `q` starts at a word boundary of `title` (after a character that isn't a letter or digit).
fn word_prefix(title: &str, q: &str) -> bool {
    title.match_indices(q).any(|(i, _)| i == 0 || title[..i].chars().next_back().is_some_and(|c| !c.is_alphanumeric()))
}

/// The indices of the candidates that match `query`, best first (see the module docs for the order). Ties keep the
/// input order.
pub fn order(query: &str, candidates: &[Candidate]) -> Vec<usize> {
    let q = normalize(query);
    let mut hits: Vec<(Tier, usize, String)> =
        candidates.iter().enumerate().filter_map(|(i, c)| tier_normalized(&q, c).map(|t| (t, i, normalize(c.title)))).collect();
    hits.sort_by(|(ta, ia, tla), (tb, ib, tlb)| {
        let (a, b) = (&candidates[*ia], &candidates[*ib]);
        ta.cmp(tb).then_with(|| b.frecency.total_cmp(&a.frecency)).then_with(|| b.score.cmp(&a.score)).then_with(|| tla.cmp(tlb)).then_with(|| ia.cmp(ib))
    });
    hits.into_iter().map(|(_, i, _)| i).collect()
}

/// [`order`] for search items: `extra_aliases` adds the user's aliases for an item and `frecency` gives its value.
pub fn order_items(query: &str, items: &[SearchItem], extra_aliases: impl Fn(&SearchItem) -> Vec<String>, frecency: impl Fn(&SearchItem) -> f64) -> Vec<usize> {
    let aliases: Vec<Vec<String>> = items
        .iter()
        .map(|i| {
            let mut a = extra_aliases(i);
            a.extend(i.aliases.iter().cloned());
            a
        })
        .collect();
    let candidates: Vec<Candidate> = items
        .iter()
        .zip(&aliases)
        .map(|(i, a)| Candidate { title: &i.title, keywords: &i.keywords, aliases: a, score: i.score_or_zero(), frecency: frecency(i) })
        .collect();
    order(query, &candidates)
}

/// The frecency key for another app's row, kept by the caller: `<app>/<id>`.
pub fn peer_key(app: &str, id: &str) -> String {
    format!("{app}/{id}")
}

/// Seconds since the Unix epoch.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Use {
    score: f64,
    last: u64,
}

/// How often and how recently each row was picked: each pick adds 1, and the total halves every half-life.
/// Bounded ([`MAX_ENTRIES`] keys, [`MAX_SCORE`] per key). Local to the app and profile: never sync it, and offer
/// to clear it in the app's Privacy settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Frecency {
    half_life_secs: f64,
    entries: HashMap<String, Use>,
}

impl Default for Frecency {
    fn default() -> Self {
        Frecency::new()
    }
}

impl Frecency {
    pub fn new() -> Frecency {
        Frecency::with_half_life_days(DEFAULT_HALF_LIFE_DAYS)
    }

    /// A store with another half-life (in days; at least one hour).
    pub fn with_half_life_days(days: f64) -> Frecency {
        let days = if days.is_finite() { days.max(1.0 / 24.0) } else { DEFAULT_HALF_LIFE_DAYS };
        Frecency { half_life_secs: days * 86_400.0, entries: HashMap::new() }
    }

    pub fn half_life_days(&self) -> f64 {
        self.half_life_secs / 86_400.0
    }

    fn decay(&self, score: f64, from: u64, to: u64) -> f64 {
        let age = to.saturating_sub(from) as f64;
        score * 0.5f64.powf(age / self.half_life_secs)
    }

    /// Records a pick of `key` at `now` (Unix seconds).
    pub fn record(&mut self, key: &str, now: u64) {
        let next = match self.entries.get(key) {
            Some(u) => Use { score: (self.decay(u.score, u.last, now) + 1.0).min(MAX_SCORE), last: now.max(u.last) },
            None => Use { score: 1.0, last: now },
        };
        self.entries.insert(key.to_string(), next);
        if self.entries.len() > MAX_ENTRIES {
            self.forget_least(now);
        }
    }

    /// Records a pick of `key` now.
    pub fn record_now(&mut self, key: &str) {
        self.record(key, now_secs());
    }

    fn forget_least(&mut self, now: u64) {
        while self.entries.len() > MAX_ENTRIES {
            let least = self
                .entries
                .iter()
                .map(|(k, u)| (k.clone(), self.decay(u.score, u.last, now)))
                .min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
                .map(|(k, _)| k);
            match least {
                Some(k) => {
                    self.entries.remove(&k);
                }
                None => break,
            }
        }
    }

    /// `key`'s value at `now`; 0 when never picked.
    pub fn value(&self, key: &str, now: u64) -> f64 {
        self.entries.get(key).map_or(0.0, |u| self.decay(u.score, u.last, now))
    }

    pub fn remove(&mut self, key: &str) {
        self.entries.remove(key);
    }

    /// Forgets everything (Privacy settings: "Clear search history").
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `{"schema":1,"halfLifeDays":14,"entries":{"key":{"score":2.5,"last":1765500000}}}`.
    pub fn to_json(&self) -> String {
        let entries: BTreeMap<&String, Value> = self.entries.iter().map(|(k, u)| (k, json!({"score": u.score, "last": u.last}))).collect();
        serde_json::to_string(&json!({"schema": 1, "halfLifeDays": self.half_life_days(), "entries": entries})).unwrap_or_default()
    }

    /// Reads [`Frecency::to_json`]'s format; anything malformed reads as an empty store (or drops that entry).
    pub fn from_json(text: &str) -> Frecency {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return Frecency::new() };
        let mut f = v.get("halfLifeDays").and_then(Value::as_f64).filter(|d| *d > 0.0).map_or_else(Frecency::new, Frecency::with_half_life_days);
        if let Some(entries) = v.get("entries").and_then(Value::as_object) {
            for (k, e) in entries {
                let score = e.get("score").and_then(Value::as_f64).filter(|s| s.is_finite() && *s > 0.0);
                let last = e.get("last").and_then(Value::as_u64);
                if let (Some(score), Some(last)) = (score, last) {
                    f.entries.insert(k.clone(), Use { score: score.min(MAX_SCORE), last });
                }
            }
        }
        if f.entries.len() > MAX_ENTRIES {
            let newest = f.entries.values().map(|u| u.last).max().unwrap_or(0);
            f.forget_least(newest);
        }
        f
    }

    /// Reads the store at `path`; a missing or malformed file is an empty store.
    pub fn load(path: &Path) -> Frecency {
        std::fs::read_to_string(path).map(|t| Frecency::from_json(&t)).unwrap_or_default()
    }

    /// Writes the store atomically, readable only by the user.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::paths::write_atomic(path, self.to_json().as_bytes(), true)
    }
}

/// The user's aliases ("Assign alias"): local, matched before anything else, each alias on one row only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Aliases {
    by_key: BTreeMap<String, Vec<String>>,
}

impl Aliases {
    pub fn new() -> Aliases {
        Aliases::default()
    }

    /// Gives `key` the alias `alias` (normalized), taking it from any other row. Empty aliases are ignored.
    pub fn assign(&mut self, key: &str, alias: &str) {
        let alias = normalize(alias);
        if alias.is_empty() {
            return;
        }
        for list in self.by_key.values_mut() {
            list.retain(|a| *a != alias);
        }
        self.by_key.retain(|_, l| !l.is_empty());
        let list = self.by_key.entry(key.to_string()).or_default();
        list.push(alias);
    }

    pub fn unassign(&mut self, key: &str, alias: &str) {
        let alias = normalize(alias);
        if let Some(list) = self.by_key.get_mut(key) {
            list.retain(|a| *a != alias);
            if list.is_empty() {
                self.by_key.remove(key);
            }
        }
    }

    pub fn for_key(&self, key: &str) -> &[String] {
        self.by_key.get(key).map_or(&[], Vec::as_slice)
    }

    /// The row an alias belongs to.
    pub fn key_for(&self, alias: &str) -> Option<&str> {
        let alias = normalize(alias);
        self.by_key.iter().find(|(_, l)| l.contains(&alias)).map(|(k, _)| k.as_str())
    }

    pub fn clear(&mut self) {
        self.by_key.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// `{"schema":1,"aliases":{"key":["alias"]}}`.
    pub fn to_json(&self) -> String {
        serde_json::to_string(&json!({"schema": 1, "aliases": self.by_key})).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Aliases {
        let mut out = Aliases::new();
        let Ok(v) = serde_json::from_str::<Value>(text) else { return out };
        if let Some(map) = v.get("aliases").and_then(Value::as_object) {
            for (k, list) in map {
                for a in list.as_array().into_iter().flatten().filter_map(Value::as_str) {
                    out.assign(k, a);
                }
            }
        }
        out
    }

    pub fn load(path: &Path) -> Aliases {
        std::fs::read_to_string(path).map(|t| Aliases::from_json(&t)).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::paths::write_atomic(path, self.to_json().as_bytes(), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c<'a>(title: &'a str, kw: &'a [String], al: &'a [String], frecency: f64) -> Candidate<'a> {
        Candidate { title, keywords: kw, aliases: al, score: 0, frecency }
    }

    #[test]
    fn tiers() {
        let none: Vec<String> = vec![];
        let kw = vec!["browser".to_string()];
        let al = vec!["ff".to_string()];
        assert_eq!(tier("ff", &c("Firefox", &kw, &al, 0.0)), Some(Tier::Alias));
        assert_eq!(tier(" FIREFOX ", &c("Firefox", &none, &none, 0.0)), Some(Tier::Title));
        assert_eq!(tier("fire", &c("Firefox", &none, &none, 0.0)), Some(Tier::Prefix));
        assert_eq!(tier("chr", &c("Google Chrome", &none, &none, 0.0)), Some(Tier::WordPrefix));
        assert_eq!(tier("brow", &c("Firefox", &kw, &none, 0.0)), Some(Tier::Keyword));
        assert_eq!(tier("fox", &c("Firefox", &none, &none, 0.0)), Some(Tier::Contains));
        assert_eq!(tier("zzz", &c("Firefox", &none, &none, 0.0)), None);
        assert_eq!(tier("", &c("Firefox", &none, &none, 0.0)), Some(Tier::All));
    }

    #[test]
    fn frecency_decays_and_breaks_ties() {
        let none: Vec<String> = vec![];
        let mut f = Frecency::new();
        let day = 86_400;
        f.record("a", 0);
        f.record("a", 0);
        assert!((f.value("a", 14 * day) - 1.0).abs() < 1e-9);
        f.record("b", 14 * day);
        f.record("b", 14 * day);
        let cs = [c("Alpha one", &none, &none, f.value("a", 15 * day)), c("Alpha two", &none, &none, f.value("b", 15 * day))];
        assert_eq!(order("alp", &cs), vec![1, 0]);
        // A better tier still wins over frecency.
        let cs = [c("Alpha", &none, &none, 0.0), c("Alpha two", &none, &none, 50.0)];
        assert_eq!(order("alpha", &cs), vec![0, 1]);
    }

    #[test]
    fn frecency_is_bounded_and_round_trips() {
        let mut f = Frecency::new();
        for i in 0..(MAX_ENTRIES + 10) {
            f.record(&format!("k{i}"), i as u64);
        }
        assert_eq!(f.len(), MAX_ENTRIES);
        assert_eq!(f.value("k0", 10_000), 0.0, "oldest forgotten first");
        for _ in 0..1000 {
            f.record("hot", 10_000);
        }
        assert!(f.value("hot", 10_000) <= MAX_SCORE);
        let back = Frecency::from_json(&f.to_json());
        assert_eq!(back.len(), f.len());
        assert!((back.value("hot", 10_000) - f.value("hot", 10_000)).abs() < 1e-9);
        assert!(Frecency::from_json("not json").is_empty());
        f.clear();
        assert!(f.is_empty());
    }

    #[test]
    fn aliases_move_between_rows() {
        let mut a = Aliases::new();
        a.assign("arcade.control/firefox", "FF");
        assert_eq!(a.key_for("ff"), Some("arcade.control/firefox"));
        a.assign("arcade.control/ffmpeg", "ff");
        assert_eq!(a.key_for("ff"), Some("arcade.control/ffmpeg"));
        assert!(a.for_key("arcade.control/firefox").is_empty());
        let back = Aliases::from_json(&a.to_json());
        assert_eq!(back, a);
    }

    /// Property: `order` returns each matching index once, only matching ones, and is sorted by tier.
    #[test]
    fn order_is_a_sorted_permutation_of_the_matches() {
        let words = ["alpha", "beta", "Gamma ray", "delta-force", "al", "ALPHA beta", "x"];
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..500 {
            let n = (next() % 8) as usize;
            let titles: Vec<String> = (0..n).map(|_| words[(next() % words.len() as u64) as usize].to_string()).collect();
            let kws: Vec<Vec<String>> = (0..n).map(|_| vec![words[(next() % words.len() as u64) as usize].to_string()]).collect();
            let none: Vec<String> = vec![];
            let cs: Vec<Candidate> = (0..n)
                .map(|i| Candidate { title: &titles[i], keywords: &kws[i], aliases: &none, score: (next() % 101) as u8, frecency: (next() % 5) as f64 })
                .collect();
            let q = ["", "a", "al", "be", "ray", "force", "zz", "alpha"][(next() % 8) as usize];
            let out = order(q, &cs);
            let mut seen = out.clone();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), out.len());
            let expected: Vec<usize> = (0..n).filter(|i| tier(q, &cs[*i]).is_some()).collect();
            assert_eq!(seen, expected);
            let tiers: Vec<Tier> = out.iter().map(|i| tier(q, &cs[*i]).unwrap()).collect();
            assert!(tiers.windows(2).all(|w| w[0] <= w[1]), "{tiers:?}");
        }
    }
}
