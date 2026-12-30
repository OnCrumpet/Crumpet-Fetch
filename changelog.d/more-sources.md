- Six more sources. On Windows, **Scoop**'s lists: Scoop is set up the first time by its
  own installer, and kept out of sight. On Linux, **Homebrew**'s command-line programs
  (set up the same way), **AppImageHub**, and the Debian and Ubuntu packages listed by
  **deb-get**, each from its maker's own releases or repository. On Android, the apps whose
  settings are shared in **Obtainium**'s list, from their makers' own projects. On all
  three desktops, open **fonts** from Fontsource, put among the person's own fonts with
  their licence.
- `SourceKind` has `Scoop`, `AppImageHub`, `DebGet`, `Obtainium` and `Fonts`; `Format` has
  `ScoopPackage`, `BrewFormula` and `Font`; `plan::Action` has `PlaceFont`. A Homebrew
  program for Linux goes by `brew:formula/<name>`.
- On a Mac, the apps that are there and carry Sparkle are brought up to date from their
  makers' own feeds (`SourceKind::Sparkle`, `plan::Action::UpdateMacApp`): each download is
  checked against the key the app itself carries before it takes the app's place. A version
  its maker wants the person to choose is `plan::Action::UpgradeMacApp`. A client on a Mac
  calls `install::sparkle::put_back_what_was_cut_off` as it starts.
- For who builds on Fetch: `os::Host` has `is_this_computer`, `install::unattended_update`
  is asked instead of `unattended` for an update made with nobody there, and
  `SourceKind::is_a_kept_list` says which sources are lists of other makers' apps.
