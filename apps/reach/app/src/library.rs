//! The connection library: desktops, RemoteApps and the credentials they
//! sign in with, kept in `library.toml` in Reach's folder. Passwords never
//! live here; they're in Windows Credential Manager (see `vault`).

use crate::settings::config_dir;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A full desktop, launched through Remote Desktop Connection.
    #[default]
    Rdp,
    /// A published RemoteApp, opened from its `.rdp` file.
    App,
}

impl Kind {
    pub fn badge(self) -> &'static str {
        match self {
            Kind::Rdp => "rdp",
            Kind::App => "app",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Host name or address, optionally with a port (desktops).
    pub address: String,
    /// The publisher's `.rdp` file (RemoteApps).
    pub rdp_file: Option<PathBuf>,
    pub gateway: Option<String>,
    /// The user name Remote Desktop should suggest when no credential is set.
    pub username: Option<String>,
    /// The saved credential it signs in with.
    pub credential: Option<String>,
    pub group: String,
    pub pinned: bool,
    /// Connect to the server's admin session (`mstsc /admin`).
    pub admin: bool,
    /// A RemoteApp opens with its file's own device and redirection
    /// settings instead of Reach's.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub file_devices: bool,
    /// A RemoteApp's file as you approved it with its sign-in: the
    /// `rdpfile::digest` of its text. The sign-in is handed over only while
    /// the file still matches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_file: Option<String>,
    /// Seconds since the Unix epoch, when Reach last launched it.
    pub last_used: Option<u64>,
}

impl Connection {
    pub fn new(kind: Kind) -> Self {
        Connection {
            id: new_id(),
            kind,
            ..Default::default()
        }
    }

    /// The host part of the address, without a port: what Windows keys a
    /// Remote Desktop credential on.
    pub fn host(&self) -> &str {
        let a = self.address.trim();
        if let Some(rest) = a.strip_prefix('[') {
            return rest.split(']').next().unwrap_or(rest);
        }
        match a.rsplit_once(':') {
            Some((h, port)) if !h.contains(':') && port.chars().all(|c| c.is_ascii_digit()) => h,
            _ => a,
        }
    }

    /// The short line under the name.
    pub fn subtitle(&self) -> String {
        match self.kind {
            Kind::Rdp => match &self.gateway {
                Some(g) if !g.is_empty() => {
                    let gw = g.split('.').next().unwrap_or(g);
                    format!("{} · via {gw}", self.address)
                }
                _ => self.address.clone(),
            },
            Kind::App => self
                .rdp_file
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "no .rdp file".into()),
        }
    }

    /// Two letters for the rail.
    pub fn initials(&self) -> String {
        let words: Vec<&str> = self
            .name
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let s: String = match words.as_slice() {
            [] => "?".into(),
            [one] => one.chars().take(2).collect(),
            // "app-01" reads as A1: the name's letter and its number's last digit.
            [a, .., last] if last.chars().all(|c| c.is_ascii_digit()) => {
                a.chars().take(1).chain(last.chars().last()).collect()
            }
            [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
        };
        s.to_uppercase()
    }

    /// What search looks through.
    pub fn haystack(&self) -> String {
        format!("{} {} {}", self.name, self.address, self.group)
    }
}

/// A saved sign-in: a name and user name here, the password in Windows
/// Credential Manager. Any number of connections can use one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Credential {
    pub id: String,
    pub name: String,
    /// `DOMAIN\user` or `user@domain`.
    pub username: String,
}

