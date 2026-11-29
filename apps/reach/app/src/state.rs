//! Global app state: settings and the active theme as ready-to-paint
//! colours. Views read it through `cx.global::<AppState>()`.

use crate::settings::{self, Settings};
use gpui::{App, Global};
use univrs_core::theme::{Theme, ThemeRegistry};
use univrs_ui::Palette;

pub struct AppState {
    pub settings: Settings,
    pub themes: ThemeRegistry,
    pub theme: Theme,
    pub palette: Palette,
    /// Space round the card, in points (see `Settings::gap`).
    pub gap: f32,
    /// Windows is in dark mode (for Follow Windows).
    pub system_dark: bool,
    /// Config problems to show (bad TOML and the like).
    pub problems: Vec<String>,
}

impl Global for AppState {}

impl AppState {
    pub fn load() -> Self {
        let (settings, err) = Settings::load();
        let themes = load_themes();
        let mut problems: Vec<String> = err.into_iter().collect();
        problems.extend(themes.errors.iter().cloned());
        let theme = resolve_theme(&themes, &settings, true);
        let palette = Palette::from_theme(&theme, 1.0);
        let gap = settings.gap();
        Self {
            settings,
            themes,
            theme,
            palette,
            gap,
            system_dark: true,
            problems,
        }
    }

    /// Settle the theme, its colours and the spacing from the settings.
    fn resolve(&mut self) {
        self.theme = resolve_theme(&self.themes, &self.settings, self.system_dark);
        self.palette = Palette::from_theme(&self.theme, 1.0);
        self.gap = self.settings.gap();
    }

    /// Windows changed between light and dark.
    pub fn set_system_dark(cx: &mut App, dark: bool) {
        let state = cx.global_mut::<AppState>();
        if state.system_dark != dark {
            state.system_dark = dark;
            state.resolve();
            cx.refresh_windows();
        }
    }

    /// Reach's settings, Orbit's, or a theme file changed on disk.
    pub fn reload(cx: &mut App) {
        let state = cx.global_mut::<AppState>();
        if let (s, None) = Settings::load() {
            state.settings = s;
        }
        state.themes = load_themes();
        state.resolve();
        cx.refresh_windows();
    }

    /// Change the settings, save them and repaint in the resulting theme.
    pub fn update_settings(cx: &mut App, f: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let state = cx.global_mut::<AppState>();
        f(&mut state.settings);
        state.resolve();
        let saved = state
            .settings
            .save()
            .map_err(|e| format!("Couldn't save settings: {e}"));
        cx.refresh_windows();
        saved
    }
}

/// Every theme: the built-ins, the community favourites, the user's own,
/// Reach's three and Moon's two.
fn load_themes() -> ThemeRegistry {
    ThemeRegistry::load_from(&settings::themes_dir())
}

fn resolve_theme(themes: &ThemeRegistry, s: &Settings, dark: bool) -> Theme {
    let name = match (s.follow_windows, dark) {
        (false, _) => &s.theme,
        (true, true) => &s.dark_theme,
        (true, false) => &s.light_theme,
    };
    let theme = themes.get(name);
    // Starlight is a night colour: on paper it prints in its ink.
    let accent = s.accent().map(|a| {
        if theme.light && a == univrs_core::Rgb::hex(settings::STARLIGHT) {
            univrs_core::Rgb::hex(settings::STARLIGHT_INK)
        } else {
            a
        }
    });
    theme.with_accent(accent)
}

/// When the files that decide the look last changed.
pub fn stamp() -> Vec<Option<std::time::SystemTime>> {
    let at = |p: std::path::PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    vec![at(settings::settings_file()), at(settings::themes_dir())]
}
