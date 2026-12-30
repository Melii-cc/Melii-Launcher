//! Unity and Unreal: recognising projects and exported games, and finding the right editor.

use std::{
    env, fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
};

fn beside(exe: &Path, name: &str) -> PathBuf {
    exe.with_file_name(name)
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into()
}

/// Which engine an exported game was made with, judging by the files next to it.
pub fn of_exe(exe: &Path) -> Option<&'static str> {
    if beside(exe, &format!("{}_Data", stem(exe))).is_dir() {
        Some("Unity")
    } else if beside(exe, "Engine").is_dir() && beside(exe, &stem(exe)).join("Binaries").is_dir() {
        Some("Unreal")
    } else if exe.with_extension("pck").is_file() {
        Some("Godot")
    } else {
        None
    }
}

/// The files an exported game consists of, besides the .exe itself.
pub fn exe_files(exe: &Path) -> Vec<PathBuf> {
    let name = stem(exe);
    let names = match of_exe(exe) {
        Some("Unity") => vec![
            format!("{name}_Data"),
            "UnityPlayer.dll".into(),
            "UnityCrashHandler64.exe".into(),
            "GameAssembly.dll".into(),
            "baselib.dll".into(),
            "MonoBleedingEdge".into(),
        ],
        Some("Unreal") => vec!["Engine".into(), name],
        _ => vec![format!("{name}.pck"), format!("{name}.console.exe")],
    };
    names.iter().map(|name| beside(exe, name)).collect()
}

// Unity

fn unity_version(project: &Path) -> Option<String> {
    let text = fs::read_to_string(project.join("ProjectSettings").join("ProjectVersion.txt")).ok()?;
    text.lines().find_map(|line| line.strip_prefix("m_EditorVersion:")).map(|v| v.trim().into())
}

pub fn is_unity_project(folder: &Path) -> bool {
    folder.join("Assets").is_dir() && unity_version(folder).is_some()
}

pub fn unity_name(project: &Path) -> Option<String> {
    let text = fs::read_to_string(project.join("ProjectSettings").join("ProjectSettings.asset")).ok()?;
    let name = text.lines().find_map(|line| line.trim().strip_prefix("productName:"))?;
    Some(name.trim().trim_matches(['"', '\'']).to_string()).filter(|name| !name.is_empty())
}

/// Projects open in the exact Unity version they were made with, so nothing gets upgraded.
pub fn unity_editor(project: &Path) -> Result<PathBuf, String> {
    let version = unity_version(project).ok_or("This doesn't look like a Unity project any more.")?;
    let mut installs = vec![PathBuf::from(r"C:\Program Files\Unity\Hub\Editor")];
    if let Some(config) = env::var_os("APPDATA") {
        let file = Path::new(&config).join("UnityHub").join("secondaryInstallPath.json");
        let custom = fs::read_to_string(file).ok().and_then(|text| serde_json::from_str::<String>(&text).ok());
        installs.extend(custom.filter(|path| !path.is_empty()).map(PathBuf::from));
    }
    installs
        .iter()
        .map(|folder| folder.join(&version).join("Editor").join("Unity.exe"))
        .find(|editor| editor.is_file())
        .ok_or(format!("Install Unity {version} in Unity Hub to open this project."))
}

/// The newest game built from a project, if it was built somewhere inside the project folder.
pub fn unity_build(project: &Path) -> Option<PathBuf> {
    let mut newest: Option<(SystemTime, PathBuf)> = None;
    let mut folders = vec![(project.to_path_buf(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if path.is_dir() {
                let skip = ["assets", "library", "logs", "obj", "packages", "projectsettings", "temp"];
                if depth < 3 && !name.starts_with('.') && !name.ends_with("_data") && !skip.contains(&name.as_str()) {
                    folders.push((path, depth + 1));
                }
            } else if name.ends_with(".exe") && of_exe(&path) == Some("Unity") {
                let modified = entry.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                if newest.as_ref().is_none_or(|(time, _)| modified > *time) {
                    newest = Some((modified, path));
                }
            }
        }
    }
    newest.map(|(_, path)| path)
}

// Unreal

pub fn unreal_project(folder: &Path) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("uproject")))
}

fn unreal_setting(project: &Path, key: &str) -> Option<String> {
    let text = fs::read_to_string(project).ok()?;
    let json: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    Some(json.get(key)?.as_str()?.to_string()).filter(|value| !value.is_empty())
}

pub fn unreal_description(project: &Path) -> Option<String> {
    unreal_setting(project, "Description")
}

pub fn unreal_editor(project: &Path) -> Result<PathBuf, String> {
    let version = unreal_setting(project, "EngineAssociation").unwrap_or_default();
    // Launcher installs are listed by version, engines built from source by an id.
    let installed = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(format!(r"SOFTWARE\EpicGames\Unreal Engine\{version}"))
        .and_then(|key| key.get_value::<String, _>("InstalledDirectory"));
    let from_source = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Epic Games\Unreal Engine\Builds")
        .and_then(|key| key.get_value::<String, _>(&version));
    [installed.ok(), from_source.ok(), Some(format!(r"C:\Program Files\Epic Games\UE_{version}"))]
        .into_iter()
        .flatten()
        .flat_map(|engine| {
            let binaries = Path::new(&engine).join("Engine").join("Binaries").join("Win64");
            ["UnrealEditor.exe", "UE4Editor.exe"].map(|name| binaries.join(name))
        })
        .find(|editor| editor.is_file())
        .ok_or(match version.as_str() {
            "" => "Couldn't tell which Unreal Engine this project needs.".into(),
            _ => format!("Install Unreal Engine {version} in the Epic Games Launcher to run this project."),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_unity_and_unreal() {
        let root = env::temp_dir().join(format!("launcher-engines-{}", std::process::id()));
        let unity = root.join("unity");
        let build = unity.join("Builds").join("Windows");
        for folder in [unity.join("Assets"), unity.join("ProjectSettings"), build.join("My Game_Data")] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(unity.join("ProjectSettings").join("ProjectVersion.txt"), "m_EditorVersion: 0.0.1f1\n").unwrap();
        fs::write(unity.join("ProjectSettings").join("ProjectSettings.asset"), "PlayerSettings:\n  productName: My Game\n").unwrap();
        fs::write(build.join("My Game.exe"), "").unwrap();
        fs::write(build.join("UnityCrashHandler64.exe"), "").unwrap();
        assert!(is_unity_project(&unity));
        assert_eq!(unity_name(&unity).as_deref(), Some("My Game"));
        assert_eq!(unity_build(&unity), Some(build.join("My Game.exe")));
        assert!(unity_editor(&unity).unwrap_err().contains("0.0.1f1"));

        let unreal = root.join("unreal");
        fs::create_dir_all(unreal.join("Shooter").join("Binaries")).unwrap();
        fs::create_dir_all(unreal.join("Engine")).unwrap();
        fs::write(unreal.join("Shooter.exe"), "").unwrap();
        let project = unreal.join("Shooter.uproject");
        fs::write(&project, "\u{feff}{\"EngineAssociation\": \"0.1\", \"Description\": \"Pew\"}").unwrap();
        assert_eq!(unreal_project(&unreal), Some(project.clone()));
        assert_eq!(unreal_description(&project).as_deref(), Some("Pew"));
        assert!(unreal_editor(&project).unwrap_err().contains("0.1"));
        assert_eq!(of_exe(&unreal.join("Shooter.exe")), Some("Unreal"));
        fs::remove_dir_all(root).unwrap();
    }
}
