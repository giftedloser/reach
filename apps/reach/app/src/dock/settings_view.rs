//! Settings: the family's settings card (Orbit's and Moon's: a rail of
//! sections on the left, rows with hairlines on the right), refactored for
//! a dock. The panel widens while it's open; every change applies the
//! moment it's made and is saved to `settings.toml`.

use super::Dock;
use crate::{
    actions,
    settings::{config_dir, settings_file, Edge, Settings, PANEL_MAX, PANEL_MIN},
    shell::Cmd,
    state::AppState,
};
use gpui::{div, prelude::*, px, AnyElement, App, Context, KeyDownEvent, SharedString, Window};
use univrs_core::Rgb;
use univrs_ui::{self as ui, backdrop::Scene, form, hsla, icon, ButtonKind, Icon};

/// How wide the dock opens while Settings is showing, in points.
pub const SETTINGS_W: f32 = 720.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Themes,
    Dock,
    Remote,
    Library,
    Text,
    Keys,
    About,
}

const SECTIONS: &[(Section, &str, &str, Icon)] = &[
    (Section::Themes, "nav-themes", "Themes", Icon::Palette),
    (Section::Dock, "nav-dock", "Dock", Icon::Sidebar),
    (
        Section::Remote,
        "nav-remote",
        "Remote Desktop",
        Icon::Desktop,
    ),
    (Section::Library, "nav-library", "Library", Icon::Folder),
    (Section::Text, "nav-text", "Text", Icon::FileText),
    (Section::Keys, "nav-keys", "Keys", Icon::Command),
    (Section::About, "nav-about", "About", Icon::Star),
];

/// Reach's Starlight, then the shared accent swatches.
const ACCENTS: &[(u32, &str)] = &[
    (crate::settings::STARLIGHT, "Starlight"),
    (0xe7975f, "Copper"),
    (0xff7a45, "Ember"),
    (0xf2c94c, "Gold"),
    (0xb5d36a, "Lime"),
    (0x5eead4, "Mint"),
    (0x7cc4ff, "Sky"),
    (0xa78bfa, "Violet"),
    (0xf472b6, "Rose"),
    (0xf2f2f2, "Chalk"),
];

/// What the settings card keeps between frames.
#[derive(Default)]
pub struct SettingsPage {
    pub open: bool,
    pub section: Section,
    /// The shortcut waiting for its new keys: "hotkey" for the global one,
    /// or a binding's name.
    recording: Option<&'static str>,
    /// The last theme import's result, or a save problem.
    note: Option<String>,
    /// Whether Reach starts at sign-in, read from the registry on open.
    autostart: bool,
    /// Faces on this machine, found when settings open.
    fonts: Vec<String>,
}

pub(super) fn set(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    if let Err(e) = AppState::update_settings(cx, f) {
        cx.global_mut::<AppState>().problems.push(e);
    }
    let yields = cx.global::<AppState>().settings.yield_to_fullscreen;
    Dock::shell(cx).send(Cmd::Yield(yields));
}

fn toggle(
    id: &'static str,
    label: &str,
    hint: Option<&str>,
    on: bool,
    f: impl Fn(&mut Settings) + 'static,
    cx: &App,
) -> AnyElement {
    let sw = ui::switch(id, on, cx).on_click(move |_, _, cx| set(cx, |s| f(s)));
    form::row(label, hint, sw, cx).into_any_element()
}

fn stepper(
    id: &'static str,
    value: String,
    glyphs: (&'static str, &'static str),
    dec: impl Fn(&mut Settings) + 'static,
    inc: impl Fn(&mut Settings) + 'static,
    cx: &App,
) -> gpui::Div {
    form::stepper(
        id,
        value,
        glyphs,
        move |_, cx| set(cx, |s| dec(s)),
        move |_, cx| set(cx, |s| inc(s)),
        cx,
    )
}

fn row(label: &str, hint: Option<&str>, control: impl IntoElement, cx: &App) -> AnyElement {
    form::row(label, hint, control, cx).into_any_element()
}

fn title(t: &str, cx: &App) -> AnyElement {
    form::section_title(t.to_string(), cx).into_any_element()
}

fn note(text: &str, cx: &App) -> AnyElement {
    let p = ui::palette(cx);
    div()
        .pb(px(6.))
        .text_size(px(11.5))
        .line_height(px(17.))
        .text_color(p.fg_dim)
        .child(text.to_string())
        .into_any_element()
}

/// The scenes Reach offers, in stepping order: its own first.
fn scenes() -> Vec<&'static str> {
    ["comet", "theme"]
        .into_iter()
        .chain(std::iter::once(Scene::Moon.name()))
        .chain(Scene::ALL.iter().map(|sc| sc.name()))
        .collect()
}

fn step_size(current: &str, by: isize) -> String {
    let all = crate::settings::WINDOW_SIZES;
    let at = all.iter().position(|(k, _)| *k == current).unwrap_or(0) as isize;
    all[(at + by).rem_euclid(all.len() as isize) as usize]
        .0
        .to_string()
}

fn step_scene(current: &str, by: isize) -> String {
    let all = scenes();
    let at = all.iter().position(|n| *n == current).unwrap_or(0) as isize;
    all[(at + by).rem_euclid(all.len() as isize) as usize].to_string()
}

