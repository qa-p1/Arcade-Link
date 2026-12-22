//! Arcade Template: the smallest app that meets ARCADE_APP.md. Replace the
//! window contents and the `echo` action with your app; keep the rest.

use std::process::ExitCode;
use std::sync::{Arc, OnceLock};

use arcade_link::design::egui::components::{ButtonKind, Kit};
use arcade_link::server::{Handler, InvokeContext, Reply, Server, ServerConfig};
use arcade_link::{runtime, Action, InvokeRequest, InvokeResult, LinkError, Locations, Manifest, PeerInfo};
use eframe::egui;

const ID: &str = "arcade.template";
const NAME: &str = "Arcade Template";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const USAGE: &str = "Arcade Template

USAGE
  arcade-template                 Open the window (or bring the running one forward)
  arcade-template --quit          Close the running one
  arcade-template --status        One line of JSON; never opens a window
  arcade-template --version
  arcade-template --arcade-manifest
  arcade-template --help";

fn manifest() -> Manifest {
    let mut m = Manifest::new(ID, VERSION, &arcade_link::manifest::current_executable());
    m.name = NAME.into();
    m.actions = vec![Action::new("template.echo", "Echo", "echo").accepts(&["text/*"])];
    m
}

/// What Link and the window share: the window's context, once it is open.
#[derive(Default)]
struct App {
    window: OnceLock<egui::Context>,
}

impl App {
    fn command(&self, commands: impl IntoIterator<Item = egui::ViewportCommand>) -> Result<(), LinkError> {
        let ctx = self.window.get().ok_or_else(|| LinkError::unavailable("Arcade Template is still starting"))?;
        for command in commands {
            ctx.send_viewport_cmd(command);
        }
        ctx.request_repaint();
        Ok(())
    }
}

impl Handler for App {
    fn describe(&self) -> Vec<Action> {
        manifest().actions
    }
    fn invoke(&self, req: InvokeRequest, _: &InvokeContext) -> Result<Reply, LinkError> {
        match req.action.as_str() {
            "template.echo" => Ok(Reply::Done(InvokeResult::outputs(req.inputs, "Echoed"))),
            _ => Err(LinkError::unsupported("no such action")),
        }
    }
    /// A second launch, a launcher click and Tools' Open all end here (RT-1).
    fn activate(&self) -> Result<(), LinkError> {
        self.command([egui::ViewportCommand::Minimized(false), egui::ViewportCommand::Focus])
    }
    fn quit(&self) -> Result<(), LinkError> {
        self.command([egui::ViewportCommand::Close])
    }
}

/// Asks the running instance for `method`; false when it could not be reached.
fn ask_running(method: &str) -> bool {
    let me = PeerInfo { id: ID.into(), version: VERSION.into() };
    arcade_link::Client::connect(&Locations::discover(), ID, &me).is_ok_and(|mut c| c.call(method, serde_json::json!({})).is_ok())
}

fn instance_dir() -> std::path::PathBuf {
    arcade_link::paths::app_dirs(ID).cache.join("instance")
}

fn status() -> ExitCode {
    let running = matches!(runtime::acquire_instance(&instance_dir(), "template"), Ok(None));
    println!("{}", serde_json::json!({"app": ID, "version": VERSION, "running": running}));
    if running {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    }
}

