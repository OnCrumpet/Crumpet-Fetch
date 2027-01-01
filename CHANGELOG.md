# Changelog

What changed in each release of Crumpet Fetch, for people who build on it or use the
`crumpet-fetch` command. The newest is first. While Fetch is at 0.x, any release may
change its interfaces. Crumpet Market names the tag it is built on in its own
`Cargo.toml`; the two keep version numbers of their own.

## Unreleased

## 0.15.1 (2027-01-01)

- `install::launch_told` starts a program as `launch_timed_with` does, and also says when it
  closes with an error within its first minute. A program that closes straight away because a
  library is missing is an error too when the script around it ends well, as the one of GOG's
  Linux games does.
- A keyring that is slow to answer, as just after a start, is no longer taken for nobody being
  signed in to GOG: its answer is waited for a few seconds more, and after that it is what is said.
- A Steam game whose last day of play Steam does not know has none. (Steam gives the second day
  of 1970 for it, which was shown as a day.)
- `crumpet_fetch_install::sign_in` signs in to Steam, GOG and Epic from beginning to end, for
  every app that shows these accounts: in the sign-in window, in Crumpet Browser on a TV, or
  on another device. It keeps the account, signs out again, clears up after a sign-in that
  came to nothing, and asks Epic again what the person owns. An app lends it what it needs
  through `Asks`, and shows the `Step`s.

## 0.15.0 (2026-12-31)

- Three sources are gone, because their terms do not allow an app that earns money to use
  them. What a person already has from them stays, starts and can be removed.
  - **Xbox Game Pass and cloud games** are no longer listed, and nothing says any more that a
    game is included with Game Pass. The one link left is the website Xbox Cloud Gaming, which
    now opens at Xbox's page of games. Gone: `gamepass`, `source::xcloud::XboxCloud`,
    `merge::Why::ToHave`.
  - **Google Play's pages** are no longer read: no descriptions, pictures, ratings, prices or
    ages (its lists and kinds went in 0.14.0). The well-known apps are still found by name,
    and Google Play has their details and installs them. `source::play::GooglePlay` has
    nothing to be made with any more: `GooglePlay::new` and `in_country` are gone, and so are
    `parental::age_on_google_play`, `standing::Inside::ads`, `source::play::PLAY` and
    `GooglePlay::with_site`. With an age chosen, Family
    mode shows these apps no longer, as it does others nobody says the age of.
  - **Signing in to Amazon Games** is gone, with the list of what an account owns, installing
    and updating: `source::amazon`, `account::AmazonGame`, `AmazonAccount::owned`,
    `Catalog::set_amazon_owned`, `Format::AmazonGame`, `Action::AmazonGame`,
    `told::Account::Amazon`, `my_games::Places::amazon`, `phone::What::Amazon`, the sign-in
    window's `amazon` (`AmazonAsk`, `amazon_may_visit`), `account::AMAZON_PRODUCT`,
    `amazon_download` and `amazon_key_in`, `AmazonAccount::owns_key`, `said::sign_in_to_amazon`,
    `sign_in_to_amazon_again` and `no_room_to_go_on`, and most of `amazon_account` and `nile`.
  - What earlier versions kept of these places in the cache is deleted when `Catalog::live_for`
    makes a catalog: Google Play's pages and screenshots, and Microsoft's lists for Game Pass.
    A client has nothing to do for it, if it keeps screenshots in the cache's `screenshots`.
  - Without an error to say so: the Microsoft Store's two Game Pass shelves are gone from
    Home, and no price reads "Included with" any more.
- To change in a client that makes a `Favourite` itself: it has a new field, `adult`. Give it
  what the app says of itself, not `false`: a marked game for adults stays known by it.
- New, for a client to call:
  - `nile::forget_amazon`, at every start: ends a sign-in to Amazon that was kept, and says
    what came of it. Only Amazon's own answer counts as taken off the account. It does
    nothing where nobody was signed in. `install::remove_app` takes Amazon's own parts away
    with the last of its games.
  - `Catalog::set_theirs`, whenever the library changes: gives the games of Amazon's and of
    Xbox's cloud that are in it their pages.
  - `InstalledApp::without_updates` says of which entries nobody looks for a newer version:
    a client leaves them out of the check, offers no choice of updates and does not call
    them up to date. Of a game from Amazon, `source::theirs::NO_MORE_UPDATES` is what to say.
    `InstalledApp::version_to_show` is empty for them.
  - `SourceKind::lists_nothing` says of which kinds that is so. They are not among
    `Catalog::available_sources`.
  - `Favourite::adult`: that an app is for adults stays known of one that is still marked after
    it was removed. `Favourite::of` and `Library::remove` fill it.
- `install::saves_go_too` also names the folder of a GOG game's other version, for Linux or for
  Windows, that is here still where this one took its place, and what updates had set aside: they
  go when the game is removed.
- A search at F-Droid no longer lists a well-known app that F-Droid does not have: Netflix's
  page offered it there, and nothing was behind it.

## 0.14.1 (2026-12-31)

- `Catalog::leave_out` goes without sources altogether, for a client that has nothing to
  show for what they find. Unlike one a person switched off (`Catalog::disabled`), such a
  source no longer keeps a search from saying that an app is not offered here.
- Updating or installing again a GOG game for Linux deletes nothing the person saved in its
  folder. Before, a save file that the game itself had come with was replaced by the new
  version's empty one, and after an update that was cut short the next could delete a save.
  What a game brings is now written down beside it (`.crumpet-files`), so that what the person
  changed is known. Theirs is what the game reads, and the game's own is kept beside it, as
  "save.dat (came with the game)". Of two of theirs the newest is read, and the other is
  "save.dat (older)". An empty file is never read in place of one with something in it. A
  folder of saves that is a link, to a synced folder for example, stays in use.
- `start.sh`, `gameinfo` and every program are always the new version's: a changed one is kept
  beside it, as is a changed file of more than 64 MB. A game with files that a power cut
  emptied is mended by installing it again, and a new version is written through to the disk
  before the old one goes.
- The first update of a game that 0.14 or before unpacked, or updated since: what it brought is
  read from its installer, which is kept in the downloads. Where that is gone, nobody knows which
  files are the person's: the new version's are read, every file that differs is kept beside it as
  "(older)", and the message says how to go on from a save.
- The outcome's message says what was kept where, which of the person's files are used in place of
  the game's, and what could not be moved. That is tried again at every update, and is named also
  where an update fails. It is no reason any more not to update the game.
- A game is not installed, updated, added to or removed by two Crumpet apps at once, and not
  updated while it is running: both are said before anything is fetched, and it is asked again
  as the old version makes way. The new one cannot be started until what the person saved is in
  it: `start.sh` says so meanwhile, and what it stands in for is `.crumpet-start`.
  `install::remove_app` and
  `remove_placed` remove nothing of a game that is being installed, and answer `false`.
- Extra content for a GOG game for Linux no longer replaces a file that the person changed: theirs
  is kept beside it as "(older)", and the outcome's message says so.
- Installing the version for Windows of a GOG game that is here for Linux no longer deletes the
  one for Linux with what was saved in it. The message says where that is, and it goes when the
  game is removed.
- Removing a GOG game for Linux also removes what updates had set aside of it.
  `install::saves_go_too` has the sentence for the question before that: saved games in the
  game's own folder go too (for games from GOG, Epic and Amazon).
- `install::gog::unpack` answers with `Unpacked`: what starts the game, and `kept`, what of the
  person's is where (`left`, `beside`, `parts`, `used`).

## 0.14.0 (2026-12-30)

- `listen` finds radio stations (from Radio Browser: the most played, by country, kind and
  name) and podcasts (from a list made of Podcast Index's weekly download, looked through on
  the device), reads a show's episodes from its maker's own feed, and opens what is behind a
  station's or episode's address: playlists, live streams in pieces and all. `listen::kept`
  is what a person keeps of it: stations, shows, and how far they are in an episode, in one
  form for every client. `crumpet-fetch listen` shows each of them.
- A new crate, `crumpet-fetch-listen`, plays sound on computers and Android: a station, an
  episode, a file, or whatever a client can open. It pauses, goes to a place, keeps some
  seconds in hand and takes a lost connection up again. A client that plays nothing does not
  build it.
- `Http::listen` reads an answer as it comes, for as long as it lasts and from any place in
  it. A client with an `Http` of its own needs it for the above.
- What the home page puts forward is worked out on the device from the stores' own numbers
  (`charts`: Flathub's installs once a day, Homebrew's once a week) and from a bundled file
  of how much each website is visited and how widely each app is known, by the Chrome UX
  Report and Wikidata (`data/well-known.txt`, made by `scripts/well-known.py`).
  `Catalog::load_charts` brings the stores' up to date, on a thread of its own;
  `Catalog::charts` gives them all.
- `Catalog::featured`'s first row is "Most popular" (`essentials::MOST_POPULAR`), not
  "Essentials". It and the rows of kinds are in the order of use, hold Flathub's most used
  apps too, and leave out what nobody has a number for. "Made for TV", "Web apps" and
  `Category::known` are in that order as well, and a category's first list is called "Across
  all stores, most used first".
- `Catalog::picks_of_the_day` chooses a day's picks by rule and says why each is one
  (`picks::Why`), keeping them in a file for the day.
- The bundled lists hold facts only: `essentials.json` has no `top`, `web.json` no
  `featured`, and of `index.json` only the row made for TVs is shown (`Index::tv_row_only`).
  `essentials::rows` is gone (`rows_with` takes the numbers); `Category::known` and
  `source::web::featured` take them too.
- A website's icon is never the one-colour shape its manifest lists for a system to fill in
  ("monochrome"): YouTube's tile showed a white one. YouTube's is fetched again where that
  one was kept.
- AI models that run on the person's own device, from Hugging Face
  (`SourceKind::HuggingFace`, ids `hf:owner/model`): search, browse, pages and pasted links.
  Only GGUF files are offered, which hold no program. Each is checked against the device's
  memory and its graphics card's (`Platform::memory`, `memory::verdict`), and one that would
  not run is hidden with what it needs. A licence with terms of its own is named to be agreed to.
- Installing a model puts it into Jan on a computer (`Action::AiModel`, `ai_models`), checked
  against its published SHA-256, and removing it takes it out again. A model the person got in
  Jan themselves is never touched. On Android, PocketPal AI is opened on the model.
- A model's file that is newer than the app that runs it is hidden with that as its reason
  (`Format::NewerAiModel`): its engine may not know it yet.
- `memory::fit` says what a model takes of the device's memory and whether it is quick there.
- `Platform::jan` says whether Jan is here and when it was made (`jan`); `Catalog::browse_or_why`
  says why a source's list could not be had.
- `meta::gather` can say how an app or game runs on Macs with Apple's chips: natively, through
  Rosetta 2, or reported not to (`Meta::apple_chips`), from Does It ARM's list. It is asked for
  on such a Mac, and elsewhere with the new `Ask::apple_chips`.
- "Can my computer run it?": `Catalog::needs` gives what a Steam game asks of a computer,
  `computer::Computer::here` reads this one, and `Needs::on` compares the two line by line, with
  an answer over all. Where something that matters cannot be told, it says so and names it.
- `AppDetails::marks` lists what Steam ticks off on a game's page: accessibility, sound, HDR,
  PlayStation controllers, Family Sharing and Remote Play Together, in plain words.
- `crumpet-fetch show` prints both.
- What an installed game is made with and what its files hold, by their names: its engine,
  upscaling and frame generation (DLSS, FSR, XeSS), anti-cheat, and the technical rest
  (`made::of_folder`, `made::detect`). By SteamDB's rules, which come with the crate: nothing is
  asked of anybody.
- The folder a game from Steam is installed in (`source::steam::installed_folder`).
- `crumpet-fetch made-with <folder, or steam:620>` prints both.
- The folder an installed game's own files are in, whichever store put it there
  (`install::game_folder`).
- `Catalog::giveaways` lists the games Epic and Steam give away right now, to keep: each with
  its usual price and until when it lasts (`giveaways::Giveaway`). Epic's are no longer a row
  among `Catalog::collections` ("Free on Epic right now"), which held Epic's own alone.
- `switches::Switches` holds what is switched on and off on this device (sources, the
  places asked about an app, Windows and Android apps on Linux) in one file beside the shared
  library, `switches.json`, which every Crumpet app goes by. Until one has written it, what
  Crumpet Market's own settings say counts.
- The `crumpet-fetch` command goes by it: a source or a place that is switched off there is
  not asked by the command either. Windows and Android apps it still offers by its own settings.
- An assistant that uses the `crumpet-fetch` command goes by the switches at every question,
  and not only by what they said when it started. (An app it names by its id is still shown,
  as `show` does.)
- Apps for a home server: Jellyfin Server and Audiobookshelf Server are found like any
  other app (`server:jellyfin`), from a checked list published beside the recipes, and run
  on a Linux computer in Podman without administrator rights.
  `crumpet_fetch_install::servers` installs, updates, stops, shares with the home network and
  removes them. An update that does not start is undone by itself, one that a power cut
  stopped is finished or undone at the next start, and there is a way back to the version
  before with its data as it was. The folders an app is given become its libraries when its
  owner's account is made. `crumpet-fetch server` does the same from a terminal.
- `Catalog::goes_with` gives the server an app is used with, and the app for a server:
  Jellyfin and Jellyfin Server. A search shows the two next to each other.
- With the `remote` feature, all of it also works on another Linux computer, over SSH
  (`servers::AtHome`): the password is asked for once and not kept, a key takes its place,
  and a computer that is no longer the same one is turned away. No `ssh` program is needed,
  so it works from a phone, a TV and Windows too.
- The same on a TrueNAS 25.10 or later, over its own interface: an app set up there is one of
  TrueNAS's own custom apps with a dataset to itself, and an update makes a snapshot first.
- `servers::sunshine` sets Sunshine up on this computer: it starts it, makes its account,
  lets it through the firewall, and lets a device with Moonlight in by its four digits.
- Add-ons for apps have pages of their own: `SourceKind::Extensions` ("App add-ons") has
  extensions for VSCodium and Arch's Code - OSS from Open VSX, for Blender from its own site,
  for Kodi from its own list, and for GNOME from its own site. `Catalog::community_add_ons`
  lists them for the app. A search finds them where it names the app ("vscodium python") or
  where the app is on the device, with the app before them. Otherwise none of these sites
  is asked.
