//! App manifests (`<registry>/<arcade-id>.json`, SPEC §3).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::content::{self, Content};
use crate::form::Form;
use crate::paths::{self, Locations};

pub const MANIFEST_SCHEMA: u32 = 1;

/// App-specific extras. Standard Open, Settings, Restart and Quit entries
/// are implied and must not be repeated here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MenuItem {
    pub id: String,
    pub title: String,
    pub kind: MenuKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
}
/// One event an app announces (§3, §4.3): its id in `app.event`, a title a person reads ("When Lens captures
/// text"), and the content type its `data` holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventInfo {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gives: Option<String>,
}

impl EventInfo {
    /// Link 1.4: `{"id":"shortcut.used","title":"<App name> shortcut pressed"}`, for apps that send
    /// [`events::SHORTCUT_USED`] when their own global shortcut fires.
    pub fn shortcut_used(app_name: &str) -> EventInfo {
        EventInfo { id: events::SHORTCUT_USED.into(), title: format!("{app_name} shortcut pressed"), gives: None }
    }
}

/// Suite-wide `app.event` ids (SPEC §4.3).
pub mod events {
    /// Link 1.4: one of the app's own global shortcuts fired; `data.text` is the shortcut's id. Tools' first-run
    /// tour listens for it to confirm each shortcut.
    pub const SHORTCUT_USED: &str = "shortcut.used";
}

fn lenient_search<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<crate::search::SearchProvider>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(crate::search::SearchProvider::parse(&v))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuKind {
    Action,
    Toggle,
    Separator,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Docs {
    pub version: String,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayHostSettings {
    pub enabled: bool,
    #[serde(default)]
    pub excluded: Vec<String>,
}
/// v0.3 fields kept separate so existing Manifest/ManifestSettings struct
/// literals remain source-compatible. Wire JSON is still one schema-1 object.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ManifestAdditions {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<MenuItem>,
    /// What this app announces with `app.event`, for other apps to act on (Box's Flows offer them as triggers).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<EventInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logs: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs: Option<Docs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<crate::receipt::InstallMethod>,
    /// Link 1.4: this app is a search provider (SPEC §4.5). Readers treat a malformed value as absent.
    #[serde(default, deserialize_with = "lenient_search", skip_serializing_if = "Option::is_none")]
    pub search: Option<crate::search::SearchProvider>,
    /// Serialized inside settings.trayHost, not at the root.
    #[serde(skip)]
    pub tray_host: Option<TrayHostSettings>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestDocument {
    pub manifest: Manifest,
    pub additions: ManifestAdditions,
}
impl From<Manifest> for ManifestDocument {
    fn from(manifest: Manifest) -> Self {
        Self { manifest, additions: ManifestAdditions::default() }
    }
}
impl ManifestDocument {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let manifest = Manifest::from_json(text)?;
        let mut additions: ManifestAdditions = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
        if let Some(host) = value.get("settings").and_then(|s| s.get("trayHost")) {
            additions.tray_host = Some(serde_json::from_value(host.clone()).map_err(|e| e.to_string())?);
        }
        Ok(Self { manifest, additions })
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("manifest document serializes")
    }
}
impl Serialize for ManifestDocument {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut value = serde_json::to_value(&self.manifest).map_err(serde::ser::Error::custom)?;
        let additions = serde_json::to_value(&self.additions).map_err(serde::ser::Error::custom)?;
        value.as_object_mut().unwrap().extend(additions.as_object().unwrap().clone());
        if let Some(host) = &self.additions.tray_host {
            value["settings"]["trayHost"] = serde_json::to_value(host).map_err(serde::ser::Error::custom)?;
        }
        value.serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for ManifestDocument {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Self::from_json(&value.to_string()).map_err(serde::de::Error::custom)
    }
}

pub fn write_document(locations: &Locations, document: &ManifestDocument) -> io::Result<bool> {
    let path = locations.manifest(&document.manifest.id);
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(mut old) = ManifestDocument::from_json(&text) {
            old.manifest.written_at = document.manifest.written_at.clone();
            if &old == document {
                return Ok(false);
            }
        }
    }
    let mut document = document.clone();
    document.manifest.written_at = now_rfc3339();
    paths::write_atomic(&path, document.to_json().as_bytes(), false)?;
    Ok(true)
}

