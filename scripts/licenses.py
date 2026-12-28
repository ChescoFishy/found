#!/usr/bin/env python3
"""Collects the licenses of everything that is built into Found, for the list in
Settings > About. Run it after the libraries in app/Cargo.lock change; a test
says when that was forgotten.

    scripts/licenses.py
"""
import gzip
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP = ROOT / "app"
TARGET = "aarch64-apple-darwin"
NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")
# For the few that say it is MIT and come without its text.
MIT = """MIT License

Copyright (c) {who}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


def cargo(*args):
    done = subprocess.run(
        ["cargo", *args, "--locked"], cwd=APP, check=True, text=True, stdout=subprocess.PIPE
    )
    return done.stdout


def built_in():
    """Names and versions of what ends up in the app, without build tools."""
    tree = cargo("tree", "-e", "normal", "--target", TARGET, "--prefix", "none", "-f", "{p}")
    lines = (line.split() for line in tree.splitlines())
    return {(line[0], line[1].removeprefix("v")) for line in lines if len(line) > 1}


def main():
    texts, libraries = [], []

    def number(text):
        text = "\n".join(line.rstrip() for line in text.strip().splitlines())
        if text not in texts:
            texts.append(text)
        return texts.index(text)

    used = built_in()
    known = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))
    for package in known["packages"]:
        # Those without a source are Found's own.
        if (package["name"], package["version"]) not in used or not package["source"]:
            continue
        folder = Path(package["manifest_path"]).parent
        files = sorted(
            f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(NAMES)
        )
        found = [number(f.read_text(errors="replace")) for f in files]
        license = package["license"] or "?"
        if not found:
            if "MIT" not in license:
                raise SystemExit(f"{package['name']} has no text for {license}")
            who = [re.sub(r"\s*<.*?>", "", a) for a in package["authors"]]
            found = [number(MIT.format(who=", ".join(who) or f"the authors of {package['name']}"))]
        libraries.append([package["name"], package["version"], license, found])
    lucide = number((APP / "LICENSE-LUCIDE").read_text())
    libraries.append(["Lucide", "", "ISC", [lucide]])
    libraries.sort(key=lambda library: (library[0].lower(), library[1]))
    out = APP / "resources" / "licenses.json.gz"
    data = json.dumps({"texts": texts, "libraries": libraries}, separators=(",", ":"))
    # Without a time in it, the same licenses are the same file.
    out.write_bytes(gzip.compress(data.encode(), 9, mtime=0))
    print(f"{len(libraries)} libraries, {len(texts)} texts, {out.stat().st_size // 1024} KB")


main()
