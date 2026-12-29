- Who is streaming a game right now on Twitch: `live::streams`, by the game's number at
  IGDB, which `meta` now reads from Wikidata (`OtherIds::igdb`). It is asked of
  Crumpet's server (`server/`, `GET /v1/live`), which keeps the key Twitch wants; without
  a server's address nothing is asked.
