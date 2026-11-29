//! Credential passwords, kept in Windows Credential Manager and never in
//! Reach's files, the way Orbit keeps host passwords.
//!
//! A credential's password is stored once, under Reach's own name. When a
//! connection that uses it launches, Reach hands it to Remote Desktop as a
//! generic `TERMSRV/<host>` entry, kept only for this Windows session. Generic,
//! because Credential Guard (on by default on domain PCs) won't let Remote
//! Desktop send a saved domain password: the sign-in fails and Windows asks.

const SERVICE: &str = "dev.loserlabs.Reach";

fn entry(credential_id: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, &format!("credential:{credential_id}"))
}

/// Whether a password is saved for the credential.
pub fn has(credential_id: &str) -> bool {
    entry(credential_id).and_then(|e| e.get_password()).is_ok()
}

pub fn get(credential_id: &str) -> Option<String> {
    entry(credential_id).ok()?.get_password().ok()
}

pub fn set(credential_id: &str, password: &str) -> Result<(), String> {
    entry(credential_id)
        .and_then(|e| e.set_password(password))
        .map_err(|e| format!("Couldn't save the password: {e}"))
}

pub fn forget(credential_id: &str) {
    if let Ok(e) = entry(credential_id) {
        let _ = e.delete_credential();
    }
}

/// Give Remote Desktop the sign-in for `host` for this Windows session.
#[cfg(windows)]
pub fn hand_to_remote_desktop(host: &str, username: &str, password: &str) -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_SESSION, CRED_TYPE_GENERIC,
    };
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let mut target = wide(&format!("TERMSRV/{host}"));
    // An entry the user already keeps for this host is brought up to date,
    // and lasts as long as it did.
    let mut persist = CRED_PERSIST_SESSION;
    unsafe {
        let mut kept: *mut CREDENTIALW = std::ptr::null_mut();
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut kept) != 0 {
            persist = (*kept).Persist;
            CredFree(kept.cast());
        }
    }
    let mut user = wide(username);
    // The secret is the UTF-16 password without its terminator.
    let mut blob: Vec<u8> = password
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
    cred.Type = CRED_TYPE_GENERIC;
    cred.TargetName = target.as_mut_ptr();
    cred.UserName = user.as_mut_ptr();
    cred.CredentialBlobSize = blob.len() as u32;
    cred.CredentialBlob = blob.as_mut_ptr();
    cred.Persist = persist;
    let ok = unsafe { CredWriteW(&cred, 0) } != 0;
    // Don't leave the password lying in memory longer than needed.
    blob.iter_mut().for_each(|b| *b = 0);
    if ok {
        Ok(())
    } else {
        Err(format!(
            "Windows refused the sign-in for {host}: {}",
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(not(windows))]
pub fn hand_to_remote_desktop(_: &str, _: &str, _: &str) -> Result<(), String> {
    Err("Remote Desktop credentials are Windows only".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_PERSIST_SESSION, CRED_TYPE_GENERIC,
    };

    /// The generic entry Remote Desktop would find: user, password, lifetime.
    fn read(host: &str) -> Option<(String, String, u32)> {
        let t: Vec<u16> = format!("TERMSRV/{host}\0").encode_utf16().collect();
        unsafe {
            let mut c: *mut CREDENTIALW = std::ptr::null_mut();
            if CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut c) == 0 {
                return None;
            }
            let n = (0..).take_while(|&i| *(*c).UserName.add(i) != 0).count();
            let user = String::from_utf16_lossy(std::slice::from_raw_parts((*c).UserName, n));
            let blob =
                std::slice::from_raw_parts((*c).CredentialBlob, (*c).CredentialBlobSize as usize);
            let units: Vec<u16> = blob
                .chunks(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            let got = (user, String::from_utf16_lossy(&units), (*c).Persist);
            CredFree(c.cast());
            Some(got)
        }
    }

    fn delete(host: &str) {
        let t: Vec<u16> = format!("TERMSRV/{host}\0").encode_utf16().collect();
        unsafe { CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) };
    }

    #[test]
    fn remote_desktop_gets_a_generic_session_entry() {
        let host = format!("reach-test-{}.invalid", std::process::id());
        hand_to_remote_desktop(&host, "EXAMPLE\\user", "fixture").unwrap();
        let got = read(&host);
        // Handing it over again replaces what was there.
        hand_to_remote_desktop(&host, "EXAMPLE\\other", "changed").unwrap();
        let again = read(&host);
        delete(&host);
        assert_eq!(
            got,
            Some((
                "EXAMPLE\\user".into(),
                "fixture".into(),
                CRED_PERSIST_SESSION
            ))
        );
        assert_eq!(
            again,
            Some((
                "EXAMPLE\\other".into(),
                "changed".into(),
                CRED_PERSIST_SESSION
            ))
        );
    }

    #[test]
    fn an_entry_already_kept_keeps_its_lifetime() {
        let host = format!("reach-kept-{}.invalid", std::process::id());
        let mut target: Vec<u16> = format!("TERMSRV/{host}\0").encode_utf16().collect();
        let mut user: Vec<u16> = "EXAMPLE\\user\0".encode_utf16().collect();
        let mut blob = *b"o\0l\0d\0";
        unsafe {
            let mut c: CREDENTIALW = std::mem::zeroed();
            c.Type = CRED_TYPE_GENERIC;
            c.TargetName = target.as_mut_ptr();
            c.UserName = user.as_mut_ptr();
            c.CredentialBlob = blob.as_mut_ptr();
            c.CredentialBlobSize = blob.len() as u32;
            c.Persist = CRED_PERSIST_LOCAL_MACHINE;
            assert_ne!(CredWriteW(&c, 0), 0);
        }
        hand_to_remote_desktop(&host, "EXAMPLE\\user", "new").unwrap();
        let got = read(&host);
        delete(&host);
        assert_eq!(
            got,
            Some((
                "EXAMPLE\\user".into(),
                "new".into(),
                CRED_PERSIST_LOCAL_MACHINE
            ))
        );
    }
}
