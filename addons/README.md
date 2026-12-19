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
- **tidal**: streaming with a Tidal plan up to 24-bit/192 kHz, favourites,
  playlists, albums, artists and search; downloads as FLAC (can be turned off).
