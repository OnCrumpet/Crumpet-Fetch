- Apps for a home server: Jellyfin Server and Audiobookshelf Server are found like any
  other app (`server:jellyfin`), from a checked list published beside the recipes, and run
  on a Linux computer in Podman without administrator rights.
  `crumpet_fetch_install::servers` installs, updates, stops, shares with the home network and
  removes them. An update that does not start is undone by itself, one that a power cut
  stopped is finished or undone at the next start, and there is a way back to the version
  before with its data as it was. The folders an app is given become its libraries when its
  owner's account is made. `crumpet-fetch server` does the same from a terminal.
- `Catalog::goes_with` gives the server an app is used with, and the app for a server:
  Jellyfin and Jellyfin Server. A search shows the two next to each other.
- With the `remote` feature, all of it also works on another Linux computer, over SSH
  (`servers::AtHome`): the password is asked for once and not kept, a key takes its place,
  and a computer that is no longer the same one is turned away. No `ssh` program is needed,
  so it works from a phone, a TV and Windows too.
- The same on a TrueNAS 25.10 or later, over its own interface: an app set up there is one of
  TrueNAS's own custom apps with a dataset to itself, and an update makes a snapshot first.
- `servers::sunshine` sets Sunshine up on this computer: it starts it, makes its account,
  lets it through the firewall, and lets a device with Moonlight in by its four digits.
