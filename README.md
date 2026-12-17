# ryTunes (Rust + Tauri)

A rebuild of ryTunes as a native Rust app with a web UI, following the ryTunes design handoff.

**Prototype status:** music folder scanning, the Albums grid and list views, album pages
with colours pulled from the cover art, playback with a play queue, shuffle and repeat,
search, and settings for the music folder. The other sidebar screens are placeholders.

## Layout

| Path | What |
| --- | --- |
| `src-tauri/src/library.rs` | Folder scan (walkdir + lofty tags) into SQLite; albums are grouped on the fly |
| `src-tauri/src/covers.rs` | Embedded or folder cover art, resized and cached; palette for the backdrop |
| `src-tauri/src/player.rs` | Playback thread (rodio + symphonia): queue, seek, volume, shuffle, repeat |
| `src-tauri/src/lib.rs` | Tauri commands, events and the `cover://` image protocol |
| `src/` | Svelte 5 UI: `components/` per screen, `lib/api.ts` for the Rust calls, `app.css` for design tokens |

Data lives in the platform app-data folder (`com.ryanmah.rytunes`), separate from Strawberry's
settings and database.

## Develop

Linux needs `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev libasound2-dev`.

```bash
npm install
npm run tauri dev           # hot-reloading dev build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build         # installers in src-tauri/target/release/bundle
```

Set `RYTUNES_MUSIC_DIR` to pick the music folder on first run (otherwise the system Music folder).

This lives on the `rytunes-tauri` branch of ryanmah/strawberry, apart from the C++ app on
`youtube-music`. Pushing to `rytunes-tauri` builds Windows, Linux and macOS installers in
GitHub Actions and publishes them as pre-releases tagged `rust-build-N`, so they never
replace the C++ app's `build-N` releases or reach its updater.
