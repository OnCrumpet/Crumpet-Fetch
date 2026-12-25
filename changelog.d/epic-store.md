- The Epic Games Store is a source (`SourceKind::Epic`, `epic:<namespace>`): search, game
  pages, prices and sales in the person's country, lists of what is new and discounted, and
  the games Epic gives away right now, with the day that ends. Family mode's age goes by
  the rating of the person's own country, and leaves out a game of Epic's without one.
- Games from the person's own Epic library can be listed, downloaded, brought up to date and
  started (`epic_account`, `legendary`, `install::epic`, `Catalog::set_epic_owned`,
  `Format::EpicGame`), through Legendary, a program of its own that is fetched when somebody
  first signs in. The sign-in is kept in the system's keyring. `crumpet-fetch-signin` shows
  Epic's own page (`epic`). `my_games::Places` has a new field, `epic`.
