//! Search providers (SPEC §4.4, Link 1.4): how an app lets Arcade Find (or any
//! caller) list its rows next to files, without a central runtime.
//!
//! Every part is optional. An app declares a provider in its manifest
//! ([`SearchProvider`], `ManifestAdditions::search`) and then either answers
//! `search.query` live ([`crate::server::Handler::search_query`]) or keeps a
//! snapshot file next to the registry ([`write_snapshot`]) that callers match
//! themselves with [`crate::rank`]. Picking a row calls `search.run`
//! ([`crate::server::Handler::search_run`]); the provider looks the item up
//! again by id and never trusts the caller's copy.
//!
//! Readers are lenient: a malformed item is dropped, a malformed optional field
//! reads as absent, so one app's mistake never hides another app's rows.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::LinkError;
use crate::paths::{self, Locations};
use crate::wire::{InvokeResult, PeerInfo};

/// How long a live provider may take to answer `search.query`.
pub const PROVIDER_BUDGET: Duration = Duration::from_millis(80);
/// When a caller gives up on a provider (it never waits for it to paint).
pub const CALLER_BUDGET: Duration = Duration::from_millis(120);
/// Rows a `search.query` returns when the caller gives no `limit`.
pub const DEFAULT_LIMIT: usize = 8;
/// The most rows one `search.query` may return.
pub const MAX_LIMIT: usize = 20;
/// The snapshot document's schema.
pub const SNAPSHOT_SCHEMA: u32 = 1;
/// The most items a snapshot keeps.
pub const SNAPSHOT_MAX_ITEMS: usize = 2000;
/// The largest snapshot file, in bytes.
pub const SNAPSHOT_MAX_BYTES: usize = 512 * 1024;
/// The `search.run` context reason for a row the user picked.
pub const REASON_USER_PICK: &str = "user-pick";

/// `live` answers `search.query`; `snapshot` keeps a file callers match themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchMode {
    Live,
    Snapshot,
}

/// The manifest's `search` field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchProvider {
    pub mode: SearchMode,
    /// The section title callers show above this app's rows ("Apps", "Tools").
    pub title: String,
    /// The item kinds it returns (`app`, `tool`, `clip`, `shelf-item`, `file`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
}

impl SearchProvider {
    pub fn live(title: &str, kinds: &[&str]) -> SearchProvider {
        SearchProvider { mode: SearchMode::Live, title: title.into(), kinds: kinds.iter().map(|s| s.to_string()).collect() }
    }

    pub fn snapshot(title: &str, kinds: &[&str]) -> SearchProvider {
        SearchProvider { mode: SearchMode::Snapshot, title: title.into(), kinds: kinds.iter().map(|s| s.to_string()).collect() }
    }

    /// The manifest value, or `None` when it is absent or malformed (readers treat both alike).
    pub fn parse(value: &Value) -> Option<SearchProvider> {
        let o = value.as_object()?;
        let mode = match o.get("mode")?.as_str()? {
            "live" => SearchMode::Live,
            "snapshot" => SearchMode::Snapshot,
            _ => return None,
        };
        let title = o.get("title")?.as_str()?.trim();
        if title.is_empty() {
            return None;
        }
        Some(SearchProvider { mode, title: title.into(), kinds: strings(o.get("kinds")) })
    }
}

/// One thing a row can do. The `default` action (else the first) runs on Enter; the rest show on Ctrl+K.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SearchAction {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    /// The action vocabulary's effects (SPEC §4.3), so callers can mark outbound or destructive actions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
}

impl SearchAction {
    pub fn new(id: &str, title: &str) -> SearchAction {
        SearchAction { id: id.into(), title: title.into(), ..Default::default() }
    }

    pub fn default_action(mut self) -> SearchAction {
        self.default = true;
        self
    }

    pub fn effects(mut self, effects: &[&str]) -> SearchAction {
        self.effects = effects.iter().map(|s| s.to_string()).collect();
        self
    }
}

