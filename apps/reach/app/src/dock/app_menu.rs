//! The app menu (☰) and what right-clicking the title strip offers.
//! Everything here is also a button, a setting or a key; the menu is the
//! place to find it.

use super::{settings_view::Section, Dock, Out, Tab, TITLE_H};
use crate::{
    displays::{Display, Target},
    library::{Kind, Library},
    settings::{Edge, Settings},
    shell,
    state::AppState,
};
use gpui::{point, px, App, Context, Pixels, Point, Window};
use univrs_core::buttons;
use univrs_ui::{
    menu::{self, item, sub, Entry},
    Icon,
};

const ISSUES: &str = "https://github.com/giftedloser/reach/issues";

/// The title strip's buttons that can be hidden, in its order.
pub const BUTTONS: &[(&str, &str)] =
    &[("settings", "Settings"), ("menu", "Menu"), ("fold", "Fold")];

/// The space after the strip's last button, so the fold button sits where
/// the rail's star is.
pub const STRIP_END: f32 = shell::RAIL_W / 2.0 - 12.0;
/// The fold button and the hairline before it, with their spaces.
const FOLD_W: f32 = 24.0 + 6.0 + 13.0 + 6.0;

/// A panel that stays out always has its fold button.
pub fn shows_fold(s: &Settings) -> bool {
    buttons::shown(&s.hidden_buttons, "fold") || !s.fold_on_blur
}

/// Where the app menu hangs from: its button's right corner.
pub fn corner(window: &Window, cx: &App) -> Point<Pixels> {
    let fold = if shows_fold(&cx.global::<AppState>().settings) {
        FOLD_W
    } else {
        0.0
    };
    let right = f32::from(window.viewport_size().width) - STRIP_END - fold;
    point(px(right), px(TITLE_H - 2.0))
}

fn act(
    label: impl Into<gpui::SharedString>,
    binding: Option<&str>,
    cx: &App,
    run: impl Fn(&mut Dock, &mut Window, &mut Context<Dock>) + 'static,
) -> Entry<Dock> {
    item(label, None, binding, cx, run)
}

impl Dock {
    /// Open or close the app menu from the keyboard, with the first item
    /// ready.
    pub(super) fn app_menu_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_app_menu(window, cx);
        menu::select_first(self, cx);
    }

    pub(super) fn app_menu(&self, cx: &App) -> Vec<Entry<Self>> {
        let groups = cx.global::<Library>().groups();
        let all_folded = self.all_folded(&groups);
        vec![
            sub(
                "New",
                Some(Icon::Plus),
                vec![
                    act("Desktop", Some("new_connection"), cx, |d, w, cx| {
                        d.leave_settings(w, cx);
                        d.edit_connection(None, Kind::Rdp, w, cx)
                    }),
                    act("RemoteApp", None, cx, |d, w, cx| {
                        d.leave_settings(w, cx);
                        d.edit_connection(None, Kind::App, w, cx)
                    }),
                    act("Group", None, cx, |d, w, cx| {
                        d.leave_settings(w, cx);
                        d.edit_group(None, w, cx)
                    }),
                    act("Credential", None, cx, |d, w, cx| {
                        d.leave_settings(w, cx);
                        d.set_tab(Tab::Credentials, w, cx);
                        d.edit_credential(None, w, cx)
                    }),
                ],
            ),
            sub(
                "Library",
                Some(Icon::Folder),
                vec![
                    act("Import…", None, cx, |d, w, cx| d.import_file(w, cx)),
                    act("Export…", None, cx, |d, _, cx| d.export_library(cx)),
                    Entry::Separator,
                    act(
                        if all_folded {
                            "Open all groups"
                        } else {
                            "Fold all groups"
                        },
                        None,
                        cx,
                        move |d, _, cx| d.fold_groups(!all_folded, cx),
                    )
                    .enabled(!groups.is_empty()),
                ],
            ),
            sub("Dock", Some(Icon::Sidebar), dock_menu(cx)),
            Entry::Separator,
            item(
                "Themes…",
                Some(Icon::Palette),
                None,
                cx,
                |d: &mut Self, w, cx| d.settings_at(Section::Themes, w, cx),
            ),
            item(
                "Settings",
                Some(Icon::Settings),
                Some("open_settings"),
                cx,
                |d: &mut Self, w, cx| d.open_settings(w, cx),
            ),
            Entry::Separator,
            sub(
                "Help",
                Some(Icon::Star),
                vec![
                    act("Keyboard shortcuts", None, cx, |d, w, cx| {
                        d.settings_at(Section::Keys, w, cx)
                    }),
                    act("Report a problem…", None, cx, |_, _, cx| {
                        cx.open_url(ISSUES)
                    }),
                    Entry::Separator,
                    act("About Reach", None, cx, |d, w, cx| {
                        d.settings_at(Section::About, w, cx)
                    }),
                ],
            ),
            item(
                "Quit Reach",
                Some(Icon::Close),
                None,
                cx,
                |_: &mut Self, _, cx| crate::quit(cx),
            ),
        ]
    }

    /// Right-clicking the title strip: which buttons it shows.
    pub(super) fn strip_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = &cx.global::<AppState>().settings;
        let mut entries: Vec<_> = BUTTONS
            .iter()
            .map(|&(id, label)| {
                act(label, None, cx, move |_, _, cx| {
                    super::settings_view::set(cx, |s| buttons::toggle(&mut s.hidden_buttons, id))
                })
                .checked(buttons::shown(&s.hidden_buttons, id))
            })
            .collect();
        entries.extend([
            Entry::Separator,
            act("Wordmark", None, cx, |_, _, cx| {
                super::settings_view::set(cx, |s| s.show_wordmark = !s.show_wordmark)
            })
            .checked(s.show_wordmark),
            Entry::Separator,
            act("Dock settings…", None, cx, |d, w, cx| {
                d.settings_at(Section::Dock, w, cx)
            }),
        ]);
        self.out = Some(Out::Held);
        menu::open(self, at, entries, window, cx);
    }

    /// Settings, open at a section.
    fn settings_at(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(window, cx);
        self.settings.section = section;
        cx.notify();
    }

    fn leave_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.open {
            self.close_settings(window, cx);
        }
    }

    pub(super) fn all_folded(&self, groups: &[String]) -> bool {
        groups
            .iter()
            .all(|g| self.folded.contains(&format!("group:{g}")))
    }

    /// Fold every group, or open them all.
    pub(super) fn fold_groups(&mut self, fold: bool, cx: &mut Context<Self>) {
        for g in cx.global::<Library>().groups() {
            let key = format!("group:{g}");
            if fold {
                self.folded.insert(key);
            } else {
                self.folded.remove(&key);
            }
        }
        self.selected = 0;
        self.list_scroll.scroll_to_top_of_item(0);
        cx.notify();
    }
}

