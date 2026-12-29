- What an install finds missing is said as that ("Hearthstone needs Battle.net."), no
  longer as something for the person to go and install, and names what a client can put in
  first: `told::Action::InstallFirst` with the apps to choose from, best first. It replaces
  the `OpenPage` that a missing launcher gave.
- `needs::first` says what an install will need before it starts, and `needs::to_install`
  what provides Python, Flatpak, snapd, FUSE, GameMode, MangoHud or a torrent app on this
  system.
- `source::winget::set_up` puts winget in where a Windows has none, or one too old.
- `first` (in the install crate) carries an install on once what it needed is in: it finds
  the missing thing in the catalog, says what to ask before it goes in, and keeps what waits
  for it in line. Clients that install games can share it instead of each writing their own.