impl Dock {
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet = None;
        self.menu = None;
        self.settings.open = true;
        self.settings.recording = None;
        self.settings.note = None;
        self.settings.autostart = crate::autostart::enabled();
        if self.settings.fonts.is_empty() {
            self.settings.fonts = window.text_system().all_font_names();
        }
        self.open(super::Out::Held, None, cx);
        Self::shell(cx).send(Cmd::Width(SETTINGS_W));
        window.focus(&self.settings_focus.clone());
        cx.notify();
    }

    pub(super) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.open = false;
        self.settings.recording = None;
        let w = cx.global::<AppState>().settings.panel_width;
        Self::shell(cx).send(Cmd::Width(w));
        let h = self.search.read(cx).focus_handle.clone();
        window.focus(&h);
        cx.notify();
    }

    /// Esc: stop recording a shortcut, or close Settings.
    pub(super) fn settings_dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.recording.take().is_none() {
            self.close_settings(window, cx);
        }
        cx.notify();
    }

    pub(super) fn settings_key_down(
        &mut self,
        ev: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.settings.recording else {
            return;
        };
        let ks = &ev.keystroke;
        if ks.key == "escape" && !ks.modifiers.modified() {
            self.settings.recording = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // A lone modifier is the start of a chord, not the chord.
        if matches!(
            ks.key.as_str(),
            "shift" | "control" | "alt" | "platform" | "function" | ""
        ) {
            return;
        }
        let mut parts: Vec<String> = Vec::new();
        if ks.modifiers.control {
            parts.push("ctrl".into());
        }
        if ks.modifiers.alt {
            parts.push("alt".into());
        }
        if ks.modifiers.shift {
            parts.push("shift".into());
        }
        if ks.modifiers.platform {
            parts.push("win".into());
        }
        parts.push(ks.key.clone());
        let binding = parts.join("-");
        if name == "hotkey" {
            match crate::settings::parse_hotkey(&binding) {
                Some(key) => {
                    set(cx, |s| s.hotkey = binding);
                    Self::shell(cx).send(Cmd::Hotkey(Some(key)));
                    self.notice = None;
                    self.settings.note = None;
                }
                None => {
                    self.settings.note = Some(
                        "A global shortcut needs a modifier (Ctrl, Alt, Shift or Win) and a letter, number, F-key or Space."
                            .into(),
                    );
                }
            }
        } else {
            set(cx, |s| {
                s.keybindings.insert(name.to_string(), binding);
            });
            let kb = cx.global::<AppState>().settings.keybindings.clone();
            actions::bind_keys(cx, &kb);
        }
        self.settings.recording = None;
        cx.stop_propagation();
        cx.notify();
    }

    /// Edge and display take effect at once: the AppBar moves.
    pub(super) fn place(
        &mut self,
        edge: Option<Edge>,
        target: Option<crate::displays::Target>,
        cx: &mut Context<Self>,
    ) {
        set(cx, |s| {
            if let Some(e) = edge {
                s.edge = e;
            }
            if let Some(t) = target {
                s.monitor = t.index;
                s.display = t.id;
            }
        });
        let s = &cx.global::<AppState>().settings;
        Self::shell(cx).send(Cmd::Place(s.edge, s.target()));
        cx.notify();
    }

    /// Copy picked theme files (Orbit TOML, Ghostty, Alacritty, iTerm2) into
    /// Reach's themes folder, where Reach picks them up at once.
    fn import_themes(&mut self, cx: &mut Context<Self>) {
        self.prompting = true;
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            let paths = match rx.await {
                Ok(Ok(Some(paths))) => paths,
                _ => {
                    let _ = this.update(cx, |this, _| this.prompting = false);
                    return;
                }
            };
            let dir = crate::settings::themes_dir();
            let _ = std::fs::create_dir_all(&dir);
            let mut ok = 0;
            let mut bad = Vec::new();
            for path in paths {
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                match univrs_core::theme_import::parse_any(&name, &text) {
                    Ok(_) => {
                        if let Some(f) = path.file_name() {
                            if std::fs::copy(&path, dir.join(f)).is_ok() {
                                ok += 1;
                            }
                        }
                    }
                    Err(e) => bad.push(format!("{name}: {e}")),
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.prompting = false;
                AppState::reload(cx);
                this.settings.note = Some(match (ok, bad.is_empty()) {
                    (0, false) => bad.join(" · "),
                    (n, true) => format!("Imported {n} theme{}", if n == 1 { "" } else { "s" }),
                    (n, false) => format!("Imported {n}; skipped {}", bad.join(" · ")),
                });
                cx.notify();
            });
        })
        .detach();
    }

    // ── sections ────────────────────────────────────────────────────────

    fn themes_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let state = cx.global::<AppState>();
        let s = state.settings.clone();
        let all = state.themes.themes.clone();
        let current = state.theme.name.clone();

        let originals =
            univrs_core::theme::univrs_themes(&all, univrs_core::theme::ThemeApp::Reach);
        let community: Vec<String> = univrs_core::theme_import::popular()
            .into_iter()
            .map(|t| t.name)
            .collect();
        let cards = |pick: &dyn Fn(&str) -> bool, cx: &App| -> Vec<AnyElement> {
            all.iter()
                .filter(|t| pick(&t.name))
                .map(|t| theme_card(t, t.name.eq_ignore_ascii_case(&current), cx))
                .collect()
        };
        let builtin_cards = originals
            .iter()
            .map(|t| theme_card(t, t.name.eq_ignore_ascii_case(&current), cx))
            .collect();
        let community_cards = cards(&|n| community.iter().any(|o| o == n), cx);
        let mine = cards(
            &|n| !originals.iter().any(|o| o.name == n) && !community.iter().any(|o| o == n),
            cx,
        );

        // Backdrop: on or off, which scene, how strongly it shows.
        let on = s.backdrop != "off";
        let mut backdrop = div().flex().flex_col().child(toggle(
            "backdrop",
            "Backdrop",
            Some("A dithered scene behind the dock, painted in the theme's colours."),
            on,
            |s| {
                s.backdrop = if s.backdrop == "off" {
                    "comet".into()
                } else {
                    "off".into()
                }
            },
            cx,
        ));
        if on {
            let (label, hint) = match s.backdrop.as_str() {
                "comet" => ("Shooting star", None),
                "theme" => ("Theme", Some(Scene::for_theme(&current).label())),
                other => (
                    Scene::from_name(other)
                        .map(|sc| sc.label())
                        .unwrap_or("Shooting star"),
                    None,
                ),
            };
            backdrop = backdrop
                .child(row(
                    "Scene",
                    hint,
                    stepper(
                        "backdrop-scene",
                        label.into(),
                        ("‹", "›"),
                        |s| s.backdrop = step_scene(&s.backdrop, -1),
                        |s| s.backdrop = step_scene(&s.backdrop, 1),
                        cx,
                    ),
                    cx,
                ))
                .child(row(
                    "Strength",
                    None,
                    stepper(
                        "backdrop-strength",
                        format!("{:.0}%", s.backdrop_strength * 100.0),
                        ("−", "+"),
                        |s| {
                            s.backdrop_strength =
                                ((s.backdrop_strength - 0.05) * 20.0).round() / 20.0
                        },
                        |s| {
                            s.backdrop_strength =
                                ((s.backdrop_strength + 0.05) * 20.0).round() / 20.0
                        },
                        cx,
                    ),
                    cx,
                ));
        }

        let theme_accent = s.accent().is_none();
        let mut accents = div().flex().flex_wrap().items_center().gap(px(6.)).child(
            div()
                .id("accent-default")
                .px(px(8.))
                .h(px(22.))
                .flex()
                .items_center()
                .rounded(px(11.))
                .border_1()
                .border_color(if theme_accent { p.accent } else { p.line })
                .text_size(px(11.))
                .text_color(p.fg_muted)
                .cursor_pointer()
                .child("Theme")
                .on_click(|_, _, cx| keep_look(cx, None)),
        );
        for (hex, label) in ACCENTS {
            let rgb = Rgb::hex(*hex);
            let active = s.accent() == Some(rgb);
            accents = accents.child(
                div()
                    .id(SharedString::from(format!("accent-{label}")))
                    .size(px(22.))
                    .rounded(px(11.))
                    .border_2()
                    .border_color(if active {
                        p.fg
                    } else {
                        gpui::transparent_black()
                    })
                    .p(px(2.))
                    .cursor_pointer()
                    .tooltip(ui::tip(*label, None))
                    .child(div().size_full().rounded(px(9.)).bg(hsla(rgb)))
                    .on_click(move |_, _, cx| keep_look(cx, Some(rgb))),
            );
        }

        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .child(title("Theme", cx))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .pb(px(4.))
                            .child(
                                ui::button("import-theme", "Import…", ButtonKind::Normal, cx)
                                    .on_click(cx.listener(|this, _, _, cx| this.import_themes(cx))),
                            )
                            .child(
                                ui::button("themes-folder", "Folder", ButtonKind::Ghost, cx)
                                    .on_click(|_, _, cx| {
                                        let dir = crate::settings::themes_dir();
                                        let _ = std::fs::create_dir_all(&dir);
                                        cx.open_with_system(&dir);
                                    }),
                            ),
                    ),
            )
            .when_some(self.settings.note.clone(), |d, n| {
                d.child(div().text_size(px(11.)).text_color(p.fg_faint).child(n))
            })
            .child(toggle(
                "follow-windows",
                "Follow Windows",
                Some("Reach by night, Reach Light by day, as Windows switches between dark and light. Picking a theme turns this off."),
                s.follow_windows,
                |s| {
                    s.follow_windows = !s.follow_windows;
                },
                cx,
            ))
            .child(backdrop.pb(px(6.)))
            .child(form::shelf("univrs", builtin_cards, cx))
            .child(form::shelf("Community", community_cards, cx))
            .when(!mine.is_empty(), |d| d.child(form::shelf("Yours", mine, cx)))
            .child(
                div()
                    .pt(px(16.))
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .border_b_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(12.5)).text_color(p.fg).child("Accent"))
                            .child(div().text_size(px(11.)).text_color(p.fg_dim).child(
                                "Overrides the theme's accent: focus, selection, the mark and the star.",
                            )),
                    )
                    .child(accents),
            )
            .into_any_element()
    }

    fn dock_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = cx.global::<AppState>().settings.clone();
        let displays = crate::shell::displays();
        let target = s.target();
        let away = !target.connected(&displays);
        let this = cx.entity();
        let edge = ui::segmented(
            "edge",
            &[(Edge::Left, "Left"), (Edge::Right, "Right")],
            &s.edge,
            {
                let this = this.clone();
                move |v, _, cx| this.update(cx, |d, cx| d.place(Some(v), None, cx))
            },
            cx,
        );
        // Main follows Windows; the others are the monitors themselves.
        let names: Vec<(String, String)> = displays
            .iter()
            .enumerate()
            .map(|(i, d)| match i {
                0 => (String::new(), "Main".to_string()),
                _ => (d.id.clone(), (i + 1).to_string()),
            })
            .collect();
        let opts: Vec<(String, &str)> =
            names.iter().map(|(k, n)| (k.clone(), n.as_str())).collect();
        let current = match (target.index, away) {
            (0, _) => String::new(),
            (_, true) => "away".to_string(),
            _ => displays
                .get(target.choose(&displays))
                .map(|d| d.id.clone())
                .unwrap_or_default(),
        };
        let monitor = ui::segmented(
            "display",
            &opts,
            &current,
            {
                let this = this.clone();
                move |v, _, cx| {
                    let list = crate::shell::displays();
                    let index = list.iter().position(|d| d.id == v).unwrap_or(0);
                    let target = if v.is_empty() {
                        Default::default()
                    } else {
                        crate::displays::Target { index, id: Some(v) }
                    };
                    this.update(cx, |d, cx| d.place(None, Some(target), cx))
                }
            },
            cx,
        );
        let hidden = s.hidden_buttons.clone();
        let button = |elem: &'static str, id: &'static str, label: &str, hint: Option<&str>| {
            toggle(
                elem,
                label,
                hint,
                univrs_core::buttons::shown(&hidden, id),
                move |s| univrs_core::buttons::toggle(&mut s.hidden_buttons, id),
                cx,
            )
        };
        let own_gap = s.pane_gap;
        let gap = cx.global::<AppState>().gap;
        let spacing = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(ui::segmented(
                "spacing",
                &[(true, "Default"), (false, "Custom")],
                &own_gap.is_none(),
                move |default, _, cx| {
                    set(cx, |s| s.pane_gap = if default { None } else { Some(gap) })
                },
                cx,
            ))
            .when_some(own_gap, |d, g| {
                d.child(stepper(
                    "pane-gap",
                    format!("{g:.0}"),
                    ("−", "+"),
                    move |s| s.pane_gap = Some((g - 1.0).max(0.0)),
                    move |s| s.pane_gap = Some((g + 1.0).min(16.0)),
                    cx,
                ))
            });
        div()
            .flex()
            .flex_col()
            .child(title("Placement", cx))
            .child(row(
                "Screen edge",
                Some("The rail keeps its strip clear; maximized windows stop at it."),
                edge,
                cx,
            ))
            .when(displays.len() > 1 || away, |d| {
                d.child(row(
                    "Display",
                    Some(if away {
                        "Your display isn't connected. Reach is on the main one, and goes back when it is."
                    } else {
                        "Unplug it and Reach moves to the main display, then back when it returns."
                    }),
                    monitor,
                    cx,
                ))
            })
            .child(row(
                "Start with Windows",
                Some("Open the rail when you sign in."),
                ui::switch("autostart", self.settings.autostart, cx).on_click(cx.listener(
                    |this, _, _, cx| {
                        let on = !this.settings.autostart;
                        match crate::autostart::set(on) {
                            Ok(()) => this.settings.autostart = on,
                            Err(e) => this.settings.note = Some(e),
                        }
                        cx.notify();
                    },
                )),
                cx,
            ))
            .when_some(self.settings.note.clone(), |d, n| {
                d.child(div().pt(px(6.)).text_size(px(11.)).text_color(ui::palette(cx).warn).child(n))
            })
            .child(toggle(
                "yield",
                "Step aside for full screen",
                Some("A full screen app or session on that display covers the rail."),
                s.yield_to_fullscreen,
                |s| s.yield_to_fullscreen = !s.yield_to_fullscreen,
                cx,
            ))
            .child(title("Frame", cx))
            .child(row(
                "Spacing",
                Some("Round the card. Orbit matches your Orbit panes, so the two line up side by side."),
                spacing,
                cx,
            ))
            .child(toggle(
                "wordmark",
                "Wordmark",
                Some("The name beside the star."),
                s.show_wordmark,
                |s| s.show_wordmark = !s.show_wordmark,
                cx,
            ))
            .child(button(
                "btn-menu",
                "menu",
                "Menu button",
                Some("Everything Reach does. The menu and Settings buttons are never both hidden."),
            ))
            .child(button("btn-settings", "settings", "Settings button", None))
            .child(button(
                "btn-fold",
                "fold",
                "Fold button",
                Some("Always there while the panel stays out when you click away."),
            ))
            .child(toggle(
                "rail-pins",
                "Pinned on the rail",
                Some("Off shows open sessions only."),
                s.rail_pins,
                |s| s.rail_pins = !s.rail_pins,
                cx,
            ))
            .child(title("Panel", cx))
            .child(row(
                "Width",
                Some("How wide the panel opens over the desktop."),
                stepper(
                    "panel-width",
                    format!("{:.0} pt", s.panel_width),
                    ("−", "+"),
                    |s| s.panel_width = (s.panel_width - 8.0).clamp(PANEL_MIN, PANEL_MAX),
                    |s| s.panel_width = (s.panel_width + 8.0).clamp(PANEL_MIN, PANEL_MAX),
                    cx,
                ),
                cx,
            ))
            .child(toggle(
                "open-on-hover",
                "Open on hover",
                Some("Rest the pointer on the top star section to open the panel; it folds when the pointer leaves."),
                s.open_on_hover,
                |s| s.open_on_hover = !s.open_on_hover,
                cx,
            ))
            .child(toggle(
                "fold-on-blur",
                "Fold when you click away",
                Some("Off keeps the panel out until you fold it."),
                s.fold_on_blur,
                |s| s.fold_on_blur = !s.fold_on_blur,
                cx,
            ))
            .when(s.open_on_hover, |d| {
                d.child(row(
                    "Hover delay",
                    None,
                    stepper(
                        "hover-delay",
                        format!("{} ms", s.hover_delay_ms),
                        ("−", "+"),
                        |s| s.hover_delay_ms = s.hover_delay_ms.saturating_sub(40),
                        |s| s.hover_delay_ms = (s.hover_delay_ms + 40).min(1500),
                        cx,
                    ),
                    cx,
                ))
            })
            .into_any_element()
    }

    fn remote_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let r = cx.global::<AppState>().settings.rdp.clone();
        let audio = ui::segmented(
            "audio",
            &[
                ("local".to_string(), "Here"),
                ("remote".to_string(), "Remote"),
                ("off".to_string(), "Off"),
            ],
            &r.audio,
            |v, _, cx| set(cx, |s| s.rdp.audio = v),
            cx,
        );
        let size_label = crate::settings::WINDOW_SIZES
            .iter()
            .find(|(k, _)| *k == r.window_size)
            .map(|(_, l)| l.to_string())
            .unwrap_or_else(|| r.window_size.replace('x', " × "));
        let size = stepper(
            "window-size",
            size_label,
            ("‹", "›"),
            |s| s.rdp.window_size = step_size(&s.rdp.window_size, -1),
            |s| s.rdp.window_size = step_size(&s.rdp.window_size, 1),
            cx,
        );
        let depth = ui::segmented(
            "depth",
            &[(15u32, "15"), (16, "16"), (24, "24"), (32, "32 bit")],
            &r.color_depth,
            |v, _, cx| set(cx, |s| s.rdp.color_depth = v),
            cx,
        );
        let choice = |id: &str,
                      options: &[(&str, &str)],
                      current: &String,
                      pick: fn(&mut Settings, String),
                      cx: &App| {
            let options: Vec<(String, &str)> =
                options.iter().map(|(k, l)| (k.to_string(), *l)).collect();
            ui::segmented(
                id,
                &options,
                current,
                move |v, _, cx| set(cx, |s| pick(s, v)),
                cx,
            )
        };
        let quality = choice(
            "quality",
            &[
                ("auto", "Auto"),
                ("lan", "LAN"),
                ("broadband", "Broadband"),
                ("low", "Slow"),
            ],
            &r.connection,
            |s, v| s.rdp.connection = v,
            cx,
        );
        let keyboard = choice(
            "keyboard",
            &[
                ("local", "Here"),
                ("remote", "Remote"),
                ("fullscreen", "Full screen only"),
            ],
            &r.keyboard,
            |s, v| s.rdp.keyboard = v,
            cx,
        );
        let server = choice(
            "server-auth",
            &[
                ("warn", "Ask"),
                ("refuse", "Refuse"),
                ("connect", "Connect"),
            ],
            &r.server_auth,
            |s, v| s.rdp.server_auth = v,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .child(title("Display", cx))
            .child(note(
                "What Remote Desktop is asked for when Reach opens a desktop. RemoteApps get the device settings here too, unless one is set to use its file's own.",
                cx,
            ))
            .child(toggle(
                "full-screen",
                "Full screen",
                Some("Otherwise the session opens in a window."),
                r.full_screen,
                |s| s.rdp.full_screen = !s.rdp.full_screen,
                cx,
            ))
            .when(!r.full_screen, |d| d.child(row("Window size", None, size, cx)))
            .child(toggle(
                "all-monitors",
                "Use all displays",
                None,
                r.all_monitors,
                |s| s.rdp.all_monitors = !s.rdp.all_monitors,
                cx,
            ))
            .child(toggle(
                "smart-sizing",
                "Scale to fit",
                Some("Scale the desktop to the window instead of scrolling."),
                r.smart_sizing,
                |s| s.rdp.smart_sizing = !s.rdp.smart_sizing,
                cx,
            ))
            .child(row("Colour", None, depth, cx))
            .child(title("Experience", cx))
            .child(row(
                "Connection",
                Some("How much Windows draws: wallpaper, font smoothing, animation."),
                quality,
                cx,
            ))
            .child(toggle(
                "reconnect",
                "Reconnect if it drops",
                None,
                r.auto_reconnect,
                |s| s.rdp.auto_reconnect = !s.rdp.auto_reconnect,
                cx,
            ))
            .child(row(
                "Windows keys",
                Some("Where Alt+Tab, the Windows key and the like go."),
                keyboard,
                cx,
            ))
            .child(title("Local resources", cx))
            .child(toggle(
                "clipboard",
                "Clipboard",
                Some("Copy and paste between this PC and the session."),
                r.clipboard,
                |s| s.rdp.clipboard = !s.rdp.clipboard,
                cx,
            ))
            .child(toggle(
                "printers",
                "Printers",
                None,
                r.printers,
                |s| s.rdp.printers = !s.rdp.printers,
                cx,
            ))
            .child(toggle(
                "drives",
                "Drives",
                Some("Every local drive, as Remote Desktop's own checkbox shares them."),
                r.drives,
                |s| s.rdp.drives = !s.rdp.drives,
                cx,
            ))
            .child(toggle(
                "smart-cards",
                "Smart cards",
                None,
                r.smart_cards,
                |s| s.rdp.smart_cards = !s.rdp.smart_cards,
                cx,
            ))
            .child(toggle(
                "microphone",
                "Microphone",
                None,
                r.microphone,
                |s| s.rdp.microphone = !s.rdp.microphone,
                cx,
            ))
            .child(toggle(
                "camera",
                "Cameras",
                None,
                r.camera,
                |s| s.rdp.camera = !s.rdp.camera,
                cx,
            ))
            .child(row("Sound", None, audio, cx))
            .child(title("Security", cx))
            .child(row(
                "Unverified server",
                Some("When Windows can't confirm the server is who it says."),
                server,
                cx,
            ))
            .into_any_element()
    }

    /// Merge a library file into this one and save it. New groups come in
    /// folded or open, as the setting says.
    pub(super) fn bring_in(
        &mut self,
        path: &std::path::Path,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let (incoming, report) = crate::library::read_import(path)?;
        let fold = cx.global::<AppState>().settings.groups_folded;
        let lib = cx.global_mut::<crate::library::Library>();
        if lib.sample {
            return Err("This is the demo set (REACH_DEMO); nothing is saved.".into());
        }
        let previous = lib.clone();
        lib.merge(incoming);
        if let Err(e) = lib.save() {
            *lib = previous;
            return Err(format!("Couldn't save library.toml: {e}"));
        }
        let had = previous.groups();
        let new = lib.groups().into_iter().filter(|g| !had.contains(g));
        if fold {
            self.folded.extend(new.map(|g| format!("group:{g}")));
        }
        Ok(report.summary())
    }

    /// Bring a library in: Reach's own export, or Reach 2's backup.
    fn import_library(&mut self, cx: &mut Context<Self>) {
        self.prompting = true;
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = rx
                .await
                .ok()
                .and_then(|r| r.ok())
                .flatten()
                .and_then(|v| v.into_iter().next());
            let _ = this.update(cx, |this, cx| {
                this.prompting = false;
                let Some(path) = picked else { return };
                let message = this.bring_in(&path, cx).unwrap_or_else(|e| e);
                this.settings.note = Some(message);
                cx.notify();
            });
        })
        .detach();
    }

    /// Write the library (no passwords) to a file of your choosing.
    pub(super) fn export_library(&mut self, cx: &mut Context<Self>) {
        self.prompting = true;
        let dir = dirs::document_dir().unwrap_or_else(std::env::temp_dir);
        let rx = cx.prompt_for_new_path(&dir, Some("reach-library.toml"));
        cx.spawn(async move |this, cx| {
            let picked = rx.await.ok().and_then(|r| r.ok()).flatten();
            let _ = this.update(cx, |this, cx| {
                this.prompting = false;
                let Some(path) = picked else { return };
                let lib = cx.global::<crate::library::Library>();
                let saved = lib.export_text().and_then(|text| {
                    univrs_core::paths::write_atomic(&path, &text).map_err(|e| e.to_string())
                });
                let ok = saved.is_ok();
                let message = match saved {
                    Ok(()) => format!(
                        "Exported {} connections and {} credentials to {}.",
                        lib.connections.len(),
                        lib.credentials.len(),
                        path.display()
                    ),
                    Err(e) => format!("Couldn't export: {e}"),
                };
                // Said where you are: Settings, or the list (from the menu).
                if this.settings.open {
                    this.settings.note = Some(message);
                } else {
                    this.good_news = ok.then(|| message.clone());
                    this.notice = (!ok).then_some(message);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear_recent(&mut self, cx: &mut Context<Self>) {
        let lib = cx.global_mut::<crate::library::Library>();
        let previous = lib.clone();
        for c in &mut lib.connections {
            c.last_used = None;
        }
        if let Err(e) = lib.save() {
            *lib = previous;
            self.settings.note = Some(format!("Couldn't save library.toml: {e}"));
        }
        cx.notify();
    }

    fn library_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let lib = cx.global::<crate::library::Library>();
        let (conns, creds) = (lib.connections.len(), lib.credentials.len());
        div()
            .flex()
            .flex_col()
            .child(title("Move your library", cx))
            .child(note(
                "Connections, groups, pins and credential names travel; passwords stay in Windows Credential Manager on this PC, so a credential brought in asks for its password once.",
                cx,
            ))
            .child(row(
                "Import",
                Some("A Reach library file, or a backup exported from the older Reach 2 app. Entries already here are updated, not doubled."),
                ui::button("import-library", "Import…", ButtonKind::Normal, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.import_library(cx))),
                cx,
            ))
            .child(row(
                "Export",
                Some("Everything but passwords, as a file to keep or carry to another PC."),
                ui::button("export-library", "Export…", ButtonKind::Normal, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.export_library(cx))),
                cx,
            ))
            .when_some(self.settings.note.clone(), |d, n| {
                d.child(
                    div()
                        .pt(px(10.))
                        .text_size(px(11.5))
                        .line_height(px(17.))
                        .text_color(p.fg_muted)
                        .child(n),
                )
            })
            .child(title("List", cx))
            .child(row(
                "Spacing",
                Some("Between connections, credentials and groups."),
                ui::segmented(
                    "list-spacing",
                    &[(false, "Comfortable"), (true, "Compact")],
                    &cx.global::<AppState>().settings.compact_list,
                    |v, _, cx| set(cx, |s| s.compact_list = v),
                    cx,
                ),
                cx,
            ))
            .child(toggle(
                "list-details",
                "Details under names",
                Some("The address, file or user name. Off, each is one line, and resting on it shows the rest."),
                cx.global::<AppState>().settings.list_details,
                |s| s.list_details = !s.list_details,
                cx,
            ))
            .child(toggle(
                "groups-folded",
                "Groups start folded",
                Some("From the next time Reach starts."),
                cx.global::<AppState>().settings.groups_folded,
                |s| s.groups_folded = !s.groups_folded,
                cx,
            ))
            .child(row(
                "Recent",
                Some("Forget when each connection was last opened."),
                ui::button("clear-recent", "Clear", ButtonKind::Normal, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.clear_recent(cx))),
                cx,
            ))
            .child(
                div()
                    .pt(px(14.))
                    .text_size(px(11.))
                    .text_color(p.fg_faint)
                    .child(format!("This library: {conns} connections, {creds} credentials.")),
            )
            .into_any_element()
    }

    fn text_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = cx.global::<AppState>().settings.clone();
        let faces = |ids: &'static str,
                     offered: &[&'static str],
                     current: &str,
                     pick: fn(&mut Settings, String),
                     cx: &App| {
            let p = ui::palette(cx);
            let mut names: Vec<String> = offered
                .iter()
                .filter(|n| n.starts_with("Geist") || self.settings.fonts.iter().any(|f| f == *n))
                .map(|n| n.to_string())
                .collect();
            if !names.iter().any(|n| n == current) {
                names.push(current.to_string());
            }
            div()
                .flex()
                .flex_wrap()
                .gap(px(5.))
                .py(px(8.))
                .border_b_1()
                .border_color(p.line)
                .children(names.into_iter().map(|name| {
                    let on = name == current;
                    let picked = name.clone();
                    div()
                        .id(SharedString::from(format!("{ids}-{name}")))
                        .px(px(8.))
                        .h(px(22.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if on { p.accent_line } else { p.line })
                        .when(on, |d| d.bg(p.accent_soft))
                        .text_size(px(11.5))
                        .font_family(SharedString::from(name.clone()))
                        .text_color(if on { p.accent } else { p.fg_dim })
                        .cursor_pointer()
                        .hover(|s| s.text_color(p.fg).bg(p.hover))
                        .child(name)
                        .on_click(move |_, _, cx| set(cx, |s| pick(s, picked.clone())))
                }))
        };
        let interface = faces(
            "ui-face",
            &[
                "Geist",
                "Segoe UI",
                "Segoe UI Variable",
                "Inter",
                "Calibri",
                "Verdana",
            ],
            &s.ui_font,
            |s, v| s.ui_font = v,
            cx,
        );
        let mono = faces(
            "mono-face",
            &[
                "Geist Mono",
                "Cascadia Mono",
                "Cascadia Code",
                "Consolas",
                "JetBrains Mono",
                "Fira Code",
                "Courier New",
            ],
            &s.mono_font,
            |s, v| s.mono_font = v,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .child(title("Interface font", cx))
            .child(interface)
            .child(title("Address and key font", cx))
            .child(mono)
            .child(title("Size", cx))
            .child(row(
                "Text size",
                Some("Names, labels and menus. Addresses follow in the mono face."),
                stepper(
                    "ui-size",
                    format!("{:.1}", s.ui_font_size),
                    ("−", "+"),
                    |s| s.ui_font_size = (s.ui_font_size - 0.5).clamp(10.0, 16.0),
                    |s| s.ui_font_size = (s.ui_font_size + 0.5).clamp(10.0, 16.0),
                    cx,
                ),
                cx,
            ))
            .child(div().h(px(10.)))
            .child(note(
                "Geist and Geist Mono are the family's faces. Titles stay in Geist Serif.",
                cx,
            ))
            .into_any_element()
    }

    fn keys_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let s = cx.global::<AppState>().settings.clone();
        let recording_now = self.settings.recording;
        let key_row = |name: &'static str,
                       label: String,
                       current: String,
                       custom: bool,
                       cx: &mut Context<Self>| {
            let recording = recording_now == Some(name);
            div()
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(10.))
                .border_b_1()
                .border_color(p.line)
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.5))
                        .text_color(p.fg)
                        .child(label),
                )
                .when(custom && !recording, |d| {
                    d.child(
                        div()
                            .id(SharedString::from(format!("reset-{name}")))
                            .text_size(px(11.))
                            .text_color(p.fg_dim)
                            .cursor_pointer()
                            .hover(|s| s.text_color(p.fg))
                            .child("Reset")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                if name == "hotkey" {
                                    let d = Settings::default().hotkey;
                                    let key = crate::settings::parse_hotkey(&d);
                                    set(cx, |s| s.hotkey = d);
                                    Dock::shell(cx).send(Cmd::Hotkey(key));
                                } else {
                                    set(cx, |s| {
                                        s.keybindings.remove(name);
                                    });
                                    let kb = cx.global::<AppState>().settings.keybindings.clone();
                                    actions::bind_keys(cx, &kb);
                                }
                            })),
                    )
                })
                .child(
                    form::key_cell(
                        SharedString::from(format!("key-{name}")),
                        ui::keys::pretty_keys(&current),
                        recording,
                        custom,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.settings.recording = Some(name);
                        w.focus(&this.settings_focus.clone());
                        cx.notify();
                    })),
                )
                .into_any_element()
        };
        let global = key_row(
            "hotkey",
            "Open or fold Reach".into(),
            s.hotkey.clone(),
            s.hotkey != Settings::default().hotkey,
            cx,
        );
        let mut dock_keys = div().flex().flex_col();
        for (name, _, _, w, ctx) in actions::defaults() {
            if ctx != Some("Dock") {
                continue;
            }
            let current = s
                .keybindings
                .get(name)
                .cloned()
                .unwrap_or_else(|| w.to_string());
            let custom = s.keybindings.contains_key(name);
            let label = match name {
                "dismiss" => "Fold the dock".to_string(),
                "confirm" => "Connect to the selected".to_string(),
                "select_next" => "Next connection".to_string(),
                "select_previous" => "Previous connection".to_string(),
                "new_connection" => "New desktop".to_string(),
                "open_settings" => "Settings".to_string(),
                "app_menu" => "Menu".to_string(),
                other => {
                    let l = other.replace('_', " ");
                    l[..1].to_uppercase() + &l[1..]
                }
            };
            dock_keys = dock_keys.child(key_row(name, label, current, custom, cx));
        }
        div()
            .flex()
            .flex_col()
            .child(title("Global", cx))
            .child(note(
                "Works from any app. Click it, then press the new keys. Esc cancels.",
                cx,
            ))
            .child(global)
            .when_some(self.settings.note.clone(), |d, n| {
                d.child(
                    div()
                        .pt(px(6.))
                        .text_size(px(11.))
                        .text_color(p.warn)
                        .child(n),
                )
            })
            .child(title("In the dock", cx))
            .child(dock_keys)
            .into_any_element()
    }

    fn about_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let dir = config_dir();
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .pt(px(22.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(icon(Icon::Star, 28., p.accent))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_family(ui::display_font(cx))
                                    .text_size(px(30.))
                                    .text_color(p.fg)
                                    .child("Reach"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_family(ui::mono_font(cx))
                                    .text_color(p.fg_dim)
                                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                            ),
                    ),
            )
            .child(div().text_size(px(12.5)).text_color(p.fg_muted).child(
                "Remote desktops and RemoteApps on the edge of the screen, from Loser Labs. GPU-rendered, written in Rust. No telemetry.",
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(ui::eyebrow("Config", cx))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_family(ui::mono_font(cx))
                            .text_color(p.fg)
                            .child(dir.display().to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        ui::button("open-config", "Open config folder", ButtonKind::Normal, cx)
                            .on_click(|_, _, cx| {
                                let dir = config_dir();
                                let _ = std::fs::create_dir_all(&dir);
                                cx.open_with_system(&dir);
                            }),
                    )
                    .child(
                        ui::button("quit-reach", "Quit Reach", ButtonKind::Normal, cx)
                            .on_click(|_, _, cx| crate::quit(cx)),
                    )
                    .child(
                        ui::button("open-settings", "Open settings.toml", ButtonKind::Ghost, cx)
                            .on_click(|_, _, cx| {
                                if Settings::ensure_file().is_ok() {
                                    cx.open_with_system(&settings_file());
                                }
                            }),
                    ),
            )
            .child(
                div().text_size(px(11.)).text_color(p.fg_faint).child(
                    "Fonts: Geist, Geist Mono, Geist Serif by Vercel (SIL Open Font License).",
                ),
            )
            .into_any_element()
    }

    /// The settings card, in the dock's card.
    pub(super) fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let content = match self.settings.section {
            Section::Themes => self.themes_section(cx),
            Section::Dock => self.dock_section(cx),
            Section::Remote => self.remote_section(cx),
            Section::Library => self.library_section(cx),
            Section::Text => self.text_section(cx),
            Section::Keys => self.keys_section(cx),
            Section::About => self.about_section(cx),
        };
        let current = self.settings.section;
        let nav: Vec<AnyElement> = SECTIONS
            .iter()
            .map(|&(section, id, label, i)| {
                form::nav_item(id, label, i, section == current, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.section = section;
                        this.settings.recording = None;
                        this.settings.note = None;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .track_focus(&self.settings_focus)
            .key_context("Overlay Settings")
            .on_key_down(cx.listener(Self::settings_key_down))
            .on_action(
                cx.listener(|this, _: &actions::Dismiss, w, cx| this.settings_dismiss(w, cx)),
            )
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl(px(16.))
                    .pr(px(8.))
                    .py(px(6.))
                    .border_b_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .font_family(ui::display_font(cx))
                            .text_size(px(16.))
                            .text_color(p.fg)
                            .child("Settings"),
                    )
                    .child(
                        ui::icon_button("settings-close", Icon::Close, false, cx)
                            .tooltip(ui::tip("Close settings", Some("Esc".into())))
                            .on_click(cx.listener(|this, _, w, cx| this.close_settings(w, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("settings-nav")
                            .w(px(156.))
                            .flex_none()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(10.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .bg(p.bg)
                            .border_r_1()
                            .border_color(p.line)
                            .children(nav),
                    )
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(16.))
                            .pb(px(28.))
                            .child(content),
                    ),
            )
            .into_any_element()
    }
}

/// Pick an accent, keeping the theme on screen.
fn keep_look(cx: &mut App, accent: Option<Rgb>) {
    let name = cx.global::<AppState>().theme.name.clone();
    set(cx, |s| {
        if !s.follow_windows {
            s.theme = name;
        }
        s.accent = match accent {
            Some(c) => format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b),
            None => "theme".into(),
        };
    })
}

