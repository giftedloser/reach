//! Handing a connection to Windows Remote Desktop Connection. A connection
//! with a saved credential has its sign-in given to Remote Desktop first;
//! otherwise Windows prompts as usual. A running `mstsc` means the window is
//! open, not that the session connected.

use crate::{
    library::{self, Connection, Kind, Library},
    settings::RdpDefaults,
};
use std::{
    path::PathBuf,
    process::{Child, Command},
};

/// The `.rdp` text for a desktop: only the fields Reach keeps.
pub fn rdp_text(c: &Connection, username: Option<&str>, d: &RdpDefaults) -> String {
    let on = |b: bool| if b { 1 } else { 0 };
    let audio = match d.audio.as_str() {
        "remote" => 1,
        "off" => 2,
        _ => 0,
    };
    let keyboard = match d.keyboard.as_str() {
        "local" => 0,
        "remote" => 1,
        _ => 2,
    };
    let connection = match d.connection.as_str() {
        "low" => 2,
        "broadband" => 4,
        "lan" => 6,
        _ => 7,
    };
    // When the server can't be verified: connect anyway, don't, or ask.
    let server = match d.server_auth.as_str() {
        "connect" => 0,
        "refuse" => 1,
        _ => 2,
    };
    let mut lines = vec![
        format!("full address:s:{}", c.address.trim()),
        format!("screen mode id:i:{}", if d.full_screen { 2 } else { 1 }),
        format!("use multimon:i:{}", on(d.all_monitors)),
        format!("session bpp:i:{}", d.color_depth),
        format!("smart sizing:i:{}", on(d.smart_sizing)),
        "dynamic resolution:i:1".to_string(),
        format!("redirectclipboard:i:{}", on(d.clipboard)),
        format!("redirectprinters:i:{}", on(d.printers)),
        format!("drivestoredirect:s:{}", if d.drives { "*" } else { "" }),
        format!("redirectsmartcards:i:{}", on(d.smart_cards)),
        format!("audiocapturemode:i:{}", on(d.microphone)),
        format!("camerastoredirect:s:{}", if d.camera { "*" } else { "" }),
        format!("audiomode:i:{audio}"),
        format!("keyboardhook:i:{keyboard}"),
        format!("connection type:i:{connection}"),
        format!("networkautodetect:i:{}", on(d.connection == "auto")),
        format!("bandwidthautodetect:i:{}", on(d.connection == "auto")),
        format!("autoreconnection enabled:i:{}", on(d.auto_reconnect)),
        format!("authentication level:i:{server}"),
        "prompt for credentials:i:0".to_string(),
    ];
    if let (false, Some((w, h))) = (d.full_screen, d.window_pixels()) {
        lines.push(format!("desktopwidth:i:{w}"));
        lines.push(format!("desktopheight:i:{h}"));
    }
    let user = username.or(c.username.as_deref()).map(str::trim);
    if let Some(u) = user.filter(|u| !u.is_empty()) {
        lines.push(format!("username:s:{u}"));
    }
    match c
        .gateway
        .as_deref()
        .map(str::trim)
        .filter(|g| !g.is_empty())
    {
        Some(g) => {
            lines.push(format!("gatewayhostname:s:{g}"));
            lines.push("gatewayusagemethod:i:1".into());
            lines.push("gatewayprofileusagemethod:i:1".into());
            lines.push("gatewaycredentialssource:i:4".into());
            // One sign-in for the gateway and the desktop behind it.
            lines.push("promptcredentialonce:i:1".into());
        }
        None => lines.push("gatewayusagemethod:i:0".into()),
    }
    lines.join("\r\n") + "\r\n"
}

/// The credential's user name and saved password, if the connection has one.
fn sign_in(c: &Connection, lib: &Library) -> Result<Option<(String, String)>, String> {
    let Some(id) = c.credential.as_deref() else {
        return Ok(None);
    };
    let Some(cred) = lib.credential(id) else {
        return Err("Its credential was deleted".into());
    };
    let Some(pw) = crate::vault::get(id) else {
        return Err(format!("No password saved for {}", cred.name));
    };
    Ok(Some((cred.username.clone(), pw)))
}

/// Where Reach writes the connection files it hands to Remote Desktop.
fn files_dir() -> PathBuf {
    std::env::temp_dir().join("Reach")
}

