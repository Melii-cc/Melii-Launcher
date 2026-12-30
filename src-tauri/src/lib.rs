mod achievements;
mod archive;
mod autostart;
mod engines;
mod godot;
mod groups;
mod icon;
mod info;
mod logo;
mod moving;
mod popup;
mod preview;
mod share;
mod shop;
mod steam;

use achievements::{Achievement, Tracker};
use archive::{Listing, Unpacked};
use groups::{Group, GroupKind};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

type Result<T> = std::result::Result<T, String>;

const NO_GODOT: &str = "Godot wasn't found. Choose your Godot .exe in Settings.";
const NO_STEAM: &str = "Steam wasn't found on this PC.";
const NO_GAME: &str = "That game is no longer in your library.";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const IMAGES: [&str; 8] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif", "jfif"];
/// The launcher's languages, with the numbers Windows and the setup wizard use for them.
const LANGUAGES: [(&str, &str); 5] = [("1033", "en"), ("1031", "de"), ("1036", "fr"), ("1045", "pl"), ("1041", "ja")];
const SOUNDS: [&str; 5] = ["mp3", "wav", "ogg", "flac", "m4a"];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    /// An exported game from any engine.
    Exe,
    /// A Godot project folder.
    Project,
    Pck,
    /// A Unity project folder.
    Unity,
    /// An Unreal .uproject file.
    Unreal,
    /// The install folder of a Steam game.
    Steam,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Game {
    id: String,
    name: String,
    kind: Kind,
    path: PathBuf,
    #[serde(default)]
    args: String,
    icon: Option<PathBuf>,
    cover: Option<PathBuf>,
    /// Background picked in the launcher. Wins over the game's own.
    background: Option<PathBuf>,
    /// Our copy of the background that came with the game.
    game_background: Option<PathBuf>,
    game_cover: Option<PathBuf>,
    /// Title font picked for this game; otherwise the launcher's.
    font: Option<String>,
    steam_id: Option<u32>,
    /// Text written in the launcher. Wins over the project's own description.
    description: Option<String>,
    #[serde(default)]
    favorite: bool,
    folder: Option<String>,
    section: Option<String>,
    added: u64,
    last_played: Option<u64>,
    #[serde(default)]
    play_seconds: u64,
    /// Which game of the shop this is, and which build of it.
    shop_id: Option<String>,
    shop_build: Option<String>,
    /// The shop's description: a text, or one for each language.
    #[serde(default)]
    shop_text: serde_json::Value,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Library {
    games: Vec<Game>,
    godot_path: Option<PathBuf>,
    avatar: Option<PathBuf>,
    library_background: Option<PathBuf>,
    /// Imported sound that can play when a game starts.
    start_sound: Option<PathBuf>,
    /// The launcher's own logo, and the Windows icon made from it.
    logo: Option<PathBuf>,
    icon: Option<PathBuf>,
    #[serde(default)]
    groups: Vec<Group>,
    /// What the launcher calls its user.
    name: Option<String>,
    language: Option<String>,
    /// The language last picked in the setup wizard. Picking another one there changes ours.
    setup_language: Option<String>,
    /// Whether the questions of the first start were answered.
    #[serde(default)]
    introduced: bool,
}

struct Launcher {
    dir: PathBuf,
    library: Mutex<Library>,
    /// Steam runs its games itself, so those have no process of ours.
    running: Mutex<HashMap<String, Option<Arc<Mutex<Child>>>>>,
}

#[derive(Serialize)]
struct GameView {
    #[serde(flatten)]
    game: Game,
    running: bool,
    missing: bool,
    /// False for Unity projects that haven't been built: those only open in the editor.
    playable: bool,
    /// Can go into a setup for friends.
    shareable: bool,
    /// Brings its own achievements.
    achievements: bool,
    /// Where it comes from: "Godot", "Unity", "Unreal" or "Steam".
    source: Option<&'static str>,
    /// The description to show: ours, or else the project's.
    about: Option<String>,
    /// What the game's own info file says.
    info: Option<info::Info>,
    /// What "delete files" would move to the Recycle Bin.
    files: Vec<PathBuf>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View {
    games: Vec<GameView>,
    godot_path: Option<PathBuf>,
    avatar: Option<PathBuf>,
    library_background: Option<PathBuf>,
    start_sound: Option<PathBuf>,
    logo: Option<PathBuf>,
    groups: Vec<Group>,
    autostart: bool,
    importable: usize,
    name: Option<String>,
    language: Option<String>,
    introduced: bool,
}

#[derive(Serialize)]
struct Skipped {
    path: String,
    reason: String,
}

#[derive(Default, Serialize)]
struct AddResult {
    added: Vec<String>,
    /// Games that a .zip brought a new version of.
    updated: Vec<String>,
    skipped: Vec<Skipped>,
}

fn since_epoch() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

fn same_path(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| {
        p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
    };
    key(a) == key(b)
}

impl Launcher {
    fn open(dir: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(dir.join("images"))?;
        let file = dir.join("library.json");
        let library = match fs::read_to_string(&file) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(library) => library,
                Err(_) => {
                    // Keep an unreadable library instead of overwriting it.
                    let backup = format!("library.broken-{}.json", since_epoch().as_secs());
                    fs::rename(&file, dir.join(backup))?;
                    Library::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Library::default(),
            Err(e) => return Err(e),
        };
        let launcher = Self { dir, library: Mutex::new(library), running: Mutex::default() };
        {
            // Pick up art that games added or changed since last time.
            let mut library = launcher.library.lock().unwrap();
            let mut changed = false;
            for game in &mut library.games {
                changed |= launcher.sync_art(game);
            }
            if changed {
                let _ = launcher.save(&library);
            }
        }
        Ok(launcher)
    }

    /// Copies the art a game ships with, if it has any. Returns whether something changed.
    fn sync_art(&self, game: &mut Game) -> bool {
        let background = game_art(game, "background");
        let cover = game_art(game, "cover");
        self.sync_image(&format!("{}-game", game.id), background, &mut game.game_background)
            | self.sync_image(&format!("{}-gamecover", game.id), cover, &mut game.game_cover)
    }

    fn sync_image(&self, name: &str, source: Option<PathBuf>, current: &mut Option<PathBuf>) -> bool {
        let Some(source) = source else { return false };
        let modified = fs::metadata(&source).and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH);
        let stamp = modified.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let target = self.dir.join("images").join(format!("{name}-{stamp}.{}", extension(&source)));
        if current.as_ref() == Some(&target) && target.is_file() {
            return false;
        }
        if fs::copy(source, &target).is_err() {
            return false;
        }
        if let Some(old) = current.replace(target.clone()).filter(|old| *old != target) {
            let _ = fs::remove_file(old);
        }
        true
    }

    /// Copies a picked image into the launcher's own folder.
    fn keep_image(&self, source: &Path, name: &str) -> Result<PathBuf> {
        if !IMAGES.contains(&extension(source).as_str()) {
            return Err("Pick a PNG, JPG, WebP, GIF or BMP image.".into());
        }
        self.keep_file(source, name)
    }

    fn keep_file(&self, source: &Path, name: &str) -> Result<PathBuf> {
        let ext = extension(source);
        let name = format!("{name}-{}.{ext}", since_epoch().as_millis());
        let target = self.dir.join("images").join(name);
        fs::copy(source, &target).map_err(|e| format!("Couldn't copy that file: {e}"))?;
        Ok(target)
    }

    fn save(&self, library: &Library) -> Result<()> {
        let text = serde_json::to_string_pretty(library).map_err(|e| e.to_string())?;
        let tmp = self.dir.join("library.json.tmp");
        fs::write(&tmp, text)
            .and_then(|_| fs::rename(&tmp, self.dir.join("library.json")))
            .map_err(|e| format!("Couldn't save your library: {e}"))
    }

    fn edit_game(&self, id: &str, edit: impl FnOnce(&mut Game) -> Result<()>) -> Result<()> {
        let mut library = self.library.lock().unwrap();
        edit(library.games.iter_mut().find(|g| g.id == id).ok_or(NO_GAME)?)?;
        self.save(&library)
    }

    fn game(&self, id: &str) -> Result<Game> {
        let library = self.library.lock().unwrap();
        library.games.iter().find(|g| g.id == id).cloned().ok_or(NO_GAME.into())
    }

    /// The Godot editor: the one chosen in Settings, or whichever can be found.
    fn godot(&self) -> Option<PathBuf> {
        let saved = self.library.lock().unwrap().godot_path.clone();
        if let Some(path) = saved.filter(|p| p.is_file()) {
            return Some(path);
        }
        let found = godot::find_editor()?;
        let mut library = self.library.lock().unwrap();
        library.godot_path = Some(found.clone());
        let _ = self.save(&library);
        Some(found)
    }

    fn make_icon(&self, id: &str, kind: Kind, path: &Path) -> Option<PathBuf> {
        let target = |ext: &str| self.dir.join("images").join(format!("{id}-icon.{ext}"));
        match kind {
            Kind::Exe => {
                let target = target("png");
                icon::save_exe_icon(path, &target)?;
                Some(target)
            }
            Kind::Project | Kind::Unreal => {
                // Unreal keeps a project's thumbnail next to the .uproject under the same name.
                let source = match kind {
                    Kind::Project => godot::project_icon(path)?,
                    _ => path.with_extension("png"),
                };
                let target = target(&extension(&source));
                fs::copy(source, &target).ok()?;
                Some(target)
            }
            Kind::Unity => {
                let target = target("png");
                icon::save_exe_icon(&engines::unity_build(path)?, &target)?;
                Some(target)
            }
            Kind::Pck | Kind::Steam => None,
        }
    }

    fn new_game(&self, id: &str, name: String, kind: Kind, path: PathBuf) -> Game {
        Game {
            id: id.into(),
            name,
            icon: self.make_icon(id, kind, &path),
            kind,
            path,
            args: String::new(),
            cover: None,
            background: None,
            game_background: None,
            game_cover: None,
            font: None,
            steam_id: None,
            description: None,
            favorite: false,
            folder: None,
            section: None,
            added: since_epoch().as_secs(),
            last_played: None,
            play_seconds: 0,
            shop_id: None,
            shop_build: None,
            shop_text: serde_json::Value::Null,
        }
    }

    fn add_steam(&self, app_ids: Vec<u32>) -> Result<AddResult> {
        let root = steam::root().ok_or(NO_STEAM)?;
        let stamp = since_epoch().as_micros();
        let mut added = vec![];
        for found in steam::installed(&root).into_iter().filter(|g| app_ids.contains(&g.app_id)) {
            if self.library.lock().unwrap().games.iter().any(|g| g.steam_id == Some(found.app_id)) {
                continue;
            }
            let id = format!("{stamp:x}-s{}", found.app_id);
            let mut game = self.new_game(&id, found.name, Kind::Steam, found.folder);
            game.steam_id = Some(found.app_id);
            game.play_seconds = found.play_seconds;
            game.last_played = found.last_played;
            self.sync_art(&mut game);
            self.library.lock().unwrap().games.push(game);
            added.push(id);
        }
        self.save(&self.library.lock().unwrap())?;
        Ok(AddResult { added, ..Default::default() })
    }

    /// Puts a game into the library, with its icon and art.
    fn register(&self, id: &str, kind: Kind, path: PathBuf) {
        let mut game = self.new_game(id, game_name(kind, &path), kind, path);
        self.sync_art(&mut game);
        self.library.lock().unwrap().games.push(game);
    }

    /// Picks up what a new version of a game changed.
    fn replace(&self, id: &str, kind: Kind, path: PathBuf) -> Result<()> {
        self.edit_game(id, |game| {
            game.kind = kind;
            game.path = path;
            game.icon = self.make_icon(id, kind, &game.path).or(game.icon.take());
            self.sync_art(game);
            Ok(())
        })
    }

    /// Adds a game the shop downloaded, just like a dropped .zip. Returns its id and whether it
    /// was in the library already.
    fn add_from_shop(&self, file: &Path, listing: &Listing) -> Result<(String, bool)> {
        let (id, updated) = match archive::unpack(self, file, Some(listing))? {
            Unpacked::New(kind, path) => {
                let id = format!("{:x}-shop", since_epoch().as_micros());
                self.register(&id, kind, path);
                (id, false)
            }
            Unpacked::Update(id, kind, path) => {
                self.replace(&id, kind, path)?;
                (id, true)
            }
        };
        self.edit_game(&id, |game| {
            if !updated {
                game.name = listing.title.into();
            }
            game.shop_id = Some(listing.id.into());
            game.shop_build = Some(listing.build.into());
            game.shop_text = listing.description.clone();
            Ok(())
        })?;
        Ok((id, updated))
    }

    fn add(&self, paths: Vec<PathBuf>) -> Result<AddResult> {
        let mut result = AddResult::default();
        let stamp = since_epoch().as_micros();
        for (index, dropped) in paths.into_iter().enumerate() {
            let known = |path: &Path| {
                self.library.lock().unwrap().games.iter().any(|g| same_path(&g.path, path))
            };
            let found = if extension(&dropped) == "zip" && dropped.is_file() {
                match archive::unpack(self, &dropped, None) {
                    Ok(Unpacked::New(kind, path)) => Ok((kind, path)),
                    Ok(Unpacked::Update(id, kind, path)) => {
                        self.replace(&id, kind, path)?;
                        result.updated.push(id);
                        continue;
                    }
                    Err(reason) => Err(reason),
                }
            } else {
                identify(&dropped)
            };
            let (kind, path) = match found {
                Ok((_, path)) if known(&path) => {
                    let reason = "It's already in your library.".into();
                    result.skipped.push(Skipped { path: dropped.display().to_string(), reason });
                    continue;
                }
                Ok(found) => found,
                Err(reason) => {
                    result.skipped.push(Skipped { path: dropped.display().to_string(), reason });
                    continue;
                }
            };
            let id = format!("{stamp:x}-{index}");
            self.register(&id, kind, path);
            result.added.push(id);
        }
        self.save(&self.library.lock().unwrap())?;
        Ok(result)
    }

    /// Where games from .zip files and from friends' setups are kept.
    fn games_folder(&self) -> PathBuf {
        self.dir.join("games")
    }

    /// The folder a game has to itself, if it is in our own games folder.
    fn own_folder(&self, path: &Path) -> Option<PathBuf> {
        let games = self.games_folder();
        path.ancestors().find(|folder| folder.parent() == Some(&games)).map(Into::into)
    }

    /// The files that make up a game.
    fn files_of(&self, game: &Game) -> Vec<PathBuf> {
        match self.own_folder(&game.path) {
            Some(folder) if folder.is_dir() => vec![folder],
            _ => game_files(game.kind, &game.path),
        }
    }

    /// Projects Godot knows about that aren't in the library yet.
    fn importable(&self) -> Vec<PathBuf> {
        let projects = godot::known_projects();
        let library = self.library.lock().unwrap();
        let known = |p: &PathBuf| library.games.iter().any(|g| same_path(&g.path, p));
        projects.into_iter().filter(|p| !known(p)).collect()
    }
}

/// Works out what the user handed us: an engine project, an exported game or a .pck.
fn identify(path: &Path) -> Result<(Kind, PathBuf)> {
    if path.is_dir() {
        if path.join("project.godot").is_file() {
            return Ok((Kind::Project, path.into()));
        }
        if engines::is_unity_project(path) {
            return Ok((Kind::Unity, path.into()));
        }
        if let Some(project) = engines::unreal_project(path) {
            return Ok((Kind::Unreal, project));
        }
        let mut games: Vec<PathBuf> = fs::read_dir(path)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|entry| entry.path())
            .filter(|p| p.is_file() && extension(p) == "exe" && !is_helper(p))
            .collect();
        return match games.len() {
            1 => Ok((Kind::Exe, games.remove(0))),
            0 => Err("No .exe, Godot, Unity or Unreal project in that folder.".into()),
            _ => Err("That folder has several .exe files. Add the game's .exe itself.".into()),
        };
    }
    if !path.is_file() {
        return Err("That file doesn't exist.".into());
    }
    match extension(path).as_str() {
        "godot" => Ok((Kind::Project, path.parent().ok_or("Invalid path.")?.into())),
        "exe" => Ok((Kind::Exe, path.into())),
        "uproject" => Ok((Kind::Unreal, path.into())),
        "pck" => {
            let exe = path.with_extension("exe");
            Ok(if exe.is_file() { (Kind::Exe, exe) } else { (Kind::Pck, path.into()) })
        }
        _ => Err("Only .exe, .zip, .pck, project.godot and .uproject files can be added.".into()),
    }
}