/// Canonical Arcade IDs. Separate from the platform bundle IDs, which never change.
pub mod ids {
    pub const BOX: &str = "arcade.box";
    pub const LENS: &str = "arcade.lens";
    pub const LOOK: &str = "arcade.look";
    pub const WHEEL: &str = "arcade.wheel";
    pub const CLIPBOARD: &str = "arcade.clipboard";
    pub const TOOLS: &str = "arcade.tools";
    pub const SHELF: &str = "arcade.shelf";
    pub const FIND: &str = "arcade.find";
    pub const CONTROL: &str = "arcade.control";
    /// The apps, in the order the Connected apps page lists them.
    pub const APPS: [&str; 8] = [BOX, LENS, LOOK, WHEEL, CLIPBOARD, SHELF, FIND, CONTROL];
}

/// The display name for a canonical ID.
pub fn app_name(id: &str) -> &str {
    match id {
        ids::BOX => "Arcade Box",
        ids::LENS => "Arcade Lens",
        ids::LOOK => "Arcade Look",
        ids::WHEEL => "Arcade Wheel",
        ids::CLIPBOARD => "Arcade Clipboard",
        ids::TOOLS => "Arcade Tools",
        ids::SHELF => "Arcade Shelf",
        ids::FIND => "Arcade Find",
        ids::CONTROL => "Arcade Control",
        other => other,
    }
}

/// The app's tagline, its README one-liner (STANDARD.md §8): shown on the
/// Connected apps page, in install prompts and as Tools' summary.
pub fn app_pitch(id: &str) -> &'static str {
    match id {
        ids::BOX => "File, media, text, web and system tasks in one searchable desktop tool.",
        ids::LENS => "Select anything on screen and act on it.",
        ids::LOOK => "Press Space, see anything.",
        ids::WHEEL => "A radial launcher for the desktop. Hold a key, flick toward an action, release.",
        ids::CLIPBOARD => "An encrypted copy history, synced across your own devices.",
        ids::TOOLS => "The optional home for the Arcade apps.",
        ids::SHELF => "A floating workspace for desktop content.",
        ids::FIND => "Press a shortcut, type, and any file or folder shows up.",
        ids::CONTROL => "Apps, processes, startup, storage and system info, one shortcut away.",
        _ => "",
    }
}

