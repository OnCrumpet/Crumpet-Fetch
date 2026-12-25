- New `tested`: which apps Crumpet's own testers tried, on what device and system, and
  how it went, failures included. `Known::mark` gives the few words for a tile,
  `Known::told` what a page tells, and `tested::load` fetches the published list once a
  day. A pass on a device like the person's lifts an app a little in a search, for half
  a year; a failure lowers only the version that failed. `Catalog::own_tests` switches
  both off.
- `crumpet-fetch tested new`, `tested check` and `tested index` write such tests, check
  them, and put them together as the one list.
