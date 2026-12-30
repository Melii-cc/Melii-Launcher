//! The launcher's own icon: on its window, in the taskbar and on its shortcuts.

use crate::CREATE_NO_WINDOW;
use std::{
    env, io,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::Path,
    process::Command,
    ptr::null_mut,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ICON_BIG, ICON_SMALL, PrivateExtractIconsW, SendMessageW, WM_SETICON,
};

/// Wraps a 256 pixel PNG as an .ico file.
pub fn ico(png: &[u8]) -> Vec<u8> {
    // One image; a size of 0 means 256.
    let mut file = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
    file.extend((png.len() as u32).to_le_bytes());
    file.extend(22u32.to_le_bytes());
    file.extend(png);
    file
}

/// Shows the icon from an .ico or .exe file on a window and its taskbar button.
pub fn set_on_window(window: isize, source: &Path) {
    let wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    for (which, size) in [(ICON_SMALL, 32), (ICON_BIG, 64)] {
        // SAFETY: `wide` is null-terminated and outlives the call, `icon` is a live local, and
        // the window keeps using the icon, so it is never destroyed.
        unsafe {
            let mut icon = null_mut();
            let found = PrivateExtractIconsW(wide.as_ptr(), 0, size, size, &mut icon, null_mut(), 1, 0);
            if found == 1 && !icon.is_null() {
                SendMessageW(window as _, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

/// Where Windows keeps the user's shortcuts: Start menu, desktop and taskbar.
const PLACES: &str = r#"$p = [Environment]::GetFolderPath('Programs')
$folders = $p, "$p\Melii Launcher", [Environment]::GetFolderPath('Desktop'),
  "$env:APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar""#;

const UPDATE: &str = r#"
$shell = New-Object -ComObject WScript.Shell
foreach ($file in Get-ChildItem -LiteralPath $folders -Filter *.lnk -ErrorAction SilentlyContinue) {
  $link = $shell.CreateShortcut($file.FullName)
  if ($link.TargetPath -eq $env:LAUNCHER_EXE -and $link.IconLocation -ne $env:LAUNCHER_ICON) {
    $link.IconLocation = $env:LAUNCHER_ICON
    $link.Save()
  }
}"#;

fn update_shortcuts(places: &str, exe: &Path, icon: &Path) -> io::Result<()> {
    let mut location = icon.as_os_str().to_owned();
    location.push(",0");
    Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("{places}{UPDATE}")])
        .env("LAUNCHER_EXE", exe)
        .env("LAUNCHER_ICON", location)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(drop)
}

/// Puts the icon on every shortcut that starts this launcher. Others are left alone.
pub fn set_on_shortcuts(icon: Option<&Path>) -> io::Result<()> {
    let exe = env::current_exe()?;
    update_shortcuts(PLACES, &exe, icon.unwrap_or(&exe))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn changes_only_our_own_shortcuts() {
        let dir = env::temp_dir().join(format!("launcher-icons-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let run = |script: &str| {
            let output = Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", script])
                .env("DIR", &dir)
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };
        run(r#"$s = New-Object -ComObject WScript.Shell
            foreach ($n in 'cmd', 'notepad') {
              $l = $s.CreateShortcut("$env:DIR\$n.lnk"); $l.TargetPath = "C:\Windows\System32\$n.exe"; $l.Save()
            }"#);
        let places = format!("$folders = @('{}')", dir.display());
        update_shortcuts(&places, Path::new(r"C:\Windows\System32\cmd.exe"), &dir.join("my icon.ico")).unwrap();
        let icons = run(r#"$s = New-Object -ComObject WScript.Shell
            'cmd', 'notepad' | ForEach-Object { $s.CreateShortcut("$env:DIR\$_.lnk").IconLocation }"#);
        let icons: Vec<&str> = icons.lines().map(str::trim).collect();
        assert_eq!(icons, [format!("{},0", dir.join("my icon.ico").display()).as_str(), ",0"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn wraps_a_png_as_an_icon() {
        let file = ico(b"PNG!");
        assert_eq!((file.len(), &file[14..18], &file[22..]), (26, &[4, 0, 0, 0][..], &b"PNG!"[..]));
    }
}
