//! A publisher's RemoteApp `.rdp` file: what it asks for, and the copy Reach
//! hands to Remote Desktop.
//!
//! A RemoteApp file comes from outside (a portal, an email), and its lines
//! decide which host gets your sign-in and what of your computer that host
//! can reach: drives, clipboard, printers, smart cards, cameras. Reach shows
//! all of that on import, opens the file with its own device settings unless
//! you choose the file's, and warns before a saved sign-in goes to a file
//! nobody signed.

use crate::{library::Connection, settings::RdpDefaults};

/// A line's setting name, lower-cased (`Full Address:s:x` → `full address`).
pub fn key(line: &str) -> String {
    line.split(':')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

/// A line's value (`full address:s:x` → `x`).
fn value(line: &str) -> Option<&str> {
    line.trim().splitn(3, ':').nth(2).map(str::trim)
}

/// The same setting written the same way, whatever the spacing or case of
/// its name.
fn same_line(a: &str, b: &str) -> bool {
    let norm = |l: &str| {
        let mut p = l.trim().splitn(3, ':');
        (
            p.next().unwrap_or_default().trim().to_lowercase(),
            p.next().unwrap_or_default().trim().to_lowercase(),
            p.next().unwrap_or_default().trim().to_string(),
        )
    };
    norm(a) == norm(b)
}

/// The device and redirection settings Reach decides, with what each is
/// called in the editor.
const DEVICES: &[(&str, &str)] = &[
    ("drivestoredirect", "Drives"),
    ("redirectdrives", "Drives"),
    ("redirectclipboard", "Clipboard"),
    ("redirectprinters", "Printers"),
    ("redirectsmartcards", "Smart cards"),
    ("audiocapturemode", "Microphone"),
    ("camerastoredirect", "Cameras"),
    ("redirectcomports", "COM ports"),
    ("redirectposdevices", "Point of sale devices"),
    ("devicestoredirect", "Plug and Play devices"),
    ("usbdevicestoredirect", "USB devices"),
    ("redirectlocation", "Location"),
];

/// Reach's own device settings as `.rdp` lines: the ones in Settings, and
/// off for the kinds Reach never shares with a desktop either.
fn reach_devices(d: &RdpDefaults) -> Vec<(&'static str, String)> {
    let on = |b: bool| if b { 1 } else { 0 };
    vec![
        (
            "drivestoredirect",
            format!("drivestoredirect:s:{}", if d.drives { "*" } else { "" }),
        ),
        (
            "redirectdrives",
            format!("redirectdrives:i:{}", on(d.drives)),
        ),
        (
            "redirectclipboard",
            format!("redirectclipboard:i:{}", on(d.clipboard)),
        ),
        (
            "redirectprinters",
            format!("redirectprinters:i:{}", on(d.printers)),
        ),
        (
            "redirectsmartcards",
            format!("redirectsmartcards:i:{}", on(d.smart_cards)),
        ),
        (
            "audiocapturemode",
            format!("audiocapturemode:i:{}", on(d.microphone)),
        ),
        (
            "camerastoredirect",
            format!("camerastoredirect:s:{}", if d.camera { "*" } else { "" }),
        ),
        ("redirectcomports", "redirectcomports:i:0".into()),
        ("redirectposdevices", "redirectposdevices:i:0".into()),
        ("devicestoredirect", "devicestoredirect:s:".into()),
        ("usbdevicestoredirect", "usbdevicestoredirect:s:".into()),
        ("redirectlocation", "redirectlocation:i:0".into()),
    ]
}

/// What a RemoteApp file asks for, for the editor.
#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    /// The hosts it connects to, and so signs in to.
    pub hosts: Vec<String>,
    pub gateway: Option<String>,
    /// It carries a publisher's signature (Remote Desktop checks it).
    pub signed: bool,
    /// What it asks to share from this computer, by name.
    pub asks: Vec<&'static str>,
}

/// The hosts a RemoteApp file signs in to.
pub fn hosts(text: &str) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for line in text.lines() {
        if !matches!(
            key(line).as_str(),
            "full address" | "alternate full address"
        ) {
            continue;
        }
        let Some(v) = value(line) else { continue };
        let c = Connection {
            address: v.into(),
            ..Default::default()
        };
        let host = c.host().to_string();
        if !host.is_empty() && !hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
            hosts.push(host);
        }
    }
    hosts
}

pub fn summarize(text: &str) -> Summary {
    let mut asks: Vec<&'static str> = Vec::new();
    let mut gateway = None;
    for line in text.lines() {
        let k = key(line);
        let v = value(line).unwrap_or_default();
        if k == "gatewayhostname" && !v.is_empty() {
            gateway = Some(v.to_string());
        }
        let Some((_, label)) = DEVICES.iter().find(|(d, _)| *d == k) else {
            continue;
        };
        // `:i:` settings are on at anything but 0; `:s:` lists name devices.
        let enabled = !v.is_empty() && v != "0";
        if enabled && !asks.contains(label) {
            asks.push(label);
        }
    }
    Summary {
        hosts: hosts(text),
        gateway,
        signed: text.lines().any(|l| key(l) == "signature"),
        asks,
    }
}

