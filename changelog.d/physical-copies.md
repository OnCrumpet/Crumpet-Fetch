- `crumpet_fetch::listings` finds physical copies for sale: a game on a disc or cartridge, a
  film on Blu-ray, an album on vinyl or CD, with the shop, the price, what sending it costs
  where the shop says, and the way there. Codes to download, sequels and other things of the
  same name are left out. It asks a server you name; without one it asks nobody.
- `server/` is that server. It is small, runs on Cloudflare's free plan or with
  `node server.mjs` on a machine of your own, and keeps the shops' key secret.
  `crumpet_fetch::server` says which server to ask, if any:
  the person's own address and the switch for it are in `server.json`, for every Crumpet app.
- `crumpet-fetch copies game <name>` (or `film`, `album`) lists copies in a terminal.