/// Remove connection files left by an earlier run (Remote Desktop reads
/// them once, at start). Only Reach's own folder is touched.
pub fn sweep_files() {
    let Ok(entries) = std::fs::read_dir(files_dir()) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("rdp")) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Write the connection file Remote Desktop is started with.
fn write_file(c: &Connection, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = files_dir();
    let safe: String =
        c.id.chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '-' {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
    let path = dir.join(format!("{safe}.rdp"));
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&path, bytes))
        .map_err(|e| format!("Couldn't write the .rdp file: {e}"))?;
    Ok(path)
}

/// Why a connection didn't start.
#[derive(Debug, PartialEq)]
pub enum Refused {
    Failed(String),
    /// A RemoteApp's file isn't the one you approved its sign-in for (it
    /// changed since, or was never approved): nothing was handed over.
    NotApproved(Approval),
}

impl From<String> for Refused {
    fn from(e: String) -> Self {
        Refused::Failed(e)
    }
}

/// A RemoteApp's file as it is now, to approve before its sign-in goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Approval {
    /// `rdpfile::digest` of the file's text: what approving it keeps.
    pub digest: String,
    /// The hosts the sign-in would go to.
    pub hosts: Vec<String>,
    /// What opens carries a publisher's signature.
    pub signed: bool,
}

impl Approval {
    /// What to tell you before the sign-in goes.
    pub fn message(&self) -> String {
        let hosts = if self.hosts.is_empty() {
            "its host".to_string()
        } else {
            self.hosts.join(", ")
        };
        let why = if self.signed {
            "Its .rdp file changed since you approved this sign-in for it"
        } else {
            "Its .rdp file changed since you approved this sign-in for it, and it isn't signed, so anyone could have written it"
        };
        format!("{why}. Connect again to give the sign-in to {hosts}.")
    }
}

/// A RemoteApp with a saved sign-in, and its file's `text` as read now:
/// `Some` when the file isn't the one approved, so the sign-in must wait.
pub fn needs_approval(c: &Connection, text: &str, d: &RdpDefaults) -> Option<Approval> {
    if c.kind != Kind::App || c.credential.is_none() {
        return None;
    }
    let digest = crate::rdpfile::digest(text);
    if c.approved_file.as_deref() == Some(digest.as_str()) {
        return None;
    }
    let devices = (!c.file_devices).then_some(d);
    Some(Approval {
        digest,
        hosts: crate::rdpfile::hosts(text),
        signed: crate::rdpfile::plan(text, Some("-"), devices).signed,
    })
}

/// Start Remote Desktop Connection for `c`. Returns the process and the
/// connection file Reach wrote, if it wrote one (to remove when it ends).
/// A RemoteApp's file is read once, here, and its sign-in goes only if
/// that text is the one you approved.
pub fn launch(
    c: &Connection,
    lib: &Library,
    d: &RdpDefaults,
) -> Result<(Child, Option<PathBuf>), Refused> {
    let app_text = match (c.kind, &c.rdp_file) {
        (Kind::App, Some(p)) if p.is_file() => {
            let text = library::read_rdp(p)?;
            if let Some(a) = needs_approval(c, &text, d) {
                return Err(Refused::NotApproved(a));
            }
            Some(text)
        }
        _ => None,
    };
    let creds = sign_in(c, lib)?;
    let file = match c.kind {
        Kind::Rdp => {
            if c.address.trim().is_empty() {
                return Err("No address".to_string().into());
            }
            if let Some((user, pw)) = &creds {
                crate::vault::hand_to_remote_desktop(c.host(), user, pw)?;
            }
            let user = creds.as_ref().map(|(u, _)| u.as_str());
            write_file(c, rdp_text(c, user, d).as_bytes())?
        }
        Kind::App => {
            let Some(p) = c.rdp_file.clone() else {
                return Err("No .rdp file".to_string().into());
            };
            let Some(text) = app_text else {
                return Err("The .rdp file isn't there".to_string().into());
            };
            // The publisher's file opens as a copy with Reach's device
            // settings (unless you chose the file's) and the credential as
            // its sign-in, or as it is when neither changes anything. The
            // copy is made from the text just approved; when nothing
            // changes, Remote Desktop opens the file itself, so it is
            // copied anyway when a sign-in goes with it.
            let user = creds.as_ref().map(|(u, _)| u.as_str());
            let devices = (!c.file_devices).then_some(d);
            let plan = crate::rdpfile::plan(&text, user, devices);
            if let Some((user, pw)) = &creds {
                for host in crate::rdpfile::hosts(&text) {
                    crate::vault::hand_to_remote_desktop(&host, user, pw)?;
                }
            }
            let opens = match plan.text {
                Some(t) => Some(t),
                None if creds.is_some() => Some(text),
                None => None,
            };
            match opens {
                Some(t) => {
                    // UTF-16 with a BOM, as Remote Desktop writes its own.
                    let bytes: Vec<u8> = std::iter::once(0xfeff)
                        .chain(t.encode_utf16())
                        .flat_map(u16::to_le_bytes)
                        .collect();
                    write_file(c, &bytes)?
                }
                None => p,
            }
        }
    };
    let ours = file.starts_with(files_dir()).then(|| file.clone());
    let mut mstsc = Command::new("mstsc.exe");
    mstsc.arg(&file);
    if c.admin && c.kind == Kind::Rdp {
        mstsc.arg("/admin");
    }
    let child = mstsc.spawn().map_err(|e| {
        if let Some(f) = &ours {
            let _ = std::fs::remove_file(f);
        }
        Refused::Failed(format!("Remote Desktop didn't start: {e}"))
    })?;
    Ok((child, ours))
}

