- `crumpet_fetch_install::addons` puts community add-ons into World of Warcraft and into
  Steam's games made with Unity (through the loader BepInEx), updates them and takes them
  out again. It finds the games on the device, also those other launchers installed on
  Linux, checks all of an add-on's file before the game is touched, and never writes over
  what the person or another program put there without being told to.
- The same for Balatro: mods go where the game keeps what it saves, and their loader Lovely
  beside the game. `GameFolder::mods` and `Installed::outside` name that other folder.
- `told::Action::TakeOver`: what an add-on would take the place of was not put there by
  Crumpet, and the person is asked first. A client that matches every `Action` needs a line
  for it.
- `source::steam::installed_folder` says where Steam put a game.
