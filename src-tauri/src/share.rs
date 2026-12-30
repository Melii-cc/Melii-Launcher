//! A setup file for friends: the launcher's own setup, optionally with Godot games inside.
//!
//! The games are a zip added to the end of the setup .exe. Its comment closes the file and tells
//! the wizard (nsis/hooks.nsh) what is inside; after installing, the wizard starts the launcher
//! once with `--installed-from` to unpack them. Nothing personal goes in: only the games' files,
//! names, descriptions and pictures.

use crate::{achievements, CREATE_NO_WINDOW, Game, Kind, Launcher, Result, engines, extension, godot, is_shared_folder, same_path, since_epoch};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    os::windows::process::CommandExt,
    path::{Component, Path, PathBuf},
    process::Command,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const MARK: &[u8] = b"MELII-LAUNCHER-GAMES";
/// Space for the games' names in the comment, in UTF-16 units.
const NAMES: usize = 400;
/// Windows and the setup wizard can't handle an .exe much beyond this.
const LARGEST: u64 = 1_900_000_000;
const RUNTIME: &str = "godot-runtime.exe";
const PRESET: &str = r#"[preset.0]

name="Windows"
platform="Windows Desktop"
runnable=true
export_filter="all_resources"
include_filter="*.json, *.txt, *.csv"
exclude_filter=""
export_path=""
script_export_mode=2

[preset.0.options]

texture_format/s3tc_bptc=true
texture_format/etc2_astc=false
binary_format/architecture="x86_64"
"#;

#[derive(Serialize, Deserialize)]
struct SharedGame {
    name: String,
    folder: String,
    exe: String,
    /// The .exe is Godot itself, stored once for all packed projects.
    runtime: bool,
    icon: Option<String>,
    description: Option<String>,
    font: Option<String>,
    args: String,
}

fn text(error: impl std::fmt::Display) -> String {
    format!("Couldn't make the setup: {error}")
}

/// The launcher's setup without any games, kept by the installer for sharing.
fn own_setup(dir: &Path) -> PathBuf {
    dir.join("setup.exe")
}

pub fn safe_name(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_string();
    if name.is_empty() { "Game".into() } else { name.chars().take(60).collect::<String>().trim().into() }
}

/// A single file or folder name, never a path that leads elsewhere.
fn plain(name: &str) -> Result<&str> {
    match Path::new(name).components().collect::<Vec<_>>()[..] {
        [Component::Normal(part)] if part == name && !name.contains(':') => Ok(name),
        _ => Err(text("the setup is damaged")),
    }
}

/// Files and folders in `from`, with their paths inside it. Links are left out.
fn walk(from: &Path, inside: &str, found: &mut Vec<(PathBuf, String)>) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = format!("{inside}/{}", entry.file_name().to_string_lossy());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(&entry.path(), &name, found)?;
        } else if kind.is_file() {
            found.push((entry.path(), name));
        }
    }
    Ok(())
}

