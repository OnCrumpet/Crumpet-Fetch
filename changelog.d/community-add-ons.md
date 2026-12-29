- Add-ons that other players made have pages of their own: `SourceKind::AddOns` has World
  of Warcraft's from GitHub. What fourteen Steam games have at Thunderstore (Valheim, Lethal
  Company, Risk of Rain 2 and others, see `addons::games::GAMES`) is written and switched
  off until Thunderstore says that an app may read its lists.
- `Catalog::community_add_ons` lists what players made for a game, the most used first. A
  search finds them by name and has their game before them. Family mode holds for both.
- `Catalog::add_on_package` tells everything that is needed to put an add-on into its game:
  each file, its checksum where the site publishes one, which edition of World of Warcraft
  it is for, and the add-ons it needs itself.
- `Action::AddOn` and `Format::AddOn` are new: a program that matches on either has one more
  case.
