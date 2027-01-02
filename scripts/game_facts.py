#!/usr/bin/env python3
"""Distil libretro-database into crates/fetch/data/game-facts.bin.

    git clone --depth 1 https://github.com/libretro/libretro-database
    python3 scripts/game_facts.py libretro-database

What is kept, by the system and the name of a game: what kind it is, who made it, the
year, and how many can play. For arcade and ScummVM games also the short word their files
go by, with their full name. A game nothing of this is known of is left out. Nothing
else of the database is carried: no checksums, no descriptions, no names of files.

The database is under CC BY-SA 4.0, and so is what this writes (see
crates/fetch/data/NOTICES.md).

The file, read by crates/fetch/src/retro/facts.rs: a first line, a line for each system
(its key, where its part begins after the empty line that ends these, and how long that
is), then each part, compressed by itself with gzip. A part is lines of cells parted by
tabs: the makers; the games' short words; their names; and for each game, in the same
order, the number of its maker, its genre, its year and its players (0 for not known).
A short word with no name is no game: what an arcade machine starts from.
"""
import collections
import gzip
import os
import re
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(HERE, "crates/fetch/data/game-facts.bin")
SYSTEMS = os.path.join(HERE, "crates/fetch/src/retro/systems.rs")
FACTS = os.path.join(HERE, "crates/fetch/src/retro/facts.rs")

# The database's words for genres, as ours (`GENRES` in facts.rs), the more telling first:
# of "Action / Platform", "Platform" is said.
GENRES = [
    ("Survival horror", ["survival horror"]),
    ("Point and click", ["point & click", "hidden object"]),
    ("Interactive fiction", ["interactive fiction", "interactive book", "interactive movie", "interactive comic",
                             "visual novel", "sound novel"]),
    ("Role-playing", ["role-playing (rpg)", "role-playing", "action role-playing"]),
    ("Pinball", ["pinball"]),
    ("Fighting", ["fighting", "boxing", "wrestling"]),
    ("Beat 'em up", ["beat'em up", "beat 'em up", "hack and slash"]),
    ("Shoot 'em up", ["shoot'em up"]),
    ("Shooter", ["shooter", "lightgun shooter", "gun", "first person shooter"]),
    ("Platform", ["platform", "platformer"]),
    ("Racing", ["racing", "racing & driving"]),
    ("Sports", ["sports", "basketball", "tennis", "football", "hunting and fishing", "sports with animals"]),
    ("Music", ["music", "dancing", "rhythm", "sing"]),
    ("Quiz", ["quiz"]),
    ("Casino", ["gambling"]),
    ("Board game", ["board", "board game", "shogi", "mahjong", "chess", "go"]),
    ("Card game", ["card", "cards & tiles", "tarot"]),
    ("Puzzle", ["puzzle", "thinking", "tetris", "mahjong & puzzle", "breakout"]),
    ("Strategy", ["strategy", "slg", "turn-based"]),
    ("Simulation", ["simulation", "flight simulator", "constructing", "building", "breeding"]),
    ("Educational", ["educational", "education"]),
    ("Party games", ["mini games", "party"]),
    ("Adventure", ["adventure"]),
    ("Action", ["action", "arcade"]),
]


def packed(b, i):
    """One value of MessagePack, which the .rdb files are written in, and where it ends."""
    c = b[i]
    i += 1
    if c <= 0x7F:
        return c, i
    if c >= 0xE0:
        return c - 256, i
    if c == 0xC0:
        return None, i
    if c in (0xC2, 0xC3):
        return c == 0xC3, i
    if 0xCC <= c <= 0xD3:
        wide = 1 << ((c - 0xCC) & 3)
        return int.from_bytes(b[i:i + wide], "big", signed=c >= 0xD0), i + wide
    many = {0xC4: 1, 0xC5: 2, 0xC6: 4, 0xD9: 1, 0xDA: 2, 0xDB: 4, 0xDE: 2, 0xDF: 4}.get(c)
    if many:
        long = int.from_bytes(b[i:i + many], "big")
        i += many
    else:
        long = c & (0x1F if 0xA0 <= c <= 0xBF else 0x0F)
    if c <= 0x8F or c >= 0xDE:
        said = {}
        for _ in range(long):
            key, i = packed(b, i)
            said[key], i = packed(b, i)
        return said, i
    if 0xA0 <= c <= 0xBF or c >= 0xD9:
        return b[i:i + long].decode("utf-8", "replace"), i + long
    if 0xC4 <= c <= 0xC6:
        return b[i:i + long], i + long
    raise ValueError(f"not known in an .rdb: {c:#x}")


def rdb(path):
    with open(path, "rb") as file:
        b = file.read()
    if not b.startswith(b"RARCHDB\0"):
        raise ValueError(f"{path} is no database of RetroArch's")
    i, found = 16, []
    while i < len(b):
        one, i = packed(b, i)
        if one is None:
            break
        found.append(one)
    return found


def dat(path):
    """The games of a clrmamepro list, as the .rdb files have them."""
    with open(path, encoding="utf-8") as file:
        text = file.read()
    found = []
    for game in re.split(r"^game \($", text, flags=re.M)[1:]:
        said = dict(re.findall(r'^\t(\w+) "(.*)"$', game, flags=re.M))
        file = re.search(r"rom \( name (?:\"([^\"]+)\"|(\S+))", game)
        year = re.match(r"\d{4}$", said.get("year") or said.get("releaseyear") or "")
        found.append({
            "name": said.get("name"),
            "developer": said.get("developer"),
            "releaseyear": int(year[0]) if year else 0,
            "rom_name": (file[1] or file[2]) if file else "",
        })
    return found


