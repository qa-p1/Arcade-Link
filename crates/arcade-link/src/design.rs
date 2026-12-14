//! The Arcade design kit for Rust UIs (feature `design`; STANDARD.md §1-4).
//!
//! Every value comes from `design/tokens.json` through `design/generate.py`
//! ([`tokens`] is generated). Softbuffer/tiny-skia surfaces use [`palette`] and
//! [`ICONS`]; egui apps call [`egui::apply`] (feature `design-egui`).
//!
//! ```
//! use arcade_link::design::{palette, Theme};
//! let p = palette(Theme::Dark, "arcade.find");
//! assert_eq!(p.accent, 0x84CC16);
//! ```

#[cfg(feature = "design-egui")]
pub mod egui;
pub mod format;
#[rustfmt::skip]
mod tokens;

pub use tokens::{motion, radius, size, text, ACCENTS, ICONS, SPACE};

/// [`egui::apply`] under the name the overhaul specs use.
#[cfg(feature = "design-egui")]
pub use self::egui::apply as apply_egui;

/// Light or dark: the resolved theme, after the app's Appearance setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Theme {
    Light,
    Dark,
}

impl Theme {
    /// Resolves an Appearance setting (`"system"`, `"light"` or `"dark"`)
    /// against the system preference. Unknown values follow the system.
    pub fn resolve(setting: &str, system_dark: bool) -> Theme {
        match setting {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ if system_dark => Theme::Dark,
            _ => Theme::Light,
        }
    }

    pub fn is_dark(self) -> bool {
        self == Theme::Dark
    }
}

/// One theme's colours with one app's accent. Colours are `0xRRGGBB`, except
/// `scrim`, which is `0xRRGGBBAA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub bg: u32,
    pub panel: u32,
    pub sunken: u32,
    pub hover: u32,
    pub line: u32,
    pub line_strong: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub ok: u32,
    pub ok_soft: u32,
    pub warn: u32,
    pub warn_soft: u32,
    pub danger: u32,
    pub danger_soft: u32,
    pub scrim: u32,
    /// Switch knobs.
    pub knob: u32,
    /// Text on a filled status colour (the destructive button).
    pub on_fill: u32,
    pub accent: u32,
    pub accent_text: u32,
    pub accent_soft: u32,
}

/// Readable text/action-icon colours on neutral and soft component surfaces.
/// Fill colours remain in [`Palette`]; these foregrounds meet 4.5:1 in both
/// themes, including hovered and sunken controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ink {
    pub ok: u32,
    pub warn: u32,
    pub danger: u32,
    pub accent: u32,
}

/// Text colours for `app_id` (unknown IDs use Tools, as [`palette`] does).
pub fn ink(theme: Theme, app_id: &str) -> Ink {
    let row = tokens::INKS.iter().find(|(id, _)| *id == app_id).unwrap_or(&tokens::INKS[0]);
    row.1[usize::from(theme.is_dark())]
}

/// The shared neutrals and status colours of one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Base {
    bg: u32,
    panel: u32,
    sunken: u32,
    hover: u32,
    line: u32,
    line_strong: u32,
    text: u32,
    muted: u32,
    faint: u32,
    knob: u32,
    on_fill: u32,
    scrim: u32,
    ok: u32,
    ok_soft: u32,
    warn: u32,
    warn_soft: u32,
    danger: u32,
    danger_soft: u32,
}

/// One app's accent in both themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accent {
    pub app_id: &'static str,
    pub light: u32,
    pub dark: u32,
    pub text_light: u32,
    pub text_dark: u32,
    pub soft_light: u32,
    pub soft_dark: u32,
}

/// A type-scale entry: size and line height in px, CSS weight, tracking in em.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeStyle {
    pub size: f32,
    pub line: f32,
    pub weight: u16,
    pub tracking: f32,
}

