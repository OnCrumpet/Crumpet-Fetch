#!/usr/bin/env python3
"""Make crates/fetch/data/well-known.txt: how much each website that Crumpet Fetch's own
lists name is visited, and how widely each website and app is known.

Home ranks apps by how many use them, over every store together. A service with no app at a
store that counts (Netflix, YouTube) is told by its website: the Chrome UX Report says which
are among the 1,000 most visited, the 5,000, and so on to a million. It says no more than
that, and most well-known services are in the first thousand; between those, the one that
Wikipedia has an article on in more languages goes first (Wikidata counts them). That count
is also all there is for an app (Firefox) on a first start with no network, before the
stores have been asked.

Both may be used by anyone, for anything: the report is under CC BY 4.0 (its credit is in
data/NOTICES.md), Wikidata under CC0.

    python3 scripts/well-known.py

Run it after adding a website or an app to a list, and before a release.
"""
import csv
import datetime
import gzip
import io
import json
import os
import re
import sys
import time
import urllib.parse
import urllib.request

REPORT = "https://raw.githubusercontent.com/zakird/crux-top-lists/main/data/global/current.csv.gz"
WIKIDATA = "https://query.wikidata.org/sparql"
DATA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "fetch", "data")
OUT = os.path.join(DATA, "well-known.txt")
AGENT = "well-known/1.0 (Python-urllib)"
HOST = re.compile(r"[a-z0-9-]+(\.[a-z0-9-]+)+")
# What a site's address begins with beside its name, in the report and at Wikidata.
FRONT = ("www.", "m.", "amp.")
AT_ONCE = 200
# Where people really are when they use what a list has at another address.
USED_AT = {
    "sheets.google.com": "docs.google.com",
    "slides.google.com": "docs.google.com",
    "copilot.microsoft.com": "copilot.com",  # it leads there
    "maps.google.com": "google.com",  # google.com/maps: the report has no addresses within a site
    "xbox.com": "play.xbox.com",  # all of Xbox: the cloud gaming has an address of its own
}
# Those the report cannot tell: of Canva it has only an address that counts the opening of
# its letters.
NOT_TOLD = {"canva.com"}
# The English article of what has another name there, or shares its name with other things.
ARTICLE = {
    "AP News": "Associated Press",
    "Mastodon": "Mastodon (social network)",
    "OneNote": "Microsoft OneNote",
    "GeForce NOW": "GeForce Now",
    "WEBTOON": "Webtoon (platform)",
    "Perplexity": "Perplexity AI",
    "iTunes": "ITunes",
    "foobar2000": "Foobar2000",
    "Adobe Acrobat Reader": "Adobe Acrobat",
    "Notion": "Notion (productivity software)",
    "Rufus": "Rufus (software)",
}
# An address that so few languages give is not the one the service goes by there.
FEW = 10


def ask(url, data=None, accept="*/*"):
    for wait in (0, 10, 40):
        time.sleep(wait)
        try:
            request = urllib.request.Request(url, data=data, headers={"User-Agent": AGENT, "Accept": accept})
            with urllib.request.urlopen(request, timeout=90) as answer:
                return answer.read()
        except OSError as error:
            why = error
    sys.exit(f"{url} did not answer: {why}. Nothing was changed.")


def hosts():
    """Every website a list names, each once."""
    found = set()
    for name in sorted(os.listdir(DATA)):
        if name.endswith(".json"):
            with open(os.path.join(DATA, name), encoding="utf-8") as file:
                text = file.read()
            found.update(re.findall(r'"web:([^"/]+)"', text))
            if name == "web.json":
                found.update(re.findall(r'"host": "([^"]+)"', text))
    return sorted(host for host in (host.lower() for host in found) if HOST.fullmatch(host))


def apps():
    """The known apps: the id each has a line by (its website, or else its first), and all."""
    with open(os.path.join(DATA, "essentials.json"), encoding="utf-8") as file:
        for app in json.load(file)["apps"]:
            ids = app["ids"]
            line = next((id.lower() for id in ids if id.startswith("web:")), ids[0])
            yield app["name"], line, ids


def names():
    """What the lists call what has each line."""
    with open(os.path.join(DATA, "web.json"), encoding="utf-8") as file:
        found = {f"web:{site['host'].lower()}": site["name"] for site in json.load(file)["sites"]}
    found.update({line: name for name, line, _ in apps()})
    return found


def bare(host):
    for front in FRONT:
        host = host.removeprefix(front)
    return host


