- itch.io is a source (`SourceKind::Itch`, `itch:<maker>/<game>`): what is popular, new, free
  and on sale there, by kind, with prices and sales, from the lists itch.io offers to other
  programs. It has no search for them, so `Catalog::searches` (`source::Searches`) says how far
  a search goes there. Games marked for adults follow the adult switch and Family mode, whose
  age limit leaves out all of itch.io, which gives no ratings. Buying is on itch.io's own page.
- `Catalog::giveaways` has itch.io's games too whose makers take the whole price off until a
  day they named, with that day and the usual price. On Android too, where itch.io is.
- `Giveaway` has a new field, `keeps` (`giveaways::Keeps`): whether whoever gets the game now
  keeps it. At Epic and Steam they do. At itch.io a maker may also let people download it only
  while it costs nothing, and itch.io does not tell programs which: it is `Unsaid` there, so do
  not write "keep it" beside such a game.
- `my_games::Places` has a new field, `itch`. `itch_account` signs in to itch.io on itch.io's
  own page, in the browser (`InBrowser`) or for a TV on a phone (`OnPhone`), and reads what
  the account owns. `Catalog::set_itch` gives that
  to the catalog, which then offers the files of owned and of free games. Not offered until
  itch.io has given the app a number: `itch_account::client` is `None` until then.
- `Format::ItchGame` (`Action::ItchGame`, `install::itch`): a game's files are unpacked into a
  folder of their own and started as its maker's `.itch.toml` says, one for Windows through
  Proton. An update keeps what was saved beside the game, also in a file the game came with,
  where the new version looks for it (see the entry on GOG's games for Linux),
  and is refused while the game runs (on Linux, where that can be seen). Nor does what starts
  the game start it while what was saved is moved: it says so and ends with an error. Where the new version is
  another kind of thing and does not look there, the message says where it still is.
- `secrets::ITCH_TO_FORGET` is the name to keep keys under that itch.io could not yet be asked
  to forget.
- `install::game_folder` knows where a game from itch.io is.
- While a game from itch.io is installed or updated, `install::remove_app` and `remove_placed`
  remove nothing of it and answer `false`. Clients keep the library's entry then:
  `install::itch::is_still_here` says whether to.
- A game from itch.io shares a card with another store's only where the person owns it and its
  maker's address there is the other store's maker, and none in `games::joined`: anybody puts
  anything up. For that `AppSummary` has a new field, `owned`.
- The version of an itch.io file has the day it was put up in it, "1.2 (2026-02-02)", and
  `version::offers_newer` goes by that day.
- `Catalog::console_games` lists games people make today for old consoles.
- `Http::signed_leads_to` says where an address leads for whoever shows a key, without
  showing the key to that place. `handoff::start_with_link` puts a link on the phone's page,
  which says so when something else than the code was pasted, and `ran_out` says when the time
  for a sign-in was over. The address of such a page is short, as it is also typed.
  `http::download_signed` names only the host in an error.
