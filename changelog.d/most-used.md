- What the home page puts forward is worked out on the device from the stores' own numbers
  (`charts`: Flathub's installs once a day, Homebrew's once a week, Google Play's from a
  bundled file made by `scripts/play-installs.py`). `Catalog::load_charts` brings them up to
  date, on a thread of its own; `Catalog::charts` gives them.
- `Catalog::featured`'s first row is "Most popular" (`essentials::MOST_POPULAR`), not
  "Essentials". It and the rows of kinds are in the order of use, hold Flathub's most used
  apps too, and leave out what nobody has a number for. "Made for TV", "Web apps" and
  `Category::known` are in that order as well, and a category's first list is called "Across
  all stores, most used first".
- `Catalog::picks_of_the_day` chooses a day's picks by rule and says why each is one
  (`picks::Why`), keeping them in a file for the day.
- The bundled lists hold facts only: `essentials.json` has no `top`, `web.json` no
  `featured`, and of `index.json` only the row made for TVs is shown (`Index::tv_row_only`).
  `essentials::rows` is gone (`rows_with` takes the numbers); `Category::known` and
  `source::web::featured` take them too.