# What a copy was changed in, or that it is no game: "[h]", "(Hack)", "[BIOS]".
CHANGED = re.compile(r"\[(h|cr|t|p|m|b|o)\d*[ \]]|\((hack|pirate)\)|\[bios\]|\(program\)", re.I)


def called(name):
    """A game's name, without what is said of its region and version, and with its
    article where it is spoken."""
    name = re.split(r"\s*[(\[]", name, maxsplit=1)[0]
    name = " ".join(name.split())
    first, dash, rest = name.partition(" - ")
    moved = re.match(r"(.*), (The|A|An)$", first)
    if moved:
        first = f"{moved[2]} {moved[1]}"
    return first + dash + rest


def agreed(values):
    """The one value, or the one that two in three give; else none: what is not sure is
    not said."""
    counted = collections.Counter(value for value in values if value)
    if not counted:
        return None
    value, times = counted.most_common(1)[0]
    return value if times * 3 >= sum(counted.values()) * 2 else None


def genre(said):
    words = [word.strip().lower() for word in said.split("/")]
    for at, (_, theirs) in enumerate(GENRES):
        if any(word in theirs for word in words):
            return at + 1 + (128 if "adult" in words else 0)
    return 128 if "adult" in words else 0


def maker(entry):
    name = " ".join((entry.get("developer") or entry.get("publisher") or "").split())
    # (Unknown, or a bootleg's: nobody to name.)
    if re.search(r"bootleg|unknown|^\W*$|^(hack|n/?a|none|various)$", name, re.I):
        return ""
    return re.sub(r"\s*\(.*? licen[sc]e\)$", "", name)


def facts(entries):
    """What the entries of one game agree on."""
    made = agreed(maker(entry) for entry in entries)
    years = [entry.get("releaseyear") or 0 for entry in entries]
    years = [year for year in years if 1950 <= year <= 2100]
    # The first time it came out. Where its makers differ and its years are far apart,
    # these are two games of one name.
    apart = bool(years) and max(years) - min(years) > 2 and made is None and any(map(maker, entries))
    players = [entry.get("users") or 0 for entry in entries]
    players = max((n for n in players if 0 < n < 100), default=0)
    kind = agreed(genre(entry.get("genre") or "") for entry in entries) or 0
    return made or "", kind, min(years) if years and not apart else 0, players


def part(entries, by_word):
    games = collections.defaultdict(list)
    for entry in entries:
        name = called(entry.get("name") or "")
        if (not name and entry.get("name") != "") or "\t" in name or CHANGED.search(entry["name"]):
            continue
        word = (entry.get("rom_name") or "").rsplit(".", 1)[0] if by_word else ""
        if by_word and not re.match(r"[\w.-]+$", word):
            continue
        games[(name, word)].append(entry)
    known = [(name, word, *facts(those)) for (name, word), those in games.items()]
    # (A short word's full name is worth having by itself.)
    known = sorted(one for one in known if (by_word or any(one[2:])) and (by_word or one[0]))
    makers = [""] + sorted({one[2] for one in known} - {""})
    number = {name: at for at, name in enumerate(makers)}
    columns = [
        makers,
        [one[1] for one in known] if by_word else [],
        [one[0] for one in known],
        [number[one[2]] for one in known],
        [one[3] for one in known],
        [one[4] for one in known],
        [one[5] for one in known],
    ]
    return "\n".join("\t".join(map(str, column)) for column in columns), len(known)


def main():
    where = sys.argv[1]
    with open(SYSTEMS, encoding="utf-8") as file:
        systems = re.findall(r'^    "([^"]+)", "[^"]+", "([^"]+)", \[', file.read(), re.M)
    with open(FACTS, encoding="utf-8") as file:
        ours = re.search(r"const GENRES.*?= \[(.*?)\n\];", file.read(), re.S)[1]
    if re.findall(r'\("([^"]+)", "', ours) != [word for word, _ in GENRES]:
        sys.exit("GENRES here and in crates/fetch/src/retro/facts.rs are not the same")
    parts, list_, at = [], [], 0
    for key, database in systems:
        if key == "arcade":
            # (MAME's own list gives years; FinalBurn Neo's, sets that came after it.)
            entries = dat(os.path.join(where, "metadat/mame/MAME.dat"))
            here = {entry["rom_name"] for entry in entries}
            more = rdb(os.path.join(where, "rdb/FBNeo - Arcade Games.rdb"))
            entries += [entry for entry in more if entry.get("rom_name") not in here]
            # What a machine starts from lies among the games and is none: it is kept with
            # no name, which says so.
            starts = {entry["rom_name"] for entry in dat(os.path.join(where, "metadat/mame/MAME BIOS.dat"))}
            entries = [entry for entry in entries if entry.get("rom_name") not in starts]
            entries += [{"name": "", "rom_name": name} for name in starts]
        else:
            entries = rdb(os.path.join(where, "rdb", database + ".rdb"))
        text, many = part(entries, key in ("arcade", "scummvm"))
        if not many:
            continue
        # (No time in it, so that the same database gives the same file.)
        made = gzip.compress(text.encode("utf-8"), 9, mtime=0)
        list_.append(f"{key}\t{at}\t{len(made)}")
        parts.append(made)
        at += len(made)
        print(f"{key}: {many} games, {len(made)} bytes", file=sys.stderr)
    with open(OUT, "wb") as file:
        file.write("\n".join(["crumpet game facts 1", *list_, "", ""]).encode() + b"".join(parts))
    print(f"{os.path.getsize(OUT)} bytes", file=sys.stderr)


if __name__ == "__main__":
    main()
