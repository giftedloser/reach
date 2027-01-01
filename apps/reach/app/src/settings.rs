//! Reach's settings, in `settings.toml` in Reach's own folder, with its own
//! themes folder beside it. Its own accent is Starlight.

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};
use univrs_core::Rgb;

/// Reach's default accent.
pub const STARLIGHT: u32 = 0xa9b8ff;
/// Starlight printed on a light theme's paper: the same hue, deep enough to read.
pub const STARLIGHT_INK: u32 = 0x4655c8;

/// Where Reach keeps its files: `%APPDATA%\Reach` (`REACH_CONFIG_DIR`
/// overrides it for demos and tests).
pub fn config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("REACH_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Reach")
}

pub fn settings_file() -> PathBuf {
    config_dir().join("settings.toml")
}

/// Reach's own themes: Orbit TOML, Ghostty, Alacritty and iTerm2 files.
pub fn themes_dir() -> PathBuf {
    config_dir().join("themes")
}

/// The screen edge the dock lives on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    #[default]
    Right,
}

/// What Remote Desktop is asked for on every launch, as the Remote Desktop
/// Connection dialog's Display, Local Resources, Experience and Advanced
/// tabs would set it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RdpDefaults {
    pub full_screen: bool,
    /// "fit" (the window's size), or "1920x1080" and the like.
    pub window_size: String,
    pub all_monitors: bool,
    /// Scale the remote desktop to the window instead of scrolling.
    pub smart_sizing: bool,
    /// 15, 16, 24 or 32 bits.
    pub color_depth: u32,
    pub clipboard: bool,
    pub printers: bool,
    pub drives: bool,
    pub smart_cards: bool,
    pub microphone: bool,
    pub camera: bool,
    /// "local" (play here), "remote" (play there) or "off".
    pub audio: String,
    /// Where Windows key combinations go: "local", "remote", or
    /// "fullscreen" (remote only while full screen).
    pub keyboard: String,
    /// "auto", "lan", "broadband" or "low".
    pub connection: String,
    pub auto_reconnect: bool,
    /// When the server's identity can't be verified: "warn", "connect" or
    /// "refuse".
    pub server_auth: String,
}

impl Default for RdpDefaults {
    fn default() -> Self {
        Self {
            full_screen: false,
            window_size: "fit".into(),
            all_monitors: false,
            smart_sizing: true,
            color_depth: 32,
            clipboard: true,
            printers: false,
            drives: false,
            smart_cards: false,
            microphone: false,
            camera: false,
            audio: "local".into(),
            keyboard: "fullscreen".into(),
            connection: "auto".into(),
            auto_reconnect: true,
            server_auth: "warn".into(),
        }
    }
}

/// The window sizes offered, in order ("fit" first).
pub const WINDOW_SIZES: &[(&str, &str)] = &[
    ("fit", "Automatic"),
    ("1280x720", "1280 × 720"),
    ("1366x768", "1366 × 768"),
    ("1600x900", "1600 × 900"),
    ("1920x1080", "1920 × 1080"),
    ("2560x1440", "2560 × 1440"),
];

impl RdpDefaults {
    /// The chosen window size in pixels, or None to fit the window.
    pub fn window_pixels(&self) -> Option<(u32, u32)> {
        let (w, h) = self.window_size.split_once('x')?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    }

    fn clamp(&mut self) {
        let pick = |v: &mut String, ok: &[&str], d: &str| {
            if !ok.contains(&v.as_str()) {
                *v = d.into();
            }
        };
        pick(&mut self.audio, &["local", "remote", "off"], "local");
        pick(
            &mut self.keyboard,
            &["local", "remote", "fullscreen"],
            "fullscreen",
        );
        pick(
            &mut self.connection,
            &["auto", "lan", "broadband", "low"],
            "auto",
        );
        pick(
            &mut self.server_auth,
            &["warn", "connect", "refuse"],
            "warn",
        );
        if !WINDOW_SIZES.iter().any(|(k, _)| *k == self.window_size)
            && self.window_pixels().is_none()
        {
            self.window_size = "fit".into();
        }
        if ![15, 16, 24, 32].contains(&self.color_depth) {
            self.color_depth = 32;
        }
    }
}