/// One sentence about what this app and its peer do together, for Connected
/// apps (STANDARD §6). Unknown pairs retain the peer's canonical summary.
pub fn peer_description(app: &str, peer: &str) -> &'static str {
    match (app, peer) {
        (ids::FIND, ids::BOX) => "Run tools on files from your search.",
        (ids::FIND, ids::LENS) => "Search for files from a screen selection.",
        (ids::FIND, ids::LOOK) => "Preview files from your search.",
        (ids::FIND, ids::WHEEL) => "Open a file search from the wheel.",
        (ids::FIND, ids::CLIPBOARD) => "Send search results to your copy history.",
        (ids::FIND, ids::SHELF) => "Keep search results on a shelf.",
        (ids::FIND, ids::TOOLS) => "Manage Find's updates and shortcuts.",
        (ids::LENS, ids::BOX) => "Run Box tools and pipelines on a selection.",
        (ids::LENS, ids::LOOK) => "Preview a selection in Look.",
        (ids::LENS, ids::CLIPBOARD) => "Send a selection to your copy history.",
        (ids::LENS, ids::SHELF) => "Keep a selection on a shelf.",
        (ids::LENS, ids::FIND) => "Search your files for selected text.",
        (ids::LENS, ids::WHEEL) => "Add a selected link or file to the wheel.",
        (ids::LENS, ids::TOOLS) => "Manage Lens's updates and shortcuts.",
        (ids::LENS, ids::CONTROL) => "Find a selected app or process name in Control.",
        (ids::CONTROL, ids::BOX) => "Start Box Flows when apps are installed, removed or updated.",
        (ids::CONTROL, ids::LENS) => "Look up a selected app or process in Control.",
        (ids::CONTROL, ids::LOOK) => "See how much space a folder you preview takes.",
        (ids::CONTROL, ids::WHEEL) => "Open your apps or what's running from the wheel.",
        (ids::CONTROL, ids::CLIPBOARD) => "Copy process and system details to your history.",
        (ids::CONTROL, ids::SHELF) => "See how much space a folder on your shelf takes.",
        (ids::CONTROL, ids::FIND) => "Show a folder's size from your search.",
        (ids::CONTROL, ids::TOOLS) => "Hand Arcade apps' installs and removals to Tools.",
        (ids::BOX, ids::CONTROL) => "Open processes, system information and folder sizes in Control.",
        (ids::FIND, ids::CONTROL) => "See how much space a folder from your search takes.",
        (ids::TOOLS, ids::CONTROL) => "Manage Control's updates and shortcuts.",
        _ => app_pitch(peer),
    }
}

/// The app's OS identifier (STANDARD.md §10): bundle id, Windows
/// AppUserModelID, desktop file name and Wayland app_id / X11 WM_CLASS, such as
/// `dev.arcade.Box`. `None` for an id that isn't an Arcade app.
pub fn os_identifier(id: &str) -> Option<String> {
    let name = app_name(id).strip_prefix("Arcade ")?;
    Some(format!("dev.arcade.{name}"))
}

/// Where to get an app when Arcade Tools isn't installed.
pub fn releases_url(id: &str) -> &'static str {
    match id {
        ids::BOX => "https://github.com/qa-p1/Arcade-box/releases",
        ids::LENS => "https://github.com/qa-p1/Arcade-lens/releases",
        ids::LOOK => "https://github.com/qa-p1/arcade-look/releases",
        ids::WHEEL => "https://github.com/qa-p1/Arcade-wheel/releases",
        ids::CLIPBOARD => "https://github.com/qa-p1/Arcade-clipboard/releases",
        ids::SHELF => "https://github.com/qa-p1/Arcade-Shelf/releases",
        ids::FIND => "https://github.com/qa-p1/Arcade-Find/releases",
        ids::CONTROL => "https://github.com/qa-p1/Arcade-control/releases",
        _ => "https://github.com/qa-p1/Arcade-tools/releases",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub schema: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub link: LinkInfo,
    #[serde(default)]
    pub executable: String,
    #[serde(default)]
    pub launch: Launch,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub shortcuts: Vec<Shortcut>,
    #[serde(default)]
    pub settings: ManifestSettings,
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(default)]
    pub written_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkInfo {
    #[serde(default)]
    pub protocol: Vec<u32>,
}

