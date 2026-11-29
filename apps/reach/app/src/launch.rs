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

/// A publisher's RemoteApp file with `username` as its sign-in. The file's own
/// user name would otherwise beat the credential's, and some ask for a
/// password every time. `None` when its signature covers those lines.
fn app_text(text: &str, username: &str) -> Option<String> {
    let mine = [
        ("username", format!("username:s:{username}")),
        ("domain", "domain:s:".to_string()),
        (
            "prompt for credentials",
            "prompt for credentials:i:0".to_string(),
        ),
        (
            "prompt for credentials on client",
            "prompt for credentials on client:i:0".to_string(),
        ),
    ];
    let key = |line: &str| {
        line.split(':')
            .next()
            .unwrap_or_default()
            .trim()
            .to_lowercase()
    };
    let signed: Vec<String> = text
        .lines()
        .find(|l| key(l) == "signscope")
        .and_then(|l| l.splitn(3, ':').nth(2))
        .map(|v| v.split(',').map(|s| s.trim().to_lowercase()).collect())
        .unwrap_or_default();
    let is_signed = text.lines().any(|l| key(l) == "signature");
    if is_signed && (signed.is_empty() || mine.iter().any(|(k, _)| signed.iter().any(|s| s == k))) {
        return None;
    }
    let mut lines: Vec<&str> = text
        .lines()
        .filter(|l| !mine.iter().any(|(k, _)| key(l) == *k))
        .collect();
    lines.extend(mine.iter().map(|(_, l)| l.as_str()));
    Some(lines.join("\r\n") + "\r\n")
}

/// The hosts a RemoteApp file signs in to.
fn app_hosts(text: &str) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut parts = line.trim().splitn(3, ':');
        let (Some(k), Some(_), Some(v)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if !matches!(
            k.trim().to_lowercase().as_str(),
            "full address" | "alternate full address"
        ) {
            continue;
        }
        let c = Connection {
            address: v.trim().into(),
            ..Default::default()
        };
        let host = c.host().to_string();
        if !host.is_empty() && !hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
            hosts.push(host);
        }
    }
    hosts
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

/// Start Remote Desktop Connection for `c`. Returns the process and the
/// connection file Reach wrote, if it wrote one (to remove when it ends).
pub fn launch(
    c: &Connection,
    lib: &Library,
    d: &RdpDefaults,
) -> Result<(Child, Option<PathBuf>), String> {
    let creds = sign_in(c, lib)?;
    let file = match c.kind {
        Kind::Rdp => {
            if c.address.trim().is_empty() {
                return Err("No address".into());
            }
            if let Some((user, pw)) = &creds {
                crate::vault::hand_to_remote_desktop(c.host(), user, pw)?;
            }
            let user = creds.as_ref().map(|(u, _)| u.as_str());
            write_file(c, rdp_text(c, user, d).as_bytes())?
        }
        Kind::App => {
            let Some(p) = c.rdp_file.clone() else {
                return Err("No .rdp file".into());
            };
            if !p.is_file() {
                return Err("The .rdp file isn't there".into());
            }
            // The publisher's file is opened as it is, or with a credential
            // as a copy that differs only in who signs in.
            match &creds {
                Some((user, pw)) => {
                    let text = library::read_rdp(&p)?;
                    for host in app_hosts(&text) {
                        crate::vault::hand_to_remote_desktop(&host, user, pw)?;
                    }
                    match app_text(&text, user) {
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
        format!("Remote Desktop didn't start: {e}")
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

    const APP: &str = "full address:s:BROKER.example.local\r\nalternate full address:s:broker.example.local\r\nremoteapplicationmode:i:1\r\nprompt for credentials on client:i:1\r\nusername:s:old@example.local\r\nsignscope:s:Full Address,RemoteApplicationMode\r\nsignature:s:AQAB\r\n";

    #[test]
    fn a_remoteapp_signs_in_as_its_credential() {
        let t = app_text(APP, "EXAMPLE\\me").unwrap();
        assert!(t.contains("username:s:EXAMPLE\\me\r\n"));
        assert!(!t.contains("old@example.local"));
        assert!(t.contains("prompt for credentials on client:i:0\r\n"));
        assert!(!t.contains("prompt for credentials on client:i:1"));
        // What the publisher signed is untouched.
        for line in [
            "full address:s:BROKER.example.local\r\n",
            "remoteapplicationmode:i:1\r\n",
            "signature:s:AQAB\r\n",
        ] {
            assert!(t.contains(line), "{line}");
        }
        assert_eq!(app_hosts(APP), ["BROKER.example.local"]);
    }

    #[test]
    fn a_signed_user_name_is_left_alone() {
        let signed = APP.replace("signscope:s:", "signscope:s:Username,");
        assert_eq!(app_text(&signed, "EXAMPLE\\me"), None);
        // A signature with no scope may cover anything.
        let bare = APP.replace("signscope:s:Full Address,RemoteApplicationMode\r\n", "");
        assert_eq!(app_text(&bare, "EXAMPLE\\me"), None);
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
}
