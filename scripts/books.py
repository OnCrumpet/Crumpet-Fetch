#!/usr/bin/env python3
"""Make the two lists of books that come with Fetch.

    python3 scripts/books.py <folder for what is downloaded>

crates/fetch/data/librivox.tsv.gz  every audiobook of LibriVox (public domain)
crates/fetch/data/books.tsv.gz     the books most people keep on their shelves at Open
                                   Library, from its monthly downloads

Takes about half an hour, most of it waiting between questions. A step whose answer is in the
folder already is not done again.
"""

import collections
import csv
import gzip
import io
import json
import pathlib
import re
import subprocess
import sys
import time
import unicodedata
import urllib.parse

NAMED = "CrumpetFetch/0.1 (+https://github.com/OnCrumpet/Crumpet-Fetch)"
DATA = pathlib.Path(__file__).resolve().parent.parent / "crates/fetch/data"
BOOKS = 4000  # how many of Open Library's go into the list
# The languages of Crumpet Market, as Open Library writes them.
EDITIONS = {
    "en": "eng", "de": "ger", "fr": "fre", "es": "spa", "it": "ita", "pt": "por", "pl": "pol", "ru": "rus",
    "ja": "jpn", "ko": "kor", "zh": "chi", "hi": "hin", "ar": "ara", "nl": "dut",
}
# The letters of those not written in Latin ones, as Unicode names them. Libraries spell such a
# title in Latin letters as often as not ("Bednyĭ papa"), which nobody who reads it would.
LETTERS = {
    "ru": ("CYRILLIC",), "ja": ("HIRAGANA", "KATAKANA", "CJK"), "ko": ("HANGUL",), "zh": ("CJK",),
    "hi": ("DEVANAGARI",), "ar": ("ARABIC",),
}
LANGUAGES = {
    "English": "en", "German": "de", "Spanish": "es", "French": "fr", "Dutch": "nl", "Portuguese": "pt",
    "Italian": "it", "Russian": "ru", "Japanese": "ja", "Polish": "pl", "Chinese": "zh", "Greek": "el",
    "Latin": "la", "Finnish": "fi", "Danish": "da", "Swedish": "sv", "Hebrew": "he", "Korean": "ko",
    "Hungarian": "hu", "Ukrainian": "uk", "Bulgarian": "bg", "Czech": "cs", "Tamil": "ta", "Esperanto": "eo",
    "Arabic": "ar", "Turkish": "tr", "Norwegian": "no", "Catalan": "ca", "Romanian": "ro", "Indonesian": "id",
}
# What the subjects people gave a book say of who it is for. Older classics are not judged
# by them: Ulysses has "erotic" too.
ADULTS = re.compile(r"\berotic|\bpornograph|\bbdsm\b|sexually explicit|dark romance|new adult|\bsmut\b", re.I)
YOUNG = re.compile(r"young adult|\bteen", re.I)
CHILDREN = re.compile(r"\bjuvenile|children'?s (stories|fiction|lit)|picture book", re.I)


def fetched(url):
    return subprocess.Popen(["curl", "-sSLf", "--retry", "5", "-A", NAMED, url], stdout=subprocess.PIPE)


def dump(name):
    """The lines of one of Open Library's monthly downloads, as they come."""
    process = fetched(f"https://openlibrary.org/data/{name}_latest.txt.gz")
    for line in io.TextIOWrapper(gzip.GzipFile(fileobj=process.stdout), encoding="utf-8", errors="replace"):
        yield line.rstrip("\n").split("\t")
    if process.wait() != 0:
        sys.exit(f"{name}: the download broke off")


def step(folder, name, make):
    file = folder / f"{name}.json"
    if not file.exists():
        made = make()
        file.write_text(json.dumps(made, ensure_ascii=False))
    return json.loads(file.read_text())


def librivox():
    books, start = [], 0
    fields = "%7Bid,title,authors,language,totaltimesecs,copyright_year,url_librivox,coverart_thumbnail%7D"
    while True:
        url = (f"https://librivox.org/api/feed/audiobooks/?format=json&limit=250&offset={start}"
               f"&extended=1&coverart=1&fields={fields}")
        for _ in range(5):
            try:
                answer = json.loads(fetched(url).communicate()[0])
                break
            except ValueError:
                time.sleep(10)
        else:
            sys.exit(f"librivox.org did not answer from {start}")
        more = answer.get("books")
        if not more:
            return books
        books += more if isinstance(more, list) else list(more.values())
        start += 250
        time.sleep(1)