impl Default for LinkInfo {
    fn default() -> Self {
        LinkInfo { protocol: crate::wire::SUPPORTED_PROTOCOLS.to_vec() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Launch {
    #[serde(default)]
    pub background: Vec<String>,
    /// Omitted when the app has no headless (one-shot) actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invoke: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shortcut {
    pub id: String,
    pub accelerator: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestSettings {
    #[serde(default = "yes")]
    pub link_enabled: bool,
}

fn yes() -> bool {
    true
}

impl Default for ManifestSettings {
    fn default() -> Self {
        ManifestSettings { link_enabled: true }
    }
}

/// One action an app exposes. The same shape is returned by `describe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub id: String,
    #[serde(default = "one")]
    pub version: u32,
    pub title: String,
    #[serde(default)]
    pub verb: String,
    #[serde(default)]
    pub accepts: Vec<String>,
    #[serde(default)]
    pub produces: Vec<String>,
    #[serde(default)]
    pub effects: Vec<String>,
    #[serde(default)]
    pub interactive: bool,
    #[serde(default = "local")]
    pub privacy: String,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default = "yes")]
    pub available: bool,
    /// Why the action is unavailable, e.g. "FFmpeg isn't installed".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The tool preset this action runs (Box), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// Types for which peers should show this action inline (Box's `link.featuredFor`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub featured_for: Vec<String>,
    /// The largest input the action takes, so callers can disable it with the reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
    /// A short grouping label for long lists ("Image", "Pipelines").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    // ---- Link 1.1 (SPEC §3, all optional; a malformed value reads as absent instead of hiding the card) ----
    /// The options form, so any caller can ask for the options (Box's catalog form format, `form::Form`).
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub options: Option<Form>,
    /// Where the action makes sense ([`surface`]). Empty: derived from `accepts` ([`Action::surfaces`]).
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub surfaces: Vec<String>,
    /// How strongly the app suggests it, per accepted type pattern (0–100). Replaces `featuredFor`.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "BTreeMap::is_empty")]
    pub rank: BTreeMap<String, u8>,
    /// Search words beyond the title ("join pdf", "combine").
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// A shared name for what the action does (`image.read-text`), so two apps doing the same job are recognized
    /// as such without a central list: both show until the user picks a default.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// Safe to run with the form's defaults straight from a menu. Never true in effect for actions that are
    /// interactive or overwrite, delete, upload, or run commands ([`Action::is_one_click`]).
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "std::ops::Not::not")]
    pub one_click: bool,
    /// The most inputs it takes at once, so callers can grey it out with the reason.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u32>,
    /// What it needs that may be missing: `engine:<name>` or `app:<arcade-id>`. Callers show "Install …".
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// Where results go by default ([`output`]).
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// Link 1.1.3: a quick answer on short text ("5 mi" → "5 mi = 8.05 km"). It answers in well under 100 ms with a
    /// one-line `message`, or fails when the text isn't for it, so a caller may run it while a menu opens
    /// ([`Action::is_live`]).
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
}

/// Reads a Link 1.1 field, or its default when the value has the wrong shape: an app's mistake in an optional field
/// must not make every reader drop its whole card.
fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).unwrap_or_default())
}

/// Where an action can be offered (SPEC §3, `surfaces`).
pub mod surface {
    pub const FILE_MENU: &str = "file-menu";
    pub const FOLDER_MENU: &str = "folder-menu";
    pub const BROWSER_IMAGE: &str = "browser-image";
    pub const BROWSER_LINK: &str = "browser-link";
    pub const BROWSER_VIDEO: &str = "browser-video";
    pub const BROWSER_AUDIO: &str = "browser-audio";
    pub const BROWSER_SELECTION: &str = "browser-selection";
    pub const BROWSER_PAGE: &str = "browser-page";
    pub const BROWSER_PDF: &str = "browser-pdf";
    pub const BROWSER_DOWNLOAD: &str = "browser-download";
    pub const PALETTE: &str = "palette";
    pub const SCREEN: &str = "screen";
    pub const ALL: [&str; 12] = [
        FILE_MENU,
        FOLDER_MENU,
        BROWSER_IMAGE,
        BROWSER_LINK,
        BROWSER_VIDEO,
        BROWSER_AUDIO,
        BROWSER_SELECTION,
        BROWSER_PAGE,
        BROWSER_PDF,
        BROWSER_DOWNLOAD,
        PALETTE,
        SCREEN,
    ];
}

