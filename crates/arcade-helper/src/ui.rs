//! The helper's two windows, each its own short-lived process: the picker (`arcade-helper menu <files>`, the
//! file menus' "Arcade…" entry) and the progress window (`arcade-helper progress`, started by the resident).
//! Both draw with Link's design kit, like Find and Lens.

use eframe::egui::{self, Ui};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use arcade_link::catalog::Catalog;
use arcade_link::design::egui::components::{ButtonKind, Kit, Tone};
use arcade_link::design::egui::{colour, font, font_weight};
use arcade_link::design::{radius, text};
use arcade_link::form::{Control, Form};
use arcade_link::offers::{self, Item, Offer, Prefs};
use arcade_link::registry::Registry;
use arcade_link::Locations;

use crate::client::HelperClient;
use crate::ids;
use crate::integrations;
use crate::resident::{self, JobView, RunSpec};

const KIT_ID: &str = "arcade.tools";

fn window_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../design/app-icons/tools/png/64.png")).ok()
}

fn options(title: &str, size: [f32; 2], min_size: [f32; 2]) -> eframe::NativeOptions {
    let mut viewport =
        egui::ViewportBuilder::default().with_title(title).with_app_id(ids::AUMID).with_inner_size(size).with_min_inner_size(min_size).with_active(true);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    eframe::NativeOptions { viewport, ..Default::default() }
}

fn kit(ui: &Ui) -> Kit {
    Kit::new(ui, KIT_ID)
}

// ---- Picker ---------------------------------------------------------------------------------------------------

enum Page {
    List,
    Form { offer: usize, form: Form, values: Map<String, Value>, text: Map<String, Value>, error: Option<String> },
    Sending,
    Failed(String),
}

struct Picker {
    locations: Locations,
    exe: PathBuf,
    files: Vec<String>,
    offers: Vec<Offer>,
    names: Vec<String>,
    forms: Vec<Option<Form>>,
    query: String,
    page: Page,
    result: Arc<Mutex<Option<Result<(), String>>>>,
    focus: bool,
}

impl Picker {
    fn new(locations: Locations, exe: PathBuf, files: Vec<String>) -> Picker {
        let registry = Registry::load(&locations);
        let catalog = Catalog::load(&locations);
        let prefs = Prefs::load(&locations);
        let items: Vec<Item> = files
            .iter()
            .map(|f| {
                let c = crate::jobs::file_content(Path::new(f));
                Item { kind: c.kind, size: c.size, hints: Vec::new() }
            })
            .collect();
        let offers: Vec<Offer> = offers::offers(&items, "", registry.apps(), &catalog.rules, &prefs).into_iter().filter(|o| o.app != ids::HELPER_ID).collect();
        let names = offers.iter().map(|o| catalog.name(&o.app)).collect();
        let forms = offers.iter().map(|o| registry.get(&o.app).and_then(|m| resident::action_of(m, &o.reference())).and_then(|a| a.options.clone())).collect();
        Picker { locations, exe, files, offers, names, forms, query: String::new(), page: Page::List, result: Arc::new(Mutex::new(None)), focus: true }
    }

    fn send(&mut self, i: usize, values: Map<String, Value>) {
        integrations::windows::allow_foreground();
        let spec = RunSpec { reference: self.offers[i].reference(), paths: self.files.clone(), values, ..RunSpec::default() };
        let (locations, exe, result) = (self.locations.clone(), self.exe.clone(), self.result.clone());
        self.page = Page::Sending;
        std::thread::spawn(move || {
            let r =
                HelperClient::connect(&locations, &exe, "picker").and_then(|mut c| c.run(&spec)).map(|_| ()).map_err(|e| e.user_message("The Arcade helper"));
            *result.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        });
    }

    fn choose(&mut self, i: usize) {
        let o = &self.offers[i];
        if let Some(install) = o.install.clone() {
            install_requirement(&self.locations, &install, &o.app);
            return;
        }
        match self.forms[i].clone().filter(|f| !f.controls.is_empty() && !o.one_click) {
            Some(form) => {
                let values = form.defaults();
                let text = values.iter().map(|(k, v)| (k.clone(), Value::String(as_text(v)))).collect();
                self.page = Page::Form { offer: i, form, values, text, error: None };
            }
            None => self.send(i, Map::new()),
        }
    }

