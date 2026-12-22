#!/usr/bin/env python3
"""Make crates/fetch/data/linuxphoneapps.json from LinuxPhoneApps.org's list of apps.

LinuxPhoneApps.org (https://linuxphoneapps.org) lists apps for Linux phones, each tried
on a phone and rated for how well it works there (`mobile_compatibility`, 1 to 5). Its
content is under CC BY-SA 4.0, so what is made from it is too: the file says so, and
crates/fetch/data/NOTICES.md and SOURCES.md credit it.

Kept: the apps rated 4 or 5 ("works well on a phone"), each by its AppStream id, with the
names its packages have at each family of distributions. The list itself has only the
name Repology files an app under ("chatty-im"), which is often not a package's
("chatty"): Repology (https://repology.org) is asked for those, one request a second.

    python3 scripts/linuxphoneapps.py [apps.json [names.json]]

With no files it fetches https://linuxphoneapps.org/api/apps.json and asks Repology
(some ten minutes). names.json keeps Repology's answers: {project: [[repo, source, binary]]}.
"""
import datetime
import json
import os
import re
import sys
import time
import urllib.parse
import urllib.request

URL = "https://linuxphoneapps.org/api/apps.json"
OUT = os.path.join(os.path.dirname(__file__), "..", "crates", "fetch", "data", "linuxphoneapps.json")

# Repology's repositories, by the package manager Crumpet Fetch asks (its id prefixes).
REPOS = {
    "pacman": r"arch",
    "aur": r"aur",
    "apk": r"alpine_(edge|3_2[4-9])",
    "apt": r"debian_(unstable|1[3-9])|ubuntu_2[6-9]_\d\d",
    "dnf": r"fedora_(rawhide|4[3-9])",
    "zypper": r"opensuse_(tumbleweed|leap_1[5-9]_\d)",
}
# What comes beside an app in a package of its own.
BESIDE = re.compile(r"-(dbg|dbgsym|debug|dev|devel|docs?|lang|l10n|data|common|libs?|systemd|openrc|pyc|tests?|[a-z]+-completion)$")
# Repology files another program of the same name with it: Linux Mint's image viewer
# beside KDE's Pix.
MIXED_UP = {"pix"}


def ask_repology(project):
    url = "https://repology.org/api/v1/project/" + urllib.parse.quote(project)
    request = urllib.request.Request(url, headers={"User-Agent": "linuxphoneapps-names-script"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        rows = json.load(answer)
    time.sleep(1.2)
    return [[row["repo"], row.get("srcname") or "", row.get("binname") or ""] for row in rows]


def packages_of(project, rows):
    """The names one project's packages go by, by package manager."""
    found = {}
    if project in MIXED_UP:
        return found
    for manager, repos in REPOS.items():
        built = {}
        for repo, source, binary in rows:
            if re.fullmatch(repos, repo):
                built.setdefault((repo, source), set()).add(binary or source)
        for (_, source), names in built.items():
            names = {name for name in names if name and not BESIDE.search(name)}
            if names:
                found.setdefault(manager, set()).add(source if source in names else min(names, key=lambda n: (len(n), n)))
    # Anybody may take a name on the AUR ("echo", "mt"): it counts only where a
    # distribution has the app too.
    if set(found) == {"aur"}:
        return {}
    return found


def main():
    answers = {}
    if len(sys.argv) > 2:
        with open(sys.argv[2], encoding="utf-8") as f:
            answers = json.load(f)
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
        packages = {}
        for project in sorted({p.strip() for p in extra.get("repology") or [] if p and p.strip()}):
            if project not in answers:
                answers[project] = ask_repology(project)
            for manager, names in packages_of(project, answers[project]).items():
                packages.setdefault(manager, set()).update(names)
        kept[app_id] = [app_id, int(rated[0]), {manager: sorted(packages[manager]) for manager in sorted(packages)}]
    out = {
        "about": "Apps LinuxPhoneApps.org rates 4 or 5 of 5 for how well they work on a phone, by AppStream id, "
        "with the names of their packages by package manager (as Repology.org has them). From https://linuxphoneapps.org, made by its "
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