fn copy_project(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() && entry.file_name() != ".git" {
            copy_project(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn windows_preset(config: &str) -> Option<String> {
    config.split("\n[preset.").find_map(|section| {
        let value = |key: &str| {
            section.lines().find_map(|line| line.trim().strip_prefix(key)?.strip_prefix("=\"")?.strip_suffix('"'))
        };
        (value("platform") == Some("Windows Desktop")).then(|| value("name").map(String::from))?
    })
}

/// Packs a project into a .pck. This works on a copy, so the project itself is never touched.
fn pack_project(game: &Game, godot: &Path, work: &Path, pck: &Path) -> Result<()> {
    let copy = work.join("project");
    let _ = fs::remove_dir_all(&copy);
    copy_project(&game.path, &copy).map_err(text)?;
    // What was unlocked while testing isn't part of the game.
    let _ = fs::remove_file(copy.join("achievements").join(achievements::PROGRESS));
    let has_csharp = fs::read_dir(&copy).map_err(text)?.flatten().any(|e| extension(&e.path()) == "csproj");
    if has_csharp {
        return Err(format!("{} uses C#. Export it in Godot first, then add its .exe here.", game.name));
    }
    let config = copy.join("export_presets.cfg");
    let own = fs::read_to_string(&config).ok().and_then(|config| windows_preset(&config.replace('\r', "")));
    let preset = match own {
        Some(name) => name,
        None => {
            fs::write(&config, PRESET).map_err(text)?;
            "Windows".into()
        }
    };
    let output = Command::new(godot)
        .args(["--headless", "--path"])
        .arg(&copy)
        .args(["--export-pack", &preset])
        .arg(pck)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(text)?;
    if !output.status.success() || !pck.is_file() {
        let log = String::from_utf8_lossy(&output.stderr);
        let reason = log.lines().rev().find(|line| line.contains("ERROR")).unwrap_or("no reason given").trim();
        return Err(format!("Godot couldn't pack {}: {reason}", game.name));
    }
    Ok(())
}

/// Everything an exported game needs that lies next to it.
fn exported_files(exe: &Path) -> Vec<(PathBuf, String)> {
    let mut files = vec![exe.to_path_buf()];
    files.extend(engines::exe_files(exe).into_iter().filter(|file| extension(file) == "pck"));
    if let Some(folder) = exe.parent().filter(|folder| !is_shared_folder(folder)) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let csharp = path.is_dir() && entry.file_name().to_string_lossy().starts_with("data_");
            if csharp || extension(&path) == "dll" {
                files.push(path);
            }
        }
    }
    let mut found = vec![];
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if path.is_dir() {
            let _ = walk(&path, &name, &mut found);
        } else if path.is_file() {
            found.push((path, name));
        }
    }
    found
}

fn comment(setup_length: u64, names: &str) -> Vec<u8> {
    let mut units: Vec<u16> = names.encode_utf16().collect();
    if units.len() > NAMES {
        units.truncate(NAMES - 3);
        units.extend("...".encode_utf16());
    }
    units.resize(NAMES, b' ' as u16);
    let mut comment = format!("{setup_length:020}").into_bytes();
    comment.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
    comment.extend(MARK);
    comment
}

/// How long the launcher's setup is without games at its end; `None` if there are none.
fn setup_length(file: &mut File) -> io::Result<Option<u64>> {
    let size = (20 + NAMES * 2 + MARK.len()) as i64;
    if (file.metadata()?.len() as i64) < size {
        return Ok(None);
    }
    file.seek(SeekFrom::End(-size))?;
    let mut comment = vec![];
    file.read_to_end(&mut comment)?;
    file.rewind()?;
    if !comment.ends_with(MARK) {
        return Ok(None);
    }
    Ok(std::str::from_utf8(&comment[..20]).ok().and_then(|length| length.parse().ok()))
}

/// Builds the setup in `folder` and returns where it is.
pub fn create(launcher: &Launcher, ids: &[String], folder: &Path, progress: impl Fn(String)) -> Result<PathBuf> {
    let base = own_setup(&launcher.dir);
    if !base.is_file() {
        return Err("Run the newest Melii Launcher Setup once on this PC, then try again.".into());
    }
    let work = std::env::temp_dir().join(format!("melii-launcher-share-{}", since_epoch().as_millis()));
    fs::create_dir_all(&work).map_err(text)?;
    let part = work.join("setup.exe");
    let result = build(launcher, ids, &base, &work, &part, &progress).and_then(|_| {
        let target = (1..)
            .map(|n| folder.join(if n == 1 { "Melii Launcher Setup.exe".into() } else { format!("Melii Launcher Setup ({n}).exe") }))
            .find(|path| !path.exists())
            .unwrap();
        fs::copy(&part, &target).map_err(text)?;
        Ok(target)
    });
    let _ = fs::remove_dir_all(work);
    result
}

