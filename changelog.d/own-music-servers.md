- `music::shelf` reads which artists and albums are on the person's own server and finds
  an album or artist of the list there: Jellyfin, Emby and Plex with the sign-in they have
  for movies, and servers that speak OpenSubsonic, such as Navidrome, Gonic and Ampache
  (`Software::Subsonic`).
- `media_server::look_subsonic` finds such a server, `with_password` and `with_key` sign in
  to it, `refresh_music` and `music_shelves` read and give its list. The password is neither
  sent nor kept.
- `Software` has a fourth kind, which has no movies: `Software::has_movies`.
