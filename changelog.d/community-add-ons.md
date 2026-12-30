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
- `Catalog::only_add_ons` keeps a source for add-ons alone: neither searched nor in a row, for
  an app that is about something else. `addons::Community::note` is what to say below a list.
