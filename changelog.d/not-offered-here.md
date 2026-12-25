- A search says when the app that was typed is not to be had on this device
  (`SearchOutcome::absent`): no source has it, it is there for other devices only, it
  has closed, or no app of that name was found. It names the app, its makers' own page
  where that is known, and says whether the results beside it do the same job. Known
  from a short list with its sources (`data/absent.json`) and the lists of well-known
  apps. Nothing is said while a source that may have it is switched off or did not answer,
  Codeberg aside, which turns most searches away. A source that keeps quiet about a
  failed search tells of it in `Source::search_in_full`. The command says it too.