/// Where results go by default (SPEC §3, `output`).
pub mod output {
    /// Next to the input, never overwriting.
    pub const BESIDE: &str = "beside";
    /// The user's (or browser's) downloads folder.
    pub const DOWNLOADS: &str = "downloads";
    /// Ask every time.
    pub const ASK: &str = "ask";
    /// Nothing is saved; the result is shown or copied.
    pub const NONE: &str = "none";
}

/// Effects that rule out running from a menu without a form or confirmation.
const NOT_ONE_CLICK: [&str; 4] = ["overwrites-files", "deletes-files", "uploads-content", "executes-commands"];

fn one() -> u32 {
    1
}

fn local() -> String {
    "local".into()
}

impl Action {
    pub fn new(id: &str, title: &str, verb: &str) -> Action {
        Action {
            id: id.into(),
            version: 1,
            title: title.into(),
            verb: verb.into(),
            privacy: "local".into(),
            platforms: vec!["linux".into(), "windows".into(), "macos".into()],
            available: true,
            ..Default::default()
        }
    }

    pub fn accepts(mut self, types: &[&str]) -> Action {
        self.accepts = types.iter().map(|s| s.to_string()).collect();
        self
    }

    pub fn produces(mut self, types: &[&str]) -> Action {
        self.produces = types.iter().map(|s| s.to_string()).collect();
        self
    }

    pub fn effects(mut self, effects: &[&str]) -> Action {
        self.effects = effects.iter().map(|s| s.to_string()).collect();
        self
    }

    pub fn interactive(mut self, yes: bool) -> Action {
        self.interactive = yes;
        self
    }

    pub fn platforms(mut self, platforms: &[&str]) -> Action {
        self.platforms = platforms.iter().map(|s| s.to_string()).collect();
        self
    }

    pub fn unavailable(mut self, reason: impl Into<String>) -> Action {
        self.available = false;
        self.reason = Some(reason.into());
        self
    }

    pub fn has_effect(&self, effect: &str) -> bool {
        self.effects.iter().any(|e| e == effect)
    }

    /// Supported on this OS (an empty list means everywhere).
    pub fn on_this_platform(&self) -> bool {
        self.platforms.is_empty() || self.platforms.iter().any(|p| p == paths::current_platform())
    }

    /// Where the action can be offered: its `surfaces`, or (when it names none) derived from what it accepts.
    /// Every action is also listed in searchable palettes.
    pub fn surfaces(&self) -> Vec<&str> {
        if !self.surfaces.is_empty() {
            return self.surfaces.iter().map(String::as_str).collect();
        }
        let mut out: Vec<&str> = Vec::new();
        let mut add = |s: &'static str| {
            if !out.contains(&s) {
                out.push(s);
            }
        };
        for a in &self.accepts {
            let t = a.split(";hint=").next().unwrap_or("").trim().trim_end_matches("[]");
            match t {
                "folder/reference" => add(surface::FOLDER_MENU),
                "text/url" => {
                    add(surface::BROWSER_LINK);
                    add(surface::BROWSER_PAGE);
                }
                "*" => {
                    add(surface::FILE_MENU);
                    add(surface::BROWSER_SELECTION);
                }
                t if t.starts_with("text/") => add(surface::BROWSER_SELECTION),
                t if t.starts_with("file/") => {
                    add(surface::FILE_MENU);
                    add(surface::BROWSER_DOWNLOAD);
                    let browser = |kind: &str| content::type_matches(t, kind) || content::type_matches(kind, t);
                    if browser("file/image") {
                        add(surface::BROWSER_IMAGE);
                    }
                    if browser("file/video") {
                        add(surface::BROWSER_VIDEO);
                    }
                    if browser("file/audio") {
                        add(surface::BROWSER_AUDIO);
                    }
                    if browser("file/pdf") {
                        add(surface::BROWSER_PDF);
                    }
                }
                t if t.starts_with("screen/") => add(surface::SCREEN),
                _ => {}
            }
        }
        add(surface::PALETTE);
        out
    }

    /// Offered on `surface`.
    pub fn on_surface(&self, surface: &str) -> bool {
        self.surfaces().contains(&surface)
    }

    /// Safe to run with defaults from a menu: marked `oneClick`, not interactive, and without an effect that needs
    /// a confirmation (SPEC §1.8).
    pub fn is_one_click(&self) -> bool {
        self.one_click && !self.interactive && !self.effects.iter().any(|e| NOT_ONE_CLICK.contains(&e.as_str()))
    }

    /// Whether a caller may run the action as a quick answer while a menu opens: it sets `live`, takes text, is not
    /// interactive, and has no effects (nothing is written, sent or run).
    pub fn is_live(&self) -> bool {
        self.live && !self.interactive && self.effects.is_empty() && self.accepts.iter().any(|a| content::type_matches(a, "text/plain"))
    }

    /// How strongly the app suggests the action for a value of type `kind` (0–100): the highest `rank` whose pattern
    /// takes `kind`; for cards without `rank`, 60 when `featuredFor` takes it, else 0.
    pub fn rank_for(&self, kind: &str) -> u8 {
        if self.rank.is_empty() {
            return if self.featured_for.iter().any(|t| content::type_matches(t, kind)) { 60 } else { 0 };
        }
        self.rank.iter().filter(|(t, _)| content::type_matches(t, kind)).map(|(_, r)| (*r).min(100)).max().unwrap_or(0)
    }

    /// Shown for `content`: available here, and accepts it. This is the
    /// ecosystem's "never show a broken entry" rule in one place.
    pub fn offer_for(&self, content: &Content) -> bool {
        self.available && self.on_this_platform() && content::accepts_content(&self.accepts, content)
    }
}