- `crumpet_fetch_install::extensions` installs them and takes them out again.
  `Catalog::extension` tells what to install (its `here` is that of `add_on_package`), and
  `extensions::copies` in which copy of the app. The app does the work itself and is asked
  afterwards whether the add-on is there.
  Kodi and GNOME ask the person themselves, and Kodi removes its add-ons only in Kodi.
- `Action::Extension` and `Format::Extension` are new: a program that matches on either has
  one more case.
- Windows programs can run on Proton-CachyOS as well as on Valve's Proton and GE-Proton, for
  all of them or for one: `winrun::Proton::Cachyos`. `protons` fetches it from its GitHub
  releases, checks it against the SHA-256 GitHub publishes, renews it, and removes it.
- On Linux, a program its maker publishes as a plain archive (`.tar.gz`, `.zip` and the
  like) or as a bare file is installed: unpacked into a folder of its own, put in the app
  menu, updated and removed, where it was only downloaded before. The plan's action is
  `PlaceArchive`, and `plan::only_downloaded` is asked for which system.
- Six more sources. On Windows, **Scoop**'s lists: Scoop is set up the first time by its
  own installer, and kept out of sight. On Linux, **Homebrew**'s command-line programs
  (set up the same way), **AppImageHub**, and the Debian and Ubuntu packages listed by
  **deb-get**, each from its maker's own releases or repository. On Android, the apps whose
  settings are shared in **Obtainium**'s list, from their makers' own projects. On all
  three desktops, open **fonts** from Fontsource, put among the person's own fonts with
  their licence.
- `SourceKind` has `Scoop`, `AppImageHub`, `DebGet`, `Obtainium` and `Fonts`; `Format` has
  `ScoopPackage`, `BrewFormula` and `Font`; `plan::Action` has `PlaceFont`. A Homebrew
  program for Linux goes by `brew:formula/<name>`.
- On a Mac, the apps that are there and carry Sparkle are brought up to date from their
  makers' own feeds (`SourceKind::Sparkle`, `plan::Action::UpdateMacApp`): each download is
  checked against the key the app itself carries before it takes the app's place. A version
  its maker wants the person to choose is `plan::Action::UpgradeMacApp`. A client on a Mac
  calls `install::sparkle::put_back_what_was_cut_off` as it starts.
- For who builds on Fetch: `os::Host` has `is_this_computer`, `install::unattended_update`
  is asked instead of `unattended` for an update made with nobody there, and
  `SourceKind::is_a_kept_list` says which sources are lists of other makers' apps.
- `meta` also gathers what is known of an app's safety: flaws CISA says attackers use
  (`attacked`), leaks at its service (`breaches`, Have I Been Pwned), how its terms are
  graded (`terms`, ToS;DR), whether an account can have a second step (`two_step`, 2FA
  Directory) and how hard it is to delete (`leaving`, JustDeleteMe), whether IzzyOnDroid
  built the file on offer again (`rebuilt`), and whether Privacy Guides recommends it
  (`recommended`). Lists are fetched whole once a day and searched on the device; ToS;DR
  is asked about a website, and Codeberg (IzzyOnDroid's builds) about an Android app.
- `trackers` finds the trackers in an Android app by Exodus Privacy's list: some of them
  from its manifest before it is fetched, all of them once it is.
- An install keeps what it saw in the file it fetched (`looked`): the trackers in an
  Android app and, on Windows, who signed a program. A Windows program changed after its
  maker signed it is not opened, unless its source's checksum matches.
- A system package's page has what the distribution's AppStream catalog says of it, read
  from this device: its description and pictures (`about`, `pictures`), what is new in its
  version, who makes it, where to donate, get help or report a problem, and the age it is
  for, which Family mode and the question before what is for adults go by. Of several apps in
  a package it is the one the package is named after, with the highest age of them all. Its
  pictures come from the distribution's own server or GitHub, and from nowhere else. Where there is no catalog (Alpine, Fedora), an
  installed app's own file says it.
- On Debian and Ubuntu, packages are filed under the kinds of app their catalog names. None
  was: its lists are written another way than was read.
- `meta::funding`: where a project on GitHub takes donations, from its `FUNDING.yml`.
- `meta::pageviews`: how many times an app's Wikipedia article was opened last month.
- `alternatives`: apps that can stand in for a well-known one, from switching.software and
  Awesome Privacy, known by its id or by its name and maker. `Catalog::similar` lists them, and `Similar::credits` says who
  recommends them.
- `windows_arm::said_of`: how a program runs on Windows with an Arm processor, from Works on
  Windows on Arm; `platform::windows_on_arm` says whether this is such a computer.
- On a Linux that runs Android apps, the lists behind `Catalog::similar` no longer put forward
  F-Droid's apps, nor those of repositories like it.
- `icons::pictured_by` says where the picture of a well-known app on Google Play comes from
  without Google Play: the same software on Flathub, or its makers' own website.
- A website's picture that was asked for while offline is asked for again. Google Docs, Sheets, Slides, Keep, Meet
  and Messages have their own pictures instead of Google's G.
- `icons::forget_google_plays` drops the app pictures kept from Google Play's pages. A client
  calls it at every start.
- Who is streaming a game right now on Twitch and Kick: `live::streams`, by the game's
  number at IGDB, which `meta` now reads from Wikidata (`OtherIds::igdb`). It is asked of
  Crumpet's server (`server/`, `GET /v1/live`), which keeps the keys they want; without
  a server's address nothing is asked.
- A game's or app's newest videos on YouTube, and what its makers have live there:
  `videos::newest`, from the channels `meta` now reads from Wikidata
  (`OtherIds::youtube`). It is asked of the same server (`GET /v1/videos`), and only once
  the person agreed to what YouTube wants agreed to (`videos::agreements`).
- `crumpet_fetch::listings` finds physical copies for sale: a game on a disc or cartridge, a
  film on Blu-ray, an album on vinyl or CD, with the shop, the price, what sending it costs
  where the shop says, and the way there. Codes to download, sequels and other things of the
  same name are left out. It asks a server you name; without one it asks nobody.
- `server/` is that server. It is small, runs on Cloudflare's free plan or with
  `node server.mjs` on a machine of your own, and keeps the shops' key secret.
  `crumpet_fetch::server` says which server to ask, if any:
  the person's own address and the switch for it are in `server.json`, for every Crumpet app.
- `crumpet-fetch copies game <name>` (or `film`, `album`) lists copies in a terminal.
- An app the AUR or a system's repositories package in several ways ("wowup", "wowup-bin",
  "wowup-git") is one app with each as a source, where the listings agree on whose it is
  and not only on its name. `merge::sources_of` calls them "AUR", "AUR · prebuilt",
  "AUR · newest code"; `merge::which_package` says the same of one id. A package of
  somebody else's that few people voted for is listed, and never stands for the app.
- `Source::packagings` gives an app's other packages at one source.
- Installing another of an app's packages from the AUR puts it in the place of the one
  that is installed, where nothing else needs that one, pacman was not told to hold it and
  the computer does not start with it. pacman refused before. `install::aur::in_the_way`
  says beforehand what would go, or that it is not known, and `install::aur::carry_out` is
  given what the person was told: it takes nothing else away.
- What an install finds missing is said as that ("Hearthstone needs Battle.net."), no
  longer as something for the person to go and install, and names what a client can put in
  first: `told::Action::InstallFirst` with the apps to choose from, best first. It replaces
  the `OpenPage` that a missing launcher gave.
- `needs::first` says what an install will need before it starts, and `needs::to_install`
  what provides Python, Flatpak, snapd, FUSE, GameMode, MangoHud or a torrent app on this
  system.
- `source::winget::set_up` puts winget in where a Windows has none, or one too old.
- On a Debian, Ubuntu or postmarketOS that never fetched its package lists, Flatpak, snapd
  and Python are offered all the same, and installing a package fetches the lists first where
  there are none or they are more than a day old. It is one password for both. Where a new
  Ubuntu is fetching them itself just then, that is waited for.
- Steam comes through Flathub where a system's own cannot be had (Ubuntu's asks for another
  kind of processor to be switched on). Where Flatpak is missing too, `first::look_up` says
  so with the action to put that in, and is asked again after it. The same for Python before
  a program for Windows (`Platform::needs_python_for_windows`; call `offer_windows` once it is
  in), and for a source that is there but turned off, with the action to turn it on.
- A Windows game from GOG or Amazon says beforehand that it needs Python. Amazon's was
  downloaded whole and called set up, and did not start.
- What controllers need for Steam's Flatpak (the package "steam-devices") goes in with it
  on Debian, Ubuntu, Fedora, openSUSE and Arch. Steam told people to install it themselves.
  Where it cannot be had, or the password is not given, Steam goes in without it.
- Flatpak that goes in because an app needs it brings Flathub, for the same password.
- A Steam game on a device without Steam is offered as "Install with Steam", with its page on
  Steam's website second (first, where it costs money and is not known to be owned). The page
  on the web was all there was, so nothing went on in Steam once Steam was put in.
- `first` (in the install crate) carries an install on once what it needed is in: it finds
  the missing thing in the catalog, says what to ask before it goes in, and keeps what waits
  for it in line. Clients that install games can share it instead of each writing their own.
- The run recipe of a game launcher that came with this version is followed without being
  chosen, unless enough people on that kind of system say it fails: Battle.net then installs
  without questions, with what its sign-in window needs. An update that accepts no licences
  keeps the settings it was set up with.
- A piece that a run recipe names and that cannot be fetched is left out and written in the
  log, and the others still go in. It kept the whole program from being installed. A piece
  that is in there already is not asked for again, which stopped updates.
- `runrecipe::write_files` takes `keep`: a settings file that is there stays, where the
  person did not choose the recipe and it is not their own.
- What Wikidata says of a game now includes its genres, whether it is played alone,
  against others or as a team (`meta::wikidata::Identity::genres` and `modes`), and what critics
  gave it on average, with who gathered the reviews and how many (`score`). Also what it is made
  with (`engines`), who wrote its music (`composers`), how many can play (`players`) and a link
  to its trailer (`trailer`), where Wikidata has them.
- A game that is called what its series is (StarCraft) is matched to its own Wikidata item.
  Before, the two were taken for one name with two meanings, and neither was used. Nor is
  it taken for a new game of the same name that is still to come.
- An app is matched to its Wikidata item by its maker in every language. Before, somebody
  using Arabic, Russian, Chinese, Japanese, Korean or Hindi often got no match, because the
  maker's name was compared only as that language writes it.
- Add-ons that other players made have pages of their own: `SourceKind::AddOns` has World
  of Warcraft's from GitHub. What fourteen Steam games have at Thunderstore (Valheim, Lethal
  Company, Risk of Rain 2 and others, see `addons::games::GAMES`) is written and switched
  off until Thunderstore says that an app may read its lists.
- Balatro's mods are found too: some 440, from the Balatro Mod Index, whose list comes with
  Crumpet Fetch. (The index has not been looked after since September 2026.)
- Hollow Knight's mods are found, some 720, from ModLinks, the list that its players' own
  programs install from, each with its checksum and what it needs. `Package::others` has the
  files of a mod that is not the same on every system.
- Kerbal Space Program's mods are found, some 1,170, from the list of CKAN, the program its
  players use: those on GitHub that are for the game as it is now, with what they need. The
  list is fetched once a day at most, and only where that game or its mods are looked at.
- Luanti (once Minetest) has its games, mods and texture packs, from its own site ContentDB,
  whichever store its page is from.
- `Catalog::community_add_ons` lists what players made for a game, the most used first. Its
  answer is an `addons::Community`: the `apps`, whether every site in use that has some
  answered in full (`whole`), and whether a site has more than are listed (`more`). With no
  apps and `whole` false, "no add-ons" would be untrue. A source of your own answers
  `Source::community_add_ons` with the same.
