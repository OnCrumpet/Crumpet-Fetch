#!/usr/bin/env python3
"""Make crates/fetch/data/trackers.json: the trackers Exodus Privacy looks for in Android
apps, by the names their code goes by.

    python3 scripts/trackers.py TRACKERS.json > crates/fetch/data/trackers.json

TRACKERS.json is https://etip.exodus-privacy.eu.org/api/trackers/ (ETIP, where Exodus
Privacy keeps its list; ODbL 1.0, as this file made from it is). Only what Exodus itself
looks for is kept (`is_in_exodus`), and of each its name, what it is for and how its
code's names begin. An entry with no such names cannot be found in an app and is left out.
"""
import json
import sys


def main():
    with open(sys.argv[1], encoding="utf-8") as f:
        listed = json.load(f)
    kept = []
    for one in listed:
        names = {part.strip() for part in one["code_signature"].split("|") if part.strip()}
        # Not a name code can have (a pattern, a Maven coordinate): it would never match.
        for name in sorted(names):
            if not all(c.isalnum() or c in "._$-" for c in name):
                print(f"left out: {one['name']}: {name}", file=sys.stderr)
                names.remove(name)
        if one["is_in_exodus"] and names:
            kinds = sorted(kind["name"] for kind in one["category"])
            kept.append({"name": one["name"].strip(), "kinds": kinds, "code": sorted(names)})
    kept.sort(key=lambda one: one["name"].lower())
    print("[")
    print(",\n".join(json.dumps(one, ensure_ascii=False) for one in kept))
    print("]")


if __name__ == "__main__":
    main()
