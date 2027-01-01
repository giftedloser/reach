//! The dock: Reach's whole interface, built from the family's own parts.
//!
//! The window is the family's frame: Moon's 34px title strip (the mark and
//! the serif name) over one inset card, 10px corners, the theme's dithered
//! picture behind it under a cover of the card's colour, exactly as Orbit
//! and Moon draw theirs. Inside the card is Orbit's library: the
//! Connections | Credentials switch with its add button, the search pill,
//! folder headers, rows with their "Connect ↵" hint and hover edit button,
//! and the family's right-click menu. Editors open in the same card.
//!
//! Folded, the same frame is a 46px rail on the screen edge: the mark in
//! the title strip and a card of open and pinned connections.

mod app_menu;
mod over;
mod settings_view;
mod sheets;

use crate::{
    actions::*,
    launch,
    library::{Connection, Credential, Kind, Library},
    settings::Edge,
    shell::{self, Cmd, Event},
    state::AppState,
    vault, ShellHandle,
};
use gpui::{
    canvas, div, fill, prelude::*, px, AnyElement, App, Bounds, ClickEvent, Context, Entity,
    FocusHandle, Focusable, MouseButton, MouseDownEvent, Pixels, Point, RenderImage, SharedString,
    Subscription, Task, Window,
};
use settings_view::SettingsPage;
use sheets::{kind_tone, Sheet};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    process::Child,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use univrs_ui::{
    self as ui,
    backdrop::{self, Look, Slice},
    input::TextInput,
    menu::{self, ContextMenu, Entry, MenuHost},
    Icon,
};

/// The family's title strip.
const TITLE_H: f32 = 34.0;

/// How the card is framed, worked out as every family app works out its
/// cards: the card spacing at the sides and foot, a little under the title
/// strip, corners that grow with the space, and no frame at all when flush.
#[derive(Clone, Copy)]
struct Frame {
    margin: f32,
    top: f32,
    radius: f32,
}

impl Frame {
    fn new(gap: f32) -> Self {
        let s = ui::chrome::Spacing::of(gap);
        Self {
            margin: s.gap,
            top: s.top,
            radius: s.radius,
        }
    }

    fn of(cx: &App) -> Self {
        Self::new(cx.global::<AppState>().gap)
    }
}

/// Tooltips stay inside the window, so they never outgrow the panel.
const TIP_W: f32 = 272.0;
const HOVER_OUT: Duration = Duration::from_millis(420);

/// A Remote Desktop window Reach started and is still running.
struct Session {
    conn: Connection,
    child: Child,
    started: Instant,
    /// The connection file Reach wrote for it, removed when it ends.
    file: Option<std::path::PathBuf>,
}

/// One line of the list.
enum Row {
    Header {
        key: String,
        label: String,
        count: usize,
        folded: bool,
    },
    Conn {
        conn: Connection,
        open: Option<Instant>,
    },
    Cred(Credential),
}

/// The library's two panels, as Orbit's Scripts | Hosts.
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Connections,
    Credentials,
}

/// Why the panel is out: hover folds it when the pointer leaves; the
/// shortcut, a click or an editor keep it out until Esc or focus leaves.
#[derive(Clone, Copy, PartialEq)]
enum Out {
    Hover,
    Held,
}

/// The card's picture: made off the UI thread for the card's slice of the
/// window, as Moon makes its cards'.
#[derive(Default)]
struct Picture {
    /// The picture on screen.
    image: Option<(Look, Slice, Arc<RenderImage>)>,
    /// Recent pictures by look and size: folding and opening flip between
    /// the rail, the panel and Settings, and each is made once.
    cache: Vec<(Look, Slice, Arc<RenderImage>)>,
    pending: Option<(Look, Slice)>,
    retired: Vec<Arc<RenderImage>>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// The rail, the panel, Settings, and one spare for a theme change.
const PICTURES_KEPT: usize = 4;

impl Picture {
    /// Keep a finished picture; the oldest past the limit, and any of an
    /// older look (the theme changed), go to be freed.
    fn keep(&mut self, look: Look, slice: Slice, img: Arc<RenderImage>) {
        let mut kept = Vec::with_capacity(PICTURES_KEPT);
        for (l, s, i) in self.cache.drain(..) {
            if l == look && s != slice {
                kept.push((l, s, i));
            } else {
                self.retired.push(i);
            }
        }
        kept.push((look, slice, img));
        while kept.len() > PICTURES_KEPT {
            self.retired.push(kept.remove(0).2);
        }
        self.cache = kept;
    }

