#!/usr/bin/env python3
"""Makes the list of podcasts that crates/fetch/src/listen/podcasts.rs reads.

    podcasts.py <podcastindex_feeds.db> <known.csv> <out.gz>

The first is Podcast Index's whole index, unpacked from
https://public.podcastindex.org/podcastindex_feeds.db.tgz (1.9 GB, 5 GB unpacked, made anew
every week). Its promise: "The core, categorized index will always be available for free, for
any use" (https://podcastindex.org, read 2026-12-29).

The second says which shows are known beyond their own listeners: how many Wikipedias have an
article about each. From Wikidata (CC0), as CSV, asked for with KNOWN below:

    curl -G https://query.wikidata.org/sparql -H 'Accept: text/csv' \\
         --data-urlencode "query=$(podcasts.py --query)" -o known.csv

What is kept: shows with three episodes or more and a new one in the last 120 days, that
the index itself asks after often (its "priority"; what is behind that number it does not
say, but the shows everybody knows have it, and copies of them do not). In languages other
than English the next step down is kept too: fewer shows are made in them. A show that
Wikidata knows is kept whatever the index thinks of it, and has 400 days: some of the best
known take their time.

What is left out: shows in pictures, which this is not a player for, and a show with the name
of another and as many episodes, give or take a tenth. Those are somebody's upload of
another's show. The one that has been listed longest stays.

podcasts-weekly.yml beside this file is what makes the list each week.

Reading the whole index takes a few minutes, nearly all of them spent by the disk.
"""

import csv
import datetime
import gzip
import re
import sqlite3
import sys

KNOWN = "SELECT ?i ?id ?s WHERE { ?i wdt:P5842 ?id ; wikibase:sitelinks ?s }"

# The index's words for what a show is about, as the letters the reader has for them.
# (Of a pair such as "Society & Culture" the index makes two words.)
KINDS = {
    "news": "n", "politics": "n", "comedy": "c", "true crime": "t", "society": "s", "history": "h",
    "science": "i", "technology": "w", "business": "b", "health": "l", "education": "e", "arts": "a",
    "fiction": "f", "sports": "p", "music": "m", "tv": "v", "leisure": "g", "games": "g", "kids": "k",
    "religion": "r", "government": "o",
}

DAY = 24 * 60 * 60
ALIVE_FOR = 120 * DAY
KNOWN_ALIVE_FOR = 400 * DAY

PICTURES = (".mp4", ".m4v", ".mov", ".webm", ".pdf")


def field(text, most):
    """In one line, without what would end a field."""
    return re.sub(r"\s+", " ", re.sub(r"<[^>]*>", " ", text or "")).strip()[:most]


def folded(title):
    # (One of nothing but signs is its signs.)
    return re.sub(r"\W+", " ", title.lower()).strip() or title.strip()


def known(path):
    by_number = {}
    with open(path, encoding="utf-8", newline="") as file:
        for row in csv.DictReader(file):
            digits = re.sub(r"\D", "", row["id"])
            if digits:
                by_number[int(digits)] = max(by_number.get(int(digits), 0), int(row["s"]))
    return by_number


def is_kept(show, made, wikipedias):
    if (show["newestEnclosureUrl"] or "").split("?")[0].lower().endswith(PICTURES):
        return False
    if show["itunesId"] in wikipedias:
        return True
    english = (show["language"] or "en").lower().startswith("en")
    return show["newestItemPubdate"] > made - ALIVE_FOR and (show["priority"] or 0) >= (4 if english else 3)


def standing(show, wikipedias):
    """How far up it goes: first those an encyclopedia knows, then by the index's numbers."""
    number = show["itunesId"] or 0
    in_wikidata = number in wikipedias
    return (
        min(wikipedias.get(number, 0), 9) * 100
        + (50 if in_wikidata else 0)
        + (show["priority"] or 0) * 4
        + (3 if (show["popularityScore"] or 0) >= 9 else 0)
    )


def copies(shows):
    """The places in the list of those that are another's show again."""
    same = {}
    for at, show in enumerate(shows):
        same.setdefault(folded(show["title"]), []).append(at)
    out = set()
    for places in same.values():
        # (The number Apple gave it grows with time. One without a number comes last.)
        places.sort(key=lambda at: (shows[at]["itunesId"] or float("inf"), shows[at]["id"]))
        for i, at in enumerate(places):
            mine = shows[at]["episodeCount"]
            earlier = [shows[one]["episodeCount"] for one in places[:i] if one not in out]
            if any(abs(mine - theirs) <= max(3, theirs * 0.1) for theirs in earlier):
                out.add(at)
    return out


def main():
    if sys.argv[1:] == ["--query"]:
        print(KNOWN)
        return
    index, wikidata, target = sys.argv[1:]
    wikipedias = known(wikidata)
    base = sqlite3.connect(f"file:{index}?mode=ro", uri=True)
    base.row_factory = sqlite3.Row
    made = base.execute("SELECT max(lastUpdate) FROM podcasts WHERE lastUpdate < strftime('%s', 'now')").fetchone()[0]
    shows = [
        show
        for show in base.execute(
            "SELECT * FROM podcasts WHERE dead = 0 AND newestItemPubdate > ? AND episodeCount >= 3"
            " AND (duplicateOf IS NULL OR duplicateOf = '') AND url LIKE 'http%' AND trim(title) != ''",
            (made - KNOWN_ALIVE_FOR,),
        )
        if is_kept(show, made, wikipedias)
    ]
    left_out = copies(shows)
    lines = []
    for at, show in enumerate(shows):
        if at in left_out:
            continue
        kinds = []
        for n in range(1, 11):
            letter = KINDS.get(show[f"category{n}"])
            if letter and letter not in kinds:
                kinds.append(letter)
        rank = standing(show, wikipedias)
        lines.append((-rank, show["id"], "\t".join([
            str(show["id"]), str(rank), field(show["language"], 8).lower(), "e" if show["explicit"] else "",
            "".join(kinds[:4]), field(show["title"], 160), field(show["itunesAuthor"], 80), field(show["url"], 1000),
            field(show["imageUrl"], 500), field(show["description"], 140),
        ])))
    lines.sort()
    day = datetime.datetime.fromtimestamp(made, datetime.timezone.utc).date().isoformat()
    text = f"crumpet podcasts 1 {day}\n" + "".join(line + "\n" for _, _, line in lines)
    # (No time in it: the same index makes the same file.)
    with open(target, "wb") as file, gzip.GzipFile(filename="", mode="wb", fileobj=file, mtime=0) as packed:
        packed.write(text.encode("utf-8"))
    print(f"{len(lines)} shows, {len(left_out)} copies left out, index of {day}")


if __name__ == "__main__":
    main()