    fn list(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let k = kit(ui);
        let what = if self.files.len() == 1 {
            Path::new(&self.files[0]).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            format!("{} items", self.files.len())
        };
        k.page_head(ui, "What do you want to do?", &what);
        let search = k.text_input(ui, &mut self.query, "Search actions", None);
        if self.focus {
            search.request_focus();
            self.focus = false;
        }
        ui.add_space(8.0);
        let q = self.query.to_lowercase();
        let shown: Vec<usize> = (0..self.offers.len())
            .filter(|&i| q.is_empty() || self.offers[i].title.to_lowercase().contains(&q) || self.names[i].to_lowercase().contains(&q))
            .collect();
        if shown.is_empty() {
            k.empty_state(
                ui,
                "search",
                "Nothing here",
                if self.offers.is_empty() {
                    "No installed Arcade app works with this. Arcade Tools can add more apps."
                } else {
                    "No action matches your search."
                },
                |_| {},
            );
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut picked = None;
        let mut reload = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            let mut other_shown = false;
            for (n, &i) in shown.iter().enumerate() {
                let o = &self.offers[i];
                if o.other && !other_shown {
                    k.section_head(ui, "Other apps");
                    other_shown = true;
                }
                let description = match (&o.install, &o.reason) {
                    (Some(_), _) => format!("Install what it needs · {}", self.names[i]),
                    (None, Some(r)) => format!("{r} · {}", self.names[i]),
                    _ => self.names[i].clone(),
                };
                let usable = o.enabled || o.install.is_some();
                // The whole row is the button; "Always use this" inside it stays its own button.
                let sense = if usable { egui::Sense::click() } else { egui::Sense::hover() };
                let row = ui.scope_builder(egui::UiBuilder::new().sense(sense), |ui| {
                    if !usable {
                        ui.disable();
                    }
                    k.row(ui, &o.title, &description, |ui| {
                        (o.choose && k.button_state(ui, "Always use this", ButtonKind::Ghost, true, false, true).clicked()).then_some(true)
                    })
                    .inner
                });
                if row.inner == Some(true) {
                    if let Some(job) = &o.job {
                        let mut prefs = Prefs::load(&self.locations);
                        prefs.defaults.insert(job.clone(), o.reference());
                        prefs.save(&self.locations).ok();
                        reload = true;
                    }
                } else if usable && (row.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() || (enter && n == 0)) {
                    picked = Some(i);
                }
            }
        });
        if reload {
            // The default changed which entries are preferred and which go under "Other apps".
            let query = std::mem::take(&mut self.query);
            *self = Picker::new(self.locations.clone(), self.exe.clone(), std::mem::take(&mut self.files));
            self.query = query;
            self.focus = false;
        }
        if let Some(i) = picked {
            self.choose(i);
            ctx.request_repaint();
        }
    }

    fn form(&mut self, ui: &mut Ui) {
        let k = kit(ui);
        let Page::Form { offer, form, values, text, error } = &mut self.page else { return };
        let o = &self.offers[*offer];
        k.page_head(ui, &o.title, &self.names[*offer]);
        let snapshot = values.clone();
        let (basic, advanced): (Vec<&Control>, Vec<&Control>) = form.controls.iter().filter(|c| c.visible(&snapshot)).partition(|c| !c.advanced);
        for c in basic {
            control(ui, &k, c, values, text);
        }
        if !advanced.is_empty() {
            k.disclosure(ui, "advanced", "More options", |ui| {
                for c in &advanced {
                    control(ui, &k, c, values, text);
                }
            });
        }
        if let Some(e) = error {
            k.notice(ui, e, Tone::Danger);
        }
        let (mut run, mut back) = (false, false);
        k.dialog_actions(ui, |ui| {
            back = k.button(ui, "Back", ButtonKind::Default).clicked();
            run = k.button(ui, "Run", ButtonKind::Primary).clicked();
        });
        if back {
            self.page = Page::List;
        } else if run {
            let mut merged = values.clone();
            for (key, v) in text.iter() {
                merged.insert(key.clone(), v.clone());
            }
            match form.resolve(&merged) {
                Ok(_) => {
                    let i = *offer;
                    self.send(i, merged);
                }
                Err(e) => *error = Some(e),
            }
        }
    }
}

