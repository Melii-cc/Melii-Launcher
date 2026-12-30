//! Pictures and facts of games in the shop. They are inside the game's .zip, so only those few
//! parts of it are fetched, and kept until a new version comes out.

use crate::{IMAGES, extension, info, info::Info};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use ureq::{Agent, ResponseExt};
use zip::ZipArchive;

const CHUNK: u64 = 512 * 1024;
const LARGEST_PICTURE: u64 = 20 * 1024 * 1024;
/// Marks a folder that has everything there was.
const DONE: &str = "complete";

#[derive(Clone, Default, Serialize)]
pub struct Preview {
    /// `mil`: stands for the game in lists.
    icon: Option<PathBuf>,
    /// `bgl`: the large picture on the game's own page.
    background: Option<PathBuf>,
    info: Option<Info>,
}

/// A file on a web server, read in parts.
struct Remote<'a> {
    agent: &'a Agent,
    url: String,
    size: u64,
    at: u64,
    chunks: HashMap<u64, Vec<u8>>,
}

impl<'a> Remote<'a> {
    fn open(agent: &'a Agent, url: &str) -> io::Result<Self> {
        let answer = agent.get(url).header("Range", "bytes=0-0").call().map_err(io::Error::other)?;
        let range = answer.headers().get("content-range").and_then(|range| range.to_str().ok());
        let size = range.and_then(|range| range.rsplit('/').next()?.parse().ok());
        let size = size.filter(|_| answer.status() == 206).ok_or_else(|| io::Error::other("no partial downloads"))?;
        // Where GitHub's redirect ended, so that the next parts need no detour.
        let url = answer.get_uri().to_string();
        Ok(Self { agent, url, size, at: 0, chunks: HashMap::new() })
    }

    fn chunk(&mut self, index: u64) -> io::Result<&[u8]> {
        if !self.chunks.contains_key(&index) {
            let from = index * CHUNK;
            let to = (from + CHUNK).min(self.size) - 1;
            let request = self.agent.get(&self.url).header("Range", format!("bytes={from}-{to}"));
            let mut answer = request.call().map_err(io::Error::other)?;
            if answer.status() != 206 {
                return Err(io::Error::other("no partial downloads"));
            }
            let bytes = answer.body_mut().read_to_vec().map_err(io::Error::other)?;
            if bytes.len() as u64 != to - from + 1 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.chunks.insert(index, bytes);
        }
        Ok(&self.chunks[&index])
    }
}

impl Read for Remote<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.size || buffer.is_empty() {
            return Ok(0);
        }
        let (index, start) = (self.at / CHUNK, (self.at % CHUNK) as usize);
        let part = &self.chunk(index)?[start..];
        let count = part.len().min(buffer.len());
        buffer[..count].copy_from_slice(&part[..count]);
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for Remote<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(step) => self.size.checked_add_signed(step),
            SeekFrom::Current(step) => self.at.checked_add_signed(step),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// Whether a file in a .zip is one of ours, and what to call it.
fn wanted(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if info::FILES.contains(&name.as_str()) {
        return Some("info.txt".into());
    }
    let ext = extension(path);
    let picture = ["mil", "bgl"].contains(&name.strip_suffix(&format!(".{ext}"))?) && IMAGES.contains(&ext.as_str());
    picture.then_some(name)
}

/// Takes the pictures and the info file out of a .zip.
fn pick(source: impl Read + Seek, to: &Path) -> io::Result<()> {
    let mut zip = ZipArchive::new(source).map_err(io::Error::other)?;
    // For each of them the one closest to the outside, like when the game is installed.
    let mut found: HashMap<String, (usize, usize)> = HashMap::new();
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).map_err(io::Error::other)?;
        let Some(path) = entry.enclosed_name().filter(|path| !path.starts_with("__MACOSX")) else { continue };
        let Some(name) = wanted(&path).filter(|_| entry.is_file()) else { continue };
        let limit = if name == "info.txt" { info::LARGEST } else { LARGEST_PICTURE };
        let depth = path.components().count();
        if entry.size() <= limit && found.get(&name).is_none_or(|(known, _)| depth < *known) {
            found.insert(name, (depth, index));
        }
    }
    for (name, (_, index)) in found {
        let entry = zip.by_index(index).map_err(io::Error::other)?;
        io::copy(&mut entry.take(LARGEST_PICTURE), &mut fs::File::create(to.join(name))?)?;
    }
    Ok(())
}

fn read(folder: &Path) -> Preview {
    let picture = |name: &str| IMAGES.iter().map(|ext| folder.join(format!("{name}.{ext}"))).find(|file| file.is_file());
    Preview { icon: picture("mil"), background: picture("bgl"), info: info::read(folder) }
}

/// The preview of the build at `url`. Without one, whatever was kept last.
pub fn get(agent: &Agent, kept: &Path, offer: Option<(&str, &str)>) -> Preview {
    let folders = || fs::read_dir(kept).into_iter().flatten().flatten().map(|entry| entry.path());
    let last = || folders().find(|folder| folder.join(DONE).is_file()).map(|folder| read(&folder)).unwrap_or_default();
    let Some((url, build)) = offer else { return last() };
    let hash: String = Sha256::digest(build).iter().take(10).map(|byte| format!("{byte:02x}")).collect();
    let folder = kept.join(hash);
    if !folder.join(DONE).is_file() {
        let _ = fs::remove_dir_all(&folder);
        let load = || {
            fs::create_dir_all(&folder)?;
            pick(Remote::open(agent, url)?, &folder)?;
            fs::write(folder.join(DONE), "")
        };
        if load().is_err() {
            let _ = fs::remove_dir_all(&folder);
            return last();
        }
        for old in folders().filter(|old| *old != folder) {
            let _ = fs::remove_dir_all(old);
        }
    }
    read(&folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn picks_pictures_and_info() {
        let mut zip = ZipWriter::new(Cursor::new(vec![]));
        for (name, content) in [
            ("Game/deep/mil.png", "wrong"),
            ("Game/MIL.PNG", "icon"),
            ("Game/bgl.webp", "background"),
            ("Game/info.txt", "review: 2"),
            ("Game/million.png", "no"),
            ("Game/bgl.exe", "no"),
            ("__MACOSX/mil.png", "no"),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        let folder = std::env::temp_dir().join(format!("launcher-preview-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        pick(zip.finish().unwrap(), &folder).unwrap();
        let preview = read(&folder);
        assert_eq!(fs::read(preview.icon.unwrap()).unwrap(), b"icon");
        assert_eq!(fs::read(preview.background.unwrap()).unwrap(), b"background");
        assert_eq!(preview.info.unwrap().review, Some(2.0));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
        fs::remove_dir_all(folder).unwrap();
    }
}
