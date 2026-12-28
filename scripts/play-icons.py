#!/usr/bin/env python3
"""Make crates/fetch/data/play-icons.txt: where Google Play keeps the pictures of the apps
Crumpet Fetch's own lists name.

A list says an app's name and package, and only the app's own page on Google Play says
where its picture is. That page is over a megabyte (some 215 KB as sent), so a home page
with forty such apps would fetch nine megabytes to show their icons. With the addresses
kept here it fetches the icons alone.

Google Play's robots.txt leaves an app's own page open to programs. It is read first, and
nothing is asked if that has changed. Four pages are read at a time, about four a second.

    python3 scripts/play-icons.py

Run it after adding an app of Google Play's to a list, and before a release: an app that has
changed its picture since is found again through its page, but keeps its old picture where
Google still serves it, until its page is opened. An app whose page can't be read keeps the
line it had, and if more than a tenth can't be, nothing is changed.
"""
import concurrent.futures
import datetime
import http.client
import json
import os
import re
import sys
import time
import urllib.request
import urllib.robotparser

SITE = "https://play.google.com"
DATA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "fetch", "data")
OUT = os.path.join(DATA, "play-icons.txt")
AGENT = "crumpet-fetch-play-icons"
PACKAGE = re.compile(r"[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+")
PICTURE = re.compile(r"https://play-lh\.googleusercontent\.com/([A-Za-z0-9_/-]+)")
BLOCK = re.compile(r'<script type="application/ld\+json"[^>]*>(.*?)</script>', re.S)


def ask(url):
    request = urllib.request.Request(url, headers={"User-Agent": AGENT})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return answer.read().decode("utf-8", "replace")


def packages():
    """Every package a list names, each once."""
    found = set()
    for name in sorted(os.listdir(DATA)):
        path = os.path.join(DATA, name)
        if name.endswith(".json"):
            with open(path, encoding="utf-8") as file:
                found.update(re.findall(r'"play:([^"]+)"', file.read()))
    with open(os.path.join(DATA, "play.txt"), encoding="utf-8") as file:
        found.update(line.split(" ", 1)[0] for line in file if line.strip() and not line.startswith("#"))
    return sorted(package for package in found if PACKAGE.fullmatch(package))


def picture_on(page):
    """The app's picture, as the page's block of structured data names it."""
    for block in BLOCK.findall(page):
        try:
            said = json.loads(block)
        except ValueError:
            continue
        if isinstance(said, dict) and said.get("@type") == "SoftwareApplication":
            found = PICTURE.fullmatch(str(said.get("image") or ""))
            return found and found.group(1)
    return None


def page_of(package):
    return f"{SITE}/store/apps/details?id={package}&hl=en&gl=US"


def look(package):
    """An app's picture, else why there is none. A second at least for each."""
    began = time.monotonic()
    try:
        return picture_on(ask(page_of(package))), "no picture on its page"
    except (OSError, http.client.HTTPException) as error:
        return None, error
    finally:
        time.sleep(max(0, 1 - (time.monotonic() - began)))


def kept():
    """What the file says now: {package: (picture, the day it was first found there)}."""
    if not os.path.exists(OUT):
        return {}
    with open(OUT, encoding="utf-8") as file:
        lines = [line.split() for line in file if line.strip() and not line.startswith("#")]
    return {package: (picture, day) for package, picture, day in lines}


def gathered(before):
    """The same as the pages say today, and what could not be read."""
    names, today = packages(), str(datetime.date.today())
    now, trouble = {}, []
    with concurrent.futures.ThreadPoolExecutor(4) as readers:
        for package, (picture, why) in zip(names, readers.map(look, names)):
            if not picture:
                trouble.append(f"{package}: {why}")
                if len(trouble) > len(names) // 10:
                    # (Offline, or turned away: that says nothing about so many apps.)
                    readers.shutdown(wait=True, cancel_futures=True)
                    sys.exit("Too many pages could not be read. Nothing was changed.\n" + "\n".join(trouble))
            if package in before and picture in (None, before[package][0]):
                now[package] = before[package]
            elif picture:
                now[package] = (picture, today)
    return now, trouble


def main():
    rules = urllib.robotparser.RobotFileParser()
    rules.parse(ask(f"{SITE}/robots.txt").splitlines())
    if not rules.can_fetch(AGENT, page_of("org.example.app")):
        sys.exit("Google Play's robots.txt no longer lets programs read an app's page: nothing was changed.")
    if not os.access(DATA, os.W_OK):
        sys.exit(f"{DATA} can't be written to.")
    before = kept()
    now, trouble = gathered(before)
    with open(OUT + ".new", "w", encoding="utf-8", newline="\n") as file:
        file.write("# Where Google Play keeps the pictures of the apps on Crumpet Fetch's lists: package name, what\n")
        file.write("# follows https://play-lh.googleusercontent.com/, and the day that was first found on the app's\n")
        file.write("# page. Made by scripts/play-icons.py.\n")
        file.writelines(f"{package} {picture} {day}\n" for package, (picture, day) in sorted(now.items()))
    os.replace(OUT + ".new", OUT)
    changed = sum(before.get(package) != picture for package, picture in now.items())
    print(f"{len(now)} pictures, {changed} new or changed.")
    print("\n".join(trouble))


if __name__ == "__main__":
    main()