/// An icon on the 24×24 grid as flat path operations: `0 x y` move, `1 x y`
/// line, `2 x1 y1 x2 y2 x y` cubic, `3` close. Draw with a 1.5 stroke, round
/// caps and joins, or fill it when `filled`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Icon {
    pub name: &'static str,
    pub filled: bool,
    pub ops: &'static [f32],
}

/// A drawing command decoded from [`Icon::ops`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathOp {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

impl Icon {
    /// The icon's commands, scaled from the 24 grid by `scale`.
    pub fn path(&self, scale: f32) -> impl Iterator<Item = PathOp> + '_ {
        let ops = self.ops;
        let mut i = 0;
        std::iter::from_fn(move || {
            let op = *ops.get(i)?;
            let at = |n: usize| ops[i + n] * scale;
            let (step, out) = match op as u8 {
                0 => (3, PathOp::Move(at(1), at(2))),
                1 => (3, PathOp::Line(at(1), at(2))),
                2 => (7, PathOp::Cubic(at(1), at(2), at(3), at(4), at(5), at(6))),
                _ => (1, PathOp::Close),
            };
            i += step;
            Some(out)
        })
    }
}

/// The accent of `app_id` (Arcade Tools' green for an unknown id).
pub fn accent(app_id: &str) -> &'static Accent {
    ACCENTS.iter().find(|a| a.app_id == app_id).unwrap_or(&ACCENTS[0])
}

/// The Contrast setting (Link 1.4): `More` darkens (light) or lightens (dark) text, secondary text and lines, derived
/// in OKLCH from the standard neutrals (`design/tokens.json` `contrast.more`). Surfaces and accents are unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Contrast {
    #[default]
    Standard,
    More,
}

impl Contrast {
    /// Reads a Contrast setting (`"standard"` or `"more"`); anything else, or the system asking for more contrast
    /// when the setting is `"system"`, is honoured as written.
    pub fn resolve(setting: &str, system_more: bool) -> Contrast {
        match setting {
            "more" => Contrast::More,
            "standard" => Contrast::Standard,
            _ if system_more => Contrast::More,
            _ => Contrast::Standard,
        }
    }
}

/// The colours of `theme` with `app_id`'s accent.
pub fn palette(theme: Theme, app_id: &str) -> Palette {
    palette_with(theme, Contrast::Standard, app_id)
}

/// The colours of `theme` at `contrast` with `app_id`'s accent.
pub fn palette_with(theme: Theme, contrast: Contrast, app_id: &str) -> Palette {
    let base = match (theme, contrast) {
        (Theme::Light, Contrast::Standard) => tokens::LIGHT,
        (Theme::Dark, Contrast::Standard) => tokens::DARK,
        (Theme::Light, Contrast::More) => tokens::LIGHT_MORE,
        (Theme::Dark, Contrast::More) => tokens::DARK_MORE,
    };
    let a = accent(app_id);
    let (accent, accent_text, accent_soft) = match theme {
        Theme::Light => (a.light, a.text_light, a.soft_light),
        Theme::Dark => (a.dark, a.text_dark, a.soft_dark),
    };
    Palette {
        bg: base.bg,
        panel: base.panel,
        sunken: base.sunken,
        hover: base.hover,
        line: base.line,
        line_strong: base.line_strong,
        text: base.text,
        muted: base.muted,
        faint: base.faint,
        ok: base.ok,
        ok_soft: base.ok_soft,
        warn: base.warn,
        warn_soft: base.warn_soft,
        danger: base.danger,
        danger_soft: base.danger_soft,
        scrim: base.scrim,
        knob: base.knob,
        on_fill: base.on_fill,
        accent,
        accent_text,
        accent_soft,
    }
}

/// `0xRRGGBB` as `[r, g, b]`.
pub const fn rgb(colour: u32) -> [u8; 3] {
    [(colour >> 16) as u8, (colour >> 8) as u8, colour as u8]
}