fn dock_menu(cx: &App) -> Vec<Entry<Dock>> {
    let s = &cx.global::<AppState>().settings;
    let edge = |label: &'static str, e: Edge| {
        act(label, None, cx, move |d, _, cx| d.place(Some(e), None, cx)).checked(s.edge == e)
    };
    let mut v = vec![
        edge("Left edge", Edge::Left),
        edge("Right edge", Edge::Right),
    ];
    let shown = display_rows(&s.target(), &shell::displays());
    if !shown.is_empty() {
        v.push(sub(
            "Display",
            None,
            shown
                .into_iter()
                .map(|(label, target, on)| {
                    act(label, None, cx, move |d, _, cx| {
                        d.place(None, Some(target.clone()), cx)
                    })
                    .checked(on)
                })
                .collect(),
        ));
    }
    v.extend([
        Entry::Separator,
        act("Open on hover", None, cx, |_, _, cx| {
            super::settings_view::set(cx, |s| s.open_on_hover = !s.open_on_hover)
        })
        .checked(s.open_on_hover),
        act("Fold when you click away", None, cx, |_, _, cx| {
            super::settings_view::set(cx, |s| s.fold_on_blur = !s.fold_on_blur)
        })
        .checked(s.fold_on_blur),
        Entry::Separator,
        act("Dock settings…", None, cx, |d, w, cx| {
            d.settings_at(Section::Dock, w, cx)
        }),
    ]);
    v
}

/// The displays to choose from, each with whether the dock is on it. None
/// when there is only the one and the dock belongs there.
fn display_rows(target: &Target, displays: &[Display]) -> Vec<(String, Target, bool)> {
    let away = !target.connected(displays);
    if displays.len() < 2 && !away {
        return Vec::new();
    }
    let on = target.choose(displays);
    let mut rows: Vec<_> = displays
        .iter()
        .enumerate()
        .map(|(i, d)| match i {
            // Main follows Windows; the others are the monitors themselves.
            0 => (
                "Main display".to_string(),
                Target::default(),
                target.index == 0,
            ),
            _ => (
                format!("Display {}", i + 1),
                Target {
                    index: i,
                    id: Some(d.id.clone()),
                },
                !away && target.index != 0 && i == on,
            ),
        })
        .collect();
    if away {
        rows.push(("Yours (not connected)".into(), target.clone(), true));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(id: &str, left: i32) -> Display {
        Display {
            id: id.into(),
            primary: left == 0,
            left,
        }
    }

    fn ticked(rows: &[(String, Target, bool)]) -> Vec<&str> {
        rows.iter().filter(|r| r.2).map(|r| r.0.as_str()).collect()
    }

    #[test]
    fn one_display_gives_no_choice() {
        assert!(display_rows(&Target::default(), &[display("a", 0)]).is_empty());
    }

    #[test]
    fn exactly_the_docks_own_display_is_ticked() {
        let two = [display("a", 0), display("b", 1920)];
        let rows = display_rows(&Target::default(), &two);
        assert_eq!(ticked(&rows), ["Main display"]);
        let second = rows[1].1.clone();
        let rows = display_rows(&second, &two);
        assert_eq!(ticked(&rows), ["Display 2"]);
        // Unplugged: the dock waits on the main one, and still belongs there.
        let rows = display_rows(&second, &two[..1]);
        assert_eq!(ticked(&rows), ["Yours (not connected)"]);
    }

    #[test]
    fn the_menu_names_real_shortcuts() {
        let names: Vec<&str> = crate::actions::defaults().iter().map(|b| b.0).collect();
        for name in ["new_connection", "open_settings", "app_menu"] {
            assert!(names.contains(&name), "{name}");
        }
    }
}
