# Streaming services

Three addons connect ryTunes to streaming services you subscribe to. They come
as zip files on each [release](https://github.com/ryanmah/rytunes/releases/latest)
(`ryTunes-addon-qobuz.zip`, `-tidal.zip`, `-spotify.zip`). Install them in
**Settings → Addons → Install from file** (see [Addons](addons.md)).

!!! warning "Read this first"
    These addons are not made or approved by Qobuz, Tidal or Spotify. Qobuz and
    Tidal don't offer APIs to apps like ryTunes, so the addons use the same
    unofficial access as other open-source players. They can stop working
    whenever a service changes, and using them, downloading in particular, may
    be against the service's terms of use and could put your account at risk.
    Downloads are meant for music you've bought or are otherwise allowed to
    keep. You use these addons at your own risk.

Each one gets its own page in the sidebar, with its own search, and shows up
under **Find in** in right-click menus.

## Qobuz

Needs a paid Qobuz subscription for full-length, hi-res streams.

- **Sign in:** in **Settings → Addons → Qobuz**, press **Sign in to Qobuz**. It
  opens qobuz.com in your browser; sign in there and you're sent back to
  ryTunes. If that doesn't work, the **Session token** field takes the
  `userAuthToken` from the Qobuz web player (instructions are next to it).
- **Its page** opens on Qobuz's Discover lists (new releases, Qobuz
  playlists, album of the week, awards and more). **Your library** at the top
  has your favourites, playlists and purchases.
- **Downloads:** the **Downloads** setting chooses between **Anything I can
  stream** and **Bought albums only**. Downloading music you've only streamed
  is against Qobuz's terms; **Bought albums only** keeps to albums you've
  purchased on Qobuz.
- **Quality:** Hi-Res up to 192 kHz or 96 kHz, CD quality (16-bit FLAC), or
  MP3 320 kbps, for both playing and downloading.

## Tidal

Needs a paid Tidal plan; streams up to 24-bit/192 kHz.

- **Sign in** opens Tidal's own sign-in page in a ryTunes window. ryTunes never
  sees your password. If that window doesn't work, **Sign in with a code** opens
  link.tidal.com in your browser instead (that sign-in tops out at CD quality).
- Search, favourites, playlists, albums and artists are on its page.
- **Downloads** save FLAC files into your library. The **Downloads** setting
  can turn them off. Downloading music you've only streamed is against Tidal's
  terms.
- **Quality:** Hi-Res up to 24-bit/192 kHz, CD quality, or AAC 320 kbps.

## Spotify

Shows your Spotify playlists, saved albums and liked songs. Spotify's audio
can't be played outside Spotify's own apps, so ryTunes plays (and downloads)
each song's match from YouTube Music instead.

Spotify only lets apps like ryTunes connect through a developer app of your
own, which needs Spotify Premium. The steps are in the addon's settings:
create an app on Spotify's developer dashboard with the redirect URI
`http://127.0.0.1:43827/callback`, copy its Client ID into ryTunes, and press
**Sign in**.

## Downloading

Right-click a song and choose **Download to library**, or use the **Download**
button on an album or playlist page. Files are tagged, given cover art and
filed into your music folder like YouTube Music downloads, and their progress
shows in the **Downloads** button at the top right, labelled with the service.

A song that's already in your library isn't downloaded a second time; it's
marked **Had it**. To replace it with a better copy, upgrade it.

## Upgrading your library

Upgrading replaces songs in your library with better-quality copies from
Qobuz or Tidal (whichever addon is installed and signed in; Qobuz is tried
first).

- **An album:** right-click it and choose **Upgrade from Qobuz or Tidal**. On a
  Qobuz or Tidal album page for an album you already have, the Download button
  says **Upgrade library album**.
- **Songs:** select one or more and choose **Upgrade from Qobuz or Tidal**. Songs
  on singles and compilations are looked up one by one; ryTunes checks the
  artist and length, so it won't pick a cover version.

For each song, ryTunes downloads the service's copy and compares the two.
Lossless beats lossy, then higher bit depth, then higher sample rate. It only
replaces your file if the new one is better; otherwise the song is marked
**As good**.

When a file is replaced:

- the song keeps its place in the library, so it stays in your playlists with
  its play count and favourite;
- your tags are kept, so the album doesn't split into two;
- the old file goes to the trash (or, where there's none, to a **Replaced**
  folder in ryTunes' data folder).

Each song shows in the **Downloads** button while it's checked, labelled
"Qobuz upgrade", with the before and after quality when it's done.