/// `0xRRGGBB` as opaque `[r, g, b, 255]`.
pub const fn rgba(colour: u32) -> [u8; 4] {
    let [r, g, b] = rgb(colour);
    [r, g, b, 255]
}

/// `0xRRGGBBAA` (the scrim) as `[r, g, b, a]`.
pub const fn rgba_with_alpha(colour: u32) -> [u8; 4] {
    [(colour >> 24) as u8, (colour >> 16) as u8, (colour >> 8) as u8, colour as u8]
}

/// An icon by name.
pub fn icon(name: &str) -> Option<&'static Icon> {
    ICONS.iter().find(|i| i.name == name)
}

/// Inter 4 (variable, roman), bundled under the SIL Open Font License
/// (`design/fonts/OFL.txt`).
pub fn inter_font_bytes() -> &'static [u8] {
    include_bytes!("../../../design/fonts/InterVariable.ttf")
}

/// Linux: whether the desktop prefers dark when the XDG Settings portal gives no answer (openbox, i3 and other X11
/// sessions without one). Asks the portal first in the app; call this only when that fails. GNOME's `color-scheme`
/// decides; at `default` (or without GNOME's settings) a theme whose name says dark (`GTK_THEME`, GNOME's `gtk-theme`,
/// GTK 3's `settings.ini`) or `gtk-application-prefer-dark-theme` means dark; otherwise light, which is what GTK and
/// WebKit (Arcade Tools) show on the same desktop. Before this, egui apps fell back to dark there, so Lens and Find were
/// dark next to a light Tools. Blocking (runs `gsettings`): call it off the UI thread.
#[cfg(target_os = "linux")]
pub fn linux_prefers_dark_without_portal() -> bool {
    let gsettings = |key: &str| {
        let mut cmd = crate::process::command("gsettings");
        crate::childenv::sanitize(&mut cmd);
        cmd.args(["get", "org.gnome.desktop.interface", key])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_owned())
    };
    let ini = crate::paths::UserDirs::discover().config.join("gtk-3.0").join("settings.ini");
    prefers_dark_from(
        gsettings("color-scheme").as_deref(),
        std::env::var("GTK_THEME").ok().as_deref(),
        gsettings("gtk-theme").as_deref(),
        std::fs::read_to_string(ini).ok().as_deref(),
    )
}

/// [`linux_prefers_dark_without_portal`] on the values it read: GNOME's `color-scheme`, `$GTK_THEME`, GNOME's
/// `gtk-theme` and GTK 3's `settings.ini`.
pub fn prefers_dark_from(color_scheme: Option<&str>, gtk_theme_env: Option<&str>, gnome_gtk_theme: Option<&str>, gtk3_settings_ini: Option<&str>) -> bool {
    match color_scheme {
        Some("prefer-dark") => return true,
        Some("prefer-light") => return false,
        _ => {}
    }
    let dark_name = |name: &str| name.to_ascii_lowercase().contains("dark");
    if let Some(theme) = gtk_theme_env.filter(|t| !t.is_empty()) {
        return dark_name(theme);
    }
    if gnome_gtk_theme.is_some_and(dark_name) {
        return true;
    }
    gtk3_settings_ini.is_some_and(|ini| {
        ini.lines().filter_map(|line| line.split_once('=')).any(|(key, value)| {
            let value = value.trim();
            match key.trim() {
                "gtk-application-prefer-dark-theme" => value == "1" || value.eq_ignore_ascii_case("true"),
                "gtk-theme-name" => dark_name(value),
                _ => false,
            }
        })
    })
}