impl Manifest {
    pub fn new(id: &str, version: &str, executable: &str) -> Manifest {
        Manifest {
            schema: MANIFEST_SCHEMA,
            id: id.into(),
            name: app_name(id).into(),
            version: version.into(),
            link: LinkInfo::default(),
            executable: executable.into(),
            launch: Launch { background: vec!["--background".into()], invoke: None },
            icon: None,
            shortcuts: Vec::new(),
            settings: ManifestSettings::default(),
            actions: Vec::new(),
            written_at: String::new(),
        }
    }

    pub fn action(&self, id: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.id == id)
    }

    /// The actions a caller may show: link enabled and the action offered here.
    pub fn usable_actions(&self) -> impl Iterator<Item = &Action> {
        let enabled = self.settings.link_enabled;
        self.actions.iter().filter(move |a| enabled && a.available && a.on_this_platform())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("manifest serializes")
    }

    pub fn from_json(text: &str) -> Result<Manifest, String> {
        let m: Manifest = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if m.schema < 1 {
            return Err("manifest schema must be 1 or later".into());
        }
        if m.id.is_empty() {
            return Err("manifest has no id".into());
        }
        Ok(m)
    }

    /// The manifest's executable exists (readers ignore manifests whose doesn't).
    pub fn executable_exists(&self) -> bool {
        !self.executable.is_empty() && Path::new(&self.executable).is_file()
    }
}

/// The current UTC time as RFC 3339, without a date-time dependency.
pub fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil-from-days (Howard Hinnant), valid for the Unix era.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Writes `manifest` atomically, only if it changed (ignoring `writtenAt`).
/// Returns whether the file was rewritten.
pub fn write_manifest(locations: &Locations, manifest: &Manifest) -> io::Result<bool> {
    let path = locations.manifest(&manifest.id);
    if let Ok(existing) = std::fs::read_to_string(&path) {
        if let Ok(mut old) = Manifest::from_json(&existing) {
            old.written_at = manifest.written_at.clone();
            if &old == manifest {
                return Ok(false);
            }
        }
    }
    let mut m = manifest.clone();
    m.written_at = now_rfc3339();
    paths::write_atomic(&path, m.to_json().as_bytes(), false)?;
    Ok(true)
}

