- `cores::fetch` (in `crumpet-fetch-install`) puts in the core RetroArch needs for a console's
  games, from the folder its own menu uses, checked against the list there. `NoCore::fetch`
  says which, and is empty for a core whose licence is not free.
- `cores::newer` says which of the cores fetched here there is a newer one of, and `cores::renew`
  puts it in place, so that they are kept up to date without a new version of the app. A core
  the person put in, updated or locked in RetroArch is left alone. Which ones were fetched is
  written down beside the library (`fetched-cores.json`), so `cores::fetch` takes its path. It
  answers whether it put one there.