def visited(wanted):
    """The best band of each, by itself or by an address under it (Spotify's is there as
    open.spotify.com)."""
    looked_for, best, by_itself = {USED_AT.get(host, host) for host in wanted} - NOT_TOLD, {}, set()
    rows = csv.reader(io.TextIOWrapper(gzip.GzipFile(fileobj=io.BytesIO(ask(REPORT))), encoding="utf-8"))
    next(rows)
    for origin, band in rows:
        parts = bare(origin.split("://", 1)[-1].lower()).split(".")
        for start in range(len(parts) - 1):
            host = ".".join(parts[start:])
            if host in looked_for:
                best[host] = min(int(band), best.get(host, int(band)))
                by_itself.update([host] if start == 0 else [])
    under = sorted(set(best) - by_itself)
    print(f"Only by an address under it, look whether that is where people use it: {', '.join(under) or 'none'}")
    return {host: best[at] for host in wanted if (at := USED_AT.get(host, host)) in best}


def ask_wikidata(values, what):
    """Each value, and in how many languages Wikipedia has an article on what it belongs to."""
    for at in range(0, len(values), AT_ONCE):
        some = " ".join(values[at : at + AT_ONCE])
        articles = '?article schema:about ?it; schema:isPartOf/wikibase:wikiGroup "wikipedia".'
        # (Taken in the order they are written. In the order Wikidata picks by itself, it can
        # start with every article there is, and gives up after a minute with "500".)
        where = f'hint:Query hint:optimizer "None". VALUES ?v {{ {some} }} {what} {articles}'
        query = f"SELECT ?v ?it (COUNT(?article) AS ?n) WHERE {{ {where} }} GROUP BY ?v ?it"
        data = urllib.parse.urlencode({"query": query}).encode()
        for row in json.loads(ask(WIKIDATA, data, "application/sparql-results+json"))["results"]["bindings"]:
            yield row["v"]["value"], int(row["n"]["value"])
        time.sleep(1)


def languages(wanted):
    """In how many languages Wikipedia has an article on each: on what gives this as its website, or has this id at a store. Some give another address
    (Gmail, Apple Music): those are looked up by the English article of their name, if that
    is on something with a website."""
    most = {}

    def told(line, number):
        most[line] = max(number, most.get(line, 0))

    # (WhatsApp's own website is not the one it is used at, web.whatsapp.com.)
    # (Nor is an address that is not where it is used: all of Xbox. Its name finds it.)
    home = {host.removeprefix("web."): f"web:{host}" for host in wanted if host not in USED_AT}
    urls = [f"<{way}://{www}{host}{end}>" for host in home for way in ("https", "http") for www in ("", "www.") for end in ("", "/")]
    for url, number in ask_wikidata(urls, "?it wdt:P856 ?v."):
        host = urllib.parse.urlsplit(url).netloc
        told(home[host if host in home else host.removeprefix("www.")], number)
    for store, what in (("flathub:", "P4655"), ("play:", "P3418")):
        line_of = {id.removeprefix(store): line for _, line, ids in apps() for id in ids if id.startswith(store)}
        for id, number in ask_wikidata([f'"{id}"' for id in line_of], f"?it wdt:{what} ?v."):
            told(line_of[id], number)
    called = {ARTICLE.get(name, name): line for line, name in names().items() if most.get(line, 0) < FEW}
    article = "?a schema:name ?v; schema:isPartOf <https://en.wikipedia.org/>; schema:about ?it. FILTER EXISTS { ?it wdt:P856 [] }"
    for name, number in ask_wikidata([f'"{name}"@en' for name in called], article):
        print(f"By its name: {name}, {number}")
        told(called[name], number)
    return most


def main():
    wanted = hosts()
    band, known = visited(wanted), languages(wanted)
    listed = sorted({f"web:{host}" for host in wanted} | {line for _, line, _ in apps()})
    if len(band) * 2 < len(wanted) or len(known) * 2 < len(listed):
        sys.exit(f"Too few were found ({len(band)} and {len(known)}): nothing was changed.")
    # (OneDrive is in both lists, and only one of them has its website.)
    site_of = {}
    for line, name in names().items():
        site_of.setdefault(name, line)
    lines = []
    for line in listed:
        both = {line, site_of[names()[line]]} if line in names() else {line}
        bands = [band[at] for at in (id.removeprefix("web:") for id in both) if at in band]
        lines.append((line, min(bands, default=0), max(known.get(id, 0) for id in both)))
    with open(OUT, "w", encoding="utf-8", newline="\n") as file:
        file.write(
            "# The websites and apps that the other lists name. After each: among how many of the websites\n"
            "# most visited by Chrome's users worldwide it is (Chrome UX Report, CC BY 4.0, via\n"
            "# github.com/zakird/crux-top-lists; 0: not told, or not a website), and in how\n"
            "# many languages Wikipedia tells of it (Wikidata, CC0).\n"
            f"# Made by scripts/well-known.py on {datetime.date.today().isoformat()}.\n"
        )
        file.writelines(f"{line} {among} {told}\n" for line, among, told in lines)
    few = [f"{line} ({told})" for line, among, told in lines if told < FEW]
    print(f"{len(lines)} lines. Look whether Wikipedia has more on: {', '.join(few) or 'none'}")


if __name__ == "__main__":
    main()
