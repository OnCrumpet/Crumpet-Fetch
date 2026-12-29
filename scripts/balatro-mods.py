#!/usr/bin/env python3
"""Make crates/fetch/data/balatro-mods.json from the Balatro Mod Index.

The index (https://github.com/skyline69/balatro-mod-index, MIT) has a folder for each mod
of Balatro: what it is called, whose it is, what it needs and where its file is. Its
pictures make it some 140 MB to fetch, so what is needed of it comes with Crumpet Fetch.
Its maintainer said on 2026-09-29 that it is no longer looked after, so a list fetched
while the app runs would not be a newer one.

    git clone --depth 1 https://github.com/skyline69/balatro-mod-index
    python3 -I scripts/balatro-mods.py balatro-mod-index

Kept: the mods whose file is a zip on GitHub. Left out, and said when this is run: the
ones that are elsewhere or in another shape, and entries that cannot be read. Added by
hand: the mod loader Lovely and the library Talisman, which the index's mods need and
which it does not list. Of the pictures only the name of their folder is kept: Crumpet Fetch
asks GitHub for the ones that are looked at, as they were at the change that `PICTURES` in
`source/addons/balatro.rs` names. Name the new one there when this is run again.
"""
import datetime
import json
import os
import re
import sys
import unicodedata
import urllib.parse

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "fetch", "data", "balatro-mods.json")

ADDED = [
    {
        "whose": "ethangreen-dev",
        "key": "lovely-injector",
        "name": "Lovely",
        "author": "ethangreen-dev",
        "url": "https://github.com/ethangreen-dev/lovely-injector/releases/latest/download/lovely-x86_64-pc-windows-msvc.zip",
        "about": "The loader that puts mods into Balatro. Nearly every mod needs it.",
    },
    {
        "whose": "SpectralPack",
        "key": "Talisman",
        "name": "Talisman",
        "author": "SpectralPack",
        "url": "https://github.com/SpectralPack/Talisman/archive/refs/heads/main.zip",
        "folder": "Talisman",
        "about": "Lets scores in Balatro grow past what the game can count. Some mods need it.",
    },
]


def part(text):
    """`text` as a part of an add-on's key, which holds plain letters only."""
    plain = unicodedata.normalize("NFKD", text).encode("ascii", "ignore").decode()
    return re.sub(r"\.\.+", ".", re.sub(r"[^A-Za-z0-9_.-]+", "-", plain)).strip("-.")


def first_words(folder):
    """The first line of its description that is a sentence, without the markup."""
    try:
        with open(os.path.join(folder, "description.md"), encoding="utf-8-sig", errors="replace") as file:
            text = file.read()
    except OSError:
        return ""
    text = re.sub(r"```.*?```|<!--.*?-->|<[^>]*>", " ", text, flags=re.S)
    for line in text.splitlines():
        if re.match(r"\s*(#|>|\||[-=*_]{3,}\s*$|!\[)", line):
            continue
        line = re.sub(r"!\[[^\]]*\]\([^)]*\)", "", line)
        line = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", line)
        line = re.sub(r"https?://\S+", "", line)
        line = " ".join(re.sub(r"[*`]+|(?<!\w)_+|_+(?!\w)", "", line).strip(" -+\t").split())
        if len(line) >= 15 and " " in line:
            return line if len(line) <= 200 else line[:199].rsplit(" ", 1)[0] + "…"
    return ""


def main():
    index = os.path.join(sys.argv[1], "mods")
    mods, left_out, seen = [dict(one) for one in ADDED], [], set()
    for folder in sorted(os.listdir(index)):
        try:
            with open(os.path.join(index, folder, "meta.json"), encoding="utf-8-sig") as file:
                # (Some have a comma after the last entry.)
                meta = json.loads(re.sub(r",(\s*[}\]])", r"\1", file.read()), strict=False)
        except (OSError, ValueError) as error:
            left_out.append((folder, str(error)))
            continue
        url = meta["downloadURL"].strip()
        url = re.sub(r"^https://codeload\.github\.com/([^/]+/[^/]+)/zip/", r"https://github.com/\1/archive/", url)
        if "/archive/" in url and not url.endswith(".zip"):
            url += ".zip"
        shape = r"https://github\.com/[\w.-]+/[\w.-]+/(archive|releases)/[^?#\s]+\.zip"
        if not re.fullmatch(shape, url, flags=re.A):
            left_out.append((folder, url))
            continue
        whose, _, name = folder.partition("@")
        one = {"whose": part(whose), "key": part(name), "name": meta["title"].strip(), "author": meta["author"].strip()}
        if (one["whose"], one["key"]) in seen or not one["whose"] or not one["key"]:
            left_out.append((folder, "no key of its own"))
            continue
        seen.add((one["whose"], one["key"]))
        one["url"] = url
        one["version"] = str(meta["version"]).strip()
        if meta.get("last-updated"):
            day = datetime.datetime.fromtimestamp(meta["last-updated"], datetime.timezone.utc)
            one["day"] = day.strftime("%Y-%m-%d")
        one["folder"] = meta.get("folderName") or one["key"]
        one["steamodded"] = bool(meta["requires-steamodded"])
        one["talisman"] = bool(meta["requires-talisman"])
        one["about"] = first_words(os.path.join(index, folder))
        if os.path.exists(os.path.join(index, folder, "thumbnail.jpg")):
            one["picture"] = urllib.parse.quote(folder)
        mods.append({key: value for key, value in one.items() if value})
    with open(OUT, "w", encoding="utf-8") as file:
        file.write("[\n" + ",\n".join(json.dumps(one, ensure_ascii=False) for one in mods) + "\n]\n")
    print(f"{len(mods)} mods")
    for folder, why in left_out:
        print(f"left out: {folder}: {why}")


if __name__ == "__main__":
    main()