/// One row a provider offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchItem {
    /// Stable within the providing app.
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// `app`, `tool`, `clip`, `shelf-item`, `file`, …
    pub kind: String,
    /// An absolute path to a PNG or SVG.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Identity across apps (`app:org.mozilla.firefox`, `file:/abs/path`); rows sharing it merge ([`merge`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_key: Option<String>,
    /// The provider's own ranking, 0-100, its frecency included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<u8>,
    pub actions: Vec<SearchAction>,
}

impl SearchItem {
    pub fn new(id: &str, title: &str, kind: &str) -> SearchItem {
        SearchItem { id: id.into(), title: title.into(), kind: kind.into(), ..Default::default() }
    }

    pub fn subtitle(mut self, subtitle: &str) -> SearchItem {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn action(mut self, action: SearchAction) -> SearchItem {
        self.actions.push(action);
        self
    }

    /// The action Enter runs: the one marked `default`, else the first.
    pub fn default_action(&self) -> Option<&SearchAction> {
        self.actions.iter().find(|a| a.default).or_else(|| self.actions.first())
    }

    /// The provider's score, 0 when it gave none.
    pub fn score_or_zero(&self) -> u8 {
        self.score.unwrap_or(0)
    }

    /// Whether every required field is there: an id, a title, a kind and at least one action with an id and title.
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty()
            && !self.title.trim().is_empty()
            && !self.kind.trim().is_empty()
            && !self.actions.is_empty()
            && self.actions.iter().all(|a| !a.id.trim().is_empty() && !a.title.trim().is_empty())
            && self.score.is_none_or(|s| s <= 100)
    }

    /// Reads one item leniently: `None` when a required field is missing or has the wrong type; a malformed
    /// optional field (a relative icon path, a score above 100, keywords that aren't strings) reads as absent.
    /// Actions without an id or title are dropped; an item left with none is dropped.
    pub fn parse(value: &Value) -> Option<SearchItem> {
        let o = value.as_object()?;
        let text = |k: &str| o.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let id = text("id")?;
        let title = text("title")?;
        let kind = text("kind")?;
        let actions: Vec<SearchAction> = o.get("actions")?.as_array()?.iter().filter_map(parse_action).collect();
        if actions.is_empty() {
            return None;
        }
        let icon = text("icon").filter(|p| is_absolute_any(p));
        let score = o.get("score").and_then(Value::as_u64).filter(|s| *s <= 100).map(|s| s as u8);
        Some(SearchItem {
            id,
            title,
            subtitle: text("subtitle"),
            kind,
            icon,
            keywords: strings(o.get("keywords")),
            aliases: strings(o.get("aliases")),
            merge_key: text("mergeKey"),
            score,
            actions,
        })
    }
}

fn parse_action(value: &Value) -> Option<SearchAction> {
    let o = value.as_object()?;
    let id = o.get("id")?.as_str()?.trim();
    let title = o.get("title")?.as_str()?.trim();
    if id.is_empty() || title.is_empty() {
        return None;
    }
    Some(SearchAction {
        id: id.into(),
        title: title.into(),
        default: o.get("default").and_then(Value::as_bool).unwrap_or(false),
        effects: strings(o.get("effects")),
    })
}

/// A list of strings; anything that isn't one is skipped, and a non-array reads as empty.
fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

/// Absolute on any OS (`/x`, `C:\x`, `C:/x`, `\\server\x`): a snapshot may be read on the OS that wrote it only,
/// but readers shouldn't need to know which.
fn is_absolute_any(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with('/') || p.starts_with("\\\\") || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
}

/// Reads an array of items, dropping malformed ones.
pub fn parse_items(value: &Value) -> Vec<SearchItem> {
    value.as_array().map(|a| a.iter().filter_map(SearchItem::parse).collect()).unwrap_or_default()
}