def asked(keys, more, fields, **others):
    """What Open Library's search knows of these works. A hundred at a time, once, and with
    a pause: the service is not there to be an app's own."""
    books = []
    for start in range(0, len(keys), 100):
        words = urllib.parse.urlencode({
            "q": "key:(" + " OR ".join(keys[start:start + 100]) + ")" + more, "fields": fields, "limit": 100, **others,
        })
        for _ in range(8):
            try:
                books += json.loads(fetched(f"https://openlibrary.org/search.json?{words}").communicate()[0])["docs"]
                break
            except ValueError:
                time.sleep(30)
        else:
            sys.exit("openlibrary.org did not answer")
        time.sleep(1)
    return books


def openlibrary():
    kept = collections.Counter(line[0] for line in dump("ol_dump_reading-log"))
    top = [key for key, _ in kept.most_common(BOOKS + 1000)]
    fields = "key,title,author_name,first_publish_year,cover_i,subject"
    return [
        dict(key=book["key"], title=book.get("title", ""), by=book.get("author_name") or [],
             year=book.get("first_publish_year"), cover=book.get("cover_i"), subjects=book.get("subject") or [],
             readers=kept[book["key"]])
        for book in asked(top, "", fields)
    ]


def names(keys, language, written):
    """What they are called in a language they have come out in, by their editions."""
    known = {}
    fields = "key,editions,editions.title,editions.language"
    for book in asked(keys, f" AND language:{written}", fields, lang=language):
        for edition in (book.get("editions") or {}).get("docs", []):
            if edition.get("language") == [written] and edition.get("title"):
                known.setdefault(book["key"], edition["title"])
    return known


def in_its_letters(name, language):
    """Is it written as the language is? (Mostly: a name in Latin letters may stand in it.)"""
    own = LETTERS.get(language)
    letters = [unicodedata.name(c, "") for c in name if c.isalpha()]
    return not own or 2 * sum(letter.startswith(own) for letter in letters) > len(letters)


def gutenberg():
    text = gzip.decompress(fetched("https://www.gutenberg.org/cache/epub/feeds/pg_catalog.csv.gz").communicate()[0])
    rows = csv.DictReader(io.StringIO(text.decode("utf-8")))
    return [
        dict(id=int(row["Text#"]), title=row["Title"].split("\n")[0], by=row["Authors"])
        for row in rows if row["Type"] == "Text" and row["Language"].startswith("en")
    ]


def plain(text):
    text = unicodedata.normalize("NFKD", text).lower()
    text = "".join(c if c.isalnum() else " " for c in text if not unicodedata.combining(c))
    return " ".join(word for word in text.split() if word not in ("the", "a", "an"))


def same(title):
    """A title as it is compared: without what comes after a colon or in brackets."""
    return plain(re.split(r"[:;(]", title)[0])


def tidy(title):
    """A title without the volume, the series and the publisher's words after it."""
    title = re.split(r" [:;/(\[]|: ", title)[0].strip()
    return title[:1].upper() + title[1:]


def years(text):
    """The youngest age a book is for, by its subjects, or nothing."""
    text = "\n".join(text)
    if ADULTS.search(text):
        return 18
    if YOUNG.search(text):
        return 12
    return 6 if CHILDREN.search(text) else ""


def surname(name):
    words = plain(name.split(",")[0] if "," in name else name).split()
    return words[-1] if words else ""


def cell(text):
    return re.sub(r"\s+", " ", str(text or "")).strip()


