- A Linux that runs Android apps through Teacake (`Platform::offer_android`, still off
  unless the client asks) has all of F-Droid's apps that do something there, not only its
  games; those of the other repositories in F-Droid's format, IzzyOnDroid among them; and
  APKs in projects' own releases, where the release gives a SHA-256 to hold the download
  to. Of F-Droid's and the repositories' apps, those that stand in for a phone's home screen
  or keyboard, and those that require a phone connection or NFC, are left out. (A project's
  own release does not say what its APK is or needs.)
- A version made for Linux still comes first, also where the newest release has only an APK.
  An app that is installed is never updated from one to the other. For that the catalog has
  to know which are Android's: a client gives `teacake::here(&dirs, &library)` to
  `Catalog::know_android_here` when it starts, and again whenever the library changed. An
  Android app from a project's releases that the catalog was not told of gets no updates.
- `Catalog::new_android_apps`, on unless a client switches it off, says whether Android apps
  that are not here yet are offered: for a person who switched them off while some are here.
- `Catalog::kept_from_installing` says, as an install begins, whether the file would put an
  Android app over a version made for Linux or the other way round. A client that keeps an
  app's page open asks it, since what is here may have changed since the page was read.
- `safety::before_first_android_app` has the word before the first Android app from GitHub,
  GitLab or Codeberg on Linux, which is held apart as their other files are not.
- Where `install::remove_app` did not remove an app, a client asks `teacake::is_still_here`:
  an Android app that Teacake could not remove, and its entry, are then to stay.
- An APK from a project's own releases is installed with whoever signed it written down,
  and its updates only when the same people signed them and it is the same app.
- Teacake 0.1.2 is the one that is fetched.
- `compat::VIA_TEACAKE` says "Many apps work, not all." where it said "games".
- Where the person set Droidloom up, the whole Android that Teacake can use, new apps are
  installed in it: more of them work there. One that is here already stays where it is, with
  what was saved in it, and one that is in Droidloom by other means is left alone.
  `platform::LinuxInfo` has two new fields, which code that writes one out by hand has to
  give: `droidloom`, and `apart` (whether Teacake's own engine can keep apps apart here).
  `compat::in_droidloom` says where an app goes.
- An Android app that is installed again from another source is one entry in the library, the
  new one's, as there is one app on the computer.
- `merge::for_android` says whether an entry is an Android app, whichever source has it. A
  client that asks `safety::best_here_on` on a Linux sets `through_proton` for those too.
