- A project on GitHub, GitLab or Codeberg is one of an app's sources only where
  something other than the project says so: the app's entry in a catalog names it (its
  code, its home page, its licence or its download is there), Flathub's id is made from
  it, or Crumpet Market's own lists have it. Its name, its owner's name, its stars, its
  description and the website it gives for itself no longer count. Any other is a
  result of its own. The lists now also have WezTerm, Zotero, BleachBit, Krita and mpv.
  What an AUR package, a snap or an added repository says of a
  project holds for that entry alone.
- To know, a search asks the entries of Flathub, winget and F-Droid that are named like
  a project it found, four at most, which addresses they name (`Source::addresses`).
  `Catalog::search_with` says what it has before it asks.
- `merge::Member::named_by` is new and says which entries tie a project to an app.
  `merge::restore` takes a project back only with that, or where the ids alone tell: a
  client's kept list from an earlier version is put right as it is read.
