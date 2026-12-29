#!/usr/bin/env python3
"""Make crates/fetch/data/play-installs.txt: how many have installed each app of Google
Play's that Crumpet Fetch's own lists name, as the app's page there says.

Home ranks apps by how many use them, over every store together. Flathub and Homebrew
answer that for all their apps in one request; Google Play says it on each app's own
page, over a megabyte, so a device can't ask for a few hundred of them. The figure is a
round one ("1B+") that moves a step every few years, so a copy made at a release will do.

Google Play's robots.txt leaves an app's own page open to programs. It is read first, and
nothing is asked if that has changed. Four pages are read at a time.

    python3 scripts/play-installs.py

Run it after adding an app of Google Play's to a list, and before a release. An app whose
page can't be read keeps the line it had, and if more than a tenth can't be, nothing is
changed.
"""
import concurrent.futures
import datetime
import os
import re
import sys
import time
import urllib.error
import urllib.request
import urllib.robotparser

SITE = "https://play.google.com"
DATA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "fetch", "data")
OUT = os.path.join(DATA, "play-installs.txt")
AGENT = "crumpet-fetch-play-installs"
PACKAGE = re.compile(r"[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+")
# The figure is the last text before the word, a few tags back.
FIGURE = re.compile(r">([\d.,]+)([KMB]?)\+<(?:[^<>]*>[^<>]{0,40}<){0,12}?[^<>]*>Downloads<")
TIMES = {"": 1, "K": 10**3, "M": 10**6, "B": 10**9}


def ask(url):
    request = urllib.request.Request(url, headers={"User-Agent": AGENT})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return answer.read().decode("utf-8", "replace")


def packages():
    """Every package a list names, each once."""
    found = set()
    for name in sorted(os.listdir(DATA)):
        if name.endswith(".json"):
            with open(os.path.join(DATA, name), encoding="utf-8") as file:
                found.update(re.findall(r'"play:([^"]+)"', file.read()))
    with open(os.path.join(DATA, "play.txt"), encoding="utf-8") as file:
        found.update(line.split(" ", 1)[0] for line in file if line.strip() and not line.startswith("#"))
    return sorted(package for package in found if PACKAGE.fullmatch(package))


def installs(page):
    """"500M+" beside the word Downloads, as a number: at least this many."""
    figure = FIGURE.search(page)
    return int(float(figure[1].replace(",", "")) * TIMES[figure[2]]) if figure else None


def read(package):
    for wait in (0, 5, 20):
        time.sleep(wait)
        try:
            return package, installs(ask(f"{SITE}/store/apps/details?id={package}&hl=en&gl=US"))
        except urllib.error.HTTPError as error:
            if error.code == 404:
                return package, None
        except OSError:
            pass
    return package, None


def main():
    robots = urllib.robotparser.RobotFileParser()
    robots.parse(ask(f"{SITE}/robots.txt").splitlines())
    if not robots.can_fetch(AGENT, f"{SITE}/store/apps/details?id=org.mozilla.firefox"):
        sys.exit("Google Play's robots.txt no longer leaves an app's page open to programs.")
    had = {}
    if os.path.exists(OUT):
        with open(OUT, encoding="utf-8") as file:
            had = dict(line.split() for line in file if line.strip() and not line.startswith("#"))
    wanted = packages()
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        said = dict(pool.map(read, wanted))
    missing = [package for package in wanted if not said[package]]
    if len(missing) * 10 > len(wanted):
        sys.exit(f"{len(missing)} of {len(wanted)} pages could not be read: nothing changed.")
    lines = [f"{package} {said[package] or had[package]}" for package in wanted if said[package] or package in had]
    today = datetime.date.today().isoformat()
    with open(OUT, "w", encoding="utf-8", newline="\n") as file:
        file.write(
            "# How many have installed each app of Google Play's that the other lists name, at least: the\n"
            f"# round figure on its own page there. Made by scripts/play-installs.py on {today}.\n"
        )
        file.write("\n".join(lines) + "\n")
    print(f"{len(lines)} of {len(wanted)}. Without a figure: {', '.join(missing) or 'none'}")


if __name__ == "__main__":
    main()