/// Progress along a CSS `cubic-bezier(x1, y1, x2, y2)` curve (`curve` is
/// `[x1, y1, x2, y2]`, e.g. [`motion::EASE_OUT`]) at time `t` in 0..=1, for
/// egui and softbuffer surfaces that have no easing of their own
/// (STANDARD.md §4.1). `t` is clamped; the result is 0 at 0 and 1 at 1.
pub fn ease(curve: [f32; 4], t: f32) -> f32 {
    let [x1, y1, x2, y2] = curve;
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    let at = |p1: f32, p2: f32, s: f32| {
        let u = 1.0 - s;
        3.0 * u * u * s * p1 + 3.0 * u * s * s * p2 + s * s * s
    };
    // x(s) is monotonic for x1, x2 in 0..=1: bisect for the s where x(s) = t.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..32 {
        let mid = 0.5 * (lo + hi);
        if at(x1, x2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(y1, y2, 0.5 * (lo + hi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_portal_the_desktop_decides_and_light_is_the_default() {
        // The real-user run's openbox desktop: GNOME settings at their defaults, no GTK_THEME, no settings.ini.
        assert!(!prefers_dark_from(Some("default"), None, Some("Adwaita"), None));
        assert!(!prefers_dark_from(None, None, None, None));
        assert!(prefers_dark_from(Some("prefer-dark"), None, Some("Adwaita"), None));
        assert!(!prefers_dark_from(Some("prefer-light"), Some("Adwaita:dark"), Some("Adwaita-dark"), None));
        assert!(prefers_dark_from(Some("default"), None, Some("Adwaita-dark"), None));
        assert!(prefers_dark_from(None, Some("Adwaita:dark"), None, None));
        assert!(!prefers_dark_from(None, Some("Adwaita"), Some("Adwaita-dark"), None), "GTK_THEME wins, as in GTK");
        assert!(prefers_dark_from(None, None, None, Some("[Settings]\ngtk-application-prefer-dark-theme=1\n")));
        assert!(prefers_dark_from(None, None, None, Some("[Settings]\ngtk-theme-name = Arc-Dark\n")));
        assert!(!prefers_dark_from(None, None, None, Some("[Settings]\ngtk-theme-name=Arc\n")));
    }

    fn luminance(colour: u32) -> f64 {
        let channel = |v: u8| {
            let c = f64::from(v) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let [r, g, b] = rgb(colour);
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn every_accent_meets_the_contrast_rules() {
        for a in ACCENTS {
            assert!(contrast(a.light, 0xffffff) >= 4.5, "{}", a.app_id);
            assert!(contrast(a.dark, palette(Theme::Dark, a.app_id).bg) >= 7.0, "{}", a.app_id);
            assert!(contrast(a.text_light, a.light) >= 4.5, "{}", a.app_id);
            assert!(contrast(a.text_dark, a.dark) >= 4.5, "{}", a.app_id);
        }
    }

    #[test]
    fn more_contrast_raises_text_and_lines_and_keeps_surfaces() {
        assert_eq!(palette_with(Theme::Light, Contrast::Standard, "arcade.box"), palette(Theme::Light, "arcade.box"));
        for theme in [Theme::Light, Theme::Dark] {
            let std = palette(theme, "arcade.find");
            let more = palette_with(theme, Contrast::More, "arcade.find");
            assert_eq!((more.bg, more.panel, more.sunken, more.hover, more.accent), (std.bg, std.panel, std.sunken, std.hover, std.accent));
            for background in [more.bg, more.panel] {
                assert!(contrast(more.text, background) >= 7.0, "{theme:?}");
                assert!(contrast(more.muted, background) >= if theme == Theme::Light { 7.0 } else { 6.0 }, "{theme:?}");
                assert!(contrast(more.faint, background) >= 4.5, "{theme:?}");
                assert!(contrast(more.line_strong, background) >= 3.0, "{theme:?}");
            }
            assert!(contrast(more.muted, more.bg) > contrast(std.muted, std.bg), "{theme:?}");
        }
        assert_eq!(Contrast::resolve("system", true), Contrast::More);
        assert_eq!(Contrast::resolve("standard", true), Contrast::Standard);
        assert_eq!(Contrast::resolve("more", false), Contrast::More);
        assert_eq!(Contrast::resolve("system", false), Contrast::Standard);
    }

    #[test]
    fn text_inks_meet_aa_on_neutral_and_tinted_surfaces() {
        for theme in [Theme::Light, Theme::Dark] {
            for app in ACCENTS {
                let p = palette(theme, app.app_id);
                let i = ink(theme, app.app_id);
                for foreground in [p.text, p.muted, i.ok, i.warn, i.danger, i.accent] {
                    for background in [p.bg, p.panel, p.sunken, p.hover] {
                        assert!(contrast(foreground, background) >= 4.5, "{} {theme:?}: {foreground:x} on {background:x}", app.app_id);
                    }
                }
                for (foreground, background) in [(i.ok, p.ok_soft), (i.warn, p.warn_soft), (i.danger, p.danger_soft), (i.accent, p.accent_soft)] {
                    assert!(contrast(foreground, background) >= 4.5, "{} {theme:?}", app.app_id);
                }
            }
            assert_eq!(ink(theme, "unknown"), ink(theme, "arcade.tools"));
        }
    }

    #[test]
    fn palettes_switch_theme_and_accent() {
        let light = palette(Theme::Light, "arcade.shelf");
        let dark = palette(Theme::Dark, "arcade.shelf");
        assert_eq!((light.bg, dark.bg), (0xf6f7f9, 0x111317));
        assert_eq!((light.accent, dark.accent), (0xbf13d8, 0xe273f3));
        assert_eq!(palette(Theme::Light, "unknown").accent, accent("arcade.tools").light);
        assert_eq!(Theme::resolve("system", true), Theme::Dark);
        assert_eq!(Theme::resolve("light", true), Theme::Light);
    }

    #[test]
    fn icons_decode_and_stay_on_the_grid() {
        assert!(ICONS.len() >= 27);
        for icon in ICONS {
            let ops: Vec<_> = icon.path(1.0).collect();
            assert!(matches!(ops.first(), Some(PathOp::Move(..))), "{}", icon.name);
            for op in ops {
                let points: Vec<f32> = match op {
                    PathOp::Move(x, y) | PathOp::Line(x, y) => vec![x, y],
                    PathOp::Cubic(a, b, c, d, e, f) => vec![a, b, c, d, e, f],
                    PathOp::Close => vec![],
                };
                assert!(points.iter().all(|v| (-1.0..=25.0).contains(v)), "{} leaves the grid: {op:?}", icon.name);
            }
        }
        assert!(icon("settings").is_some() && icon("nope").is_none());
    }

    #[test]
    fn inter_is_a_truetype_font() {
        let font = inter_font_bytes();
        assert_eq!(&font[..4], &[0, 1, 0, 0]);
        assert!(font.len() > 500_000);
    }

    #[test]
    fn ease_follows_the_motion_v2_curve() {
        assert_eq!(ease(motion::EASE_OUT, 0.0), 0.0);
        assert_eq!(ease(motion::EASE_OUT, 1.0), 1.0);
        assert_eq!(ease(motion::EASE_OUT, -1.0), 0.0);
        assert_eq!(ease(motion::EASE_OUT, 2.0), 1.0);
        assert!((ease([0.0, 0.0, 1.0, 1.0], 0.5) - 0.5).abs() < 1e-4);
        // Reference values from a bisection solve of cubic-bezier(0.23, 1, 0.32, 1).
        assert!((ease(motion::EASE_OUT, 0.1) - 0.3981).abs() < 1e-3);
        assert!((ease(motion::EASE_OUT, 0.5) - 0.9660).abs() < 1e-3);
        assert!((ease(motion::EASING, 0.25) - 0.6072).abs() < 1e-3);
        let mut last = 0.0;
        for i in 0..=100 {
            let v = ease(motion::EASE_OUT, i as f32 / 100.0);
            assert!(v >= last, "monotonic at {i}");
            last = v;
        }
    }
}
