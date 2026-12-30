//! Games that come as a .zip. They are unpacked into the launcher's own games folder, so the
//! .zip itself isn't needed afterwards.

use crate::{Kind, Launcher, Result, achievements, game_folder, identify, same_path, share::safe_name, since_epoch};
use std::{
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use zip::ZipArchive;

/// How many folders deep a game may be inside its .zip.
const DEPTH: usize = 4;

pub enum Unpacked {
    New(Kind, PathBuf),
    /// A newer version of the game with this id took the place of the old one.
    Update(String),
}

fn text(error: impl std::fmt::Display) -> String {
    format!("Couldn't unpack that .zip: {error}")
}

fn extract(file: &Path, to: &Path) -> Result<()> {
    let mut zip = ZipArchive::new(BufReader::new(File::open(file).map_err(text)?)).map_err(text)?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(text)?;
        // `enclosed_name` refuses paths that would end up outside the folder.
        let Some(name) = entry.enclosed_name() else { continue };
        // A colon would write into a hidden part of a file; the other one is clutter from Macs.
        if name.to_string_lossy().contains(':') || name.starts_with("__MACOSX") || entry.is_symlink() {
            continue;
        }
        let target = to.join(name);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(text)?;
            continue;
        }
        fs::create_dir_all(target.parent().unwrap_or(to)).map_err(text)?;
        io::copy(&mut entry, &mut File::create(&target).map_err(text)?).map_err(text)?;
    }
    Ok(())
}

/// Finds the game: in the .zip itself, or in the folders inside it, the outer ones first.
fn locate(root: &Path) -> Result<(Kind, PathBuf)> {
    let mut problem = None;
    let mut level = vec![root.to_path_buf()];
    for _ in 0..=DEPTH {
        for folder in &level {
            match identify(folder) {
                Ok(found) => return Ok(found),
                // Several .exe files say more than none at all.
                Err(reason) if reason.contains("several") => problem = problem.or(Some(reason)),
                Err(_) => {}
            }
        }
        if problem.is_some() {
            break;
        }
        level = level
            .iter()
            .filter_map(|folder| fs::read_dir(folder).ok())
            .flat_map(|entries| entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()))
            .collect();
        level.sort();
    }
    Err(problem.map_or("No .exe, Godot, Unity or Unreal project in that .zip.", |_| {
        "That .zip has several .exe files. Unpack it and add the game's .exe itself."
    })
    .into())
}

/// Virus scanners can hold on to new files for a moment.
fn move_folder(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempts = 0;
    loop {
        match fs::rename(from, to) {
            Err(_) if attempts < 20 => attempts += 1,
            result => return result,
        }
        thread::sleep(Duration::from_millis(150));
    }
}

fn progress_file(kind: Kind, path: &Path) -> Option<PathBuf> {
    Some(game_folder(kind, path)?.join("achievements").join(achievements::PROGRESS))
}

pub fn unpack(launcher: &Launcher, file: &Path) -> Result<Unpacked> {
    let games = launcher.games_folder();
    let work = games.join(format!(".unpacking-{}", since_epoch().as_nanos()));
    fs::create_dir_all(&work).map_err(text)?;
    let result = extract(file, &work).and_then(|_| settle(launcher, file, &games, &work));
    let _ = fs::remove_dir_all(work);
    result
}