def write(name, rows):
    text = "\n".join("\t".join(cell(value) for value in row) for row in rows) + "\n"
    # (Without the time in it, so that the same list makes the same file.)
    (DATA / name).write_bytes(gzip.compress(text.encode(), 9, mtime=0))
    print(name, len(rows), "rows,", (DATA / name).stat().st_size, "bytes")


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    folder = pathlib.Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=True)
    spoken, shelved, free = (step(folder, make.__name__, make) for make in (librivox, openlibrary, gutenberg))
    shelved.sort(key=lambda book: -book["readers"])
    keys = [book["key"] for book in shelved]
    called = collections.defaultdict(dict)
    for language, written in EDITIONS.items():
        for key, name in step(folder, f"names-{language}", lambda: names(keys, language, written)).items():
            if in_its_letters(name, language):
                called[key][language] = name

    readers = {}
    for book in shelved:
        for by in book["by"]:
            key = (same(book["title"]), surname(by))
            readers[key] = max(book["readers"], readers.get(key, 0))
    lowest = {}
    for book in free:
        # (The lowest number is the first put up, and the one most people read.)
        for by in book["by"].split(";"):
            if not by.strip().endswith("]"):
                key = (same(book["title"]), surname(by))
                lowest[key] = min(book["id"], lowest.get(key, book["id"]))

    rows, seen = [], set()
    for book in shelved:
        # "孙武 (Sun Tzu)"
        by = [re.sub(r"^[^a-zA-Z]+\(([^)]+)\)$", r"\1", name) for name in dict.fromkeys(book["by"]) if name][:3]
        own = dict(called.get(book["key"], {}))
        title, english = book["title"], own.pop("en", "")
        # A work goes by the name it first came out under, in whatever language. It is listed
        # under its English one where the two have no word in common.
        if english and not set(plain(title).split()) & set(plain(english).split()):
            title = tidy(english)
        if not by or not title:
            continue
        keys = [(same(title), surname(name)) for name in by]
        # The same book is there more than once: the one on the most shelves is kept.
        if any(key in seen for key in keys):
            continue
        seen.update(keys)
        old = not book["year"] or book["year"] < 1931
        there = next((lowest[key] for key in keys if key in lowest), "") if old else ""
        others = {language: tidy(name) for language, name in own.items()}
        others = "|".join(f"{language}={name}" for language, name in others.items()
                          if plain(name) != plain(title) and "|" not in name)
        age = years(book["subjects"]) if not old else ""
        cover = book["cover"] if (book["cover"] or 0) > 0 else ""
        rows.append((re.sub(r"\D", "", book["key"]), title, ";".join(by), book["year"] or "", cover, there, age, others))
    write("books.tsv.gz", rows[:BOOKS])

    rows, seen = [], set()
    for book in sorted(spoken, key=lambda book: ("version" in book["title"].lower(), int(book["id"]))):
        by = [f'{one.get("first_name") or ""} {one.get("last_name") or ""}'.strip() for one in book["authors"]]
        by = [name for name in by if name][:4]
        page = book.get("url_librivox") or ""
        seconds = int(book.get("totaltimesecs") or 0)
        if not page.startswith("https://librivox.org/") or not seconds:
            continue  # one that is not finished
        page = page.removeprefix("https://librivox.org/")
        title = book["title"]
        # It lists "Great Gatsby", at the address "the-great-gatsby-by-...".
        article = re.match(r"(the|an|a)-(.*)", page)
        if article and book["language"] == "English" and article[2].startswith(plain(title).split(" ")[0]):
            title = f"{article[1].capitalize()} {title}"
        keys = [(same(title), surname(name), book["language"]) for name in by]
        known = max((readers.get(key[:2], 0) for key in keys), default=0)
        # Its other recordings are not beside it, but after all the well-known books.
        if any(key in seen for key in keys):
            known = 0
        seen.update(keys)
        cover = re.sub(r"^https?://(www\.)?archive\.org/download/", "", book.get("coverart_thumbnail") or "")
        cover = cover if re.fullmatch(r"[\w./%-]+", cover) else ""
        year = str(book.get("copyright_year") or "")
        year = year if re.fullmatch(r"[12]\d{3}", year) else ""
        language = LANGUAGES.get(book["language"], "")
        row = (book["id"], title, ";".join(by), language, seconds // 60, year, page, cover)
        rows.append((-known, int(book["id"]), row))
    write("librivox.tsv.gz", [row for _, _, row in sorted(rows)])


if __name__ == "__main__":
    main()