fn build(
    launcher: &Launcher,
    ids: &[String],
    base: &Path,
    work: &Path,
    part: &Path,
    progress: &impl Fn(String),
) -> Result<()> {
    fs::copy(base, part).map_err(text)?;
    if ids.is_empty() {
        return Ok(());
    }

    let mut shared: Vec<SharedGame> = vec![];
    let mut files: Vec<(PathBuf, String)> = vec![];
    let mut runtime = None;
    for (index, id) in ids.iter().enumerate() {
        let game = launcher.game(id)?;
        progress(format!("Packing {}", game.name));
        let mut folder = safe_name(&game.name);
        if shared.iter().any(|other| other.folder.eq_ignore_ascii_case(&folder)) {
            folder = format!("{folder} {}", index + 1);
        }
        let exe = if game.kind == Kind::Exe {
            if engines::of_exe(&game.path) != Some("Godot") {
                return Err(format!("{} isn't a Godot game.", game.name));
            }
            let list = exported_files(&game.path);
            files.extend(list.into_iter().map(|(path, name)| (path, format!("{folder}/{name}"))));
            game.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
        } else {
            let pck = match game.kind {
                Kind::Pck => game.path.clone(),
                Kind::Project => {
                    let godot = launcher.godot().ok_or(crate::NO_GODOT)?;
                    let pck = work.join(format!("{index}.pck"));
                    pack_project(&game, &godot, work, &pck)?;
                    pck
                }
                _ => return Err(format!("{} isn't a Godot game.", game.name)),
            };
            runtime = Some(launcher.godot().ok_or(crate::NO_GODOT)?);
            // Godot runs a .pck that has the same name as its .exe.
            files.push((pck, format!("{folder}/{folder}.pck")));
            format!("{folder}.exe")
        };
        // Friends get the achievements, all of them still locked.
        if let Some(from) = achievements::existing_folder(&game) {
            let mut found = vec![];
            walk(&from, &format!("{folder}/achievements"), &mut found).map_err(text)?;
            found.retain(|(path, _)| {
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                !name.starts_with(achievements::PROGRESS) && extension(path) != "import"
            });
            files.extend(found);
        }
        // The launcher picks up art under these names by itself.
        for (art, name) in [
            (game.background.as_ref().or(game.game_background.as_ref()), "launcher_background"),
            (game.cover.as_ref().or(game.game_cover.as_ref()), "launcher_cover"),
        ] {
            if let Some(art) = art.filter(|art| art.is_file()) {
                files.push((art.clone(), format!("{folder}/{name}.{}", extension(art))));
            }
        }
        let icon = game.icon.as_ref().filter(|icon| icon.is_file()).map(|icon| {
            let name = format!("launcher_icon.{}", extension(icon));
            files.push((icon.clone(), format!("{folder}/{name}")));
            name
        });
        shared.push(SharedGame {
            description: crate::description(&game),
            // Launch options can hold paths that only mean something on this PC.
            args: if game.args.contains(":\\") || game.args.contains(":/") { String::new() } else { game.args.clone() },
            runtime: game.kind != Kind::Exe,
            name: game.name,
            font: game.font,
            folder,
            exe,
            icon,
        });
    }
    files.extend(runtime.map(|godot| (godot, RUNTIME.into())));

    progress("Putting it all into one file".into());
    let length = fs::metadata(part).map_err(text)?.len();
    let names = shared.iter().map(|game| game.name.as_str()).collect::<Vec<_>>().join(", ");
    let mut output = BufWriter::new(File::options().write(true).open(part).map_err(text)?);
    output.seek(SeekFrom::End(0)).map_err(text)?;
    let mut zip = ZipWriter::new(output);
    let options = SimpleFileOptions::default().large_file(true);
    zip.start_file("games.json", options).map_err(text)?;
    serde_json::to_writer(&mut zip, &shared).map_err(text)?;
    for (path, name) in &files {
        zip.start_file(name.as_str(), options).map_err(text)?;
        io::copy(&mut File::open(path).map_err(text)?, &mut zip).map_err(text)?;
    }
    zip.set_raw_comment(comment(length, &names).into_boxed_slice()).map_err(text)?;
    zip.finish().map_err(text)?.flush().map_err(text)?;
    if fs::metadata(part).map_err(text)?.len() > LARGEST {
        return Err("Those games are too big for one setup file. Pick fewer games.".into());
    }
    Ok(())
}

