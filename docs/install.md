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

ryTunes plays your own music on its own. Three free programs add YouTube:

| Program | Needed for |
|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Playing and downloading from YouTube Music (and mVP), and addon items hosted on SoundCloud, Mixcloud or Bandcamp. |
| [Deno](https://deno.com/) | Letting yt-dlp answer YouTube's checks. Without it, YouTube refuses most downloads (HTTP 403). Node.js works too. |
| [ffmpeg](https://ffmpeg.org/) | Saving downloads as MP3 or Opus, and mVP videos in up to 1080p. Recommended. |

### Set up ryTunes

The first time ryTunes starts without them, **Set up ryTunes** opens and shows
which are missing. Press **Install** next to each (or **Install all
missing**): ryTunes downloads the official build for your computer into its
own data folder (`tools`) and checks it runs. No Terminal or Homebrew needed.
Open it again any time from **Settings → YouTube Music → Set up…**.

| | yt-dlp | Deno | ffmpeg |
|---|---|---|---|
| macOS (Intel and Apple silicon) | One click | One click | One click ([signed builds](https://ffmpeg.martin-riedl.de/)) |
| Windows | One click | One click | One click ([BtbN builds](https://github.com/BtbN/FFmpeg-Builds)) |
| Linux | One click | One click | `sudo apt install ffmpeg` |

Programs you've installed yourself (Homebrew, winget, pipx…) are found and
used as they are. On a Mac, ryTunes also looks wherever your Terminal does, so
anything installed from Terminal is found even when ryTunes is opened from the
Dock. To use a particular yt-dlp, set its location in **Settings → YouTube
Music**.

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
