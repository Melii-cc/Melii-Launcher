//! The shop: games listed in catalog.json that are downloaded when someone wants them.
//!
//! An entry either names a GitHub `repository`, whose latest release has the game as a .zip, or
//! brings its own `downloadUrl`. The list itself comes from the launcher's repository so that new
//! games don't need a new launcher; the copy built in here is used when that can't be reached.

use crate::{
    Launcher, Result,
    archive::Listing,
    preview::{self, Preview},
    since_epoch,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, State};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

const BUILT_IN: &str = include_str!("../../catalog.json");
const ONLINE: &str = "https://raw.githubusercontent.com/Melii-cc/Melii-Launcher/main/catalog.json";
/// GitHub answers only 60 questions an hour, so what it said is kept for a while.
const FRESH: Duration = Duration::from_secs(600);
const CANCELLED: &str = "The download was cancelled.";

#[derive(Deserialize)]
struct Catalog {
    games: Vec<Entry>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    id: String,
    title: String,
    #[serde(default)]
    category: String,
    /// A text, or one for each language.
    #[serde(default)]
    description: Value,
    cover_url: Option<String>,
    /// "owner/name" on GitHub.
    repository: Option<String>,
    download_url: Option<String>,
    version: Option<String>,
    sha256: Option<String>,
    /// The game's .exe inside the .zip, for those with several.
    executable: Option<String>,
}

/// What there is to download for an entry right now.
#[derive(Clone, Debug, PartialEq)]
struct Offer {
    url: String,
    sha256: Option<String>,
    size: Option<u64>,
    published: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    id: String,
    title: String,
    category: String,
    description: Value,
    cover_url: Option<String>,
    version: Option<String>,
    size: Option<u64>,
    published: Option<String>,
    /// Changes with every new version. An installed game remembers the one it came from.
    build: Option<String>,
    /// Why it can't be downloaded at the moment.
    problem: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Progress {
    id: String,
    unpacking: bool,
    done: u64,
    total: Option<u64>,
}

#[derive(Serialize)]
pub struct Installed {
    id: String,
    updated: bool,
}

#[derive(Default)]
pub struct Shop {
    items: Mutex<Option<(Instant, Vec<Item>)>>,
    /// Where each game's .zip is, and which build.
    offers: Mutex<HashMap<String, (String, String)>>,
    /// Downloads that are going on, with their cancel switch.
    installs: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

/// MELII_LAUNCHER_CATALOG uses a file as the catalog, for testing.
fn test_catalog() -> Option<PathBuf> {
    env::var_os("MELII_LAUNCHER_CATALOG").map(PathBuf::from)
}

fn agent() -> Agent {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    Agent::config_builder()
        .tls_config(tls)
        .https_only(!cfg!(test) && test_catalog().is_none())
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent("Melii-Launcher")
        .build()
        .into()
}

fn unreachable(error: ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(403 | 429) => "GitHub needs a break. Try again in a while.".into(),
        ureq::Error::StatusCode(404) => "This game has no download yet.".into(),
        _ => "The shop can't be reached. Check your internet connection.".into(),
    }
}

fn simple(text: &str, more: &str) -> bool {
    !text.is_empty() && !text.starts_with('.') && text.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c))
}

fn parse(text: &str) -> Option<Vec<Entry>> {
    let mut games = serde_json::from_str::<Catalog>(text).ok()?.games;
    // The id becomes a folder name.
    games.retain(|entry| simple(&entry.id, "-_"));
    Some(games)
}

fn catalog(agent: &Agent) -> Vec<Entry> {
    let text = match test_catalog() {
        Some(file) => fs::read_to_string(file).ok(),
        None => agent.get(ONLINE).call().ok().and_then(|mut answer| answer.body_mut().read_to_string().ok()),
    };
    text.and_then(|text| parse(&text)).or_else(|| parse(BUILT_IN)).unwrap_or_default()
}

/// The .zip of a GitHub release. GitHub knows its SHA-256 by itself.
fn from_release(release: &Value) -> Option<Offer> {
    let asset = release["assets"].as_array()?.iter().find(|asset| {
        asset["name"].as_str().is_some_and(|name| name.to_lowercase().ends_with(".zip"))
    })?;
    Some(Offer {
        url: asset["browser_download_url"].as_str()?.into(),
        sha256: asset["digest"].as_str().and_then(|digest| digest.strip_prefix("sha256:")).map(Into::into),
        size: asset["size"].as_u64(),
        published: asset["updated_at"].as_str().map(Into::into),
    })
}

