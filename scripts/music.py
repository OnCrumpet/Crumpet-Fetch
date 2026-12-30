#!/usr/bin/env python3
"""Makes the list of music that crates/fetch/src/music/list.rs reads.

    music.py <core> <listeners> <out> [--day 2026-12-29]
    music.py --tables

* <core>: the folder with tables of MusicBrainz's core download (`mbdump.tar.bz2`), which is
  CC0. Nothing from its other downloads: those are for non-commercial use only, tags and
  ratings among them. `--tables` says which tables: 22 GB of them, unpacked.
* <listeners>: how many people listen to what (`music-listeners.py`, from ListenBrainz's
  statistics, CC0 as well).

What is kept: the 50,000 artists most people listen to; their albums that twenty people or
more listen to, and four of each at least; the 100,000 albums most listened to, by whoever;
and the 50,000 best known songs. "New" is one album of an artist, by how many people listen to
it this month; "popular now" two at most. (Without that a whole row was one band's.)

Writes `music-v1.txt`, the list a device searches (32 MB, 17 packed), and `songs-v1/00.txt` to
`ff.txt`, the songs of each album, of which a device fetches the one it needs (150 kB packed).

music-monthly.yml beside this file is what makes the list each month. It takes about ten
minutes and 4 GB of memory.
"""
import argparse
import base64
import collections
import datetime
import os
import re
import sys
import time
import uuid

START = time.time()


TABLES = (
    "artist artist_credit artist_credit_name release_group release_group_secondary_type_join release"
    " release_country release_unknown_country url l_artist_url l_release_url l_release_group_url link medium track recording"
).split()


def say(*words):
    print(f"{time.time() - START:6.0f}s", *words, flush=True)


ESCAPES = {"\\t": " ", "\\n": " ", "\\r": " ", "\\b": "", "\\f": " ", "\\v": " ", "\\\\": "\\"}


def text(field):
    """A field of text as it is shown: on one line."""
    if "\\" in field:
        field = re.sub(r"\\[tnrbfv\\]", lambda found: ESCAPES[found.group()], field)
    return " ".join(field.split())


def rows(folder, name):
    with open(os.path.join(folder, name), encoding="utf-8", newline="\n") as file:
        for line in file:
            yield line.rstrip("\n").split("\t")


def short(mbid):
    """A MusicBrainz id in 22 letters instead of 36."""
    return base64.urlsafe_b64encode(uuid.UUID(mbid).bytes).decode().rstrip("=")


