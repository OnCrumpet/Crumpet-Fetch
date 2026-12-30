- What an install finds missing is said as that ("Hearthstone needs Battle.net."), no
  longer as something for the person to go and install, and names what a client can put in
  first: `told::Action::InstallFirst` with the apps to choose from, best first. It replaces
  the `OpenPage` that a missing launcher gave.
- `needs::first` says what an install will need before it starts, and `needs::to_install`
  what provides Python, Flatpak, snapd, FUSE, GameMode, MangoHud or a torrent app on this
  system.
- `source::winget::set_up` puts winget in where a Windows has none, or one too old.
- On a Debian, Ubuntu or postmarketOS that never fetched its package lists, Flatpak, snapd
  and Python are offered all the same, and installing a package fetches the lists first where
  there are none or they are more than a day old. It is one password for both. Where a new
  Ubuntu is fetching them itself just then, that is waited for.
- Steam comes through Flathub where a system's own cannot be had (Ubuntu's asks for another
  kind of processor to be switched on). Where Flatpak is missing too, `first::look_up` says
  so with the action to put that in, and is asked again after it. The same for Python before
  a program for Windows (`Platform::needs_python_for_windows`; call `offer_windows` once it is
  in), and for a source that is there but turned off, with the action to turn it on.
- A Windows game from GOG or Amazon says beforehand that it needs Python. Amazon's was
  downloaded whole and called set up, and did not start.
- What controllers need for Steam's Flatpak (the package "steam-devices") goes in with it
  on Debian, Ubuntu, Fedora, openSUSE and Arch. Steam told people to install it themselves.
  Where it cannot be had, or the password is not given, Steam goes in without it.
- Flatpak that goes in because an app needs it brings Flathub, for the same password.
- A Steam game on a device without Steam is offered as "Install with Steam", with its page on
  Steam's website second (first, where it costs money and is not known to be owned). The page
  on the web was all there was, so nothing went on in Steam once Steam was put in.
- `first` (in the install crate) carries an install on once what it needed is in: it finds
  the missing thing in the catalog, says what to ask before it goes in, and keeps what waits
  for it in line. Clients that install games can share it instead of each writing their own.
- The run recipe of a game launcher that came with this version is followed without being
  chosen, unless enough people on that kind of system say it fails: Battle.net then installs
  without questions, with what its sign-in window needs. An update that accepts no licences
  keeps the settings it was set up with.
- A piece that a run recipe names and that cannot be fetched is left out and written in the
  log, and the others still go in. It kept the whole program from being installed. A piece
  that is in there already is not asked for again, which stopped updates.
- `runrecipe::write_files` takes `keep`: a settings file that is there stays, where the
  person did not choose the recipe and it is not their own.
