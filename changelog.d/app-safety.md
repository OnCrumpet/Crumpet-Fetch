- `meta` also gathers what is known of an app's safety: flaws CISA says attackers use
  (`attacked`), leaks at its service (`breaches`, Have I Been Pwned), how its terms are
  graded (`terms`, ToS;DR), whether an account can have a second step (`two_step`, 2FA
  Directory) and how hard it is to delete (`leaving`, JustDeleteMe), whether IzzyOnDroid
  built the file on offer again (`rebuilt`), and whether Privacy Guides recommends it
  (`recommended`). Lists are fetched whole once a day and searched on the device; ToS;DR
  is asked about a website, and Codeberg (IzzyOnDroid's builds) about an Android app.
- `trackers` finds the trackers in an Android app by Exodus Privacy's list: some of them
  from its manifest before it is fetched, all of them once it is.
- An install keeps what it saw in the file it fetched (`looked`): the trackers in an
  Android app and, on Windows, who signed a program. A Windows program changed after its
  maker signed it is not opened, unless its source's checksum matches.
