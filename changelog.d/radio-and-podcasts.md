- `listen` finds radio stations (from Radio Browser: the most played, by country, kind and
  name) and podcasts (from a list made of Podcast Index's weekly download, looked through on
  the device), reads a show's episodes from its maker's own feed, and opens what is behind a
  station's or episode's address: playlists, live streams in pieces and all. `listen::kept`
  is what a person keeps of it: stations, shows, and how far they are in an episode, in one
  form for every client. `crumpet-fetch listen` shows each of them.
- A new crate, `crumpet-fetch-listen`, plays sound on computers and Android: a station, an
  episode, a file, or whatever a client can open. It pauses, goes to a place, keeps some
  seconds in hand and takes a lost connection up again. A client that plays nothing does not
  build it.
- `Http::listen` reads an answer as it comes, for as long as it lasts and from any place in
  it. A client with an `Http` of its own needs it for the above.
