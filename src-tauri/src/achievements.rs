//! Achievements that games bring themselves, in an `achievements` folder next to the game:
//! `manifest.json` lists them, and the game writes what was unlocked into `progress.json`.

use crate::{Game, IMAGES, Kind, Result, extension, game_folder};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fs, io,
    path::{Component, Path, PathBuf},
    thread,
    time::Duration,
};

const MANIFEST: &str = "manifest.json";
pub const PROGRESS: &str = "progress.json";

/// One achievement as the launcher shows it, from Steam or from the game itself.
#[derive(Clone, Debug, Serialize)]
pub struct Achievement {
    pub name: String,
    pub description: String,
    /// A web address or a file on this PC.
    pub icon: Option<String>,
    /// When it was unlocked, in seconds since 1970; 0 if the time isn't known.
    pub unlocked: Option<u64>,
    /// Still a secret.
    pub hidden: bool,
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    achievements: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    title: Option<String>,
    /// Some games call the title this instead.
    name: Option<String>,
    description: Option<String>,
    icon: Option<String>,
    #[serde(default)]
    hidden: bool,
}

#[derive(Deserialize)]
struct Progress {
    #[serde(default)]
    unlocked: HashMap<String, Value>,
}

/// Where a game would keep its achievements. Steam games have Steam's.
pub fn folder(game: &Game) -> Option<PathBuf> {
    (game.kind != Kind::Steam).then(|| game_folder(game.kind, &game.path).map(|folder| folder.join("achievements")))?
}

/// The same, but only if the game really has some.
pub fn existing_folder(game: &Game) -> Option<PathBuf> {
    folder(game).filter(|folder| folder.join(MANIFEST).is_file())
}

fn unreadable(file: &str, error: impl std::fmt::Display) -> String {
    format!("Couldn't read the achievements ({file}): {error}")
}

fn parse<'a, T: Deserialize<'a>>(text: &'a str) -> serde_json::Result<T> {
    // Some editors put an invisible mark at the start of the file.
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
}

/// What is unlocked, and when. No file yet means nothing is.
fn parse_progress(text: Option<&str>) -> serde_json::Result<HashMap<String, u64>> {
    let Some(text) = text else { return Ok(HashMap::new()) };
    let progress: Progress = parse(text)?;
    Ok(progress
        .unlocked
        .into_iter()
        .filter_map(|(id, value)| {
            let time = match value {
                Value::Null | Value::Bool(false) => return None,
                Value::String(text) => timestamp(&text).unwrap_or(0),
                Value::Number(number) => number.as_f64().unwrap_or(0.0) as u64,
                _ => 0,
            };
            Some((id, time))
        })
        .collect())
}

