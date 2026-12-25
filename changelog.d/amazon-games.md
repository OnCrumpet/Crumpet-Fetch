- Games from the person's own Amazon Games library can be listed, searched, downloaded and
  started (`SourceKind::Amazon`, `amazon:<key>`; `amazon_account`, `nile`,
  `install::amazon`, `Catalog::set_amazon_owned`, `Format::AmazonGame`), through Nile, a
  program of its own that is fetched when somebody first signs in. Amazon shows its games to
  nobody else, so the source is empty until then. The sign-in is kept in the system's
  keyring, and signing out takes the device off the account's list. `crumpet-fetch-signin`
  shows Amazon's own page (`amazon`). `my_games::Places` has a new field, `amazon`.
  Family mode's age goes by the ratings Amazon passes on, and hides a game without one.
