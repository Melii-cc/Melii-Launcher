# Melii Launcher

A pretty launcher for Windows that keeps your Godot games and other games in one place.

## What it can do

- Add games by dropping them in: `.exe`, `.pck`, `.zip`, and Godot, Unity or Unreal projects
- A shop to download games from, straight into the library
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

`name` works in place of `title`.

## Files a game can bring along

Put these next to the game's `.exe` (or in the project folder). Pictures can be png, jpg, webp, gif and so on.

| File | Used for |
| --- | --- |
| `mil.png` | The game's picture in the library and the shop, best square |
| `bgl.png` | The large picture on the game's own page |
| `info.txt` | Review, developer and release date |

```
review: 3,5
Developer: Melii
Release Date: 30 December 2026
Description: Optional
```

The review goes from 0 to 5 stars. For games in the shop, all three come out of the newest release.

## Shop

The shop shows the games in [catalog.json](catalog.json). To add one, give it an entry:

| Field | Meaning |
| --- | --- |
| `id` | Lowercase letters, numbers and dashes. Never change it later. |
| `title`, `description` | What the shop shows. The description can be a text or one for each language. |
| `category` | `melii` or `other` |
| `coverUrl` | Address of a picture, only used if the game has no `mil` |
| `repository` | A public GitHub repository like `Melii-cc/Sanskrit`. The `.zip` of its latest release is downloaded. |
| `downloadUrl`, `sha256`, `version` | In place of `repository`, for a `.zip` somewhere else |
| `executable` | Only for a `.zip` with several `.exe` files, like `Game/Game.exe` |

The launcher reads the catalog from the `main` branch of this repository, which only works while the repository is public. Otherwise it uses the one that was built in.

## Building it

You need [Node.js](https://nodejs.org), [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools.

```
npm install
npm run tauri dev
npm run tauri build
```

The setup ends up in `src-tauri/target/release/bundle/nsis`.

Made with [Tauri](https://tauri.app).
