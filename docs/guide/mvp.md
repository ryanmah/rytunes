# mVP: your music video channel

mVP plays official music videos back to back, picked from what you listen to,
with a short animated introduction before each one: the artist, the song and
why it was picked. It comes installed; open **mVP** in the sidebar and press
**Play** (or Space) to start the channel.

## Where the videos come from

mVP looks at the music you play in ryTunes: your most-played artists, your
favourites and what you've played recently. It finds those artists' official
music videos on YouTube Music, and only those: songs shown over their album
art, lyric videos, audio uploads and the like are left out. It mixes in a few related artists you don't have yet. The more you
play, the better it gets. If your library has no plays yet, mVP starts from
the artists in your library.

- The same artist never plays twice in a row.
- A video you've watched won't come round again for a good while.
- Videos are fetched with yt-dlp (up to 1080p) ahead of time: the first few
  shortly after ryTunes starts, then always three ahead of the one playing, so
  the channel starts quickly and doesn't stop to load. If one can't be
  fetched, mVP skips it.

mVP needs yt-dlp, the same as YouTube Music downloads; see
[YouTube Music](youtube-music.md). With ffmpeg installed too, videos come in
up to 1080p; without it, YouTube only offers lower quality.

## Watching

Pressing Play pauses your music; starting music again pauses the video. While
mVP is open, the player bar at the bottom shows and controls the video: play
and pause, next video, back to the start of the video, the seek bar and the
volume (mVP uses the same volume as your music). Move the mouse over the video
for the rest.

| Key or button | What it does |
|---|---|
| Space, or the player bar's play button | Start the channel, then pause or play |
| →, the player bar's next button, or **Skip** | Next video |
| F, or double-click the video | Full screen (Esc to leave) |
| 👎 | **Not this video**, or **No more ‹artist›**: never shown again |
| ↗ | Open the video on YouTube |

In full screen the player bar is hidden, so its controls appear over the
video instead.

## Space and privacy

Fetched videos are kept in ryTunes' cache folder (the newest 40, up to 3 GB)
and older ones are deleted as new ones arrive. What you've watched and turned
down is kept in `mvp.json` in ryTunes' data folder and never leaves your
computer. The video player loads videos from a local address that only works
on your computer.

To switch mVP off or remove it, go to **Settings → Addons**. Its zip
(`ryTunes-addon-mvp.zip`, attached to every release) adds it back.
