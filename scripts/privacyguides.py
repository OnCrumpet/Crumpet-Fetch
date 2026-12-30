#!/usr/bin/env python3
"""Make crates/fetch/data/privacy-guides.json: the apps Privacy Guides recommends, by the
ids and addresses they are found by.

    python3 scripts/privacyguides.py DOCS > crates/fetch/data/privacy-guides.json

DOCS is the `docs` folder of https://github.com/privacyguides/privacyguides.org. Each
recommendation there is a box with the app's name and links to its website and downloads.
Kept of each: its name, the page it is on, its website, and the ids it has at Google Play,
Flathub, F-Droid and GitHub. None of Privacy Guides' words are.

Privacy Guides' pages are under CC BY-SA 4.0, as this file made from them is.
"""
import json
import os
import re
import sys

BOX = re.compile(r'<div class="admonition recommendation" markdown>(.*?)</div>', re.S)
LINK = re.compile(r"\[:([a-z0-9-]+):\s*([^\]]*)\]\((https://[^)\s]+)\)")


def ids_of(box):
    website, ids = "", set()
    for _, label, url in LINK.findall(box):
        host, _, rest = re.split(r"#", url)[0].removeprefix("https://").partition("/")
        parts = [part for part in rest.split("?")[0].split("/") if part]
        if label == "Homepage" and not website:
            website = url
        elif host == "play.google.com" and "id=" in url:
            ids.add("play:" + re.split(r"[&#]", url.split("id=")[1])[0])
        elif host == "flathub.org" and parts:
            ids.add("flathub:" + parts[-1])
        elif host == "f-droid.org" and "packages" in parts[:-1]:
            ids.add("fdroid:" + parts[parts.index("packages") + 1])
        elif host == "github.com" and len(parts) >= 2 and parts[0] not in ("sponsors", "orgs"):
            ids.add("github:" + "/".join(parts[:2]))
    return website, sorted(ids)


def main():
    docs = sys.argv[1]
    kept = {}
    for folder, _, names in sorted(os.walk(docs)):
        for name in sorted(names):
            path = os.path.join(folder, name)
            page = os.path.relpath(path, docs).replace(os.sep, "/")
            # (`meta` is how the site itself is written.)
            if not name.endswith(".md") or page.startswith("meta/"):
                continue
            page = page.removesuffix(".md").removesuffix("/index")
            with open(path, encoding="utf-8") as f:
                text = f.read()
            for box in BOX.findall(text):
                called = re.search(r"\*\*(.+?)\*\*", box)
                website, ids = ids_of(box)
                if called and (website or ids):
                    app = re.sub(r"[\[\]]|\(.*?\)", "", called.group(1)).strip()
                    kept.setdefault((app, page), {"name": app, "page": page, "website": website, "ids": ids})
    print("[")
    print(",\n".join(json.dumps(one, ensure_ascii=False) for one in kept.values()))
    print("]")


if __name__ == "__main__":
    main()