/// Who asks (`context` in `search.query`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SearchContext {
    /// The calling app (`arcade.find`).
    #[serde(default)]
    pub source: String,
}

/// `search.query` parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SearchQuery {
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(default)]
    pub context: SearchContext,
}

impl SearchQuery {
    pub fn new(query: &str, source: &str) -> SearchQuery {
        SearchQuery { query: query.into(), limit: None, context: SearchContext { source: source.into() } }
    }

    pub fn limit(mut self, limit: u32) -> SearchQuery {
        self.limit = Some(limit);
        self
    }

    /// The limit to apply: `limit`, else 8, at least 1 and at most 20.
    pub fn effective_limit(&self) -> usize {
        self.limit.map_or(DEFAULT_LIMIT, |l| (l as usize).clamp(1, MAX_LIMIT))
    }

    /// The query trimmed, its inner whitespace collapsed to single spaces.
    pub fn normalized(&self) -> String {
        crate::rank::normalize(&self.query)
    }
}

/// `context` in `search.run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchRunContext {
    #[serde(default)]
    pub source: String,
    #[serde(default = "yes")]
    pub interactive: bool,
    #[serde(default = "user_pick")]
    pub reason: String,
}

impl Default for SearchRunContext {
    fn default() -> Self {
        SearchRunContext { source: String::new(), interactive: true, reason: REASON_USER_PICK.into() }
    }
}

fn yes() -> bool {
    true
}

fn user_pick() -> String {
    REASON_USER_PICK.into()
}

/// `search.run` as the provider's handler sees it: the item's id only, so the provider must look it up again.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchRunRequest {
    /// The picked item's id (the caller sends the item it received; only its `id` is read).
    pub item: String,
    /// The action's id.
    pub action: String,
    pub context: SearchRunContext,
}

impl SearchRunRequest {
    pub fn new(item: &str, action: &str, source: &str) -> SearchRunRequest {
        SearchRunRequest { item: item.into(), action: action.into(), context: SearchRunContext { source: source.into(), ..Default::default() } }
    }

    /// The wire parameters. The caller sends the item it received, so a provider that wants more than the id
    /// (it shouldn't) can still read it; Link only ever reads `item.id`.
    pub fn to_params(&self, item: Option<&SearchItem>) -> Value {
        let item = match item {
            Some(i) if i.id == self.item => serde_json::to_value(i).unwrap_or_else(|_| json!({"id": self.item})),
            _ => json!({"id": self.item}),
        };
        json!({"item": item, "action": self.action, "context": self.context_json()})
    }

    fn context_json(&self) -> Value {
        json!({"source": self.context.source, "interactive": self.context.interactive, "reason": self.context.reason})
    }

    /// Reads wire parameters: `item` is the item object (its `id` is used) or a bare id string. `None` when the
    /// item id or the action id is missing or empty.
    pub fn from_params(params: &Value) -> Option<SearchRunRequest> {
        let item = match params.get("item")? {
            Value::String(s) => s.trim().to_string(),
            Value::Object(o) => o.get("id")?.as_str()?.trim().to_string(),
            _ => return None,
        };
        let action = params.get("action")?.as_str()?.trim().to_string();
        if item.is_empty() || action.is_empty() {
            return None;
        }
        let context = params.get("context").cloned().and_then(|c| serde_json::from_value(c).ok()).unwrap_or_default();
        Some(SearchRunRequest { item, action, context })
    }
}

/// What a provider answers to `search.run`.
#[derive(Debug, Clone, PartialEq)]
pub enum SearchRunReply {
    /// `{done: true}`.
    Done,
    /// An `InvokeResult`, e.g. a message to show or outputs.
    Result(InvokeResult),
}

impl SearchRunReply {
    pub fn to_value(&self) -> Value {
        match self {
            SearchRunReply::Done => json!({"done": true}),
            SearchRunReply::Result(r) => serde_json::to_value(r).unwrap_or_else(|_| json!({"done": true})),
        }
    }

