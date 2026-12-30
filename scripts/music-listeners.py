#!/usr/bin/env python3
"""How many people listen to what, for music.py: from ListenBrainz's statistics download (CC0).

    GROUPS=<core> music-listeners.py <out> [artists_all_time releases_month ...] < listenbrainz-statistics-dump-….tar.zst

Reads the archive as it comes in on standard input. <core> is the folder music.py reads. A line there is one person's most
played artists, albums or songs. Only how many people have each is kept: no person, and
nothing fewer than MIN people have.
"""
import collections
import os
import sys
import tarfile
import time

import orjson
import zstandard

MIN = 3
KEYS = {"artists": "artist_mbid", "releases": "release_mbid", "recordings": "recording_mbid"}
out = sys.argv[1]
ONLY = set(sys.argv[2:])  # such as releases_all_time; none: all of them
left = set(ONLY)
start = time.time()
# Albums are counted in all their editions: `GROUPS` has the tables of MusicBrainz's core
# download, of which it takes which edition is of which album.
group_of = {}
if os.environ.get("GROUPS"):
    number = {}
    with open(os.environ["GROUPS"] + "/release_group", encoding="utf-8", newline="\n") as file:
        for line in file:
            row = line.split("\t", 2)
            number[row[0]] = row[1]
    with open(os.environ["GROUPS"] + "/release", encoding="utf-8", newline="\n") as file:
        for line in file:
            row = line.split("\t", 5)
            group_of[row[1]] = number.get(row[4])
    number = None
    print(f"{time.time() - start:7.0f}s {len(group_of)} editions", flush=True)
stream = zstandard.ZstdDecompressor(max_window_size=2**31).stream_reader(sys.stdin.buffer, read_size=1 << 20)
with tarfile.open(fileobj=stream, mode="r|", bufsize=1 << 20) as tar:
    for member in tar:
        name = member.name.rsplit("/", 1)[-1]
        print(f"{time.time() - start:7.0f}s {member.size / 1e6:9.1f} MB {name}", flush=True)
        kind, _, span = name.removesuffix(".jsonl").partition("_")
        if not name.endswith(".jsonl") or kind not in KEYS or span not in ("all_time", "year", "month", "this_month", "this_year"):
            continue
        if ONLY and name.removesuffix(".jsonl") not in ONLY:
            continue
        left.discard(name.removesuffix(".jsonl"))
        key, people, bad = KEYS[kind], collections.Counter(), 0
        for line in tar.extractfile(member):
            try:
                rows = orjson.loads(line)["data"]
            except (orjson.JSONDecodeError, KeyError):
                bad += 1
                continue
            these = {row.get(key) for row in rows}
            if kind == "releases" and group_of:
                these = {group_of.get(mbid) for mbid in these}
            these.discard(None)
            these.discard("")
            people.update(these)
        named = "release_groups" if kind == "releases" and group_of else kind
        with open(f"{out}/{named}_{span}.tsv", "w") as file:
            for mbid, count in people.most_common():
                if count < MIN:
                    break
                file.write(f"{mbid}\t{count}\n")
        print(f"        {len(people)} different, {bad} lines not read", flush=True)
        if ONLY and not left:
            break
print("DONE", flush=True)
