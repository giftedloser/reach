//! Start with Windows: Reach's entry under the signed-in user's Run key,
//! the same value the installer's "Start Reach when you sign in" writes.

use windows_sys::Win32::{
    Foundation::ERROR_SUCCESS,
    System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    },
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Reach";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Whether Reach starts when you sign in.
pub fn enabled() -> bool {
    let (key, name) = (wide(RUN), wide(NAME));
    let mut size = 0u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    r == ERROR_SUCCESS
}

/// Turn starting with Windows on (this copy of Reach) or off.
pub fn set(on: bool) -> Result<(), String> {
    let (key, name) = (wide(RUN), wide(NAME));
    let r = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let value = wide(&format!("\"{}\"", exe.display()));
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr() as *const _,
                (value.len() * 2) as u32,
            )
        }
    } else {
        let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
        // Already off is fine.
        if r == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND {
            ERROR_SUCCESS
        } else {
            r
        }
    };
    if r == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "Windows refused the change: {}",
            std::io::Error::from_raw_os_error(r as i32)
        ))
    }
}
