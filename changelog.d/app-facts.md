- A system package's page has what the distribution's AppStream catalog says of it, read
  from this device: its description and pictures (`about`, `pictures`), what is new in its
  version, who makes it, where to donate, get help or report a problem, and the age it is
  for, which Family mode and the question before what is for adults go by. Of several apps in
  a package it is the one the package is named after, with the highest age of them all. Its
  pictures come from the distribution's own server or GitHub, and from nowhere else. Where there is no catalog (Alpine, Fedora), an
  installed app's own file says it.
- On Debian and Ubuntu, packages are filed under the kinds of app their catalog names. None
  was: its lists are written another way than was read.
- `meta::funding`: where a project on GitHub takes donations, from its `FUNDING.yml`.
- `meta::pageviews`: how many times an app's Wikipedia article was opened last month.
- `alternatives`: apps that can stand in for a well-known one, from switching.software and
  Awesome Privacy, known by its id or by its name and maker. `Catalog::similar` lists them, and `Similar::credits` says who
  recommends them.
- `windows_arm::said_of`: how a program runs on Windows with an Arm processor, from Works on
  Windows on Arm; `platform::windows_on_arm` says whether this is such a computer.
- On a Linux that runs Android apps, the lists behind `Catalog::similar` no longer put forward
  F-Droid's apps, nor those of repositories like it.
