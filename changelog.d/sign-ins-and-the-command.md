- The lists of what an account owns and of the sales told are files only the person can
  read.
- A code sign-in to GitHub or Steam goes on through a short loss of network, or a problem
  of the server's own, for as long as the code is good.
- Games of a long wishlist whose names could not be asked for this time are asked about
  again at the next look. `Source::names` and `gog_titles::names` give an empty name for
  what the store answered about and does not know; what is left out was not answered.
- A keyring installed later takes over the stores' keys (GOG, Steam) that were kept in the
  private file until then: the person stays signed in, and nothing of them stays in the
  file. Signing out clears both places, also a keyring that was away at the time
  (`secrets::Together`; `Keeper::all_in_keyring` says no while the file still has any).
- For clients: `SignInWindow::sign_out` and `settle` sign the sign-in window out of a
  store, in place of removing its folder: tried again where the folder is still in use,
  finished at the next start or before a window opens, and on a Mac, where the session
  is not in the folder, cleared where it is. There each store's session has a place of
  its own now, so signing in to Steam or GOG again is asked for once.
  `window::session_kept` says whether there is one to sign out of.
- The window that posts a review no longer keeps the processor busy while it waits.
- For clients: `steam_key` holds what is noted of a Steam Web API key, for every app
  alike. A key still to be taken away on Steam is noted with whose it is, and asked about
  only as that account.
- Taking a Steam Web API key away counts as done only on Steam's own page saying the
  account has none. An error, a request to wait or a sign-in page is no answer.
- `crumpet-fetch` no longer installs or updates Crumpet Market itself, which checks its own
  updates. `upgrade` leaves an app whose publisher or build changed since it was installed,
  and an AppImage kept where the person put it, and says so; `install` says what changed.
- `crumpet-fetch repos` changes nothing where the command's settings file cannot be read,
  instead of starting it anew, and says which file and why.
- The Windows build of `crumpet-fetch` starts on a computer without the Visual C++
  runtime: it is in the archive.