fn as_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// One form control. Text-like values live in `text` while typed; `values` holds the rest.
fn control(ui: &mut Ui, k: &Kit, c: &Control, values: &mut Map<String, Value>, text: &mut Map<String, Value>) {
    match c.kind.as_str() {
        "toggle" => {
            let mut on = values.get(&c.key).and_then(Value::as_bool).unwrap_or(false);
            if k.switch_row(ui, &mut on, &c.label, c.help.as_deref().unwrap_or("")).changed() {
                values.insert(c.key.clone(), Value::Bool(on));
            }
        }
        "select" => {
            let choices: Vec<(Value, &str)> = c.choices.iter().map(|ch| (ch.value.clone(), ch.label.as_str())).collect();
            let mut v = values.get(&c.key).cloned().unwrap_or(Value::Null);
            k.row(ui, &c.label, c.help.as_deref().unwrap_or(""), |ui| {
                if k.select(ui, &c.key, &mut v, &choices).changed() {
                    values.insert(c.key.clone(), v.clone());
                }
            });
        }
        "number" | "text" | "password" | "directory" | "file" | "color" => {
            let mut s = text.get(&c.key).map(as_text).unwrap_or_default();
            k.row(ui, &c.label, c.help.as_deref().unwrap_or(""), |ui| {
                let edit =
                    egui::TextEdit::singleline(&mut s).password(c.kind == "password").hint_text(c.placeholder.as_deref().unwrap_or("")).desired_width(180.0);
                if ui.add(edit).changed() {
                    let v = if c.kind == "number" {
                        s.trim().parse::<f64>().ok().and_then(serde_json::Number::from_f64).map(Value::Number).unwrap_or(Value::String(s.clone()))
                    } else {
                        Value::String(s.clone())
                    };
                    values.insert(c.key.clone(), v.clone());
                    text.insert(c.key.clone(), v);
                }
            });
        }
        // Unknown control types keep the app's default (SPEC §3).
        _ => {}
    }
}

/// "Install …": an app through Arcade Tools, an engine through the app that needs it (its own settings install it).
fn install_requirement(locations: &Locations, need: &str, owner: &str) {
    let me = arcade_link::wire::PeerInfo { id: ids::HELPER_ID.into(), version: env!("CARGO_PKG_VERSION").into() };
    let app = need.strip_prefix("app:").unwrap_or(owner);
    if arcade_link::client::request_install(locations, &me, app).is_err() {
        open::that_detached(Catalog::load(locations).releases_url(app)).ok();
    }
}