    pub fn from_value(value: &Value) -> SearchRunReply {
        if value.get("done").and_then(Value::as_bool) == Some(true) && value.get("outputs").is_none() && value.get("message").is_none() {
            return SearchRunReply::Done;
        }
        serde_json::from_value(value.clone()).map(SearchRunReply::Result).unwrap_or(SearchRunReply::Done)
    }
}

/// Applies the provider's own rules to its answer: drops invalid items and keeps at most `limit`.
pub fn clamp_answer(items: Vec<SearchItem>, limit: usize) -> Vec<SearchItem> {
    items.into_iter().filter(SearchItem::is_valid).take(limit).collect()
}

// ---- Snapshots --------------------------------------------------------------

/// A snapshot provider's file: `<registry>/../search/<arcade-id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub schema: u32,
    pub app: String,
    #[serde(default)]
    pub written_at: String,
    pub items: Vec<SearchItem>,
}

impl Snapshot {
    /// Reads a snapshot leniently: `None` when it isn't a JSON object with `app` and an `items` array, or is
    /// larger than [`SNAPSHOT_MAX_BYTES`]. Malformed items are dropped; more than 2000 are cut to the first 2000.
    pub fn parse(text: &str) -> Option<Snapshot> {
        if text.len() > SNAPSHOT_MAX_BYTES {
            return None;
        }
        let v: Value = serde_json::from_str(text).ok()?;
        let schema = v.get("schema").and_then(Value::as_u64).filter(|s| *s >= 1)? as u32;
        let app = v.get("app")?.as_str()?.to_string();
        let items = v.get("items").filter(|i| i.is_array())?;
        let mut items = parse_items(items);
        items.truncate(SNAPSHOT_MAX_ITEMS);
        let written_at = v.get("writtenAt").and_then(Value::as_str).unwrap_or_default().to_string();
        Some(Snapshot { schema, app, written_at, items })
    }
}

/// The folder that holds every snapshot, next to the registry (never inside it).
pub fn snapshot_dir(locations: &Locations) -> PathBuf {
    match locations.registry.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join("search"),
        _ => locations.registry.join("..").join("search"),
    }
}

/// `app`'s snapshot file.
pub fn snapshot_path(locations: &Locations, app: &str) -> PathBuf {
    snapshot_dir(locations).join(format!("{app}.json"))
}

/// Cuts `items` to the caps: invalid items dropped, at most 2000 items, and items dropped from the end until the
/// document fits in 512 KB. Returns the document text (with `writtenAt` set to `written_at`).
pub fn snapshot_document(app: &str, items: &[SearchItem], written_at: &str) -> String {
    let mut kept: Vec<&SearchItem> = items.iter().filter(|i| i.is_valid()).take(SNAPSHOT_MAX_ITEMS).collect();
    let render = |kept: &[&SearchItem]| {
        serde_json::to_string(&json!({"schema": SNAPSHOT_SCHEMA, "app": app, "writtenAt": written_at, "items": kept})).unwrap_or_default()
    };
    let mut text = render(&kept);
    if text.len() > SNAPSHOT_MAX_BYTES {
        // Each item's share of the file, so the cut is one pass, then trim the last few exactly.
        let sizes: Vec<usize> = kept.iter().map(|i| serde_json::to_string(i).map_or(0, |s| s.len() + 1)).collect();
        let overhead = render(&[]).len();
        let mut total = overhead;
        let mut n = 0;
        while n < sizes.len() && total + sizes[n] <= SNAPSHOT_MAX_BYTES {
            total += sizes[n];
            n += 1;
        }
        kept.truncate(n);
        text = render(&kept);
        while text.len() > SNAPSHOT_MAX_BYTES && !kept.is_empty() {
            kept.pop();
            text = render(&kept);
        }
    }
    text
}

