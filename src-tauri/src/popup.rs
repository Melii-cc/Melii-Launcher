//! The small notification in the corner of the screen when a game unlocks an achievement.
//! It is a window of its own, so it shows on top of the game without taking the focus from it.

use crate::achievements::Achievement;
use serde_json::json;
use std::{sync::Mutex, thread, time::Duration};
use tauri::{AppHandle, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "popup";
const SIZE: (f64, f64) = (400.0, 112.0);
/// Including the time the page needs to fade in and out; see src/popup.ts.
const SHOWN: Duration = Duration::from_millis(5600);
/// One at a time.
static TURN: Mutex<()> = Mutex::new(());

pub fn show(app: &AppHandle, game: String, language: Option<String>, unlocked: Vec<Achievement>) {
    let app = app.clone();
    thread::spawn(move || {
        let _turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
        for achievement in unlocked {
            let content = json!({ "game": game, "language": language, "name": achievement.name, "icon": achievement.icon });
            if let Ok(window) = open(&app, &content.to_string()) {
                thread::sleep(SHOWN);
                let _ = window.destroy();
                thread::sleep(Duration::from_millis(200)); // until its name is free again
            }
        }
    });
}

fn open(app: &AppHandle, content: &str) -> tauri::Result<tauri::WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("popup.html".into()))
        .title("Melii Launcher")
        .initialization_script(format!("window.POPUP = {content};"))
        .inner_size(SIZE.0, SIZE.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    if let Some(monitor) = window.primary_monitor()? {
        let area = monitor.work_area();
        let size = window.outer_size()?;
        window.set_position(PhysicalPosition::new(
            area.position.x + area.size.width as i32 - size.width as i32,
            area.position.y + area.size.height as i32 - size.height as i32,
        ))?;
    }
    window.set_ignore_cursor_events(true)?;
    window.show()?;
    Ok(window)
}
