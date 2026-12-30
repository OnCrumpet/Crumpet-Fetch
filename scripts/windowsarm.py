#!/usr/bin/env python3
"""Make crates/fetch/data/windows-arm.txt.gz from Works on Windows on Arm's list.

Works on Windows on Arm (https://www.worksonwoa.com, by Linaro and its contributors) keeps
a list of programs and games, each with how it runs on a Windows computer with an Arm
processor: made for it, through Windows' own translation, or not at all. It is under the
MIT licence (Copyright 2024 Linaro), which goes with the file: see
crates/fetch/data/NOTICES.md and SOURCES.md.

Kept of each: how it runs (n, t or x), its name on their site (its page's address), its id
at the Microsoft Store where the list links there, its name, its publisher, and the host of
its own website; with a tab between them.

    git clone --depth 1 https://github.com/Linaro/works-on-woa
    python3 scripts/windowsarm.py works-on-woa/src/data/content/projects.json
"""
import gzip
import json
import os
import re
import sys
import urllib.parse

OUT = os.path.join(os.path.dirname(__file__), "..", "crates", "fetch", "data", "windows-arm.txt.gz")
RUNS = {("yes", "native"): "n", ("yes", "emulation"): "t", ("no", "none"): "x"}
# Places that have programs by anybody: such an address says nothing of who made one.
ANYBODYS = re.compile(
    r"(^|\.)(microsoft\.com|github\.com|github\.io|sourceforge\.net|lenovo\.com|uptodown\.com|softonic\.com|google\.com|"
    r"steampowered\.com|epicgames\.com|gog\.com|qq\.com|softpedia\.com|cnet\.com|gitlab\.com|filehippo\.com)$"
)


def main():
    with open(sys.argv[1], encoding="utf-8") as f:
        projects = json.load(f)
    if isinstance(projects, dict):
        projects = next(iter(projects.values()))
    lines = set()
    for one in projects:
        runs = RUNS.get((one.get("compatibility"), one.get("emulationType")))
        if not runs:
            continue
        link = urllib.parse.urlsplit(one.get("link") or "")
        host = (link.hostname or "").removeprefix("www.")
        store = ""
        if host in ("apps.microsoft.com", "microsoft.com"):
            last = link.path.rstrip("/").split("/")[-1].upper()
            store = last if re.fullmatch(r"[A-Z0-9]{12,14}", last) else ""
        site = "" if not host or ANYBODYS.search(host) else host
        kind = "games" if one.get("type") == "game" else "apps"
        # (Left out where it is the name itself, in small letters.)
        slug = "" if one["slug"] == re.sub(r"[^a-z0-9]", "", one["name"].lower()) else one["slug"]
        fields = [runs, f"{kind}/{slug}", store, one["name"], one.get("publisher") or "", site]
        fields = [" ".join(str(field).split()) for field in fields]
        # Nothing to know it by but its name: anybody's program can have that.
        if fields[2] or fields[4] or fields[5]:
            lines.add("\t".join(fields))
    about = (
        "# How programs run on Windows with an Arm processor, from https://www.worksonwoa.com. "
        "MIT licence, Copyright 2024 Linaro. Made by scripts/windowsarm.py."
    )
    text = "\n".join([about, *sorted(lines)]) + "\n"
    with open(OUT, "wb") as f:
        f.write(gzip.compress(text.encode(), 9, mtime=0))
    print(f"{len(lines)} programs and games written to {os.path.normpath(OUT)}, {os.path.getsize(OUT)} bytes")


if __name__ == "__main__":
    main()