/// Writes `app`'s snapshot atomically (temporary file + rename), only when its items changed. Call it off the
/// UI thread. Returns whether the file was rewritten. Items beyond the caps are left out ([`snapshot_document`]).
pub fn write_snapshot(locations: &Locations, app: &str, items: &[SearchItem]) -> io::Result<bool> {
    let path = snapshot_path(locations, app);
    let fresh = Snapshot::parse(&snapshot_document(app, items, "")).map(|s| s.items).unwrap_or_default();
    if let Some(old) = read_snapshot_file(&path) {
        if old.app == app && old.schema == SNAPSHOT_SCHEMA && old.items == fresh {
            return Ok(false);
        }
    }
    let text = snapshot_document(app, items, &crate::manifest::now_rfc3339());
    paths::write_atomic(&path, text.as_bytes(), true)?;
    Ok(true)
}

/// Removes `app`'s snapshot (Link switched off, uninstall). Missing is fine.
pub fn remove_snapshot(locations: &Locations, app: &str) -> io::Result<()> {
    match std::fs::remove_file(snapshot_path(locations, app)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Reads `app`'s snapshot; `None` when missing, unreadable, too large, malformed or written for another app.
pub fn read_snapshot(locations: &Locations, app: &str) -> Option<Snapshot> {
    read_snapshot_file(&snapshot_path(locations, app)).filter(|s| s.app == app)
}

fn read_snapshot_file(path: &Path) -> Option<Snapshot> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > SNAPSHOT_MAX_BYTES as u64 {
        return None;
    }
    Snapshot::parse(&std::fs::read_to_string(path).ok()?)
}

/// Every readable snapshot whose file name matches its `app`, sorted by app id.
pub fn read_snapshots(locations: &Locations) -> Vec<Snapshot> {
    let Ok(entries) = std::fs::read_dir(snapshot_dir(locations)) else { return Vec::new() };
    let mut out: Vec<Snapshot> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let app = name.strip_suffix(".json")?.to_string();
            if app.starts_with('.') {
                return None;
            }
            read_snapshot_file(&e.path()).filter(|s| s.app == app)
        })
        .collect();
    out.sort_by(|a, b| a.app.cmp(&b.app));
    out
}

// ---- Merging ------------------------------------------------------------------

/// A row from one provider, before merging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRow {
    /// The providing app's Link id.
    pub app: String,
    pub item: SearchItem,
}

/// An action another app offers on a merged row (shown on Ctrl+K). Run it with `search.run` on `app` with `item`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherAction {
    pub app: String,
    pub item: String,
    pub action: SearchAction,
}

/// One row after merging: the owner's item, and the other providers' actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedRow {
    pub app: String,
    pub item: SearchItem,
    pub others: Vec<OtherAction>,
}

/// Rows with the same `mergeKey` become one row: the owner is the row with the higher score (missing counts 0;
/// a tie keeps the earlier row), and the others' actions are added after its own (Ctrl+K). Rows without a
/// `mergeKey` never merge. The result keeps the order in which each merged row first appeared.
pub fn merge(rows: Vec<ProviderRow>) -> Vec<MergedRow> {
    let mut out: Vec<MergedRow> = Vec::with_capacity(rows.len());
    let mut by_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for row in rows {
        let key = row.item.merge_key.clone().filter(|k| !k.is_empty());
        let Some(key) = key else {
            out.push(MergedRow { app: row.app, item: row.item, others: Vec::new() });
            continue;
        };
        match by_key.get(&key) {
            None => {
                by_key.insert(key, out.len());
                out.push(MergedRow { app: row.app, item: row.item, others: Vec::new() });
            }
            Some(&i) => {
                let slot = &mut out[i];
                let incoming = |r: &ProviderRow| {
                    r.item.actions.iter().map(|a| OtherAction { app: r.app.clone(), item: r.item.id.clone(), action: a.clone() }).collect::<Vec<_>>()
                };
                if row.item.score_or_zero() > slot.item.score_or_zero() {
                    // The newcomer owns the row; the old owner's actions come first among the others.
                    let old = ProviderRow { app: std::mem::take(&mut slot.app), item: std::mem::take(&mut slot.item) };
                    let mut others = incoming(&old);
                    others.append(&mut slot.others);
                    slot.app = row.app;
                    slot.item = row.item;
                    slot.others = others;
                } else {
                    let mut add = incoming(&row);
                    slot.others.append(&mut add);
                }
            }
        }
    }
    out
}