- A search that names the game finds its add-ons by any word of their names ("balatro
  clock"). One that names none finds only what it plainly means ("steamodded", "ferram") and
  asks nobody for it. A mod of Balatro makes way there for an app of the same name. The game stands before its add-ons. Family mode holds for all of it.
- World of Warcraft's add-ons are not asked for where GitHub is switched off.
- `Catalog::add_on_package` tells everything that is needed to put an add-on into its game:
  each file, its checksum where the site publishes one, which edition of World of Warcraft
  it is for, and the add-ons it needs itself. Its last argument, `here`, says that the
  add-on is on this device already: in Family mode, one that is new is refused where nobody
  says for whom it is, and one that is there is still brought up to date.
- `Action::AddOn` and `Format::AddOn` are new: a program that matches on either has one more
  case.
- `addons::Place` has new kinds: a program that matches on it has more cases. In
  `Package::needs`, no version means that any will do.
- `crumpet_fetch_install::addons` puts community add-ons into World of Warcraft and into
  Steam's games made with Unity (through the loader BepInEx), updates them and takes them
  out again. It finds the games on the device, also those other launchers installed on
  Linux, checks all of an add-on's file before the game is touched, and never writes over
  what the person or another program put there without being told to.
- The same for Balatro: mods go where the game keeps what it saves, and their loader Lovely
  beside the game. `GameFolder::mods` and `Installed::outside` name that other folder.
- The same for Hollow Knight. Its Modding API replaces files of the game's own: they are kept,
  and are put back exactly when it is taken out. It is only put into the version of the game
  that it is made for, and what Steam put there since is left alone.
- The same for Kerbal Space Program: each mod's files go where CKAN's list says, never among
  the game's own parts, and a mod is not put in beside one that it can't be with.
- The same for Luanti: a game, a mod or a texture pack goes where Luanti keeps its own, also
  where Luanti is a Flatpak. `Installed::next_step` says how it is turned on there.
- `told::Action::TakeOver`: what an add-on would take the place of was not put there by
  Crumpet, and the person is asked first. A client that matches every `Action` needs a line
  for it. With the person's yes, its text goes back in as `take_over: Some(text)`, to
  `addons::install` or `community::add`. That yes holds for exactly what the question was
  about: if anything else is in the way, there is a new question, which names both.
- `addons::is_here` says whether a game that has community add-ons is on the device, whoever
  installed it.
- `crumpet_fetch_install::community` does all of it in one call, for an add-on of a game or
  an app: `add` finds what it is for on this device, puts in what the add-on needs (the newest
  of each) and then the add-on, and says what is left to do and where anything it replaced is
  kept. If it fails or is stopped half way, what it put in is taken out again, except what
  another add-on needs by now; the error's detail names what stays. If something it needs is
  taken out from another window meanwhile, it doesn't go in either, and the person is told to
  try again. `remove` takes an add-on out, with what only came along for it, and says what stays
  on the device; an error from it means that the add-on itself is still in a game. Where a
  game is not found, `told::Action::FindGame` asks for its folder, and
  `addons::remember_folder` keeps the answer.
- Apps fetched from their makers' own websites are listed as "Direct", where the source was
  called "Makers' websites".
- `Catalog::add_ons` says of each add-on when it came out (`AppSummary::released`), whether
  it is still to come (`to_come`), what players think of it and, at GOG, what it is and how
  much is off its usual price. Steam's are asked for in one request where it was one each.
- `AppSummary::adds_to` names the game an add-on is for. A search that finds an add-on has
  its game before it, asked for where the search did not find it, and
  `addons::under_their_games` puts a list in that order. It is told what was `typed`: of a
  game that was not named, it keeps three of the add-ons that others made, and brings the game up only to one that is
  itself what was typed.
- Each place that is asked about an app can be left out by itself: `meta::Ask::leave_out`
  names them, `Meta::leave_out` takes what they said out of what is kept, and
  `Catalog::ask_protondb` and `Catalog::anticheat` do the same for a Steam game's page.
- Apps are sorted into 28 categories where there were 14: AI tools, News and weather, Books
  and comics, Maps and travel, Food and drink, Money, Sports and scores, Notes and
  planning, Photo and video editing, Audio and music making, Science and engineering, Files
  and sharing, Privacy and security, Themes and wallpapers and Accessibility are new or
  stand by themselves, and games have 19 kinds instead of 13, with horror, survival, fighting, casual
  and visual novels among them. The list was drawn from what the sources file apps under;
  F-Droid's, IzzyOnDroid's and OpenStore's own categories that were filed nowhere now are.
- Categories no longer take Google Play's lists or its pages' word for what an app is: its
  terms are for personal, non-commercial use. The well-known apps Crumpet names itself still
  link to Google Play.
- `categories::Category` and `GameKind` have a line on what is in them (`about`), a category
  is still found by a title it had before, and `Catalog::known_in` and
  `Catalog::sources_filing` say what is known to be in one, and which sources list it,
  without asking anyone.
- Twenty more websites that can be added as apps: sport, recipes, learning, travel, books.
- When F-Droid's website does not answer, its part of a category comes from its signed
  index, where that is on the device.

## 0.13.0 (2026-12-29)

- A Linux that runs Android apps through Teacake (`Platform::offer_android`, still off
  unless the client asks) has all of F-Droid's apps that do something there, not only its
  games; those of the other repositories in F-Droid's format, IzzyOnDroid among them; and
  APKs in projects' own releases, where the release gives a SHA-256 to hold the download
  to. Of F-Droid's and the repositories' apps, those that stand in for a phone's home screen
  or keyboard, and those that require a phone connection or NFC, are left out. (A project's
  own release does not say what its APK is or needs.)
- A version made for Linux still comes first, also where the newest release has only an APK.
  An app that is installed is never updated from one to the other. For that the catalog has
  to know which are Android's: a client gives `teacake::here(&dirs, &library)` to
  `Catalog::know_android_here` when it starts, and again whenever the library changed. An
  Android app from a project's releases that the catalog was not told of gets no updates.
- `Catalog::new_android_apps`, on unless a client switches it off, says whether Android apps
  that are not here yet are offered: for a person who switched them off while some are here.
- `Catalog::kept_from_installing` says, as an install begins, whether the file would put an
  Android app over a version made for Linux or the other way round. A client that keeps an
  app's page open asks it, since what is here may have changed since the page was read.
- `safety::before_first_android_app` has the word before the first Android app from GitHub,
  GitLab or Codeberg on Linux, which is held apart as their other files are not.
- Where `install::remove_app` did not remove an app, a client asks `teacake::is_still_here`:
  an Android app that Teacake could not remove, and its entry, are then to stay.
- An APK from a project's own releases is installed with whoever signed it written down,
  and its updates only when the same people signed them and it is the same app.
- Teacake 0.1.2 is the one that is fetched.
- `compat::VIA_TEACAKE` says "Many apps work, not all." where it said "games".
- Where the person set Droidloom up, the whole Android that Teacake can use, new apps are
  installed in it: more of them work there. One that is here already stays where it is, with
  what was saved in it, and one that is in Droidloom by other means is left alone.
  `platform::LinuxInfo` has two new fields, which code that writes one out by hand has to
  give: `droidloom`, and `apart` (whether Teacake's own engine can keep apps apart here).
  `compat::in_droidloom` says where an app goes.
- An Android app that is installed again from another source is one entry in the library, the
  new one's, as there is one app on the computer.
- `merge::for_android` says whether an entry is an Android app, whichever source has it. A
  client that asks `safety::best_here_on` on a Linux sets `through_proton` for those too.
- Descriptions and release notes from Flathub and other Flatpak stores no longer break in
  mid-sentence where their makers wrapped the file they wrote them in.
- `crumpet_fetch_accounts::phone` signs in to GOG, Epic and Amazon on a TV from any
  other device: a code to scan or sixteen letters to type, either of which leads to a page
  that seals the store's one-time code for that TV alone. `phone::steams_code` puts the
  address of Steam's own code into sixteen letters as well.
- `Catalog::glance` reads what a game's store says of it without asking ProtonDB, for a
  store that shows it before its page is opened.

## 0.12.0 (2026-12-27)

- OpenStore is a source on Ubuntu Touch (`source::openstore`, `SourceKind::OpenStore`):
  search, shelves, pages and what is installed. Its packages are `Format::Click`,
  installed (`Action::Click`) and removed through the phone's own service.
- `icons::draw_svg_with`: a program that can draw SVGs has pictures published as SVG.
- A `sha512:` digest is checked as a `sha256:` one is (`plan::checkable_sha512`).
- Ubuntu Touch is not offered Windows programs (`Platform::could_run_windows`) or snaps,
  which cannot be installed from a client there; a snap says so.
- Nor are makers' .deb and .rpm packages among the essentials there, or GOG's games.
- On Ubuntu Touch links open through its own `lomiri-url-dispatcher`, as it has no
  `xdg-open`: a website added to the apps did nothing there.
- OpenStore's version of an app is best here on Ubuntu Touch (`safety::tier`).
- Signing out of Epic also removes Legendary's list of short names, which named every game of
  the account.
- An Epic library of several hundred games is listed: Epic refuses so many questions at once,
  so Legendary is asked to go on after a pause. Signing in failed for such an account before.
- A search no longer finds a website by the ending of its address ("recip" gave one
  that ends in ".recipes"). The list of much visited sites has been gone through by hand,
  and those recognised as offering films, comics, broadcasts or programs with no sign of a
  right to are no longer suggested. Family mode also leaves out sites a court had blocked.
- A search for half a word no longer puts games that have to be bought before a free app
  where it begins a later word of the game's name.
- A well-known website comes before a little-used project of the same name ("bbc").
- Signing in to GOG, Epic or Amazon, or giving a key such as Steam's, where the system's
  keyring is locked, as on a computer or a TV that logs in by itself, is no longer lost at its
  end: the key is kept in the private file `secrets.json`, and used from there, until the
  keyring takes it.
- For whoever builds on Fetch: `epic_account::Kept` also says how often the person has signed
  out, so that a session renewed at that moment is not kept.
- A GOG game whose picture was kept as its upright cover or its small logo gets its wide
  picture in its place, as Steam's games already do.
- `merge::rating_noted` says what a game's own store said of its rating this run, for a
  game known from the person's library alone. `Catalog::note_controls` notes it for
  Steam's games, from the answer it already asks for, and for up to ten of GOG's.
- `Catalog::art` answers for GOG's games too.
- On Windows, a winget package whose description has several lines, such as VLC's, is
  described again: it was shown with none.
- With an age chosen in Family mode, Flathub's apps no longer go missing from the home page
  after a change in the settings.
- On a Windows in another language than English, winget's packages are found again, with
  their version, maker, licence and home page: its tables were read by their English headings.
- A tag of a game ("Roguelite") can be asked for as what it is, a kind of game, and not only
  searched for as a word: `Catalog::tagged` lists what Steam and GOG file under it and the
  games on Flathub that say it of themselves, those that fit best and are liked best first,
  whichever of Steam's languages the tag is in. `crumpet-fetch tag <id> <tag>` shows the same.
- F-Droid's games on Linux, set up to run through [Teacake](https://github.com/OnCrumpet/Teacake)
  (`compat::through_teacake`, `Action::AndroidApp`, `teacake` in both crates). Off unless
  the client asks (`Platform::offer_android`; the command's own settings have
  `show_android_apps`). Teacake 0.1.1 is fetched with the first game on an ordinary 64-bit
  computer (x86-64); on 64-bit ARM, only where Teacake is there already. Each game that
  cannot run says why, a TV is offered only those made for a controller or for Android TV,
  and with an age chosen in Family mode none are shown, because F-Droid gives no ages.
- `merge::group_for` groups results for a device: on such a Linux an app made for it stands
  before an Android one (`Why::NotAndroid`).
- `install::start_menu_entry` finds what starts a program that winget installed on Windows,
  so that a client can offer to open it.
- With an age chosen in Family mode, apps from GitHub, GitLab and Codeberg, which say of
  nothing for whom it is, are offered only where they are on Crumpet's own list or its makers'
  own. What is installed already is updated as before.
- Family mode goes by an app's own words where a source has no mark for it: GitHub, GitLab,
  Codeberg and the AUR.
- A search says when the app that was typed is not to be had on this device
  (`SearchOutcome::absent`): no source has it, it is there for other devices only, it
  has closed, or no app of that name was found. It names the app, its makers' own page
  where that is known, and says whether the results beside it do the same job. Known
  from a short list with its sources (`data/absent.json`) and the lists of well-known
  apps. Nothing is said while a source that may have it is switched off or did not answer,
  Codeberg aside, which turns most searches away. A source that keeps quiet about a
  failed search tells of it in `Source::search_in_full`. The command says it too.
- `os::SAYS` holds what Crumpet OS says today when it cannot make or install a version, so
  that a client can show it in the person's language: 13 sentences were missing.
- Once Flatpak has fetched everything, an install is told as `Stage::Installing`, not as
  a download that stands at 99%.
- An install that the system ended itself (`SIGKILL`) says so, and that memory usually ran
  out, in place of "it gave no reason".
- A search for half a word ("recip", "disc") no longer puts games that have to be bought
  before a free app whose name begins that way. With the whole word typed nothing changed.
- On a TV, Windows programs come after everything made for the system, unless one is
  searched for by its name.
- Family mode's age limit holds in every list of Flathub's apps, not only on their pages,
  and the `crumpet-fetch` command goes by Family mode when it finds, shows or installs.
- New `tested`: which apps Crumpet's own testers tried, on what device and system, and
  how it went, failures included. `Known::mark` gives the few words for a tile,
  `Known::page` what a page tells, and `tested::load` fetches the published list once a
  day. A pass on a device like the person's lifts an app a little in a search, for half
  a year; a failure lowers only the version that failed, where the source says in a
  search which that is (Flathub does not). `Catalog::own_tests` switches both off.
- `crumpet-fetch tested new`, `tested check` and `tested index` write such tests, check
  them, and put them together as the one list.
- A new made-up device, `linux-tv-fedora`: a TV with Fedora, such as Plasma Bigscreen on
  Kinoite.
- `crumpet-fetch mcp` lets an AI assistant on the same computer search the catalog, look at
  one app and browse a kind of app, over the Model Context Protocol. It only looks things
  up, tells nothing of what the person has, and goes by Family mode.
- Starting a download again right after one ended no longer says now and then that the game
  is already being downloaded: `Turn` lets go of its lock at once, also while another
  program is being started.
- On Windows, a winget app is uninstalled from winget's own list, as it is installed.
  Asked of every list, winget did nothing until the person had agreed to the Microsoft
  Store's terms. Afterwards winget is asked whether the app has gone.
- `install::remove_with` answers `Error::NotFound` where winget has nothing by that name
  or is not there. `install::msi::unless_listed` then asks Windows' own list, and says so
  where the app is still installed.
- Saying no to Windows' question about a removal answers `Error::Cancelled`; it was told as
  "Not installed: Windows' permission wasn't given."
- Family mode's age limit reaches the Microsoft Store: its apps carry the youngest age that
  the ratings board of the person's country says they are for.
- Plugins people share on GitHub can be found: `Catalog::community_plugins` asks for the
  repositories filed under the topic `crumpet-plugin`, reads each one's
  `crumpet-plugin.json`, and gives a reason for every one it leaves out.
  `Catalog::look_at_plugin` says what one would add, how much of it is for this device and
  what to know first. They hold data only: a source of apps, or recipes that say how to
  find apps on their makers' websites (`docs/PLUGINS.md`).
- A list of recipes can be added like a list of apps. `recipe::from_outside` holds it to
  more than the shared ones: websites only, no name of an app there is a shared recipe for.
  `Http::get_only` and `Http::lands_only` look at each address on the way before it is asked.
- What was added as a plugin says so (`own::Added::plugin`, which a client keeps with the
  rest): it has to stay the kind it was, and what it names has to be on a website.
- A plugin can be a theme: nine colours for light pages, nine for dark, or both
  (`Plugin::theme`). `themes::Theme::read` refuses one whose text or outlines would be hard
  to see, and `crumpet-fetch plugin check` says which colours are too close.
- `SourceKind::group` says which group a source is listed in, and `SourceKind::ALL` names
  them all.
- `crumpet-fetch plugin` lists shared plugins, looks at one, adds it and checks your own.
- An added store or Flatpak store can be switched off and kept (`off`): it is left out of
  searches, while its apps still open by their link and are still updated.
- Xbox Cloud Gaming is a source (`SourceKind::XboxCloud`, `xcloud:<product id>`): the games
  Xbox Game Pass streams to a browser in the person's country, found by name and added to
  the device's apps as a website is (`Format::WebApp`). A game to have on the device leads
  the same one in the cloud (`Why::ToHave`). `source::in_a_browser` says at which address an
  app of the person's opens, for websites and these games alike.
- The Microsoft Store has two lists for the end of the home page: what PC Game Pass has, and
  what is new to it. Both come from Microsoft's own public lists (`gamepass`), which need no
  account.
- Family mode's age limit covers Xbox Cloud Gaming's games, by the ratings Microsoft gives for
  the person's country.
- Setting up a Windows program is over once it is installed, also where its installer opens
  the program and leaves it open (Battle.net, the EA app), and one that keeps itself in a
  folder named after its version is found.
- Humble Bundle (opening on the person's own Humble library) and Game Jolt are among the
  websites offered as apps. Both are only linked to: their terms allow no catalog.
- A project on GitHub that publishes several apps for the same device, such as Ente's Auth
  and Photos or Bitwarden's app and its command, is found as those apps, each with its own
  name, page, versions and updates. Its id has the app after the project's:
  `github:ente/ente#auth` (`AppId::project` and `AppId::program` give the two parts). A
  project that has a release per system is still one app, and so is one whose files don't
  tell. The project's own id goes on working: an app installed under it gets its new id
  with its next update, as `Library::follow_rename` does for a renamed project.
  Where its version doesn't tell which of them is installed, no update is offered, and it
  is said.
- `Catalog::details_here` opens a page knowing what the library has of the same project
  (`Library::of_project`): an app that is there under the project's id is that app on its
  own page as well, not one to install a second time. `Library::installed_as` tells the
  same of a list's entries, as far as the version says it.
- `SourceKind::Launchers` (`launcher:battle-net/hearthstone`): games played through their
  maker's own launcher (Battle.net, Ubisoft Connect, the EA app, Rockstar's), from a list
  kept by hand in Crumpet-Fetch-Run-Recipes (`launchers`). Their one download is
  `Format::LauncherGame`, whose plan (`Action::OpenLauncher`) opens the launcher on the
  game, on Linux through the Proton it was set up with. Where the launcher is not on the
  device, the error's action is its page.
  Family mode's age limit goes by Steam's rating of the same game, and leaves out one that
  is not at Steam.
- Games from the person's own Amazon Games library can be listed, searched, downloaded and
  started (`SourceKind::Amazon`, `amazon:<key>`; `amazon_account`, `nile`,
  `install::amazon`, `Catalog::set_amazon_owned`, `Format::AmazonGame`), through Nile, a
  program of its own that is fetched when somebody first signs in. Amazon shows its games to
  nobody else, so the source is empty until then. The sign-in is kept in the system's
  keyring, and signing out takes the device off the account's list. `crumpet-fetch-signin`
  shows Amazon's own page (`amazon`). `my_games::Places` has a new field, `amazon`.
  Family mode's age goes by the ratings Amazon passes on, and hides a game without one.
- On Windows, no black console window opens while the system is looked at (`reg`, `cmd`
  and `powershell` run without one).
- Where a finished release also carries test builds (a `-beta1` file beside the finished
  one) and two files fit the device equally well, the finished one is offered first. The
  test build could lead, by its name.
- Other people's stores can be added by their address: `Catalog::look_at_store` works out
  whether it leads to a Flatpak store, a signed Crumpet store, a list of apps or an F-Droid
  repository, and says who runs it, its key and what to know before it is added.
- Apps from added Flatpak stores are found, shown and installed like any others
  (`SourceKind::FlatpakStore`, `Catalog::use_flatpak_stores`), without an administrator's
  password. `install::add_store` and `install::remove_store` tell Flatpak about a store.
  One Flatpak knew before (`Added::was_here`) stays when it is taken out here. What an
  app needs to run comes from Flathub, or its own store where Flathub does not have it.
- `install::uninstall_flatpak` takes the added Flatpak stores as well, and leaves their
  copies where they are (`install::uninstall_from_store` is for those).
  `source::flathub::is_here` says whether a copy is there that is from none of them.
- Stores can sign their lists (`docs/STORES.md`). Once added, nothing the store's own key
  did not sign is read from it, and an older list than the last one is refused. When the
  person takes one out, save the settings, call `Catalog::forget_store`, and
  `store_account::forget` where that says true: another Crumpet app may have it too.
- Lists of apps can say an app's categories, screenshots, age and links.
  `source::own::Added` has a `key`, empty for a list that is not signed.
- `crumpet-fetch store` adds, removes, checks and signs stores.
- A signed store can answer for itself (`live` in its file): a search of its own, ratings
  and reviews, accounts, and apps it sells (`source::live`, `Catalog::added_stores`,
  `accounts::store_account`). What is bought is bought on the store's own page. No such
  answer can add an app or change a download: those come from what the store signed.
- `Catalog::check_update` says "could not check" where a store's list could not be read
  anew, in place of "up to date" (`Source::up_to_date`).
- `Http::ask_form` is `post_form` for sign-ins that answer "not yet" with an error.
- Makers can describe their app in a `crumpet.json` in its project on GitHub, GitLab or
  Codeberg: its name, icon, screenshots, categories, age, and which file is for which system
  (`docs/CRUMPET-JSON.md`). `Catalog::details`, `pictures` and `about` use it, and
  `crumpet-fetch makers` checks one.
- The Epic Games Store is a source (`SourceKind::Epic`, `epic:<namespace>`): search, game
  pages, prices and sales in the person's country, lists of what is new and discounted, and
  the games Epic gives away right now, with the day that ends. Family mode's age goes by
  the rating of the person's own country, and leaves out a game of Epic's without one.
- Games from the person's own Epic library can be listed, downloaded, brought up to date and
  started (`epic_account`, `legendary`, `install::epic`, `Catalog::set_epic_owned`,
  `Format::EpicGame`), through Legendary, a program of its own that is fetched when somebody
  first signs in. The sign-in is kept in the system's keyring. `crumpet-fetch-signin` shows
  Epic's own page (`epic`). `my_games::Places` has a new field, `epic`.

## 0.11.0 (2026-12-25)

- The lists of what an account owns and of the sales told are files only the person can
  read.
- A code sign-in to GitHub or Steam goes on through a short loss of network, or a problem
  of the server's own, for as long as the code is good.
- Games of a long wishlist whose names could not be asked for this time are asked about
  again at the next look. `Source::names` and `gog_titles::names` give an empty name for
  what the store answered about and does not know; what is left out was not answered.
- A keyring installed later takes over the stores' keys (GOG, Steam) that were kept in the
  private file until then: the person stays signed in, and nothing of them stays in the
  file. Signing out clears both places, also a keyring that was away at the time
  (`secrets::Together`; `Keeper::all_in_keyring` says no while the file still has any).
- For clients: `SignInWindow::sign_out` and `settle` sign the sign-in window out of a
  store, in place of removing its folder: tried again where the folder is still in use,
  finished at the next start or before a window opens, and on a Mac, where the session
  is not in the folder, cleared where it is. There each store's session has a place of
  its own now, so signing in to Steam or GOG again is asked for once.
  `window::session_kept` says whether there is one to sign out of.
- The window that posts a review no longer keeps the processor busy while it waits.
- For clients: `steam_key` holds what is noted of a Steam Web API key, for every app
  alike. A key still to be taken away on Steam is noted with whose it is, and asked about
  only as that account.
- Taking a Steam Web API key away counts as done only on Steam's own page saying the
  account has none. An error, a request to wait or a sign-in page is no answer.
- `crumpet-fetch` no longer installs or updates Crumpet Market itself, which checks its own
  updates. `upgrade` leaves an app whose publisher or build changed since it was installed,
  and an AppImage kept where the person put it, and says so; `install` says what changed.
- `crumpet-fetch repos` changes nothing where the command's settings file cannot be read,
  instead of starting it anew, and says which file and why.
- The Windows build of `crumpet-fetch` starts on a computer without the Visual C++
  runtime: it is in the archive.
- On Arch, Repair brings nothing in ahead of an update that could not go in: what lost
  its files is put back at the version it has, from pacman's cache or its repositories,
  or left and named ("Repaired, except for some packages."). Only a missing kernel is
  still brought in new. Where Repair stops, pacman's own reason is said.
- Repair on Arch also finds files that are there but damaged, by the sizes and checksums
  pacman keeps, settings aside. It may take a few minutes longer. Start-up images that
  are whole are not built again while files they are made from are still damaged.
- An emptied record of a package is written anew at the version the package has, held
  back or not, and is never lost: one that cannot be mended goes back to its place, as
  does one an earlier Repair left aside. A big package no longer takes minutes.
- An Arch update that pacman wrote down as failed is offered Repair. Repair, once done,
  adds a line to pacman's log that says so.
- A kernel or a module from the AUR, or built by hand, no longer ends every Arch update in
  an error and holds the other kernels up.
- "Your computer may not start" is no longer said on Manjaro, of unified images on `/efi`,
  beside an old modules folder that `kernel-modules-hook` keeps until the restart, or
  where the EFI disk is one the person may not read. The image of `linux-lts` no longer
  counts as that of `linux`.
- Pacman's lists for a check without `checkupdates` are kept in the person's own cache
  folder. Turning on multilib leaves pacman's settings readable whatever the umask is.
- The system's own archive (Ubuntu's, Debian's, Mint's) is never offered to be switched
  off when it cannot be read, and `os::switch_off_source` refuses it. Of an added source
  only the part that failed is switched off, with a note in its file.
- `os::refresh_lists` answers with an error where apt fetched only some of its lists or
  none, and fetches zypper's too. `Check::lists_fetched` has the age of zypper's and
  apk's lists.
- On openSUSE and Alpine the kernel in use and the only one there is cannot be
  uninstalled, nor what Alpine and postmarketOS need to start.
- A project on GitHub, GitLab or Codeberg is one of an app's sources only where
  something other than the project says so: the app's entry in a catalog names it (its
  code, its home page, its licence or its download is there), Flathub's id is made from
  it, or Crumpet Market's own lists have it. Its name, its owner's name, its stars, its
  description and the website it gives for itself no longer count. Any other is a
  result of its own. The lists now also have WezTerm, Zotero, BleachBit, Krita and mpv.
  What an AUR package, a snap or an added repository says of a
  project holds for that entry alone.
