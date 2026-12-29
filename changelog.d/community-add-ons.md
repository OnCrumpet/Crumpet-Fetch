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
- `Catalog::community_add_ons` lists what players made for a game, the most used first. A
  search finds them by name and has their game before them. Family mode holds for both.
- `Catalog::add_on_package` tells everything that is needed to put an add-on into its game:
  each file, its checksum where the site publishes one, which edition of World of Warcraft
  it is for, and the add-ons it needs itself.
- `Action::AddOn` and `Format::AddOn` are new: a program that matches on either has one more
  case.
- `addons::Place` has new kinds: a program that matches on it has more cases. In
  `Package::needs`, no version means that any will do.