/// The settings file's version. Files from before versions were written
/// are 0.
const VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub theme: String,
    /// The accent: "theme" for the theme's own (Starlight in Reach's themes),
    /// or a colour such as "#a9b8ff".
    pub accent: String,
    /// "theme" (the theme's own scene), a scene's name such as "comet", or
    /// "off".
    pub backdrop: String,
    pub backdrop_strength: f32,
    /// Sparse animated details above the cached scene, only while active.
    #[serde(default)]
    pub backdrop_motion: bool,
    /// Space round the card. Unset: the default, 6.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane_gap: Option<f32>,
    /// Which edge and which display (0 is the primary display).
    pub edge: Edge,
    pub monitor: usize,
    /// The monitor chosen, so it is the same one however many are plugged
    /// in. While it isn't connected the dock is on the main display.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    /// The open panel's width, in points (Orbit's library sheet is 312).
    pub panel_width: f32,
    /// Open the panel when the pointer rests on the rail.
    pub open_on_hover: bool,
    /// Fold the panel when another app takes the keyboard.
    pub fold_on_blur: bool,
    /// Step behind a fullscreen app (a fullscreen session) on that display.
    pub yield_to_fullscreen: bool,
    /// Pinned connections as tiles on the folded rail.
    pub rail_pins: bool,
    /// The serif "Reach" beside the mark in the title strip.
    pub show_wordmark: bool,
    /// Title strip buttons put away: "menu", "settings", "fold". The menu
    /// and Settings are never both hidden.
    pub hidden_buttons: Vec<String>,
    /// Groups start folded in the list.
    pub groups_folded: bool,
    /// Less space between the rows and groups of the list.
    pub compact_list: bool,
    /// The address, file or user name under each name in the list.
    pub list_details: bool,
    /// Switch between a light and a dark theme with Windows.
    pub follow_windows: bool,
    pub light_theme: String,
    pub dark_theme: String,
    pub hover_delay_ms: u64,
    /// The global shortcut that opens the dock and focuses search.
    pub hotkey: String,
    pub rdp: RdpDefaults,
    pub ui_font: String,
    pub ui_font_size: f32,
    pub mono_font: String,
    pub display_font: String,
    /// Key binding overrides by name, as in Orbit and Moon.
    pub keybindings: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            theme: "Reach".into(),
            // Reach's own themes carry Starlight; another theme keeps its own.
            accent: "theme".into(),
            backdrop: "theme".into(),
            backdrop_strength: 0.25,
            backdrop_motion: false,
            pane_gap: None,
            edge: Edge::Right,
            monitor: 0,
            display: None,
            panel_width: 312.0,
            open_on_hover: true,
            fold_on_blur: true,
            yield_to_fullscreen: true,
            rail_pins: true,
            show_wordmark: true,
            hidden_buttons: Vec::new(),
            groups_folded: true,
            compact_list: false,
            list_details: true,
            follow_windows: false,
            light_theme: "Reach Light".into(),
            dark_theme: "Reach".into(),
            hover_delay_ms: 180,
            hotkey: "ctrl-alt-r".into(),
            rdp: RdpDefaults::default(),
            ui_font: "Geist".into(),
            ui_font_size: 12.5,
            mono_font: "Geist Mono".into(),
            display_font: "Geist Serif".into(),
            keybindings: BTreeMap::new(),
        }
    }
}

pub const PANEL_MIN: f32 = 280.0;
pub const PANEL_MAX: f32 = 440.0;

impl Settings {
    /// The accent override, or None for the theme's own.
    pub fn accent(&self) -> Option<Rgb> {
        Rgb::parse(&self.accent)
    }

    fn clamp(&mut self) {
        self.ui_font_size = self.ui_font_size.clamp(10.0, 16.0);
        self.backdrop_strength = self.backdrop_strength.clamp(0.05, 0.8);
        self.panel_width = self.panel_width.clamp(PANEL_MIN, PANEL_MAX);
        self.hover_delay_ms = self.hover_delay_ms.clamp(0, 1500);
        self.pane_gap = self.pane_gap.map(|g| g.clamp(0.0, 16.0));
        self.rdp.clamp();
        univrs_core::buttons::keep_a_way_in(&mut self.hidden_buttons);
    }

    /// Write the settings file with every option spelled out, if there is
    /// none yet, so opening it shows what can be changed.
    pub fn ensure_file() -> std::io::Result<PathBuf> {
        let path = settings_file();
        if !path.exists() {
            Settings::default().save()?;
        }
        Ok(path)
    }

    pub fn save(&self) -> std::io::Result<()> {
        let mut s = self.clone();
        s.clamp();
        std::fs::create_dir_all(config_dir())?;
        let body = toml::to_string_pretty(&s).unwrap_or_default();
        univrs_core::paths::write_atomic(
            &settings_file(),
            &format!("# Reach settings. Most change from the dock's Settings.\n\n{body}"),
        )
    }