    fn cached(&self, look: Look, slice: Slice) -> Option<Arc<RenderImage>> {
        self.cache
            .iter()
            .find(|(l, s, _)| *l == look && *s == slice)
            .map(|(.., i)| i.clone())
    }
}

pub struct Dock {
    focus: FocusHandle,
    /// The settings card's own focus, so Esc there closes Settings only.
    settings_focus: FocusHandle,
    search: Entity<TextInput>,
    tab: Tab,
    out: Option<Out>,
    hover_task: Option<Task<()>>,
    /// The pointer is over the dock's window.
    pointer_over: bool,
    selected: usize,
    list_scroll: gpui::ScrollHandle,
    row_indices: Vec<usize>,
    sessions: Vec<Session>,
    errors: HashMap<String, String>,
    /// A RemoteApp whose changed file you were warned about at Connect, by
    /// id, and the file's digest then: Connect again approves that file.
    unapproved: Option<(String, String)>,
    folded: HashSet<String>,
    notice: Option<String>,
    /// What an import brought in.
    good_news: Option<String>,
    sheet: Option<Sheet>,
    settings: SettingsPage,
    menu: Option<ContextMenu<Dock>>,
    /// The app menu's own window, from the last time it was open.
    over: Option<gpui::WindowHandle<over::OverMenu>>,
    /// A file picker is open: losing focus to it mustn't fold the dock.
    prompting: bool,
    picture: Picture,
    /// Credentials with a password in Credential Manager. Asked once and
    /// kept current, never per frame.
    saved_passwords: HashSet<String>,
    _subs: Vec<Subscription>,
    /// Watches open sessions; runs only while there are any.
    poll: Option<Task<()>>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn elapsed(since: Instant) -> String {
    let m = since.elapsed().as_secs() / 60;
    match m {
        0 => "now".into(),
        1..=59 => format!("{m}m"),
        _ => format!("{}h {}m", m / 60, m % 60),
    }
}

/// Typed text that could be a host to connect to straight away.
fn looks_like_address(q: &str) -> bool {
    !q.is_empty()
        && !q.contains(char::is_whitespace)
        && q.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_' | '[' | ']'))
        && (q.contains('.') || q.contains(':') || q.chars().any(|c| c.is_ascii_digit()))
}

impl MenuHost for Dock {
    fn menu_slot(&mut self) -> &mut Option<ContextMenu<Self>> {
        &mut self.menu
    }
    fn menu_ref(&self) -> Option<&ContextMenu<Self>> {
        self.menu.as_ref()
    }
    fn menu_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Back to what is showing: Settings, an editor or the list.
        let field = self
            .sheet
            .as_ref()
            .and_then(|s| s.fields(cx).into_iter().next());
        let h = if self.settings.open {
            self.settings_focus.clone()
        } else {
            field
                .as_ref()
                .unwrap_or(&self.search)
                .read(cx)
                .focus_handle
                .clone()
        };
        window.focus(&h);
        // The app menu had the keyboard in a window of its own.
        if self.over.take().is_some() && self.out.is_some() {
            Self::shell(cx).send(Cmd::Focus);
        }
    }
}

impl Dock {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new(cx, "Search connections"));
        let mut subs = vec![cx.subscribe(&search, |this, _, ev, cx| {
            if let ui::input::InputEvent::Changed = ev {
                this.selected = 0;
                this.list_scroll.scroll_to_top_of_item(0);
                cx.notify();
            }
        })];
        subs.push(ui::keys::intercept(window, cx, Self::record_key));
        // Focus leaving Reach folds the panel, unless a file picker took it.
        subs.push(cx.observe_window_activation(window, |this, window, cx| {
            if menu::is_over(this) {
                // Its menu has the keyboard, or another app does.
                if !window.is_window_active() {
                    let dock = cx.entity();
                    Self::menu_left(&dock, window.window_handle(), cx);
                }
                return;
            }
            let folds = cx.global::<AppState>().settings.fold_on_blur;
            if folds && !window.is_window_active() && this.out.is_some() && !this.prompting {
                this.fold(cx);
            }
        }));
        // Follow Windows between light and dark.
        let dark = |w: &Window| {
            matches!(
                w.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            )
        };
        let now = dark(window);
        AppState::set_system_dark(cx, now);
        subs.push(cx.observe_window_appearance(window, move |_, window, cx| {
            let now = dark(window);
            AppState::set_system_dark(cx, now);
        }));
        // Open, Pinned and Recent start open; groups as the setting says.
        let folded = if cx.global::<AppState>().settings.groups_folded {
            cx.global::<Library>()
                .groups()
                .into_iter()
                .map(|g| format!("group:{g}"))
                .collect::<HashSet<_>>()
        } else {
            HashSet::new()
        };
        let problems = cx.global::<AppState>().problems.clone();
        let saved_passwords = cx
            .global::<Library>()
            .credentials
            .iter()
            .filter(|c| vault::has(&c.id))
            .map(|c| c.id.clone())
            .collect();
        // The tray's Connect list follows the pins.
        Self::shell(cx).send(Cmd::Pins(cx.global::<Library>().pins()));
        subs.push(cx.observe_global::<Library>(|_, cx| {
            Self::shell(cx).send(Cmd::Pins(cx.global::<Library>().pins()));
        }));
        Self {
            focus: cx.focus_handle(),
            settings_focus: cx.focus_handle(),
            search,
            tab: Tab::Connections,
            out: None,
            hover_task: None,
            selected: 0,
            list_scroll: gpui::ScrollHandle::new(),
            row_indices: Vec::new(),
            sessions: Vec::new(),
            errors: HashMap::new(),
            unapproved: None,
            folded,
            notice: (!problems.is_empty()).then(|| problems.join("\n")),
            good_news: None,
            pointer_over: false,
            sheet: None,
            settings: SettingsPage::default(),
            menu: None,
            over: None,
            prompting: false,
            picture: Picture::default(),
            saved_passwords,
            _subs: subs,
            poll: None,
        }
    }

    fn shell(cx: &App) -> &shell::Shell {
        &cx.global::<ShellHandle>().0
    }

    /// Watch open sessions until the last one closes. Repaints only when a
    /// session ends or the minutes shown beside one change.
    fn watch_sessions(&mut self, cx: &mut Context<Self>) {
        if self.poll.is_some() {
            return;
        }
        self.poll = Some(cx.spawn(async move |this, cx| {
            let mut shown: Vec<String> = Vec::new();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
                let more = this.update(cx, |this, cx| {
                    let before = this.sessions.len();
                    this.sessions.retain_mut(|s| {
                        let running = matches!(s.child.try_wait(), Ok(None));
                        if !running {
                            if let Some(f) = &s.file {
                                let _ = std::fs::remove_file(f);
                            }
                        }
                        running
                    });
                    let now: Vec<String> =
                        this.sessions.iter().map(|s| elapsed(s.started)).collect();
                    if before != this.sessions.len() || now != shown {
                        shown = now;
                        cx.notify();
                    }
                    if this.sessions.is_empty() {
                        this.poll = None;
                        false
                    } else {
                        true
                    }
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// Re-ask Credential Manager about one credential after it changed.
    pub(super) fn refresh_password(&mut self, id: &str) {
        if vault::has(id) {
            self.saved_passwords.insert(id.to_string());
        } else {
            self.saved_passwords.remove(id);
        }
    }

    // ── opening and folding ─────────────────────────────────────────────

    fn open(&mut self, why: Out, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.hover_task = None;
        if self.out != Some(Out::Held) {
            self.out = Some(why);
        }
        Self::shell(cx).send(Cmd::Expand(true));
        if why == Out::Held {
            if let Some(window) = window {
                let h = self.search.read(cx).focus_handle.clone();
                window.focus(&h);
                self.search.update(cx, |s, cx| s.select_all_text(cx));
            }
        }
        cx.notify();
    }

    fn fold(&mut self, cx: &mut Context<Self>) {
        self.hover_task = None;
        self.out = None;
        self.selected = 0;
        self.sheet = None;
        self.menu = None;
        if self.settings.open {
            self.settings.open = false;
            let w = cx.global::<AppState>().settings.panel_width;
            Self::shell(cx).send(Cmd::Width(w));
        }
        self.search.update(cx, |s, cx| s.set_text("", cx));
        Self::shell(cx).send(Cmd::Expand(false));
        cx.notify();
    }

    /// Fold and hand the keyboard back to the app that had it.
    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.out.is_none() {
            return cx.propagate();
        }
        // An editor or Settings is showing, though a click beside its fields
        // took the keyboard from it: this is still its Esc.
        if self.sheet.is_some() {
            return self.close_sheet(window, cx);
        }
        if self.settings.open {
            return self.settings_dismiss(window, cx);
        }
        // First Esc clears a search; the next folds.
        if !self.search.read(cx).text().is_empty() {
            self.search.update(cx, |s, cx| s.set_text("", cx));
            return;
        }
        self.fold(cx);
    }

    /// The pointer came over the dock or left it. Told by the window, not by
    /// an element's `on_hover`: that learns from pointer moves alone, and
    /// leaving for another window makes none, so it would stay hovered.
    fn hovered(&mut self, on: bool, cx: &mut Context<Self>) {
        match (on, self.out) {
            (true, None) => {
                let s = &cx.global::<AppState>().settings;
                if !s.open_on_hover {
                    return;
                }
                let delay = Duration::from_millis(s.hover_delay_ms);
                self.hover_task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(delay).await;
                    let _ = this.update(cx, |this, cx| this.open(Out::Hover, None, cx));
                }));
            }
            (true, Some(_)) => self.hover_task = None,
            (false, Some(Out::Hover)) => {
                self.hover_task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(HOVER_OUT).await;
                    let _ = this.update(cx, |this, cx| {
                        let busy = this.menu.is_some() || this.prompting;
                        if this.out == Some(Out::Hover) && !busy {
                            this.fold(cx)
                        }
                    });
                }));
            }
            (false, None) => self.hover_task = None,
            (false, Some(Out::Held)) => {}
        }
    }

    pub fn on_shell(&mut self, ev: Event, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            Event::Hotkey => self.open(Out::Held, Some(window), cx),
            // Out on hover: the shortcut keeps it, with the keyboard. Already
            // kept: it folds, and the keyboard goes back.
            Event::Toggle if self.out == Some(Out::Held) => self.fold(cx),
            Event::Toggle => {
                Self::shell(cx).send(Cmd::Focus);
                self.open(Out::Held, Some(window), cx);
            }
            Event::HotkeyTaken => {
                let key = ui::keys::pretty_keys(&cx.global::<AppState>().settings.hotkey);
                self.notice = Some(format!(
                    "{key} is taken by another app. Choose another shortcut in Settings."
                ));
                // Settings covers the list's notice.
                self.settings.note = Some(format!(
                    "{key} is taken by another app. Choose another shortcut."
                ));
                cx.notify();
            }
            Event::Fullscreen(_) => {}
            Event::Display(id) => {
                if let Err(e) = AppState::update_settings(cx, |s| s.display = Some(id)) {
                    self.notice = Some(e);
                }
            }
            Event::OpenSettings => {
                self.open(Out::Held, None, cx);
                self.open_settings(window, cx);
            }
            Event::Connect(id) => {
                let Some(c) = cx.global::<Library>().get(&id).cloned() else {
                    return;
                };
                self.go_from_outside(c, window, cx);
            }
            Event::Quit => crate::quit(cx),
        }
    }

    fn set_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.selected = 0;
        self.sheet = None;
        let placeholder = match tab {
            Tab::Connections => "Search connections",
            Tab::Credentials => "Search credentials",
        };
        self.search.update(cx, |s, cx| {
            s.set_text("", cx);
            s.set_placeholder(placeholder, cx);
        });
        let h = self.search.read(cx).focus_handle.clone();
        window.focus(&h);
        cx.notify();
    }

    // ── what's in the list ──────────────────────────────────────────────

    fn query(&self, cx: &App) -> String {
        self.search.read(cx).text().trim().to_string()
    }

    fn open_at(&self, id: &str) -> Option<Instant> {
        self.sessions
            .iter()
            .find(|s| s.conn.id == id)
            .map(|s| s.started)
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        match self.tab {
            Tab::Connections => self.connection_rows(cx),
            Tab::Credentials => self.credential_rows(cx),
        }
    }

    fn credential_rows(&self, cx: &App) -> Vec<Row> {
        let lib = cx.global::<Library>();
        let query = self.query(cx);
        if query.is_empty() {
            return lib.credentials.iter().cloned().map(Row::Cred).collect();
        }
        let matcher = univrs_core::fuzzy::Query::new(&query);
        let mut hits: Vec<(i32, &Credential)> = lib
            .credentials
            .iter()
            .filter_map(|c| {
                matcher
                    .rank(&format!("{} {}", c.name, c.username))
                    .map(|s| (s, c))
            })
            .collect();
        hits.sort_by_key(|h| std::cmp::Reverse(h.0));
        hits.into_iter()
            .map(|(_, c)| Row::Cred(c.clone()))
            .collect()
    }

    fn connection_rows(&self, cx: &App) -> Vec<Row> {
        let lib = cx.global::<Library>();
        let query = self.query(cx);
        let mut out = Vec::new();
        let section = |out: &mut Vec<Row>, key: String, label: String, items: Vec<Connection>| {
            if items.is_empty() {
                return;
            }
            let folded = self.folded.contains(&key);
            out.push(Row::Header {
                key,
                label,
                count: items.len(),
                folded,
            });
            if !folded {
                for c in items {
                    let open = self.open_at(&c.id);
                    out.push(Row::Conn { conn: c, open });
                }
            }
        };

        if !query.is_empty() {
            let matcher = univrs_core::fuzzy::Query::new(&query);
            let mut hits: Vec<(i32, Connection)> = lib
                .connections
                .iter()
                .chain(
                    self.sessions
                        .iter()
                        .map(|s| &s.conn)
                        .filter(|c| lib.get(&c.id).is_none()),
                )
                .filter_map(|c| matcher.rank(&c.haystack()).map(|s| (s, c.clone())))
                .collect();
            hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
            let mut items: Vec<Connection> = hits.into_iter().map(|(_, c)| c).collect();
            // Typed an address nobody saved: offer it as a quick connect.
            if looks_like_address(&query)
                && !items.iter().any(|c| c.address.eq_ignore_ascii_case(&query))
            {
                items.push(launch::quick(&query));
            }
            for c in items {
                let open = self.open_at(&c.id);
                out.push(Row::Conn { conn: c, open });
            }
            return out;
        }

        section(
            &mut out,
            "open".into(),
            "Open".into(),
            self.sessions.iter().map(|s| s.conn.clone()).collect(),
        );
        section(
            &mut out,
            "pinned".into(),
            "Pinned".into(),
            lib.connections
                .iter()
                .filter(|c| c.pinned)
                .cloned()
                .collect(),
        );
        for g in lib.groups() {
            section(
                &mut out,
                format!("group:{g}"),
                g.clone(),
                lib.connections
                    .iter()
                    .filter(|c| c.group == g)
                    .cloned()
                    .collect(),
            );
        }
        let ungrouped: Vec<Connection> = lib
            .connections
            .iter()
            .filter(|c| c.group.is_empty() && !c.pinned)
            .cloned()
            .collect();
        section(&mut out, "other".into(), "Other".into(), ungrouped);
        let mut recent: Vec<&Connection> = lib
            .connections
            .iter()
            .filter(|c| c.last_used.is_some())
            .collect();
        recent.sort_by_key(|c| std::cmp::Reverse(c.last_used));
        recent.truncate(5);
        section(
            &mut out,
            "recent".into(),
            "Recent".into(),
            recent.into_iter().cloned().collect(),
        );
        out
    }

    // Keyboard selection counts actions. The scroll handle counts every
    // child, including folded and expanded section headers.
    fn row_indices(rows: &[Row]) -> impl Iterator<Item = usize> + '_ {
        rows.iter()
            .enumerate()
            .filter_map(|(i, r)| (!matches!(r, Row::Header { .. })).then_some(i))
    }

    fn selected_row(&self, cx: &App) -> Option<Row> {
        self.rows(cx)
            .into_iter()
            .filter(|r| !matches!(r, Row::Header { .. }))
            .nth(self.selected)
    }

    // ── actions ─────────────────────────────────────────────────────────

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        // Folded, the dock answers to nothing but the global shortcut.
        if self.out.is_none() {
            return cx.propagate();
        }
        // The list is behind an editor or Settings.
        if self.sheet.is_some() || self.settings.open {
            return;
        }
        let n = self.row_indices.len() as isize;
        if n > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
            if self.selected == 0 {
                self.list_scroll.scroll_to_top_of_item(0);
            } else {
                self.list_scroll
                    .scroll_to_item(self.row_indices[self.selected]);
            }
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.out.is_none() {
            return cx.propagate();
        }
        if self.sheet.is_some() {
            return self.submit_sheet(false, window, cx);
        }
        if self.settings.open {
            return;
        }
        match self.selected_row(cx) {
            Some(Row::Conn { conn, .. }) => self.go(conn, cx),
            Some(Row::Cred(c)) => self.edit_credential(Some(c), window, cx),
            _ => {}
        }
    }

    /// Switch to the connection's open session, or launch it.
    fn go(&mut self, c: Connection, cx: &mut Context<Self>) {
        if let Some(s) = self.sessions.iter().find(|s| s.conn.id == c.id) {
            Self::shell(cx).send(Cmd::Activate(s.child.id()));
            self.fold(cx);
            return;
        }
        let rdp = cx.global::<AppState>().settings.rdp.clone();
        let mut result = launch::launch(&c, cx.global::<Library>(), &rdp);
        let mut c = c;
        if let Err(launch::Refused::NotApproved(a)) = &result {
            let asked = (c.id.clone(), a.digest.clone());
            if self.unapproved.as_ref() != Some(&asked) {
                // Say where the sign-in would go; hand it over only when
                // asked again, for this same file.
                self.errors.insert(c.id.clone(), a.message());
                self.unapproved = Some(asked);
                cx.notify();
                return;
            }
            self.unapproved = None;
            let previous = cx.global::<Library>().clone();
            let Some(entry) = cx.global_mut::<Library>().get_mut(&c.id) else {
                self.errors
                    .insert(c.id.clone(), "Save the connection first.".into());
                cx.notify();
                return;
            };
            entry.approved_file = Some(a.digest.clone());
            c = entry.clone();
            if let Err(e) = cx.global::<Library>().save() {
                *cx.global_mut::<Library>() = previous;
                self.errors
                    .insert(c.id.clone(), format!("Couldn't save library.toml: {e}"));
                cx.notify();
                return;
            }
            // Read again: it goes only if the file is still the one approved.
            result = launch::launch(&c, cx.global::<Library>(), &rdp);
        }
        match result {
            Ok((child, file)) => {
                Self::shell(cx).send(Cmd::Started(child.id()));
                let over = self.errors.remove(&c.id);
                if over.is_some() && self.notice == over {
                    self.notice = None;
                }
                let id = c.id.clone();
                self.sessions.push(Session {
                    conn: c,
                    child,
                    started: Instant::now(),
                    file,
                });
                self.watch_sessions(cx);
                let lib = cx.global_mut::<Library>();
                if let Some(entry) = lib.get_mut(&id) {
                    entry.last_used = Some(now_secs());
                    if let Err(e) = lib.save() {
                        self.notice = Some(format!("Couldn't save library.toml: {e}"));
                    }
                }
                self.fold(cx);
            }
            Err(launch::Refused::Failed(e)) => {
                self.errors.insert(c.id.clone(), e);
                cx.notify();
            }
            Err(launch::Refused::NotApproved(a)) => {
                // It changed again between the two reads: start over.
                self.errors.insert(c.id.clone(), a.message());
                self.unapproved = Some((c.id.clone(), a.digest));
                cx.notify();
            }
        }
    }

    /// Connect from the tray or the folded rail, where there is no room for
    /// a message. Never takes this as the second Connect that approves a
    /// changed file: a problem opens the dock at the connection that has it,
    /// and approving is done there, beside what it says.
    fn go_from_outside(&mut self, c: Connection, window: &mut Window, cx: &mut Context<Self>) {
        let (id, name) = (c.id.clone(), c.name.clone());
        self.unapproved = None;
        self.go(c, cx);
        let problem = self.errors.get(&id).cloned();
        if problem.is_none() || self.open_at(&id).is_some() {
            return;
        }
        if self.settings.open {
            self.close_settings(window, cx);
        }
        self.menu = None;
        self.set_tab(Tab::Connections, window, cx);
        // In full under the list: its row only has room for the start.
        self.notice = problem;
        let this = cx.weak_entity();
        // Found by its name, so it shows however long the list is and
        // whichever groups are folded.
        self.search.update(cx, |s, cx| s.set_text(&name, cx));
        // After the search's own change, which goes back to the first row.
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| {
                this.selected = this
                    .rows(cx)
                    .iter()
                    .filter(|r| !matches!(r, Row::Header { .. }))
                    .position(|r| matches!(r, Row::Conn { conn, .. } if conn.id == id))
                    .unwrap_or(0);
                cx.notify();
            });
        });
        Self::shell(cx).send(Cmd::Focus);
        self.open(Out::Held, Some(window), cx);
    }

    fn toggle_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let previous = cx.global::<Library>().clone();
        if let Some(c) = cx.global_mut::<Library>().get_mut(id) {
            c.pinned = !c.pinned;
        }
        if let Err(e) = cx.global::<Library>().save() {
            *cx.global_mut::<Library>() = previous;
            self.notice = Some(format!("Couldn't save library.toml: {e}"));
        }
        cx.notify();
    }

    fn duplicate(&mut self, c: &Connection, window: &mut Window, cx: &mut Context<Self>) {
        let mut copy = c.clone();
        copy.id = crate::library::new_id();
        copy.name = format!("{} copy", c.name);
        copy.last_used = None;
        // A new connection, filled in from the original, saved only on Save.
        self.new_connection_from(copy, window, cx);
    }

    // ── menus ───────────────────────────────────────────────────────────

    fn conn_menu(
        &mut self,
        c: Connection,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = ui::palette(cx);
        let saved = cx.global::<Library>().get(&c.id).is_some();
        let open = self.open_at(&c.id).is_some();
        let (go, edit, pin, dup, copy, del) = (
            c.clone(),
            c.clone(),
            c.id.clone(),
            c.clone(),
            c.address.clone(),
            c.id.clone(),
        );
        let chip = if open {
            Some(("open".into(), p.ok))
        } else {
            Some((c.kind.badge().into(), kind_tone(c.kind, cx)))
        };
        let mut entries: Vec<Entry<Dock>> = vec![
            Entry::Header {
                title: c.name.clone().into(),
                chip,
            },
            menu::item(
                if open { "Switch to it" } else { "Connect" },
                Some(Icon::Play),
                None,
                cx,
                move |this: &mut Dock, _, cx| this.go(go.clone(), cx),
            ),
        ];
        if saved {
            entries.extend([
                menu::item(
                    "Edit",
                    Some(Icon::Edit),
                    None,
                    cx,
                    move |this: &mut Dock, w, cx| {
                        this.edit_connection(Some(edit.clone()), edit.kind, w, cx)
                    },
                ),
                menu::item(
                    if c.pinned { "Unpin" } else { "Pin to the rail" },
                    Some(Icon::Pin),
                    None,
                    cx,
                    move |this: &mut Dock, _, cx| this.toggle_pin(&pin, cx),
                ),
                menu::item(
                    "Duplicate",
                    Some(Icon::Copy),
                    None,
                    cx,
                    move |this: &mut Dock, w, cx| this.duplicate(&dup, w, cx),
                ),
            ]);
        }
        if c.kind == Kind::Rdp {
            entries.push(menu::item(
                "Copy address",
                Some(Icon::Link),
                None,
                cx,
                move |_: &mut Dock, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
                },
            ));
        }
        if saved {
            entries.push(Entry::Separator);
            entries.push(
                menu::item(
                    "Delete",
                    Some(Icon::Trash),
                    None,
                    cx,
                    move |this: &mut Dock, _, cx| this.delete_connection(&del, cx),
                )
                .danger(),
            );
        }
        self.out = Some(Out::Held);
        menu::open(self, at, entries, window, cx);
    }

    fn cred_menu(
        &mut self,
        c: Credential,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = ui::palette(cx);
        let (edit, copy, del) = (c.clone(), c.username.clone(), c.id.clone());
        let entries: Vec<Entry<Dock>> = vec![
            Entry::Header {
                title: c.name.clone().into(),
                chip: Some(("credential".into(), p.secret)),
            },
            menu::item(
                "Edit",
                Some(Icon::Edit),
                None,
                cx,
                move |this: &mut Dock, w, cx| this.edit_credential(Some(edit.clone()), w, cx),
            ),
            menu::item(
                "Copy user name",
                Some(Icon::Copy),
                None,
                cx,
                move |_: &mut Dock, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
                },
            ),
            Entry::Separator,
            menu::item(
                "Delete",
                Some(Icon::Trash),
                None,
                cx,
                move |this: &mut Dock, _, cx| this.delete_credential(&del, cx),
            )
            .danger(),
        ];
        self.out = Some(Out::Held);
        menu::open(self, at, entries, window, cx);
    }

    /// A group's header: edit it, move it, or fold the lot.
    fn group_menu(
        &mut self,
        name: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = ui::palette(cx);
        let groups = cx.global::<Library>().groups();
        let place = groups.iter().position(|g| *g == name).unwrap_or(0);
        let all_folded = self.all_folded(&groups);
        let (edit, up, down, add) = (name.clone(), name.clone(), name.clone(), name.clone());
        let mut entries: Vec<Entry<Dock>> = vec![
            Entry::Header {
                title: name.clone().into(),
                chip: Some(("group".into(), p.accent)),
            },
            menu::item(
                "Edit group",
                Some(Icon::Edit),
                None,
                cx,
                move |this: &mut Dock, w, cx| this.edit_group(Some(edit.clone()), w, cx),
            ),
            menu::item(
                "New desktop here",
                Some(Icon::Desktop),
                None,
                cx,
                move |this: &mut Dock, w, cx| {
                    let mut c = Connection::new(Kind::Rdp);
                    c.group = add.clone();
                    this.new_connection_from(c, w, cx)
                },
            ),
        ];
        if groups.len() > 1 {
            entries.push(Entry::Separator);
        }
        if place > 0 {
            entries.push(menu::item(
                "Move up",
                Some(Icon::ArrowUp),
                None,
                cx,
                move |this: &mut Dock, _, cx| this.move_group(&up, -1, cx),
            ));
        }
        if place + 1 < groups.len() {
            entries.push(menu::item(
                "Move down",
                Some(Icon::ArrowDown),
                None,
                cx,
                move |this: &mut Dock, _, cx| this.move_group(&down, 1, cx),
            ));
        }
        entries.push(Entry::Separator);
        entries.push(menu::item(
            if all_folded {
                "Open all groups"
            } else {
                "Fold all groups"
            },
            Some(if all_folded {
                Icon::FolderOpen
            } else {
                Icon::Folder
            }),
            None,
            cx,
            move |this: &mut Dock, _, cx| this.fold_groups(!all_folded, cx),
        ));
        self.out = Some(Out::Held);
        menu::open(self, at, entries, window, cx);
    }

    fn move_group(&mut self, name: &str, delta: isize, cx: &mut Context<Self>) {
        let previous = cx.global::<Library>().clone();
        cx.global_mut::<Library>().move_group(name, delta);
        if let Err(e) = cx.global::<Library>().save() {
            *cx.global_mut::<Library>() = previous;
            self.notice = Some(format!("Couldn't save library.toml: {e}"));
        }
        cx.notify();
    }

    /// The add button: what to make on this tab.
    fn add_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab == Tab::Credentials {
            self.edit_credential(None, window, cx);
            return;
        }
        let entries: Vec<Entry<Dock>> = vec![
            menu::item(
                "New desktop",
                Some(Icon::Desktop),
                None,
                cx,
                |this: &mut Dock, w, cx| this.edit_connection(None, Kind::Rdp, w, cx),
            ),
            menu::item(
                "New RemoteApp",
                Some(Icon::AppWindow),
                None,
                cx,
                |this: &mut Dock, w, cx| this.edit_connection(None, Kind::App, w, cx),
            ),
            menu::item(
                "New group",
                Some(Icon::Folder),
                None,
                cx,
                |this: &mut Dock, w, cx| this.edit_group(None, w, cx),
            ),
            Entry::Separator,
            menu::item(
                "Import…",
                Some(Icon::Download),
                None,
                cx,
                |this: &mut Dock, w, cx| this.import_file(w, cx),
            ),
        ];
        self.out = Some(Out::Held);
        menu::open(self, at, entries, window, cx);
    }

    // ── the picture ─────────────────────────────────────────────────────

    /// The card's slice of the scene, drawn under a cover of the card's own
    /// colour. None until the card has been laid out once.
    fn picture_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Free pictures nothing holds any more; one still on screen waits.
        let retired = std::mem::take(&mut self.picture.retired);
        for old in retired {
            if Arc::strong_count(&old) == 1 {
                let _ = window.drop_image(old);
            } else {
                self.picture.retired.push(old);
            }
        }
        let state = cx.global::<AppState>();
        let strength = state.settings.backdrop_strength;
        let look = Look::new(&state.settings.backdrop, &state.theme)
            .or_else(|| {
                // A scene name Reach doesn't know: its own star.
                (state.settings.backdrop != "off")
                    .then(|| Look::new("comet", &state.theme))
                    .flatten()
            })?
            .live(state.settings.backdrop_motion);
        let motion = state.settings.backdrop_motion;
        let b = self.picture.bounds.get()?;
        // The rail holds a few letters, not text to read: its picture can be
        // stronger, and has to be to show at all at that width.
        let strength = if b.size.width < px(80.) {
            (strength * 2.6).min(0.8)
        } else {
            strength
        };
        let s = window.scale_factor();
        let view = window.viewport_size();
        let dev = |v: Pixels| (f32::from(v) * s).round().max(0.0) as u32;
        let slice = Slice {
            window: (dev(view.width), dev(view.height)),
            origin: (dev(b.origin.x), dev(b.origin.y)),
            size: (dev(b.size.width), dev(b.size.height)),
        };
        if slice.size.0 == 0 || slice.size.1 == 0 {
            return None;
        }
        let fresh = matches!(&self.picture.image, Some((l, sl, _)) if *l == look && *sl == slice);
        if !fresh {
            if let Some(img) = self.picture.cached(look, slice) {
                // Made before (the rail, the panel, Settings): no new work.
                self.picture.image = Some((look, slice, img));
                self.picture.pending = None;
            }
        }
        let fresh = matches!(&self.picture.image, Some((l, sl, _)) if *l == look && *sl == slice);
        if !fresh && self.picture.pending != Some((look, slice)) {
            self.picture.pending = Some((look, slice));
            cx.spawn(async move |this, cx| {
                let img = cx
                    .background_executor()
                    .spawn(async move { backdrop::image(look, slice) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.picture.pending != Some((look, slice)) {
                        return;
                    }
                    this.picture.pending = None;
                    if let Some(img) = img {
                        this.picture.keep(look, slice, img.clone());
                        this.picture.image = Some((look, slice, img));
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        let (printed, made, img) = self.picture.image.clone()?;
        let cover = cx
            .global::<AppState>()
            .palette
            .terminal
            .alpha(1.0 - strength);
        let r = px(Frame::of(cx).radius);
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    let at = |v: u32| px(v as f32 / s);
                    // While a new size is being made, show the last picture
                    // where it was made, cut to the card.
                    let rect = Bounds::new(
                        gpui::point(at(made.origin.0), at(made.origin.1)),
                        gpui::size(at(made.size.0), at(made.size.1)),
                    );
                    window.with_content_mask(Some(gpui::ContentMask { bounds }), |w| {
                        let _ = w.paint_image(rect, gpui::Corners::all(r), img.clone(), 0, false);
                    });
                    // The scene spans the window, the card shows its part.
                    if motion && printed == look && made == slice {
                        let frame =
                            Bounds::new(gpui::point(px(0.), px(0.)), window.viewport_size());
                        window.with_content_mask(Some(gpui::ContentMask { bounds }), |w| {
                            backdrop::paint_live(look, &img, frame, bounds, made.window, w, cx);
                        });
                    }
                    window.paint_quad(fill(bounds, cover).corner_radii(r));
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }

    /// The family's card: inset in the frame, 10px corners, the picture
    /// behind whatever it holds.
    fn card(
        &mut self,
        body: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ui::palette(cx);
        let cell = self.picture.bounds.clone();
        let picture = self.picture_layer(window, cx);
        let frame = Frame::of(cx);
        div()
            .flex_1()
            .min_h_0()
            .mx(px(frame.margin))
            .mt(px(frame.top))
            .mb(px(frame.margin))
            .relative()
            .flex()
            .flex_col()
            .rounded(px(frame.radius))
            .when(frame.margin > 0.0, |d| d.border_1().border_color(p.line))
            .bg(p.terminal)
            .overflow_hidden()
            .child(
                canvas(
                    move |b, window, _| {
                        // The picture is made for where the card is laid out,
                        // which is known only now: a card that moved or
                        // changed size needs another frame to ask for it.
                        if cell.replace(Some(b)) != Some(b) {
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(picture)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(body),
            )
            .into_any_element()
    }

    // ── the panel ───────────────────────────────────────────────────────

    /// Moon's title strip: the mark and the serif name, toolbar on the right.
    fn title_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let editing_settings = self.settings.open;
        let s = &cx.global::<AppState>().settings;
        let hotkey = ui::keys::pretty_keys(&s.hotkey);
        let vis = |id: &str| univrs_core::buttons::shown(&s.hidden_buttons, id);
        let (menu_button, settings) = (vis("menu"), vis("settings"));
        let fold = app_menu::shows_fold(s);
        div()
            .h(px(TITLE_H))
            .flex_none()
            .flex()
            .items_center()
            .bg(p.bg)
            .pl(px(12.))
            // The fold button sits where the rail's star is, so opening and
            // folding are clicks on the same spot.
            .pr(px(app_menu::STRIP_END))
            .gap(px(6.))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    this.strip_menu(ev.position, w, cx)
                }),
            )
            .child(ui::icon(Icon::Star, 13., p.accent))
            .when(cx.global::<AppState>().settings.show_wordmark, |d| {
                d.child(
                    div()
                        .font_family(ui::display_font(cx))
                        .text_size(px(14.))
                        .text_color(p.fg_muted)
                        .child("Reach"),
                )
            })
            .child(div().flex_1())
            .when(settings, |d| {
                d.child(
                    ui::icon_button("settings", Icon::Settings, editing_settings, cx)
                        .tooltip(ui::tip_for("Settings", "open_settings", cx))
                        .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                            if this.settings.open {
                                this.close_settings(w, cx)
                            } else {
                                this.open_settings(w, cx)
                            }
                        })),
                )
            })
            .when(menu_button, |d| {
                let open = menu::is_app_open(self);
                d.child(
                    ui::icon_button("menu", Icon::Menu, open, cx)
                        // The menu's window covers this one, which would
                        // otherwise think the pointer is still here.
                        .when(!open, |b| b.tooltip(ui::tip_for("Menu", "app_menu", cx)))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, w, cx| this.toggle_app_menu(w, cx)),
                        ),
                )
            })
            .when((settings || menu_button) && fold, |d| {
                d.child(div().w(px(1.)).h(px(14.)).mx(px(6.)).bg(p.line_strong))
            })
            .when(fold, |d| {
                d.child(
                    ui::icon_button("fold", Icon::Sidebar, false, cx)
                        .tooltip(ui::tip("Fold", Some(hotkey)))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fold(cx))),
                )
            })
            .into_any_element()
    }

    /// Orbit's library switch: two segments in a well, and the add button.
    fn tab_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let segment = |id: &'static str,
                       target: Tab,
                       i: Icon,
                       label: &'static str,
                       cx: &mut Context<Self>| {
            let active = self.tab == target;
            div()
                .id(id)
                .flex_1()
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .when(active, |d| {
                    d.bg(p.panel_2)
                        .border_1()
                        .border_color(p.line_strong)
                        .text_color(p.fg)
                        .shadow(vec![gpui::BoxShadow {
                            color: p.shadow.opacity(0.5),
                            offset: gpui::point(px(0.), px(1.)),
                            blur_radius: px(3.),
                            spread_radius: px(0.),
                        }])
                })
                .when(!active, |d| {
                    d.text_color(p.fg_dim).hover(|s| s.text_color(p.fg_muted))
                })
                .child(ui::icon(i, 13., if active { p.accent } else { p.fg_dim }))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                    if this.tab != target {
                        this.set_tab(target, w, cx)
                    }
                }))
        };
        let menu_open = self.menu.is_some();
        let add_label = match self.tab {
            Tab::Connections => "New connection",
            Tab::Credentials => "New credential",
        };
        div()
            .px(px(12.))
            .pt(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .p(px(3.))
                    .flex()
                    .gap(px(3.))
                    .rounded(px(10.))
                    .bg(p.bg)
                    .child(segment(
                        "tab-conns",
                        Tab::Connections,
                        Icon::Desktop,
                        "Connections",
                        cx,
                    ))
                    .child(segment(
                        "tab-creds",
                        Tab::Credentials,
                        Icon::Key,
                        "Credentials",
                        cx,
                    )),
            )
            .child(
                ui::icon_button("add", Icon::Plus, false, cx)
                    .size(px(30.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.line)
                    // No tooltip over its own menu.
                    .when(!menu_open, |d| d.tooltip(ui::tip(add_label, None)))
                    .on_click(cx.listener(|this, ev: &ClickEvent, w, cx| {
                        this.add_menu(ev.position(), w, cx)
                    })),
            )
            .into_any_element()
    }

    /// Orbit's library search pill, with its count.
    fn search_bar(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        div()
            .px(px(12.))
            .pt(px(10.))
            .pb(px(6.))
            .child(
                div()
                    .h(px(30.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(9.))
                    .bg(p.bg)
                    .border_1()
                    .border_color(p.line)
                    .text_size(px(12.5))
                    .child(ui::icon(Icon::Search, 13., p.fg_faint))
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_family(ui::mono_font(cx))
                            .text_color(p.fg_faint)
                            .child(count.to_string()),
                    ),
            )
            .into_any_element()
    }

    /// Orbit's folder header.
    fn header(
        &self,
        key: String,
        label: String,
        count: usize,
        folded: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let group = key.strip_prefix("group:").map(str::to_string);
        let compact = cx.global::<AppState>().settings.compact_list;
        ui::panel_section(
            SharedString::from(format!("hdr-{key}")),
            label,
            Some(count),
            folded,
            cx,
        )
        .when(compact, |d| d.mt(px(3.)).h(px(22.)))
        .when_some(group, |d, g| {
            d.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    // Keep the menu focused: the dock would take focus on mouse-down.
                    w.prevent_default();
                    this.group_menu(g.clone(), ev.position, w, cx)
                }),
            )
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if !this.folded.remove(&key) {
                this.folded.insert(key.clone());
            }
            this.selected = 0;
            this.list_scroll.scroll_to_top_of_item(0);
            cx.notify();
        }))
        .into_any_element()
    }

    /// The keyboard and pointer share one active row.
    fn row_shell(
        &self,
        id: SharedString,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let p = ui::palette(cx);
        let selected = index == self.selected;
        let compact = cx.global::<AppState>().settings.compact_list;
        div()
            .id(id.clone())
            .group(id)
            .relative()
            .px(px(6.))
            .py(px(if compact { 1. } else { 4. }))
            .flex()
            .items_center()
            .gap(px(9.))
            .rounded(px(6.))
            .cursor_pointer()
            .flex_none()
            .when(selected, |d| {
                d.bg(p.accent.opacity(0.11)).child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(5.))
                        .bottom(px(5.))
                        .w(px(2.))
                        .rounded(px(1.))
                        .bg(p.accent),
                )
            })
            .when(!selected, |d| d.hover(|s| s.bg(p.hover)))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.selected != index {
                    this.selected = index;
                    cx.notify();
                }
            }))
    }

    /// Orbit's run hint: "Connect ↵" on the selected row.
    fn run_hint(label: &'static str, cx: &App) -> AnyElement {
        let p = ui::palette(cx);
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(10.5))
            .text_color(p.accent)
            .child(label)
            .child(ui::kbd("↵", cx))
            .into_any_element()
    }

    /// Orbit's edit button: shown while the pointer is over its row.
    fn edit_button(id: SharedString, group: SharedString, cx: &App) -> gpui::Stateful<gpui::Div> {
        let p = ui::palette(cx);
        let compact = cx.global::<AppState>().settings.compact_list;
        div()
            .id(id)
            .size(px(if compact { 20. } else { 24. }))
            .flex_none()
            .flex()
            .invisible()
            .group_hover(group, |st| st.visible())
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .hover(|st| st.bg(p.hover))
            .child(ui::icon(Icon::Edit, 13., p.fg_dim))
    }

    /// Orbit's host row: protocol in its colour, name over a faint mono
    /// address, the hint on the selected row, edit on hover.
    fn conn_row(
        &self,
        conn: &Connection,
        open: Option<Instant>,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ui::palette(cx);
        let mono = ui::mono_font(cx);
        let selected = index == self.selected;
        let s = &cx.global::<AppState>().settings;
        let (compact, details) = (s.compact_list, s.list_details);
        let error = self.errors.get(&conn.id).cloned();
        let saved = cx.global::<Library>().get(&conn.id).is_some();
        let quick = !saved && open.is_none();
        let cred = conn
            .credential
            .as_deref()
            .and_then(|id| cx.global::<Library>().credential(id))
            .map(|c| c.name.clone());
        let title = if quick {
            format!("Connect to {}", conn.address)
        } else {
            conn.name.clone()
        };
        let subtitle = if quick {
            "Remote Desktop, not saved".to_string()
        } else {
            conn.subtitle()
        };
        let mut tip = ui::Tip::new(conn.name.clone()).code(match conn.kind {
            Kind::Rdp => conn.address.clone(),
            Kind::App => conn
                .rdp_file
                .as_ref()
                .map(|f| f.display().to_string())
                .unwrap_or_default(),
        });
        if let Some(at) = open.filter(|_| !details) {
            tip = tip.line(format!("Open {}", elapsed(at)));
        }
        if let Some(g) = conn.gateway.as_deref().filter(|g| !g.is_empty()) {
            tip = tip.line(format!("Through {g}"));
        }
        if let Some(c) = &cred {
            tip = tip.line(format!("Signs in with {c}"));
        }
        if let Some(e) = &error {
            tip = tip.line(e.clone());
        }
        let group = SharedString::from(format!("conn-{}-{index}", conn.id));
        let go = Rc::new(conn.clone());
        let (edit, menu_c) = (go.clone(), go.clone());
        let menu_open = self.menu.is_some();
        self.row_shell(group.clone(), index, cx)
            // No tooltip over an open menu.
            .when(!menu_open, |d| d.tooltip(tip.max_width(TIP_W).build()))
            // A double click is one Connect: the second would approve a
            // changed file before its warning could be read.
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.click_count() < 2 {
                    this.go((*go).clone(), cx)
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    // Keep the menu focused: the dock would take focus on mouse-down.
                    w.prevent_default();
                    this.conn_menu((*menu_c).clone(), ev.position, w, cx)
                }),
            )
            .child(
                div()
                    .w(px(34.))
                    .flex_none()
                    .text_size(px(10.5))
                    .font_family(mono.clone())
                    .text_color(kind_tone(conn.kind, cx))
                    .child(conn.kind.badge()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .when(!compact, |d| d.gap(px(2.)))
                    .when(compact, |d| d.line_height(px(16.)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .text_color(p.fg)
                                    .child(title),
                            )
                            .when(open.is_some(), |d| d.child(ui::status_dot(p.ok)))
                            .when(cred.is_some(), |d| {
                                d.child(ui::icon(Icon::Key, 11., p.secret))
                            })
                            .when(error.is_some(), |d| {
                                d.child(ui::icon(Icon::Warning, 12., p.err))
                            })
                            .when(selected, |d| {
                                d.child(div().flex_1()).child(Self::run_hint(
                                    if open.is_some() { "Switch" } else { "Connect" },
                                    cx,
                                ))
                            }),
                    )
                    // A problem is said either way.
                    .when(details || error.is_some(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(px(10.5))
                                .font_family(mono)
                                .text_color(if error.is_some() {
                                    p.err
                                } else if selected {
                                    p.fg_muted
                                } else {
                                    p.fg_dim
                                })
                                .child(match (&error, open) {
                                    (Some(e), _) => e.clone(),
                                    (None, Some(at)) => {
                                        format!("open {} · {}", elapsed(at), subtitle)
                                    }
                                    (None, None) => subtitle,
                                }),
                        )
                    }),
            )
            .when(saved, |d| {
                d.child(
                    Self::edit_button(
                        SharedString::from(format!("edit-{}-{index}", edit.id)),
                        group.clone(),
                        cx,
                    )
                    .tooltip(ui::tip("Edit", None))
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, w, cx| {
                            cx.stop_propagation();
                            this.edit_connection(Some((*edit).clone()), edit.kind, w, cx)
                        },
                    )),
                )
            })
            .into_any_element()
    }

    /// A credential row: a plum key, as Orbit marks secrets.
    fn cred_row(
        &self,
        c: &Credential,
        index: usize,
        uses: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ui::palette(cx);
        let mono = ui::mono_font(cx);
        let selected = index == self.selected;
        let s = &cx.global::<AppState>().settings;
        let (compact, details) = (s.compact_list, s.list_details);
        let saved = self.saved_passwords.contains(&c.id);
        let group = SharedString::from(format!("cred-{}", c.id));
        let edit = Rc::new(c.clone());
        let (edit2, menu_c) = (edit.clone(), edit.clone());
        let tip = ui::Tip::new(c.name.clone()).code(c.username.clone());
        let menu_open = self.menu.is_some();
        self.row_shell(group.clone(), index, cx)
            .when(!menu_open && !details, |d| {
                d.tooltip(tip.max_width(TIP_W).build())
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                this.edit_credential(Some((*edit).clone()), w, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    // Keep the menu focused: the dock would take focus on mouse-down.
                    w.prevent_default();
                    this.cred_menu((*menu_c).clone(), ev.position, w, cx)
                }),
            )
            .child(
                div()
                    .w(px(34.))
                    .flex_none()
                    .text_size(px(10.5))
                    .font_family(mono.clone())
                    .text_color(p.secret)
                    .child("key"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .when(!compact, |d| d.gap(px(2.)))
                    .when(compact, |d| d.line_height(px(16.)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .text_color(p.fg)
                                    .child(c.name.clone()),
                            )
                            .when(!saved, |d| d.child(ui::icon(Icon::Warning, 12., p.warn)))
                            .child(div().flex_1())
                            .when(selected, |d| d.child(Self::run_hint("Edit", cx)))
                            .when(!selected, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(10.5))
                                        .text_color(p.fg_dim)
                                        .child(match uses {
                                            0 => "unused".to_string(),
                                            1 => "1 use".to_string(),
                                            n => format!("{n} uses"),
                                        }),
                                )
                            }),
                    )
                    .when(details || !saved, |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(px(10.5))
                                .font_family(mono)
                                .text_color(if selected { p.fg_muted } else { p.fg_dim })
                                .child(if saved {
                                    c.username.clone()
                                } else {
                                    format!("{} · no password", c.username)
                                }),
                        )
                    }),
            )
            .child(
                Self::edit_button(SharedString::from(format!("cedit-{}", c.id)), group, cx)
                    .tooltip(ui::tip("Edit", None))
                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                        cx.stop_propagation();
                        this.edit_credential(Some((*edit2).clone()), w, cx)
                    })),
            )
            .into_any_element()
    }

    /// The family's empty state: a dot-matrix loader, a serif line, actions.
    fn empty_state(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let (title, body) = match self.tab {
            Tab::Connections => (
                "No connections yet",
                "Add a desktop or RemoteApp, or import what you have: an .rdp file, a Reach library or a backup from the older Reach 2 app.",
            ),
            Tab::Credentials => (
                "No credentials yet",
                "Save a sign-in once and use it for any connection. Passwords stay in Windows Credential Manager.",
            ),
        };
        let actions = match self.tab {
            Tab::Connections => div()
                .pt(px(6.))
                .flex()
                .gap(px(8.))
                .child(
                    ui::button("empty-import", "Import…", ui::ButtonKind::Normal, cx).on_click(
                        cx.listener(|this, _: &ClickEvent, w, cx| this.import_file(w, cx)),
                    ),
                )
                .child(
                    ui::button("empty-new", "New desktop", ui::ButtonKind::Primary, cx).on_click(
                        cx.listener(|this, _: &ClickEvent, w, cx| {
                            this.edit_connection(None, Kind::Rdp, w, cx)
                        }),
                    ),
                ),
            Tab::Credentials => div().pt(px(6.)).child(
                ui::button("empty-cred", "New credential", ui::ButtonKind::Primary, cx).on_click(
                    cx.listener(|this, _: &ClickEvent, w, cx| this.edit_credential(None, w, cx)),
                ),
            ),
        };
        div()
            .flex_1()
            .px(px(22.))
            .pt(px(36.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(div().pb(px(8.)).child(ui::dot_matrix(
                "empty-art",
                ui::DotPattern::Ripple,
                9,
                54.,
                p.accent,
            )))
            .child(
                div()
                    .pt(px(4.))
                    .font_family(ui::display_font(cx))
                    .text_size(px(20.))
                    .text_color(p.fg)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.fg_dim)
                    .text_center()
                    .line_height(px(18.))
                    .child(body),
            )
            .child(actions)
            .into_any_element()
    }

    fn nothing_matches(&self, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let what = match self.tab {
            Tab::Connections => "connections",
            Tab::Credentials => "credentials",
        };
        div()
            .flex_1()
            .pt(px(36.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .font_family(ui::display_font(cx))
                    .text_size(px(17.))
                    .text_color(p.fg_muted)
                    .child("Nothing matches"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.fg_faint)
                    .child(format!("No {what} for “{query}”")),
            )
            .into_any_element()
    }

    fn notice_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = ui::palette(cx);
        let (n, icon, tint) = match (&self.notice, &self.good_news) {
            (Some(n), _) => (n.clone(), Icon::Warning, p.warn),
            (None, Some(n)) => (n.clone(), Icon::Check, p.ok),
            (None, None) => return None,
        };
        Some(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.line)
                .px(px(12.))
                .py(px(8.))
                .flex()
                .items_start()
                .gap(px(8.))
                .text_size(px(11.5))
                .text_color(p.fg_muted)
                .child(div().pt(px(2.)).child(ui::icon(icon, 12., tint)))
                .child(div().flex_1().min_w_0().child(n))
                .child(
                    div()
                        .id("notice-close")
                        .cursor_pointer()
                        .child(ui::icon(Icon::Close, 11., p.fg_faint))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.notice = None;
                            this.good_news = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    fn list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows(cx);
        self.row_indices.clear();
        self.row_indices.extend(Self::row_indices(&rows));
        let n = self.row_indices.len();
        if self.selected >= n {
            self.selected = n.saturating_sub(1);
        }
        let query = self.query(cx);
        let lib = cx.global::<Library>();
        let empty = match self.tab {
            Tab::Connections => lib.connections.is_empty() && self.sessions.is_empty(),
            Tab::Credentials => lib.credentials.is_empty(),
        };
        let body = if empty && query.is_empty() {
            self.empty_state(cx)
        } else if rows.is_empty() {
            self.nothing_matches(&query, cx)
        } else {
            let mut list = div()
                .id("list")
                .track_scroll(&self.list_scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(8.))
                .pb(px(10.))
                .flex()
                .flex_col();
            let mut uses = HashMap::<String, usize>::new();
            if self.tab == Tab::Credentials {
                for id in lib.connections.iter().filter_map(|c| c.credential.as_ref()) {
                    *uses.entry(id.clone()).or_default() += 1;
                }
            }
            let mut k = 0usize;
            for row in rows {
                list = list.child(match row {
                    Row::Header {
                        key,
                        label,
                        count,
                        folded,
                    } => self.header(key, label, count, folded, cx),
                    Row::Conn { conn, open } => {
                        k += 1;
                        self.conn_row(&conn, open, k - 1, cx)
                    }
                    Row::Cred(c) => {
                        k += 1;
                        self.cred_row(&c, k - 1, uses.get(&c.id).copied().unwrap_or(0), cx)
                    }
                });
            }
            list.into_any_element()
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.tab_bar(cx))
            .child(self.search_bar(n, cx))
            .child(body)
            .children(self.notice_bar(cx))
            .into_any_element()
    }

    fn panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let inside = if self.settings.open {
            self.render_settings(cx)
        } else if self.sheet.is_some() {
            self.render_sheet(window, cx)
        } else {
            self.list(cx)
        };
        let title = self.title_strip(cx);
        let card = self.card(inside, window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(title)
            .child(card)
            .into_any_element()
    }

    // ── the rail ────────────────────────────────────────────────────────

    fn rail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let lib = cx.global::<Library>();
        // Open sessions first, then pins that aren't open.
        let mut tiles: Vec<(Connection, bool)> = self
            .sessions
            .iter()
            .map(|s| (s.conn.clone(), true))
            .collect();
        let pins = cx.global::<AppState>().settings.rail_pins;
        for c in lib.connections.iter().filter(|c| c.pinned && pins) {
            if !tiles.iter().any(|(t, _)| t.id == c.id) {
                tiles.push((c.clone(), false));
            }
        }
        let mono = ui::mono_font(cx);
        let mut col = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .pt(px(6.));
        for (i, (c, open)) in tiles.into_iter().enumerate() {
            let err = self.errors.contains_key(&c.id);
            let go = c.clone();
            col = col.child(
                div()
                    .id(("tile", i))
                    .relative()
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .text_size(px(10.))
                    .font_family(mono.clone())
                    .text_color(if open { p.fg } else { p.fg_dim })
                    .when(open, |d| d.bg(p.panel_2))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover).text_color(p.fg))
                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                        this.go_from_outside(go.clone(), w, cx)
                    }))
                    .child(c.initials())
                    .when(open || err, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(1.))
                                .right(px(1.))
                                .child(ui::status_dot(if err { p.err } else { p.ok })),
                        )
                    }),
            );
        }
        let mark = div()
            .id("rail-mark")
            .h(px(TITLE_H))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.bg)
            .cursor_pointer()
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.open(Out::Held, Some(window), cx);
                Self::shell(cx).send(Cmd::Focus);
            }))
            .child(ui::icon(Icon::Star, 13., p.accent));
        let card = self.card(col.into_any_element(), window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(mark)
            .child(card)
            .into_any_element()
    }
}

