- Movies and TV, in `watch`: what is on each streaming service (Netflix, Prime Video,
  Disney+ and about twenty more, YouTube's movies among them), search, and a title's page
  with where it can be seen. Each service is a plugin of its own (`watch:netflix`).
  Without a key it is what Wikidata, TVmaze and Wikipedia know. With the person's own free
  key for the Streaming Availability API it is what each service has in their country,
  with prices to rent and buy.
- Films that are free for everyone: about 3,100 at Wikimedia Commons, and those of
  Blender Studio.
- `watch::shelf` finds a title on the person's own Jellyfin, Emby or Plex, so that a client
  can offer that first. `crumpet_fetch_accounts::media_server` signs in to them, with
  Quick Connect or a code where the server has it.
- Where a TV shows codes for signing in on another device, there are two more kinds: the
  person's own key for streaming services, and the address, name and password of their own
  server (`phone::What::Streaming`, `phone::What::Server`). Those are good for a long time,
  so what the scanned code leaves behind on the other device does not open them.
- `watch::front` has what every app's page of movies and TV shows and in what order, the
  services switched off and the watchlist, kept beside the shared library for all of them.
- `Http::get_with_key` sends a key in a header, never to another address and never kept.
- `crumpet-fetch watch` shows all of it in a terminal.
