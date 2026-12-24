- Releases named after a commit (RPCS3's builds) are taken in the order their project lists
  them, and a newer one is offered: their figures are no longer read as a version.
- `2.0b3` and `2.0a1` are test builds before `2.0`, and `3.5a` a fix after `3.5`.
- Where one project releases several programs side by side, the command-line tool is no
  update of the desktop app, and a first install offers the one with an installer.
  `Catalog::details_for` and `Catalog::pick_release_for` take the installed version.
