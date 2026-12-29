#!/usr/bin/env python3
"""Make crates/fetch/data/made-rules.ini from SteamDB's file detection rules.

SteamDB (https://steamdb.info) says what a game is made with by the names of its files.
Its rules are at https://github.com/SteamDatabase/FileDetectionRuleSets, under the MIT
licence. They are copied here as they are, at one commit, so that nothing has to be
asked of anybody while a client runs. SteamDB's own test cases are copied too
(crates/fetch/tests/fixtures/made-cases.txt.gz): the tests check that Fetch reads the
rules as SteamDB does.

    python3 scripts/made_with.py <commit>

To renew them:
1. Read what changed in tests/FileDetector.php between the commit in made-rules.ini and
   the new one. `TryDeduceEngine` there is code, not a rule: `deduced` in
   crates/fetch/src/made.rs is the same by hand.
2. Run this with the new commit's full number.
3. Run the tests of `made::`. They name each new rule that needs a line in
   crates/fetch/data/made-names.txt, and each pattern that cannot be read.
4. Put the commit and the day into crates/fetch/data/SOURCES.md.
"""
import gzip
import io
import os
import re
import sys
import tarfile
import urllib.request

REPO = "https://github.com/SteamDatabase/FileDetectionRuleSets"
CRATE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "fetch")


def main():
    if len(sys.argv) != 2 or not re.fullmatch(r"[0-9a-f]{40}", sys.argv[1]):
        sys.exit(__doc__)
    commit = sys.argv[1]
    with urllib.request.urlopen(f"{REPO}/archive/{commit}.tar.gz", timeout=60) as answer:
        archive = tarfile.open(fileobj=io.BytesIO(answer.read()))
    files = {}
    for member in archive.getmembers():
        if member.isfile():
            # Without the folder everything in it is in.
            files[member.name.split("/", 1)[1]] = archive.extractfile(member).read().decode("utf-8")
    if not files["LICENSE"].startswith("MIT License"):
        sys.exit("The licence has changed. Read it before going on.")

    head = f"; SteamDB's file detection rules, as they are at {REPO}\n; commit {commit}\n"
    head += "; MIT License, Copyright (c) 2021 SteamDB: in full in NOTICES.md. Made by scripts/made_with.py.\n\n"
    with open(os.path.join(CRATE, "data", "made-rules.ini"), "w", encoding="utf-8", newline="\n") as out:
        out.write(head + files["rules.ini"])

    # "# types/SDK.CEF.txt", then its lines. No line of a case starts with "# ".
    cases = []
    for name in sorted(files):
        kind = re.fullmatch(r"tests/((?:types|filelists)/.+\.txt)", name)
        if kind:
            cases.append("# " + kind[1])
            cases += [line for line in files[name].splitlines() if line]
    with open(os.path.join(CRATE, "tests", "fixtures", "made-cases.txt.gz"), "wb") as out:
        out.write(gzip.compress("\n".join(cases).encode("utf-8"), 9, mtime=0))
    print(f"{files['rules.ini'].count(' = ')} patterns, {len(cases)} lines of cases")


if __name__ == "__main__":
    main()
