# Lists Crumpet Market carries, and whose they are

Crumpet Market carries a few lists other people made, changed to fit it (cut down, tidied,
sorted; see `crates/fetch/data/SOURCES.md`). Their licences ask for this credit.

- **Games whose anti-cheat keeps them off Linux** (`anticheat.json`): from
  [AreWeAntiCheatYet](https://github.com/AreWeAntiCheatYet/AreWeAntiCheatYet),
  cut down to what Crumpet Market uses. Under the MIT licence:

```text
MIT License

Copyright © 2021 Starz0r, Curve

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

- **Websites for adults and gambling sites** (`adult-hosts.txt.gz`,
  `gambling-hosts.txt.gz`): from the "porn" and "gambling" extensions of
  [StevenBlack/hosts](https://github.com/StevenBlack/hosts), which merge lists by
  Sinfonietta (MIT, "Copyright (c) 2016 Sinfonietta"), BigDargon (MIT, "Copyright (c)
  2026 BigDargon", as its licence reads today) and Clefspeare13 (MIT; that repository can no longer be read, so its
  own copyright line could not be copied here), and by
  [Tiuxo](https://github.com/tiuxo/hosts) and
  [brijrajparmar27](https://github.com/brijrajparmar27/host-sources) (Creative
  Commons Attribution 4.0, https://creativecommons.org/licenses/by/4.0/). Changed:
  leading "www." removed, sorted, compressed. StevenBlack/hosts is under the MIT
  licence:

```text
The MIT License (MIT)

Copyright © 2026 Steven Black

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the “Software”), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies
of the Software, and to permit persons to whom the Software is furnished to do
so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

- **Sites known for piracy** (`piracy-hosts.txt.gz`): from
  [The Block List Project](https://github.com/blocklistproject/Lists). The list's own
  header says MIT; the repository it is in is marked with the Unlicense, which asks
  for nothing. The credit is given either way.

- **The most visited websites** (`web-top.txt`): from the Chrome UX Report, by
  Google, licensed under Creative Commons Attribution 4.0
  (https://creativecommons.org/licenses/by/4.0/), through
  [zakird/crux-top-lists](https://github.com/zakird/crux-top-lists). Changed: cut to
  the hosts among the 1,000 most visited, and tidied.

- **Apps that work well on a phone** (`linuxphoneapps.json`): from
  [LinuxPhoneApps.org](https://linuxphoneapps.org), by its contributors, under
  Creative Commons Attribution-ShareAlike 4.0
  (https://creativecommons.org/licenses/by-sa/4.0/). Changed: cut down to the apps it
  rates 4 or 5 of 5, each with its AppStream id, that rating and the names of its packages, which are from Repology.org. The
  file made from it is under the same licence. Credited where Crumpet Market says an
  app works on phones.

- **Trackers in Android apps** (`trackers.json`): from
  [Exodus Privacy](https://exodus-privacy.eu.org)'s list, kept in
  [ETIP](https://etip.exodus-privacy.eu.org), under the Open Database License 1.0
  (https://opendatacommons.org/licenses/odbl/1-0/). Changed: cut down to the trackers
  Exodus Privacy looks for, each with its name, its kinds and how its code is named. The
  file made from it is under the same licence. Credited where trackers are shown. Exodus
  Privacy has nothing to do with Crumpet Market.

- **Apps recommended for privacy** (`privacy-guides.json`): from
  [Privacy Guides](https://www.privacyguides.org), by its contributors, under Creative
  Commons Attribution-ShareAlike 4.0 (https://creativecommons.org/licenses/by-sa/4.0/).
  Changed: only which apps it recommends, with their addresses and ids. The file made from
  it is under the same licence. Privacy Guides does not endorse Crumpet Market.

- **What is known of a service or of a flaw**, where Crumpet Market says so, is asked of
  [Have I Been Pwned](https://haveibeenpwned.com) (CC BY 4.0), [ToS;DR](https://tosdr.org)
  (CC BY-SA 3.0), [2FA Directory](https://2fa.directory) (MIT),
  [JustDeleteMe](https://justdeleteme.xyz) (MIT), [CISA](https://www.cisa.gov) (CC0) and
  [IzzyOnDroid](https://codeberg.org/IzzyOnDroid/rbtlog) (AGPL-3.0), and credited where it
  is shown.

- **How well a game runs on Linux**, where Crumpet Market says so, is asked of
  [ProtonDB](https://www.protondb.com) each time, and credited where it is shown.

- **Trailers** are decoded by OpenH264 Video Codec provided by Cisco Systems, Inc.,
  which Crumpet Market fetches from Cisco when one first plays; Crumpet Market does not carry it.