fn run() -> ExitCode {
    runtime::install_crash_reports(NAME, VERSION, runtime::crash_dir(ID));
    runtime::wait_for_predecessor(std::time::Duration::from_secs(5));
    let Ok(Some(_lock)) = runtime::acquire_instance(&instance_dir(), "template") else {
        // Another instance runs: it has the window; ask it to come forward.
        if !ask_running("app.activate") {
            eprintln!("arcade-template: it is already running, but did not answer");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    };
    let loc = Locations::discover();
    let _ = arcade_link::manifest::write_manifest(&loc, &manifest());
    let app = Arc::new(App::default());
    let _server = Server::start(ServerConfig { app: PeerInfo { id: ID.into(), version: VERSION.into() }, locations: loc }, app.clone());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("dev.arcade.Template")
            .with_title(NAME)
            .with_inner_size([560.0, 480.0])
            .with_min_inner_size([380.0, 320.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        NAME,
        options,
        Box::new(|cc| {
            design(&cc.egui_ctx);
            let _ = app.window.set(cc.egui_ctx.clone());
            runtime::trim();
            Ok(Box::new(Window::default()))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("arcade-template: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The design kit's fonts (its components need them) and colours, in the system's appearance.
fn design(ctx: &egui::Context) {
    arcade_link::design::egui::install_inter(ctx);
    arcade_link::design::egui::apply(ctx, "system", ID);
}

/// The list the window searches: replace it with your app's own.
const ITEMS: &[(&str, &str)] = &[
    ("Rename the app", "The id, the desktop id, the binary and the name, everywhere."),
    ("Declare your actions", "Each one becomes available in every other Arcade app."),
    ("Set a memory budget", "Add the app's row to ARCADE_APP.md, PERF-1."),
];

fn matching(search: &str) -> Vec<(&'static str, &'static str)> {
    let words = search.to_lowercase();
    ITEMS
        .iter()
        .copied()
        .filter(|(title, text)| words.split_whitespace().all(|w| title.to_lowercase().contains(w) || text.to_lowercase().contains(w)))
        .collect()
}

#[derive(Default)]
struct Window {
    search: String,
    opened: bool,
}

impl Window {
    fn draw(&mut self, ctx: &egui::Context) {
        // Escape goes back one step: clear the search, then close (UI-2). Taken before the search field sees it.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.search.is_empty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.search.clear();
            }
        }
        let theme = if ctx.style().visuals.dark_mode { arcade_link::design::Theme::Dark } else { arcade_link::design::Theme::Light };
        let kit = Kit::for_theme(theme, ID);
        // The design kit draws every part (UI-5): lists, rows, buttons, empty and error states.
        kit.page_with_head(ctx, NAME, "The smallest Arcade app. Replace this page with yours.", |ui| {
            let search = kit.text_input(ui, &mut self.search, "Search", None);
            if !std::mem::replace(&mut self.opened, true) {
                search.request_focus();
            }
            ui.add_space(12.0);
            let items = matching(&self.search);
            if items.is_empty() {
                let clear = kit.empty_state(ui, "search", "Nothing found", "Try other words, or clear the search.", |ui| {
                    kit.button(ui, "Clear search", ButtonKind::Default)
                });
                if clear.inner.clicked() {
                    self.search.clear();
                    search.request_focus();
                }
            } else {
                kit.list(ui, |ui| {
                    for (title, text) in items {
                        kit.row(ui, title, text, |_| ());
                    }
                });
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                kit.key_chip(ui, "Esc");
                ui.weak(if self.search.is_empty() { "Close" } else { "Clear search" });
            });
        });
    }
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.draw(ctx);
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => match runtime::relaunch_unpacked(ID, VERSION, false) {
            Some(code) => ExitCode::from(code as u8),
            None => run(),
        },
        ["--status"] => status(),
        ["--quit"] => {
            // Not running is what was asked for; only a running app that doesn't answer is a failure.
            let running = matches!(runtime::acquire_instance(&instance_dir(), "template"), Ok(None));
            if running && !ask_running("app.quit") {
                eprintln!("arcade-template: it did not answer");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        ["--version"] => {
            println!("{NAME} {VERSION}");
            ExitCode::SUCCESS
        }
        ["--arcade-manifest"] => {
            println!("{}", manifest().to_json());
            ExitCode::SUCCESS
        }
        ["--help" | "-h"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("arcade-template: unknown arguments {args:?}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_is_valid_and_describes_what_the_app_answers() {
        let m = manifest();
        assert_eq!((m.id.as_str(), m.version.as_str()), (ID, VERSION));
        assert!(serde_json::from_str::<serde_json::Value>(&m.to_json()).is_ok());
        let (declared, live): (Vec<_>, Vec<_>) =
            (m.actions.iter().map(|a| a.id.clone()).collect(), App::default().describe().into_iter().map(|a| a.id).collect());
        assert_eq!(declared, live);
    }

    #[test]
    fn before_the_window_opens_it_says_so() {
        assert!(App::default().activate().is_err());
        let app = App::default();
        let _ = app.window.set(egui::Context::default());
        assert!(app.activate().is_ok() && app.quit().is_ok());
    }

    #[test]
    fn search_matches_every_word_in_the_title_or_text() {
        assert_eq!(matching("").len(), ITEMS.len());
        assert_eq!(matching("  MEMORY perf-1 ").len(), 1);
        assert!(matching("memory nothing").is_empty());
    }

    /// Escape clears the search first and closes only then (UI-2), also while the search field has the focus.
    #[test]
    fn escape_goes_back_one_step() {
        let ctx = egui::Context::default();
        design(&ctx);
        let mut window = Window { search: "memory".into(), opened: false };
        let press = |window: &mut Window, escape: bool| {
            let events = if escape {
                vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]
            } else {
                Vec::new()
            };
            let input =
                egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(560.0, 480.0))), events, ..Default::default() };
            let out = ctx.run(input, |ctx| window.draw(ctx));
            out.viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::Close))
        };
        assert!(!press(&mut window, false));
        assert!(!press(&mut window, true));
        assert_eq!(window.search, "");
        assert!(press(&mut window, true));
    }
}
