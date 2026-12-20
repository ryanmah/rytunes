# Devices

**Devices** copies your music to portable players, memory cards and iPods.
Plug the player in (turn on USB storage if it asks), and it appears on the
page. A device that doesn't show up can be added by choosing its folder.

## Setting up a device

Pick the device and choose what goes on it:

| Option | |
|---|---|
| Name | What ryTunes calls this player. |
| Music folder on the device | Where on it the music goes (empty: the top of the device). |
| **All music** or **Chosen playlists** | Everything in your library, or only the songs in the playlists you tick. |
| Copy playlists as .m3u8 files | So the player can show your playlists. |
| Copy downloaded podcast episodes | Unplayed episodes, into a Podcasts folder. Played ones come off on the next sync. |
| Remove music I no longer sync | Deletes files ryTunes copied earlier that are no longer in the selection. Anything else on the device is left alone. |

ryTunes shows how much space the selection needs and how much is free, then
**Sync** copies only what changed. Progress shows in the **Downloads** button.

Each player gets its own settings, even several of the same model that all
appear as the same drive letter: ryTunes recognises each one by a small
`.rytunes-device` file it writes to the device.

## iPods

The **iPod** addon (installed with ryTunes) handles click-wheel iPods: Classic,
Video, nano and mini.

- **Into the iPod's music library:** songs, playlists and podcasts go into the
  iPod's own library, the way iTunes puts them there, so they show up in the
  iPod's menus. Formats the iPod can't play (FLAC and others) become Apple
  Lossless on the way.
- **As plain files:** for iPods running [Rockbox](https://www.rockbox.org/),
  which plays files straight from folders. The iPod panel can install or update
  Rockbox for you.

Songs that iTunes or another app put on the iPod are left alone.

## Innioasis Y1 and Y2

The **Innioasis** addon (installed with ryTunes) adds a firmware panel when an
Innioasis Y1 or Y2 is plugged in: stock firmware and community firmware such
as Y2 Reborn, with what's new in each. Installing uses the installer from the
community's [Innioasis Updater](https://github.com/y1-community/innioasis-updater),
which needs to be installed; ryTunes runs it for you. Follow the steps on
screen to switch the player off and plug it back in for the install.

!!! warning
    Installing firmware can erase a player. The panel warns you when a firmware
    needs another installed first or wipes the player's data; hover the warning
    icon next to its name to read it.
