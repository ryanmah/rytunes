# ryTunes addons

Each folder is a zip addon (see docs/ADDONS.md, "Zip addons"). To build the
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
