- itch.io is a source (`SourceKind::Itch`, `itch:<maker>/<game>`): what is popular, new, free
  and on sale there, by kind, with prices and sales, from the lists itch.io offers to other
  programs. It has no search for them, so `Catalog::searches` (`source::Searches`) says how far
  a search goes there. Games marked for adults follow the adult switch and Family mode, whose
  age limit leaves out all of itch.io, which gives no ratings. Buying is on itch.io's own page.
- `itch_account` signs in to itch.io on itch.io's own page, in the browser (`InBrowser`) or for a
  TV on a phone (`OnPhone`), and reads what the account owns. `Catalog::set_itch` gives that
  to the catalog, which then offers the files of owned and of free games. Not offered until
  itch.io has given the app a number: `itch_account::client` is `None` until then.
- `Format::ItchGame` (`Action::ItchGame`, `install::itch`): a game's files are unpacked into a
  folder of their own and started as its maker's `.itch.toml` says, one for Windows through
  Proton. `my_games::Places` has a new field, `itch`.
- `Catalog::console_games` lists games people make today for old consoles.
- `Http::signed_leads_to` says where an address leads for whoever shows a key, without
  showing the key to that place. `handoff::start_with_link` puts a link on the phone's page.
