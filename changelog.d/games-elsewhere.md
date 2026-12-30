- Games that other launchers on this device installed are listed as `games::Copy`, by the new
  module `elsewhere`: from Heroic, Lutris, Bottles, itch's app and the games one added to
  Steam oneself; on Windows also from Epic, GOG Galaxy, the EA app, Ubisoft Connect,
  Battle.net, Rockstar, Riot, Amazon Games, Legacy Games and Microsoft's own; on a Mac from
  Heroic, Epic, GOG Galaxy, Battle.net, itch and Steam. `Catalog::games_elsewhere` gives them,
  `elsewhere::start` says how each is started through its launcher, and
  `install::launch_through` does it. itch's app, and GOG Galaxy on a Mac, can only be asked to
  show a game's page (`Through::only_page`): write "Open in itch" there, not "Play". Where
  something could not be read, `Found::unread` says so. The command has `elsewhere` and `elsewhere start <id>`.
- `games::Copy` has a new field, `through`: the launcher that has the copy and looks after it.
- `SourceKind` has a new kind, `Elsewhere` ("Other launchers"), for games no store has an id
  for, and as the one switch for all of the above (`Catalog::disabled`).
- `source::steam::roots` also finds a Steam installed as a Snap.
