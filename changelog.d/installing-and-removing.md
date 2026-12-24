- An AUR package that shares its build script with others is the one that is installed,
  with those of the others it needs. Nothing is built on an Arch system whose installed
  packages are behind its lists: the system is to be updated first.
- Whether something still needs a system package is read right in every language, and on
  systems with dnf 4 too.
- On Windows, removing an app never starts the uninstaller of another program whose name
  only begins the same. Where it is not certain which one is meant, a client is to open
  Windows' own Settings.
- A downloaded package is checked once more as it is installed: what is installed as
  root is a copy that has the checksum of the file that was checked.
- What installers and programs print goes to files that only the person can read, and of
  a long output its end, where the reason is, is kept as well as its beginning.
- An AppImage never takes the place of a file of the person's own or of another app that
  has the same name, and a copy that fails leaves the older version whole. Two apps
  whose ids are alike have an entry each in the app menu.
- What Settings offers to tidy up is never a file that an app is started by.
- For clients: `install::uninstall_flatpak` uninstalls an app that Flatpak has once or
  twice, and answers when it is done. `install::remove_replaced` is to be used for
  `finish::Step::RemoveOld`.
- The program that a run recipe names is started only where the program's installer
  brought it. Recipes cannot name Windows' own programs or write files that are run.
- A run recipe the person chose that cannot be found is said, and no other is used in
  its place. Choosing another for an installed program also changes what the program is
  told; `winrun::needs_installing` says whether it is to be installed again.
- A Windows program's installer, and Windows' settings (`winrun::open_tool`), run on the
  Proton the person chose, also where that is the standard one and a recipe asks for
  another. The copy of `umu-run` that is fetched is brought up to date.
- A torrent that is let go of while its description has yet to arrive does not come back,
  and one whose sharing is switched off or on meanwhile goes by that.
- What a GOG game's saves here and in the cloud last agreed on is kept for each GOG
  account. Only files the cloud has count as in step with it, and
  `gog_saves::Keep::SendOnly` says when files changed on both sides, after sending the
  others.
- `crumpet-fetch qbittorrent` reads the password from `CRUMPET_QBITTORRENT_PASSWORD` and
  `crumpet-fetch indexers` the key from `CRUMPET_INDEXER_KEY`, and no longer from their
  arguments.