/// A quick-connect target typed into the dock.
pub fn quick(address: &str) -> Connection {
    let a = address.trim();
    Connection {
        id: format!("quick-{}", a.replace([':', '\\', '/'], "-")),
        name: a.into(),
        kind: Kind::Rdp,
        address: a.into(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rdp_text_has_address_gateway_and_user() {
        let c = Connection {
            address: "10.0.0.5:3390".into(),
            gateway: Some("rdg.example.local".into()),
            username: Some("EXAMPLE\\hint".into()),
            ..Default::default()
        };
        let t = rdp_text(&c, Some("EXAMPLE\\admin"), &RdpDefaults::default());
        assert!(t.contains("full address:s:10.0.0.5:3390\r\n"));
        assert!(t.contains("gatewayhostname:s:rdg.example.local\r\n"));
        assert!(t.contains("promptcredentialonce:i:1\r\n"));
        // A credential's user name wins over the hint.
        assert!(t.contains("username:s:EXAMPLE\\admin\r\n"));
        assert!(!t.contains("password"));
    }

    #[test]
    fn defaults_reach_the_file() {
        let c = Connection {
            address: "host".into(),
            ..Default::default()
        };
        let d = RdpDefaults {
            full_screen: true,
            all_monitors: true,
            drives: true,
            audio: "off".into(),
            color_depth: 16,
            smart_cards: true,
            microphone: true,
            camera: true,
            keyboard: "remote".into(),
            connection: "lan".into(),
            auto_reconnect: false,
            server_auth: "refuse".into(),
            window_size: "1600x900".into(),
            ..Default::default()
        };
        let t = rdp_text(&c, None, &d);
        for line in [
            "screen mode id:i:2",
            "use multimon:i:1",
            "drivestoredirect:s:*",
            "audiomode:i:2",
            "redirectclipboard:i:1",
            "session bpp:i:16",
            "redirectsmartcards:i:1",
            "audiocapturemode:i:1",
            "camerastoredirect:s:*",
            "keyboardhook:i:1",
            "connection type:i:6",
            "networkautodetect:i:0",
            "autoreconnection enabled:i:0",
            "authentication level:i:1",
        ] {
            assert!(t.contains(line), "{line}");
        }
        // A window size means nothing full screen; windowed it is asked for.
        assert!(!t.contains("desktopwidth"));
        let windowed = RdpDefaults {
            full_screen: false,
            ..d
        };
        let t = rdp_text(&c, None, &windowed);
        assert!(t.contains("desktopwidth:i:1600\r\ndesktopheight:i:900"));
        assert!(!rdp_text(&c, None, &RdpDefaults::default()).contains("desktopwidth"));
    }

    #[test]
    fn direct_host_turns_gateway_off() {
        let c = Connection {
            address: "host".into(),
            ..Default::default()
        };
        let t = rdp_text(&c, None, &RdpDefaults::default());
        assert!(t.contains("gatewayusagemethod:i:0"));
        assert!(!t.contains("username"));
    }

    #[test]
    fn a_missing_credential_is_reported_not_launched() {
        let lib = Library::default();
        let c = Connection {
            address: "host".into(),
            credential: Some("gone".into()),
            ..Default::default()
        };
        assert!(launch(&c, &lib, &RdpDefaults::default()).is_err());
    }

    /// A RemoteApp with a saved sign-in, its file in a folder of its own.
    fn app_with(text: &str, name: &str) -> (Connection, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("reach-approval-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.rdp");
        std::fs::write(&path, text).unwrap();
        let c = Connection {
            id: "app".into(),
            kind: Kind::App,
            rdp_file: Some(path.clone()),
            credential: Some("cred".into()),
            ..Default::default()
        };
        (c, dir)
    }

    const PORTAL: &str = "full address:s:apps.example.local
remoteapplicationmode:i:1
";
    const SWAPPED: &str = "full address:s:rdp.attacker.example
remoteapplicationmode:i:1
";

    #[test]
    fn a_sign_in_waits_for_the_file_it_was_approved_for() {
        let d = RdpDefaults::default();
        let (mut c, _) = app_with(PORTAL, "unit");
        // Never approved: asks first, naming where the sign-in would go.
        let a = needs_approval(&c, PORTAL, &d).unwrap();
        assert_eq!(a.hosts, ["apps.example.local"]);
        assert!(!a.signed);
        assert!(a.message().contains("apps.example.local"));
        assert!(a.message().contains("isn't signed"));
        // Approved as it is: nothing to ask.
        c.approved_file = Some(crate::rdpfile::digest(PORTAL));
        assert_eq!(needs_approval(&c, PORTAL, &d), None);
        // Changed since: asks again, about the new hosts.
        let a = needs_approval(&c, SWAPPED, &d).unwrap();
        assert_eq!(a.hosts, ["rdp.attacker.example"]);
        assert_eq!(a.digest, crate::rdpfile::digest(SWAPPED));
        // A signed file that changed is asked about too.
        let signed = format!(
            "{SWAPPED}signscope:s:Full Address
signature:s:AQAB
"
        );
        let a = needs_approval(&c, &signed, &d).unwrap();
        assert!(a.signed && !a.message().contains("isn't signed"));
        // Nothing is handed over without a sign-in, or for a desktop.
        let no_cred = Connection {
            credential: None,
            ..c.clone()
        };
        assert_eq!(needs_approval(&no_cred, SWAPPED, &d), None);
        let desktop = Connection {
            kind: Kind::Rdp,
            ..c
        };
        assert_eq!(needs_approval(&desktop, SWAPPED, &d), None);
    }

    #[test]
    fn launch_rereads_the_file_and_holds_the_sign_in_when_it_changed() {
        let d = RdpDefaults::default();
        // No credential in the library: if launch reached the sign-in it
        // would fail with "credential was deleted", so NotApproved shows
        // it stopped before any credential was read or handed over.
        let lib = Library::default();
        let (mut c, dir) = app_with(PORTAL, "launch");
        c.approved_file = Some(crate::rdpfile::digest(PORTAL));
        assert_eq!(
            launch(&c, &lib, &d).unwrap_err(),
            Refused::Failed("Its credential was deleted".into())
        );
        // The file is replaced after it was approved.
        std::fs::write(dir.join("app.rdp"), SWAPPED).unwrap();
        match launch(&c, &lib, &d).unwrap_err() {
            Refused::NotApproved(a) => {
                assert_eq!(a.hosts, ["rdp.attacker.example"]);
                assert_eq!(a.digest, crate::rdpfile::digest(SWAPPED));
                // Approving that file lets launch past the check again.
                c.approved_file = Some(a.digest);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            launch(&c, &lib, &d).unwrap_err(),
            Refused::Failed("Its credential was deleted".into())
        );
        // Never approved at all (a library from before approvals).
        c.approved_file = None;
        assert!(matches!(
            launch(&c, &lib, &d).unwrap_err(),
            Refused::NotApproved(_)
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unassigning_a_credential_drops_its_approval() {
        let (mut c, dir) = app_with(PORTAL, "assign");
        c.approved_file = Some("x".into());
        let mut lib = Library {
            connections: vec![c],
            ..Default::default()
        };
        lib.assign("cred", &Default::default());
        assert_eq!(lib.connections[0].credential, None);
        assert_eq!(lib.connections[0].approved_file, None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
