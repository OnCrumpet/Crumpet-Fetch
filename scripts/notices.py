#!/usr/bin/env python3
"""Put together the notices owed to everything the crumpet-fetch command is built from.

    python3 scripts/notices.py OUT.md

Most of what it is made of is other people's code (some hundreds of crates, and the C
inside a few of them), under licences that ask for their notice to travel with every
copy: MIT, BSD, Apache-2.0, ISC and the like. And it carries lists other people made
(see crates/fetch/data/SOURCES.md), some of which ask for credit. This writes one file
with all of it: each licence text the crates ship, once, with the crates under it,
then the credits for the lists (crates/fetch/data/NOTICES.md).

Only what ships is listed: what the command depends on to run, not what builds or
tests it. A release puts the file beside the command.

It needs nothing but cargo and Python: it reads `cargo metadata` and the licence
files in each crate's own folder. (The same as Crumpet Market's, for one program.)
"""
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# The programs a release carries.
SHIPPED = ["crumpet-fetch-cli"]
# A crate's own files that hold its licence or what it owes others.
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)([-_.].*)?$", re.IGNORECASE)


def metadata():
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT, check=True, capture_output=True,
        # Said, not left to the system: Windows would read it as its own old encoding,
        # and stop at the first author's name written with a letter that has none there.
        encoding="utf-8",
    ).stdout
    return json.loads(out)


def shipped(meta):
    """The packages the shipped programs need to run: their normal dependencies, for
    every system, followed all the way down."""
    by_id = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    start = [p["id"] for p in meta["packages"] if p["name"] in SHIPPED and p["source"] is None]
    seen, todo = set(), list(start)
    while todo:
        here = todo.pop()
        if here in seen:
            continue
        seen.add(here)
        for dep in nodes[here]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    # Crumpet Fetch's own crates are under its licence, which comes first in a release.
    # (Not the changed copies of others' in `vendor`, which have no source either.)
    own = set(meta["workspace_members"])
    return [by_id[i] for i in seen if i not in own]


def texts_of(package):
    folder = os.path.dirname(package["manifest_path"])
    found = []
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name)
        if LICENCE_FILE.match(name) and os.path.isfile(path):
            with open(path, encoding="utf-8", errors="replace") as f:
                found.append((name, f.read().strip()))
    return found


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    packages = sorted(shipped(metadata()), key=lambda p: (p["name"], p["version"]))
    # Each text once, with every crate that ships it.
    by_text = {}
    without = []
    for package in packages:
        named = f'{package["name"]} {package["version"]}'
        texts = texts_of(package)
        if not texts:
            # The licence named, and whose it is, as the crate itself says.
            authors = ", ".join(package.get("authors") or []) or "its authors"
            without.append((named, package.get("license") or "no licence stated", authors))
        for _, text in texts:
            by_text.setdefault(text, []).append(named)
    parts = [
        "# Third-party notices",
        "",
        "Crumpet Fetch is free software under the MIT licence or the Apache licence 2.0, at your",
        "option (the `LICENSE-MIT` and `LICENSE-APACHE` files beside this one), and comes with no",
        "warranty. It is built from the work of many others. Their licences ask for these",
        "notices to go with every copy.",
        "",
        f"{len(packages)} crates are part of the crumpet-fetch command. Each licence text they carry",
        "is given once, after the crates that carry it.",
        "",
    ]
    for text, crates in sorted(by_text.items(), key=lambda item: item[1][0]):
        parts += ["---", "", "**" + ", ".join(crates) + "**", "", "```text", text, "```", ""]
    if without:
        parts += [
            "---",
            "",
            "These carry no licence file of their own. Each is named with the licence its",
            "authors chose and with whom it is by, as the crate says; the standard text of",
            "each of those licences is among the texts above.",
            "",
        ]
        parts += [f"- {named}: {licence}, copyright {authors}" for named, licence, authors in without]
        parts += [""]
    with open(os.path.join(ROOT, "crates/fetch/data/NOTICES.md"), encoding="utf-8") as f:
        parts += ["---", "", f.read().strip(), ""]
    # The same file on every system: Windows would end each line its own way.
    with open(sys.argv[1], "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(parts))
    print(f"{sys.argv[1]}: {len(packages)} crates, {len(by_text)} licence texts, {len(without)} without a file")


if __name__ == "__main__":
    main()