# Which addresses lead to an artist or an album at which service. Only the id is kept, and
# only one that is written as that service writes them.
SERVICES = [
    ("s", "artist", re.compile(r"^https?://open\.spotify\.com/artist/([A-Za-z0-9]{22})$")),
    ("s", "album", re.compile(r"^https?://open\.spotify\.com/album/([A-Za-z0-9]{22})$")),
    ("a", "artist", re.compile(r"^https?://(?:music|itunes)\.apple\.com/(?:[a-z]{2}/)?artist/(?:[^/]+/)?(?:id)?(\d{3,12})$")),
    ("a", "album", re.compile(r"^https?://(?:music|itunes)\.apple\.com/(?:[a-z]{2}/)?album/(?:[^/]+/)?(?:id)?(\d{3,12})$")),
    ("d", "artist", re.compile(r"^https?://www\.deezer\.com/artist/(\d{1,12})$")),
    ("d", "album", re.compile(r"^https?://www\.deezer\.com/album/(\d{1,12})$")),
    ("t", "artist", re.compile(r"^https?://(?:www\.|listen\.)?tidal\.com/(?:browse/)?artist/(\d{1,12})$")),
    ("t", "album", re.compile(r"^https?://(?:www\.|listen\.)?tidal\.com/(?:browse/)?album/(\d{1,12})$")),
    ("y", "artist", re.compile(r"^https?://music\.youtube\.com/channel/(UC[A-Za-z0-9_-]{22})$")),
    ("y", "album", re.compile(r"^https?://music\.youtube\.com/playlist\?list=(OLAK5uy_[A-Za-z0-9_-]{33})$")),
    ("c", "artist", re.compile(r"^https?://soundcloud\.com/([a-z0-9_-]{2,60})$")),
    ("c", "album", re.compile(r"^https?://soundcloud\.com/([a-z0-9_-]{2,60}/sets/[a-z0-9_-]{1,120})$")),
    ("b", "artist", re.compile(r"^https?://([a-z0-9-]{2,63})\.bandcamp\.com/?$")),
    ("b", "album", re.compile(r"^https?://([a-z0-9-]{2,63}\.bandcamp\.com/album/[a-z0-9_-]{1,150})$")),
    ("q", "artist", re.compile(r"^https?://(?:open|play)\.qobuz\.com/artist/(\d{1,12})$")),
    ("q", "album", re.compile(r"^https?://(?:(?:open|play)\.qobuz\.com/album/|www\.qobuz\.com/[a-z-]+/album/[^/]+/)([a-z0-9]{6,20})$")),
    ("z", "artist", re.compile(r"^https?://music\.amazon\.[a-z.]{2,6}/artists/(B[A-Z0-9]{9})$")),
    ("z", "album", re.compile(r"^https?://music\.amazon\.[a-z.]{2,6}/albums/(B[A-Z0-9]{9})$")),
    ("w", "artist", re.compile(r"^https?://www\.wikidata\.org/wiki/Q(\d{1,12})$")),
    ("w", "album", re.compile(r"^https?://www\.wikidata\.org/wiki/Q(\d{1,12})$")),
]
LIKELY = re.compile(r"spotify|apple\.com|deezer|tidal\.com|music\.youtube|soundcloud|bandcamp|qobuz|music\.amazon|wikidata")
KINDS = {"1": "a", "3": "e", "2": "s"}  # album, EP, single
# Secondary types, by the number MusicBrainz has them under: 1 compilation, 2 soundtrack,
# 6 live, 7 remix, 8 DJ mix, 9 mixtape. Spoken ones (3, 4, 5, 11, 12) and demos (10) are
# left out: interviews, audiobooks and what was never put out.
SECOND = {"1": "c", "2": "o", "6": "l", "7": "r", "8": "r", "9": ""}
NOT_MUSIC = {"3", "4", "5", "10", "11", "12"}
VARIOUS = {"89ad4ac3-39f7-470e-963a-56509c546377", "125ec42a-7229-4250-afc5-e057484327fe"}