// ---- Calling a provider -----------------------------------------------------

/// Asks a running live provider, giving up when `budget` (normally [`CALLER_BUDGET`]) runs out. Never call it
/// on a UI thread; paint first and add the rows when they come. `not_running` when the app isn't running (a
/// live provider is never started for a query).
pub fn query_app(locations: &Locations, app: &str, me: &PeerInfo, query: &SearchQuery, budget: Duration) -> Result<Vec<SearchItem>, LinkError> {
    let start = Instant::now();
    let mut client = crate::client::Client::connect_with(locations, app, me, budget)?;
    let left = budget.saturating_sub(start.elapsed());
    if left.is_zero() {
        return Err(LinkError::new(crate::ErrorCode::Timeout, format!("{app} didn't answer within {} ms", budget.as_millis())));
    }
    client.search_query(query, left)
}

/// Whether `value` is a usable manifest `search` field; for checkers.
pub fn provider_problem(value: &Value) -> Option<String> {
    let Some(o) = value.as_object() else { return Some("`search` is not an object".into()) };
    match o.get("mode").and_then(Value::as_str) {
        Some("live" | "snapshot") => {}
        Some(other) => return Some(format!("`search.mode` is {other:?}, not \"live\" or \"snapshot\"")),
        None => return Some("`search.mode` is missing".into()),
    }
    if o.get("title").and_then(Value::as_str).is_none_or(|t| t.trim().is_empty()) {
        return Some("`search.title` is missing or empty".into());
    }
    if let Some(k) = o.get("kinds") {
        if !k.as_array().is_some_and(|a| a.iter().all(Value::is_string)) {
            return Some("`search.kinds` is not a list of strings".into());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, score: Option<u8>, key: Option<&str>) -> SearchItem {
        let mut i = SearchItem::new(id, &format!("Title {id}"), "app").action(SearchAction::new("open", "Open").default_action());
        i.score = score;
        i.merge_key = key.map(String::from);
        i
    }

    #[test]
    fn lenient_items() {
        let v = json!({"id":"a","title":"A","kind":"app","icon":"rel/x.png","score":300,"keywords":["x",1],"actions":[{"id":"o","title":"Open"},{"id":"","title":"x"}]});
        let i = SearchItem::parse(&v).unwrap();
        assert_eq!(i.icon, None);
        assert_eq!(i.score, None);
        assert_eq!(i.keywords, vec!["x"]);
        assert_eq!(i.actions.len(), 1);
        assert_eq!(i.default_action().unwrap().id, "o");
        assert!(SearchItem::parse(&json!({"id":"a","title":"A","kind":"app","actions":[]})).is_none());
        assert!(SearchItem::parse(&json!({"id":"a","title":"A","actions":[{"id":"o","title":"O"}]})).is_none());
        assert!(SearchItem::parse(&json!({"id":"a","title":"A","kind":"app","icon":"C:\\i.png","actions":[{"id":"o","title":"O"}]})).unwrap().icon.is_some());
    }

    #[test]
    fn run_params_take_an_object_or_an_id() {
        let r = SearchRunRequest::from_params(&json!({"item":{"id":"x","title":"forged"},"action":"open"})).unwrap();
        assert_eq!((r.item.as_str(), r.action.as_str(), r.context.interactive), ("x", "open", true));
        assert_eq!(SearchRunRequest::from_params(&json!({"item":"x","action":"open"})).unwrap().item, "x");
        assert!(SearchRunRequest::from_params(&json!({"item":{"title":"no id"},"action":"open"})).is_none());
        assert!(SearchRunRequest::from_params(&json!({"item":"x","action":""})).is_none());
        let p = SearchRunRequest::new("x", "open", "arcade.find").to_params(None);
        assert_eq!(p["context"]["reason"], "user-pick");
    }

    #[test]
    fn limits() {
        assert_eq!(SearchQuery::new("a", "s").effective_limit(), 8);
        assert_eq!(SearchQuery::new("a", "s").limit(0).effective_limit(), 1);
        assert_eq!(SearchQuery::new("a", "s").limit(99).effective_limit(), 20);
    }

    #[test]
    fn merging_keeps_the_higher_score_as_owner() {
        let rows = vec![
            ProviderRow { app: "arcade.control".into(), item: item("ff", Some(40), Some("app:firefox")) },
            ProviderRow { app: "arcade.box".into(), item: item("t", None, None) },
            ProviderRow { app: "arcade.wheel".into(), item: item("slot", Some(70), Some("app:firefox")) },
        ];
        let m = merge(rows);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].app, "arcade.wheel");
        assert_eq!(m[0].others.len(), 1);
        assert_eq!(m[0].others[0].app, "arcade.control");
        assert_eq!(m[0].others[0].item, "ff");
    }

    #[test]
    fn snapshots_round_trip_and_rewrite_only_on_change() {
        let root = std::env::temp_dir().join(format!("arcade-search-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let loc = Locations::under(&root);
        let items = vec![item("a", Some(1), None), item("b", None, None)];
        assert!(write_snapshot(&loc, "arcade.control", &items).unwrap());
        assert!(!write_snapshot(&loc, "arcade.control", &items).unwrap());
        assert_eq!(read_snapshot(&loc, "arcade.control").unwrap().items, items);
        assert!(write_snapshot(&loc, "arcade.control", &items[..1]).unwrap());
        assert_eq!(read_snapshots(&loc).len(), 1);
        assert_eq!(snapshot_path(&loc, "arcade.control"), root.join("search/arcade.control.json"));
        remove_snapshot(&loc, "arcade.control").unwrap();
        remove_snapshot(&loc, "arcade.control").unwrap();
        assert!(read_snapshot(&loc, "arcade.control").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn snapshot_caps() {
        let many: Vec<SearchItem> = (0..2500).map(|n| item(&n.to_string(), None, None)).collect();
        let s = Snapshot::parse(&snapshot_document("arcade.x", &many, "")).unwrap();
        assert_eq!(s.items.len(), SNAPSHOT_MAX_ITEMS);
        let fat: Vec<SearchItem> = (0..2000).map(|n| item(&n.to_string(), None, None).subtitle(&"x".repeat(1000))).collect();
        let text = snapshot_document("arcade.x", &fat, "2026-12-12T00:00:00Z");
        assert!(text.len() <= SNAPSHOT_MAX_BYTES);
        let s = Snapshot::parse(&text).unwrap();
        assert!(s.items.len() > 400 && s.items.len() < 2000, "{}", s.items.len());
        assert_eq!(s.items[0].id, "0");
    }

    #[test]
    fn provider_field() {
        assert_eq!(SearchProvider::parse(&json!({"mode":"live","title":"Apps","kinds":["app"]})), Some(SearchProvider::live("Apps", &["app"])));
        assert_eq!(SearchProvider::parse(&json!({"mode":"push","title":"Apps"})), None);
        assert_eq!(SearchProvider::parse(&json!({"mode":"live","title":""})), None);
        assert!(provider_problem(&json!({"mode":"live","title":"Apps","kinds":[1]})).is_some());
        assert!(provider_problem(&json!({"mode":"snapshot","title":"Apps"})).is_none());
    }
}
