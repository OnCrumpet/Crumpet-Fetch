- A Flatpak "can only open the files you choose" only where every permission it lists is
  known to be harmless. Drives, the system's files, one other app's folder or the settings
  of all the others, and leave to run programs outside the sandbox (`safety::COMMANDS`),
  are said. `safety::of_flatpak` takes the app's id and what it may talk to.
- GitHub's searches used up for the minute no longer close everything else of GitHub's, nor
  the other way round: the two allowances are kept apart. `Http::quota` and `Http::spent`
  are about the larger one.
- Files are asked for as they are, not packed for the way, so that a `.tar.gz` some servers
  label as packed keeps matching its checksum, and a paused one can be finished.
- One file is fetched by one Crumpet program at a time: the second says that another is
  downloading it (`http::ALREADY_COMING`), and Crumpet Market starting does not clear away
  what the command line is fetching.
- A download that fails on a full disk leaves no piece of itself behind.
- A recipe's "latest" link is followed however its redirect is written: relative to the
  page, or with another address in its query.
- A garbled date from a torrent index, a news page or GOG leaves out the date, not
  everything else that came with it.
- `.sha512sum`, `.md5sum`, `.b3` and other checksum files are no longer listed as programs,
  and files named like `app-win64-arm64.zip` are for ARM.
- On Linux, downloads go to the folder the desktop calls Downloads, whatever its name
  (`~/Téléchargements/crumpet`). Where `~/Downloads/crumpet` exists already it stays in use.
- GOG's games have the age that the board of the person's country gives them, or the
  strictest board where that one gave none, for Family mode to go by.
- A Steam game's add-ons carry their own mark and age: one for adults is covered, and in
  Family mode left out of the list, whatever the game itself is.
- A GOG game's version is that of the installer this system uses, so an update is offered
  when that one changes, not when Windows' does.
- A game with no price in Steam's search is "Free" only where Steam says it is, not when it
  is yet to come out. What Valve's test says of a controller is kept there too.
- A Steam game's kind and the day it came out are read in every language, not only English.
- A Google Play page opens where the maker's name is written in letters outside Latin.
- winget's programs with Chinese, Japanese or Korean names are found on Windows, and one
  that says of itself that it needs no internet can be opened.
- On Linux, no answer about a program of winget's is told as that, not as "none of the
  files work here"; its list is read again each day while a client stays open; and of a
  program with an installer for each language the person's is used, else one for all of
  them, else the English one (the language is the one of `Catalog::set_language`).
- An F-Droid-format repository that does not answer, or whose list fails its check, is left
  alone for ten minutes (one, where nothing of it is kept yet) instead of being waited for
  by every search result and every page of its apps.
- Two catalogs of one program no longer read one repository's list at the same time:
  F-Droid's 78 MB are fetched once, and every app is there afterwards.
- The texts of F-Droid's and other repositories' apps follow the language of
  `Catalog::set_language`: read again apart from what the person is doing, and never from
  an older signed list. `fdroid::on_metered_connection(true)` holds that back while the
  connection is paid for by the megabyte; a client that knows says so.
- A repository and its archive, on one site with one key, are two repositories: a second
  one whose short id is taken has a longer one, and turning it down, or looking again at
  one that is there, leaves the first's list alone. `fdroid::look_at` and `fdroid::forget`
  take the person's `Set`; `Catalog`'s own functions are as they were.
- An added repository that calls itself what one of the built-in ones is called is shown
  with its address: "F-Droid (example.org)".
- On Arch and its relatives, packages of a repository that was taken out of pacman.conf are
  no longer offered; repositories that a file named with `Include` brings in still are.
- A snap that has only a test version is installed from the channel that has it, instead
  of with a command snapd refuses.
- The key of the person's Jackett is left out of a kept torrent's address, as Prowlarr's
  was, and one kept there before is taken out when the library is opened.
  `indexers::Connection::with_key` puts it back for fetching that file from the person's
  own Prowlarr or Jackett, and from nowhere else.
- In a person's own list of apps, a file whose `sha256` is not one is left out, with the
  reason where nothing else is there, instead of being offered unchecked. `sha256:` in
  front of it is read.
- `own::free_name` finds a name for a second list that goes by the same one, however long.
- `Asset::may_be_changed_on_the_way`: a file at an `http://` address with nothing to check
  it by, whose update a client leaves to the person.
- `Catalog::recipe_page`: where the recipe in use can be read. None for the person's own.
- On Linux with bubblewrap, a torrent search plugin can open no socket to the programs of
  the person's session, the display among them, also those that have no file: it has the
  network and nothing else. Where that cannot be done (another processor than x86-64 or
  64-bit ARM), `torrent_search::shut_in_here` says it is not shut in.
- A search plugin that keeps printing is stopped when its time is up, and only so much of
  what it prints is read.
- Releases named after a commit (RPCS3's builds) are taken in the order their project lists
  them, and a newer one is offered: their figures are no longer read as a version.
- `2.0b3` and `2.0a1` are test builds before `2.0`, and `3.5a` a fix after `3.5`.
- Where one project releases several programs side by side, the command-line tool is no
  update of the desktop app, and a first install offers the one with an installer.
  `Catalog::details_for` and `Catalog::pick_release_for` take the installed version.
- Which package manager a Linux system has goes by its distribution, and by the tools found
  only where that is unknown: a game called `pacman` on Ubuntu, or `dpkg` on Fedora, no
  longer changes how the system's own packages are installed.
- A `family.json` that cannot be read is set aside, and Family mode stays on until someone
  switches it off. `Family::open_told` says what became of the file, for a client to say so.
- The choices of run recipe, and the torrent client's notes, are written whole or not at
  all. Where the note of which torrents are shared cannot be read, none that is here is
  shared until the person says so.
- `merge::Group::lead_with` has another source lead and says why anew, with reasons of
  their own for one the app is installed from, owned at or cheapest at, and for the
  maker's own. On Windows a Windows program is no longer called one that would run
  through Proton.
- An app's icon from Flathub follows a change of it, instead of being asked for where the
  old one was.
- Apps from GitHub, GitLab and Codeberg: the owner is kept as who published it, and the
  project's own number, so that a project given to another owner, or another project at an
  abandoned address, is said before the next install or update. For what was installed
  before, the old owner is put down as the entry follows its project: nothing is asked
  where nothing changed. `AppSummary` has a new field, `project`.
- An entry from a backup file no longer names the system package it was installed as, and
  says which package it stands for where its name is of something else.
