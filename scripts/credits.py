#!/usr/bin/env python3
"""Writes src/lib/credits.json: every Rust crate and npm package that goes
into ryTunes, with its version, license and home page. Run from the repo
root (CI runs it before each build)."""
import json, os, subprocess, sys

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
tauri = os.path.join(root, "src-tauri")

# Crates compiled into the app on any platform (not build or test tools).
tree = subprocess.run(["cargo", "tree", "-e", "normal", "--target", "all", "--prefix", "none", "--format", "{p}"],
                      cwd=tauri, capture_output=True, text=True, encoding="utf-8", check=True).stdout
wanted = set()
for line in tree.splitlines():
    parts = line.split()
    if len(parts) >= 2 and parts[1].startswith("v"):
        wanted.add((parts[0], parts[1][1:]))
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=tauri, capture_output=True, text=True, encoding="utf-8", check=True).stdout)
own = {p["name"] for p in meta["packages"] if p["source"] is None}
crates = []
for p in meta["packages"]:
    if (p["name"], p["version"]) in wanted and p["name"] not in own:
        crates.append({"name": p["name"], "version": p["version"], "license": p.get("license") or ("see " + p["license_file"] if p.get("license_file") else "unknown"),
                       "url": p.get("repository") or p.get("homepage") or f"https://crates.io/crates/{p['name']}"})
crates.sort(key=lambda c: (c["name"].lower(), c["version"]))

# npm packages whose code ships in the app's page (runtime dependencies).
pkg = json.load(open(os.path.join(root, "package.json"), encoding="utf-8"))
names = list(pkg.get("dependencies", {})) + ["svelte"]
npm, seen = [], set()
def add(name):
    if name in seen: return
    seen.add(name)
    path = os.path.join(root, "node_modules", name, "package.json")
    if not os.path.exists(path): return
    p = json.load(open(path, encoding="utf-8"))
    repo = p.get("repository")
    url = (repo.get("url") if isinstance(repo, dict) else repo) or p.get("homepage") or f"https://www.npmjs.com/package/{name}"
    url = url.replace("git+", "").replace(".git", "").replace("git://", "https://")
    npm.append({"name": name, "version": p.get("version", ""), "license": p.get("license") if isinstance(p.get("license"), str) else "unknown", "url": url})
    for d in p.get("dependencies", {}): add(d)
for n in names: add(n)
npm.sort(key=lambda c: c["name"].lower())

out = os.path.join(root, "src", "lib", "credits.json")
json.dump({"crates": crates, "npm": npm}, open(out, "w", encoding="utf-8"), indent=0, ensure_ascii=False)
print(f"{len(crates)} crates, {len(npm)} npm packages -> {out}", file=sys.stderr)
