- Teacake 0.1.4 is the one that is fetched. 0.1.3 closed a security hole: in the engine before
  it, an Android app could read what other programs keep in the desktop's password store.
- `teacake::renew` brings Teacake and its engine up to date where apps that Crumpet installed
  run in them, without anything being installed. Until now that waited for the next app, so
  call it with your check for updates: the hole stays open until the engine is renewed. It
  says whether they are still old, and whether that is for the person to mend: a Teacake that
  came with the system is updated there (`teacake::SAFE`). `crumpet-fetch upgrade` does all
  this.
- A Teacake that is newer than the one this version goes with is no longer replaced by it, nor is its engine.