def main():
    if sys.argv[1:] == ["--tables"]:
        return print("\n".join(f"mbdump/{name}" for name in TABLES))
    ask = argparse.ArgumentParser()
    ask.add_argument("core")
    ask.add_argument("listeners")
    ask.add_argument("out")
    ask.add_argument("--artists", type=int, default=50000)
    ask.add_argument("--albums", type=int, default=100000, help="most played albums, by whoever")
    ask.add_argument("--people", type=int, default=20, help="who have to listen to an album")
    ask.add_argument("--at-least", type=int, default=4, help="albums of an artist, whoever listens")
    ask.add_argument("--each", type=int, default=150, help="most albums of an artist")
    ask.add_argument("--songs", type=int, default=50000)
    ask.add_argument("--new-days", type=int, default=60)
    ask.add_argument("--day", help="the day the download is of")
    ask = ask.parse_args()
    day = datetime.date.fromisoformat(ask.day) if ask.day else datetime.date.today()
    core = ask.core

    def heard(name, most=None):
        found = {}
        for mbid, count in rows(ask.listeners, name + ".tsv"):
            if most is not None and len(found) >= most:
                break
            found[mbid] = int(count)
        return found

    # Artists: the ones most people listen to.
    by_people = heard("artists_all_time")
    wanted = {}
    for mbid in by_people:
        if mbid not in VARIOUS and len(wanted) < ask.artists:
            wanted[mbid] = len(wanted)
    artists, number_of = {}, {}
    for row in rows(core, "artist"):
        if row[1] in wanted:
            number_of[row[0]] = row[1]
            name, latin = text(row[2]), ""
            if any(char.isalpha() and char > "\u024f" for char in name):
                # Written in other letters: MusicBrainz sorts it by its name in Latin ones.
                family, comma, given = text(row[3]).partition(", ")
                latin = f"{given} {family}" if comma else family
            artists[row[1]] = [name, latin if latin != name else "", {"1": "p", "2": "g", "5": "g", "6": "g"}.get(row[10], ""), row[4] if row[4] != "\\N" else ""]
    say("artists", len(artists))

    credits_of = collections.defaultdict(list)
    for row in rows(core, "artist_credit_name"):
        if row[2] in number_of:
            credits_of[row[0]].append(number_of[row[2]])
    credits_of = dict(credits_of)
    say("credits", len(credits_of))

    spoken, second = set(), {}
    for row in rows(core, "release_group_secondary_type_join"):
        if row[1] in NOT_MUSIC:
            spoken.add(row[0])
        elif SECOND.get(row[1]):
            second[row[0]] = second.get(row[0], "") + SECOND[row[1]]

    top_albums = heard("release_groups_all_time")
    month = heard("release_groups_month")
    best = set(list(top_albums)[: ask.albums]) | set(list(month)[:2000])
    groups, credit_names = {}, {}
    maybe_new = {}
    for row in rows(core, "release_group"):
        number, mbid, name, credit, kind = row[:5]
        if number in spoken or kind not in KINDS:
            continue
        known = credit in credits_of
        # Everything longer than a single by an artist who is in, and whatever is popular.
        # Live and collected albums only where somebody listens to them: some bands have
        # hundreds.
        plain = not (set(second.get(number, "")) & set("clr"))
        if mbid in best or (known and kind != "2" and (plain or top_albums.get(mbid, 0) >= ask.people)):
            groups[number] = [mbid, text(name), credit, KINDS[kind] + second.get(number, "")]
            credit_names[credit] = ""
        elif known:
            maybe_new[number] = [mbid, text(name), credit, KINDS[kind] + second.get(number, "")]
    say("albums", len(groups), "and singles that may be new", len(maybe_new))

    official, of_release = set(), {}
    for row in rows(core, "release"):
        if row[4] in groups or row[4] in maybe_new:
            of_release[row[0]] = row[4]
            if row[5] == "1":
                official.add(row[0])
    dates = {}
    for name, first in (("release_country", 2), ("release_unknown_country", 1)):
        for row in rows(core, name):
            group = of_release.get(row[0])
            if group is None or row[0] not in official or row[first] == "\\N":
                continue
            date = tuple(int(part) if part != "\\N" else 0 for part in row[first:first + 3])
            # (One with no day is later than one with a day in the same year.)
            order = tuple(part or 99 for part in date)
            if group not in dates or order < dates[group][0]:
                dates[group] = (order, date)
    since = day - datetime.timedelta(days=ask.new_days)

    def is_new(group):
        date = dates.get(group, (None, (0, 0, 0)))[1]
        return all(date) and (since.year, since.month, since.day) <= date <= (day.year, day.month, day.day)

    for number, group in maybe_new.items():
        if is_new(number):
            groups[number] = group
            credit_names[group[2]] = ""
    maybe_new = None
    has_official = {of_release[release] for release in official}
    groups = {number: group for number, group in groups.items() if number in has_official}
    of_release = {release: group for release, group in of_release.items() if group in groups}
    # Of those, the ones somebody listens to, and of each artist the best known however few
    # that is: an artist's page is never empty, and no list has their three thousand.
    in_order = sorted(groups, key=lambda number: (-top_albums.get(groups[number][0], 0), number))
    kept, of_artist = set(), collections.Counter()
    for number in in_order:
        mbid, _, credit, _ = groups[number]
        lead = (credits_of.get(credit) or [None])[0]
        most = ask.each if top_albums.get(mbid, 0) >= ask.people else ask.at_least
        if lead is None or mbid in best or is_new(number) or of_artist[lead] < most:
            kept.add(number)
            of_artist[lead] += 1
    groups = {number: group for number, group in groups.items() if number in kept}
    of_release = {release: group for release, group in of_release.items() if group in groups}
    say("official albums", len(in_order), "kept", len(groups), "releases", len(of_release))
    for row in rows(core, "artist_credit"):
        if row[0] in credit_names:
            credit_names[row[0]] = text(row[1])

    # Links to the services.
    ended = {row[0] for row in rows(core, "link") if row[-1] == "t"}
    urls = {}
    for row in rows(core, "url"):
        if LIKELY.search(row[2]):
            urls[row[0]] = row[2]
    say("addresses", len(urls))
    links = {"artist": collections.defaultdict(collections.Counter), "album": collections.defaultdict(collections.Counter)}

    def link(kind, whose, address):
        for service, only, pattern in SERVICES:
            if only == kind:
                found = pattern.match(address)
                if found:
                    links[kind][whose][service + found.group(1)] += 1
                    return

    artist_rows = {number: mbid for number, mbid in number_of.items()}
    for row in rows(core, "l_artist_url"):
        if row[2] in artist_rows and row[3] in urls and row[1] not in ended:
            link("artist", artist_rows[row[2]], urls[row[3]])
    for name, group_of in (("l_release_group_url", lambda one: one if one in groups else None),
                           ("l_release_url", lambda one: of_release.get(one) if one in official else None)):
        for row in rows(core, name):
            if row[3] in urls and row[1] not in ended:
                group = group_of(row[2])
                if group is not None:
                    link("album", group, urls[row[3]])
    urls = None
    say("linked artists", len(links["artist"]), "albums", len(links["album"]))

    def chosen(counts):
        """One id a service: the one on most of an album's editions, else the lowest."""
        ids = {}
        for found, count in sorted(counts.items(), key=lambda one: (-one[1], len(one[0]), one[0])):
            ids.setdefault(found[0], found)
        return " ".join(ids[service] for service in "sadtycbqzw" if service in ids)

    # In order of how many people listen, so that what is first is best known.
    artist_list = sorted(artists, key=lambda mbid: (-by_people[mbid], mbid))
    place = {mbid: index for index, mbid in enumerate(artist_list)}
    loudest = {number: max((by_people[mbid] for mbid in credits_of.get(group[2], ())), default=0) for number, group in groups.items()}
    album_list = sorted(groups, key=lambda number: (-top_albums.get(groups[number][0], 0), -loudest[number], groups[number][0]))
    album_place = {number: index for index, number in enumerate(album_list)}

    def row_of(numbers, each):
        """The first 400 of these, and no more than `each` of one artist."""
        found, of = [], collections.Counter()
        for number in numbers:
            lead = (credits_of.get(groups[number][2]) or [number])[0]
            if of[lead] < each and len(found) < 400:
                of[lead] += 1
                found.append(number)
        return found

    def this_month(number):
        return month.get(groups[number][0], 0)

    # New: albums, and none that collects, remixes or repeats on a stage what was there.
    # First those most people listen to already, then those of the best known.
    fresh = (number for number in groups if groups[number][3] in ("a", "ao") and is_new(number))
    new = row_of(sorted(fresh, key=lambda number: (-this_month(number), -loudest[number], album_place[number])), 1)
    played = (number for number in groups if this_month(number) >= 5)
    now = row_of(sorted(played, key=lambda number: (-this_month(number), album_place[number])), 2)

    # The songs of each album: of the official edition with the fewest discs and songs that
    # has a date, which is the album as most people know it.
    media, songs_of = collections.defaultdict(list), {}
    for row in rows(core, "medium"):
        if row[1] in official and row[1] in of_release:
            media[row[1]].append((int(row[2]), row[0]))
    release_of_medium = {medium: release for release, all_of in media.items() if len(all_of) <= 4 for _, medium in all_of}
    counts = collections.Counter()
    for row in rows(core, "track"):
        release = release_of_medium.get(row[3])
        if release is not None:
            counts[release] += 1
    say("releases with songs", len(counts))
    editions = collections.defaultdict(list)
    for release, count in counts.items():
        editions[of_release[release]].append((len(media[release]), count, int(release)))
    edition = {}
    for group, all_of in editions.items():
        fewest = min(one[0] for one in all_of)
        # The most usual number of songs among those: not the shortest promotional disc.
        usual = collections.Counter(one[1] for one in all_of if one[0] == fewest).most_common(1)[0][0]
        edition[str(min(one[2] for one in all_of if one[0] == fewest and one[1] == usual))] = group
    disc = {medium: (position, edition[release]) for release, all_of in media.items() if release in edition for position, medium in all_of}
    release_of_medium = counts = editions = media = None
    top_songs = heard("recordings_all_time", ask.songs * 3)
    song_rows = {}
    for row in rows(core, "recording"):
        if row[1] in top_songs:
            song_rows[row[0]] = top_songs[row[1]]
    tracks, songs = collections.defaultdict(list), {}
    for row in rows(core, "track"):
        at = disc.get(row[3])
        if at is None or row[-1] == "t":
            continue
        position, group = at
        name = text(row[6])
        length = str(round(int(row[8]) / 1000)) if row[8] != "\\N" else ""
        own = "" if row[7] == groups[group][2] else row[7]
        tracks[group].append((position, int(row[4]), name, length, own))
        if own:
            credit_names.setdefault(own, None)
        people = song_rows.get(row[2])
        if people:
            # The album before the single and the collection, then the best known.
            kind = groups[group][3]
            order = (kind[:1] != "a" or "c" in kind, album_place[group])
            if row[2] not in songs or order < songs[row[2]][0]:
                songs[row[2]] = (order, people, name, group, own)
    say("albums with songs", len(tracks), "songs", len(songs))
    for row in rows(core, "artist_credit"):
        if row[0] in credit_names and credit_names[row[0]] is None:
            credit_names[row[0]] = text(row[1])

    os.makedirs(os.path.join(ask.out, "songs-v1"), exist_ok=True)
    with open(os.path.join(ask.out, "music-v1.txt"), "w", encoding="utf-8", newline="\n") as file:
        file.write(f"crumpet-music\t1\t{day.isoformat()}\n")
        file.write(f"artists\t{len(artist_list)}\n")
        for mbid in artist_list:
            name, latin, kind, begun = artists[mbid]
            file.write("\t".join((short(mbid), name, latin, kind, begun, str(by_people[mbid]), chosen(links["artist"].get(mbid, {})))) + "\n")
        file.write(f"albums\t{len(album_list)}\n")
        for number in album_list:
            mbid, name, credit, kind = groups[number]
            by = [place[one] for one in credits_of.get(credit, ())]
            said = credit_names[credit]
            if len(by) == 1 and artists[artist_list[by[0]]][0] == said:
                said = ""
            date = dates.get(number, (None, (0, 0, 0)))[1]
            date = "-".join(part for part in (f"{date[0]:04}" if date[0] else "", f"{date[1]:02}" if date[1] else "", f"{date[2]:02}" if date[1] and date[2] else "") if part)
            file.write("\t".join((short(mbid), name, " ".join(map(str, by)), said, date, kind, str(top_albums.get(mbid, 0)), chosen(links["album"].get(number, {})))) + "\n")
        song_list = sorted(songs.values(), key=lambda one: (-one[1], one[2]))
        seen, kept = set(), []
        for _, people, name, group, own in song_list:
            by = credit_names[own] if own else ""
            key = (name.casefold(), groups[group][2] if not own else own)
            if key not in seen and len(kept) < ask.songs:
                seen.add(key)
                kept.append((name, album_place[group], by, people))
        file.write(f"songs\t{len(kept)}\n")
        for name, album, by, people in kept:
            file.write(f"{name}\t{album}\t{by}\t{people}\n")
        for name, numbers in (("new", new), ("now", now)):
            file.write(f"{name}\t{len(numbers)}\n")
            for number in numbers:
                file.write(f"{album_place[number]}\n")
        file.write("end\n")
    shelves = collections.defaultdict(list)
    for group, all_of in tracks.items():
        shelves[groups[group][0][:2]].append((groups[group][0], sorted(all_of)))
    for index in range(256):
        name = f"{index:02x}"
        with open(os.path.join(ask.out, "songs-v1", name + ".txt"), "w", encoding="utf-8", newline="\n") as file:
            file.write(f"crumpet-songs\t1\t{name}\n")
            for mbid, all_of in sorted(shelves[name]):
                file.write(f"{mbid}\t{len(all_of)}\n")
                for position, number, title, length, own in all_of:
                    file.write(f"{position}\t{number}\t{title}\t{length}\t{credit_names[own] if own else ''}\n")
    services = collections.Counter(found[0] for number in album_list for found in chosen(links["album"].get(number, {})).split())
    say("artists", len(artist_list), "albums", len(album_list), "songs", len(kept), "new", len(new), "now", len(now), "album links", dict(services))


if __name__ == "__main__":
    sys.exit(main())
