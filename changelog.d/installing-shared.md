- For the apps built on Crumpet Fetch: putting an app or a game in with everything it needs,
  letting several take turns, and taking one off again are now done here (`carry`, `turns`,
  `take_away`), so that every app does them alike.
- An app whose files could not be taken off, because it was open say, stays in the library to be
  tried again, and it is said why; it was gone from the library with its files still there.
- Two Crumpet apps no longer install the same app at the same moment, and none takes one off while
  it is being installed or updated.
- An app whose removal is cut short, by a power cut say, is in the library still, to be tried
  again.
- A run recipe of the person's own is followed as it is now: a file it writes was not written
  again after they had mended it.
- What comes through Flatpak can be installed where there is no Flatpak yet: it goes in before,
  in the same turn (`carry::look_up`). `needs::brings_a_source` says which installs bring a new
  source of apps, for the PIN.
