# Web addons

A web addon is a small web service you host. Users add it in **Settings →
Addons** by pasting its manifest's address. Use any language or framework.

## Manifest

A JSON file, e.g. `https://example.org/my-addon/manifest.json`:

```json
{
  "id": "my-addon",
  "name": "My Addon",
  "description": "What it plays, in one line.",
  "version": "1.0.0",
  "protocol": 1,
  "icon": "lucide:radio-tower",
  "searchHint": "Search My Addon",
  "capabilities": ["home", "search"],
  "endpoint": "https://example.org/my-addon/api"
}
```

| Field | |
|---|---|
| `id`, `name`, `description`, `version`, `icon`, `searchHint`, `capabilities` | As for [zip addons](zip-addons.md#manifest). |
| `endpoint` | Where the requests below go. Absolute, or relative to the manifest; defaults to the manifest's folder. |
| `protocol` | `1`. ryTunes refuses addons that need a newer protocol. |

## Requests

All are `GET` and return a [Page](pages.md) as JSON.

| Request | When |
|---|---|
| `{endpoint}/home` | The addon's sidebar page. |
| `{endpoint}/browse?id=<id>` | An item's `browse` id, or a section's `more` id. |
| `{endpoint}/search?q=<text>` | The addon's search box, and its button on the search page. |

Web addons play items with `play.via` set to `direct` or `ytdlp`. Sign-ins,
`resolve` and downloads need a [zip addon](zip-addons.md).

## Example

[`examples/addon-example/server.py`](https://github.com/ryanmah/rytunes/tree/main/examples/addon-example)
is a complete web addon in about 60 lines of Python. Run it and add
`http://127.0.0.1:8770/manifest.json`.
