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
  for it.
- `source::steam::installed_folder` says where Steam put a game.
- `crumpet_fetch_install::community` does all of it in one call, for an add-on of a game or
  an app: `add` finds what it is for on this device, puts in what the add-on needs and then
  the add-on, and says what is left to do; `remove` takes it out again, with what only came
  along for it. Where a game is not found, `told::Action::FindGame` asks for its folder, and
  `addons::remember_folder` keeps the answer.
