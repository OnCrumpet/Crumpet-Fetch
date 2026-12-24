- `install::stage`: what an install is on once its own download is over, told to whoever
  asks with `stage::telling`. Setting up a Windows program tells each step (Proton being
  fetched, with how much has come in, unpacked, the app's installer), as do a package
  file and a Flatpak bundle. Until now a client heard only that it was still going, and
  what `umu-run` prints is now in the install's log as well.
