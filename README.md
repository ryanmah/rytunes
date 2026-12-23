# ryTunes

A music player for the music you own, with YouTube Music, internet radio,
podcasts and streaming services alongside it. Windows, macOS and Linux.

**[Download](https://github.com/ryanmah/rytunes/releases/latest)** ·
**[User guide](https://ryanmah.github.io/rytunes/)** ·
**[Making addons](https://ryanmah.github.io/rytunes/extensions/)**

![ryTunes](docs/images/home.png)

- **Your music folder**, as albums, artists, tracks, playlists and smart
  playlists, with album pages coloured by their cover art.
- **One search** across your library and YouTube Music, plus every addon.
- **Downloads** from YouTube Music (and Qobuz or Tidal with a subscription),
  tagged and filed into your library.
- **Upgrades**: swap MP3s for lossless or hi-res copies, keeping playlists.
- **Radio and podcasts**: Radio Browser's stations, NTS, and podcasts with
  automatic downloads.
- **mVP**: a music video channel made from what you listen to, with animated
  introductions between videos.
- **Device sync** to USB players, memory cards, iPods (into their own library)
  and Innioasis Y1/Y2 players.
- **Addons**: anyone can add a source of music, in JavaScript or as a web
  service.

## Install

Get the installer for your system from the
[latest release](https://github.com/ryanmah/rytunes/releases/latest). The apps
aren't signed yet, so Windows and macOS will warn you the first time; see
[Installing](https://ryanmah.github.io/rytunes/install/) for what to do, and
for the optional helpers (yt-dlp and ffmpeg) that YouTube Music needs.

## Streaming addons

The Qobuz, Tidal and Spotify addons aren't made or approved by those services.
They use unofficial access that can stop working at any time, and downloading
from them may be against the services' terms. Read
[Streaming services](https://ryanmah.github.io/rytunes/guide/streaming/)
before using them.

## Build from source

```bash
npm install
npm run tauri dev
```

See [Building from source](https://ryanmah.github.io/rytunes/development/) for
prerequisites, tests and the project layout.

## History

ryTunes started as a fork of [Strawberry](https://github.com/strawberrymusicplayer/strawberry)
and was rewritten in Rust and Svelte on [Tauri](https://tauri.app/). The open
source projects it builds on are listed in the app under **Settings → Credits**.

## License

[GNU General Public License v3.0](LICENSE) or later.
