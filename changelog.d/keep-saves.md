- Updating or installing again a GOG game for Linux deletes nothing the person saved in its
  folder. Before, a save file that the game itself had come with was replaced by the new
  version's empty one, and after an update that was cut short the next could delete a save.
  What a game brings is now written down beside it (`.crumpet-files`), so that what the person
  changed is known. Theirs is what the game reads, and the game's own is kept beside it, as
  "save.dat (came with the game)". Of two of theirs the newest is read, and the other is
  "save.dat (older)". An empty file is never read in place of one with something in it. A
  folder of saves that is a link, to a synced folder for example, stays in use.
- `start.sh`, `gameinfo` and every program are always the new version's: a changed one is kept
  beside it, as is a changed file of more than 64 MB. A game with files that a power cut
  emptied is mended by installing it again, and a new version is written through to the disk
  before the old one goes.
- The first update of a game that 0.14 or before unpacked, or updated since: what it brought is
  read from its installer, which is kept in the downloads. Where that is gone, nobody knows which
  files are the person's: the new version's are read, every file that differs is kept beside it as
  "(older)", and the message says how to go on from a save.
- The outcome's message says what was kept where, which of the person's files are used in place of
  the game's, and what could not be moved. That is tried again at every update, and is named also
  where an update fails. It is no reason any more not to update the game.
- A game is not installed, updated, added to or removed by two Crumpet apps at once, and not
  updated while it is running: both are said before anything is fetched, and it is asked again
  as the old version makes way. The new one cannot be started until what the person saved is in
  it: `start.sh` says so meanwhile, and what it stands in for is `.crumpet-start`.
  `install::remove_app` and
  `remove_placed` remove nothing of a game that is being installed, and answer `false`.
- Extra content for a GOG game for Linux no longer replaces a file that the person changed: theirs
  is kept beside it as "(older)", and the outcome's message says so.
- Installing the version for Windows of a GOG game that is here for Linux no longer deletes the
  one for Linux with what was saved in it. The message says where that is, and it goes when the
  game is removed.
- Removing a GOG game for Linux also removes what updates had set aside of it.
  `install::saves_go_too` has the sentence for the question before that: saved games in the
  game's own folder go too (for games from GOG, Epic and Amazon).
- `install::gog::unpack` answers with `Unpacked`: what starts the game, and `kept`, what of the
  person's is where (`left`, `beside`, `parts`, `used`).