impl eframe::App for Picker {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if let Some(r) = self.result.lock().unwrap_or_else(|e| e.into_inner()).take() {
            match r {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.page = Page::Failed(e),
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| match &self.page {
            Page::List => self.list(ui, ctx),
            Page::Form { .. } => self.form(ui),
            Page::Sending => {
                ui.centered_and_justified(|ui| ui.spinner());
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            Page::Failed(e) => {
                let k = kit(ui);
                k.notice(ui, e, Tone::Danger);
                if k.button(ui, "Close", ButtonKind::Default).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        });
    }
}

/// Runs the picker; the process exit code.
pub fn picker(locations: Locations, exe: PathBuf, files: Vec<String>) -> i32 {
    integrations::windows::set_process_aumid();
    let app = Picker::new(locations, exe, files);
    let r = eframe::run_native(
        "Arcade",
        options("Arcade", [440.0, 520.0], [360.0, 260.0]),
        Box::new(|cc| {
            arcade_link::design::egui::install_inter(&cc.egui_ctx);
            arcade_link::design::egui::apply(&cc.egui_ctx, "system", KIT_ID);
            cc.egui_ctx.style_mut(|s| s.interaction.selectable_labels = false);
            Ok(Box::new(app))
        }),
    );
    i32::from(r.is_err())
}

// ---- Progress window ------------------------------------------------------------------------------------------

/// Readable presentation of a job's text outputs (Compare JSON, Lens findings, OCR or plain text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormattedText {
    pub summary: String,
    pub body: Option<String>,
    pub copy: String,
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx + 1 < UNITS.len() {
        val /= 1024.0;
        idx += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

fn format_compare_json(v: &Value) -> Option<FormattedText> {
    let mode = v.get("mode").and_then(Value::as_str)?;
    match mode {
        "files" => {
            let identical = v.get("identical").and_then(Value::as_bool)?;
            let items = v.get("items").and_then(Value::as_array)?;
            let parts: Vec<String> = items
                .iter()
                .map(|item| {
                    let name = item.get("name").and_then(Value::as_str).unwrap_or("file");
                    match item.get("size").and_then(Value::as_u64) {
                        Some(sz) => format!("{name} {}", format_bytes(sz)),
                        None => name.to_string(),
                    }
                })
                .collect();
            let joined = if parts.len() == 2 { parts.join(" vs ") } else { parts.join(", ") };
            let prefix = if identical { "Identical" } else { "Different" };
            let summary = if joined.is_empty() { prefix.to_string() } else { format!("{prefix}: {joined}") };
            let detail_lines: Vec<String> = items
                .iter()
                .map(|item| {
                    let name = item.get("name").and_then(Value::as_str).unwrap_or("file");
                    let size = item.get("size").and_then(Value::as_u64).map(format_bytes).unwrap_or_default();
                    let hash = item.get("blake3").and_then(Value::as_str).map(|h| &h[..h.len().min(12)]);
                    match (size.is_empty(), hash) {
                        (false, Some(h)) => format!("{name} · {size} · {h}…"),
                        (false, None) => format!("{name} · {size}"),
                        (true, Some(h)) => format!("{name} · {h}…"),
                        (true, None) => name.to_string(),
                    }
                })
                .collect();
            let body = (!detail_lines.is_empty()).then(|| detail_lines.join("\n"));
            let copy = match &body {
                Some(b) => format!("{summary}\n{b}"),
                None => summary.clone(),
            };
            Some(FormattedText { summary, body, copy })
        }
        "folders" => {
            let count = v.get("differentCount").and_then(Value::as_u64)?;
            if count == 0 {
                return Some(FormattedText { summary: "Identical folders".into(), body: None, copy: "Identical folders".into() });
            }
            let summary = format!("Different: {count} item{} differ", if count == 1 { "" } else { "s" });
            let mut lines = Vec::new();
            if let Some(diffs) = v.get("differences").and_then(Value::as_array) {
                for diff in diffs.iter().take(20) {
                    let path = diff.get("path").and_then(Value::as_str).unwrap_or("(unknown)");
                    let status = match diff.get("status").and_then(Value::as_str) {
                        Some("only-some") => "only in one folder",
                        Some(other) => other,
                        None => "different",
                    };
                    lines.push(format!("{path} ({status})"));
                }
                if diffs.len() > 20 {
                    lines.push(format!("… and {} more", diffs.len() - 20));
                }
            }
            let body = (!lines.is_empty()).then(|| lines.join("\n"));
            let copy = match &body {
                Some(b) => format!("{summary}\n{b}"),
                None => summary.clone(),
            };
            Some(FormattedText { summary, body, copy })
        }
        _ => None,
    }
}

fn format_findings_json(v: &Value) -> Option<FormattedText> {
    let arr = v.as_array()?;
    if arr.is_empty() {
        return Some(FormattedText { summary: "Nothing recognized".into(), body: None, copy: "Nothing recognized".into() });
    }
    if !arr.iter().all(|item| item.is_object() && (item.get("capability").is_some() || item.get("summary").is_some())) {
        return None;
    }
    let lines: Vec<String> = arr
        .iter()
        .filter_map(|item| {
            item.get("text")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| item.get("summary").and_then(Value::as_str).filter(|s| !s.trim().is_empty()))
                .map(str::to_string)
        })
        .collect();
    if lines.is_empty() {
        return Some(FormattedText { summary: "Nothing recognized".into(), body: None, copy: "Nothing recognized".into() });
    }
    Some(format_plain_text(&lines.join("\n")))
}

fn format_plain_text(raw: &str) -> FormattedText {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return FormattedText { summary: "Done".into(), body: None, copy: String::new() };
    }
    let first_line = trimmed.lines().find(|l| !l.trim().is_empty()).unwrap_or(trimmed).trim();
    let multi_line = trimmed.contains('\n');
    let max_summary_chars = 88;
    let summary = if first_line.chars().count() > max_summary_chars {
        let mut s: String = first_line.chars().take(max_summary_chars - 1).collect();
        s.push('…');
        s
    } else {
        first_line.to_string()
    };
    let body = if multi_line || first_line.chars().count() > max_summary_chars { Some(trimmed.to_string()) } else { None };
    FormattedText { summary, body, copy: trimmed.to_string() }
}

/// Formats one or more text results from a finished job for display and clipboard copy.
pub fn format_texts(texts: &[String]) -> FormattedText {
    if texts.len() == 1 {
        if let Ok(v) = serde_json::from_str::<Value>(texts[0].trim()) {
            if let Some(formatted) = format_compare_json(&v).or_else(|| format_findings_json(&v)) {
                return formatted;
            }
        }
    }
    format_plain_text(&texts.join("\n"))
}

fn should_auto_close(jobs: &[JobView], gone: bool, hovered: bool) -> bool {
    let busy = jobs.iter().any(|j| !j.finished());
    let failed = jobs.iter().any(|j| j.status == "failed");
    let has_text = jobs.iter().any(|j| j.status == "done" && !j.texts.is_empty());
    gone || (!busy && !failed && !has_text && !hovered)
}

fn notification_body(j: &JobView) -> String {
    if j.status == "done" {
        if !j.texts.is_empty() {
            format_texts(&j.texts).summary
        } else {
            format!("{} finished.", j.title)
        }
    } else {
        j.message.clone()
    }
}

fn send_notification(locations: &Locations, title: &str, body: &str) {
    #[cfg(target_os = "windows")]
    {
        let icon = resident::ensure_helper_icon(locations);
        integrations::windows::ensure_aumid_registration(icon.as_deref()).ok();
        notify_rust::Notification::new().app_id(ids::AUMID).appname("Arcade").summary(title).body(body).show().ok();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = locations;
        notify_rust::Notification::new().appname("Arcade").summary(title).body(body).show().ok();
    }
}

#[derive(Default)]
struct Shared {
    jobs: Vec<JobView>,
    gone: bool,
}

struct Progress {
    locations: Locations,
    exe: PathBuf,
    shared: Arc<Mutex<Shared>>,
    folders: std::collections::HashMap<u64, String>,
    copied_at: std::collections::HashMap<u64, Instant>,
    calm_since: Option<Instant>,
    seen_done: Vec<u64>,
    seen_ids: Vec<u64>,
    focus_pending: bool,
    brought_to_front: bool,
}

impl Progress {
    fn act(&self, f: impl FnOnce(&mut HelperClient) + Send + 'static) {
        let (locations, exe) = (self.locations.clone(), self.exe.clone());
        std::thread::spawn(move || {
            if let Ok(mut c) = HelperClient::connect(&locations, &exe, "progress") {
                f(&mut c);
            }
        });
    }

