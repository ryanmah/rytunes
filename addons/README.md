# ryTunes addons

Each folder is a zip addon (see docs/extensions/zip-addons.md, or https://ryanmah.github.io/rytunes/extensions/). To build the
zips: `cd addons/spotify && zip -r ../../ryTunes-addon-spotify.zip .` (same
for the others). Every release on GitHub also has them attached.

- **spotify**: your Spotify playlists, saved albums and liked songs; plays and
  downloads through YouTube Music matches. Needs your own Spotify developer
  app (Spotify Premium); the steps are in the addon's settings.
- **qobuz**: streaming with a Qobuz subscription, favourites, playlists and
  purchases; downloads as FLAC (anything you can stream, or bought albums only,
  set under Downloads).
- **nts**: NTS Radio's live channels, Infinite Mixtapes and show archive.
  Comes installed with ryTunes; this zip adds it back after removing it.
- **assistant**: the Claude assistant. Its engine is part of ryTunes (it runs
  the server Claude Desktop and Claude Code connect to), so this zip has only
  a manifest (`"kind": "builtin"`): installing it switches the assistant on.
- **tidal**: streaming with a Tidal plan up to 24-bit/192 kHz, favourites,
  playlists, albums, artists and search; downloads as FLAC (can be turned off).
- **mvp**: a music video channel made from what you listen to. Built into
  ryTunes like the assistant (this zip is just its manifest); comes installed.
- **innioasis** and **ipod**: device addons. Like the assistant they're built
  into ryTunes and their zips hold only a manifest; they come installed, show
  their panel in Devices when their player is plugged in, and can be switched
  off or removed in Settings → Addons.
  - innioasis: stock and community firmware for the Y1 and Y2 (Y2 Reborn among
    them), installed from ryTunes with Innioasis Updater's headless installer.
  - ipod: syncs music, playlists and podcasts into a click-wheel iPod's own
    library (iTunesDB, written the way libgpod writes it, with the hash58
    checksum Classics and nano 3G/4G need; FLAC and other formats the iPod
    can't play become Apple Lossless), and installs or updates Rockbox.
