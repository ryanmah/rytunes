# Addons

Addons add sources of music to ryTunes. Each one gets its own sidebar entry
and page, and if it can search, a **Search ‹name›** button in search results
and an entry under **Find in**.

## The addons

| Addon | What it adds | Comes installed |
|---|---|---|
| NTS | NTS Radio's live channels, Infinite Mixtapes and archive | Yes |
| mVP | [A music video channel](mvp.md) made from what you listen to | Yes |
| iPod | Syncing to click-wheel iPods, and Rockbox | Yes |
| Innioasis | Firmware for the Innioasis Y1 and Y2 | Yes |
| Assistant | The Claude assistant | No |
| Qobuz, Tidal, Spotify | Streaming services ([read the warning](streaming.md)) | No |

The zip for each is attached to every
[release](https://github.com/ryanmah/rytunes/releases/latest)
(`ryTunes-addon-<name>.zip`).

## Installing, updating and removing

All in **Settings → Addons**:

- **Install from file…** installs a zip addon. Installing a newer zip of an
  addon you have updates it and keeps its settings.
- **Add** installs an addon someone hosts on the web: paste the address of its
  `manifest.json`.
- Each installed addon has a switch to turn it off, a settings button (sign-in,
  quality and so on) and a remove button.

!!! warning "Only install addons you trust"
    A zip addon runs code inside ryTunes. It can only reach the websites listed
    in its manifest, but it sees what you play and search for in it and
    anything you type into its settings.

Want to make one? See [Making addons](../extensions/index.md).