/// Whether two user names are the same account however each is written:
/// `EXAMPLE\me`, `me@example.local` or plain `me`.
pub fn same_account(a: &str, b: &str) -> bool {
    let split = |s: &str| -> (String, Option<String>) {
        let s = s.trim().to_lowercase();
        let (user, domain) = match (s.split_once('\\'), s.split_once('@')) {
            (Some((d, u)), _) | (None, Some((u, d))) => (u.to_string(), Some(d.to_string())),
            _ => (s.clone(), None),
        };
        // A DNS domain's first label is its short name.
        let domain = domain.map(|d| d.split('.').next().unwrap_or_default().to_string());
        (user, domain.filter(|d| !d.is_empty()))
    };
    let ((ua, da), (ub, db)) = (split(a), split(b));
    !ua.is_empty() && ua == ub && (da.is_none() || db.is_none() || da == db)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Library {
    /// The order groups were put in. One that isn't here comes after, in the
    /// order its first connection does.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub group_order: Vec<String>,
    #[serde(rename = "credential")]
    pub credentials: Vec<Credential>,
    #[serde(rename = "connection")]
    pub connections: Vec<Connection>,
    /// The demo set (`REACH_DEMO`): shown, never saved.
    #[serde(skip)]
    pub sample: bool,
}

impl gpui::Global for Library {}

pub fn library_file() -> PathBuf {
    config_dir().join("library.toml")
}

/// A short random id, as Orbit's scripts and hosts get.
pub fn new_id() -> String {
    univrs_core::scripts::new_id()
}

impl Library {
    /// The pinned connections, by id and name, for the tray menu.
    pub fn pins(&self) -> Vec<(String, String)> {
        self.connections
            .iter()
            .filter(|c| c.pinned)
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect()
    }

    /// The library and, when the file couldn't be read, why.
    pub fn load() -> (Self, Option<String>) {
        if std::env::var_os("REACH_DEMO").is_some() {
            return (Self::sample(), None);
        }
        let path = library_file();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Self::default(), None),
            Err(e) => return (Self::default(), Some(crate::settings::set_aside(&path, &e))),
        };
        match toml::from_str::<Library>(&text) {
            Ok(l) => (l, None),
            Err(e) => (Self::default(), Some(crate::settings::set_aside(&path, &e))),
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        if self.sample {
            return Ok(());
        }
        std::fs::create_dir_all(config_dir())?;
        let body = toml::to_string_pretty(self)?;
        univrs_core::paths::write_atomic(&library_file(), &body)?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Connection> {
        self.connections.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Connection> {
        self.connections.iter_mut().find(|c| c.id == id)
    }

    pub fn credential(&self, id: &str) -> Option<&Credential> {
        self.credentials.iter().find(|c| c.id == id)
    }

    /// Add or replace a connection, keeping its place in the list.
    pub fn upsert(&mut self, c: Connection) {
        match self.connections.iter_mut().find(|x| x.id == c.id) {
            Some(slot) => *slot = c,
            None => self.connections.push(c),
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.connections.retain(|c| c.id != id);
    }

    pub fn upsert_credential(&mut self, c: Credential) {
        match self.credentials.iter_mut().find(|x| x.id == c.id) {
            Some(slot) => *slot = c,
            None => self.credentials.push(c),
        }
    }

    /// Remove a credential and unassign it everywhere.
    pub fn remove_credential(&mut self, id: &str) {
        self.credentials.retain(|c| c.id != id);
        for c in &mut self.connections {
            if c.credential.as_deref() == Some(id) {
                c.credential = None;
            }
        }
    }

    /// Make `uses` the connections that sign in with a credential.
    pub fn assign(&mut self, credential: &str, uses: &HashSet<String>) {
        for c in &mut self.connections {
            if uses.contains(&c.id) {
                c.credential = Some(credential.to_string());
            } else if c.credential.as_deref() == Some(credential) {
                c.credential = None;
                // An approval goes with the sign-in it was given for.
                c.approved_file = None;
            }
        }
    }

    /// The connections that sign in with a credential.
    pub fn users_of(&self, credential: &str) -> Vec<&Connection> {
        self.connections
            .iter()
            .filter(|c| c.credential.as_deref() == Some(credential))
            .collect()
    }

    /// Make `members` the connections in group `name`, which was `old` (none:
    /// a new group). One that's no longer in it is in no group.
    pub fn set_group(&mut self, old: Option<&str>, name: &str, members: &HashSet<String>) {
        let mut order = self.groups();
        match order.iter_mut().find(|g| Some(g.as_str()) == old) {
            Some(g) => *g = name.to_string(),
            None => order.push(name.to_string()),
        }
        for c in &mut self.connections {
            if members.contains(&c.id) {
                c.group = name.to_string();
            } else if old == Some(c.group.as_str()) {
                c.group.clear();
            }
        }
        self.group_order = order;
        // A group whose connections all moved is gone.
        self.group_order = self.groups();
    }

    /// Take a group away; its connections stay, in no group.
    pub fn remove_group(&mut self, name: &str) {
        for c in self.connections.iter_mut().filter(|c| c.group == name) {
            c.group.clear();
        }
        self.group_order.retain(|g| g != name);
    }

    /// Move a group one place up or down.
    pub fn move_group(&mut self, name: &str, delta: isize) {
        let mut order = self.groups();
        let Some(at) = order.iter().position(|g| g == name) else {
            return;
        };
        if let Some(to) = at.checked_add_signed(delta).filter(|t| *t < order.len()) {
            order.swap(at, to);
            self.group_order = order;
        }
    }

    /// Group names: the order they were put in, then first-seen order.
    pub fn groups(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for g in &self.group_order {
            if !out.contains(g) && self.connections.iter().any(|c| c.group == *g) {
                out.push(g.clone());
            }
        }
        for c in &self.connections {
            if !c.group.is_empty() && !out.contains(&c.group) {
                out.push(c.group.clone());
            }
        }
        out
    }

    fn sample() -> Self {
        let rdp = |id: &str, name: &str, address: &str, group: &str, pinned: bool| Connection {
            id: id.into(),
            name: name.into(),
            kind: Kind::Rdp,
            address: address.into(),
            group: group.into(),
            pinned,
            ..Default::default()
        };
        let mut gw = rdp("app-01", "app-01", "10.20.4.11", "Servers", true);
        gw.gateway = Some("rdg.example.local".into());
        gw.credential = Some("admin".into());
        let app = |id: &str, name: &str, file: &str| Connection {
            id: id.into(),
            name: name.into(),
            kind: Kind::App,
            rdp_file: Some(PathBuf::from(file)),
            group: "RemoteApps".into(),
            pinned: true,
            ..Default::default()
        };
        Self {
            group_order: Vec::new(),
            credentials: vec![
                Credential {
                    id: "admin".into(),
                    name: "Server admin".into(),
                    username: r"EXAMPLE\admin".into(),
                },
                Credential {
                    id: "desk".into(),
                    name: "Service desk".into(),
                    username: "desk@example.local".into(),
                },
            ],
            connections: vec![
                gw,
                rdp(
                    "file-02",
                    "file-02",
                    "file-02.example.local",
                    "Servers",
                    true,
                ),
                rdp("dc-01", "dc-01", "10.20.0.5", "Servers", true),
                rdp(
                    "sql-01",
                    "sql-01",
                    "sql-01.example.local:3390",
                    "Servers",
                    false,
                ),
                rdp("web-01", "web-01", "10.20.6.21", "Servers", false),
                rdp(
                    "ws-114",
                    "ws-114",
                    "ws-114.example.local",
                    "Workstations",
                    false,
                ),
                rdp(
                    "ws-207",
                    "ws-207",
                    "ws-207.example.local",
                    "Workstations",
                    false,
                ),
                app("inventory", "Inventory", r"C:\RemoteApps\inventory.rdp"),
                app("payroll", "Payroll", r"C:\RemoteApps\payroll.rdp"),
            ],
            sample: true,
        }
    }
}

/// What a desktop `.rdp` file says, for import. Only the fields Reach
/// keeps; everything else is reported, and stored passwords never come in.
#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub connection: Connection,
    /// Settings in the file that Reach doesn't keep.
    pub skipped: Vec<String>,
}

/// The text of an `.rdp` file. mstsc writes UTF-16LE with a BOM; hand-made
/// files are often UTF-8.
pub fn read_rdp(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Couldn't read the file: {e}"))?;
    Ok(if bytes.starts_with(&[0xff, 0xfe]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
            .into_owned()
    })
}

pub fn import_rdp(path: &Path) -> Result<Imported, String> {
    let text = read_rdp(path)?;
    let mut c = Connection::new(Kind::Rdp);
    let mut skipped = Vec::new();
    let mut remote_app = false;
    for line in text.lines() {
        let mut parts = line.trim().splitn(3, ':');
        let (Some(key), Some(_ty), Some(value)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        match key.as_str() {
            "full address" => c.address = value.to_string(),
            "gatewayhostname" if !value.is_empty() => c.gateway = Some(value.to_string()),
            "username" if !value.is_empty() => c.username = Some(value.to_string()),
            "remoteapplicationmode" if value == "1" => remote_app = true,
            "remoteapplicationname" if !value.is_empty() => c.name = value.to_string(),
            "password 51" => skipped.push("a stored password (never imported)".into()),
            // Display and redirection: Reach launches with its own defaults.
            "" => {}
            k => {
                if !matches!(
                    k,
                    "gatewayusagemethod"
                        | "gatewayprofileusagemethod"
                        | "gatewaycredentialssource"
                        | "gatewayhostname"
                        | "username"
                        | "prompt for credentials"
                ) {
                    skipped.push(k.to_string());
                }
            }
        }
    }
    if remote_app {
        // A published app: keep the file itself and open it as it is.
        c.kind = Kind::App;
        c.rdp_file = Some(path.to_path_buf());
        skipped.clear();
    } else if c.address.is_empty() {
        return Err("The file has no address in it.".into());
    }
    if c.name.is_empty() {
        c.name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| c.host().to_string());
    }
    skipped.sort();
    skipped.dedup();
    Ok(Imported {
        connection: c,
        skipped,
    })
}

// ── moving a library in and out ──────────────────────────────────────────

/// What an import brought in, for the notice.
#[derive(Debug, Default, PartialEq)]
pub struct ImportReport {
    pub desktops: usize,
    pub apps: usize,
    pub credentials: usize,
    /// Things the file had that Reach doesn't keep (SSH hosts, say).
    pub skipped: Vec<String>,
}

impl ImportReport {
    pub fn summary(&self) -> String {
        let plural =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let mut parts = vec![
            plural(self.desktops, "desktop", "desktops"),
            plural(self.apps, "RemoteApp", "RemoteApps"),
        ];
        if self.credentials > 0 {
            parts.push(plural(self.credentials, "credential", "credentials"));
        }
        let mut s = format!("Imported {}.", parts.join(", "));
        if !self.skipped.is_empty() {
            s.push_str(&format!(" Skipped {}.", self.skipped.join(", ")));
        }
        s
    }
}

fn has_extension(path: &Path, any: &[&str]) -> bool {
    path.extension()
        .is_some_and(|x| any.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// A whole library by its name: Reach's export or a Reach 2 backup.
pub fn is_library(path: &Path) -> bool {
    has_extension(path, &["toml", "json"])
}

/// A file Reach can bring in.
pub fn importable(path: &Path) -> bool {
    is_library(path) || has_extension(path, &["rdp"])
}

/// A library to bring in: Reach's own export, or Reach 2's backup
/// (`reach-remote-dock-v1`). Passwords are in neither.
pub fn read_import(path: &Path) -> Result<(Library, ImportReport), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("Couldn't read the file: {e}"))?;
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with('{') {
        return from_reach2(trimmed);
    }
    let lib: Library =
        toml::from_str(trimmed).map_err(|e| format!("Not a Reach library file: {e}"))?;
    let report = ImportReport {
        desktops: lib
            .connections
            .iter()
            .filter(|c| c.kind == Kind::Rdp)
            .count(),
        apps: lib
            .connections
            .iter()
            .filter(|c| c.kind == Kind::App)
            .count(),
        credentials: lib.credentials.len(),
        skipped: Vec::new(),
    };
    Ok((lib, report))
}

impl Library {
    /// Bring an imported library in: same ids are replaced, new ones added.
    /// A file that names no credential for a connection (Reach 2's never do)
    /// leaves the one chosen here.
    pub fn merge(&mut self, other: Library) {
        let mine = self.groups();
        for c in other.credentials {
            self.upsert_credential(c);
        }
        for mut c in other.connections {
            if c.credential.is_none() {
                c.credential = self.get(&c.id).and_then(|mine| mine.credential.clone());
            }
            self.upsert(c);
        }
        // Groups new here come after these, in the order they had there.
        if !other.group_order.is_empty() {
            self.group_order = mine;
        }
        for g in other.group_order {
            if !self.group_order.contains(&g) {
                self.group_order.push(g);
            }
        }
    }

    /// Everything but passwords, as a file to keep or carry to another PC.
    pub fn export_text(&self) -> Result<String, String> {
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        Ok(format!(
            "# Reach library export. Passwords are not included: they stay in\n# Windows Credential Manager on the PC they were saved on.\n\n{body}"
        ))
    }
}

/// Reach 2's backup, as far as Reach keeps it.
#[derive(Deserialize, Default)]
#[serde(default)]
struct R2Backup {
    format: String,
    connections: Vec<R2Connection>,
    remote_apps: Vec<R2App>,
    ssh_connections: Vec<serde_json::Value>,
    tabs: Vec<R2Tab>,
    tab_assignments: Vec<R2Assign>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct R2Connection {
    id: String,
    name: String,
    protocol: String,
    host: String,
    username: Option<String>,
    tags_json: Option<String>,
    favorite: bool,
    gateway_json: Option<String>,
    last_used_at: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct R2App {
    id: String,
    name: String,
    file_path: String,
    tags_json: Option<String>,
    last_used_at: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct R2Tab {
    id: String,
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct R2Assign {
    tab_id: String,
    resource_id: String,
}

/// The gateway host in Reach 2's gateway JSON, whatever it called it.
fn r2_gateway(json: Option<&str>) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json?).ok()?;
    if let Some(s) = v.as_str() {
        return (!s.trim().is_empty()).then(|| s.trim().to_string());
    }
    for key in ["host", "hostname", "gateway", "server", "address", "name"] {
        if let Some(s) = v.get(key).and_then(|x| x.as_str()) {
            if !s.trim().is_empty() {
                return Some(s.trim().to_string());
            }
        }
    }
    None
}

fn r2_first_tag(json: Option<&str>) -> Option<String> {
    let v: Vec<String> = serde_json::from_str(json?).ok()?;
    v.into_iter().find(|t| !t.trim().is_empty())
}

/// Seconds since the epoch from "2026-10-04T10:48:46..." (the offset is
/// ignored: it only orders Recent).
fn parse_timestamp(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + hh * 3600 + mm * 60 + ss;
    u64::try_from(secs).ok()
}

fn from_reach2(text: &str) -> Result<(Library, ImportReport), String> {
    let b: R2Backup =
        serde_json::from_str(text).map_err(|e| format!("Not a Reach library file: {e}"))?;
    if b.format != "reach-remote-dock-v1" {
        return Err(format!(
            "This is a {} file; Reach reads Reach 2's remote-dock backups.",
            if b.format.is_empty() {
                "different"
            } else {
                &b.format
            }
        ));
    }
    // A connection's group: the first tab it sat in, else its first tag.
    let tab_name = |id: &str| -> Option<String> {
        let tab = b.tab_assignments.iter().find(|a| a.resource_id == id)?;
        b.tabs
            .iter()
            .find(|t| t.id == tab.tab_id)
            .map(|t| t.name.clone())
    };
    let mut lib = Library::default();
    let mut report = ImportReport::default();
    let mut other = 0usize;
    for c in &b.connections {
        if !c.protocol.eq_ignore_ascii_case("rdp") || c.host.trim().is_empty() {
            other += 1;
            continue;
        }
        lib.connections.push(Connection {
            id: format!("r2-{}", c.id),
            name: if c.name.trim().is_empty() {
                c.host.clone()
            } else {
                c.name.clone()
            },
            kind: Kind::Rdp,
            address: c.host.trim().to_string(),
            gateway: r2_gateway(c.gateway_json.as_deref()),
            username: c.username.clone().filter(|u| !u.trim().is_empty()),
            group: tab_name(&c.id)
                .or_else(|| r2_first_tag(c.tags_json.as_deref()))
                .unwrap_or_default(),
            pinned: c.favorite,
            last_used: c.last_used_at.as_deref().and_then(parse_timestamp),
            ..Default::default()
        });
        report.desktops += 1;
    }
    for a in &b.remote_apps {
        if a.file_path.trim().is_empty() {
            other += 1;
            continue;
        }
        lib.connections.push(Connection {
            id: format!("r2-{}", a.id),
            name: a.name.clone(),
            kind: Kind::App,
            rdp_file: Some(PathBuf::from(a.file_path.trim())),
            group: tab_name(&a.id)
                .or_else(|| r2_first_tag(a.tags_json.as_deref()))
                .unwrap_or_else(|| "RemoteApps".into()),
            last_used: a.last_used_at.as_deref().and_then(parse_timestamp),
            ..Default::default()
        });
        report.apps += 1;
    }
    if !b.ssh_connections.is_empty() {
        let n = b.ssh_connections.len();
        report.skipped.push(format!(
            "{n} SSH {} (those belong in Orbit's Hosts)",
            if n == 1 { "host" } else { "hosts" }
        ));
    }
    if other > 0 {
        report.skipped.push(format!(
            "{other} {} without an address",
            if other == 1 { "entry" } else { "entries" }
        ));
    }
    Ok((lib, report))
}

#[cfg(test)]
mod import_tests {
    use super::*;

    const R2: &str = r#"{
      "format": "reach-remote-dock-v1",
      "restore_mode": "merge",
      "connections": [
        {"id": "c1", "name": "File server", "protocol": "RDP", "host": "files.example.local",
         "username": "EXAMPLE\\me", "tags_json": "[]", "favorite": true,
         "gateway_json": "{\"hostname\":\"rdg.example.local\"}", "last_used_at": "2026-10-04T10:48:46Z"},
        {"id": "c2", "name": "", "protocol": "RDP", "host": "10.0.0.9", "favorite": false,
         "tags_json": "[\"Lab\"]"}
      ],
      "remote_apps": [
        {"id": "a1", "name": "Inventory", "file_path": "C:\\Apps\\inventory.rdp", "tags_json": "[]"}
      ],
      "ssh_connections": [{"id": "s1"}],
      "tabs": [{"id": "t1", "name": "Servers"}],
      "tab_assignments": [{"tab_id": "t1", "resource_id": "c1", "resource_type": "rdp"}]
    }"#;

    #[test]
    fn reach2_backup_comes_in() {
        let (lib, report) = from_reach2(R2).unwrap();
        assert_eq!((report.desktops, report.apps), (2, 1));
        assert_eq!(report.skipped.len(), 1);
        let c1 = lib.get("r2-c1").unwrap();
        assert_eq!(c1.address, "files.example.local");
        assert_eq!(c1.gateway.as_deref(), Some("rdg.example.local"));
        assert_eq!(c1.username.as_deref(), Some("EXAMPLE\\me"));
        assert_eq!(c1.group, "Servers");
        assert!(c1.pinned);
        assert_eq!(c1.last_used, Some(1_791_110_926));
        let c2 = lib.get("r2-c2").unwrap();
        assert_eq!(c2.name, "10.0.0.9");
        assert_eq!(c2.group, "Lab");
        let a1 = lib.get("r2-a1").unwrap();
        assert_eq!(a1.kind, Kind::App);
        assert_eq!(a1.group, "RemoteApps");
    }

    #[test]
    fn files_are_told_apart_by_name() {
        for (name, importable_, library) in [
            ("reach-backup.json", true, true),
            ("reach-library.TOML", true, true),
            ("server.RDP", true, false),
            ("notes.txt", false, false),
            ("rdp", false, false),
        ] {
            let p = Path::new(name);
            assert_eq!(
                (importable(p), is_library(p)),
                (importable_, library),
                "{name}"
            );
        }
    }

    #[test]
    fn importing_twice_doesnt_duplicate() {
        let mut mine = Library::default();
        for _ in 0..2 {
            let (lib, _) = from_reach2(R2).unwrap();
            mine.merge(lib);
        }
        assert_eq!(mine.connections.len(), 3);
        // Bringing the backup in again keeps the credentials chosen here.
        mine.upsert_credential(Credential {
            id: "k".into(),
            ..Default::default()
        });
        let ids: HashSet<String> = ["r2-c1", "r2-a1"].map(String::from).into();
        mine.assign("k", &ids);
        mine.merge(from_reach2(R2).unwrap().0);
        assert_eq!(mine.users_of("k").len(), 2);
        // Unticking one lets it go, and leaves the rest.
        mine.assign("k", &["r2-a1".to_string()].into());
        assert_eq!(mine.users_of("k")[0].id, "r2-a1");
        assert_eq!(mine.users_of("k").len(), 1);
    }

    #[test]
    fn groups_are_renamed_moved_and_removed() {
        let conn = |id: &str, group: &str| Connection {
            id: id.into(),
            group: group.into(),
            ..Default::default()
        };
        let mut l = Library {
            connections: vec![
                conn("1", "A"),
                conn("2", "B"),
                conn("3", "B"),
                conn("4", ""),
            ],
            ..Default::default()
        };
        l.move_group("B", -1);
        assert_eq!(l.groups(), ["B", "A"]);
        // Past either end changes nothing.
        l.move_group("B", -1);
        l.move_group("A", 1);
        assert_eq!(l.groups(), ["B", "A"]);
        // Renamed in place, one out, one in.
        l.set_group(Some("B"), "Z", &["2".to_string(), "4".to_string()].into());
        assert_eq!(l.groups(), ["Z", "A"]);
        assert_eq!(l.get("3").unwrap().group, "");
        assert_eq!(l.get("4").unwrap().group, "Z");
        // A new group takes a connection from another, which is then empty.
        l.set_group(None, "New", &["1".to_string()].into());
        assert_eq!(l.groups(), ["Z", "New"]);
        assert_eq!(l.group_order, ["Z", "New"]);
        l.remove_group("Z");
        assert_eq!(l.groups(), ["New"]);
        assert_eq!(l.connections.len(), 4);
        // The order survives the file.
        l.set_group(None, "First", &["2".to_string()].into());
        l.move_group("First", -1);
        let back: Library = toml::from_str(&l.export_text().unwrap()).unwrap();
        assert_eq!(back.groups(), ["First", "New"]);
    }

    #[test]
    fn accounts_match_however_they_are_written() {
        assert!(same_account("EXAMPLE\\me", "me@example.local"));
        assert!(same_account("example\\Me", "ME"));
        assert!(!same_account("EXAMPLE\\me", "OTHER\\me"));
        assert!(!same_account("EXAMPLE\\me", "EXAMPLE\\you"));
        assert!(!same_account("", ""));
    }

    #[test]
    fn own_export_round_trips() {
        let mut l = Library::sample();
        l.sample = false;
        let dir = std::env::temp_dir().join(format!("reach-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("library.toml");
        std::fs::write(&p, l.export_text().unwrap()).unwrap();
        let (back, report) = read_import(&p).unwrap();
        assert_eq!(back.connections, l.connections);
        assert_eq!(report.desktops + report.apps, l.connections.len());
        assert!(!l.export_text().unwrap().contains("password ="));
    }

    /// A dry run against a real backup: `REACH_IMPORT_CHECK=<file>`. Prints
    /// counts only, writes nothing.
    #[test]
    #[ignore]
    fn check_a_real_backup() {
        let Some(p) = std::env::var_os("REACH_IMPORT_CHECK") else {
            return;
        };
        let (lib, report) = read_import(Path::new(&p)).unwrap();
        let groups = lib.groups().len();
        let pinned = lib.connections.iter().filter(|c| c.pinned).count();
        let gateways = lib
            .connections
            .iter()
            .filter(|c| c.gateway.is_some())
            .count();
        let apps_found = lib
            .connections
            .iter()
            .filter(|c| c.rdp_file.as_ref().is_some_and(|f| f.is_file()))
            .count();
        println!(
            "{} | groups {groups} pinned {pinned} via-gateway {gateways} rdp-files-present {apps_found}",
            report.summary()
        );
    }

    #[test]
    fn other_json_is_refused() {
        assert!(from_reach2(r#"{"format":"something-else"}"#).is_err());
    }

    #[test]
    fn timestamps_parse() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_timestamp("2000-03-01 00:00:00"), Some(951_868_800));
        assert_eq!(parse_timestamp("nope"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials() {
        let c = |n: &str| Connection {
            name: n.into(),
            ..Default::default()
        };
        assert_eq!(c("app-01").initials(), "A1");
        assert_eq!(c("ws-114").initials(), "W4");
        assert_eq!(c("Front Desk").initials(), "FD");
        assert_eq!(c("Inventory").initials(), "IN");
        assert_eq!(c("dc").initials(), "DC");
        assert_eq!(c("").initials(), "?");
    }

    #[test]
    fn host_drops_the_port() {
        let c = |a: &str| Connection {
            address: a.into(),
            ..Default::default()
        };
        assert_eq!(
            c("sql-01.example.local:3390").host(),
            "sql-01.example.local"
        );
        assert_eq!(c("10.0.0.5").host(), "10.0.0.5");
        assert_eq!(c("[fe80::1]:3389").host(), "fe80::1");
        assert_eq!(c("fe80::1").host(), "fe80::1");
    }

    #[test]
    fn library_round_trips() {
        let mut l = Library::sample();
        l.sample = false;
        let back: Library = toml::from_str(&toml::to_string_pretty(&l).unwrap()).unwrap();
        assert_eq!(l.connections, back.connections);
        assert_eq!(l.credentials, back.credentials);
    }

    #[test]
    fn removing_a_credential_unassigns_it() {
        let mut l = Library::sample();
        assert_eq!(l.users_of("admin").len(), 1);
        l.remove_credential("admin");
        assert!(l.users_of("admin").is_empty());
        assert!(l.connections.iter().all(|c| c.credential.is_none()));
    }

    fn write_tmp(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("reach-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn imports_a_utf16_desktop_file() {
        let text = "full address:s:host-9.example.local:3390\r\ngatewayhostname:s:rdg.example.local\r\nusername:s:EXAMPLE\\me\r\nscreen mode id:i:2\r\npassword 51:b:01000000\r\n";
        let mut bytes = vec![0xff, 0xfe];
        for u in text.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let p = write_tmp("host-9.rdp", &bytes);
        let got = import_rdp(&p).unwrap();
        assert_eq!(got.connection.address, "host-9.example.local:3390");
        assert_eq!(got.connection.gateway.as_deref(), Some("rdg.example.local"));
        assert_eq!(got.connection.username.as_deref(), Some("EXAMPLE\\me"));
        assert_eq!(got.connection.name, "host-9");
        assert!(got.skipped.iter().any(|s| s.contains("password")));
        assert!(got.skipped.iter().any(|s| s == "screen mode id"));
    }

    #[test]
    fn imports_a_remoteapp_as_its_file() {
        let p = write_tmp(
            "app.rdp",
            b"full address:s:rds.example.local\nremoteapplicationmode:i:1\nremoteapplicationname:s:Inventory\n",
        );
        let got = import_rdp(&p).unwrap();
        assert_eq!(got.connection.kind, Kind::App);
        assert_eq!(got.connection.name, "Inventory");
        assert_eq!(got.connection.rdp_file.as_deref(), Some(p.as_path()));
    }

    #[test]
    fn a_file_without_an_address_is_refused() {
        let p = write_tmp("empty.rdp", b"screen mode id:i:2\n");
        assert!(import_rdp(&p).is_err());
    }
}
