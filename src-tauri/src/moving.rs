//! Up to version 0.9 this was called Game Launcher. Its games and settings move to the folders
//! of the new name the first time this version runs.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

const OLD: &str = "com.gamelauncher.desktop";
const NEW: &str = "com.meliilauncher.desktop";

/// The launcher's folder in `parent`. While the old one couldn't be moved, it stays in use.
pub fn current(parent: &Path) -> PathBuf {
    let (old, new) = (parent.join(OLD), parent.join(NEW));
    if !new.exists() && old.exists() { old } else { new }
}

fn move_folder(parent: &Path) -> io::Result<()> {
    let (old, new) = (parent.join(OLD), parent.join(NEW));
    if new.exists() || !old.exists() {
        return Ok(());
    }
    // The old launcher may still be closing.
    for _ in 0..20 {
        if fs::rename(&old, &new).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(150));
    }
    let library = new.join("library.json");
    if library.is_file() {
        // Pictures and unpacked games are listed with their full paths.
        let json = |path: &Path| path.display().to_string().replace('\\', "\\\\") + "\\\\";
        let text = fs::read_to_string(&library)?.replace(&json(&old), &json(&new));
        let part = library.with_extension("json.new");
        fs::write(&part, text)?;
        fs::rename(part, library)?;
    }
    Ok(())
}

pub fn from_old_name() {
    if env::var_os("MELII_LAUNCHER_DATA").is_some() {
        return;
    }
    // Games and pictures are in the first folder, the page's own settings in the second.
    for name in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(parent) = env::var_os(name) {
            let _ = move_folder(Path::new(&parent));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_over_the_old_folder_once() {
        let root = env::temp_dir().join(format!("launcher-moving-{}", std::process::id()));
        let (old, new) = (root.join(OLD), root.join(NEW));
        assert_eq!(current(&root), new);
        fs::create_dir_all(&old).unwrap();
        assert_eq!(current(&root), old);
        let paths = |dir: &Path| serde_json::json!([dir.join("images/a.png"), "C:\\Games\\x.exe"]).to_string();
        fs::write(old.join("library.json"), paths(&old)).unwrap();
        move_folder(&root).unwrap();
        assert!(!old.exists() && current(&root) == new);
        assert_eq!(fs::read_to_string(new.join("library.json")).unwrap(), paths(&new));
        // A later old folder never replaces the new one
        fs::create_dir_all(&old).unwrap();
        move_folder(&root).unwrap();
        assert_eq!(fs::read_to_string(new.join("library.json")).unwrap(), paths(&new));
        fs::remove_dir_all(root).unwrap();
    }
}