/// A theme as a card: two dock rows in its colours.
fn theme_card(t: &univrs_core::theme::Theme, active: bool, cx: &App) -> AnyElement {
    let c = |r: Rgb| hsla(r);
    let n = &t.terminal.normal;
    let line = |label: &'static str, tone: Rgb, name: &'static str, addr: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().w(px(20.)).text_color(c(tone)).child(label))
            .child(div().text_color(c(t.terminal.foreground)).child(name))
            .child(div().text_color(c(t.ui.fg_faint)).child(addr))
    };
    let sample = div()
        .h(px(52.))
        .px(px(8.))
        .py(px(7.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .bg(c(t.terminal.background))
        .font_family(ui::mono_font(cx))
        .text_size(px(10.))
        .child(line("rdp", t.ui.accent, "app-01", "10.20.4.11"))
        .child(line("app", n[2], "Inventory", ".rdp"))
        .child(
            div().flex().gap(px(2.)).children(
                n.iter()
                    .map(|col| div().w(px(12.)).h(px(4.)).rounded(px(1.)).bg(c(*col))),
            ),
        );
    let name = t.name.clone();
    form::theme_card(
        name.clone(),
        active,
        sample,
        form::CardColors {
            accent: c(t.ui.accent),
            panel: c(t.ui.panel),
            fg: c(t.ui.fg),
        },
        cx,
    )
    .on_click(move |_, _, cx| {
        let n = name.clone();
        set(cx, |s| {
            s.theme = n;
            s.follow_windows = false;
        })
    })
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_sizes_step_round_from_fit() {
        assert_eq!(step_size("fit", 1), "1280x720");
        assert_eq!(step_size("fit", -1), "2560x1440");
        assert_eq!(step_size("odd", 1), "1280x720");
    }

    #[test]
    fn scenes_step_round_and_start_with_reach() {
        assert_eq!(scenes()[0], "comet");
        assert_eq!(step_scene("comet", -1), *scenes().last().unwrap());
        assert_eq!(step_scene("comet", 1), "theme");
        assert_eq!(step_scene("nonsense", 1), "theme");
    }
}
