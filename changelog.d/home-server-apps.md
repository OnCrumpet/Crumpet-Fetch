- Apps for a home server: Jellyfin Server and Audiobookshelf Server are found like any
  other app (`server:jellyfin`), from a checked list published beside the recipes, and run
  on a Linux computer in Podman without administrator rights.
  `crumpet_fetch_install::servers` installs, updates, stops, shares with the home network and
  removes them. An update that does not start is undone by itself, one that a power cut
  stopped is finished or undone at the next start, and there is a way back to the version
  before with its data as it was. `crumpet-fetch server` does the same from a terminal.
- `Catalog::goes_with` gives the server an app is used with, and the app for a server:
  Jellyfin and Jellyfin Server. A search shows the two next to each other.
