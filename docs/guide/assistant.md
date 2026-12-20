# The Claude assistant

The **Assistant** addon lets you ask [Claude](https://claude.ai/) for playlists
and recommendations, like "make a playlist of avant-garde synth music in the
style of Caterina Barbieri". Claude can read your library and listening
history, search YouTube Music, and make, fill and play playlists in ryTunes.
It can also find missing album art and suggest tag clean-ups for you to
approve.

Its playlists go under **Playlists → Made by Claude**. Their songs stream from
YouTube Music until you press **Keep**, which downloads them.

## Turning it on

Install `ryTunes-addon-assistant.zip` from a
[release](https://github.com/ryanmah/rytunes/releases/latest) in **Settings →
Addons → Install from file**, then switch it on. The assistant runs inside
ryTunes; the zip only turns it on.

There are three ways to talk to it:

| From | How |
|---|---|
| The **Assistant** page in ryTunes | Needs either [Claude Code](https://claude.com/claude-code) installed, or an Anthropic API key pasted on the page. |
| Claude Desktop | In the assistant's settings, press **Add to Claude Desktop**, then quit and reopen Claude Desktop. |
| Claude Code | Run the command shown in the assistant's settings. |

Claude Desktop and Claude Code connect to ryTunes through
[MCP](https://modelcontextprotocol.io/), so ryTunes has to be open while you
use them.

Using Claude needs a Claude account or Anthropic API credit; ryTunes doesn't
include either.
