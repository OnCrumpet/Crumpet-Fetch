- `my_games::everything_here` gives the whole library of games in one call: owned at the stores,
  installed, the person's own console games and those of other launchers, each game once. It
  goes by the switches (`Catalog::disabled`) and by what Family mode knows: there a game owned at
  itch.io and not installed is shown once its page was asked and does not say it is for adults,
  which is kept (`my_games::forget` with `SourceKind::Itch` when the person signs out; one is
  asked with `Catalog::page_is_for_adults`). It reads many files,
  so call it away from the thread that draws. `my_games::everything` is the same for places
  handed in, for which `my_games::Places` has the new fields `own`, `retroarch` and `elsewhere`.
- `my_games::found_here` (and `found`) gives every copy of them before the same games are made one,
  by the switches and not by Family mode, for a client that adds games of its own or shows
  what is for adults once a PIN is given. `found_here` takes what the folders held, where they
  were read just now: a slow drive is not read twice.
- `Copy::kept_by` says who updates and removes a copy that Crumpet does not: the launcher that
  installed it, or nobody any more, for a game of Amazon's that Crumpet installed.
- `Catalog::sources_to_switch` lists every source to show a switch for on this device, the
  person's own games and other launchers among them.
- `Catalog::players` and `Catalog::facts_of` say what plays the person's own console games and
  what is known of each. `first::for_own_game` makes what is missing for one a `First`, to be
  installed like any other helper. A launcher that is gone is offered the same way
  (`Action::InstallFirst`).
- `Library::itch` keeps the itch.io account the person signed in to, and what it owns.
- The demo has made-up games at itch.io and FreeToGame, in other launchers and on a shelf of the
  person's own (`demo::games`). `Catalog::is_made_up` says whether a catalog is the demo.
