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
  checked against the key the app itself carries before it takes the app's place.
