//! Optional launch at sign-in, scoped to this executable and the current user.
use std::{
    io,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::{
    w,
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS},
        System::Registry::*,
    },
};

const RUN: *const u16 = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: *const u16 = w!("LentaClip");
const MAX_COMMAND: usize = 260;

fn command(path: &Path) -> io::Result<Vec<u16>> {
    let mut value = vec![b'"' as u16];
    value.extend(path.as_os_str().encode_wide());
    if !path.is_absolute()
        || path.file_name().is_none()
        || value[1..].iter().any(|c| matches!(*c, 0 | 10 | 13 | 34))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    value.extend("\" --background".encode_utf16());
    if value.len() > MAX_COMMAND {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Слишком длинный путь для автозапуска",
        ));
    }
    value.push(0);
    Ok(value)
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn run_key(write: bool, create: bool) -> io::Result<Option<Key>> {
    let access = KEY_QUERY_VALUE | if write { KEY_SET_VALUE } else { 0 };
    let mut key = null_mut();
    let code = unsafe {
        if create {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                RUN,
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                access,
                null(),
                &mut key,
                null_mut(),
            )
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, RUN, 0, access, &mut key)
        }
    };
    match code {
        ERROR_SUCCESS => Ok(Some(Key(key))),
        ERROR_FILE_NOT_FOUND if !create => Ok(None),
        _ => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

fn conflict() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Имя LentaClip в автозапуске уже занято",
    )
}

// Refuse a different path, extra switches, other registry types or malformed data.
// Matching the exact stored bytes avoids executing or expanding registry strings.
fn matches_command(kind: u32, bytes: u32, value: &[u16], expected: &[u16]) -> bool {
    kind == REG_SZ && bytes as usize == expected.len() * 2 && value == expected
}

fn registered(key: &Key, expected: &[u16]) -> io::Result<bool> {
    let mut value = [0u16; MAX_COMMAND + 1];
    let mut bytes = std::mem::size_of_val(&value) as u32;
    let mut kind = 0;
    let code = unsafe {
        RegQueryValueExW(
            key.0,
            NAME,
            null(),
            &mut kind,
            value.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match code {
        ERROR_FILE_NOT_FOUND => Ok(false),
        ERROR_SUCCESS if matches_command(kind, bytes, &value[..expected.len()], expected) => {
            Ok(true)
        }
        ERROR_SUCCESS | ERROR_MORE_DATA => Err(conflict()),
        _ => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

pub fn enabled() -> bool {
    let Ok(Some(key)) = run_key(false, false) else {
        return false;
    };
    let Ok(cmd) = std::env::current_exe().and_then(|p| command(&p)) else {
        return false;
    };
    registered(&key, &cmd).unwrap_or(false)
}

pub fn set(on: bool) -> io::Result<()> {
    let cmd = command(&std::env::current_exe()?)?;
    let Some(key) = run_key(true, on)? else {
        return Ok(());
    };
    if registered(&key, &cmd)? == on {
        return Ok(());
    }
    let status = unsafe {
        if on {
            RegSetValueExW(
                key.0,
                NAME,
                0,
                REG_SZ,
                cmd.as_ptr().cast(),
                (cmd.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key.0, NAME)
        }
    };
    if status == ERROR_SUCCESS || (!on && status == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_unicode_executable_and_terminates_command() {
        let path = r"C:\Мои программы\Лента 🦀\LentaClip.exe";
        let actual = command(Path::new(path)).unwrap();
        assert_eq!(
            String::from_utf16(&actual).unwrap(),
            format!("\"{path}\" --background\0")
        );
    }

    #[test]
    fn rejects_malformed_and_oversized_paths() {
        for path in [
            "LentaClip.exe",
            "C:\\a\"b.exe",
            "C:\\a\0b.exe",
            "C:\\a\nb.exe",
        ] {
            assert!(command(Path::new(path)).is_err());
        }
        let long = format!(r"C:\{}\LentaClip.exe", "а".repeat(MAX_COMMAND));
        assert!(command(Path::new(&long)).is_err());
    }

    #[test]
    fn unrelated_startup_entries_are_guarded() {
        let ours = command(Path::new(r"C:\One\LentaClip.exe")).unwrap();
        let other = command(Path::new(r"C:\Two\LentaClip.exe")).unwrap();
        let len = (ours.len() * 2) as u32;
        assert!(matches_command(REG_SZ, len, &ours, &ours));
        assert!(!matches_command(REG_SZ, len, &other, &ours));
        assert!(!matches_command(REG_EXPAND_SZ, len, &ours, &ours));
        assert!(!matches_command(REG_SZ, len - 1, &ours, &ours));
        assert!(!matches_command(REG_SZ, len + 2, &ours, &ours));
    }
}
