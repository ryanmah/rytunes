# YouTube Music

The **YouTube Music** page browses YouTube Music's catalogue: suggestions,
new releases, charts, and pages for every artist and album. Its songs play
straight away, and you can download them into your library.

Playing and downloading need [yt-dlp](../install.md#optional-helpers).

![Downloading from YouTube Music](../images/youtube-downloading.png)

## Your account

Signing in shows your YouTube Music playlists and liked songs, and lets
downloads use your account (Premium's higher-quality audio, where yt-dlp can
reach it). In **Settings → YouTube Music → Account**, pick a browser where
you're signed in to music.youtube.com; ryTunes uses that session. You can also
give it a `cookies.txt` file you exported. The session stays on your computer.

## Downloading

Right-click a song or album and choose **Download**, or use the Download button
on an album page. Each song is:

- saved in your music folder as `Artist/Album/NN - Title`,
- tagged with its title, artists, album, year and track number,
- given its album cover (embedded, and as `cover.jpg` in the folder),
- added to your library.

The **Downloads** button at the top right shows progress while anything is
downloading. A failed download shows there in red; **Retry all failed** tries
every failed song again.

## Download settings

In **Settings → YouTube Music**:

| Setting | |
|---|---|
| Download format | **M4A** keeps YouTube's original AAC audio. **Opus** and **MP3** re-encode with ffmpeg. |
| Save downloads to | Your music folder, or another folder. |
| Cookies from browser | If YouTube keeps refusing downloads (HTTP 403), let yt-dlp use your signed-in browser's cookies. |
| Cover art | Embed the cover in each file, and/or save `cover.jpg` next to them. |

## Playlists with YouTube Music songs

You can add YouTube Music songs to your own playlists without downloading
them: they stream when played. Download them later from the playlist to keep
them.

!!! note
    Downloading from YouTube may be against YouTube's terms of service. Use it
    for music you have the right to keep.
