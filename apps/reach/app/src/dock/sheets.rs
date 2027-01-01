//! The editors: a connection and a credential. Each opens in
//! the dock's card in place of the list, built from the pieces Orbit's
//! dialogs use (the serif head with chips, labelled fields, the segmented
//! control, switches, the code block, the footer), so they read as one
//! family with Orbit's host editor.

use super::Dock;
use crate::{
    actions::*,
    launch,
    library::{self, Connection, Credential, Kind, Library},
    rdpfile,
    settings::RdpDefaults,
    state::AppState,
    vault,
};
use gpui::{
    div, prelude::*, px, AnyElement, App, ClickEvent, Context, Entity, PathPromptOptions,
    SharedString, Window,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use univrs_ui::{
    self as ui,
    dialog::{chip, chip_icon, code_block, head, CodeLine},
    input::TextInput,
    ButtonKind, Icon,
};

pub enum Sheet {
    Connection(Box<ConnForm>),
    Credential(Box<CredForm>),
    Group(Box<GroupForm>),
}

pub struct ConnForm {
    pub existing: bool,
    /// What isn't a text field: id, kind, pin, credential, last use.
    pub draft: Connection,
    name: Entity<TextInput>,
    group: Entity<TextInput>,
    address: Entity<TextInput>,
    gateway: Entity<TextInput>,
    username: Entity<TextInput>,
    rdp_file: Entity<TextInput>,
    /// Settings an imported file had that Reach doesn't keep.
    skipped: Vec<String>,
    /// The RemoteApp file as last read, to show what it asks for.
    file_text: Option<(PathBuf, Result<String, String>)>,
    /// The unsigned file and sign-in you were warned about and saved anyway.
    confirmed_unsigned: Option<String>,
    error: Option<String>,
    confirm_delete: bool,
}

pub struct CredForm {
    pub existing: bool,
    id: String,
    name: Entity<TextInput>,
    username: Entity<TextInput>,
    password: Entity<TextInput>,
    saved: bool,
    forget: bool,
    /// The connections that sign in with it, by id.
    uses: HashSet<String>,
    choices: Vec<Choice>,
    /// The unsigned RemoteApps you were warned about and saved anyway.
    confirmed_unsigned: Option<Vec<String>>,
    error: Option<String>,
    confirm_delete: bool,
}

pub struct GroupForm {
    /// Its name before; none for a new group.
    old: Option<String>,
    name: Entity<TextInput>,
    /// The connections in it, by id.
    members: HashSet<String>,
    choices: Vec<Choice>,
    error: Option<String>,
    confirm_delete: bool,
}

/// A connection to tick in a list of them.
#[derive(Clone)]
struct Choice {
    id: String,
    name: String,
    kind: Kind,
    /// The user name it, or its file, asks for.
    username: Option<String>,
}

fn input(cx: &mut Context<Dock>, placeholder: &str, text: &str, mono: bool) -> Entity<TextInput> {
    let (placeholder, text) = (placeholder.to_string(), text.to_string());
    let e = cx.new(move |cx| {
        let i = TextInput::new(cx, placeholder).with_text(text).boxed();
        if mono {
            i.mono()
        } else {
            i
        }
    });
    cx.subscribe(&e, |_, _, _: &ui::input::InputEvent, cx| cx.notify())
        .detach();
    e
}

fn text(e: &Entity<TextInput>, cx: &App) -> String {
    e.read(cx).text().trim().to_string()
}

fn opt(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}

/// The hosts a RemoteApp would give its sign-in to when what Remote Desktop
/// opens carries no publisher's signature: none signed it, or Reach's device
/// settings replaced lines the signature covered. `None` for a signed one.
fn unsigned_text(text: &str, file_devices: bool, d: &RdpDefaults) -> Option<Vec<String>> {
    let plan = rdpfile::plan(text, Some("-"), (!file_devices).then_some(d));
    (!plan.signed).then(|| rdpfile::hosts(text))
}

fn read_app_file(path: &Path) -> Result<String, String> {
    library::read_rdp(path)
}

/// Every connection, desktops first, by name.
fn choices(lib: &Library) -> Vec<Choice> {
    let mut all: Vec<Choice> = lib
        .connections
        .iter()
        .map(|n| Choice {
            id: n.id.clone(),
            name: n.name.clone(),
            kind: n.kind,
            username: None,
        })
        .collect();
    all.sort_by_key(|c| (c.kind == Kind::App, c.name.to_lowercase()));
    all
}

impl Sheet {
    /// Every text field, in tab order.
    pub(super) fn fields(&self, cx: &App) -> Vec<Entity<TextInput>> {
        match self {
            Sheet::Connection(f) => {
                let mut v = vec![f.name.clone(), f.group.clone()];
                match f.draft.kind {
                    Kind::Rdp => {
                        v.extend([f.address.clone(), f.gateway.clone()]);
                        if f.draft.credential.is_none() {
                            v.push(f.username.clone());
                        }
                    }
                    Kind::App => v.push(f.rdp_file.clone()),
                }
                let _ = cx;
                v
            }
            Sheet::Credential(f) => vec![f.name.clone(), f.username.clone(), f.password.clone()],
            Sheet::Group(f) => vec![f.name.clone()],
        }
    }

    /// The connections ticked in an editor that lists them.
    fn ticked(&mut self) -> Option<&mut HashSet<String>> {
        match self {
            Sheet::Connection(_) => None,
            Sheet::Credential(f) => Some(&mut f.uses),
            Sheet::Group(f) => Some(&mut f.members),
        }
    }
}

impl Dock {
    // ── opening ─────────────────────────────────────────────────────────

    fn show_sheet(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        let first = sheet.fields(cx).into_iter().next();
        self.sheet = Some(sheet);
        self.open(super::Out::Held, None, cx);
        if let Some(f) = first {
            window.focus(&f.read(cx).focus_handle.clone());
        }
        cx.notify();
    }

    pub(super) fn edit_connection(
        &mut self,
        existing: Option<Connection>,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_existing = existing.is_some();
        let c = existing.unwrap_or_else(|| Connection::new(kind));
        self.conn_sheet(c, is_existing, Vec::new(), window, cx);
    }

    /// The editor for a new connection that starts from c's details.
    pub(super) fn new_connection_from(
        &mut self,
        c: Connection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.conn_sheet(c, false, Vec::new(), window, cx);
    }

    fn conn_sheet(
        &mut self,
        c: Connection,
        existing: bool,
        skipped: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = c
            .rdp_file
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let form = ConnForm {
            existing,
            name: input(cx, "app-01", &c.name, false),
            group: input(cx, "Group (optional)", &c.group, false),
            address: input(cx, "host or 10.0.4.21:3389", &c.address, true),
            gateway: input(
                cx,
                "Optional",
                c.gateway.as_deref().unwrap_or_default(),
                true,
            ),
            username: input(
                cx,
                "Optional, e.g. EXAMPLE\\user",
                c.username.as_deref().unwrap_or_default(),
                true,
            ),
            rdp_file: input(cx, r"C:\RemoteApps\app.rdp", &file, true),
            draft: c,
            skipped,
            file_text: None,
            confirmed_unsigned: None,
            error: None,
            confirm_delete: false,
        };
        self.show_sheet(Sheet::Connection(Box::new(form)), window, cx);
    }

    /// The editor for a group, or for a new one.
    pub(super) fn edit_group(
        &mut self,
        old: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lib = cx.global::<Library>();
        let choices = choices(lib);
        let members = lib
            .connections
            .iter()
            .filter(|c| old.as_deref() == Some(c.group.as_str()))
            .map(|c| c.id.clone())
            .collect();
        let form = GroupForm {
            name: input(cx, "Servers", old.as_deref().unwrap_or_default(), false),
            old,
            members,
            choices,
            error: None,
            confirm_delete: false,
        };
        self.show_sheet(Sheet::Group(Box::new(form)), window, cx);
    }

    pub(super) fn edit_credential(
        &mut self,
        existing: Option<Credential>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_existing = existing.is_some();
        let c = existing.unwrap_or_else(|| Credential {
            id: library::new_id(),
            ..Default::default()
        });
        let saved = is_existing && self.saved_passwords.contains(&c.id);
        let password = input(
            cx,
            if saved {
                "•••••••• saved (type to replace)"
            } else {
                "Password"
            },
            "",
            false,
        );
        password.update(cx, |i, _| i.secret = true);
        let lib = cx.global::<Library>();
        let uses = lib.users_of(&c.id).iter().map(|u| u.id.clone()).collect();
        let mut choices = choices(lib);
        // What each is set up to sign in as: its own user name or its file's.
        for choice in &mut choices {
            choice.username = lib
                .get(&choice.id)
                .and_then(|n| match (&n.kind, &n.rdp_file) {
                    (Kind::App, Some(p)) => library::import_rdp(p)
                        .ok()
                        .and_then(|i| i.connection.username),
                    _ => n.username.clone(),
                });
        }
        let form = CredForm {
            uses,
            choices,
            existing: is_existing,
            name: input(cx, "Server admin", &c.name, false),
            username: input(cx, "EXAMPLE\\user", &c.username, true),
            id: c.id,
            password,
            saved,
            forget: false,
            confirmed_unsigned: None,
            error: None,
            confirm_delete: false,
        };
        self.show_sheet(Sheet::Credential(Box::new(form)), window, cx);
    }

    /// Pick a file to bring in: an `.rdp` file, or a whole library.
    pub(super) fn import_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompting = true;
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        let win = window.window_handle();
        cx.spawn(async move |this, cx| {
            let picked = rx.await.ok().and_then(|r| r.ok()).flatten();
            let _ = win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.prompting = false;
                    let Some(path) = picked.and_then(|v| v.into_iter().next()) else {
                        return;
                    };
                    this.import_path(path, window, cx);
                });
            });
        })
        .detach();
    }

    /// A library merges in. An `.rdp` file opens as a new connection to check
    /// and save: a desktop's settings, or a RemoteApp, which keeps the file.
    pub(super) fn import_path(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.open {
            self.close_settings(window, cx);
        }
        self.notice = None;
        self.good_news = None;
        if library::is_library(&path) {
            self.open(super::Out::Held, None, cx);
            match self.bring_in(&path, cx) {
                Ok(news) => self.good_news = Some(news),
                Err(e) => self.notice = Some(e),
            }
            return;
        }
        match library::import_rdp(&path) {
            Ok(found) => self.conn_sheet(found.connection, false, found.skipped, window, cx),
            Err(e) => {
                self.open(super::Out::Held, None, cx);
                self.notice = Some(format!("Couldn't import {}: {e}", path.display()));
                cx.notify();
            }
        }
    }

    /// Choose the RemoteApp's `.rdp` file for the open editor.
    fn browse_rdp(&mut self, cx: &mut Context<Self>) {
        self.prompting = true;
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked: Option<PathBuf> = rx
                .await
                .ok()
                .and_then(|r| r.ok())
                .flatten()
                .and_then(|v| v.into_iter().next());
            let _ = this.update(cx, |this, cx| {
                this.prompting = false;
                if let (Some(p), Some(Sheet::Connection(f))) = (picked, &this.sheet) {
                    let field = f.rdp_file.clone();
                    let name = f.name.clone();
                    let stem = p
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    field.update(cx, |i, cx| i.set_text(p.display().to_string(), cx));
                    if name.read(cx).text().trim().is_empty() {
                        name.update(cx, |i, cx| i.set_text(stem, cx));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet = None;
        let h = self.search.read(cx).focus_handle.clone();
        window.focus(&h);
        cx.notify();
    }

    pub(super) fn focus_field(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sheet) = &self.sheet else { return };
        let fields = sheet.fields(cx);
        if fields.is_empty() {
            return;
        }
        let cur = fields
            .iter()
            .position(|e| e.read(cx).focus_handle.is_focused(window))
            .unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(fields.len() as isize) as usize;
        window.focus(&fields[next].read(cx).focus_handle.clone());
    }

    // ── saving ──────────────────────────────────────────────────────────

    /// The connection the editor describes right now.
    fn draft_connection(f: &ConnForm, cx: &App) -> Connection {
        let mut c = f.draft.clone();
        c.name = text(&f.name, cx);
        c.group = text(&f.group, cx);
        match c.kind {
            Kind::Rdp => {
                c.address = text(&f.address, cx);
                c.gateway = opt(text(&f.gateway, cx));
                c.username = if c.credential.is_some() {
                    None
                } else {
                    opt(text(&f.username, cx))
                };
                c.rdp_file = None;
            }
            Kind::App => {
                c.rdp_file = opt(text(&f.rdp_file, cx)).map(PathBuf::from);
                c.address.clear();
                c.gateway = None;
                c.username = None;
            }
        }
        if c.name.is_empty() {
            c.name = match c.kind {
                Kind::Rdp => c.host().to_string(),
                Kind::App => c
                    .rdp_file
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            };
        }
        c
    }

    fn save_library(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let lib = cx.global_mut::<Library>();
        if lib.sample {
            return Err("This is the demo set (REACH_DEMO); nothing is saved.".into());
        }
        lib.save()
            .map_err(|e| format!("Couldn't save library.toml: {e}"))
    }

    pub(super) fn submit_sheet(
        &mut self,
        connect: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The demo set saves nothing, and must not leave a password behind.
        if cx.global::<Library>().sample {
            let msg = "This is the demo set (REACH_DEMO); nothing is saved.".to_string();
            match &mut self.sheet {
                Some(Sheet::Connection(f)) => f.error = Some(msg),
                Some(Sheet::Credential(f)) => f.error = Some(msg),
                Some(Sheet::Group(f)) => f.error = Some(msg),
                None => {}
            }
            cx.notify();
            return;
        }
        match &mut self.sheet {
            Some(Sheet::Connection(f)) => {
                f.error = None;
                let mut c = Self::draft_connection(f, cx);
                let problem = match c.kind {
                    Kind::Rdp if c.address.is_empty() => Some("Add an address."),
                    Kind::App if c.rdp_file.is_none() => Some("Choose the RemoteApp's .rdp file."),
                    _ => None,
                };
                if let Some(p) = problem {
                    f.error = Some(p.into());
                    cx.notify();
                    return;
                }
                // A saved sign-in for a file nobody signed: say where it goes
                // and save only when asked again.
                // What you approve is the file as read now: launch hands the
                // sign-in over only while it still reads the same.
                c.approved_file = None;
                if c.credential.is_some() && c.kind == Kind::App {
                    let rdp = &cx.global::<AppState>().settings.rdp;
                    let text = match c.rdp_file.as_deref().map(read_app_file) {
                        Some(Ok(t)) => t,
                        Some(Err(e)) => {
                            f.error = Some(e);
                            cx.notify();
                            return;
                        }
                        None => String::new(),
                    };
                    let digest = rdpfile::digest(&text);
                    if let Some(hosts) = unsigned_text(&text, c.file_devices, rdp) {
                        let key = format!("{:?}|{}|{digest}", c.credential, hosts.join(","));
                        if f.confirmed_unsigned.as_deref() != Some(key.as_str()) {
                            f.confirmed_unsigned = Some(key);
                            f.error = Some(format!(
                                "This file isn't signed, so anyone could have written it. Save again to give this sign-in to {}.",
                                if hosts.is_empty() { "its host".to_string() } else { hosts.join(", ") }
                            ));
                            cx.notify();
                            return;
                        }
                    }
                    c.approved_file = Some(digest);
                }
                let previous = cx.global::<Library>().clone();
                cx.global_mut::<Library>().upsert(c.clone());
                if let Err(e) = self.save_library(cx) {
                    *cx.global_mut::<Library>() = previous;
                    if let Some(Sheet::Connection(f)) = &mut self.sheet {
                        f.error = Some(e);
                    }
                    cx.notify();
                    return;
                }
                self.close_sheet(window, cx);
                if connect {
                    self.go(c, cx);
                }
            }
            Some(Sheet::Credential(f)) => {
                f.error = None;
                let cred = Credential {
                    id: f.id.clone(),
                    name: text(&f.name, cx),
                    username: text(&f.username, cx),
                };
                let password = f.password.read(cx).text().to_string();
                if cred.name.is_empty() || cred.username.is_empty() {
                    f.error = Some("Add a name and a user name.".into());
                    cx.notify();
                    return;
                }
                if !f.saved && password.is_empty() && !f.existing {
                    f.error = Some("Add the password.".into());
                    cx.notify();
                    return;
                }
                // Newly ticked RemoteApps: their files as read now are what
                // you approve. For files nobody signed, warn, and save only
                // when asked again for the same files.
                let mut approvals: Vec<(String, String)> = Vec::new();
                {
                    let lib = cx.global::<Library>();
                    let rdp = &cx.global::<AppState>().settings.rdp;
                    let before: HashSet<String> =
                        lib.users_of(&f.id).iter().map(|u| u.id.clone()).collect();
                    let mut risky: Vec<String> = Vec::new();
                    let mut key: Vec<String> = Vec::new();
                    for c in f
                        .uses
                        .iter()
                        .filter(|id| !before.contains(*id))
                        .filter_map(|id| lib.get(id))
                        .filter(|c| c.kind == Kind::App)
                    {
                        let Some(text) = c.rdp_file.as_deref().and_then(|p| read_app_file(p).ok())
                        else {
                            continue;
                        };
                        let digest = rdpfile::digest(&text);
                        if unsigned_text(&text, c.file_devices, rdp).is_some() {
                            risky.push(c.name.clone());
                            key.push(format!("{}|{digest}", c.id));
                        }
                        approvals.push((c.id.clone(), digest));
                    }
                    risky.sort();
                    key.sort();
                    if !risky.is_empty() && f.confirmed_unsigned.as_ref() != Some(&key) {
                        f.error = Some(format!(
                            "{} {} a file nobody signed, so anyone could have written it. Save again to give this sign-in to {}.",
                            risky.join(", "),
                            if risky.len() == 1 { "opens" } else { "each open" },
                            if risky.len() == 1 { "it" } else { "them" }
                        ));
                        f.confirmed_unsigned = Some(key);
                        cx.notify();
                        return;
                    }
                }
                let forget = f.forget && password.is_empty();
                // The password first: a library that names a credential
                // with no password is worse than an unused password.
                if !password.is_empty() {
                    if let Err(e) = vault::set(&cred.id, &password) {
                        f.error = Some(e);
                        cx.notify();
                        return;
                    }
                }
                let previous = cx.global::<Library>().clone();
                let uses = f.uses.clone();
                let lib = cx.global_mut::<Library>();
                lib.upsert_credential(cred.clone());
                lib.assign(&cred.id, &uses);
                for (id, digest) in approvals {
                    if let Some(c) = lib.get_mut(&id) {
                        c.approved_file = Some(digest);
                    }
                }
                if let Err(e) = self.save_library(cx) {
                    *cx.global_mut::<Library>() = previous;
                    if let Some(Sheet::Credential(f)) = &mut self.sheet {
                        f.error = Some(e);
                    }
                    cx.notify();
                    return;
                }
                if forget {
                    vault::forget(&cred.id);
                }
                self.refresh_password(&cred.id);
                self.close_sheet(window, cx);
            }
            Some(Sheet::Group(f)) => {
                let (name, old) = (text(&f.name, cx), f.old.clone());
                let taken = old.as_deref() != Some(name.as_str())
                    && cx.global::<Library>().groups().contains(&name);
                f.error = if name.is_empty() {
                    Some("Add a name.".into())
                } else if taken {
                    Some(format!("There is already a group called {name}."))
                } else if f.members.is_empty() {
                    Some("Tick at least one connection.".into())
                } else {
                    None
                };
                if f.error.is_some() {
                    cx.notify();
                    return;
                }
                let members = f.members.clone();
                let previous = cx.global::<Library>().clone();
                cx.global_mut::<Library>()
                    .set_group(old.as_deref(), &name, &members);
                if let Err(e) = self.save_library(cx) {
                    *cx.global_mut::<Library>() = previous;
                    if let Some(Sheet::Group(f)) = &mut self.sheet {
                        f.error = Some(e);
                    }
                    cx.notify();
                    return;
                }
                // A renamed group stays folded, or open, as it was.
                if let Some(old) = old {
                    if self.folded.remove(&format!("group:{old}")) {
                        self.folded.insert(format!("group:{name}"));
                    }
                }
                self.close_sheet(window, cx);
            }
            None => {}
        }
    }

    fn delete_from_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.sheet {
            Some(Sheet::Connection(f)) => {
                if !f.confirm_delete {
                    f.confirm_delete = true;
                    cx.notify();
                    return;
                }
                let id = f.draft.id.clone();
                self.delete_connection(&id, cx);
                self.close_sheet(window, cx);
            }
            Some(Sheet::Credential(f)) => {
                if !f.confirm_delete {
                    f.confirm_delete = true;
                    cx.notify();
                    return;
                }
                let id = f.id.clone();
                self.delete_credential(&id, cx);
                self.close_sheet(window, cx);
            }
            Some(Sheet::Group(f)) => {
                if !f.confirm_delete {
                    f.confirm_delete = true;
                    cx.notify();
                    return;
                }
                if let Some(name) = f.old.clone() {
                    let previous = cx.global::<Library>().clone();
                    cx.global_mut::<Library>().remove_group(&name);
                    if let Err(e) = self.save_library(cx) {
                        *cx.global_mut::<Library>() = previous;
                        self.notice = Some(e);
                    }
                }
                self.close_sheet(window, cx);
            }
            _ => {}
        }
    }

    pub(super) fn delete_connection(&mut self, id: &str, cx: &mut Context<Self>) {
        let previous = cx.global::<Library>().clone();
        cx.global_mut::<Library>().remove(id);
        if let Err(e) = self.save_library(cx) {
            *cx.global_mut::<Library>() = previous;
            self.notice = Some(e);
        }
        cx.notify();
    }

    pub(super) fn delete_credential(&mut self, id: &str, cx: &mut Context<Self>) {
        let previous = cx.global::<Library>().clone();
        cx.global_mut::<Library>().remove_credential(id);
        match self.save_library(cx) {
            Ok(()) => {
                vault::forget(id);
                self.refresh_password(id);
            }
            Err(e) => {
                *cx.global_mut::<Library>() = previous;
                self.notice = Some(e);
            }
        }
        cx.notify();
    }

    // ── drawing ─────────────────────────────────────────────────────────

    pub(super) fn render_sheet(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = match &self.sheet {
            Some(Sheet::Connection(_)) => self.render_conn(cx),
            Some(Sheet::Credential(_)) => self.render_cred(cx),
            Some(Sheet::Group(_)) => self.render_group(cx),
            None => div().into_any_element(),
        };
        div()
            .key_context("Overlay Sheet")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &Dismiss, w, cx| this.close_sheet(w, cx)))
            .on_action(cx.listener(|this, _: &Confirm, w, cx| this.submit_sheet(false, w, cx)))
            .on_action(cx.listener(|this, _: &SubmitForm, w, cx| this.submit_sheet(false, w, cx)))
            .on_action(cx.listener(|this, _: &FocusNextField, w, cx| this.focus_field(1, w, cx)))
            .on_action(
                cx.listener(|this, _: &FocusPreviousField, w, cx| this.focus_field(-1, w, cx)),
            )
            .child(body)
            .into_any_element()
    }

    fn footer(&self, buttons: Vec<AnyElement>, cx: &App) -> AnyElement {
        let p = ui::palette(cx);
        div()
            .flex_none()
            .px(px(14.))
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(p.line)
            .bg(p.bg)
            .child(div().flex_1())
            .children(buttons)
            .into_any_element()
    }

    fn error_line(error: &Option<String>, cx: &App) -> Option<AnyElement> {
        let p = ui::palette(cx);
        error.clone().map(|e| {
            div()
                .flex()
                .items_start()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(p.err)
                .child(div().pt(px(2.)).child(ui::icon(Icon::Warning, 12., p.err)))
                .child(div().flex_1().child(e))
                .into_any_element()
        })
    }

    /// Orbit's quiet text action, red once armed: "Delete", then
    /// "Click again to delete".
    fn delete_link(&self, label: &str, armed: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        div()
            .id("delete")
            .text_size(px(11.5))
            .text_color(if armed { p.err } else { p.fg_dim })
            .cursor_pointer()
            .hover(|s| s.text_color(p.err))
            .child(if armed {
                "Click again to delete".to_string()
            } else {
                label.to_string()
            })
            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.delete_from_sheet(w, cx)))
            .into_any_element()
    }

    /// Orbit's choice chips (serial ports, baud rates), here for groups and
    /// credentials. `on` draws the chosen one in the accent.
    fn choice_chip(
        &self,
        id: SharedString,
        label: String,
        lead: Option<Icon>,
        on: bool,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let p = ui::palette(cx);
        div()
            .id(id)
            .px(px(7.))
            .h(px(22.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(px(4.))
            .border_1()
            .border_color(if on { p.accent_line } else { p.line })
            .when(on, |d| d.bg(p.accent_soft))
            .text_size(px(11.5))
            .text_color(if on { p.accent } else { p.fg_dim })
            .cursor_pointer()
            .hover(|s| s.text_color(p.fg).bg(p.hover))
            .when_some(lead, |d, i| {
                d.child(ui::icon(i, 11., if on { p.accent } else { p.secret }))
            })
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                pick(this, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn toggle_row(
        &self,
        id: &'static str,
        label: &str,
        hint: &str,
        on: bool,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let p = ui::palette(cx);
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                ui::switch(id, on, cx).on_click(cx.listener(move |this, _, w, cx| {
                    f(this, w, cx);
                    cx.notify();
                })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(p.fg)
                            .child(label.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.fg_dim)
                            .child(hint.to_string()),
                    ),
            )
            .into_any_element()
    }

    fn sheet_body(&self, id: &'static str) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.))
            .pb(px(14.))
            .flex()
            .flex_col()
            .gap(px(12.))
    }

    fn render_conn(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        // Read the RemoteApp file again only when its path changes.
        if let Some(Sheet::Connection(f)) = &mut self.sheet {
            let path = opt(text(&f.rdp_file, cx)).map(PathBuf::from);
            let cached = f.file_text.as_ref().map(|(p, _)| p);
            if f.draft.kind == Kind::App && path.as_ref() != cached {
                f.file_text = path.map(|p| {
                    let t = read_app_file(&p);
                    (p, t)
                });
            }
        }
        let rdp = cx.global::<AppState>().settings.rdp.clone();
        let Some(Sheet::Connection(f)) = &self.sheet else {
            return div().into_any_element();
        };
        let draft = Self::draft_connection(f, cx);
        // Only what the editor shows: the group names and the credentials,
        // not a copy of every connection each frame.
        let (group_names, lib) = {
            let l = cx.global::<Library>();
            (
                l.groups(),
                Library {
                    credentials: l.credentials.clone(),
                    ..Default::default()
                },
            )
        };
        let saved_passwords = self.saved_passwords.clone();
        let kind = f.draft.kind;
        let existing = f.existing;
        let this = cx.entity();
        let seg = ui::segmented(
            "kind",
            &[(Kind::Rdp, "Desktop"), (Kind::App, "RemoteApp")],
            &kind,
            move |v, _, cx| {
                this.update(cx, |d, cx| {
                    if let Some(Sheet::Connection(f)) = &mut d.sheet {
                        f.draft.kind = v;
                    }
                    cx.notify();
                })
            },
            cx,
        );

        // Groups already in use, as one-click chips under the field.
        let mut groups = div().flex().flex_wrap().gap(px(5.));
        let current_group = text(&f.group, cx);
        for g in group_names {
            let field = f.group.clone();
            let label = g.clone();
            groups = groups.child(self.choice_chip(
                SharedString::from(format!("grp-{g}")),
                label,
                None,
                current_group == g,
                cx,
                move |_, cx| {
                    let g = g.clone();
                    field.update(cx, |i, cx| i.set_text(g, cx));
                },
            ));
        }

        let mut details = div().flex().flex_col().gap(px(12.));
        match kind {
            Kind::Rdp => {
                details = details
                    .child(ui::field("Address", false, f.address.clone(), None, cx))
                    .child(ui::field(
                        "RD Gateway",
                        false,
                        f.gateway.clone(),
                        Some("Leave empty to connect directly."),
                        cx,
                    ));
            }
            Kind::App => {
                details = details.child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(6.))
                        .child(div().flex_1().min_w_0().child(ui::field(
                            "RemoteApp file",
                            false,
                            f.rdp_file.clone(),
                            None,
                            cx,
                        )))
                        .child(
                            ui::button("browse", "Browse", ButtonKind::Normal, cx).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.browse_rdp(cx)),
                            ),
                        ),
                );
                if let Some((_, Ok(t))) = &f.file_text {
                    details = details.child(self.app_file_block(t, &draft, &rdp, cx));
                }
            }
        }

        // Sign in with: Windows' own prompt, or a saved credential.
        let chosen = f.draft.credential.clone();
        let mut creds = div().flex().flex_wrap().gap(px(5.));
        creds = creds.child(self.choice_chip(
            "cred-none".into(),
            "Windows asks".into(),
            None,
            chosen.is_none(),
            cx,
            |this, _| {
                if let Some(Sheet::Connection(f)) = &mut this.sheet {
                    f.draft.credential = None;
                }
            },
        ));
        for c in &lib.credentials {
            let id = c.id.clone();
            creds = creds.child(self.choice_chip(
                SharedString::from(format!("cred-{}", c.id)),
                c.name.clone(),
                Some(Icon::Key),
                chosen.as_deref() == Some(c.id.as_str()),
                cx,
                move |this, _| {
                    if let Some(Sheet::Connection(f)) = &mut this.sheet {
                        f.draft.credential = Some(id.clone());
                    }
                },
            ));
        }
        let sign_in_hint = match chosen.as_deref().and_then(|id| lib.credential(id)) {
            Some(c) if saved_passwords.contains(&c.id) => format!("Signs in as {}.", c.username),
            Some(c) => format!("{} has no saved password yet.", c.name),
            None if lib.credentials.is_empty() => {
                "Windows prompts when it connects. Save credentials in the Credentials tab.".into()
            }
            None => "Windows prompts when it connects.".into(),
        };
        // A sign-in for a file nobody signed goes wherever the file says.
        let unsigned_warning = match (&f.file_text, kind, chosen.is_some()) {
            (Some((_, Ok(t))), Kind::App, true) => unsigned_text(t, draft.file_devices, &rdp),
            _ => None,
        }
        .map(|hosts| {
            div()
                .flex()
                .items_start()
                .gap(px(6.))
                .text_size(px(11.5))
                .text_color(p.warn)
                .child(div().pt(px(2.)).child(ui::icon(Icon::Warning, 12., p.warn)))
                .child(div().flex_1().child(format!(
                    "This file isn't signed, so anyone could have written it. Reach will give this sign-in to {}.",
                    if hosts.is_empty() {
                        "its host".to_string()
                    } else {
                        hosts.join(", ")
                    }
                )))
        });
        let sign_in = div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(p.fg_muted)
                    .child("Sign in with"),
            )
            .child(creds)
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(p.fg_dim)
                    .child(sign_in_hint),
            )
            .children(unsigned_warning)
            .when(kind == Kind::Rdp && chosen.is_none(), |d| {
                d.child(ui::field(
                    "User name",
                    false,
                    f.username.clone(),
                    Some("Filled in for you at the Windows prompt."),
                    cx,
                ))
            });

        let pinned = f.draft.pinned;
        let pin = self.toggle_row(
            "pin",
            "Pin to the rail",
            "Shown on the folded dock and at the top of the list.",
            pinned,
            cx,
            |this, _, _| {
                if let Some(Sheet::Connection(f)) = &mut this.sheet {
                    f.draft.pinned = !f.draft.pinned;
                }
            },
        );

        let admin_on = f.draft.admin;
        let admin = (kind == Kind::Rdp).then(|| {
            self.toggle_row(
                "admin",
                "Admin session",
                "Connects to the server's admin session (mstsc /admin).",
                admin_on,
                cx,
                |this, _, _| {
                    if let Some(Sheet::Connection(f)) = &mut this.sheet {
                        f.draft.admin = !f.draft.admin;
                    }
                },
            )
        });

        // What Remote Desktop will be given, as Orbit shows "Will run".
        let lines: Vec<CodeLine> = match kind {
            Kind::Rdp if draft.address.is_empty() => vec![CodeLine {
                text: "Add an address".into(),
                spans: vec![(0..14, p.fg_faint)],
                flag: None,
            }],
            Kind::Rdp => {
                let user = draft
                    .credential
                    .as_deref()
                    .and_then(|id| lib.credential(id))
                    .map(|c| c.username.clone());
                launch::rdp_text(
                    &draft,
                    user.as_deref(),
                    &cx.global::<AppState>().settings.rdp,
                )
                .lines()
                .filter(|l| {
                    l.starts_with("full address")
                        || l.starts_with("gatewayhostname")
                        || l.starts_with("username")
                })
                .map(|l| {
                    let split = l.rfind(':').map(|i| i + 1).unwrap_or(0);
                    CodeLine {
                        text: l.to_string(),
                        spans: vec![(0..split, p.fg_dim), (split..l.len(), p.accent)],
                        flag: None,
                    }
                })
                .collect()
            }
            Kind::App => {
                let path = draft
                    .rdp_file
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "‹file›".into());
                let line = format!("mstsc {path}");
                vec![CodeLine {
                    spans: vec![(0..5, p.accent)],
                    text: line,
                    flag: None,
                }]
            }
        };
        let preview = code_block(
            match kind {
                Kind::Rdp => "Connection file",
                Kind::App => "Opens",
            },
            None,
            lines,
            4,
            cx,
        );

        let skipped = (!f.skipped.is_empty()).then(|| {
            div()
                .text_size(px(11.))
                .line_height(px(16.))
                .text_color(p.fg_faint)
                .child(format!("Not imported: {}.", f.skipped.join(", ")))
        });

        let mut chips = vec![chip(
            match kind {
                Kind::Rdp => "desktop",
                Kind::App => "remoteapp",
            },
            kind_tone(kind, cx),
        )];
        if let Some(c) = chosen.as_deref().and_then(|id| lib.credential(id)) {
            chips.push(chip_icon(Icon::Key, c.name.clone(), p.secret));
        }
        let title = if !draft.name.is_empty() {
            draft.name.clone()
        } else if existing {
            "Edit connection".into()
        } else {
            "New connection".into()
        };
        let error = Self::error_line(&f.error, cx);
        let delete = existing.then(|| self.delete_link("Delete connection", f.confirm_delete, cx));
        let name = f.name.clone();
        let group = f.group.clone();

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(head(title, chips, None, cx))
            .child(
                self.sheet_body("conn-body")
                    .child(seg)
                    .child(ui::field("Name", false, name, None, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(ui::field("Group", false, group, None, cx))
                            .child(groups),
                    )
                    .child(details)
                    .child(sign_in)
                    .child(pin)
                    .children(admin)
                    .child(preview)
                    .children(skipped)
                    .children(error)
                    .children(delete),
            )
            .child(self.footer(
                vec![
                        ui::button("cancel", "Cancel", ButtonKind::Ghost, cx)
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, w, cx| this.close_sheet(w, cx)),
                            )
                            .into_any_element(),
                        ui::button("save", "Save", ButtonKind::Normal, cx)
                            .on_click(cx.listener(|this, ev: &ClickEvent, w, cx| {
                                // The second of a double click isn't a second Save.
                                if ev.click_count() < 2 {
                                    this.submit_sheet(false, w, cx)
                                }
                            }))
                            .into_any_element(),
                        ui::button("save-connect", "Save & Connect", ButtonKind::Primary, cx)
                            .on_click(cx.listener(|this, ev: &ClickEvent, w, cx| {
                                // The second of a double click isn't a second Save.
                                if ev.click_count() < 2 {
                                    this.submit_sheet(true, w, cx)
                                }
                            }))
                            .into_any_element(),
                    ],
                cx,
            ))
            .into_any_element()
    }

    /// What a RemoteApp file asks for (hosts, gateway, signature, what it
    /// shares from this computer), and whether its device settings or
    /// Reach's apply.
    fn app_file_block(
        &self,
        text: &str,
        draft: &Connection,
        rdp: &RdpDefaults,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ui::palette(cx);
        let s = rdpfile::summarize(text);
        let opens = rdpfile::plan(text, None, (!draft.file_devices).then_some(rdp));
        let row = |label: &'static str, value: String, tone: gpui::Hsla| {
            div()
                .flex()
                .gap(px(8.))
                .text_size(px(11.5))
                .child(
                    div()
                        .w(px(78.))
                        .flex_none()
                        .text_color(p.fg_dim)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().text_color(tone).child(value))
        };
        let hosts = if s.hosts.is_empty() {
            "No host".to_string()
        } else {
            s.hosts.join(", ")
        };
        let shares = if s.asks.is_empty() {
            "Nothing".to_string()
        } else {
            s.asks.join(", ")
        };
        let signature = if s.signed {
            "Signed by its publisher (Remote Desktop checks it)"
        } else {
            "Not signed"
        };
        let on = draft.file_devices;
        let toggle = self.toggle_row(
            "file-devices",
            "Use this file's device settings",
            if on {
                "Shares what the file asks for above."
            } else {
                "Off: Reach's device settings from Settings apply instead."
            },
            on,
            cx,
            |this, _, _| {
                if let Some(Sheet::Connection(f)) = &mut this.sheet {
                    f.draft.file_devices = !f.draft.file_devices;
                }
            },
        );
        let resigned = (s.signed && !opens.signed).then(|| {
            div()
                .text_size(px(11.))
                .text_color(p.fg_dim)
                .child("Reach changes device lines the signature covers, so Remote Desktop will treat the file as unsigned.")
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .p(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.fg_muted)
                            .child("This file asks for"),
                    )
                    .child(row("Connects to", hosts, p.fg))
                    .child(row(
                        "Gateway",
                        s.gateway.clone().unwrap_or_else(|| "None".into()),
                        p.fg,
                    ))
                    .child(row(
                        "Signature",
                        signature.into(),
                        if s.signed { p.fg } else { p.warn },
                    ))
                    .child(row(
                        "Shares",
                        shares,
                        if s.asks.is_empty() { p.fg } else { p.warn },
                    )),
            )
            .child(toggle)
            .children(resigned)
            .into_any_element()
    }

    /// A chip for every connection, lit when it's ticked.
    fn ticks(
        &self,
        ticked: &HashSet<String>,
        choices: &[Choice],
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut each = div().flex().flex_wrap().gap(px(5.));
        for c in choices {
            let (key, on) = (c.id.clone(), ticked.contains(&c.id));
            each = each.child(self.choice_chip(
                SharedString::from(format!("tick-{}", c.id)),
                c.name.clone(),
                None,
                on,
                cx,
                move |this, _| {
                    if let Some(ticked) = this.sheet.as_mut().and_then(Sheet::ticked) {
                        if !ticked.remove(&key) {
                            ticked.insert(key.clone());
                        }
                    }
                },
            ));
        }
        each
    }

    /// Which connections a credential signs in to: a chip for each, and one
    /// for every set worth ticking together.
    fn cred_uses(
        &self,
        account: &str,
        uses: &HashSet<String>,
        choices: &[Choice],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ui::palette(cx);
        let ids = |keep: &dyn Fn(&Choice) -> bool| {
            choices
                .iter()
                .filter(|c| keep(c))
                .map(|c| c.id.clone())
                .collect::<Vec<String>>()
        };
        let sets = [
            (
                "uses-account",
                format!("Set up for {account}"),
                ids(&|c| {
                    c.username
                        .as_deref()
                        .is_some_and(|u| library::same_account(u, account))
                }),
            ),
            (
                "uses-desktops",
                "Desktops".to_string(),
                ids(&|c| c.kind == Kind::Rdp),
            ),
            (
                "uses-apps",
                "RemoteApps".to_string(),
                ids(&|c| c.kind == Kind::App),
            ),
        ];
        let mut quick = div().flex().flex_wrap().gap(px(5.));
        for (id, label, set) in sets {
            if set.is_empty() {
                continue;
            }
            let on = set.iter().all(|i| uses.contains(i));
            quick = quick.child(self.choice_chip(
                id.into(),
                format!("{label} · {}", set.len()),
                None,
                on,
                cx,
                move |this, _| {
                    if let Some(uses) = this.sheet.as_mut().and_then(Sheet::ticked) {
                        for i in &set {
                            if on {
                                uses.remove(i);
                            } else {
                                uses.insert(i.clone());
                            }
                        }
                    }
                },
            ));
        }
        let each = self.ticks(uses, choices, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(p.fg_muted)
                    .child("Use it for"),
            )
            .child(quick)
            .child(div().h(px(1.)).my(px(3.)).bg(p.line))
            .child(each)
            .into_any_element()
    }

    fn render_group(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let Some(Sheet::Group(f)) = &self.sheet else {
            return div().into_any_element();
        };
        let name = text(&f.name, cx);
        let title = if !name.is_empty() {
            name
        } else if f.old.is_some() {
            "Edit group".into()
        } else {
            "New group".into()
        };
        let subtitle = match f.members.len() {
            0 => "No connections".to_string(),
            1 => "1 connection".to_string(),
            n => format!("{n} connections"),
        };
        let error = Self::error_line(&f.error, cx);
        let delete = f.old.is_some().then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(self.delete_link("Remove group", f.confirm_delete, cx))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(p.fg_dim)
                        .child("Its connections stay, under Other."),
                )
        });
        let chips = vec![chip("group", p.accent)];
        let (members, choices) = (f.members.clone(), f.choices.clone());
        let name_f = f.name.clone();
        let ticks = self.ticks(&members, &choices, cx);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(head(title, chips, Some(subtitle), cx))
            .child(
                self.sheet_body("group-body")
                    .child(ui::field("Name", false, name_f, None, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(p.fg_muted)
                                    .child("Connections"),
                            )
                            .child(div().text_size(px(11.)).text_color(p.fg_dim).child(
                                "Each is in one group: ticking one here moves it from where it was.",
                            ))
                            .child(ticks),
                    )
                    .children(error)
                    .children(delete),
            )
            .child(
                self.footer(
                    vec![
                        ui::button("cancel", "Cancel", ButtonKind::Ghost, cx)
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, w, cx| this.close_sheet(w, cx)),
                            )
                            .into_any_element(),
                        ui::button("save", "Save", ButtonKind::Primary, cx)
                            .child(ui::kbd_on_primary("↵", cx))
                            .on_click(cx.listener(|this, ev: &ClickEvent, w, cx| {
                                // The second of a double click isn't a second Save.
                                if ev.click_count() < 2 {
                                    this.submit_sheet(false, w, cx)
                                }
                            }))
                            .into_any_element(),
                    ],
                    cx,
                ),
            )
            .into_any_element()
    }

    fn render_cred(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let Some(Sheet::Credential(f)) = &self.sheet else {
            return div().into_any_element();
        };
        let (uses, choices) = (f.uses.clone(), f.choices.clone());
        let account = text(&f.username, cx);
        let saved = f.saved && !f.forget;
        let name = text(&f.name, cx);
        let title = if !name.is_empty() {
            name
        } else if f.existing {
            "Edit credential".into()
        } else {
            "New credential".into()
        };
        let mut chips = Vec::new();
        if saved {
            chips.push(chip_icon(Icon::Lock, "password saved", p.ok));
        }
        let subtitle = match uses.len() {
            0 => None,
            1 => Some("Used by 1 connection".to_string()),
            n => Some(format!("Used by {n} connections")),
        };
        let hint = if saved {
            "Saved in Windows Credential Manager."
        } else {
            "Kept in Windows Credential Manager, never in Reach's files."
        };
        let password = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(ui::field(
                "Password",
                true,
                f.password.clone(),
                Some(hint),
                cx,
            ))
            .when(saved, |d| {
                d.child(
                    div()
                        .id("forget-password")
                        .text_size(px(11.))
                        .text_color(p.fg_dim)
                        .cursor_pointer()
                        .hover(|s| s.text_color(p.err))
                        .child("Forget saved password")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            if let Some(Sheet::Credential(f)) = &mut this.sheet {
                                f.forget = true;
                            }
                            cx.notify();
                        })),
                )
            });
        let error = Self::error_line(&f.error, cx);
        let delete = f
            .existing
            .then(|| self.delete_link("Delete credential", f.confirm_delete, cx));
        let used = (!choices.is_empty()).then(|| self.cred_uses(&account, &uses, &choices, cx));
        let (name_f, user_f) = (f.name.clone(), f.username.clone());
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(head(title, chips, subtitle, cx))
            .child(
                self.sheet_body("cred-body")
                    .child(ui::field("Name", false, name_f, None, cx))
                    .child(ui::field(
                        "User name",
                        false,
                        user_f,
                        Some("DOMAIN\\user or user@domain"),
                        cx,
                    ))
                    .child(password)
                    .children(used)
                    .children(error)
                    .children(delete),
            )
            .child(self.footer(
                vec![
                        ui::button("cancel", "Cancel", ButtonKind::Ghost, cx)
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, w, cx| this.close_sheet(w, cx)),
                            )
                            .into_any_element(),
                        ui::button("save", "Save", ButtonKind::Primary, cx)
                            .child(ui::kbd_on_primary("↵", cx))
                            .on_click(cx.listener(|this, ev: &ClickEvent, w, cx| {
                                // The second of a double click isn't a second Save.
                                if ev.click_count() < 2 {
                                    this.submit_sheet(false, w, cx)
                                }
                            }))
                            .into_any_element(),
                    ],
                cx,
            ))
            .into_any_element()
    }
}

/// The colour a kind is drawn in, as Orbit colours its protocols.
pub fn kind_tone(kind: Kind, cx: &App) -> gpui::Hsla {
    let p = ui::palette(cx);
    match kind {
        Kind::Rdp => p.accent,
        Kind::App => p.ok,
    }
}
