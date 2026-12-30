- `crumpet_fetch_install::addons` puts community add-ons into World of Warcraft and into
  Steam's games made with Unity (through the loader BepInEx), updates them and takes them
  out again. It finds the games on the device, also those other launchers installed on
  Linux, checks all of an add-on's file before the game is touched, and never writes over
  what the person or another program put there without being told to.
- The same for Balatro: mods go where the game keeps what it saves, and their loader Lovely
  beside the game. `GameFolder::mods` and `Installed::outside` name that other folder.
- The same for Hollow Knight. Its Modding API replaces files of the game's own: they are kept,
  and are put back exactly when it is taken out. It is only put into the version of the game
  that it is made for, and what Steam put there since is left alone.
- The same for Kerbal Space Program: each mod's files go where CKAN's list says, never among
  the game's own parts, and a mod is not put in beside one that it can't be with.
- The same for Luanti: a game, a mod or a texture pack goes where Luanti keeps its own, also
  where Luanti is a Flatpak. `Installed::next_step` says how it is turned on there.
- `told::Action::TakeOver`: what an add-on would take the place of was not put there by
  Crumpet, and the person is asked first. A client that matches every `Action` needs a line
  for it. With the person's yes, its text goes back in as `take_over: Some(text)`, to
  `addons::install` or `community::add`. That yes holds for exactly what the question was
  about: if anything else is in the way, there is a new question, which names both.
- `addons::is_here` says whether a game that has community add-ons is on the device, whoever
  installed it.
- `source::steam::installed_folder` says where Steam put a game.
- `crumpet_fetch_install::community` does all of it in one call, for an add-on of a game or
  an app: `add` finds what it is for on this device, puts in what the add-on needs (the newest
  of each) and then the add-on, and says what is left to do and where anything it replaced is
  kept. If it fails or is stopped half way, what it put in is taken out again, except what
  another add-on needs by now; the error's detail names what stays. `remove` takes an add-on
  out, with what only came along for it, and says what stays on the device. Where a
  game is not found, `told::Action::FindGame` asks for its folder, and
  `addons::remember_folder` keeps the answer.
- `community::instead` puts one in as part of `carry::carry_out`, from a client's
  `Carrier::instead`, and `take_away::add_on` takes one out and out of the library.
  `take_away::By::AddOn` is new: a program that matches on it has one more case.
