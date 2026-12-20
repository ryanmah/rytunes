// The open-source projects behind ryTunes. The full list of components
// (every Rust crate and npm package in the app) is credits.json, made by
// scripts/credits.py from the real dependency trees.

export interface Credit { name: string; license: string; url: string; note: string }
export interface CreditGroup { title: string; intro?: string; items: Credit[] }

export const creditGroups: CreditGroup[] = [
  {
    title: 'Where ryTunes comes from',
    items: [
      { name: 'Strawberry Music Player', license: 'GPL-3.0', url: 'https://github.com/strawberrymusicplayer/strawberry', note: 'ryTunes began as a fork of Strawberry. This version is a new app in Rust and Svelte, built in Strawberry’s spirit.' },
      { name: 'Clementine', license: 'GPL-3.0', url: 'https://github.com/clementine-player/Clementine', note: 'The player Strawberry was forked from.' },
    ],
  },
  {
    title: 'Built with',
    items: [
      { name: 'Tauri', license: 'Apache-2.0 OR MIT', url: 'https://github.com/tauri-apps/tauri', note: 'The app framework: windows, menus and the bridge between Rust and the interface.' },
      { name: 'Svelte', license: 'MIT', url: 'https://github.com/sveltejs/svelte', note: 'The interface.' },
      { name: 'Rust', license: 'MIT OR Apache-2.0', url: 'https://github.com/rust-lang/rust', note: 'The language the engine is written in, with its standard library.' },
      { name: 'rodio and cpal', license: 'MIT OR Apache-2.0 · Apache-2.0', url: 'https://github.com/RustAudio/rodio', note: 'Audio playback and sound output.' },
      { name: 'Symphonia', license: 'MPL-2.0', url: 'https://github.com/pdeljanov/Symphonia', note: 'Decodes FLAC, MP3, AAC, ALAC, WAV, Ogg and more. Used unmodified; its source is at the link.' },
      { name: 'Opus (libopus)', license: 'BSD-3-Clause', url: 'https://opus-codec.org', note: 'Opus decoding, by Xiph.Org and contributors, through opusic-sys and symphonia-adapter-libopus.' },
      { name: 'SQLite', license: 'Public domain', url: 'https://sqlite.org', note: 'The library database, through rusqlite.' },
      { name: 'QuickJS', license: 'MIT', url: 'https://bellard.org/quickjs/', note: 'Runs zip addons’ JavaScript, by Fabrice Bellard and Charlie Gordon, through rquickjs.' },
      { name: 'Lofty', license: 'MIT OR Apache-2.0', url: 'https://github.com/Serial-ATA/lofty-rs', note: 'Reads and writes tags and embedded covers.' },
      { name: 'reqwest, rustls and Tokio', license: 'MIT OR Apache-2.0 · Apache-2.0 OR ISC OR MIT · MIT', url: 'https://github.com/seanmonstar/reqwest', note: 'Web requests, secure connections and the async runtime.' },
      { name: 'nusb', license: 'Apache-2.0 OR MIT', url: 'https://github.com/kevinmehall/nusb', note: 'Notices Innioasis players and iPods on USB.' },
      { name: 'libgpod', license: 'LGPL-2.1-or-later · hash58: BSD', url: 'https://github.com/fadingred/libgpod', note: 'The iPod addon’s music-database writer follows libgpod’s layout, and its model list and Classic checksum (after wtbw’s work) are ported from it.' },
      { name: 'Apple Lossless (alac-encoder)', license: 'Apache-2.0 OR MIT', url: 'https://github.com/LinusU/rust-alac-encoder', note: 'Converts FLAC, Ogg and Opus to Apple Lossless for iPods; a Rust port of Apple’s open-source ALAC encoder.' },
      { name: 'Lucide', license: 'ISC', url: 'https://github.com/lucide-icons/lucide', note: 'Icons.' },
      { name: 'Inter', license: 'OFL-1.1', url: 'https://github.com/rsms/inter', note: 'The typeface, by Rasmus Andersson and the Inter Project Authors.' },
    ],
  },
  {
    title: 'Programs ryTunes works with',
    intro: 'Not included in ryTunes: it uses them when they’re installed.',
    items: [
      { name: 'yt-dlp', license: 'Unlicense', url: 'https://github.com/yt-dlp/yt-dlp', note: 'Plays and downloads from YouTube Music, and plays NTS archive episodes.' },
      { name: 'FFmpeg', license: 'LGPL-2.1-or-later (some builds GPL)', url: 'https://ffmpeg.org', note: 'Converts downloads to Opus or MP3 and embeds covers, through yt-dlp.' },
      { name: 'Deno', license: 'MIT', url: 'https://github.com/denoland/deno', note: 'The JavaScript runtime yt-dlp uses for YouTube.' },
      { name: 'Innioasis Updater CE', license: 'See its repository', url: 'https://github.com/y1-community/updater-ce-neo', note: 'Installs firmware on Innioasis players (ryTunes runs its installer), by the y1-community. It uses mtkclient (GPL-3.0) by Bjoern Kerler.' },
      { name: 'Rockbox and Rockbox Utility', license: 'GPL-2.0-or-later', url: 'https://www.rockbox.org', note: 'Firmware for iPods; ryTunes downloads Rockbox builds, and Rockbox Utility installs the bootloader.' },
    ],
  },
  {
    title: 'Approaches learned from',
    intro: 'ryTunes doesn’t contain their code; it reimplements how they talk to these services.',
    items: [
      { name: 'tidalapi', license: 'LGPL-3.0-or-later', url: 'https://github.com/EbbLabs/python-tidal', note: 'Tidal’s sign-in, stream manifests and hi-res segments.' },
      { name: 'qobuz-dl', license: 'GPL-3.0', url: 'https://github.com/vitiko98/qobuz-dl', note: 'Qobuz’s web-player keys and request signing.' },
      { name: 'Innioasis Updater CE', license: 'See its repository', url: 'https://github.com/y1-community/updater-ce-neo', note: 'The community firmware catalogue and the players’ USB ids.' },
    ],
  },
  {
    title: 'Data and services',
    items: [
      { name: 'MusicBrainz and Cover Art Archive', license: 'Core data CC0', url: 'https://musicbrainz.org', note: 'Artist pages, tagging and album art, from the MetaBrainz Foundation.' },
      { name: 'ListenBrainz', license: 'Open data', url: 'https://listenbrainz.org', note: 'Scrobbling and similar-artist suggestions.' },
      { name: 'Radio Browser', license: 'Community directory', url: 'https://www.radio-browser.info', note: 'Radio stations.' },
      { name: 'NTS Radio', license: 'Public API', url: 'https://www.nts.live', note: 'Live channels, Infinite Mixtapes and the show archive.' },
      { name: 'Innioasis firmware catalogue', license: 'Community', url: 'https://github.com/y1-community/innioasis-updater', note: 'Official and community firmware lists, Y2 Reborn among them.' },
      { name: 'Y2Linux and Reborn', license: 'See its repository', url: 'https://github.com/SchulzCode/Y2Linux', note: 'Community firmware for the Innioasis Y2, by SchulzCode.' },
    ],
  },
];