/// Moves what was unpacked to where it stays.
fn settle(launcher: &Launcher, file: &Path, games: &Path, work: &Path) -> Result<Unpacked> {
    let (kind, found) = locate(work)?;
    let inside = found.strip_prefix(work).map_err(text)?;
    // What whoever made the .zip has unlocked isn't this player's progress.
    if let Some(progress) = progress_file(kind, &found) {
        let _ = fs::remove_file(progress);
    }
    let place = |folder: &Path| if inside.as_os_str().is_empty() { folder.to_path_buf() } else { folder.join(inside) };

    let name = safe_name(&file.file_stem().unwrap_or_default().to_string_lossy());
    let folder = games.join(&name);
    let known = {
        let library = launcher.library.lock().unwrap();
        library.games.iter().find(|game| same_path(&game.path, &place(&folder))).map(|game| game.id.clone())
    };
    if let Some(id) = known {
        // Someone may have worked on an unpacked project, so that one stays as it is.
        if !matches!(kind, Kind::Exe) {
            return Err("It's already in your library.".into());
        }
        if launcher.running.lock().unwrap().contains_key(&id) {
            return Err("Close the game before updating it.".into());
        }
        let progress = progress_file(kind, &place(&folder)).and_then(|file| fs::read(file).ok());
        if let (Some(progress), Some(target)) = (progress, progress_file(kind, &found))
            && target.parent().is_some_and(Path::is_dir)
        {
            fs::write(target, progress).map_err(text)?;
        }
        if folder.exists() {
            trash::delete(&folder).map_err(|e| format!("Couldn't move the files to the Recycle Bin: {e}"))?;
        }
        move_folder(work, &folder).map_err(text)?;
        return Ok(Unpacked::Update(id));
    }
    let target = (1..)
        .map(|n| if n == 1 { folder.clone() } else { games.join(format!("{name} ({n})")) })
        .find(|path| !path.exists())
        .unwrap();
    move_folder(work, &target).map_err(text)?;
    Ok(Unpacked::New(kind, place(&target)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn make(file: &Path, entries: &[(&str, &str)]) {
        let mut zip = ZipWriter::new(File::create(file).unwrap());
        for (name, content) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn adds_games_from_zips() {
        let root = std::env::temp_dir().join(format!("launcher-zip-{}", since_epoch().as_nanos()));
        let launcher = Launcher::open(root.join("data")).unwrap();
        let games = launcher.games_folder();
        let zip = root.join("My Demo.zip");
        let manifest = r#"{"achievements": [{"id": "a", "title": "A"}]}"#;
        make(&zip, &[
            ("../outside.txt", "bad"),
            ("__MACOSX/Demo/x.exe", "bad"),
            ("Demo/Demo.exe", "one"),
            ("Demo/Demo.console.exe", "helper"),
            ("Demo/Demo.pck", "pck"),
            ("Demo/achievements/manifest.json", manifest),
            ("Demo/achievements/progress.json", r#"{"unlocked": {"a": "2026-12-30T14:30:00Z"}}"#),
        ]);
        let result = launcher.add(vec![zip.clone()]).unwrap();
        assert_eq!((result.added.len(), result.skipped.len()), (1, 0));
        let game = launcher.game(&result.added[0]).unwrap();
        assert_eq!((game.name.as_str(), &game.path), ("Demo", &games.join("My Demo/Demo/Demo.exe")));
        assert!(!root.join("data/outside.txt").exists() && !games.join("outside.txt").exists());
        let folder = achievements::existing_folder(&game).unwrap();
        assert!(achievements::list(&folder).unwrap()[0].unlocked.is_none());
        assert_eq!(launcher.files_of(&game), [games.join("My Demo")]);

        // Another game that happens to have the same .zip name
        fs::create_dir_all(root.join("other")).unwrap();
        let other = root.join("other/My Demo.zip");
        make(&other, &[("project.godot", "[application]\nconfig/name=\"Other\"\n"), ("tools/x.exe", "")]);
        let id = launcher.add(vec![other.clone()]).unwrap().added.remove(0);
        let project = launcher.game(&id).unwrap();
        assert!(project.kind == Kind::Project && project.path == games.join("My Demo (2)"));

        let several = root.join("several.zip");
        make(&several, &[("a.exe", ""), ("b.exe", "")]);
        let nothing = root.join("nothing.zip");
        make(&nothing, &[("notes.txt", "")]);
        fs::write(root.join("broken.zip"), "no zip").unwrap();
        let result = launcher.add(vec![several, nothing, root.join("broken.zip")]).unwrap();
        let reasons: Vec<_> = result.skipped.iter().map(|skipped| skipped.reason.as_str()).collect();
        assert!(reasons[0].contains("several") && reasons[1].starts_with("No .exe") && reasons[2].starts_with("Couldn't unpack"));
        assert_eq!(fs::read_dir(&games).unwrap().count(), 2, "nothing half unpacked stays behind");
        fs::remove_dir_all(root).unwrap();
    }
}
