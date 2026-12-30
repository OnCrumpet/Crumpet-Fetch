- What an installed game is made with and what its files hold, by their names: its engine,
  upscaling and frame generation (DLSS, FSR, XeSS), anti-cheat, and the technical rest
  (`made::of_folder`, `made::detect`). By SteamDB's rules, which come with the crate: nothing is
  asked of anybody.
- The folder a game from Steam is installed in (`source::steam::installed_folder`).
- `crumpet-fetch made-with <folder, or steam:620>` prints both.
- The folder an installed game's own files are in, whichever store put it there
  (`install::game_folder`).
