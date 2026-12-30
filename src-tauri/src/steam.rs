//! Reads installed games, their art and play time from the local Steam folder.

use std::{
    fs,
    iter::Peekable,
    path::{Path, PathBuf},
    process::Command,
    str::Chars,
};
use crate::achievements::Achievement;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

pub struct SteamGame {
    pub app_id: u32,
    pub name: String,
    pub folder: PathBuf,
    pub play_seconds: u64,
    pub last_played: Option<u64>,
}

fn registry(path: &str) -> Option<RegKey> {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"Software\Valve\Steam{path}")).ok()
}

pub fn root() -> Option<PathBuf> {
    let path: String = registry("")?.get_value("SteamPath").ok()?;
    Some(PathBuf::from(path.replace('/', "\\"))).filter(|p| p.join("steam.exe").is_file())
}

pub fn art_folder(root: &Path) -> PathBuf {
    root.join("appcache").join("librarycache")
}

/// Whether Steam says the game is running right now.
pub fn is_running(app_id: u32) -> bool {
    registry(&format!(r"\Apps\{app_id}"))
        .and_then(|key| key.get_value::<u32, _>("Running").ok())
        .is_some_and(|running| running != 0)
}

pub fn launch_command(root: &Path, app_id: u32) -> Command {
    let mut command = Command::new(root.join("steam.exe"));
    command.arg("-applaunch").arg(app_id.to_string());
    command
}

pub fn cover(root: &Path, app_id: u32) -> Option<PathBuf> {
    find_art(root, app_id, &["library_600x900.jpg", "library_capsule.jpg"])
}

pub fn hero(root: &Path, app_id: u32) -> Option<PathBuf> {
    find_art(root, app_id, &["library_hero.jpg"])
}

/// Steam keeps art either right in the game's cache folder or one folder further down.
fn find_art(root: &Path, app_id: u32, names: &[&str]) -> Option<PathBuf> {
    let cache = art_folder(root);
    let game = cache.join(app_id.to_string());
    let mut folders = vec![game.clone()];
    folders.extend(fs::read_dir(&game).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    names
        .iter()
        .flat_map(|name| folders.iter().map(move |folder| folder.join(name)))
        .chain(names.iter().map(|name| cache.join(format!("{app_id}_{name}"))))
        .find(|file| file.is_file())
}

pub fn installed(root: &Path) -> Vec<SteamGame> {
    let read = |path: PathBuf| fs::read_to_string(path).map(|text| parse(&text)).unwrap_or_default();
    let libraries = read(root.join("steamapps").join("libraryfolders.vdf"));
    let mut folders: Vec<PathBuf> = libraries
        .get("libraryfolders")
        .entries()
        .filter_map(|(_, library)| library.get("path").text().map(PathBuf::from))
        .collect();
    if folders.is_empty() {
        folders.push(root.into());
    }

    let config = user_config(root).map(read).unwrap_or_default();
    let stats = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]
        .iter()
        .fold(&config, |node, key| node.get(key));

    let mut games = vec![];
    for apps in folders.iter().map(|folder| folder.join("steamapps")) {
        for entry in fs::read_dir(&apps).into_iter().flatten().flatten() {
            let file = entry.file_name().to_string_lossy().to_lowercase();
            if !file.starts_with("appmanifest_") || !file.ends_with(".acf") {
                continue;
            }
            let manifest = read(entry.path());
            let state = manifest.get("AppState");
            let (Some(app_id), Some(name), Some(folder)) =
                (state.get("appid").number(), state.get("name").text(), state.get("installdir").text())
            else {
                continue;
            };
            let folder = apps.join("common").join(folder);
            if is_tool(name) || !folder.is_dir() {
                continue;
            }
            let played = stats.get(&app_id.to_string());
            games.push(SteamGame {
                app_id: app_id as u32,
                name: name.into(),
                folder,
                play_seconds: played.get("Playtime").number().unwrap_or(0) * 60,
                last_played: played.get("LastPlayed").number().filter(|time| *time > 0),
            });
        }
    }
    games.sort_by_key(|game| game.name.to_lowercase());
    games
}

/// The settings of whoever used Steam last on this PC.
fn user_config(root: &Path) -> Option<PathBuf> {
    fs::read_dir(root.join("userdata"))
        .ok()?
        .flatten()
        .map(|user| user.path().join("config").join("localconfig.vdf"))
        .filter(|file| file.is_file())
        .max_by_key(|file| fs::metadata(file).and_then(|m| m.modified()).ok())
}

