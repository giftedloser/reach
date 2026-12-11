//! The app menu's own window. The dock is a narrow strip, so a menu kept
//! inside it would have no room for submenus. This is a clear window that
//! covers the dock and the desktop beside it, as wide as the menu needs and
//! no further than the display; the shell puts it there. A click anywhere
//! in it but on the menu closes the menu.

use super::{app_menu, Dock, Out};
use crate::{actions::AppMenu, settings::Edge, shell::Cmd, state::AppState};
use gpui::{
    div, prelude::*, px, AnyWindowHandle, App, Bounds, Context, Entity, FocusHandle, Pixels, Point,
    Subscription, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowHandle, WindowKind, WindowOptions,
};
use std::time::Duration;
use univrs_ui::{
    self as ui,
    menu::{self, Entry},
};

/// How long activation takes to settle when the keyboard moves between the
/// dock and its menu.
const SETTLE: Duration = Duration::from_millis(80);
/// The menu's shadow, and the space it keeps from the window's edge.
const ROOM: f32 = 34.0;

pub struct OverMenu {
    dock: WeakEntity<Dock>,
    /// The dock's width while the menu is open: where it is in this window.
    dock_w: f32,
    _subs: Vec<Subscription>,
}

impl OverMenu {
    fn new(
        dock: Entity<Dock>,
        dock_w: f32,
        focus: FocusHandle,
        home: AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        window.focus(&focus);
        let subs = vec![
            // The menu closed: so does its window.
            cx.observe_in(&dock, window, |_, dock, window, cx| {
                if !menu::is_over(dock.read(cx)) {
                    window.remove_window();
                }
                cx.notify();
            }),
            cx.observe_release_in(&dock, window, |_, _, window, _| window.remove_window()),
            cx.observe_window_activation(window, move |this, window, cx| {
                if !window.is_window_active() {
                    if let Some(dock) = this.dock.upgrade() {
                        Dock::menu_left(&dock, home, cx);
                    }
                }
            }),
        ];
        OverMenu {
            dock: dock.downgrade(),
            dock_w,
            _subs: subs,
        }
    }
}

impl Render for OverMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &cx.global::<AppState>().settings;
        let size = s.ui_font_size;
        // The dock's left edge, as this window has it.
        let shift = match s.edge {
            Edge::Left => 0.0,
            Edge::Right => f32::from(window.viewport_size().width) - self.dock_w,
        };
        let menu = self
            .dock
            .update(cx, |dock, cx| menu::render_over(dock, shift, window, cx))
            .ok()
            .flatten();
        let dock = self.dock.clone();
        div()
            .key_context("Dock")
            .size_full()
            .relative()
            .font_family(ui::ui_font(cx))
            .text_size(px(size))
            .text_color(ui::palette(cx).fg)
            // The key that opened it closes it.
            .on_action(move |_: &AppMenu, w, cx| {
                let _ = dock.update(cx, |dock, cx| menu::close(dock, w, cx));
            })
            .children(menu)
    }
}

impl Dock {
    /// Open the app menu with its top right corner at `at` in the dock.
    pub(super) fn open_over(
        &mut self,
        at: Point<Pixels>,
        entries: Vec<Entry<Self>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let beside = menu::beside(&entries);
        let focus = menu::open_app_over(self, at, entries, window, cx);
        let dock_w = f32::from(window.viewport_size().width);
        let home = window.window_handle();
        let dock = cx.entity();
        // Drawing the menu reads the dock, so not while it's in use here.
        cx.defer(move |cx| {
            let opened = cx.open_window(options(window_size(dock_w)), |window, cx| {
                if let Ok(h) = raw_window_handle::HasWindowHandle::window_handle(&*window) {
                    if let raw_window_handle::RawWindowHandle::Win32(h) = h.as_raw() {
                        Dock::shell(cx).send(Cmd::Menu(h.hwnd.get(), beside + ROOM));
                    }
                }
                let dock = dock.clone();
                cx.new(|cx| OverMenu::new(dock, dock_w, focus, home, window, cx))
            });
            dock.update(cx, |dock, cx| match opened {
                Ok(h) => dock.over = Some(h),
                Err(e) => {
                    log::error!("reach: couldn't open the menu: {e}");
                    dock.menu = None;
                    cx.notify();
                }
            });
        });
    }

    /// The menu's window or the dock lost the keyboard. If neither has it
    /// shortly after, another app does: close the menu, and fold if the
    /// dock folds when you click away.
    pub(super) fn menu_left(dock: &Entity<Dock>, home: AnyWindowHandle, cx: &mut App) {
        let dock = dock.downgrade();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = cx.update(|cx| {
                let here = home
                    .update(cx, |_, window, _| window.is_window_active())
                    .unwrap_or(false);
                let _ = dock.update(cx, |dock, cx| {
                    let over: Option<WindowHandle<OverMenu>> = dock.over;
                    let there = over.and_then(|w| w.is_active(cx)).unwrap_or(false);
                    if here || there || !menu::is_over(dock) {
                        return;
                    }
                    dock.menu = None;
                    let folds = cx.global::<AppState>().settings.fold_on_blur;
                    if folds && dock.out.is_some() && !dock.prompting {
                        dock.fold(cx);
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    /// Open the app menu under its button, or close it.
    pub(super) fn toggle_app_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if menu::is_open(self) {
            menu::close(self, window, cx);
            return;
        }
        self.out = Some(Out::Held);
        let entries = self.app_menu(cx);
        let at = app_menu::corner(window, cx);
        self.open_over(at, entries, window, cx);
    }
}

/// Made out of sight and only roughly placed: the shell gives it its place
/// and shows it.
fn options(bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: None,
            appears_transparent: false,
            traffic_light_position: None,
        }),
        focus: false,
        show: false,
        kind: WindowKind::Normal,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(WindowDecorations::Server),
        app_id: Some("dev.loserlabs.Reach".into()),
        ..Default::default()
    }
}

fn window_size(dock_w: f32) -> Bounds<Pixels> {
    Bounds::new(
        gpui::point(px(0.), px(0.)),
        gpui::size(px(dock_w), px(600.)),
    )
}
