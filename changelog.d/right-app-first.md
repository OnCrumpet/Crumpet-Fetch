- A search puts the app that was typed first: what bears that very name before what more
  people use or what merely holds the word. `rank::named_first` does it.
- Different programs that share a name are no longer offered as one: a game on Steam and
  the program it is called after, a calculator and a console emulator, a server and the
  app that connects to it. Where nothing in two listings settles it they stay apart.
- One app's own entries are one card: a Microsoft Store and a winget listing of the same
  makers, each region, version and packing in winget (newest first), and Linux packages
  named for their window (`slack-desktop`). Firefox and Thunderbird come up once, not once
  per language.
- Apps that have closed, were replaced, are no longer maintained or are far behind their
  makers' version say so in `AppSummary::warning`, and so do Windows programs that can't do
  their job on Linux. The list is `data/cautions.json`, each entry with its source. An
  entry with a warning does not lead a card another source has a current one for
  (`merge::Why::Current` is new).
- 190 more well-known Android apps are found by name on Google Play. The AUR and winget are
  asked for a package of exactly the name typed as well.
- A copy of an app that someone else put up says so and no longer comes first, and on
  Windows and Android the makers' own app comes before their website.
- A part of a word is no longer taken for a website, and a name such as "QEMU" is not set
  right to that of another app.
- From GitHub, a project's own program is offered before its helpers and debug data, and
  its latest release before a test version. Publication dates that are none are left out.
