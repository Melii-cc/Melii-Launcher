//! Games that come as a .zip. They are unpacked into the launcher's own games folder, so the
//! .zip itself isn't needed afterwards.

use crate::{Game, Kind, Launcher, Result, achievements, game_folder, identify, same_path, share::safe_name, since_epoch};
use std::{
    fs::{self, File},
    io::{self, BufReader},
    path::{Component, Path, PathBuf},
    thread,
    time::Duration,
};
use zip::ZipArchive;

/// How many folders deep a game may be inside its .zip.
const DEPTH: usize = 4;

pub enum Unpacked {
    New(Kind, PathBuf),
    /// A newer version of the game with this id took the place of the old one.
    Update(String, Kind, PathBuf),
}

/// What the shop knows about a .zip it downloaded.
pub struct Listing<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub build: &'a str,
    pub executable: Option<&'a str>,
    pub description: &'a serde_json::Value,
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

/// Unpacks a .zip that was dropped, or one the shop downloaded.
pub fn unpack(launcher: &Launcher, file: &Path, listing: Option<&Listing>) -> Result<Unpacked> {
    let games = launcher.games_folder();
    let work = games.join(format!(".unpacking-{}", since_epoch().as_nanos()));
    fs::create_dir_all(&work).map_err(text)?;
    let name = listing.map_or_else(|| file.file_stem().unwrap_or_default().to_string_lossy(), |listing| listing.id.into());
    let result = extract(file, &work).and_then(|_| settle(launcher, &safe_name(&name), listing, &work));
    let _ = fs::remove_dir_all(work);
    result
}

/// The .exe the shop's catalog names, as long as that stays inside the folder.
fn named(work: &Path, listing: &Listing) -> Option<PathBuf> {
    let inside = Path::new(listing.executable?);
    let safe = inside.components().all(|part| matches!(part, Component::Normal(_)));
    Some(work.join(inside)).filter(|path| safe && path.is_file())
}

/// Moves what was unpacked to where it stays.
fn settle(launcher: &Launcher, name: &str, listing: Option<&Listing>, work: &Path) -> Result<Unpacked> {
    let (kind, found) = match listing.and_then(|listing| named(work, listing)) {
        Some(exe) => identify(&exe)?,
        None => locate(work)?,
    };
    let inside = found.strip_prefix(work).map_err(text)?;
    // What whoever made the .zip has unlocked isn't this player's progress.
    if let Some(progress) = progress_file(kind, &found) {
        let _ = fs::remove_file(progress);
    }
    let place = |folder: &Path| if inside.as_os_str().is_empty() { folder.to_path_buf() } else { folder.join(inside) };

    let games = launcher.games_folder();
    let folder = games.join(name);
    let free = || {
        (1..)
            .map(|n| if n == 1 { folder.clone() } else { games.join(format!("{name} ({n})")) })
            .find(|path| !path.exists())
            .unwrap()
    };
    let (known, in_use) = {
        let list = &launcher.library.lock().unwrap().games;
        let listed = |game: &&Game| listing.is_some_and(|listing| game.shop_id.as_deref() == Some(listing.id));
        let known = list.iter().find(listed).or_else(|| list.iter().find(|game| same_path(&game.path, &place(&folder))));
        let in_use = list.iter().any(|game| launcher.own_folder(&game.path).is_some_and(|own| same_path(&own, &folder)));
        (known.cloned(), in_use)
    };
    let (target, progress) = match &known {
        Some(game) => {
            // Someone may have worked on an unpacked project, so that one stays as it is.
            if listing.is_none() && kind != Kind::Exe {
                return Err("It's already in your library.".into());
            }
            if launcher.running.lock().unwrap().contains_key(&game.id) {
                return Err("Close the game before updating it.".into());
            }
            (launcher.own_folder(&game.path).unwrap_or_else(free), progress_file(game.kind, &game.path))
        }
        // The game was taken out of the library, but its files stayed.
        None if listing.is_some() && folder.exists() && !in_use => (folder.clone(), progress_file(kind, &place(&folder))),
        None => (free(), None),
    };
    if let (Some(progress), Some(to)) = (progress.and_then(|file| fs::read(file).ok()), progress_file(kind, &found))
        && to.parent().is_some_and(Path::is_dir)
    {
        fs::write(to, progress).map_err(text)?;
    }
    if target.exists() {
        trash::delete(&target).map_err(|e| format!("Couldn't move the files to the Recycle Bin: {e}"))?;
    }
    move_folder(work, &target).map_err(text)?;
    Ok(match known {
        Some(game) => Unpacked::Update(game.id, kind, place(&target)),
        None => Unpacked::New(kind, place(&target)),
    })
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

    #[test]
    fn adds_games_from_the_shop() {
        let root = std::env::temp_dir().join(format!("launcher-shop-{}", since_epoch().as_nanos()));
        let launcher = Launcher::open(root.join("data")).unwrap();
        let folder = launcher.games_folder().join("demo");
        let manifest = r#"{"achievements": [{"id": "a", "title": "A"}]}"#;
        let listing = |build| Listing { id: "demo", title: "The Demo", build, executable: Some("Demo/Demo.exe"), description: &serde_json::Value::Null };
        let zip = root.join("download.zip");
        make(&zip, &[
            ("Demo/Demo.exe", "one"),
            ("Demo/Server.exe", "another one"),
            ("Demo/bgl.webp", "picture"),
            ("Demo/launcher_background.png", "old picture"),
            ("Demo/achievements/manifest.json", manifest),
        ]);
        let (id, updated) = launcher.add_from_shop(&zip, &listing("1")).unwrap();
        let game = launcher.game(&id).unwrap();
        assert_eq!((updated, game.name.as_str(), &game.path), (false, "The Demo", &folder.join("Demo/Demo.exe")));
        assert_eq!((game.shop_id.as_deref(), game.shop_build.as_deref()), (Some("demo"), Some("1")));
        assert_eq!(fs::read(game.game_background.unwrap()).unwrap(), b"picture", "bgl wins");

        // An update keeps what was unlocked, even if the game sits elsewhere in the .zip
        let progress = folder.join("Demo/achievements/progress.json");
        fs::write(&progress, r#"{"unlocked": {"a": "2026-12-30T14:30:00Z"}}"#).unwrap();
        make(&zip, &[("New.exe", "two"), ("achievements/manifest.json", manifest)]);
        assert_eq!(launcher.add_from_shop(&zip, &listing("2")).unwrap(), (id.clone(), true));
        let game = launcher.game(&id).unwrap();
        assert_eq!((&game.path, game.shop_build.as_deref()), (&folder.join("New.exe"), Some("2")));
        let list = achievements::list(&achievements::existing_folder(&game).unwrap()).unwrap();
        assert!(list[0].unlocked.is_some());

        // Forgotten by the library, but still there: the same folder is used again
        launcher.library.lock().unwrap().games.clear();
        let (id, updated) = launcher.add_from_shop(&zip, &listing("2")).unwrap();
        assert!(!updated && launcher.game(&id).unwrap().path == folder.join("New.exe"));
        assert_eq!(fs::read_dir(launcher.games_folder()).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
