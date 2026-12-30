//! Starting with Windows, through the user's own Run key. The uninstaller removes this entry.

use std::{env, io};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Melii Launcher";

fn command() -> io::Result<String> {
    Ok(format!("\"{}\"", env::current_exe()?.display()))
}

pub fn enabled() -> bool {
    let entry = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<String, _>(NAME));
    matches!((entry, command()), (Ok(entry), Ok(command)) if entry.eq_ignore_ascii_case(&command))
}

pub fn set(enabled: bool) -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    if enabled {
        return key.set_value(NAME, &command()?);
    }
    match key.delete_value(NAME) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