fn game_folder(kind: Kind, path: &Path) -> Option<&Path> {
    match kind {
        Kind::Project | Kind::Unity | Kind::Steam => Some(path),
        Kind::Exe | Kind::Pck | Kind::Unreal => path.parent(),
    }
}

/// A game can bring its own art: `bgl.png` or `launcher_background.png` for the background and
/// `mil.png` or `launcher_cover.png` for the cover (or .jpg, .webp...) in its folder. Godot projects can also use their boot splash, and Steam games
/// use the art Steam already keeps on this PC.
fn game_art(game: &Game, what: &str) -> Option<PathBuf> {
    let folder = game_folder(game.kind, &game.path)?;
    let from_source = || match (game.kind, what) {
        (Kind::Project, "background") => godot::splash(&game.path),
        (Kind::Steam, "background") => steam::hero(&steam::root()?, game.steam_id?),
        (Kind::Steam, _) => steam::cover(&steam::root()?, game.steam_id?),
        _ => None,
    };
    let names: &[&str] = if what == "background" { &["bgl", "launcher_background"] } else { &["mil", "launcher_cover"] };
    names
        .iter()
        .flat_map(|name| IMAGES.iter().map(move |ext| folder.join(format!("{name}.{ext}"))))
        .find(|file| file.is_file())
        .or_else(from_source)
        .filter(|file| file.is_file() && IMAGES.contains(&extension(file).as_str()))
}