fn offer(agent: &Agent, entry: &Entry) -> Result<Offer> {
    let mut found = if let Some(url) = &entry.download_url {
        Offer { url: url.clone(), sha256: None, size: None, published: None }
    } else {
        let repository = entry.repository.as_deref().unwrap_or_default();
        if repository.split('/').count() != 2 || !repository.split('/').all(|part| simple(part, "-_.")) {
            return Err("This game has no download yet.".into());
        }
        let text = agent
            .get(format!("https://api.github.com/repos/{repository}/releases/latest"))
            .header("Accept", "application/vnd.github+json")
            .call()
            .and_then(|mut answer| answer.body_mut().read_to_string())
            .map_err(unreachable)?;
        let release = serde_json::from_str(&text).unwrap_or_default();
        from_release(&release).ok_or("This game has no download yet.")?
    };
    if let Some(sha256) = &entry.sha256 {
        found.sha256 = Some(sha256.clone());
    }
    Ok(found)
}

fn build_of(entry: &Entry, offer: &Offer) -> String {
    offer.sha256.clone().map(|hash| hash.to_lowercase()).or(entry.version.clone()).unwrap_or(offer.url.clone())
}

fn item(entry: &Entry, offer: Result<Offer>) -> Item {
    let found = offer.as_ref().ok();
    Item {
        id: entry.id.clone(),
        title: entry.title.clone(),
        category: entry.category.clone(),
        description: entry.description.clone(),
        cover_url: entry.cover_url.clone(),
        version: entry.version.clone(),
        size: found.and_then(|offer| offer.size),
        published: found.and_then(|offer| offer.published.clone()),
        build: found.map(|offer| build_of(entry, offer)),
        problem: offer.err(),
    }
}

/// Saves the file at `url` and checks that it arrived whole and unchanged.
fn download(agent: &Agent, offer: &Offer, to: &Path, cancelled: &AtomicBool, mut progress: impl FnMut(u64, Option<u64>)) -> Result<()> {
    let stopped = |error: std::io::Error| format!("The download stopped: {error}");
    let answer = agent.get(&offer.url).call().map_err(unreachable)?;
    let expected = answer.body().content_length();
    let total = expected.or(offer.size);
    let mut from = answer.into_body().into_reader();
    let mut file = File::create(to).map_err(stopped)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    let (mut done, mut told) = (0, None::<Instant>);
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        if told.is_none_or(|at| at.elapsed() > Duration::from_millis(100)) {
            progress(done, total);
            told = Some(Instant::now());
        }
        let count = from.read(&mut buffer).map_err(stopped)?;
        if count == 0 {
            break;
        }
        file.write_all(&buffer[..count]).map_err(stopped)?;
        hash.update(&buffer[..count]);
        done += count as u64;
    }
    let hash: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    let whole = expected.is_none_or(|size| size == done);
    if !whole || offer.sha256.as_ref().is_some_and(|wanted| !wanted.eq_ignore_ascii_case(&hash)) {
        return Err("The download is damaged. Try again.".into());
    }
    progress(done, Some(done));
    Ok(())
}

/// A place for the .zip. Leftovers of launchers that were closed while downloading go.
fn temporary_file(id: &str) -> Result<PathBuf> {
    let folder = env::temp_dir().join("melii-launcher-shop");
    fs::create_dir_all(&folder).map_err(|e| format!("The download stopped: {e}"))?;
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        let age = entry.metadata().and_then(|data| data.modified()).ok().and_then(|time| time.elapsed().ok());
        if age.is_some_and(|age| age > Duration::from_secs(24 * 3600)) {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(folder.join(format!("{id}-{}.zip", since_epoch().as_nanos())))
}

fn install(launcher: &Launcher, entry: &Entry, cancelled: &AtomicBool, progress: impl Fn(Progress)) -> Result<Installed> {
    let agent = agent();
    // Asked again, because a new version may have come out since the shop was opened.
    let offer = offer(&agent, entry)?;
    let file = temporary_file(&entry.id)?;
    let tell = |unpacking, done, total| progress(Progress { id: entry.id.clone(), unpacking, done, total });
    let result = download(&agent, &offer, &file, cancelled, |done, total| tell(false, done, total)).and_then(|_| {
        if cancelled.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        tell(true, 0, None);
        launcher.add_from_shop(&file, &Listing {
            id: &entry.id,
            title: &entry.title,
            build: &build_of(entry, &offer),
            executable: entry.executable.as_deref(),
            description: &entry.description,
        })
    });
    let _ = fs::remove_file(file);
    result.map(|(id, updated)| Installed { id, updated })
}

#[tauri::command(async)]
pub fn get_shop(shop: State<Shop>, again: bool) -> Vec<Item> {
    if let Some((at, items)) = &*shop.items.lock().unwrap()
        && !again
        && at.elapsed() < FRESH
    {
        return items.clone();
    }
    let agent = agent();
    let entries = catalog(&agent);
    let items: Vec<Item> = thread::scope(|scope| {
        let asked: Vec<_> = entries.iter().map(|entry| (entry, scope.spawn(|| offer(&agent, entry)))).collect();
        let mut offers = shop.offers.lock().unwrap();
        asked
            .into_iter()
            .map(|(entry, answer)| {
                let offer = answer.join().unwrap();
                if let Ok(found) = &offer {
                    offers.insert(entry.id.clone(), (found.url.clone(), build_of(entry, found)));
                }
                item(entry, offer)
            })
            .collect()
    });
    // Problems may be over in a moment, so they aren't kept.
    if items.iter().all(|item| item.problem.is_none()) {
        *shop.items.lock().unwrap() = Some((Instant::now(), items.clone()));
    }
    items
}

/// The pictures and facts of a game that `get_shop` listed.
#[tauri::command(async)]
pub fn get_preview(launcher: State<Launcher>, shop: State<Shop>, id: String) -> Preview {
    if !simple(&id, "-_") {
        return Preview::default();
    }
    let offer = shop.offers.lock().unwrap().get(&id).cloned();
    let offer = offer.as_ref().map(|(url, build)| (url.as_str(), build.as_str()));
    preview::get(&agent(), &launcher.dir.join("shop").join(id), offer)
}

#[tauri::command(async)]
pub fn install_game(app: AppHandle, launcher: State<Launcher>, shop: State<Shop>, id: String) -> Result<Installed> {
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut installs = shop.installs.lock().unwrap();
        if installs.contains_key(&id) {
            return Err("This game is already being downloaded.".into());
        }
        installs.insert(id.clone(), cancelled.clone());
    }
    let entry = catalog(&agent()).into_iter().find(|entry| entry.id == id);
    let result = entry.ok_or("This game has no download yet.".into()).and_then(|entry| {
        install(&launcher, &entry, &cancelled, |step| {
            if !cancelled.load(Ordering::Relaxed) {
                let _ = app.emit("shop-progress", step);
            }
        })
    });
    // After cancelling, another download may have taken this one's place.
    let mut installs = shop.installs.lock().unwrap();
    if installs.get(&id).is_some_and(|current| Arc::ptr_eq(current, &cancelled)) {
        installs.remove(&id);
    }
    result
}

