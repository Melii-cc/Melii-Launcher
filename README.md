# Melii Launcher

A pretty launcher for Windows that keeps your Godot games and other games in one place.

## What it can do

- Add games by dropping them in: `.exe`, `.pck`, `.zip`, and Godot, Unity or Unreal projects
- Import installed Steam games
- Covers, backgrounds, title fonts, folders, sections and favorites
- Local achievements for Godot games, with notifications while you play
- Make one setup file that installs the launcher together with your games for a friend
- English, German, French, Polish and Japanese

## Achievements

Put an `achievements` folder next to the exported game with a `manifest.json`:

```json
{
  "achievements": [
    { "id": "first_steps", "title": "First Steps", "description": "Started the game.", "icon": "first_steps.png" }
  ]
}
```

The game writes what is unlocked to `achievements/progress.json`:

```json
{ "unlocked": { "first_steps": "2026-12-30T14:30:00Z" } }
```

## Building it

You need [Node.js](https://nodejs.org), [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools.

```
npm install
npm run tauri dev
npm run tauri build
```

The setup ends up in `src-tauri/target/release/bundle/nsis`.

Made with [Tauri](https://tauri.app).