/// The files that make up a game: a project's folder, or an .exe with what belongs to it.
/// Steam games have none here, because Steam has to uninstall those.
fn game_files(kind: Kind, path: &Path) -> Vec<PathBuf> {
    let files = match kind {
        Kind::Steam => vec![],
        Kind::Exe => [vec![path.into()], engines::exe_files(path)].concat(),
        Kind::Unreal => path.parent().map(PathBuf::from).into_iter().collect(),
        Kind::Project | Kind::Unity | Kind::Pck => vec![path.into()],
    };
    files.into_iter().filter(|file| file.exists()).collect()
}

fn description(game: &Game) -> Option<String> {
    let own = || match game.kind {
        Kind::Project => godot::project_setting(&game.path, "config/description"),
        Kind::Unreal => engines::unreal_description(&game.path),
        _ => None,
    }
    .or_else(|| info::read(game_folder(game.kind, &game.path)?)?.description);
    game.description.clone().or_else(own).filter(|text| !text.is_empty())
}

/// Folders that hold far more than one game, so they must never be deleted as "the game".
fn is_shared_folder(path: &Path) -> bool {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return true };
    path.parent().is_none()
        || home.ancestors().any(|folder| same_path(folder, path))
        || ["Desktop", "Documents", "Downloads", "OneDrive"].iter().any(|n| same_path(&home.join(n), path))
}

