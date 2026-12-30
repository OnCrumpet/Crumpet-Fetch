- Updating or installing again a GOG game for Linux keeps everything the person saved in its
  folder. Before, a save file that the game itself had come with was replaced by the new
  version's empty one, and after an update that was cut short the next could delete a save.
  What a game brings is now written down beside it (`.crumpet-files`), so that what the person
  changed is known. Of two versions of a save the newest is the one the game reads, and the
  other is kept beside it, as "save.dat (older)" or "save.dat (came with the game)". A changed
  program, or a changed file of more than 64 MB, is kept beside the new one.
- In a game's folder on another disk the saves are copied and then deleted there. What cannot
  be moved no longer stops every later update: the outcome's message says where it is. A game
  that is running is not updated.
- `install::gog::unpack` answers with `Unpacked`: what starts the game, and `kept`, what of
  the person's is not where the game reads it.