    fn job(&mut self, ui: &mut Ui, j: &JobView, index: usize) {
        let k = kit(ui);
        let p = k.palette;
        if index > 0 {
            ui.add_space(4.0);
            let x = ui.available_rect_before_wrap().x_range();
            ui.painter().hline(x, ui.cursor().top(), egui::Stroke::new(1.0_f32, colour(p.line)));
            ui.add_space(6.0);
        }
        let formatted = (j.status == "done" && !j.texts.is_empty()).then(|| format_texts(&j.texts));
        let count = if j.inputs > 1 { format!(" · {} items", j.inputs) } else { String::new() };
        let status = match j.status.as_str() {
            "queued" => "Waiting".to_string(),
            "ask" => "Where should the result go?".to_string(),
            "running" if !j.message.is_empty() => j.message.clone(),
            "running" => "Working…".to_string(),
            "done" if !j.message.is_empty() && !j.files.is_empty() => j.message.clone(),
            "done" if j.files.len() == 1 => {
                format!("Saved {}", Path::new(&j.files[0]).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            }
            "done" if j.files.len() > 1 => format!("Saved {} files", j.files.len()),
            "done" if formatted.is_some() => "Done".to_string(),
            "done" => "Done".to_string(),
            "failed" => j.message.clone(),
            _ => "Cancelled".to_string(),
        };
        let subtitle = format!("{}{count} · {status}", j.app);
        let id = j.id;
        let just_copied = self.copied_at.get(&id).is_some_and(|t| t.elapsed() < Duration::from_secs(2));
        if just_copied {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            // Full-width wrapped title so long action names like "File / Folder Compare" are never truncated.
            ui.add(egui::Label::new(egui::RichText::new(&j.title).font(font_weight(text::BODY.size, 500)).color(colour(p.text))).wrap());
            ui.add(egui::Label::new(egui::RichText::new(&subtitle).font(font(text::SMALL)).color(colour(p.muted))).wrap());
            if let Some(ref fmt) = formatted {
                egui::Frame::new()
                    .fill(colour(p.sunken))
                    .stroke(egui::Stroke::new(1.0_f32, colour(p.line)))
                    .corner_radius(egui::CornerRadius::same(radius::SM as u8))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical().id_salt(("job-result", id)).max_height(140.0).show(ui, |ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(&fmt.summary).font(font_weight(text::BODY.size, 500)).color(colour(p.text)))
                                    .wrap()
                                    .selectable(true),
                            );
                            if let Some(ref body) = fmt.body {
                                ui.add_space(4.0);
                                ui.add(egui::Label::new(egui::RichText::new(body).font(font(text::SMALL)).color(colour(p.muted))).wrap().selectable(true));
                            }
                        });
                    });
            }
            ui.horizontal_wrapped(|ui| match j.status.as_str() {
                "queued" | "running" => {
                    if k.button_state(ui, "Cancel", ButtonKind::Ghost, true, false, true).clicked() {
                        self.act(move |c| {
                            c.cancel(id).ok();
                        });
                    }
                }
                "done" => {
                    if let Some(first) = j.files.first().cloned() {
                        if k.button_state(ui, "Open", ButtonKind::Ghost, true, false, true).clicked() {
                            open::that_detached(&first).ok();
                        }
                        if k.button_state(ui, "Show in folder", ButtonKind::Ghost, true, false, true).clicked() {
                            if let Some(dir) = Path::new(&first).parent() {
                                open::that_detached(dir).ok();
                            }
                        }
                    }
                    if let Some(ref fmt) = formatted {
                        let label = if just_copied { "Copied" } else { "Copy" };
                        if k.button_state(ui, label, ButtonKind::Default, true, false, true).clicked() {
                            ui.ctx().copy_text(fmt.copy.clone());
                            self.copied_at.insert(id, Instant::now());
                        }
                    }
                }
                "failed" => {
                    k.badge(ui, "Failed", Tone::Danger);
                }
                _ => {}
            });
        });
        if j.status == "running" {
            ui.add(egui::ProgressBar::new(j.fraction.unwrap_or(0.0)).animate(j.fraction.is_none()));
        }
        if j.status == "ask" {
            let folder = self.folders.entry(id).or_insert_with(|| crate::jobs::downloads_dir().to_string_lossy().into_owned());
            k.text_input(ui, folder, "Folder", None);
            let chosen = folder.clone();
            let (mut save, mut cancel) = (false, false);
            ui.horizontal(|ui| {
                cancel = k.button(ui, "Cancel", ButtonKind::Default).clicked();
                save = k.button(ui, "Save here", ButtonKind::Primary).clicked();
            });
            if save {
                self.act(move |c| {
                    c.answer(id, Some(Path::new(&chosen))).ok();
                });
            } else if cancel {
                self.act(move |c| {
                    c.answer(id, None).ok();
                });
            }
        }
    }
}