/// Programs that ship next to a game but aren't the game.
fn is_helper(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    ["console", "unins", "crashhandler"].iter().any(|word| name.contains(word))
}

fn game_name(kind: Kind, path: &Path) -> String {
    let file_name = match kind {
        Kind::Project => match godot::project_setting(path, "config/name") {
            Some(name) if !name.trim().is_empty() => return name,
            _ => path.file_name(),
        },
        Kind::Unity => match engines::unity_name(path) {
            Some(name) => return name,
            None => path.file_name(),
        },
        _ => path.file_stem(),
    };
    file_name.unwrap_or_default().to_string_lossy().replace(['_', '-'], " ")
}

/// Splits launch options on spaces, keeping "quoted parts" together.
fn split_args(text: &str) -> Vec<String> {
    let mut args = vec![];
    let mut current: Option<String> = None;
    let mut quoted = false;
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
            current.get_or_insert_default();
        } else if c.is_whitespace() && !quoted {
            args.extend(current.take());
        } else {
            current.get_or_insert_default().push(c);
        }
    }
    args.extend(current);
    args
}

fn spawn(command: &mut Command) -> Result<Child> {
    command.spawn().map_err(|e| match e.raw_os_error() {
        Some(740) => {
            "This game asks for administrator rights, so the launcher can't start it.".into()
        }
        _ => format!("Windows couldn't start it: {e}"),
    })
}

#[tauri::command(async)]
fn get_library(launcher: State<Launcher>) -> View {
    let godot_path = launcher.godot();
    let importable = launcher.importable().len();
    let running: Vec<String> = launcher.running.lock().unwrap().keys().cloned().collect();
    // Copied first, because looking at the games' files can take a moment.
    let games = launcher.library.lock().unwrap().games.clone();
    let games = games
        .into_iter()
        .map(|game| GameView {
            running: running.contains(&game.id),
            missing: match game.kind {
                Kind::Project => !game.path.join("project.godot").is_file(),
                Kind::Unity => !engines::is_unity_project(&game.path),
                Kind::Steam => !game.path.is_dir(),
                Kind::Exe | Kind::Pck | Kind::Unreal => !game.path.is_file(),
            },
            shareable: share::can_share(&game),
            achievements: achievements::existing_folder(&game).is_some(),
            playable: game.kind != Kind::Unity || engines::unity_build(&game.path).is_some(),
            source: match game.kind {
                Kind::Exe => engines::of_exe(&game.path),
                Kind::Project | Kind::Pck => Some("Godot"),
                Kind::Unity => Some("Unity"),
                Kind::Unreal => Some("Unreal"),
                Kind::Steam => Some("Steam"),
            },
            about: description(&game),
            info: game_folder(game.kind, &game.path).filter(|_| game.kind != Kind::Steam).and_then(info::read),
            files: launcher.files_of(&game),
            game,
        })
        .collect();
    let library = launcher.library.lock().unwrap();
    View {
        games,
        godot_path,
        avatar: library.avatar.clone(),
        library_background: library.library_background.clone(),
        start_sound: library.start_sound.clone(),
        logo: library.logo.clone(),
        groups: library.groups.clone(),
        autostart: autostart::enabled(),
        importable,
        name: library.name.clone(),
        language: library.language.clone(),
        introduced: library.introduced,
    }
}