    /// A settings file's text, brought up to date.
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        let mut s: Settings = toml::from_str(text)?;
        // The comet was the default, written out whether or not it was
        // chosen, and it hid the theme's own scene after an update.
        let old = s.version < 2 || !text.parse::<toml::Table>()?.contains_key("version");
        if old && s.backdrop == "comet" {
            s.backdrop = "theme".into();
        }
        s.version = VERSION;
        s.clamp();
        Ok(s)
    }

    /// The display the dock belongs on.
    pub fn target(&self) -> crate::displays::Target {
        crate::displays::Target {
            index: self.monitor,
            id: self.display.clone(),
        }
    }

    /// The space round the card.
    pub fn gap(&self) -> f32 {
        self.pane_gap.unwrap_or(6.0)
    }

    /// Settings and, when the file couldn't be read, why.
    pub fn load() -> (Self, Option<String>) {
        let path = settings_file();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Self::default(), None),
            Err(e) => return (Self::default(), Some(set_aside(&path, &e))),
        };
        match Self::parse(&text) {
            Ok(s) => (s, None),
            Err(e) => (Self::default(), Some(set_aside(&path, &e))),
        }
    }
}

/// A file that couldn't be read is copied beside itself, so the next save
/// can't lose what was in it. What to tell the user.
pub fn set_aside(path: &std::path::Path, e: &dyn std::fmt::Display) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let kept = std::fs::copy(path, path.with_extension("toml.bad")).is_ok();
    let kept = if kept {
        format!(" A copy is kept as {name}.bad.")
    } else {
        String::new()
    };
    format!("{name} couldn't be read: {e}.{kept}")
}

/// A hotkey string ("ctrl-alt-r") as Win32 modifier flags and a virtual key.
pub fn parse_hotkey(s: &str) -> Option<(u32, u32)> {
    const ALT: u32 = 0x1;
    const CTRL: u32 = 0x2;
    const SHIFT: u32 = 0x4;
    const WIN: u32 = 0x8;
    let mut mods = 0;
    let mut key = None;
    for part in s.split('-').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "ctrl" => mods |= CTRL,
            "alt" => mods |= ALT,
            "shift" => mods |= SHIFT,
            "win" | "cmd" | "super" => mods |= WIN,
            "space" => key = Some(0x20),
            k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => {
                key = Some(k.to_ascii_uppercase().as_bytes()[0] as u32)
            }
            k if k.starts_with('f') => {
                let n: u32 = k[1..].parse().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                key = Some(0x6f + n)
            }
            _ => return None,
        }
    }
    // A bare key would steal typing everywhere.
    (mods != 0).then_some(())?;
    key.map(|k| (mods, k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_parse() {
        assert_eq!(parse_hotkey("ctrl-alt-r"), Some((0x3, b'R' as u32)));
        assert_eq!(parse_hotkey("win-shift-f2"), Some((0xc, 0x71)));
        assert_eq!(parse_hotkey("ctrl-space"), Some((0x2, 0x20)));
        assert_eq!(parse_hotkey("r"), None);
        assert_eq!(parse_hotkey("ctrl-nope"), None);
    }

    #[test]
    fn a_chosen_look_is_kept() {
        // A chosen theme and accent are kept as they are.
        for text in [
            "theme = \"Dusk\"\naccent = \"#a9b8ff\"\n",
            "theme = \"Orbit\"\naccent = \"theme\"\n",
            "version = 1\ntheme = \"Orbit\"\naccent = \"#a9b8ff\"\n",
        ] {
            let s = Settings::parse(text).unwrap();
            assert_ne!(s.theme, "Reach", "{text}");
        }
    }

    #[test]
    fn the_comet_was_only_the_old_default() {
        for (text, want) in [
            ("backdrop = \"comet\"\n", "theme"),
            ("version = 1\nbackdrop = \"comet\"\n", "theme"),
            ("version = 1\nbackdrop = \"off\"\n", "off"),
            ("version = 1\nbackdrop = \"moon\"\n", "moon"),
            // Chosen since: kept.
            ("version = 2\nbackdrop = \"comet\"\n", "comet"),
        ] {
            assert_eq!(Settings::parse(text).unwrap().backdrop, want, "{text}");
        }
    }

    #[test]
    fn unknown_remote_choices_fall_back() {
        let s =
            Settings::parse("[rdp]\naudio = \"loud\"\nwindow_size = \"huge\"\ncolor_depth = 7\n")
                .unwrap();
        let d = RdpDefaults::default();
        assert_eq!(s.rdp.audio, d.audio);
        assert_eq!(s.rdp.window_size, d.window_size);
        assert_eq!(s.rdp.color_depth, d.color_depth);
    }

    #[test]
    fn defaults_round_trip() {
        let s = Settings::default();
        let back: Settings = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
        assert_eq!(s, back);
    }
}