- To know, a search asks the entries of Flathub, winget and F-Droid that are named like
  a project it found, four at most, which addresses they name (`Source::addresses`).
  `Catalog::search_with` says what it has before it asks.
- `merge::Member::named_by` is new and says which entries tie a project to an app.
  `merge::restore` takes a project back only with that, or where the ids alone tell: a
  client's kept list from an earlier version is put right as it is read.
- An update of a Windows program on Linux keeps the Windows it has, with its settings
  and everything saved in it, whatever the new version's file is called. It goes only
  when the person removes the app.
- After an update in place, or an install tried again, a Windows program is what
  starts, not its installer, and an `.msi` that was put over an older version no longer
  counts as failed.
- Each Windows program has a folder of its own, named after the app. Programs that are
  installed already stay where they are. Where two were set up in one folder, removing
  one leaves the folder to the other.
- A GOG game that was removed and is installed again gets its saves back from GOG's
  cloud, or the person is asked where the two sides differ: what was last agreed with
  the cloud is now kept in the game's folder and goes with it.
- For clients: `install::execute_for` takes which app an install is for (`ForApp`: its id
  and the library's entry) and is what finds a Windows program its folder; the other
  `execute` functions go by the address, and an update through them may start in an empty
  Windows. `install::remove_app` removes what was placed for an app, in place of
  `remove_placed`. `winrun::folder_for_app` says which folder is an app's, and
  `winrun::chosen_recipe` which run recipe was chosen for it. `winrun::folder_for` is for
  GOG's games: for other addresses its folders have new names.
- `install::stage`: what an install is on once its own download is over, told to whoever
  asks with `stage::telling`. Setting up a Windows program tells each step (Proton being
  fetched, with how much has come in, unpacked, the app's installer), as do a package
  file and a Flatpak bundle. Until now a client heard only that it was still going, and
  what `umu-run` prints is now in the install's log as well.
- While another program works on an Arch system's packages (pacman, PackageKit for
  Discover, Manjaro's pamac), `os::check` says that an update is being installed and
  offers no `Repair` and no restart. Repair and the update run as root look who has
  pacman's lock open, and leave it and everything else alone (code 78) while somebody
  does. One of these programs sitting idle holds nothing up.
- What pacman's `IgnorePkg` and `IgnoreGroup` hold back stays at its version in the
  update and in Repair, kernels and drivers included. A kernel and the modules that
  belong to it wait together; the log says so, and `Check::held` names them.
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
- A downloaded Flatpak file is read before Flatpak is given it. One that goes by the name
  of an app already on the device, and is not a new version of what the library's entry
  holds, is not installed: `told::Action::AllowReplacing` names that app, for a client to
  ask, and `install::may_replace` passes on the yes. `install::holds` says what an entry
  has (`InstalledApp::flatpak`); without it every new version is asked about. Code that
  matches every `told::Action` needs a case for it.
- Such a file is installed as an app only, never as a runtime, and without the sources
  it names: later versions come through the client, not through `flatpak update`. An app
  installed from a file before keeps the address it had.
- Flathub's apps are never installed from a source of the person's own that is called
  `flathub` and points somewhere else. The system's Flathub is used, or the person is told.
- Installing from Flathub works and shows how far it has got in every language: Flatpak's
  own messages, which are read for both, are asked for untranslated.
- `crumpet-fetch remove` takes off the person's own copy of an app that came from a
  Flatpak file, where there is another for everyone.
- An AUR package that shares its build script with others is the one that is installed,
  with those of the others it needs. Nothing is built on an Arch system whose installed
  packages are behind its lists: the system is to be updated first.
- Whether something still needs a system package is read right in every language, and on
  systems with dnf 4 too.
- On Windows, removing an app never starts the uninstaller of another program whose name
  only begins the same. Where it is not certain which one is meant, a client is to open
  Windows' own Settings.
- A downloaded package is checked once more as it is installed: what is installed as
  root is a copy that has the checksum of the file that was checked.
- What installers and programs print goes to files that only the person can read, and of
  a long output its end, where the reason is, is kept as well as its beginning.
- An AppImage never takes the place of a file of the person's own or of another app that
  has the same name, and a copy that fails leaves the older version whole. Two apps
  whose ids are alike have an entry each in the app menu.
- What Settings offers to tidy up is never a file that an app is started by.
- For clients: `install::uninstall_flatpak` uninstalls an app that Flatpak has once or
  twice, and answers when it is done. `install::remove_replaced` is to be used for
  `finish::Step::RemoveOld`.
- The program that a run recipe names is started only where the program's installer
  brought it. Recipes cannot name Windows' own programs or write files that are run.
- A run recipe the person chose that cannot be found is said, and no other is used in
  its place. Choosing another for an installed program also changes what the program is
  told; `winrun::needs_installing` says whether it is to be installed again.
- A Windows program's installer, and Windows' settings (`winrun::open_tool`), run on the
  Proton the person chose, also where that is the standard one and a recipe asks for
  another. The copy of `umu-run` that is fetched is brought up to date.
- A torrent that is let go of while its description has yet to arrive does not come back,
  and one whose sharing is switched off or on meanwhile goes by that.
- What a GOG game's saves here and in the cloud last agreed on is kept for each GOG
  account. Only files the cloud has count as in step with it, and
  `gog_saves::Keep::SendOnly` says when files changed on both sides, after sending the
  others.
- `crumpet-fetch qbittorrent` reads the password from `CRUMPET_QBITTORRENT_PASSWORD` and
  `crumpet-fetch indexers` the key from `CRUMPET_INDEXER_KEY`, and no longer from their
  arguments.
- On Crumpet OS, Crumpet Browser counts as installed: it is part of the system.
  `Catalog::is_built_in` says so of an app, and `Catalog::installed_programs` lists it.
- What is said of the safety of Crumpet's own apps is that Crumpet makes them and that
  nobody else has reviewed them, in place of "Anyone can publish there".
- `safety::as_part_of_system` says of such an app that the system updates it.
- A client can tell which of the apps it just updated are still open in their old
  version, and ask one to close so that it can be opened again (`running`). Flatpaks,
  AppImages and the system's packages, on Linux. An app that does not close is never
  forced to.
- `install::flatpak_brings` says how much comes down for a Flathub app in all: the app,
  its runtime and the parts Flatpak fetches with it, less what is on the device already.
- `SignInWindow::ask_titled` opens a sign-in window under the title the client gives it
  (`Titles`), so that it can be in the person's language. Without one it is in English,
  as before.
- A file for a processor without a name of its own is said to be "Built for another kind
  of processor", where the sentence did not hold together.
- The system fact "Desktop" is called "Desktop environment", and Flathub's own list says
  "catalogue".
- `os::SAYS` also holds what Crumpet OS answers when a change needed the PIN and it was
  not given, so a client can show it in the person's language.
- A search puts the app that was typed first: what bears that very name before what more
  people use or what merely holds the word. `rank::named_first` does it.
- Different programs that share a name are no longer offered as one: a game on Steam and
  the program it is called after, a calculator and a console emulator, a server and the
  app that connects to it. Where nothing in two listings settles it they stay apart.
- One app's own entries are one card: a Microsoft Store and a winget listing of the same
  makers, each region, version and packing in winget (newest first), and Linux packages
  named for their window (`slack-desktop`). Firefox and Thunderbird come up once, not once
  per language.
- Apps that have closed, were replaced, are no longer maintained or are far behind their
  makers' version say so in `AppSummary::warning`, and so do Windows programs that can't do
  their job on Linux. The list is `data/cautions.json`, each entry with its source. An
  entry with a warning does not lead a card another source has a current one for
  (`merge::Why::Current` is new).
- 190 more well-known Android apps are found by name on Google Play. The AUR and winget are
  asked for a package of exactly the name typed as well.
- A copy of an app that someone else put up says so and no longer comes first, and on
  Windows and Android the makers' own app comes before their website.
- A part of a word is no longer taken for a website, and a name such as "QEMU" is not set
  right to that of another app.
- From GitHub, a project's own program is offered before its helpers and debug data, and
  its latest release before a test version. Publication dates that are none are left out.
- A few of Google Play's games are listed from its page of all games alone, not from that
  and sixteen others: about 0.5 MB in place of 6, and one answer to wait for.
- An app on Google Play has its pictures, its kinds, its long description, and whether it
  has ads or sells things inside (`Standing::inside`), where its page says so.
- `system update` no longer fetches every language's translations for Flatpaks installed
  for one person: only the person's own, as Flatpak does by itself. Nor are the other
  languages counted as an update that is waiting.
- A Flatpak install says how far it has got on a system in any language, and where the app
  is the only thing to install. It stayed at 0% in both cases. What Flatpak itself
  says when an install fails is now in English everywhere, which is how the known
  reasons are recognised.
- On Crumpet OS, `os::Check::changes` says what the person added to the tested system and
  which update that holds back, and `os::change_system` changes it: packages added or
  taken away, everything moved to Arch's newest, and back to the tested system. An
  update known not to fit is no longer offered as if it would install.
- `arch_packages::search` finds packages in Arch's own repositories. Nothing of the AUR.
- What the system's package manager lists takes less memory, and what is
  installed is read again only once its record changed: `rpm -qa` ran for each search.
  dnf's list is kept from one start to the next, in `dnf-list.txt` in the cache folder,
  while dnf's own lists and settings are what they were. `SystemPackage`'s `repo`, `arch`,
  `homepage` and `license` are `Arc<str>` now.
- `Source::warm_up` reads the package manager's lists too, and may take seconds: it is not
  for the thread that draws. `Source::ready` says whether a summary can be had without a
  long list being read first.
- The bundled lists of sites for adults, for gambling and for piracy are kept as the text
  they are and take a fraction of the memory.
- Answers kept in the cache's `http` folder that nobody asked for again in 30 days are
  dropped at a start (`http::forget_older_than`). Nothing cleared them before.
- `Http::download_for_cache` is `download` without waiting for the disk itself, which
  pictures now use. It has a default, so other implementations go on as they are. A
  picture left empty by a power cut is fetched again.
- The home page's lists, and an app's listings at other sources (`Catalog::elsewhere`),
  are asked of all the sources at once. What comes back is in the same order, and no
  source is asked more than it was.
- `Catalog::featured_at_once` gives the first page without waiting for the package
  manager's lists; `featured` gives it in full once `Catalog::warm_up` is done. `warm_up`
  gets the sources ready at the same time as each other, and waits for them.
- A check for updates runs apt's simulation once, not twice.
- The torrent client starts where the system has no IPv6. Part of that is a changed copy
  of `librqbit-tracker-comms`, in `vendor`: a client built on Fetch needs the line in its
  own `Cargo.toml` as well, or its torrents still do not start there:

  ```toml
  [patch.crates-io]
  librqbit-tracker-comms = { git = "https://github.com/OnCrumpet/Crumpet-Fetch", tag = "..." }
  ```
- The pages of Steam's and GOG's games can be read on Android too (`Source::readable_on`):
  pictures, facts, tags, reviews and news, for a client that shows the games a person has
  there and plays them from their computer. Nothing of theirs is found by a search or
  offered to install there, as before.

## 0.10.8 (2026-12-24)

- winget's files are read whichever way they are laid out: with the list of installers
  set further in, with empty lines between them, and with a remark after a value
  (`exe # Squirrel`). About 775 more of its packages, TIDAL and Robo 3T among them, can be offered on Linux through Proton.
- `Catalog::pick_release` says so where Windows' own app packages (MSIX) are all there
  is, instead of only that no file works here.
- Family mode goes by Google Play's age ratings: an app's page gives its age
  (`AppSummary::min_age`) from the rating of the person's country, and one rated 18 is
  marked as for adults. Google Play's lists do not say it, so an app that is too old is
  still in them and cannot be opened. An app that an F-Droid repository marks `NSFW` is
  left out in Family mode; F-Droid's own no longer uses that mark.
- `flathub::installed_games` has a picture of the games that give theirs only as an SVG:
  the PNG that was made of it for Flathub's catalog.
- A game app that is also filed as `PackageManager` or `Emulator` (Heroic, Prism
  Launcher, RetroArch) has the game kind `launchers`, as `LauncherStore` and `GameTool`
  already had, whatever kind of game it is filed under besides. It is so in the lists of
  "Launchers and game tools", and no longer among the games or in a list of one kind.
- Flathub's lists of puzzle and board games, of music, video and chat apps have all they
  were meant to: Flathub reads only the first of several subcategories in one address.
- A search that could not reach its stores names every one of them ("No connection to
  Steam, Flathub. Check your internet connection."), not only the first, and says "No
  internet connection." where the network said so. `told::sounds_unreachable` is new.
- `AppSummary::beside` says what a search at Steam found that is not a game itself: a
  demo, an add-on, a soundtrack, a video or a program. `None` where Steam does not say.
  A client that writes out a whole `AppSummary` adds the field.

## 0.10.7 (2026-12-23)

- `Catalog::file_games` says which of the apps found are games, and of which kind, where
  the search that found them did not: F-Droid's. It reads F-Droid's lists of games once,
  about a quarter of a megabyte; `Catalog::learn_games` reads them ahead of a search.
- Google Play's and F-Droid's lists of a kind that has several (games have 17 at Google
  Play) are read six at a time instead of one after another.
- `Catalog::category_lists_from` gives one source's list of a kind, for a client that
  shows each as it comes.

## 0.10.6 (2026-12-23)

- `Catalog::standing` says how a game stands with those who play it: how it is liked in
  the last thirty days, how many are playing now, who can play, when it came out, when
  its lower price ends, and whether it is in the person's language. Steam says all of
  it, GOG some.
- `Catalog::both_sides` gives the most helpful review from someone who likes the app and
  from someone who does not; `Review::likes_it` tells which side one is on.
- `retro` lists the games for older consoles and computers in folders the person chose,
  and works out from each file's name, its folder and a zip's contents which one a game
  is for. It only reads the folders; it never looks for games or fetches one. A file
  nothing tells anything about is counted, not guessed at. Arcade games are not
  recognised yet.
- `retro::retroarch` finds RetroArch on Linux (from Flathub or the system), picks the
  core that plays a game, says which one to get where there is none, and reads the
  time played and the box pictures RetroArch keeps.
- New source `SourceKind::Retro` for such games in a library; nothing is searched or
  installed from it. Code that matches every source needs a case for it.
- `install::launch_timed_with` starts a program with arguments and tells how long it ran.
- A system that is one whole image tells how its update is getting on. `rpm-ostree`
  prints nothing while it downloads, so Fetch listens to the progress it tells other
  programs: `os::update_telling` passes on each `os::Step` (which step of how many, what
  has come in and how fast) beside the lines of the log, and `Progress::of` and
  `Progress::step` turn them into how full a bar is. `update_waiting` is as it was, with
  the steps in its log.
- The system's own image counts as done once the next tool begins. The share shown
  stood a whole update behind until the end.
- `Host::stream_image` is new, and does what `stream` does unless a host says otherwise.
  The Linux build uses `zbus`, which was already there for the keyring.

## 0.10.5 (2026-12-22)

(0.10.4 was never published: what it held is here.)

- An app whose project was renamed stays one app. `Library::follow_rename` moves its
  entry, and its place among the favourites, to the id its page came back with, and
  joins it to one already there; `install::rename_menu_entry` does the same for the app
  menu. `crumpet-fetch install` and `upgrade` do both.
- Crumpet Market has one entry in the library whichever of its names it was recorded
  under (`model::ITSELF_AS_MARKET`, `names_itself`, `same_app`). It is still kept as
  `model::ITSELF`, the only id that copies released up to 0.10.2 look for.
  `Library::unsettled` says whether the file still holds what an earlier version wrote,
  and is worth saving again.
- `InstalledApp::left_behind` names files the store placed that nothing starts any more
  since two entries became one; `install::clear_left_behind` takes them away once the
  file in use is known to be whole.
- `accounts::window::SignInWindow` shows a store's sign-in page in the small window and
  waits for its answer, as Crumpet Market did for itself. `Keeper::owed` says which
  sign-outs the keyring has not been told of.
- `Source::page_art` for Steam asks Steam where a game's wide picture and cover are.
  They were looked for at addresses made from the game's number, where most newer
  games have nothing.
- `Source::page_art` for GOG gives the clean wide picture, not the one GOG fades to
  grey for its own website.
- `icons::fetch_exactly` replaces a picture kept from another address, so the grey
  ones already kept are not shown for good, and "none here" is remembered only of
  the address it was said of.
- `accounts::gog_keys` renews the GOG sign-in one at a time across every Crumpet app
  that is open, not only within one, so that two apps cannot sign the person out.
- `turn::Turn`, the lock two apps take turns by, is there for any shared file; the
  private file of sign-ins uses it too. `secrets::Keeper::look` tells "nothing kept"
  from "the keyring did not answer".
- `install::gog_play` is what goes with playing a GOG game, which was Crumpet Market's
  own: saves brought from GOG's cloud and sent to it, Comet for achievements, and GOG
  told how long it was played. An app says who is playing (`Player`) and keeps one
  `GogPlay`. A game one app is running is not told to GOG by another until it ends.
- `parental::Family` keeps family mode, what is chosen for adults' things and the PIN
  in a file every Crumpet app goes by (`family.json`). Until one is written, what
  Crumpet Market's settings say holds. `parental::Misses` is the wait after wrong PINs.
- `steam_titles` names what a Steam account owns, as `gog_titles` does for GOG: each
  thing's name, icon, cover, whether it is a game, and who can play it. Games no longer
  sold are named too. No key and no sign-in is used for it.
- `games` puts what a person has at Steam, GOG and Flathub into one list: a game owned
  at two stores is there once, with both copies, and can be narrowed to what is
  installed, to a store, and to who is there to play. `source::flathub::installed_games`
  finds the games among the Flatpaks on the device.
  `accounts::my_games` asks each of those places, so an app needs only `games::joined`.
- A misspelt search is set right when any store answers, not only when all of them do, and
  an app marked `NOT_HERE` no longer counts as one named like the words typed.
  `SearchOutcome::answered` is new: at least one source answered.
- Crumpet OS is known: `LinuxFamily::CrumpetOs`, told by `ID=crumpetos`. It is one
  read-only image, so nothing that needs pacman or the AUR is offered, though pacman
  is in the image. The presets `crumpet-os-tv`, `crumpet-os-phone` and
  `crumpet-os-desk` stand for its editions.
- `os::Manager::CrumpetOs` checks, installs and goes back through the system's own
  `crumpet-os-update`, with no password. `Check::restart_failed` says when a new version
  did not start. [Run in a TV image in a virtual machine; a version that
  does not start, only against stand-ins.]
- The note about a system updated as one whole image can be translated: its
  semicolon had it taken for code.
- What `install::launch` starts (and `launch_watched`, `launch_timed`) outlives the
  program that started it, on Linux and macOS: its error output is handed to a `cat`
  of its own after the first moments. Before, the first thing it printed after that
  program closed ended it.

## 0.10.3 (2026-12-22)

- How an app fits a device is evidence, not a guess. `model::Controls` gains what
  its makers declare in AppStream (`needs_mouse`, `needs_big_screen`,
  `needs_touch`), and `touch` is also set by Flathub's `isMobileFriendly` rule
  applied to a distribution's catalog. `appstream::relations` reads `<requires>`,
  `<recommends>` and `<supports>` (and DEP-11's `Requires`, `Recommends`,
  `Supports`), and `Components::controls_of_package` gives them to apt, pacman,
  apk and dnf packages. `Controls::join` and `Controls::declared_desk` are new.
- `Fit::NotChecked`: on a TV, what nothing says how it fits. `fit_for_tv` gives
  `Desk` only where the makers require a mouse or keyboard, and `Phone` also where
  they require touch. `fit(Mobile)` gives `Desk` only on the makers' word, and
  nothing where nothing is known. `made_for_other_than_tv` goes by
  `fit_for_tv`, so that a tile and its page agree. On a TV, a search puts what needs a mouse after the rest.
- An installed package's own AppStream file (`/usr/share/metainfo`) says what its
  app is for, before the distribution's catalog: postmarketOS has no catalog until
  its software centre fetches one. Which package a file belongs to is read from the
  package manager's records, as for menu entries.
- A menu entry's own form-factor keys count too: `X-Purism-FormFactor` with `Mobile`
  (what Phosh shows on a phone) and KDE's `X-KDE-FormFactor(s)` with `handset` say an
  app is made for touch, and `mediacenter` says it works with a remote. Only the
  `[Desktop Entry]` group is read. `source::system::menu_form_factors` is new.
- `Fit::WorksOnPhones`: LinuxPhoneApps.org's testers found the app works well on a
  phone (their compatibility 4 or 5), though its makers may not have made it for one.
  The list is bundled as `data/linuxphoneapps.json` (CC BY-SA 4.0, credited in
  `data/NOTICES.md`) and refreshed with `scripts/linuxphoneapps.py`; `phoneapps::tested`
  matches by Flathub id, or by the name its package has at
  that distribution (from Repology), and `Controls::phone_tested` carries it.
  On a phone, a search puts apps made for phones or tested on them a little ahead of
  others of a like name (`rank::Context::made_for_phone`).
- What one source says of touch, phones and desks holds for the same app's copies at
  other sources, as it did for remotes and controllers.
- A Flathub search says how each app is used before its page is read: from the answer's
  `isMobileFriendly`, and from Flatpak's own copy of the catalog where the device has one.
- A phone running Phosh is known by the running shell too: postmarketOS starts it
  without telling apps which desktop it is, and Fetch took the phone for a desktop.
- `apk::Manifest`: whether an Android app is for a TV, from its own manifest (its place on
  a TV's home screen, and whether it needs a touch screen). On an Android TV, `details`
  asks the server for only the parts of the APK the manifest is in (`Http::get_range`).
- `handheld::Machine`: whether this computer is a gaming handheld (Steam Deck, ROG Ally,
  Legion Go, and others), by its maker's name for it.
- A gaming handheld is a kind of device of its own: `Platform::handheld` is set from the
  machine's own name (see `handheld`), beside `form_factor`, which still says how it is
  used just now (`Tv` in Steam's big-screen session, `Desktop` on its desktop).
  `AppSummary::fit_here` gives how an app fits the device in hand, a handheld included:
  `Fit::WorksOnHandhelds` where a controller drives it or Valve found it playable on the
  Steam Deck, `Fit::DeckUnsupported` where Valve lists it so, `Fit::Desk` where its
  makers require a mouse or keyboard, and nothing where nothing says. The Deck's rating
  is in `Controls::deck_playable` and `Controls::deck_unsupported`. The preset
  `steam-deck` stands for one.
- On Fedora, openSUSE and Bazzite, a menu entry or AppStream file goes to its own
  package where two packages hold one file (a library's 32-bit and 64-bit one). rpm
  answers with a line for each package, and every file after such a one was taken for
  its neighbour's.
- What apps declare about devices is not read on a desk, where nothing is said of it
  (`Platform::tells_fit`).

## 0.10.2 (2026-12-21)

- Arch and CachyOS (fourth retest): a kernel an update left half written is seen
  without reading `/boot` (root's alone on CachyOS): modules unpacked and never
  indexed (no `modules.dep`), or pacman's record of the package left empty, are
  named by `arch_kernels_missing`, and `way_back` never names such a kernel.
  `Check::restart_needed` is true when the running kernel's modules folder holds
  only the indexes depmod wrote there.
  A kernel is also named when `modules.dep.bin`, the index modprobe reads, is
  missing. Arch's Repair installs such a kernel again where `/boot` was left whole:
  nothing else it did wrote its index again.

- `install::cache_back`: programs the store starts (apps, installers, Wine, Steam,
  Comet, the opener) get Mesa's shader cache on disk back where the store turned it
  off for itself (`CACHE_OFF` with `CACHE_OFF_MARK`); a person's own setting is
  passed on.

- rpm-ostree: `os::layered_packages` reads the image the next start takes, so a
  package added with `--apply-live` can be taken off at once, and one taken off is
  not offered again.

- `os::Check::storage` (and `os::storage_now`): the room on the home folder's disk,
  measured at each check, not only when the report was made.

- apk: a repository whose description is only its version is named "apk", and its
  split-off parts (`-doc`, `-lang`, `-dbg`, `-openrc`, shell completions) are not
  listed as apps. Arch: `Check::started_from` (see `os::started_from_fallback`) names
  the kernel the computer was started from when another kernel's files are missing.

- apk: a repository package is installable where apk is the package manager
  (Alpine, postmarketOS); `compat` refused them all there. apt: `os::refresh_lists`
  names a source it could not read (`said::broken_source`, with
  `Action::SwitchOffSource`) instead of a bare code; `os::APT_NO_LISTS` is public.

- Arch and CachyOS (third retest): `os::Check::restart_needed` is false while a
  kernel's files are missing; a package with no files of its own (`base`) no longer
  counts as a record a cut emptied (only a missing or empty `desc`, or an empty
  `files` whose `mtree` lists files); the mend moves an unreadable record aside
  (`/var/lib/pacman/crumpet-aside`) before installing the package again; a kernel is
  whole only with non-empty images, no empty preset, and (an x86 bzImage) the release
  of its modules; a kernel package whose `pkgbase` was lost is still a kernel
  (`kernel_groups`, `arch_kernels_missing`); Repair takes empty presets away for the
  kernel's install to write again, and GRUB's menu is written only when every kernel
  is whole; code 76 (`room_went(.., part)`) when the room went after some packages
  were installed; `way_back` never names the running kernel or a broken one; a second
  kernel keeps the first as GRUB's top entry (`GRUB_TOP_LEVEL`); the room check names
  snapper's snapshots; `Host::size`.

- Android: `platform::android_says_device(features, play)` lets a client say what
  Android reported (its features, and whether Google Play is installed and switched
  on); `AndroidDevice` gains `play`, and Google Play is not a source where it is
  `Some(false)`. On a TV, search puts an app made for TVs whose name matches ahead
  of the rest (`rank::Context::made_for_tv`), and a phone's app stands back as a
  Windows build does on Linux. `safety::before_first_install` takes the system's
  name: on Android a GitHub, GitLab or Codeberg app is said to be kept apart by
  Android (and `of_source` says "Sandboxed by Android" for them there).

- apt: a software source that could not be read is found by the entry apt's
  errors name (not the first address it printed), in `sources.list`, `*.list` or
  deb822 `*.sources`; `told::Action::SwitchOffSource` now carries that file, address
  and suite (one per line), and `os::switch_off_source` switches off that entry
  alone (`Enabled: no` on its stanza, or its line made a comment), with one
  password. A source whose list was never fetched is no longer "up to date"; a newer
  kernel in `/boot` asks for a restart on Mint too; dpkg's cause line keeps the line
  under it ("trying to overwrite …"); a refused `systemd-inhibit` (outside a
  session) no longer stops the update; `os::repair` runs every step in rounds and
  reads dpkg's journal; `crumpet-run-*.log` files left by a killed store are swept.

- The shared recipes and run recipes are read from `index-v2.json`, where each
  entry may say which versions of Crumpet Fetch it is for (`"fetch": ">=0.11.0"`)
  and copies of one recipe for different versions stand side by side; `index.json`,
  which releases before 0.11 read, only where the newer cannot be had. An entry this
  copy cannot use is skipped alone and the copy of it that last worked stands in
  (kept in the cache as `recipes-kept.json`, or where `runrecipe::offers_kept` is
  told), as it does for the whole list when that cannot be fetched. New:
  `published` (`Range`, `choose`, `problems`), `recipe::listed` and
  `recipe::list_problems` (and the same in `runrecipe`), `Recipes::kept_in`, and
  `recipe::SHARED_BEFORE`. A recipe's other copy is a file named `<id>@<word>.json`.
  `as_shelf` writes form 2. The promise is in `docs/VERSIONING.md`.

- The makers' packages that set up their own software source say so in their
  recipes: Edge and VS Code (packages.microsoft.com), Vivaldi, Spotify, Opera,
  Dropbox, Steam, and Slack (packagecloud.io, now among its hosts). A package that
  ships a script the system runs each day or week (Slack's, Chrome's, Edge's put
  their source back that way) counts as one that may set one up; a line that only
  takes an old source away (Steam's `rm_conffile`) does not. The home page's list
  offers Zoom, Slack, Edge, Opera, Vivaldi, VS Code, Sublime Text, Dropbox, Discord,
  Spotify, Steam, Element, NordVPN and Proton Mail by their makers' recipes, after
  what it named before. `os::FakeHost::package_sources` says which made-up package
  sets up a source (the demo's Larkspur).

- A package file (`.deb`, `.rpm`, pacman's) is installed by the system's own package
  manager: `plan::Action::SystemPackage`, with `plan::PackageTool` (apt, dnf, zypper,
  rpm-ostree on a system that is one image, pacman) named by the plan's command.
  `install::package` reads which package the file is and checks its processor
  before the password is asked for, rehearses apt and refuses an install that
  would take other packages away, passes the path as one argument, and believes it
  installed only once the package manager lists it. The file is fetched into
  `cache/packages` (only the person can open it) and deleted afterwards, never left
  in Downloads. Where no manager can take it (a `.deb` on a system that is one
  image), it is still handed to the system's installer (`OpenFile`), and the plan
  has no command. pacman's file no longer goes through `OpenFile`. On openSUSE, a
  file whose signature rpm cannot check with a key this system has (or that is not
  signed) is refused before the password: zypper is never told to skip its check.
- A package file that sets up its maker's own software source says so: a recipe's
  file may name it (`adds_source`, one of the recipe's hosts; `docs/RECIPES.md`), it
  travels as `Asset::adds_source` (`Asset` derives `Default`), the plan has a step
  for it, and the Safety card says it updates with the system from there. Before
  the password, `install::package` reads the package's scripts and files
  (`dpkg-deb -I`, `-c`; `rpm -qp --scripts`, `-qpl`) and refuses one that sets up a
  source its page did not name. What it set up is kept (`Outcome::source`,
  `InstalledApp::source`), and `install::sources_naming` finds what is left of it
  after it is taken off. A recipe's file with a checksum is said to be checked on
  the Safety card, as a release's is.
- Google Chrome's recipe reads its version and each file's SHA-256 from Google's own
  package index, has an arm64 package, and names `dl.google.com`. The home page's
  list offers it on Linux where no Flathub is set up, before the Windows build.
- A package file's install asks its questions of, and runs its package manager
  through, a `Host` (`pkexec` by `Host::stream`), so that a client's own host (one
  that asks for the password on a TV's screen, or a made-up one) is used for it:
  `install::execute_on(host, …)`, public now, which `execute` and
  `execute_accepting` call with the real computer. `install::package::carry_out`
  no longer takes `Dirs`. `os::FakeHost::package_files` answers for any package file
  from its name; `os::demo_host` sets it.
- A package file's removal goes the same way: `install::remove_on(host, removal)`.
  The demo catalog has a made-up maker's recipe (Larkspur, whose package sets up its
  own source) and a recipe source of its own (`Recipes::without_bundled`); its
  home page no longer lists the real systems' recipes.
- What the Android repositories say is whole sentences in every language: one for
  each device feature an app needs, the repository's detail with its key warning as
  one text, sizes in MB, and a level older than Android 5 named by its API level
  (not "Android 4.4 or older or newer").
- `install::Outcome` has `package` (`apt:google-chrome-stable`: the system package
  a file became) and derives `Default`. `library::InstalledApp` keeps it as
  `package`, and `install::finish` copies it there.
- `Catalog::package_on_device(&AppId)` gives an installed system package's version
  and its menu entry (`Source::on_device`, answered by the system's own source).
  `install::removal_purging` takes such a package off with `apt-get purge`, so a
  maker's package goes with what it set up for itself under `/etc`.
- F-Droid-format repositories are a source (`fdroid`, `source::repos`,
  `SourceKind::Repo`, ids `repo:<repository>/<package>`): IzzyOnDroid, the Guardian
  Project's, microG's, and makers' own (Bitwarden, Threema, Briar, Molly, FUTO,
  Session, KDE, NewPipe, Brave, IronFox, Collabora Office, SimpleX Chat, Fedilab),
  and F-Droid's archive. Each is searched and shown under its own name, with who
  runs it in a line (`fdroid::listed`). IzzyOnDroid is on; the others are there to
  switch on (`fdroid::Settings`, `Catalog::use_repositories`).
- A repository's list is only believed when its `entry.jar` is signed by the key
  whose fingerprint is kept for it (`fdroid::jar::verify`). One signed by another
  key, or changed after signing, is refused in one short line with the detail apart
  (`fdroid::refused`, a `told::Told`: "IzzyOnDroid's key doesn't match.", with
  both fingerprints under it), and what was kept stays as it was.
- A repository is asked at most every four hours, with a conditional request; it
  is caught up from its list of changes where it has one, and otherwise read whole
  as it streams by, into a small file of what Crumpet uses (`fdroid::cache`). A
  search of the repositories reads that file. F-Droid's own search stays its search
  service: its 78 MB index is never fetched for a search.
- F-Droid's downloads are checked. On Android, an F-Droid app's versions and files
  now come from F-Droid's signed index, so each has its SHA-256 (`Asset::digest`),
  its size, and what it asks of the device. A build without a folder for the index
  (`FDroid::new` alone) reads the lighter endpoints as before, without a checksum.
- An APK that this device cannot run is not offered: `AssetInfo::android` carries
  the Android version it needs, the one it was made for, and its required features;
  `Platform::android` carries the device's API level (read from the system) and
  its features (for the Android client to set); `compat::android_refuses` says why
  not ("Needs Android 10 or newer"). **Breaking:** both structs have a new field.
- A repository can be added by link (`fdroidrepos://…`, `https://…?fingerprint=…`,
  `https://fdroid.link/#…`): `fdroid::link::parse`, then
  `Catalog::look_at_repository`, which answers with the repository's own name,
  address, fingerprint and the line to show before the person decides. Nothing is
  added until the client adds it.
- An app from a repository says who built its file (F-Droid from source; its own
  developer, passed on by IzzyOnDroid; the maker who runs the repository) and its
  anti-features in plain words (`fdroid::who_built`, `fdroid::anti_features`).
  `fdroid::signer_matches` says whether a file is signed like the installed copy.
- `crumpet-fetch repos` lists, refreshes, looks at, adds and switches repositories;
  `--sdk <level>` gives a pretended Android device its version; `show` prints each
  file's checksum and what is said of the app's safety.
- The errors people met most are told the new way (`install::said`, and at their
  own places): the system needing its updates first (`Action::UpdateSystem`), a
  password not given, a system with nothing to ask for the password with (told
  apart from a closed prompt: a shell's "not found" with code 127, or the prompt's
  program missing), a tool that failed ("{name} could not be installed.", with what
  it said last as the detail and the log named), Steam not installed
  (`Action::Install(Helper::Steam)`) and Steam that did not start (`TryAgain`), an
  AUR build that failed or met an unknown key (`Action::OpenAddress` of its page).
  "couldn't connect to …", "couldn't find …" and "…: the download stopped" are
  whole sentences. `os::UPDATE_FIRST` is gone: `said::update_first()`.
- An error can say what to tell the person as three things kept apart: `told::Told`
  has a `summary` (one short sentence), a `detail` (the reason, the code, the
  tool's own words) and an `action` (what would put it right: `told::Action`), and
  says whether there is a log. `Error::Told` carries one, and `Error::told(about)`
  gives one for every error, with the name of what it concerns filled in. What
  `Display` prints is the summary. `DigestMismatch`, `Io`, `Parse` and `Cancelled`
  print a whole sentence now and keep their figures for `detail`.
- Removing an apt package takes with it what came with it and nothing else needs
  now: `Removal::sweep` names two rehearsals (`apt-get -s autoremove`, and the same
  with the package removed) and `brought_along` gives their difference, which
  `remove_with` removes in the same run. What was unused before stays. (apt's `vlc`
  only asks for the packages that are VLC: removed alone, it left the program.)
- On Linux, a Windows build from winget no longer comes before the same program
  made for Linux. The list of what everyone expects has the names each program goes
  by in distributions' own repositories (`pkg` in `data/essentials.json`); where its
  first choice on a device is the Windows build, the package the device's manager
  really has is offered (`essentials::rows_with`, `Essential::here_with`, which are
  told what it has), then another native form, and the Windows build last. Such a
  package is one app with the list's other ids (`Essential::goes_by`, used by
  `merge::known_same`): Debian's `firefox-esr` shares a card with winget's "Mozilla
  Firefox" and leads it. In a search a Windows build on Linux loses a little
  (`rank::Context::foreign`), unless it is the way to use a service there.
- Whether Steam is on the device is asked each time, by what can start it:
  `source::steam::installed_here(os)` (Linux: its program or its Flatpak; Windows:
  `steam.exe` where its installer puts it; macOS: `Steam.app`), not once at start by a
  folder of its name, which a Steam never started lacks and Proton makes. The Steam
  source and `steam_link::installed` both go by it.
- A start of Steam is watched for 2.5 seconds, not half of one, before it is said to
  have taken, and what Steam prints is kept in the file the client names
  (`steam_link::keep_start_output`), for when it does not come up.
- The demo's Arch machine prints what a run of pacman does, and every demo Linux what
  Flatpak does (the last line of each still says that nothing was changed):
  `FakeHost::tool_lines` gives one tool lines of its own.
- On Linux a `steam://` address is handed to Steam itself: its own program (`steam`
  on the PATH, `/usr/games`, `/snap/bin`), else the Flatpak (`flatpak run
  com.valvesoftware.Steam`), and to `xdg-open` only where `xdg-mime` names a handler
  for `steam://` (`launch::steam_link::command_for`, a rule from what is installed to
  the command). A start that could not happen or ended at once with an error is an
  error, so `install::execute` no longer says "Steam is taking it from here" when it
  did not. `open_with_system` hands no link of its own scheme to `xdg-open` where
  nothing opens that scheme: KDE took such a link for a file and showed its own error.
- `strip_html` keeps a list item's own paragraph beside its bullet: Steam writes
  `<li><p class="bb_paragraph">`, which left the "•" alone on a line above the
  item's title.
- The addresses Fetch gives for Crumpet Market are its repositories' new names: the
  TV's sign-in page (`sealed::PAGE`, now `oncrumpet.github.io/Crumpet-Market/signin/`),
  where reports are filed (`report::ISSUES`), and where Bilby's old addresses lead
  (`moved`). The store's own id, `model::ITSELF` and `catalog::STORE_REPOSITORY`,
  still says `OnCrumpet/Crumpet-Store`: every library already keeps the store under
  it, and GitHub answers for the renamed repository there.

## 0.10.1 (2026-12-19)

- What says of itself that it gets round a licence or a check that something was
  bought is not listed: `declined::declined` reads an entry's name, id and summary
  for a short list of words. Search hits from GitHub, GitLab, Codeberg and the AUR
  go through it (and are not counted as hidden), and so does what
  `source::torrent::archive_as_apps` makes of the Internet Archive's answer.
- `source::torrent::rights_note` no longer calls what an Internet Archive uploader
  marked an item with "free to share": it says it was marked by the uploader as
  that, that nobody checked it, and that it may not be the uploader's to share.
- `archive::COPYRIGHT_POLICY`: the Internet Archive's Copyright Policy, where a
  rights holder sends a notice to its Copyright Agent, for a client's "report it"
  button (`archive::REMOVAL` stays its general page on removals).
- A torrent still joins an app's entry on evidence (`merge::same_app`, through
  `torrent_match`), as in 0.10.0.

## 0.10.0 (2026-12-15)

- Crumpet Store is now Crumpet Market, and Fetch is the engine behind it. The
  store's own id on the desktop is `io.github.oncrumpet.market`
  (`install::SELF_ID`); `register_self` takes away Crumpet Store's entry and
  pictures (`SELF_ID_AS_STORE`), and its entry is found by "store" and "app store"
  as well as its name. `library::Files::move_client` moves a renamed client's
  settings folder once (the Market's `store` becomes `market`), and the library
  renames the store's own entry from "Crumpet Store" to "Crumpet Market". The
  repository addresses stay `OnCrumpet/Crumpet-Store` until the repository is
  renamed: GitHub sends both to the same place afterwards.
- Fetch is now under the MIT licence or the Apache licence 2.0, at your option, in
  place of GPL-3.0-only, so a client may be under any licence. The lists written for
  Crumpet (`index`, `essentials`, `related`, `web`, `alike`, `countries`) are CC0;
  lists made by others keep their own licences. A GPL dependency is no longer allowed.
  Releases up to 0.9 stay GPL-3.0-only.
- `SignIns::steamgriddb_key` and `itad_key`: the person's own keys for
  SteamGridDB and IsThereAnyDeal, kept in the keyring like the other sign-ins.
- `AppSummary::through_proton`: a Windows game that Steam on Linux runs through
  Proton, from Steam's search and its page. `meta::protondb::of_steam_game` asks
  ProtonDB by a Steam number alone, and `tier_label` writes a tier as ProtonDB does
  ("Gold"; nothing for "pending"). The demo has made-up ProtonDB reports for its
  Windows-only games.
- `rank`: for a search that is exactly its name, a maker's own (its entry among
  the makers' websites, or its own torrent) comes before everything else of that
  name. `safety::of_app`: a maker's website says it comes from its maker, which
  counts as the publisher confirmed.
- `official::check`: what a maker's own torrent brought, against the SHA-256 its
  maker published for the image (`Torrent::sums`, from the same list as the
  torrent; Fedora's from the `-CHECKSUM` that comes inside its torrent), once all
  of it is here: `torrent::MATCHES` or `torrent::DIFFERS`, kept as
  `Torrent::checked` (`torrent::note_checked`). The makers' signatures over their
  lists are not checked yet. `torrent::Client::pretends` says a client fetches
  nothing (the demo's).
- `official`: the torrents Debian, Ubuntu, Fedora, Arch Linux and Kali publish of
  their own downloads, read from each maker's own pages for this device's
  processor, and only those its checksum list (or for Arch its list's hash) vouches
  for. `Catalog::search_official` finds those of the makers a search names, as
  apps (`source::torrent::official_as_apps`): each is `verified`, by its maker,
  handed to a client as its checked `.torrent` file (`Torrent::official`,
  `Torrent::file_sha256`), trusted as the maker's download in `safety::of_app` and
  in `best_here` (`Candidate::official`), and joined in a search with its maker's
  other images and with the maker's own entry among the makers' websites. The demo has a made-up maker of its own (`demo::PUBLISHERS`).
- A system package's `author` is empty: its repository's name ("extra") was given
  as one.
- `torrent_match`: a release name's processor (`Release::arch`: x86_64, arm64, i386,
  …); a name joined by dashes keeps its system and its pre-release ("-win64" and
  "0.9.3-rc1" are no group); `system_of_files` reads a system from a torrent's file
  endings, `made_for` from its name and files, and `fit` says how well it fits this
  device and processor (a Windows build on Linux through Proton). `Torrent::plugin`
  names the search plugin that found it.
- `torrent::Client::set_sharing` and `sharing`: each torrent is shared or not by
  itself, and `share_by_default` (once `share_when_done`) sets it for those nobody
  chose for. Crumpet's own client (`torrent_client::Own`) runs a second librqbit
  session with uploads disabled for torrents that are not shared (nothing is sent
  to anyone, also while downloading), and moves a torrent between the two keeping
  what arrived. Its notes for the session that does not share are in `private`.
- A torrent has no price: `refine::cost` and the price `safety::best_here` weighs
  are `None` for one, so it is never free, comes after everything priced in either
  sort by price, and is not among "free only".
- `AppSummary::cloud_saves`: a game's saves are kept in its store's cloud, by the
  store's own word: Steam's category 23 ("Steam Cloud") in `appdetails`, GOG's
  "cloud_saves" feature in its catalogue.
- `tags::shown_except`: an app's tags without its own name (a project's owner and
  name among its topics); GOG's tags from the game's own record (`v2/games`), where
  the catalogue leaves a game out; short words in capitals ("TV", "DVD").
- `tags::shown` and `Catalog::tags_of`: the few words for what kind of thing an app
  is, the words for its kind first, none that says nothing of it ("Singleplayer",
  "Steam Achievements"), at most six. `Source::shown_tags`: Steam's players' tags by
  votes, named in the person's language (`IStoreService/GetTagList`); GOG's genres
  and tags as it names them; the others' `tags`.
- `torrent_match`: whether a torrent holds an app another source lists, on
  evidence, as Radarr and Sonarr decide it: `parse` reads a release name (title,
  version, platform, year, who put it together, tags), `joins` takes an id the
  indexer gave, else a title that names the app with one more fact that agrees (a
  plausible size, the year, the maker, a platform) and none that disagrees;
  `likelihood` orders an app's torrents by how likely they are to work here.
  `merge::same_app` and `merge::group` use it: a torrent joins by one store's entry,
  not by its name alone. A torrent's summary has its size (`space`), and its button
  says "Download torrent".
- A GOG game sold only in a pack has the pack's price and rating (`Source::prices`,
  `Source::summary`), as its store page and a search have them: Cyberpunk 2077's
  game, 1423049311, had no price and 4.7 from 34k beside the pack's 3.8 from 20k.
- A GOG search hit says what GOG's catalogue knows of it ("On GOG for Windows.
  Plays fully with a controller."), as a Steam one does: it had no line at all.
- `safety::best_here` never picks a torrent where anything else will do.
- `safety::best_here`: which of an app's sources is best here (`Candidate`), and why
  (`BestBecause`): installed, owned, then `merit` with the cheaper between two
  alike; or, asked for, the cheapest of those that work here (never a Windows
  version through Proton before one made for here). `safety::price_cents` reads a
  price in any money.
- A GOG game's summary and description leave out GOG's words about itself (rewards
  for playing through GOG GALAXY, "is available on GOG.com!", offers for
  pre-ordering), and a summary too long for a line is cut at a word.
- A Steam game's rating is Steam's own count (`IStoreBrowseService`) on its page and
  in a search alike: a search read the search page's sentence (reviews in English)
  and a page every review in every language, bought anywhere.
- `Source::page_art` and `Catalog::page_art`: a store's own artwork for the top of
  an app's page (`model::Art`): Steam's library hero and 600x900 capsule, GOG's
  background and box art.
- `safety::merit`: how much a source does to keep the person safe (reviews and a
  sandbox; reviews and the system's updates; reviews; a sandbox), from what
  `of_source` says. An app found at several sources is led by the one with the most
  (`merge::group`, `Why::Safer`) among those that install it here as well, and
  Similar keeps that one of an app's listings.
- `strip_html` reads a tag by its name, whatever its classes (Steam's `<p class=…>`, `<h2 class=…>`), and puts a heading on a line of its own.
- `AppSummary::also_needs`: another company's account a game needs as well as its
  store, and the launcher it plays through with its page (Ubisoft and Ubisoft
  Connect, EA and the EA app, Rockstar Games, Battle.net), read from Steam's
  `ext_user_account_notice` and `drm_notice`. It is no longer a line of the warning.
- A computer's web apps open in the browser chosen for them (`choose_web_browser`),
  else the system's own: `KNOWN_BROWSERS` (Firefox, Chromium, Chrome, Brave, Edge,
  Vivaldi, Crumpet Browser) says how each is found, opens a site (its own window, or
  a tab) and is installed; `web_opener`, `installed_web_browsers` and
  `system_web_browser` say which is here. `write_web_shortcut` uses it.
- What other places know of an app, with where each fact came from (`meta`): its
  Wikidata item, found by an id the app already has (Steam, GOG's page, Flathub,
  F-Droid, winget, the address of its code, a package through Repology), else by its
  name and one other fact that agrees (developer, website, year), else up to three
  candidates for the person to choose from (`meta::choose`, kept in Crumpet's
  settings folder as `meta-choices.json`). From the item: developers, publishers,
  release date, series, website, PEGI/ESRB/USK ratings (shown, never used for Family
  mode), a link to HowLongToBeat, and other places' ids. Then a few lines from
  Wikipedia in the person's language or English; known vulnerabilities in the version
  on offer (OSV.dev, and a GitHub project's own advisories); OpenSSF Scorecard;
  F-Droid's anti-features; end of support (endoflife.date); the newest version
  packaged anywhere (Repology); ProtonDB's tier; SteamGridDB's pictures, with the
  person's own key; and prices from IsThereAnyDeal, with the person's own key only.
  CheapShark and PCGamingWiki are not used: CheapShark's terms forbid an app with
  affiliate links of its own, and PCGamingWiki is for no commercial use. Every fact
  carries a `meta::Credit`: source, link, licence and how it was matched.
  `meta::gather` asks what is due (each part at its own interval) when a page is
  opened, telling a callback as each part comes; `meta::kept` reads what is kept,
  asking nothing. `crumpet-fetch meta <id>` prints it all.
- Every request names the program with the project's address
  (`crumpet-fetch/<version> (+https://github.com/OnCrumpet/Crumpet-Fetch)`, `http::CLIENT`),
  as Wikimedia and Repology ask; nothing of the person's.
- `secrets::STEAMGRIDDB_KEY` and `secrets::ITAD_KEY` keep the person's own keys for
  those two. `price_watch::remember` notes each favourite's price as it is asked, for
  `meta::prices::seen` (the lowest seen, and a year's history), in `prices-seen.json`.
- `recipe::page_of`: where a shared recipe can be read on GitHub.
- A website's listing gives its address as its `origin`, and `merge::source_label`
  names a website and an app fetched from its makers' site by address
  ("netflix.com", "discord.com"), not "Web apps" or "Makers' websites". A recipe's
  listing keeps the hosts it may fetch from among its links, as `"host"`.
- A code host's project and a catalog's listing of it are one app wherever
  listings are put together (`merge::same_app` and `surely_same` use
  `same_project`), and a project's page finds its other sources: `elsewhere` asks
  for it by its name as words (`merge::spoken_name`), as written, then by its first
  word. `same_project` also takes a listing whose home page or website is the
  project's own website where their names agree; the AUR's packages keep their
  upstream address as a `"website"` link, and an AUR name's `-bin` or `-appimage`
  is how it is packaged, not its name (`-git`, built from the latest code, stays a
  choice of its own). Similar apps list one app once, from whichever source.
- Similar apps leave out every listing of the app itself: `merge::same_project`
  ties a code host's project to a catalog's entry for it (the entry names its code;
  Flathub's `io.github.owner.repo`; or Flathub's id from the project's website,
  backwards, where the names agree), and a packager's name is compared without its
  dashes ("heroic-games-launcher-git" is HeroicGamesLauncher). A GitHub project's
  own website is kept among its links, as `"website"`.
- A GitHub project has a wide picture besides its logo: its own social preview,
  where its makers set one (never the card GitHub draws for a project without one),
  from `icons::fetch_wide_picture`, kept as `icons::wide_key`. Asked of GitHub's
  GraphQL interface with a sign-in, read from its page without one, and looked for
  again once a week. `Http::github_signed_in` says which; `post_json` sends the
  token to GitHub's API host.
- A GOG game in a list has its wide key art for a picture (the catalogue's
  `coverHorizontal`, at GOG's own 639x361 size of it), as a Steam game has its
  capsule; the upright cover where there is none.
- Which websites Crumpet Browser shows in their own TV interface is read from its
  site profiles (`browser_profiles`, `Catalog::load_browser_profiles`): the index and
  each profile it lists, from GitHub's raw host, at most once a day, kept on disk. A
  website is TV ready where its profile's view is a TV's (YouTube), else TV
  workable; a website's summary no longer claims a remote works for every site.
- Steam's own words (a game's description, its one-line summary in lists) are asked in
  the person's language: `source::steam::speak`. English stays where Steam has no
  name for theirs.
- How an app is used is read from Flathub (AppStream's `supports`, `recommends` and
  `requires` controls: `tv-remote`, `gamepad`; `isMobileFriendly`) and GOG (the
  catalogue's "Controller support" feature). `Controls::touch` is new: made for a
  phone's screen, which a phone shows as a phone's app.
- A `steam://` address opened while Steam is not running starts Steam, waits for it
  to be ready (its `steam.pid` naming a live process and its `steam.pipe`, or the
  Flatpak's, up to 90 seconds) and is handed over again: Steam dropped it while
  starting. `install::steam_link::waiting` says it is being waited for. Where no
  handler for `steam://` is registered and Steam is the Flatpak, `flatpak run` is used.
- A Steam game's reviews are every copy's (`purchase_type=all`), the most helpful of
  the last year (`day_range=365`): Steam's default counts only copies bought on
  Steam, and a free game showed two.
- Screenshots are fetched exactly as addressed (`icons::fetch_exactly`), under keys
  starting `shot-`: they went the way of an app's icon, and every Steam screenshot was
  swapped for the game's cover art. What was kept under the old keys is thrown away.
- `crumpet-fetch-signin` is built on wry 0.58 and tao 0.38, and so on the GTK 3
  bindings 0.19 and glib 0.22: glib below 0.20 had an unsound iterator over
  string arrays (`glib::VariantStrIter`, a moderate advisory). It still needs WebKitGTK 4.1
  (2.40 or newer), as before.
- `News` has `video_url` (a Steam clip's MP4, or a YouTube watch address; see
  `News::video_is_youtube`) and `version`. Steam's `[video mp4=… poster=…]` clips are
  read, their still is the post's picture, and `steam::clan_file` vets their host.
- GOG gives news: a game's changelog (`expand=changelog`), one `Update` per version,
  dated from the heading or from GOG's list of builds.
- Steam's lists that carry only names and prices (its new releases, its specials)
  are filled from the same `IStoreBrowseService/GetItems` request that rates them:
  each game's one-line description, its developer, players' verdict
  (`include_reviews`) and, where the list gave none (its top sellers), its price
  (`include_all_purchase_options`).
- Windows Installer packages (.msi, and winget's `msi` and `wix` installers) are
  set up through Proton like other Windows programs: `winrun::Installer::Msi`, run
  as `msiexec /i Z:\… /qn /norestart` in the program's own prefix, told apart by
  the file's first bytes or its name; `Installer::command` says what is run. Such
  a file is `Format::Msi`, usable where `Platform::runs_windows`, after a program
  of its own. A winget package only in MSIX or APPX is `Format::Msix`, and says
  why it is not installed (`compat::MSIX_NOT_HERE`).
- `crumpet-fetch remove` no longer says a Windows program it set up through Proton
  from winget is "still installed".
- The end of the home page takes each source's many lists in turn (`shelves`):
  `Source::shelves` names them and `Source::shelf` fetches a page of one; the
  catalog keeps where each has got to, the person's kinds of app first
  (`Catalog::set_interests`), until every list has ended. Steam, GOG and Flathub
  name their kinds of game, categories, new and discounted lists; GitHub its
  topics (each project's releases checked for a file for this device, a few per
  helping, waiting for the other sources and keeping a third of the hour's
  allowance without a sign-in); the Snap Store and F-Droid their sections. A row
  after a list's first page carries `shelves::PART` and its range.
- `Http::spent` (and `Catalog::spent`) says which stores said to stop asking, and
  until when: GitHub with its allowance used up, any other that answered 429.
  `Http::fresh` says whether an answer is cached and fresh. `http::github_api`
  reads `CRUMPET_GITHUB_API`, for trying against a stand-in.
- `CachedHttp` asks the network once for an address asked several times at once.
- Kept pictures that can change (GitHub files and avatars, Flathub icons) are asked
  for again after a week with `Http::get_if_changed` (`If-None-Match`,
  `If-Modified-Since`), and replaced only when they differ; where each came from is
  noted beside it (`<key>.from`).
- `Source::note_controls` / `Catalog::note_controls`: how a batch of games is played,
  asked of Steam in one `GetItems` request per fifty and noted for `merge::driven`,
  for games known from the person's library alone.

## 0.9.0 (2026-12-12)

- How an app is driven is known across its sources: `AppSummary::fit_for_tv` (and
  `fit`) take the best of what any source of the same software has said this run
  (`merge::driven`), so a controller Steam declares counts for the GOG copy.
- Steam's games say how they are played in lists as on their pages: the controller
  support their makers declared, or Valve's "verified" on the Steam Deck ("playable"
  is not counted: it can mean the Deck's trackpads standing in for a mouse).
- A source can go on at the end of the home page: `Source::more(step, limit)` gives its
  next helping of rows, `Ok(None)` when it has no more; `Catalog::more_collections`
  asks one source. Steam (top sellers), GOG (best sellers) and Flathub (popular) page
  to their ends; the rest give `later_collections` once.
- What has been found to be one piece of software at several sources is kept for the
  whole run (`merge::remember`, `merge::sources_of`, `Catalog::sources_of`), filled by
  `merge::group` and `Catalog::elsewhere`. A game is the same game at Steam and GOG
  whichever edition each sells (`merge::game_key`).
- Each source says what it is in a line (`SourceKind::about`), for where it is shown
  by itself.
- A picture a server refused for the moment (403, 429, a 5xx) is no longer written
  down as "has none"; such a note is now believed for a week, not for good, and a
  better picture of a Steam game replaces the smaller one kept (`icons::fetch_picture`).
- Steam's lists carry each game's 616×353 capsule at the address Steam gives for it
  (`include_assets`), and `Catalog::art` asks for many games' pictures at once: the
  address made from a game's number alone has nothing for most newer games.
- GOG's logo of a game is asked for at 639×361, and a game's page prefers it to the
  128-pixel icon.
- A system update is looked over before it starts (`os::preflight`): not begun on a low
  battery, with too little room, or beside another updater. An updater runs in a
  process group of its own and writes to a file, so it outlives its starter.
- `os::Check` says when a whole-image system's restart did not take the new image in
  (`restart_failed`, through `os::check_at`) and what a cut-off update left to put right
  (`repair`, `os::repair`, `crumpet-fetch system repair`). Known failures are told in
  words. `os::Output` carries what a tool said went wrong.
- A package manager asked to stop is let finish (`install::changes_the_system`), and
  what a running program prints is read from files, not pipes. Downloads are written
  through to the disk before they take their name; the store's own new copy is kept
  with its length and SHA-256 (`InstalledApp::file_is_whole`). On Arch one package is
  not installed while pacman's lists are ahead of the system (`os::lists_ahead`).
- Firmware no longer asks for a restart at every check: the device's update state is
  read, not the flag that says what kind of device it is.
- `crumpet-fetch` updating Crumpet Store keeps the store's one menu entry, and websites
  in a TV's app list follow Crumpet Browser to its new file (`mend_tv_web_entries`).

## 0.8.1 (2026-12-11)

- Two clients no longer save over each other's library. `Library::save_beside` takes in
  what the file has gained or lost since this client last read or wrote it
  (`Library::joined`, `Library::take_in`) before writing, under a lock on
  `library.json.lock`; the `crumpet-fetch` command saves this way.

## 0.8.0 (2026-12-11)

- Fetch holds nothing of any one client. A store's settings, checking a store's own
  update, translating reviews, room on the device and reading a trailer's stream moved
  to Crumpet Store; the TV hand-off moved to `crumpet-fetch-accounts`.
- The library every client shares (`library::Library`, `library.json`) reads and writes
  its own file and holds the sign-ins all clients share (`account::SignIns`), so the
  `crumpet-fetch` command uses a sign-in made in Crumpet Store.
- A run recipe can no longer set a setting that names a command, a library, a folder or
  a file (`PROTON_REMOTE_DEBUG_CMD`, `SDL_DYNAMIC_API`, anything ending `_CMD`, `_PATH`,
  `_DIR`, `_FILE` and the like).
- Requests say they come from `crumpet-fetch/<version>`, not `bilby/<version>`.
- Bilby's folders are moved to Crumpet's one at a time, so one Crumpet folder being
  there already no longer strands the others.
- An app's menu entry is `crumpet-<id>.desktop` (one Bilby wrote is replaced or removed
  with the app), and an AppImage that says it runs in a terminal gets `Terminal=true`.
- `Catalog::live_for` makes the live catalog with the folders its caller uses.
- A backup's mark is `crumpet_backup`, a synced list `crumpet-<device>.json`, and the
  switches tests use begin `CRUMPET_`; files written under the old names are still read.
- A key inside a torrent file's address (`apikey=`) is not written to the library file.
- A synced list is written private to the person. Update checks run eight at a time.
- `crumpet-fetch updates` shows each answer beside the right app when one entry's id
  cannot be read.

## 0.7.0 (2026-12-11)

- Three crates: `crumpet-fetch` (finding), `crumpet-fetch-accounts` and
  `crumpet-fetch-install`, each using only those before it.
- The shared library has a file of its own (`library.json`), apart from each client's
  settings (`<client>/settings.json`).
- Longboard is Crumpet Browser: found under either name, fetched from its new home.

## 0.6.0 (2026-12-10)

- Crumpet Fetch stands on its own, out of Crumpet Store (once Bilby), with its history.
