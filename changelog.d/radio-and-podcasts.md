- `listen` finds radio stations (from Radio Browser: the most played, by country, kind and
  name) and podcasts (from a list made of Podcast Index's weekly download, looked through on
  the device), reads a show's episodes from its maker's own feed, and opens what is behind a
  station's or episode's address: playlists, live streams in pieces and all. It plays
  nothing itself. `crumpet-fetch listen` shows each of them.
- `Http::listen` reads an answer as it comes, for as long as it lasts and from any place in
  it. A client with an `Http` of its own needs it for the above.