/// All achievements of a game, unlocked ones first, from the files Steam keeps on this PC.
pub fn achievements(root: &Path, app_id: u32, language: &str) -> Vec<Achievement> {
    // Steam's names for the languages. Games without a translation fall back to English.
    let language = match language {
        "de" => "german",
        "fr" => "french",
        "pl" => "polish",
        "ja" => "japanese",
        _ => "english",
    };
    let stats = root.join("appcache").join("stats");
    let read = |file: String| fs::read(stats.join(file)).map(|data| parse_binary(&data)).unwrap_or_default();
    let schema = read(format!("UserGameStatsSchema_{app_id}.bin"));
    let user = user_config(root)
        .and_then(|config| Some(config.ancestors().nth(2)?.file_name()?.to_string_lossy().into_owned()))
        .map(|user| read(format!("UserGameStats_{user}_{app_id}.bin")))
        .unwrap_or_default();

    let mut found = vec![];
    for (stat, group) in schema.get(&app_id.to_string()).get("stats").entries() {
        let state = user.get("cache").get(stat);
        let unlocked_bits = state.get("data").number().unwrap_or(0);
        for (bit, achievement) in group.get("bits").entries() {
            let display = achievement.get("display");
            let label = |key: &str| {
                let value = display.get(key);
                let own = value.get(language).text().filter(|text| !text.is_empty());
                value.text().or(own).or(value.get("english").text()).unwrap_or_default().to_string()
            };
            let unlocked = bit
                .parse::<u32>()
                .is_ok_and(|bit| bit < 32 && unlocked_bits & (1 << bit) != 0)
                .then(|| state.get("AchievementTimes").get(bit).number().unwrap_or(0));
            let hidden = display.get("hidden").text() == Some("1") && unlocked.is_none();
            let icon = display.get(if unlocked.is_some() { "icon" } else { "icon_gray" }).text();
            found.push(Achievement {
                name: label("name"),
                description: if hidden { String::new() } else { label("desc") },
                icon: icon.filter(|icon| !icon.is_empty()).map(|icon| {
                    format!("https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps/{app_id}/{icon}")
                }),
                unlocked,
                hidden,
            });
        }
    }
    found.sort_by_key(|achievement| std::cmp::Reverse(achievement.unlocked));
    found
}

fn is_tool(name: &str) -> bool {
    ["Steamworks Common", "Proton ", "Steam Linux Runtime"].iter().any(|tool| name.starts_with(tool))
}

/// Steam's own text format: nested `"key" "value"` and `"key" { ... }`.
#[derive(Debug)]
enum Vdf {
    Text(String),
    Map(Vec<(String, Vdf)>),
}

static EMPTY: Vdf = Vdf::Map(Vec::new());

impl Default for Vdf {
    fn default() -> Self {
        Vdf::Map(vec![])
    }
}

impl Vdf {
    fn get(&self, key: &str) -> &Vdf {
        self.entries().find(|(name, _)| name.eq_ignore_ascii_case(key)).map_or(&EMPTY, |(_, value)| value)
    }

    fn entries(&self) -> impl Iterator<Item = &(String, Vdf)> {
        match self {
            Vdf::Map(entries) => entries.iter(),
            Vdf::Text(_) => [].iter(),
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Vdf::Text(text) => Some(text),
            Vdf::Map(_) => None,
        }
    }

    fn number(&self) -> Option<u64> {
        self.text()?.parse().ok()
    }
}

/// The same structure in Steam's binary form. Numbers become text, like in the text form.
fn parse_binary(mut data: &[u8]) -> Vdf {
    fn take<'a>(data: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
        let (head, rest) = data.split_at_checked(count)?;
        *data = rest;
        Some(head)
    }
    fn string(data: &mut &[u8]) -> Option<String> {
        let length = data.iter().position(|byte| *byte == 0)?;
        let text = String::from_utf8_lossy(take(data, length)?).into_owned();
        take(data, 1)?;
        Some(text)
    }
    fn map(data: &mut &[u8], depth: u8) -> Vdf {
        let mut entries = vec![];
        while let Some(&[kind]) = take(data, 1) {
            if kind == 8 || depth > 20 {
                break;
            }
            let Some(key) = string(data) else { break };
            let value = match kind {
                0 => Some(map(data, depth + 1)),
                1 => string(data).map(Vdf::Text),
                2 => take(data, 4).map(|b| Vdf::Text(u32::from_le_bytes([b[0], b[1], b[2], b[3]]).to_string())),
                3 | 4 | 6 => take(data, 4).map(|_| Vdf::default()),
                7 | 10 => take(data, 8).map(|_| Vdf::default()),
                _ => None,
            };
            let Some(value) = value else { break };
            entries.push((key, value));
        }
        Vdf::Map(entries)
    }
    map(&mut data, 0)
}