impl Focusable for Dock {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Dock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The window repaints as the pointer comes and goes.
        let over = window.is_window_hovered()
            && (self.out.is_some() || f32::from(window.mouse_position().y) < TITLE_H);
        if over != self.pointer_over {
            self.pointer_over = over;
            self.hovered(over, cx);
        }
        let p = ui::palette(cx);
        let state = cx.global::<AppState>();
        let edge = state.settings.edge;
        let font = ui::ui_font(cx);
        let font_size = state.settings.ui_font_size;
        // Lay out by the window's real width, so a resize in flight never
        // squeezes the panel into the rail.
        let wide = f32::from(window.viewport_size().width) > shell::RAIL_W + 40.0;
        let body = if wide {
            self.panel(window, cx)
        } else {
            self.rail(window, cx)
        };
        let menu = if wide {
            menu::render(self, window, cx)
        } else {
            None
        };
        div()
            .id("dock")
            .key_context("Dock")
            .track_focus(&self.focus)
            // Out on hover: a click in it keeps it out.
            .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, _| {
                if ev.button == MouseButton::Left && this.out == Some(Out::Hover) {
                    this.out = Some(Out::Held);
                    this.hover_task = None;
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                let over = this.out.is_some() || f32::from(event.position.y) < TITLE_H;
                if over != this.pointer_over {
                    this.pointer_over = over;
                    this.hovered(over, cx);
                }
            }))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &NewConnection, w, cx| {
                if this.out.is_none() {
                    return cx.propagate();
                }
                this.settings.open = false;
                this.edit_connection(None, Kind::Rdp, w, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, w, cx| {
                if this.out.is_none() {
                    return cx.propagate();
                }
                if this.settings.open {
                    this.close_settings(w, cx)
                } else {
                    this.open_settings(w, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &AppMenu, w, cx| {
                if this.out.is_none() {
                    return cx.propagate();
                }
                this.app_menu_key(w, cx)
            }))
            // Drop an .rdp file or a library anywhere on the dock to import it.
            .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.bg(p.accent_soft))
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, w, cx| {
                let file = paths.paths().iter().find(|p| crate::library::importable(p));
                match file {
                    Some(p) => this.import_path(p.clone(), w, cx),
                    None => {
                        this.open(Out::Held, None, cx);
                        this.notice = Some(
                            "Drop an .rdp file, a Reach library or an older Reach 2 backup here."
                                .into(),
                        );
                    }
                }
            }))
            .size_full()
            .relative()
            .bg(p.bg)
            .font_family(font)
            .text_size(px(font_size))
            .text_color(p.fg)
            .child(body)
            // The hairline against the desktop lies over the frame, so it
            // takes nothing from one side and the card stays centred.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(1.))
                    .map(|d| match edge {
                        Edge::Right => d.left_0(),
                        Edge::Left => d.right_0(),
                    })
                    .bg(p.line),
            )
            .children(menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_targets_skip_section_headers() {
        let indices = |rows: &[Row]| Dock::row_indices(rows).collect::<Vec<_>>();
        let header = |folded| Row::Header {
            key: String::new(),
            label: String::new(),
            count: 1,
            folded,
        };
        let entry = || Row::Conn {
            conn: Connection::default(),
            open: None,
        };
        assert_eq!(
            indices(&[
                header(true),
                header(false),
                entry(),
                header(false),
                entry(),
                entry()
            ]),
            vec![2, 4, 5]
        );
        assert_eq!(indices(&[entry(), entry()]), vec![0, 1]);
        assert!(indices(&[header(true)]).is_empty());
    }

    #[test]
    fn the_card_is_framed_as_the_familys_cards_are() {
        // The spacing at the sides and foot, a two point drop at most, and
        // corners that grow with the space; flush cards have no frame.
        let f = Frame::new(2.0);
        assert_eq!(f.margin, 2.0);
        assert_eq!(f.top, 2.0);
        assert!((f.radius - 10.0 / 3.0).abs() < 1e-5);
        let f = Frame::new(6.0);
        assert_eq!((f.margin, f.top, f.radius), (6.0, 2.0, 10.0));
        let f = Frame::new(0.0);
        assert_eq!((f.margin, f.top, f.radius), (0.0, 0.0, 0.0));
    }
}
