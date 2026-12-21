#!/usr/bin/env python3
"""Make crates/fetch/data/linuxphoneapps.json from LinuxPhoneApps.org's list of apps.

LinuxPhoneApps.org (https://linuxphoneapps.org) lists apps for Linux phones, each tried
on a phone and rated for how well it works there (`mobile_compatibility`, 1 to 5). Its
content is under CC BY-SA 4.0, so what is made from it is too: the file says so, and
crates/fetch/data/NOTICES.md and SOURCES.md credit it.

Kept: the apps rated 4 or 5 ("works well on a phone"), each by its AppStream id, with the
names Repology knows its packages by. Nothing else is kept.

    python3 scripts/linuxphoneapps.py [apps.json]

With no file it fetches https://linuxphoneapps.org/api/apps.json.
"""
import datetime
import json
import os
import sys
import urllib.request

URL = "https://linuxphoneapps.org/api/apps.json"
OUT = os.path.join(os.path.dirname(__file__), "..", "crates", "fetch", "data", "linuxphoneapps.json")


def main():
    if len(sys.argv) > 1:
        with open(sys.argv[1], encoding="utf-8") as f:
            apps = json.load(f)
    else:
        request = urllib.request.Request(URL, headers={"User-Agent": "crumpet-fetch-data-script"})
        with urllib.request.urlopen(request, timeout=60) as answer:
            apps = json.load(answer)
    kept = {}
    for app in apps:
        extra = app.get("extra") or {}
        taxonomies = app.get("taxonomies") or {}
        app_id = (extra.get("app_id") or "").strip()
        rated = [r for r in taxonomies.get("mobile_compatibility") or [] if str(r).isdigit()]
        if not app_id or not rated or int(rated[0]) < 4:
            continue
        packages = sorted({p.strip() for p in extra.get("repology") or [] if p and p.strip()})
        kept[app_id] = [app_id, int(rated[0]), packages]
    out = {
        "about": "Apps LinuxPhoneApps.org rates 4 or 5 of 5 for how well they work on a phone, by AppStream id, "
        "with the names Repology knows their packages by. From https://linuxphoneapps.org, made by its "
        "contributors, under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/); this file is "
        "cut down from it and is under the same licence. Made by scripts/linuxphoneapps.py.",
        "fetched": datetime.date.today().isoformat(),
        "apps": [kept[k] for k in sorted(kept, key=str.lower)],
    }
    with open(OUT, "w", encoding="utf-8") as f:
        f.write(json.dumps(out, ensure_ascii=False, indent=None, separators=(",", ":")).replace('],[', '],\n['))
        f.write("\n")
    print(f"{len(out['apps'])} apps written to {os.path.normpath(OUT)}")


if __name__ == "__main__":
    main()