fn read_progress(folder: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(folder.join(PROGRESS)) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn progress(folder: &Path) -> Result<HashMap<String, u64>> {
    let mut attempts = 0;
    loop {
        let result = read_progress(folder)
            .map_err(|e| unreadable(PROGRESS, e))
            .and_then(|text| parse_progress(text.as_deref()).map_err(|e| unreadable(PROGRESS, e)));
        // The game may be writing the file right now, so try a few times.
        if result.is_ok() || attempts == 4 {
            return result;
        }
        attempts += 1;
        thread::sleep(Duration::from_millis(50));
    }
}

/// An icon has to be an image inside the folder, wherever the manifest came from.
fn icon(folder: &Path, name: &str) -> Option<String> {
    let path = Path::new(name);
    let inside = path.components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    let file = folder.join(path);
    let image = IMAGES.contains(&extension(path).as_str()) || extension(path) == "svg";
    (inside && image && file.is_file()).then(|| file.to_string_lossy().into_owned())
}

/// All achievements with their ids, the ones unlocked last first, then the rest in the game's order.
fn load(folder: &Path) -> Result<Vec<(String, Achievement)>> {
    let text = fs::read_to_string(folder.join(MANIFEST)).map_err(|e| unreadable(MANIFEST, e))?;
    let manifest: Manifest = parse(&text).map_err(|e| unreadable(MANIFEST, e))?;
    let progress = progress(folder)?;
    let mut list: Vec<_> = manifest
        .achievements
        .into_iter()
        .map(|entry| {
            let unlocked = progress.get(&entry.id).copied();
            let hidden = entry.hidden && unlocked.is_none();
            // A secret doesn't give away its name or picture either.
            let shown = |text: Option<String>| text.filter(|_| !hidden);
            let achievement = Achievement {
                name: shown(Some(entry.title.or(entry.name).unwrap_or_else(|| entry.id.clone()))).unwrap_or_default(),
                description: shown(entry.description).unwrap_or_default(),
                icon: shown(entry.icon).and_then(|name| icon(folder, &name)),
                unlocked,
                hidden,
            };
            (entry.id, achievement)
        })
        .collect();
    list.sort_by_key(|(_, achievement)| Reverse(achievement.unlocked));
    Ok(list)
}

pub fn list(folder: &Path) -> Result<Vec<Achievement>> {
    Ok(load(folder)?.into_iter().map(|(_, achievement)| achievement).collect())
}

/// Locks everything again.
pub fn reset(folder: &Path) -> Result<()> {
    let part = folder.join("progress.json.tmp");
    fs::write(&part, "{\"unlocked\": {}}\n")
        .and_then(|_| fs::rename(&part, folder.join(PROGRESS)))
        .map_err(|e| format!("Couldn't reset the achievements: {e}"))
}

/// Follows a game's progress while it runs.
pub struct Tracker {
    folder: PathBuf,
    text: Option<String>,
    /// `None` until the file could be read once.
    unlocked: Option<HashSet<String>>,
    missing: bool,
}

impl Tracker {
    pub fn new(folder: PathBuf) -> Self {
        let mut tracker = Self { folder, text: None, unlocked: None, missing: true };
        tracker.check();
        tracker
    }

    /// Looks at the file again. `None` means nothing changed; otherwise the newly unlocked ones.
    pub fn check(&mut self) -> Option<Vec<Achievement>> {
        let text = read_progress(&self.folder).ok()?;
        // Some games delete the file for a moment to replace it, so believe that only the second time.
        if text.is_none() && !std::mem::replace(&mut self.missing, true) {
            return None;
        }
        self.missing = text.is_none();
        if self.unlocked.is_some() && text == self.text {
            return None;
        }
        // Half written: the next look will get it.
        let now: HashSet<String> = parse_progress(text.as_deref()).ok()?.into_keys().collect();
        self.text = text;
        let before = self.unlocked.replace(now.clone())?;
        let new: HashSet<_> = now.difference(&before).collect();
        if new.is_empty() {
            return Some(vec![]);
        }
        let list = load(&self.folder).unwrap_or_default();
        Some(list.into_iter().rev().filter(|(id, _)| new.contains(id)).map(|(_, achievement)| achievement).collect())
    }
}

/// Seconds since 1970 of a time like `2026-12-30T14:30:00Z` or `2026-12-30T15:30:00.5+01:00`.
/// Without a zone at the end it counts as UTC.
fn timestamp(text: &str) -> Option<u64> {
    let (date, time) = text.trim().split_once(['T', 't', ' '])?;
    let mut date = date.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let (clock, zone) = time.split_at(time.find(['Z', 'z', '+', '-']).unwrap_or(time.len()));
    let mut clock = clock.split(':').map(|part| part.split('.').next()?.parse::<i64>().ok());
    let (hour, minute) = (clock.next()??, clock.next()??);
    let second = clock.next().unwrap_or(Some(0))?;
    let valid = (1970..10_000).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (0..24).contains(&hour)
        && (0..60).contains(&minute)
        && (0..=60).contains(&second);
    if !valid {
        return None;
    }
    let offset = match zone.get(1..).filter(|zone| !zone.is_empty()) {
        Some(zone) => {
            let digits = zone.replace(':', "");
            let minutes = digits.get(..2)?.parse::<i64>().ok()? * 60 + digits.get(2..4).unwrap_or("0").parse::<i64>().ok()?;
            if text.contains('+') { minutes } else { -minutes }
        }
        None => 0,
    };
    // Days since 1970, counting years from March so the leap day comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + (minute - offset) * 60 + second).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_times() {
        assert_eq!(timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(timestamp("2026-12-30T14:30:00Z"), Some(1_798_641_000));
        assert_eq!(timestamp("2026-12-30T15:30:00.25+01:00"), Some(1_798_641_000));
        assert_eq!(timestamp("2026-12-30T09:00:00-0530"), Some(1_798_641_000));
        assert_eq!(timestamp("2024-02-29 12:00:00"), Some(1_709_208_000));
        for wrong in ["", "soon", "2026-13-01T00:00:00Z", "2026-12-30", "2026-12-30T1", "T", "2026-12-30T10:00:00+é"] {
            assert_eq!(timestamp(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn follows_a_game() {
        let root = std::env::temp_dir().join(format!("launcher-achievements-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = root.join("achievements");
        fs::create_dir_all(folder.join("icons")).unwrap();
        fs::write(folder.join("icons/a.png"), "png").unwrap();
        fs::write(root.join("private.png"), "png").unwrap();
        let manifest = r#"{"game_id": "x", "achievements": [
            {"id": "a", "name": "First", "description": "Do it", "icon": "icons/a.png", "hidden": false},
            {"id": "b", "title": "Secret", "description": "Shh", "icon": "icons/a.png", "hidden": true},
            {"id": "c", "icon": "../private.png"}]}"#;
        fs::write(folder.join(MANIFEST), format!("\u{feff}{manifest}")).unwrap();
        let save = |text: &str| fs::write(folder.join(PROGRESS), text).unwrap();

        let mut tracker = Tracker::new(folder.clone());
        let all = list(&folder).unwrap();
        assert_eq!(all.len(), 3);
        assert!(all.iter().all(|a| a.unlocked.is_none()));
        assert!(all[0].icon.as_ref().unwrap().ends_with("a.png"));
        assert!(all[1].hidden && all[1].name.is_empty() && all[1].description.is_empty() && all[1].icon.is_none());
        assert_eq!((all[2].name.as_str(), all[2].icon.as_ref()), ("c", None));

        assert!(tracker.check().is_none());
        save(r#"{"unlocked": {"b": "2026-12-30T14:30:00Z"}}"#);
        let new = tracker.check().unwrap();
        assert_eq!((new.len(), new[0].name.as_str(), new[0].unlocked), (1, "Secret", Some(1_798_641_000)));
        assert_eq!(list(&folder).unwrap()[0].name, "Secret");
        assert!(tracker.check().is_none());

        save(r#"{"unlocked": {"b": "2026-1"#); // half written
        assert!(tracker.check().is_none());
        assert!(list(&folder).unwrap_err().contains(PROGRESS));
        fs::remove_file(folder.join(PROGRESS)).unwrap(); // about to be replaced
        assert!(tracker.check().is_none());
        save(r#"{"unlocked": {"b": "2026-12-30T14:30:00Z", "a": true, "unknown": "x"}}"#);
        let new = tracker.check().unwrap();
        assert_eq!((new.len(), new[0].name.as_str(), new[0].unlocked), (1, "First", Some(0)));

        reset(&folder).unwrap();
        assert_eq!(tracker.check().unwrap().len(), 0);
        assert_eq!(parse::<Value>(&fs::read_to_string(folder.join(PROGRESS)).unwrap()).unwrap(), serde_json::json!({"unlocked": {}}));
        save(r#"{"unlocked": {"a": "2026-12-30T14:30:00Z"}}"#);
        assert_eq!(tracker.check().unwrap().len(), 1); // again after a reset
        fs::remove_dir_all(root).unwrap();
    }
}
