- `SourceKind::Launchers` (`launcher:battle-net/hearthstone`): games played through their
  maker's own launcher (Battle.net, Ubisoft Connect, the EA app, Rockstar's), from a list
  kept by hand in Crumpet-Fetch-Run-Recipes (`launchers`). Their one download is
  `Format::LauncherGame`, whose plan (`Action::OpenLauncher`) opens the launcher on the
  game, on Linux through the Proton it was set up with. Where the launcher is not on the
  device, the error's action is its page.
  Family mode's age limit goes by Steam's rating of the same game, and leaves out one that
  is not at Steam.