#[tauri::command(async)]
fn add_games(launcher: State<Launcher>, paths: Vec<PathBuf>) -> Result<AddResult> {
    launcher.add(paths)
}

#[tauri::command(async)]
fn import_projects(launcher: State<Launcher>) -> Result<AddResult> {
    launcher.add(launcher.importable())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SteamView {
    app_id: u32,
    name: String,
    cover: Option<PathBuf>,
    added: bool,
}

#[tauri::command(async)]
fn list_steam(app: AppHandle, launcher: State<Launcher>) -> Result<Vec<SteamView>> {
    let root = steam::root().ok_or(NO_STEAM)?;
    // Lets the picker show the covers Steam keeps on this PC.
    let _ = app.asset_protocol_scope().allow_directory(steam::art_folder(&root), true);
    let known: Vec<u32> = launcher.library.lock().unwrap().games.iter().filter_map(|g| g.steam_id).collect();
    Ok(steam::installed(&root)
        .into_iter()
        .map(|game| SteamView {
            cover: steam::cover(&root, game.app_id),
            added: known.contains(&game.app_id),
            app_id: game.app_id,
            name: game.name,
        })
        .collect())
}

#[tauri::command(async)]
fn import_steam(launcher: State<Launcher>, app_ids: Vec<u32>) -> Result<AddResult> {
    launcher.add_steam(app_ids)
}

#[tauri::command(async)]
fn update_game(
    launcher: State<Launcher>,
    id: String,
    name: String,
    description: Option<String>,
    font: Option<String>,
    args: String,
) -> Result<()> {
    if name.trim().is_empty() {
        return Err("Give the game a name.".into());
    }
    launcher.edit_game(&id, |g| {
        g.name = name.trim().into();
        g.font = font;
        g.description = description.map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
        g.args = args.trim().into();
        Ok(())
    })
}

#[tauri::command(async)]
fn set_favorite(launcher: State<Launcher>, id: String, favorite: bool) -> Result<()> {
    launcher.edit_game(&id, |g| {
        g.favorite = favorite;
        Ok(())
    })
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Slot {
    Cover,
    Background,
}

/// Sets a game's cover or background, or clears it when there's no source.
#[tauri::command(async)]
fn set_image(launcher: State<Launcher>, id: String, slot: Slot, source: Option<PathBuf>) -> Result<()> {
    launcher.edit_game(&id, |g| {
        let (label, current) = match slot {
            Slot::Cover => ("cover", &mut g.cover),
            Slot::Background => ("background", &mut g.background),
        };
        let image = source.map(|s| launcher.keep_image(&s, &format!("{}-{label}", g.id))).transpose()?;
        if let Some(old) = std::mem::replace(current, image) {
            let _ = fs::remove_file(old);
        }
        Ok(())
    })
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Custom {
    Avatar,
    LibraryBackground,
    StartSound,
    Logo,
}

/// Sets, or with no source removes, one of the launcher's own pictures or sounds.
#[tauri::command(async)]
fn set_custom(launcher: State<Launcher>, slot: Custom, source: Option<PathBuf>) -> Result<()> {
    let keep = |source: PathBuf| match slot {
        Custom::Avatar => launcher.keep_image(&source, "avatar"),
        Custom::LibraryBackground => launcher.keep_image(&source, "library"),
        Custom::Logo => launcher.keep_image(&source, "logo"),
        Custom::StartSound if SOUNDS.contains(&extension(&source).as_str()) => {
            launcher.keep_file(&source, "start-sound")
        }
        Custom::StartSound => Err("Pick an MP3, WAV, OGG, FLAC or M4A sound.".into()),
    };
    let file = source.map(keep).transpose()?;
    let mut library = launcher.library.lock().unwrap();
    let current = match slot {
        Custom::Avatar => &mut library.avatar,
        Custom::LibraryBackground => &mut library.library_background,
        Custom::StartSound => &mut library.start_sound,
        Custom::Logo => &mut library.logo,
    };
    let old = std::mem::replace(current, file);
    launcher.save(&library)?;
    if let Some(old) = old {
        let _ = fs::remove_file(old);
    }
    Ok(())
}

/// Uses a 256 pixel PNG as the launcher's icon, or goes back to its own.
#[tauri::command(async)]
fn set_icon(window: WebviewWindow, launcher: State<Launcher>, png: Option<Vec<u8>>) -> Result<()> {
    let icon = match png {
        Some(png) => {
            // A new name each time, because Windows remembers icons by their path.
            let file = launcher.dir.join("images").join(format!("icon-{}.ico", since_epoch().as_millis()));
            fs::write(&file, logo::ico(&png)).map_err(|e| format!("Couldn't save the icon: {e}"))?;
            Some(file)
        }
        None => None,
    };
    let old = {
        let mut library = launcher.library.lock().unwrap();
        let old = std::mem::replace(&mut library.icon, icon.clone());
        launcher.save(&library)?;
        old
    };
    show_icon(&window, icon.as_deref());
    logo::set_on_shortcuts(icon.as_deref()).map_err(|e| format!("Couldn't change the shortcuts: {e}"))?;
    if let Some(old) = old {
        let _ = fs::remove_file(old);
    }
    Ok(())
}

fn show_icon(window: &WebviewWindow, icon: Option<&Path>) {
    if let (Ok(handle), Ok(exe)) = (window.hwnd(), std::env::current_exe()) {
        logo::set_on_window(handle.0 as isize, icon.unwrap_or(&exe));
    }
}

fn edit_library<T>(launcher: &Launcher, edit: impl FnOnce(&mut Library) -> Result<T>) -> Result<T> {
    let mut library = launcher.library.lock().unwrap();
    let result = edit(&mut library)?;
    launcher.save(&library)?;
    Ok(result)
}

/// Changes whatever is given: the user's name, the language, or that the intro is done.
#[tauri::command(async)]
fn set_profile(
    launcher: State<Launcher>,
    name: Option<String>,
    language: Option<String>,
    introduced: Option<bool>,
) -> Result<()> {
    edit_library(&launcher, |l| {
        if let Some(name) = name {
            l.name = Some(name.trim().to_string()).filter(|name| !name.is_empty());
        }
        if let Some(language) = language.filter(|l| LANGUAGES.iter().any(|(_, known)| known == l)) {
            l.language = Some(language);
        }
        l.introduced = introduced.unwrap_or(l.introduced);
        Ok(())
    })
}

#[tauri::command(async)]
fn save_group(
    launcher: State<Launcher>,
    id: Option<String>,
    name: String,
    kind: GroupKind,
    members: Vec<String>,
) -> Result<String> {
    edit_library(&launcher, |l| l.save_group(id, &name, kind, &members))
}

#[tauri::command(async)]
fn place(launcher: State<Launcher>, ids: Vec<String>, target: Option<String>) -> Result<()> {
    edit_library(&launcher, |l| l.place(&ids, target.as_deref()))
}

#[tauri::command(async)]
fn remove_group(launcher: State<Launcher>, id: String) -> Result<()> {
    edit_library(&launcher, |l| Ok(l.remove_group(&id)))
}

#[tauri::command(async)]
fn move_section(launcher: State<Launcher>, id: String, up: bool) -> Result<()> {
    edit_library(&launcher, |l| Ok(l.move_section(&id, up)))
}

#[tauri::command(async)]
fn achievements(app: AppHandle, launcher: State<Launcher>, id: String, language: String) -> Result<Vec<Achievement>> {
    let game = launcher.game(&id)?;
    if game.kind == Kind::Steam {
        let found = steam::root().zip(game.steam_id).map(|(root, app_id)| steam::achievements(&root, app_id, &language));
        return Ok(found.unwrap_or_default());
    }
    let Some(folder) = achievements::existing_folder(&game) else { return Ok(vec![]) };
    // Lets the launcher show the icons in there.
    let _ = app.asset_protocol_scope().allow_directory(&folder, true);
    achievements::list(&folder)
}

/// Locks all of a game's own achievements again.
#[tauri::command(async)]
fn reset_achievements(launcher: State<Launcher>, id: String) -> Result<()> {
    let folder = achievements::existing_folder(&launcher.game(&id)?).ok_or("This game has no achievements of its own.")?;
    // The game still remembers them and would write them back.
    if launcher.running.lock().unwrap().contains_key(&id) {
        return Err("Close the game before resetting its achievements.".into());
    }
    achievements::reset(&folder)
}

/// Makes a setup file for friends in Downloads and shows it there.
#[tauri::command(async)]
fn make_setup(app: AppHandle, launcher: State<Launcher>, ids: Vec<String>) -> Result<PathBuf> {
    let folder = match std::env::var_os("MELII_LAUNCHER_DATA") {
        Some(dir) => dir.into(),
        None => app.path().download_dir().map_err(|e| e.to_string())?,
    };
    let file = share::create(&launcher, &ids, &folder, |step| {
        let _ = app.emit("setup-progress", step);
    })?;
    let _ = tauri_plugin_opener::reveal_item_in_dir(&file);
    Ok(file)
}

#[tauri::command(async)]
fn set_autostart(enabled: bool) -> Result<()> {
    autostart::set(enabled).map_err(|e| format!("Couldn't change the startup setting: {e}"))
}

#[tauri::command(async)]
fn relocate_game(launcher: State<Launcher>, id: String, path: PathBuf) -> Result<()> {
    let (kind, path) = identify(&path)?;
    let icon = launcher.make_icon(&id, kind, &path);
    launcher.edit_game(&id, |g| {
        g.kind = kind;
        g.path = path;
        g.steam_id = None;
        g.icon = icon.or(g.icon.take());
        launcher.sync_art(g);
        Ok(())
    })
}

/// Forgets the game and the launcher's own copies of its images. With `delete_files` the game
/// itself goes to the Recycle Bin first; if that fails, the game stays in the library.
#[tauri::command(async)]
fn remove_game(launcher: State<Launcher>, id: String, delete_files: bool) -> Result<()> {
    if delete_files {
        let game = launcher.game(&id)?;
        if launcher.running.lock().unwrap().contains_key(&id) {
            return Err("Close the game before deleting its files.".into());
        }
        let files = launcher.files_of(&game);
        if files.iter().any(|file| file.is_dir() && is_shared_folder(file)) {
            return Err("That folder holds more than this game, so the launcher won't delete it.".into());
        }
        trash::delete_all(files)
            .map_err(|e| format!("Couldn't move the files to the Recycle Bin: {e}"))?;
    }
    let mut library = launcher.library.lock().unwrap();
    if let Some(index) = library.games.iter().position(|g| g.id == id) {
        let game = library.games.remove(index);
        launcher.save(&library)?;
        let images = [game.icon, game.cover, game.background, game.game_background, game.game_cover];
        for image in images.into_iter().flatten() {
            let _ = fs::remove_file(image);
        }
    }
    Ok(())
}

#[tauri::command(async)]
fn set_godot(launcher: State<Launcher>, path: PathBuf) -> Result<()> {
    if extension(&path) != "exe" || !path.is_file() {
        return Err("Pick the Godot .exe file.".into());
    }
    let mut library = launcher.library.lock().unwrap();
    library.godot_path = Some(path);
    launcher.save(&library)
}

#[tauri::command(async)]
fn show_in_folder(launcher: State<Launcher>, id: String) -> Result<()> {
    let game = launcher.game(&id)?;
    let path = match game.kind {
        Kind::Project => game.path.join("project.godot"),
        _ => game.path,
    };
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn open_editor(launcher: State<Launcher>, id: String) -> Result<()> {
    let game = launcher.game(&id)?;
    let mut command = match game.kind {
        Kind::Project => {
            let mut c = Command::new(launcher.godot().ok_or(NO_GODOT)?);
            c.arg("--editor").arg("--path");
            c
        }
        Kind::Unity => {
            let mut c = Command::new(engines::unity_editor(&game.path)?);
            c.arg("-projectPath");
            c
        }
        Kind::Unreal => Command::new(engines::unreal_editor(&game.path)?),
        _ => return Err("This game has no project to open.".into()),
    };
    spawn(command.arg(&game.path)).map(drop)
}

#[tauri::command(async)]
fn launch_game(app: AppHandle, launcher: State<Launcher>, id: String) -> Result<()> {
    let game = launcher.game(&id)?;
    let mut folder = game_folder(game.kind, &game.path).map(PathBuf::from);
    let mut command = match game.kind {
        Kind::Exe => Command::new(&game.path),
        Kind::Project | Kind::Pck => Command::new(launcher.godot().ok_or(NO_GODOT)?),
        Kind::Unity => {
            let build = engines::unity_build(&game.path)
                .ok_or("Build this project in Unity first, into a folder inside the project.")?;
            folder = build.parent().map(PathBuf::from);
            Command::new(build)
        }
        Kind::Unreal => Command::new(engines::unreal_editor(&game.path)?),
        Kind::Steam => steam::launch_command(&steam::root().ok_or(NO_STEAM)?, game.steam_id.ok_or(NO_GAME)?),
    };
    match game.kind {
        Kind::Exe | Kind::Unity | Kind::Steam => {}
        Kind::Unreal => {
            command.arg(&game.path).arg("-game");
        }
        Kind::Project => {
            if !game.path.join(".godot").is_dir() {
                return Err("Open this project in Godot once first, so it can import its files.".into());
            }
            command.arg("--path").arg(&game.path);
        }
        Kind::Pck => {
            command.arg("--main-pack").arg(&game.path);
        }
    }
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    command.args(split_args(&game.args));

    // Before the start, so nothing the game unlocks right away is missed.
    let tracker = achievements::folder(&game).map(Tracker::new);
    let child = {
        let mut running = launcher.running.lock().unwrap();
        if running.contains_key(&id) {
            return Err("It's already running.".into());
        }
        let child = spawn(&mut command)?;
        // steam.exe only passes the message on, so its own process says nothing about the game.
        let child = (game.kind != Kind::Steam).then(|| Arc::new(Mutex::new(child)));
        running.insert(id.clone(), child.clone());
        child
    };
    let saved = launcher.edit_game(&id, |g| {
        g.last_played = Some(since_epoch().as_secs());
        Ok(())
    });
    let _ = app.emit("library-changed", ());
    thread::spawn(move || watch(app, game, child, tracker));
    saved
}

/// Steam can take a while to update a game or show a dialog before it really starts.
fn wait_for_steam(app_id: u32) -> bool {
    (0..180).any(|_| {
        thread::sleep(Duration::from_secs(1));
        steam::is_running(app_id)
    })
}

/// Tells the launcher and the player about achievements the game has just unlocked.
fn check_achievements(app: &AppHandle, id: &str, tracker: &mut Option<Tracker>) {
    let Some(new) = tracker.as_mut().and_then(Tracker::check) else { return };
    let launcher = app.state::<Launcher>();
    let _ = app.emit("achievements-changed", new.len());
    if let Ok(game) = launcher.game(id)
        && !new.is_empty()
    {
        if let Some(folder) = achievements::existing_folder(&game) {
            let _ = app.asset_protocol_scope().allow_directory(folder, true);
        }
        let language = launcher.library.lock().unwrap().language.clone();
        popup::show(app, game.name, language, new);
    }
}

/// Counts play time and follows achievements until the game closes, saving as it goes.
fn watch(app: AppHandle, game: Game, child: Option<Arc<Mutex<Child>>>, mut tracker: Option<Tracker>) {
    let Game { id, name, steam_id, .. } = game;
    let launcher = app.state::<Launcher>();
    let app_id = steam_id.unwrap_or_default();
    if child.is_none() && !wait_for_steam(app_id) {
        launcher.running.lock().unwrap().remove(&id);
        let _ = app.emit("library-changed", ());
        return;
    }
    let started = Instant::now();
    let mut counted = 0;
    let count = |counted: &mut u64| {
        let total = started.elapsed().as_secs();
        let extra = total - *counted;
        *counted = total;
        let _ = launcher.edit_game(&id, |g| {
            g.play_seconds += extra;
            Ok(())
        });
    };
    let failed = loop {
        if let Some(child) = &child {
            let status = child.lock().unwrap().try_wait();
            match status {
                Ok(None) => {}
                Ok(Some(status)) => break !status.success(),
                Err(_) => break false,
            }
        } else if !steam::is_running(app_id) {
            // Games with their own launcher drop out for a moment, so look twice.
            thread::sleep(Duration::from_secs(4));
            if !steam::is_running(app_id) {
                break false;
            }
        }
        thread::sleep(Duration::from_millis(400));
        check_achievements(&app, &id, &mut tracker);
        if started.elapsed().as_secs() >= counted + 30 {
            count(&mut counted);
        }
    };
    check_achievements(&app, &id, &mut tracker);
    count(&mut counted);
    let stopped = launcher.running.lock().unwrap().remove(&id).is_none();
    if failed && !stopped && started.elapsed() < Duration::from_secs(5) {
        let _ = app.emit("game-failed", format!("{name} closed right after starting."));
    }
    let _ = app.emit("library-changed", ());
}

#[tauri::command(async)]
fn stop_game(launcher: State<Launcher>, id: String) -> Result<()> {
    let child = match launcher.running.lock().unwrap().get(&id) {
        None => return Ok(()),
        Some(None) => return Err("Close this one in the game itself, because Steam runs it.".into()),
        Some(Some(child)) => child.clone(),
    };
    // Removing it first tells `watch` that this exit was asked for.
    launcher.running.lock().unwrap().remove(&id);
    let mut process = child.lock().unwrap();
    // Exported Unreal games start a second process, so close everything the game started.
    let closed = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &process.id().to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|output| output.status.success());
    let result = if closed { Ok(()) } else { process.kill() };
    result.map_err(|e| {
        launcher.running.lock().unwrap().insert(id, Some(child.clone()));
        format!("Couldn't close the game: {e}")
    })
}

/// MELII_LAUNCHER_DATA keeps the library somewhere else, e.g. for testing.
fn data_dir() -> Option<PathBuf> {
    std::env::var_os("MELII_LAUNCHER_DATA")
        .map(PathBuf::from)
        .or_else(|| Some(moving::current(Path::new(&std::env::var_os("APPDATA")?))))
}

pub fn run() {
    moving::from_old_name();
    // The setup wizard calls us like this once, before the launcher opens.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [flag, setup, rest @ ..] = args.as_slice()
        && flag == "--installed-from"
    {
        let with_games = rest.iter().any(|arg| arg == "--with-games");
        let number = rest.iter().skip_while(|arg| *arg != "--language").nth(1);
        let language = LANGUAGES.iter().find(|(known, _)| number.is_some_and(|n| n == known)).map(|(_, name)| *name);
        let done = data_dir().is_some_and(|dir| share::receive(dir, Path::new(setup), with_games, language).is_ok());
        std::process::exit(if done { 0 } else { 1 });
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = data_dir().ok_or("Windows has no folder for app data")?;
            app.asset_protocol_scope().allow_directory(dir.join("images"), false)?;
            app.asset_protocol_scope().allow_directory(dir.join("shop"), true)?;
            let launcher = Launcher::open(dir)?;
            let icon = launcher.library.lock().unwrap().icon.clone().filter(|file| file.is_file());
            if let (Some(icon), Some(window)) = (icon, app.get_webview_window("main")) {
                show_icon(&window, Some(&icon));
                // An update of the launcher makes new shortcuts, so check them too.
                thread::spawn(move || logo::set_on_shortcuts(Some(&icon)));
            }
            app.manage(launcher);
            app.manage(shop::Shop::default());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_library,
            add_games,
            import_projects,
            update_game,
            set_favorite,
            set_image,
            set_custom,
            set_icon,
            set_profile,
            save_group,
            place,
            remove_group,
            move_section,
            set_autostart,
            achievements,
            reset_achievements,
            make_setup,
            relocate_game,
            remove_game,
            set_godot,
            show_in_folder,
            open_editor,
            list_steam,
            import_steam,
            launch_game,
            stop_game,
            shop::get_shop,
            shop::get_preview,
            shop::install_game,
            shop::cancel_install
        ])
        .run(tauri::generate_context!())
        .expect("error while running the launcher");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_launch_options() {
        assert_eq!(split_args(r#"--a  "b c" --d="e f""#), ["--a", "b c", "--d=e f"]);
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn compares_windows_paths() {
        assert!(same_path(Path::new("C:/Games/A"), Path::new(r"c:\games\a\")));
        assert!(!same_path(Path::new("C:/Games/A"), Path::new("C:/Games/B")));
    }

    #[test]
    fn protects_shared_folders() {
        let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        for folder in [home.clone(), home.join("Documents"), home.parent().unwrap().into(), r"C:\".into()] {
            assert!(is_shared_folder(&folder), "{folder:?}");
        }
        assert!(!is_shared_folder(&home.join("Documents").join("my-game")));
    }

    #[test]
    fn opens_libraries_from_the_first_version() {
        let old = r#"{"games":[{"id":"1","name":"A","kind":"exe","path":"C:\\a.exe","args":"","icon":null,
            "cover":null,"favorite":true,"added":1,"lastPlayed":2,"playSeconds":3}],"godotPath":null}"#;
        let library: Library = serde_json::from_str(old).unwrap();
        assert!(library.games[0].favorite && library.games[0].background.is_none());
    }

    #[test]
    fn identifies_what_was_dropped() {
        let dir = std::env::temp_dir().join(format!("launcher-test-{}", since_epoch().as_nanos()));
        fs::create_dir_all(dir.join("project")).unwrap();
        for file in ["game.exe", "game.console.exe", "game.pck", "other.pck", "notes.txt", "project/project.godot"] {
            fs::write(dir.join(file), "").unwrap();
        }
        let exe = Ok((Kind::Exe, dir.join("game.exe")));
        assert_eq!(identify(&dir), exe);
        assert_eq!(identify(&dir.join("game.pck")), exe);
        assert_eq!(identify(&dir.join("other.pck")), Ok((Kind::Pck, dir.join("other.pck"))));
        let project = Ok((Kind::Project, dir.join("project")));
        assert_eq!(identify(&dir.join("project")), project);
        assert_eq!(identify(&dir.join("project").join("project.godot")), project);
        assert!(identify(&dir.join("notes.txt")).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
