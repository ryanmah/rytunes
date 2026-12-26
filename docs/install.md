# Installing

Download the file for your system from the
[latest release](https://github.com/ryanmah/rytunes/releases/latest).

| System | File |
|---|---|
| Windows 10 and 11 | `ryTunes_<version>_x64-setup.exe` |
| macOS (Apple silicon: M1 and later) | `ryTunes_<version>_aarch64.dmg` |
| macOS (Intel) | `ryTunes_<version>_x64.dmg` |
| Linux (any distribution) | `ryTunes_<version>_amd64.AppImage` |
| Debian, Ubuntu, Mint, Pop!_OS | `ryTunes_<version>_amd64.deb` |

The `ryTunes-addon-*.zip` files on the same page are addons; you only need
them to put back an addon you removed, or to update one (see
[Addons](guide/addons.md)).

## Windows

Run the setup file. ryTunes isn't signed with a paid certificate yet, so
Windows SmartScreen may say it "protected your PC": choose **More info → Run
anyway**.

## macOS

Open the `.dmg` and drag ryTunes into Applications. ryTunes isn't notarised by
Apple yet, so the first time you open it macOS blocks it:

1. Open ryTunes once and dismiss the warning.
2. Go to **System Settings → Privacy & Security**, scroll down, and choose
   **Open Anyway** next to ryTunes.

If macOS says ryTunes "is damaged and can't be opened", run this once in
Terminal, then open it again:

```bash
xattr -cr /Applications/ryTunes.app
```

Not sure which Mac you have? Apple menu → **About This Mac**: "Chip: Apple M…"
means Apple silicon; "Processor: … Intel" means Intel.

## Linux

**AppImage:** make it executable and run it.

```bash
chmod +x ryTunes_*_amd64.AppImage
./ryTunes_*_amd64.AppImage
```

**Debian and Ubuntu:**

```bash
sudo apt install ./ryTunes_*_amd64.deb
```

## Optional helpers

ryTunes plays your own music on its own. Two free command-line tools add more:

| Tool | Needed for |
|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Playing and downloading from YouTube Music, and addon items hosted on SoundCloud, Mixcloud or Bandcamp. |
| [ffmpeg](https://ffmpeg.org/) | Saving YouTube Music downloads as MP3 or Opus (M4A needs nothing extra). |

Install them with your system's package manager:

| System | Command |
|---|---|
| Windows | `winget install yt-dlp.yt-dlp Gyan.FFmpeg` |
| macOS | `brew install yt-dlp ffmpeg` |
| Linux | `pipx install yt-dlp` and `sudo apt install ffmpeg` (or your distribution's equivalent) |

ryTunes finds them automatically. If it doesn't, set yt-dlp's location in
**Settings → YouTube Music**.

## First run

ryTunes starts with your system's Music folder. To use a different one, go to
**Settings → Collection → Music folder**. ryTunes scans it and reads each
file's tags and cover art. It scans again each time it starts; to pick up
files you've added while it's open, use **Settings → Collection → Rescan now**.
Music ryTunes downloads itself shows up straight away.

Your library, playlists and settings are kept in ryTunes' own data folder,
not in your music folder:

| System | Data folder |
|---|---|
| Windows | `%APPDATA%\com.ryanmah.rytunes` |
| macOS | `~/Library/Application Support/com.ryanmah.rytunes` |
| Linux | `~/.local/share/com.ryanmah.rytunes` |

## Updating

**Settings → Update ryTunes** shows which build you have and checks for a
newer one. On Windows and Linux, **Update and restart** installs it. On macOS,
**Download update** saves the new `.dmg` for you to open and drag into
Applications as before. You can also install a newer release over the old one
by hand; your library and settings are kept.
