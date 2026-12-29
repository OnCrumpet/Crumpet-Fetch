- Who is streaming a game right now on Twitch and Kick: `live::streams`, by the game's
  number at IGDB, which `meta` now reads from Wikidata (`OtherIds::igdb`). It is asked of
  Crumpet's server (`server/`, `GET /v1/live`), which keeps the keys they want; without
  a server's address nothing is asked.
- A game's or app's newest videos on YouTube, and what its makers have live there:
  `videos::newest`, from the channels `meta` now reads from Wikidata
  (`OtherIds::youtube`). It is asked of the same server (`GET /v1/videos`), and only once
  the person agreed to what YouTube wants agreed to (`videos::agreements`).
