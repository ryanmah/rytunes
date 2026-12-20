# Troubleshooting

## Installing

**Windows says it protected my PC.** Choose **More info → Run anyway**. ryTunes
isn't signed with a paid certificate yet.

**macOS won't open ryTunes, or says it's damaged.** See
[Installing → macOS](install.md#macos).

## YouTube Music

**Songs won't play or download, and ryTunes mentions yt-dlp.** Install
[yt-dlp](install.md#optional-helpers). If it's installed somewhere ryTunes
doesn't look, set its location in **Settings → YouTube Music**.

**Downloads fail with HTTP 403.** YouTube is refusing yt-dlp. Update yt-dlp
first (`yt-dlp -U`, `brew upgrade yt-dlp` or `pipx upgrade yt-dlp`). If it
keeps happening, turn on **Cookies from browser** in **Settings → YouTube
Music**.

**MP3 or Opus downloads fail.** Those need [ffmpeg](install.md#optional-helpers).
M4A doesn't.

## Downloads

**A download failed.** Open the **Downloads** button at the top right: failed
songs are at the top, with the reason. **Retry all failed** tries them again.

## Streaming addons

**Qobuz or Tidal says it isn't signed in, or sign-in fails.** Sign out and in
again from the addon's settings. These addons use unofficial access that can
break when a service changes; check for a newer addon zip on the
[releases page](https://github.com/ryanmah/rytunes/releases/latest).

**A Qobuz song won't download.** With **Downloads** set to **Bought albums
only**, only albums you've purchased on Qobuz download.

## Library

**New files don't show up.** ryTunes scans your music folder when it starts.
Use **Settings → Collection → Rescan now** to pick up files added while it's
open.

## Devices

**My player doesn't appear.** Turn on its USB storage or file-transfer mode. If
it still doesn't appear, **Choose a folder…** on the Devices page and pick its
drive.

## Reporting a problem

[Open an issue](https://github.com/ryanmah/rytunes/issues) with what you did,
what happened, your system, and the ryTunes build number (in **Settings →
Update ryTunes**). ryTunes' log file, `rytunes.log`, helps too:

| System | Log folder |
|---|---|
| Windows | `%LOCALAPPDATA%\com.ryanmah.rytunes\logs` |
| macOS | `~/Library/Application Support/com.ryanmah.rytunes/logs` |
| Linux | `~/.local/share/com.ryanmah.rytunes/logs` |