/// Removes an app's manifest (uninstallers and Arcade Tools).
pub fn remove_manifest(locations: &Locations, app_id: &str) -> io::Result<()> {
    match std::fs::remove_file(locations.manifest(app_id)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The path to advertise as this app's executable: `$APPIMAGE` for an
/// AppImage (never the temporary mount), otherwise the current executable.
pub fn current_executable() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    #[cfg(target_os = "linux")]
    if let Some(appimage) = appimage_for(&exe) {
        return appimage;
    }
    exe.to_string_lossy().into_owned()
}

/// `$APPIMAGE`, but only if `exe` really runs from that AppImage's mount
/// (`$APPDIR`). A process started by some other AppImage inherits both
/// variables and must not advertise that AppImage as itself.
#[cfg(target_os = "linux")]
fn appimage_for(exe: &Path) -> Option<String> {
    let appimage = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty())?;
    let appdir = std::env::var_os("APPDIR").filter(|v| !v.is_empty())?;
    exe.starts_with(Path::new(&appdir)).then(|| appimage.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn live_needs_text_no_window_and_no_effects() {
        let a = |v: serde_json::Value| -> Action { serde_json::from_value(v).unwrap() };
        assert!(a(serde_json::json!({"id": "u", "title": "Units", "accepts": ["text/plain"], "live": true})).is_live());
        assert!(a(serde_json::json!({"id": "u", "title": "Units", "accepts": ["text/*"], "live": true})).is_live());
        assert!(!a(serde_json::json!({"id": "u", "title": "Units", "accepts": ["text/plain"]})).is_live());
        assert!(!a(serde_json::json!({"id": "u", "title": "Units", "accepts": ["file/image"], "live": true})).is_live());
        assert!(!a(serde_json::json!({"id": "u", "title": "Units", "accepts": ["text/plain"], "live": true, "interactive": true})).is_live());
        assert!(!a(serde_json::json!({"id": "u", "title": "Units", "accepts": ["text/plain"], "live": true, "effects": ["writes-files"]})).is_live());
        // Malformed reads as absent, and an action without it writes no `live`.
        assert!(!a(serde_json::json!({"id": "u", "title": "Units", "accepts": ["text/plain"], "live": "yes"})).is_live());
        assert!(serde_json::to_value(Action::new("u", "Units", "convert")).unwrap().get("live").is_none());
    }

    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn appimage_only_for_its_own_mount() {
        // These variables are process-wide; this is the only test that reads them.
        std::env::set_var("APPIMAGE", "/home/u/Other.AppImage");
        std::env::set_var("APPDIR", "/tmp/.mount_OtherXYZ");
        assert_eq!(appimage_for(Path::new("/usr/bin/arcade-lens")), None);
        assert_eq!(appimage_for(Path::new("/tmp/.mount_OtherXYZ/usr/bin/x")).as_deref(), Some("/home/u/Other.AppImage"));
        std::env::remove_var("APPIMAGE");
        std::env::remove_var("APPDIR");
    }

    #[test]
    fn link_1_1_fields_round_trip_and_stay_out_of_old_cards() {
        let old = serde_json::json!({"id": "x.a", "title": "A", "accepts": ["file/pdf"]});
        let a: Action = serde_json::from_value(old).unwrap();
        let written = serde_json::to_value(&a).unwrap();
        for key in ["options", "surfaces", "rank", "keywords", "job", "oneClick", "maxItems", "requires", "output"] {
            assert!(written.get(key).is_none(), "{key} written for a card that doesn't use it");
        }
        let new = serde_json::json!({"id": "x.b", "title": "B", "accepts": ["file/image"], "oneClick": true,
            "options": {"version": 1, "controls": [{"key": "q", "label": "Quality", "type": "number", "default": 80}]},
            "surfaces": ["file-menu"], "rank": {"file/image": 70}, "keywords": ["shrink"], "job": "image.compress",
            "maxItems": 10, "requires": ["engine:ffmpeg"], "output": "beside"});
        let b: Action = serde_json::from_value(new.clone()).unwrap();
        assert!(b.is_one_click() && b.on_surface(surface::FILE_MENU) && !b.on_surface(surface::BROWSER_IMAGE));
        assert_eq!(b.options.as_ref().unwrap().defaults().get("q"), Some(&serde_json::json!(80)));
        let again: Action = serde_json::from_value(serde_json::to_value(&b).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&again).unwrap(), serde_json::to_value(&b).unwrap());
    }

    #[test]
    fn rfc3339_shape() {
        let t = now_rfc3339();
        assert_eq!(t.len(), 20);
        assert!(t.starts_with("20") && t.ends_with('Z'));
    }

    #[test]
    fn rewrite_only_when_changed() {
        let dir = std::env::temp_dir().join(format!("arcade-link-manifest-{}", std::process::id()));
        let loc = Locations::under(&dir);
        let mut m = Manifest::new("arcade.test", "1.0.0", "/bin/sh");
        assert!(write_manifest(&loc, &m).unwrap());
        assert!(!write_manifest(&loc, &m).unwrap());
        m.version = "1.0.1".into();
        assert!(write_manifest(&loc, &m).unwrap());
        std::fs::remove_dir_all(dir).ok();
    }
}

