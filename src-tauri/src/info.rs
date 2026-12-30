//! What a game says about itself in a text file called `info` next to it:
//!
//! ```text
//! review: 3,5
//! Developer: Melii
//! Release Date: 30 December 2026
//! Description: Optional, and may go on for several lines.
//! ```

use serde::Serialize;
use std::{fs, path::Path};

/// Names an info file can have.
pub const FILES: [&str; 3] = ["info.txt", "info.md", "info"];
/// Nobody writes this much, so anything longer isn't meant for us.
pub const LARGEST: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Info {
    /// Stars, from 0 to 5.
    pub review: Option<f32>,
    pub developer: Option<String>,
    pub released: Option<String>,
    pub description: Option<String>,
}

/// Windows' editor can also save as UTF-16.
fn decode(bytes: &[u8]) -> String {
    let wide = |read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|pair| read([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').into(),
    }
}

/// "3,5", "3.5" or "3.5/5"
fn stars(text: &str) -> Option<f32> {
    let number = text.split(['/', ' ']).next()?.replace(',', ".");
    number.parse::<f32>().ok().filter(|stars| stars.is_finite()).map(|stars| stars.clamp(0.0, 5.0))
}

pub fn parse(bytes: &[u8]) -> Info {
    let mut info = Info::default();
    let mut describing = false;
    for line in decode(bytes).lines().map(str::trim) {
        let (key, value) = line.split_once(':').unwrap_or(("", line));
        let value = value.trim();
        let filled = Some(value.to_string()).filter(|text| !text.is_empty());
        let was_describing = std::mem::take(&mut describing);
        match key.trim().to_lowercase().as_str() {
            "review" | "rating" | "stars" => info.review = stars(value),
            "developer" => info.developer = filled,
            "release date" | "released" | "release" => info.released = filled,
            "description" => {
                info.description = filled;
                describing = true;
            }
            _ if was_describing => {
                let text = info.description.get_or_insert_default();
                *text = format!("{text}\n{line}");
                describing = true;
            }
            _ => {}
        }
    }
    info.description = info.description.map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    info
}

/// The info file in a game's folder.
pub fn read(folder: &Path) -> Option<Info> {
    let file = FILES.iter().map(|name| folder.join(name)).find(|file| file.is_file())?;
    if fs::metadata(&file).ok()?.len() > LARGEST {
        return None;
    }
    Some(parse(&fs::read(file).ok()?)).filter(|info| *info != Info::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_info_files() {
        let info = parse(b"review: 3,5\r\nDeveloper: Melii\r\nRelease Date: 30 December 2026");
        assert_eq!(info.review, Some(3.5));
        assert_eq!((info.developer.as_deref(), info.released.as_deref()), (Some("Melii"), Some("30 December 2026")));
        let info = parse("\u{feff}REVIEW : 9/5\nDescription: One\n\nTwo: more\nDeveloper:\n".as_bytes());
        assert_eq!((info.review, info.description.as_deref(), info.developer), (Some(5.0), Some("One\n\nTwo: more"), None));
        let wide: Vec<u8> = "\u{feff}review: 4".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(parse(&wide).review, Some(4.0));
        assert_eq!(parse(b"review: great\nhello"), Info::default());
    }
}