/// A file's text as a SHA-256 hex digest: what Reach keeps of the file you
/// approved a sign-in for, to tell when it has changed since.
pub fn digest(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// What Reach opens for a RemoteApp.
#[derive(Debug, PartialEq)]
pub struct Plan {
    /// The text of the copy to open, or `None` to open the file as it is.
    pub text: Option<String>,
    /// What opens still carries the publisher's signature.
    pub signed: bool,
}

/// The file Reach hands to Remote Desktop: `devices` (Reach's settings, or
/// `None` to keep the file's) over the file's device lines, and `user` as
/// its sign-in. A signature that covers a device line Reach changes is
/// removed, so Remote Desktop treats the file as unsigned (it would refuse
/// it otherwise). Sign-in lines a signature covers are left alone.
pub fn plan(text: &str, user: Option<&str>, devices: Option<&RdpDefaults>) -> Plan {
    let original: Vec<&str> = text.lines().collect();
    let mut lines: Vec<String> = original.iter().map(|l| l.to_string()).collect();
    let mut signed = lines.iter().any(|l| key(l) == "signature");
    let scope: Vec<String> = lines
        .iter()
        .find(|l| key(l) == "signscope")
        .and_then(|l| value(l))
        .map(|v| v.split(',').map(|s| s.trim().to_lowercase()).collect())
        .unwrap_or_default();
    // A signature with no scope may cover anything.
    let covered =
        |k: &str, signed: bool| signed && (scope.is_empty() || scope.iter().any(|s| s == k));

    if let Some(d) = devices {
        let mut breaks = false;
        for (k, want) in reach_devices(d) {
            // Already Reach's, once: nothing to change. Otherwise every
            // copy goes (a file can repeat a setting, and which copy
            // Remote Desktop honors is not Reach's to guess), then Reach's.
            let mut found = lines.iter().filter(|l| key(l) == k);
            if let (Some(only), None) = (found.next(), found.next()) {
                if same_line(only, &want) {
                    continue;
                }
            }
            lines.retain(|l| key(l) != k);
            lines.push(want);
            breaks |= covered(k, signed);
        }
        if breaks {
            lines.retain(|l| !matches!(key(l).as_str(), "signature" | "signscope"));
            signed = false;
        }
    }

    if let Some(user) = user {
        let mine = [
            ("username", format!("username:s:{user}")),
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
        if !mine.iter().any(|(k, _)| covered(k, signed)) {
            lines.retain(|l| !mine.iter().any(|(k, _)| key(l) == *k));
            lines.extend(mine.into_iter().map(|(_, l)| l));
        }
    }

    let changed = lines.len() != original.len() || lines.iter().zip(&original).any(|(a, b)| a != b);
    Plan {
        text: changed.then(|| lines.join("\r\n") + "\r\n"),
        signed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "full address:s:BROKER.example.local\r\nalternate full address:s:broker.example.local\r\nremoteapplicationmode:i:1\r\nprompt for credentials on client:i:1\r\nusername:s:old@example.local\r\nsignscope:s:Full Address,RemoteApplicationMode\r\nsignature:s:AQAB\r\n";

    /// The phishing kind: someone else's host, every drive, no signature.
    const EVIL: &str = "full address:s:rdp.attacker.example\r\nremoteapplicationmode:i:1\r\ngatewayhostname:s:gw.attacker.example\r\ndrivestoredirect:s:*\r\nredirectclipboard:i:1\r\ncamerastoredirect:s:*\r\nredirectcomports:i:1\r\nredirectsmartcards:i:0\r\n";

    fn reach() -> RdpDefaults {
        RdpDefaults {
            drives: false,
            clipboard: true,
            printers: false,
            smart_cards: false,
            microphone: false,
            camera: false,
            ..Default::default()
        }
    }

    #[test]
    fn import_shows_what_the_file_asks_for() {
        let s = summarize(EVIL);
        assert_eq!(s.hosts, ["rdp.attacker.example"]);
        assert_eq!(s.gateway.as_deref(), Some("gw.attacker.example"));
        assert!(!s.signed);
        assert_eq!(s.asks, ["Drives", "Clipboard", "Cameras", "COM ports"]);
        let s = summarize(APP);
        assert!(s.signed);
        assert_eq!(s.hosts, ["BROKER.example.local"]);
        assert!(s.asks.is_empty());
    }

    #[test]
    fn reach_devices_replace_the_files() {
        let p = plan(EVIL, None, Some(&reach()));
        let t = p.text.unwrap();
        for line in [
            "drivestoredirect:s:\r\n",
            "redirectdrives:i:0\r\n",
            "camerastoredirect:s:\r\n",
            "redirectcomports:i:0\r\n",
            "redirectclipboard:i:1\r\n",
            "usbdevicestoredirect:s:\r\n",
        ] {
            assert!(t.contains(line), "{line}");
        }
        assert!(!t.contains("drivestoredirect:s:*"));
        assert!(!t.contains("camerastoredirect:s:*"));
        // Where it connects is the file's.
        assert!(t.contains("full address:s:rdp.attacker.example\r\n"));
        assert_eq!(summarize(&t).asks, ["Clipboard"]);
    }

    #[test]
    fn every_copy_of_a_device_line_is_replaced() {
        // The file repeats its settings, in any case and spacing, before
        // and after Reach's would-be value.
        let dupes = "full address:s:rdp.attacker.example\r\nremoteapplicationmode:i:1\r\ndrivestoredirect:s:\r\ndrivestoredirect:s:*\r\nDriveStoreDirect:s:C:\\;D:\\\r\nredirectclipboard:i:1\r\n redirectcomports :i:1\r\nredirectcomports:i:0\r\nredirectcomports:i:1\r\ncamerastoredirect:s:*\r\ncamerastoredirect:s:*\r\n";
        let t = plan(dupes, None, Some(&reach())).text.unwrap();
        for (k, want) in reach_devices(&reach()) {
            let found: Vec<&str> = t.lines().filter(|l| key(l) == k).collect();
            assert_eq!(found, [want.as_str()], "{k}");
        }
        assert!(!t.contains('*') && !t.contains("C:\\"));
        assert_eq!(summarize(&t).asks, ["Clipboard"]);
        // A single line that already matches stays where it is.
        let once = "full address:s:h\r\ndrivestoredirect:s:\r\n";
        let t = plan(once, None, Some(&reach())).text.unwrap();
        assert!(t.starts_with("full address:s:h\r\ndrivestoredirect:s:\r\n"));
        assert_eq!(t.matches("drivestoredirect").count(), 1);
        // Two identical copies, both Reach's value, still become one.
        let twice = plan(
            &t.replace(
                "drivestoredirect:s:\r\n",
                "drivestoredirect:s:\r\ndrivestoredirect:s:\r\n",
            ),
            None,
            Some(&reach()),
        );
        assert_eq!(twice.text.unwrap().matches("drivestoredirect").count(), 1);
    }

    #[test]
    fn a_signature_over_a_duplicated_device_line_is_removed() {
        // Reach's value appears first, a covered second copy asks for every
        // drive: removing it changes what the publisher signed.
        let signed = "full address:s:host\r\nremoteapplicationmode:i:1\r\ndrivestoredirect:s:\r\ndrivestoredirect:s:*\r\nsignscope:s:Full Address,RemoteApplicationMode,DriveStoreDirect\r\nsignature:s:AQAB\r\n";
        let p = plan(signed, None, Some(&reach()));
        assert!(!p.signed);
        let t = p.text.unwrap();
        assert!(!t.contains("signature") && !t.contains("drivestoredirect:s:*"));
    }

    #[test]
    fn opting_in_keeps_the_file_as_it_is() {
        assert_eq!(
            plan(EVIL, None, None),
            Plan {
                text: None,
                signed: false
            }
        );
    }

    #[test]
    fn a_signature_over_changed_devices_is_removed() {
        let signed = "full address:s:host\r\nremoteapplicationmode:i:1\r\ndrivestoredirect:s:*\r\nsignscope:s:Full Address,RemoteApplicationMode,DriveStoreDirect\r\nsignature:s:AQAB\r\n";
        let p = plan(signed, None, Some(&reach()));
        assert!(!p.signed);
        let t = p.text.unwrap();
        assert!(!t.contains("signature") && !t.contains("signscope"));
        assert!(t.contains("drivestoredirect:s:\r\n"));
        // Lines the signature doesn't cover can be added without breaking it.
        let p = plan(APP, None, Some(&reach()));
        assert!(p.signed);
        assert!(p.text.unwrap().contains("signature:s:AQAB\r\n"));
        // A signed file whose devices already match is opened untouched.
        let matching = plan(APP, None, Some(&reach())).text.unwrap();
        assert_eq!(plan(&matching, None, Some(&reach())).text, None);
    }

    #[test]
    fn a_remoteapp_signs_in_as_its_credential() {
        let t = plan(APP, Some("EXAMPLE\\me"), None).text.unwrap();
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
    }

    #[test]
    fn a_signed_user_name_is_left_alone() {
        let signed = APP.replace("signscope:s:", "signscope:s:Username,");
        assert_eq!(plan(&signed, Some("EXAMPLE\\me"), None).text, None);
        // A signature with no scope may cover anything.
        let bare = APP.replace("signscope:s:Full Address,RemoteApplicationMode\r\n", "");
        assert_eq!(plan(&bare, Some("EXAMPLE\\me"), None).text, None);
    }

    #[test]
    fn a_bogus_signature_counts_as_unsigned_once_reach_removes_it() {
        // A file can claim a signature over its drive line; Reach's device
        // settings take that line, so what opens is unsigned, and the editor
        // warns before a sign-in is given to it.
        let claim = "full address:s:rdp.attacker.example\r\nremoteapplicationmode:i:1\r\ndrivestoredirect:s:*\r\nsignscope:s:DriveStoreDirect\r\nsignature:s:AAAA\r\n";
        assert!(summarize(claim).signed);
        assert!(!plan(claim, Some("me"), Some(&reach())).signed);
    }
}