#[cfg(test)]
mod onboarding_tests {
    use super::*;
    #[test]
    fn lens_peer_copy_describes_the_pair_instead_of_repeating_taglines() {
        for peer in ids::APPS.iter().copied().chain([ids::TOOLS]).filter(|id| *id != ids::LENS) {
            let description = peer_description(ids::LENS, peer);
            assert!(!description.is_empty() && description.ends_with('.'), "{peer}");
            assert_ne!(description, app_pitch(peer), "{peer}");
        }
    }

    #[test]
    fn find_peer_copy_describes_the_pair_instead_of_repeating_taglines() {
        for peer in ids::APPS.iter().copied().chain([ids::TOOLS]).filter(|id| *id != ids::FIND) {
            let description = peer_description(ids::FIND, peer);
            assert!(!description.is_empty() && description.ends_with('.'));
            assert_ne!(description, app_pitch(peer));
        }
        assert_eq!(peer_description("unknown", ids::LOOK), app_pitch(ids::LOOK));
    }

    #[test]
    fn shelf_and_find_have_distinct_metadata_and_stable_ids() {
        for (id, name, repository) in [(ids::SHELF, "Arcade Shelf", "Arcade-Shelf"), (ids::FIND, "Arcade Find", "Arcade-Find")] {
            assert!(ids::APPS.contains(&id));
            assert_eq!(app_name(id), name);
            assert!(!app_pitch(id).is_empty());
            assert!(os_identifier(id).is_some_and(|os| os.starts_with("dev.arcade.")));
            assert_eq!(releases_url(id), format!("https://github.com/qa-p1/{repository}/releases"));
        }
        assert_eq!(ids::APPS.len(), 8);
    }

    #[test]
    fn control_has_metadata_and_peer_copy() {
        assert!(ids::APPS.contains(&ids::CONTROL));
        assert_eq!(app_name(ids::CONTROL), "Arcade Control");
        assert_eq!(os_identifier(ids::CONTROL).as_deref(), Some("dev.arcade.Control"));
        assert_eq!(releases_url(ids::CONTROL), "https://github.com/qa-p1/Arcade-control/releases");
        for peer in ids::APPS.iter().copied().chain([ids::TOOLS]).filter(|id| *id != ids::CONTROL) {
            let description = peer_description(ids::CONTROL, peer);
            assert!(!description.is_empty() && description.ends_with('.'), "{peer}");
            assert_ne!(description, app_pitch(peer), "{peer}");
        }
    }
}