/// Runs right after the setup: keeps a clean copy of it for sharing, and adds its games.
pub fn receive(dir: PathBuf, setup: &Path, with_games: bool, language: Option<&str>) -> Result<()> {
    let launcher = Launcher::open(dir).map_err(text)?;
    if let Some(language) = language {
        let mut library = launcher.library.lock().unwrap();
        // The wizard suggests its last choice again, which shouldn't undo a change made in the launcher.
        if library.setup_language.as_deref() != Some(language) {
            library.setup_language = Some(language.into());
            library.language = Some(language.into());
            launcher.save(&library)?;
        }
    }
    let mut file = File::open(setup).map_err(text)?;
    let games = setup_length(&mut file).map_err(text)?;
    let length = games.unwrap_or(file.metadata().map_err(text)?.len());
    let kept = own_setup(&launcher.dir);
    let part = kept.with_extension("part");
    io::copy(&mut (&mut file).take(length), &mut File::create(&part).map_err(text)?).map_err(text)?;
    fs::rename(&part, &kept).map_err(text)?;
    if with_games && games.is_some() {
        unpack(&launcher, file)?;
    }
    Ok(())
}

fn unpack(launcher: &Launcher, setup: File) -> Result<()> {
    let mut zip = ZipArchive::new(BufReader::new(setup)).map_err(text)?;
    let shared: Vec<SharedGame> = serde_json::from_reader(zip.by_name("games.json").map_err(text)?).map_err(text)?;
    let games = launcher.games_folder();
    let mut runtime = None;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(text)?;
        let name = entry.name().map_err(text)?.into_owned();
        // `enclosed_name` refuses paths that would end up outside the games folder.
        let Some(target) = entry.enclosed_name().map(|name| games.join(name)) else { continue };
        if entry.is_dir() || name == "games.json" {
            continue;
        }
        fs::create_dir_all(target.parent().unwrap_or(&games)).map_err(text)?;
        // A hard link to the runtime may be here already; writing through it would change them all.
        let _ = fs::remove_file(&target);
        io::copy(&mut entry, &mut File::create(&target).map_err(text)?).map_err(text)?;
        if name == RUNTIME {
            runtime = Some(target);
        }
    }

    let stamp = since_epoch().as_micros();
    for (index, game) in shared.into_iter().enumerate() {
        let folder = games.join(plain(&game.folder)?);
        let exe = folder.join(plain(&game.exe)?);
        if let Some(runtime) = runtime.as_ref().filter(|_| game.runtime) {
            let _ = fs::remove_file(&exe);
            fs::hard_link(runtime, &exe).or_else(|_| fs::copy(runtime, &exe).map(drop)).map_err(text)?;
        }
        if !exe.is_file() {
            return Err(format!("{} is missing its .exe.", game.name));
        }
        if launcher.library.lock().unwrap().games.iter().any(|known| same_path(&known.path, &exe)) {
            continue; // an update of a game they already have
        }
        let id = format!("{stamp:x}-{index}");
        let mut added = launcher.new_game(&id, game.name, Kind::Exe, exe);
        added.description = game.description;
        added.font = game.font;
        added.args = game.args;
        if let Some(icon) = game.icon {
            added.icon = launcher.keep_image(&folder.join(plain(&icon)?), &format!("{id}-icon")).ok().or(added.icon);
        }
        launcher.sync_art(&mut added);
        launcher.library.lock().unwrap().games.push(added);
    }
    if let Some(runtime) = runtime {
        let _ = fs::remove_file(runtime); // the links to it stay
    }
    launcher.save(&launcher.library.lock().unwrap())
}

