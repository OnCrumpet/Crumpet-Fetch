# Where the bundled lists come from

| File | What it is | From | Licence |
|---|---|---|---|
| `index.json` | Apps made for a TV, for the TV's own row, and names for some others | Written for Crumpet Market | CC0-1.0 |
| `essentials.json` | The apps and websites people look for by name, with the ids each goes by at every source and the devices it suits. Not how high any stands: that is worked out from public numbers (`charts.rs`) | Written for Crumpet Market; every id checked to exist | CC0-1.0 |
| `related.json` | Apps that are different ways to use one service | Written for Crumpet Market; every id checked to exist | CC0-1.0 |
| `web.json` | About a hundred and fifty well-known websites, with names and what each is for | Written for Crumpet Market; every address checked to answer | CC0-1.0 |
| `web-top.txt` | Hosts among the 1,000 most visited by Chrome's users | The Chrome UX Report, through [zakird/crux-top-lists](https://github.com/zakird/crux-top-lists); tidied (see the file's first line) | CC BY 4.0: "CrUX datasets by Google are licensed under a Creative Commons Attribution 4.0 International License" ([Google](https://developer.chrome.com/docs/crux/methodology), read 2026-12-02) |
| `adult-hosts.txt.gz` | Addresses of websites for adults | The "porn" extension of [StevenBlack/hosts](https://github.com/StevenBlack/hosts) (MIT), which merges lists by Sinfonietta, BigDargon and Clefspeare13 (MIT) and by Tiuxo and brijrajparmar27 (CC BY 4.0). Leading `www.` removed, sorted, compressed | MIT and CC BY 4.0, as above |
| `gambling-hosts.txt.gz` | Addresses of gambling sites | The "gambling" extension of [StevenBlack/hosts](https://github.com/StevenBlack/hosts), from lists by BigDargon and Sinfonietta | MIT |
| `piracy-hosts.txt.gz` | Addresses of sites known for piracy | [The Block List Project](https://github.com/blocklistproject/Lists)'s piracy list. Short: it misses a good deal | MIT by the list's own header (the repository is marked Unlicense) |
| `play.txt` | Well-known apps on Google Play, by package name | Written for Crumpet Market; every page opened on 2026-12-24 | CC0-1.0 |
| `well-known.txt` | How much each website that the other lists name is visited, and in how many languages Wikipedia tells of each website and app | The Chrome UX Report, through [zakird/crux-top-lists](https://github.com/zakird/crux-top-lists), and [Wikidata](https://www.wikidata.org), both read by `scripts/well-known.py` on 2026-12-30 | CC BY 4.0, as `web-top.txt` (the report); [CC0-1.0](https://www.wikidata.org/wiki/Wikidata:Licensing) (Wikidata) |
| `tlds.txt` | The endings an internet address can have | [IANA's list of top-level domains](https://data.iana.org/TLD/tlds-alpha-by-domain.txt), fetched 2026-12-24 | A list of facts, published for anyone to use |
| `alike.json` | Apps of one kind that someone looking for one would want to be shown the others of | Written for Crumpet Market | CC0-1.0 |
| `cautions.json` | Programs a source still offers that have closed, are replaced or are very old, and programs for Windows that can't do their job on Linux, each with where that is said | Written for Crumpet Market | CC0-1.0 |
| `absent.json` | Well-known apps no source has for some or all devices: who makes them, for which systems, their own page, and that one has closed, each with where that is said | Written for Crumpet Market; every page read on 2026-12-25 | CC0-1.0 |
| `countries.json` | The countries whose prices the stores can be asked for | Written for Crumpet Market | CC0-1.0 |
| `recipes.json` | A copy of the recipes for apps from their makers' own websites, for a first start with no network | [Crumpet-Fetch-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Recipes) | CC0-1.0 |
| `run-recipes.json` | A copy of what Windows programs need in order to run on Linux, likewise | [Crumpet-Fetch-Run-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Run-Recipes) | CC0-1.0 |
| `launchers.json` | The games played through Battle.net, Ubisoft Connect, the EA app and Rockstar's launcher, likewise: names, kinds, and the number or word each goes by | [Crumpet-Fetch-Run-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Run-Recipes)' `launchers`, written by hand. Battle.net's words as in [Lutris](https://github.com/lutris/lutris)'s source, Ubisoft's numbers from [UPLAY_GAME_ID](https://github.com/Haoose/UPLAY_GAME_ID), Steam's from its store, all read 2026-12-24 | CC0-1.0 |
| `qbt/` | The runner for qBittorrent's search plugins and stand-ins for the two modules qBittorrent gives them | Written for Crumpet Market, to the plugins' interface; none of qBittorrent's code | MIT OR Apache-2.0, with Crumpet Fetch |
| `anticheat.json` | Games whose anti-cheat keeps them from running through Proton, by players' reports: those marked "Denied" (turned away by their makers) or "Broken", without a version made for Linux. Name, status, anti-cheat, Steam number and a link only | [AreWeAntiCheatYet](https://github.com/AreWeAntiCheatYet/AreWeAntiCheatYet)'s `games.json`, fetched 2026-12-24 and cut down. Crumpet Market fetches the whole list again once a day (`anticheat::load`) | MIT |
| `made-rules.ini` | Patterns that say what a game is made with and what it brings along (its engine, DLSS and FSR, anti-cheat), by the names of its files | [SteamDB](https://steamdb.info)'s [FileDetectionRuleSets](https://github.com/SteamDatabase/FileDetectionRuleSets), unchanged, at commit `243cf741921d2c8fd6b844f83831edf4692cf788` of 2026-04-02, copied 2026-12-29 by `scripts/made_with.py`, which says how to renew it. SteamDB's test cases (`tests/fixtures/made-cases.txt.gz`) come from there too. Never fetched while a client runs | MIT |
| `made-names.txt` | What people call each of the things in `made-rules.ini` | Written for Crumpet Market | CC0-1.0 |
| `tested.json` | Which apps Crumpet's own testers tried, on what, and how it went. | [Crumpet-Fetch-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Recipes)' `tests`, written by the testers. Crumpet Market fetches the list again once a day (`tested::load`) | CC0-1.0 |
| `linuxphoneapps.json` | Apps that testers found to work well on a phone (rated 4 or 5 of 5): AppStream id, that rating and package names only | [LinuxPhoneApps.org](https://linuxphoneapps.org)'s `api/apps.json`, fetched 2026-12-21 and cut down by `scripts/linuxphoneapps.py`, with the packages' names from [Repology](https://repology.org). Compared with it again on 2026-12-29: the same 667 apps. Its maintainer said work on it stops in 2026, but apps were still being added in November | CC BY-SA 4.0; the file made from it is under the same licence |
| `alternatives.json` | Apps that can stand in for a well-known one, with the ids each goes by | [switching.software](https://codeberg.org/switching.software/switching.software) and [Awesome Privacy](https://github.com/Lissy93/awesome-privacy)'s `awesome-privacy.yml`, both fetched 2026-12-29 and put together by `scripts/alternatives.py`. The ids are written for Crumpet Market. None of switching.software's logos | CC BY-SA 4.0 (switching.software's text) and CC0-1.0 (Awesome Privacy); the file made from them is under CC BY-SA 4.0 |
| `windows-arm.txt.gz` | How programs and games run on Windows with an Arm processor: made for it, translated, or not at all, with each one's name, maker, website and Microsoft Store id | [Works on Windows on Arm](https://github.com/Linaro/works-on-woa)'s `projects.json`, fetched 2026-12-29 and cut down by `scripts/windowsarm.py` | MIT |

All fetched 2026-11-21, but for those that say otherwise. `web-top.txt` and `adult-hosts.txt.gz` go stale and want
refreshing now and then; nothing in Crumpet Market fetches them at run time.
`well-known.txt` is made again before a release and after a website or an app is added to
a list.
`web-top.txt` was gone through by hand on 2026-12-27 (its first line says what was
left out). A list fetched anew brings those sites back: compare it with the one here, and
go through what is new in the same way.

The credits these licences ask for are in [NOTICES.md](NOTICES.md), which goes into
every release with the notices for the code (Crumpet Market's `scripts/notices.py`
joins the two).
