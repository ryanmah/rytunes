"""A minimal ryTunes addon (protocol 1): one live stream and a short archive.

    python3 server.py        # then add http://127.0.0.1:8770/manifest.json
"""
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs

BASE = "http://127.0.0.1:8770"
STREAM = "https://ice1.somafm.com/groovesalad-128-mp3"

MANIFEST = {
    "id": "example", "name": "Example Radio", "version": "1.0.0", "protocol": 1,
    "description": "A sample addon: one live stream and a small archive.",
    "icon": "lucide:waves", "searchHint": "Search Example Radio",
    "capabilities": ["home", "search"], "endpoint": BASE,
}

SHOWS = [
    {"id": f"show-{i}", "title": f"Night Session {i}", "subtitle": "Example host",
     "date": f"2026-11-{10 + i:02d}", "duration": 3600, "tags": ["ambient"],
     "play": {"url": STREAM, "via": "direct"}}
    for i in range(1, 7)
]

def page(path, query):
    if path == "/home":
        return {"title": "Example Radio", "sections": [
            {"title": "Live", "layout": "live", "items": [
                {"id": "live", "title": "Example Radio", "subtitle": "Ambient all night", "live": True,
                 "play": {"url": STREAM, "via": "direct"}, "browse": "archive"}]},
            {"title": "Recent sessions", "layout": "rows", "items": SHOWS[:3], "more": "archive@3"},
        ]}
    if path == "/browse":
        id_ = query.get("id", [""])[0]
        start = int(id_.split("@")[1]) if "@" in id_ else 0
        return {"title": "Archive", "subtitle": f"{len(SHOWS)} sessions", "sections": [
            {"title": "", "layout": "rows", "items": SHOWS[start:start + 3],
             "more": f"archive@{start + 3}" if start + 3 < len(SHOWS) else None}]}
    if path == "/search":
        q = query.get("q", [""])[0].lower()
        hits = [s for s in SHOWS if q in s["title"].lower()]
        return {"title": f"“{q}”", "sections": [{"title": "Sessions", "layout": "rows", "items": hits}] if hits else []}
    return None

class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        u = urlparse(self.path)
        body = MANIFEST if u.path == "/manifest.json" else page(u.path, parse_qs(u.query))
        if body is None:
            self.send_response(404); self.end_headers(); return
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 8770), Handler).serve_forever()