impl eframe::App for Progress {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (jobs, gone) = {
            let s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            (s.jobs.clone(), s.gone)
        };
        let has_new_job = jobs.iter().any(|j| !self.seen_ids.contains(&j.id));
        if has_new_job {
            for j in &jobs {
                if !self.seen_ids.contains(&j.id) {
                    self.seen_ids.push(j.id);
                }
            }
            self.focus_pending = true;
            self.brought_to_front = false;
        }
        if self.focus_pending {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.focus_pending = false;
        }
        if !self.brought_to_front {
            if integrations::windows::bring_current_process_window_to_front() {
                self.brought_to_front = true;
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        // A system notification for each job that finishes while the window isn't in front. The browser extension
        // tells about its own jobs, with their results, so those aren't announced twice.
        let focused = ctx.input(|i| i.focused);
        let fresh: Vec<&JobView> = jobs.iter().filter(|j| j.finished() && !self.seen_done.contains(&j.id)).collect();
        for j in fresh {
            self.seen_done.push(j.id);
            if !focused && j.status != "cancelled" && j.origin != "browser" {
                let body = notification_body(j);
                send_notification(&self.locations, &j.title, &body);
            }
        }
        let busy = jobs.iter().any(|j| !j.finished());
        if ctx.input(|i| i.viewport().close_requested()) {
            self.act(|c| {
                c.dismiss(None).ok();
            });
        }
        if !busy && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.act(|c| {
                c.dismiss(None).ok();
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let hovered = ctx.input(|i| i.pointer.has_pointer());
        // Close a few seconds after everything finished well, unless the pointer is on the window
        // or a finished job has text output for the user to read/copy.
        if should_auto_close(&jobs, gone, hovered) {
            let since = *self.calm_since.get_or_insert_with(Instant::now);
            if gone || since.elapsed() > Duration::from_secs(if jobs.is_empty() { 2 } else { 6 }) {
                self.act(|c| {
                    c.dismiss(None).ok();
                });
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint_after(Duration::from_millis(500));
        } else {
            self.calm_since = None;
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            let k = kit(ui);
            let mut clear = false;
            k.page_head_with(ui, "Arcade", if busy { "Working on your files" } else { "Finished" }, |ui| {
                // Always drawn, so the heading's measured layout never changes size.
                let any_finished = jobs.iter().any(JobView::finished);
                clear = k.button_state(ui, "Clear finished", ButtonKind::Ghost, any_finished, false, true).clicked();
            });
            if clear {
                self.act(|c| {
                    c.dismiss(None).ok();
                });
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (index, j) in jobs.iter().enumerate() {
                    self.job(ui, j, index);
                }
            });
        });
    }
}

/// Runs the progress window until the jobs are done and it closes; the process exit code.
pub fn progress(locations: Locations, exe: PathBuf) -> i32 {
    integrations::windows::set_process_aumid();
    let shared = Arc::new(Mutex::new(Shared::default()));
    let app = Progress {
        locations: locations.clone(),
        exe: exe.clone(),
        shared: shared.clone(),
        folders: Default::default(),
        copied_at: Default::default(),
        calm_since: None,
        seen_done: Vec::new(),
        seen_ids: Vec::new(),
        focus_pending: true,
        brought_to_front: false,
    };
    let r = eframe::run_native(
        "Arcade",
        options("Arcade", [480.0, 360.0], [380.0, 240.0]),
        Box::new(move |cc| {
            arcade_link::design::egui::install_inter(&cc.egui_ctx);
            arcade_link::design::egui::apply(&cc.egui_ctx, "system", KIT_ID);
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || follow(locations, exe, shared, ctx));
            Ok(Box::new(app))
        }),
    );
    i32::from(r.is_err())
}

/// Follows the resident's jobs (long-polling; the resident answers as soon as something changes).
fn follow(locations: Locations, exe: PathBuf, shared: Arc<Mutex<Shared>>, ctx: egui::Context) {
    let mut since = 0;
    let mut failures = 0;
    loop {
        match HelperClient::connect(&locations, &exe, "progress").and_then(|mut c| loop {
            let (rev, jobs) = c.jobs(since, Duration::from_secs(20), true)?;
            since = rev;
            shared.lock().unwrap_or_else(|e| e.into_inner()).jobs = jobs;
            ctx.request_repaint();
        }) {
            Ok(()) => {}
            Err(_) => {
                failures += 1;
                if failures > 3 {
                    shared.lock().unwrap_or_else(|e| e.into_inner()).gone = true;
                    ctx.request_repaint();
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_window_icon_decodes_cleanly() {
        let icon = window_icon().expect("Arcade Tools 64px PNG should decode");
        assert_eq!(icon.width, 64);
        assert_eq!(icon.height, 64);
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
    }

    #[test]
    fn format_texts_renders_file_compare_different_and_identical() {
        let diff = r#"{"mode":"files","identical":false,"items":[{"name":"a.txt","size":30,"blake3":"abcdef1234567890"},{"name":"b.txt","size":28,"blake3":"9999991234567890"}]}"#;
        let f = format_texts(&[diff.into()]);
        assert_eq!(f.summary, "Different: a.txt 30 B vs b.txt 28 B");
        let body = f.body.expect("detail lines");
        assert!(body.contains("a.txt · 30 B · abcdef123456…"), "{body}");
        assert!(body.contains("b.txt · 28 B · 999999123456…"), "{body}");
        assert!(f.copy.starts_with("Different: a.txt 30 B vs b.txt 28 B\n"));

        let same = r#"{"mode":"files","identical":true,"items":[{"name":"a.txt","size":30,"blake3":"abcdef1234567890"},{"name":"b.txt","size":30,"blake3":"abcdef1234567890"}]}"#;
        let f = format_texts(&[same.into()]);
        assert_eq!(f.summary, "Identical: a.txt 30 B vs b.txt 30 B");
    }

    #[test]
    fn format_texts_renders_folder_compare_and_plain_ocr_text() {
        let folders =
            r#"{"mode":"folders","differentCount":2,"differences":[{"path":"sub/x.txt","status":"changed"},{"path":"only.txt","status":"only-some"}]}"#;
        let f = format_texts(&[folders.into()]);
        assert_eq!(f.summary, "Different: 2 items differ");
        let body = f.body.expect("folder diff list");
        assert!(body.contains("sub/x.txt (changed)"), "{body}");
        assert!(body.contains("only.txt (only in one folder)"), "{body}");

        let same_folders = r#"{"mode":"folders","differentCount":0,"differences":[]}"#;
        assert_eq!(format_texts(&[same_folders.into()]).summary, "Identical folders");

        let ocr = format_texts(&["Line one\nLine two".into()]);
        assert_eq!(ocr.summary, "Line one");
        assert_eq!(ocr.body.as_deref(), Some("Line one\nLine two"));
        assert_eq!(ocr.copy, "Line one\nLine two");

        let short = format_texts(&["#5a5a5a".into()]);
        assert_eq!(short.summary, "#5a5a5a");
        assert_eq!(short.body, None);
        assert_eq!(short.copy, "#5a5a5a");
    }

    #[test]
    fn progress_does_not_auto_close_when_text_result_is_present() {
        let file_done = JobView { id: 1, status: "done".into(), files: vec!["out.webp".into()], ..JobView::default() };
        assert!(should_auto_close(std::slice::from_ref(&file_done), false, false));
        assert!(!should_auto_close(std::slice::from_ref(&file_done), false, true));

        let text_done = JobView { id: 2, status: "done".into(), texts: vec!["Different".into()], ..JobView::default() };
        assert!(!should_auto_close(std::slice::from_ref(&text_done), false, false));
        assert!(should_auto_close(std::slice::from_ref(&text_done), true, false));
    }
}