#[tauri::command]
pub fn cancel_install(shop: State<Shop>, id: String) {
    if let Some(cancelled) = shop.installs.lock().unwrap().remove(&id) {
        cancelled.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::BufRead, io::BufReader, net::TcpListener};

    /// Serves `body` once for every item, claiming the given length.
    fn serve(body: &'static [u8], lengths: Vec<usize>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/game.zip", listener.local_addr().unwrap());
        thread::spawn(move || {
            for length in lengths {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                while lines.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n").unwrap();
                stream.write_all(body).unwrap();
            }
        });
        url
    }

    #[test]
    fn checks_downloads() {
        let file = env::temp_dir().join(format!("launcher-shop-{}.zip", std::process::id()));
        let url = serve(b"hello", vec![5, 5, 9, 5]);
        let good = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let offer = |hash: &str| Offer { url: url.clone(), sha256: Some(hash.into()), size: None, published: None };
        let (on, off) = (AtomicBool::new(true), AtomicBool::new(false));
        let mut last = (0, None);
        download(&agent(), &offer(&good.to_uppercase()), &file, &off, |done, total| last = (done, total)).unwrap();
        assert_eq!((fs::read(&file).unwrap(), last), (b"hello".to_vec(), (5, Some(5))));
        assert!(download(&agent(), &offer("00"), &file, &off, |_, _| {}).unwrap_err().contains("damaged"));
        assert!(download(&agent(), &offer(good), &file, &off, |_, _| {}).is_err(), "cut off half way");
        assert_eq!(download(&agent(), &offer(good), &file, &on, |_, _| {}).unwrap_err(), CANCELLED);
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn reads_the_catalog_and_releases() {
        let games = parse(BUILT_IN).unwrap();
        assert!(games.iter().any(|game| game.id == "sanskrit" && game.category == "melii"));
        let odd = r#"{"games": [{"id": "../up", "title": "Bad"}, {"id": "ok", "title": "Good", "downloadUrl": "https://x/y.zip"}]}"#;
        let odd = parse(odd).unwrap();
        assert_eq!((odd.len(), odd[0].id.as_str()), (1, "ok"));
        assert!(parse("<html>").is_none());
        let release = serde_json::json!({"assets": [
            {"name": "notes.txt", "browser_download_url": "https://x/notes.txt"},
            {"name": "Game.ZIP", "browser_download_url": "https://x/Game.ZIP", "size": 7, "digest": "sha256:ab", "updated_at": "2026-12-30T01:52:47Z"},
        ]});
        let found = from_release(&release).unwrap();
        assert_eq!((found.url.as_str(), found.sha256.as_deref(), found.size), ("https://x/Game.ZIP", Some("ab"), Some(7)));
        assert!(from_release(&serde_json::json!({"message": "Not Found"})).is_none());
    }
}
