- Apps on Google Play can be had on Linux, where Android apps are switched on: Google Play
  opens on the app, in the Android on that computer, and the app is in the library once the
  person has installed it there. Where Google Play isn't there yet, it is set up first
  (`plan::Action::SetUpGooglePlay`), after the person was told what that means
  (`teacake::before_google_play`) and said yes. A client finds out what there is with
  `teacake::google_play_here` of the installer and tells `Platform::know_google_play`.
  `Stage::hint` has a word to show beside what the install is on.
  Needs Teacake 0.1.4: with an older one, nothing is offered.
- `teacake::set_up` also adds microG, the open-source stand-in for Google's services.
- `teacake::SETS_UP_GOOGLE_PLAY` is the one switch that takes the setup out again.