/// Whether a friend could get this game: only Godot games, and projects need a main scene.
pub fn can_share(game: &Game) -> bool {
    match game.kind {
        Kind::Project => godot::project_setting(&game.path, "run/main_scene").is_some(),
        Kind::Pck => true,
        Kind::Exe => engines::of_exe(&game.path) == Some("Godot"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_travel_inside_the_setup() {
        let root = std::env::temp_dir().join(format!("launcher-share-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (mine, theirs, out) = (root.join("mine"), root.join("theirs"), root.join("out"));
        let source = root.join("source");
        for folder in [&source, &out] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(source.join("Fun.exe"), "exe").unwrap();
        fs::write(source.join("Fun.pck"), "pck").unwrap();
        fs::write(source.join("private.txt"), "secret").unwrap();
        fs::create_dir_all(source.join("achievements/icons")).unwrap();
        fs::write(source.join("achievements/manifest.json"), r#"{"achievements": [{"id": "a", "icon": "icons/a.png"}]}"#).unwrap();
        fs::write(source.join("achievements/icons/a.png"), "png").unwrap();
        fs::write(source.join("achievements/progress.json"), r#"{"unlocked": {"a": "2026-12-30T14:30:00Z"}}"#).unwrap();

        let launcher = Launcher::open(mine.clone()).unwrap();
        fs::write(own_setup(&mine), "the launcher's own setup").unwrap();
        let id = launcher.add(vec![source.join("Fun.exe")]).unwrap().added.remove(0);
        launcher
            .edit_game(&id, |g| {
                (g.name, g.favorite, g.play_seconds, g.last_played) = ("Fün: Game".into(), true, 99, Some(5));
                g.args = r"--file C:\Users\me\x".into();
                Ok(())
            })
            .unwrap();

        let plain = create(&launcher, &[], &out, |_| {}).unwrap();
        assert_eq!(fs::read(&plain).unwrap(), b"the launcher's own setup");
        let full = create(&launcher, &[id], &out, |_| {}).unwrap();
        assert_ne!(plain, full);
        assert!(fs::read(&full).unwrap().ends_with(MARK));

        receive(theirs.clone(), &full, true, Some("ja")).unwrap();
        let progress = theirs.join("games/Fün Game/achievements/progress.json");
        assert!(!progress.exists());
        fs::write(&progress, "theirs").unwrap(); // an update must not touch it
        receive(theirs.clone(), &full, true, Some("ja")).unwrap(); // a second time adds nothing twice
        let friend = Launcher::open(theirs.clone()).unwrap();
        let library = friend.library.lock().unwrap();
        assert_eq!(library.games.len(), 1);
        let game = &library.games[0];
        assert_eq!((game.name.as_str(), game.favorite, game.play_seconds, game.last_played), ("Fün: Game", false, 0, None));
        assert_eq!(game.args, "");
        assert_eq!(fs::read(game.path.with_extension("pck")).unwrap(), b"pck");
        assert!(!game.path.with_file_name("private.txt").exists());
        assert_eq!(fs::read(own_setup(&theirs)).unwrap(), b"the launcher's own setup");
        assert_eq!(fs::read(&progress).unwrap(), b"theirs");
        achievements::reset(progress.parent().unwrap()).unwrap();
        let found = achievements::list(progress.parent().unwrap()).unwrap();
        assert!(found.len() == 1 && found[0].icon.is_some() && found[0].unlocked.is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_the_windows_preset() {
        let config = "[preset.0]\n\nname=\"Web\"\nplatform=\"Web\"\n\n[preset.0.options]\n\n[preset.1]\n\nname=\"My PC\"\nplatform=\"Windows Desktop\"\n";
        assert_eq!(windows_preset(config).as_deref(), Some("My PC"));
        assert_eq!(windows_preset("[preset.0]\nplatform=\"Web\"\n"), None);
    }
}