fn parse(text: &str) -> Vdf {
    parse_map(&mut text.chars().peekable())
}

fn parse_map(chars: &mut Peekable<Chars>) -> Vdf {
    let mut entries = vec![];
    while let Some(Token::Text(key)) = next_token(chars) {
        match next_token(chars) {
            Some(Token::Text(value)) => entries.push((key, Vdf::Text(value))),
            Some(Token::Open) => entries.push((key, parse_map(chars))),
            _ => break,
        }
    }
    Vdf::Map(entries)
}

enum Token {
    Text(String),
    Open,
    Close,
}

fn next_token(chars: &mut Peekable<Chars>) -> Option<Token> {
    loop {
        match chars.next()? {
            '{' => return Some(Token::Open),
            '}' => return Some(Token::Close),
            '/' if chars.peek() == Some(&'/') => while chars.next().is_some_and(|c| c != '\n') {},
            '"' => {
                let mut text = String::new();
                loop {
                    match chars.next()? {
                        '"' => return Some(Token::Text(text)),
                        '\\' => match chars.next()? {
                            'n' => text.push('\n'),
                            't' => text.push('\t'),
                            c => text.push(c),
                        },
                        c => text.push(c),
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_steam_folder() {
        let root = std::env::temp_dir().join(format!("launcher-steam-{}", std::process::id()));
        let apps = root.join("steamapps");
        fs::create_dir_all(apps.join("common").join("Fun Game")).unwrap();
        let config = root.join("userdata").join("1").join("config");
        fs::create_dir_all(&config).unwrap();
        let cache = art_folder(&root).join("42").join("abc");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("library_capsule.jpg"), "x").unwrap();

        let escaped = root.display().to_string().replace('\\', "\\\\");
        fs::write(apps.join("libraryfolders.vdf"), format!("\"libraryfolders\"\n{{ \"0\" {{ \"path\" \"{escaped}\" }} }}")).unwrap();
        let manifest = |id, name| format!("\"AppState\" {{ \"appid\" \"{id}\" \"name\" \"{name}\" \"installdir\" \"Fun Game\" }}");
        fs::write(apps.join("appmanifest_42.acf"), manifest(42, "A \\\"Fun\\\" Game")).unwrap();
        fs::write(apps.join("appmanifest_228980.acf"), manifest(228980, "Steamworks Common Redistributables")).unwrap();
        fs::write(
            config.join("localconfig.vdf"),
            "\"UserLocalConfigStore\" { \"Software\" { \"Valve\" { \"Steam\" { \"apps\" { \"42\" { \"LastPlayed\" \"1700000000\" \"Playtime\" \"90\" } } } } } }",
        )
        .unwrap();

        // Two achievements, of which the second is unlocked.
        let stats = root.join("appcache").join("stats");
        fs::create_dir_all(&stats).unwrap();
        let achievement = |bit: &str, name: &str| {
            format!("\0{bit}\0\0display\0\0name\0\x01english\0{name}\0\x08\x01desc\0Do it\0\x01hidden\x001\0\x01icon\0a.jpg\0\x08\x08")
        };
        let schema = format!("\x0042\0\0stats\0\x001\0\0bits\0{}{}\x08\x08\x08\x08", achievement("0", "First"), achievement("1", "Second"));
        fs::write(stats.join("UserGameStatsSchema_42.bin"), schema).unwrap();
        fs::write(
            stats.join("UserGameStats_1_42.bin"),
            b"\0cache\0\x001\0\x02data\0\x02\0\0\0\0AchievementTimes\0\x021\0\x07\0\0\0\x08\x08\x08\x08",
        )
        .unwrap();
        let achievements = achievements(&root, 42, "de");
        assert_eq!(achievements.len(), 2);
        assert_eq!((achievements[0].name.as_str(), achievements[0].unlocked), ("Second", Some(7)));
        assert_eq!(achievements[0].description, "Do it");
        assert_eq!((achievements[1].name.as_str(), achievements[1].unlocked), ("First", None));
        assert!(achievements[1].hidden && achievements[1].description.is_empty());

        let games = installed(&root);
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].app_id, games[0].name.as_str()), (42, "A \"Fun\" Game"));
        assert_eq!((games[0].play_seconds, games[0].last_played), (5400, Some(1700000000)));
        assert_eq!(cover(&root, 42), Some(cache.join("library_capsule.jpg")));
        assert_eq!(hero(&root, 42), None);
        fs::remove_dir_all(root).unwrap();
    }
}
