- An app the AUR or a system's repositories package in several ways ("wowup", "wowup-bin",
  "wowup-git") is one app with each as a source, where the listings agree on whose it is
  and not only on its name. `merge::sources_of` calls them "AUR", "AUR · prebuilt",
  "AUR · newest code"; `merge::which_package` says the same of one id. A package of
  somebody else's that few people voted for is listed, and never stands for the app.
- `Source::packagings` gives an app's other packages at one source.
- Installing another of an app's packages from the AUR puts it in the place of the one
  that is installed, where nothing else needs that one and pacman was not told to hold it.
  pacman refused before. `install::aur::carry_out` is told whether it is an update, which
  never takes another's place.
