//! Which browsers' Arcade extension reached the helper, and when (the extension's `ping`), so Arcade Tools' Everywhere
//! page can say "Connected" per browser (`arcade-helper status`).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use arcade_link::Locations;

/// One browser's last ping.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Connection {
    /// The browser as people know it ("Chrome", "Zen"), from [`browser_name`].
    pub browser: String,
    /// `chromium` or `firefox`, from the way the browser started the helper.
    pub family: String,
    /// The extension's version.
    pub extension: String,
    /// Seconds since 1970.
    pub at: u64,
}

/// How many browsers are remembered.
const MAX: usize = 16;

pub fn path(locations: &Locations) -> PathBuf {
    crate::resident::state_path(locations).with_file_name("connections.json")
}

pub fn load(locations: &Locations) -> Vec<Connection> {
    std::fs::read_to_string(path(locations)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// The name a browser is known by, from what the extension reports (Chromium's brand list or Firefox's
/// `getBrowserInfo().name`), reduced to the names Arcade Tools shows. Unknown names are kept, made safe and short.
pub fn browser_name(reported: &str, family: &str) -> String {
    let lower = reported.to_lowercase();
    let known = [
        ("edge", "Edge"),
        ("brave", "Brave"),
        ("vivaldi", "Vivaldi"),
        ("opera", "Opera"),
        ("chromium", "Chromium"),
        ("chrome", "Chrome"),
        ("librewolf", "LibreWolf"),
        ("zen", "Zen"),
        ("firefox", "Firefox"),
    ];
    if let Some((_, name)) = known.iter().find(|(needle, _)| lower.contains(needle)) {
        return (*name).to_string();
    }
    let cleaned: String = reported.chars().filter(|c| c.is_alphanumeric() || *c == ' ').take(40).collect();
    match cleaned.trim() {
        "" if family == "firefox" => "Firefox".into(),
        "" => "Chromium".into(),
        name => name.to_string(),
    }
}

/// Records a ping, replacing that browser's earlier one.
pub fn record(locations: &Locations, connection: Connection) -> std::io::Result<()> {
    let mut list = load(locations);
    list.retain(|c| !c.browser.eq_ignore_ascii_case(&connection.browser));
    list.insert(0, connection);
    list.truncate(MAX);
    let file = path(locations);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, serde_json::to_string_pretty(&list).unwrap_or_default())?;
    std::fs::rename(&tmp, &file)
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_what_the_browser_reports() {
        assert_eq!(browser_name("Google Chrome", "chromium"), "Chrome");
        assert_eq!(browser_name("Microsoft Edge", "chromium"), "Edge");
        assert_eq!(browser_name("Brave", "chromium"), "Brave");
        assert_eq!(browser_name("Chromium", "chromium"), "Chromium");
        assert_eq!(browser_name("Zen", "firefox"), "Zen");
        assert_eq!(browser_name("Firefox", "firefox"), "Firefox");
        assert_eq!(browser_name("<script>Floorp</script>", "firefox"), "scriptFloorpscript");
        assert_eq!(browser_name("", "firefox"), "Firefox");
    }

    #[test]
    fn a_ping_replaces_that_browsers_earlier_one() {
        let root = std::env::temp_dir().join(format!("arcade-connections-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let l = Locations::under(&root);
        assert!(load(&l).is_empty());
        let ping = |browser: &str, at| Connection { browser: browser.into(), family: "chromium".into(), extension: "1.0.0".into(), at };
        record(&l, ping("Chrome", 1)).unwrap();
        record(&l, ping("Zen", 2)).unwrap();
        record(&l, ping("chrome", 3)).unwrap();
        let list = load(&l);
        assert_eq!(list.iter().map(|c| (c.browser.as_str(), c.at)).collect::<Vec<_>>(), [("chrome", 3), ("Zen", 2)]);
        std::fs::remove_dir_all(root).ok();
    }
}
