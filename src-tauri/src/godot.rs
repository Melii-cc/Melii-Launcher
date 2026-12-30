//! Everything that knows about Godot: finding the editor and reading projects.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// Reads one string setting out of a project's `project.godot`.
pub fn project_setting(project: &Path, key: &str) -> Option<String> {
    parse_setting(&fs::read_to_string(project.join("project.godot")).ok()?, key)
}

fn parse_setting(text: &str, key: &str) -> Option<String> {
    let value = text.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='))?;
    let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
    Some(value.replace("\\\"", "\"").replace("\\\\", "\\"))
}

pub fn project_icon(project: &Path) -> Option<PathBuf> {
    // Newer projects may store a uid:// here; the usual file names cover those.
    let configured = project_setting(project, "config/icon")
        .and_then(|icon| icon.strip_prefix("res://").map(|relative| project.join(relative)));
    configured
        .into_iter()
        .chain(["icon.svg", "icon.png", "icon.webp"].map(|name| project.join(name)))
        .find(|path| path.is_file())
}

/// The project's own boot splash image, if it set one.
pub fn splash(project: &Path) -> Option<PathBuf> {
    let image = project_setting(project, "boot_splash/image")?;
    Some(project.join(image.strip_prefix("res://")?))
}

/// Projects listed in Godot's own project manager.
pub fn known_projects() -> Vec<PathBuf> {
    let Some(config) = env::var_os("APPDATA") else { return vec![] };
    let file = Path::new(&config).join("Godot").join("projects.cfg");
    let text = fs::read_to_string(file).unwrap_or_default();
    text.lines()
        .filter_map(|line| line.trim().strip_prefix('[')?.strip_suffix(']'))
        .map(|path| PathBuf::from(path.replace('/', "\\")))
        .filter(|path| path.join("project.godot").is_file())
        .collect()
}

pub fn find_editor() -> Option<PathBuf> {
    for name in ["GODOT_PATH", "GODOT"] {
        if let Some(path) = env::var_os(name).map(PathBuf::from).filter(|p| p.is_file()) {
            return Some(path);
        }
    }
    let home = PathBuf::from(env::var_os("USERPROFILE")?);
    let mut found = vec![];
    for folder in ["Downloads", "Desktop", "Documents", r"AppData\Local\Programs"] {
        search(&home.join(folder), 2, &mut found);
    }
    for folder in [r"C:\Godot", r"C:\Program Files", r"C:\Program Files (x86)\Steam\steamapps\common"] {
        search(Path::new(folder), 1, &mut found);
    }
    // File names carry the version, so the last one is normally the newest.
    found.into_iter().max_by_key(|path| path.file_name().map(|n| n.to_ascii_lowercase()))
}

fn search(folder: &Path, depth: u8, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if kind.is_dir() && depth > 0 {
            search(&entry.path(), depth - 1, found);
        } else if kind.is_file()
            && name.starts_with("godot")
            && name.ends_with(".exe")
            && !name.contains("console")
        {
            found.push(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_project_settings() {
        let text = "[application]\n\nconfig/name=\"The \\\"Pit\\\"\"\nconfig/icon=\"res://icon.svg\"\n";
        assert_eq!(parse_setting(text, "config/name").unwrap(), "The \"Pit\"");
        assert_eq!(parse_setting(text, "config/icon").unwrap(), "res://icon.svg");
        assert_eq!(parse_setting(text, "config/none"), None);
    }
}
