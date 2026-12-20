# Building from source

ryTunes is a [Tauri 2](https://tauri.app/) app: a Rust core (playback,
library, downloads, device sync) with a [Svelte 5](https://svelte.dev/)
interface.

## Prerequisites

- [Rust](https://rustup.rs/) 1.80 or newer
- [Node.js](https://nodejs.org/) 22 or newer
- Linux only: `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev libayatana-appindicator3-dev libasound2-dev patchelf`

## Build and run

```bash
git clone https://github.com/ryanmah/rytunes.git
cd rytunes
npm install
npm run tauri dev       # a hot-reloading development build
npm run tauri build     # installers in src-tauri/target/release/bundle
```

Set `RYTUNES_MUSIC_DIR` to choose the music folder on first run.

## Tests

```bash
cargo test --manifest-path src-tauri/Cargo.toml
npx svelte-check --tsconfig ./tsconfig.app.json
```

## Layout

| Path | What |
|---|---|
| `src-tauri/src/lib.rs` | Tauri commands and events, app state |
| `src-tauri/src/library.rs` | Music folder scan and the SQLite library |
| `src-tauri/src/player.rs` | Playback (rodio + Symphonia): queue, seek, shuffle, repeat |
| `src-tauri/src/youtube/` | YouTube Music browsing and yt-dlp downloads |
| `src-tauri/src/addons/` | The addon host: web addons and the QuickJS runtime for zip addons |
| `src-tauri/src/sync.rs`, `ipod/`, `innioasis.rs` | Device sync, iPod libraries, Innioasis firmware |
| `src-tauri/src/upgrade.rs` | Matching and quality checks for library upgrades |
| `src-tauri/src/mcp.rs`, `assistant.rs` | The Claude assistant and its MCP server |
| `src/` | The Svelte interface: `components/` per screen, `lib/api.ts` for calls into Rust |
| `addons/` | The addons shipped with each release |
| `examples/` | Example addons |
| `docs/` | This site ([MkDocs](https://www.mkdocs.org/) with Material) |

## Releases

Every push to `main` builds Windows, macOS and Linux installers in GitHub
Actions and publishes them, with the addon zips, as a release tagged
`rust-build-N`. The in-app updater reads those releases.

## The docs

To preview this site:

```bash
pip install -r docs/requirements.txt
mkdocs serve
```

It's published to GitHub Pages when `docs/` or `mkdocs.yml` change on `main`.

## Contributing

Issues and pull requests are welcome at
[github.com/ryanmah/rytunes](https://github.com/ryanmah/rytunes). ryTunes is
licensed under the [GPL-3.0](https://github.com/ryanmah/rytunes/blob/main/LICENSE);
contributions are accepted under the same licence.
