- F-Droid's games on Linux, set up to run through [Teacake](https://github.com/OnCrumpet/Teacake)
  (`compat::through_teacake`, `Action::AndroidApp`, `teacake` in both crates). Off unless
  the client asks (`Platform::offer_android`; the command's own settings have
  `show_android_apps`). Teacake 0.1.1 is fetched with the first game on an ordinary 64-bit
  computer (x86-64); on 64-bit ARM, only where Teacake is there already. Each game that
  cannot run says why, a TV is offered only those made for a controller or for Android TV,
  and with an age chosen in Family mode none are shown, because F-Droid gives no ages.
- `merge::group_for` groups results for a device: on such a Linux an app made for it stands
  before an Android one (`Why::NotAndroid`).
