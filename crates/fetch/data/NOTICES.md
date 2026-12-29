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

- **Mods for Balatro** (`balatro-mods.json`): from the
  [Balatro Mod Index](https://github.com/skyline69/balatro-mod-index), cut down to what
  Crumpet Market uses. Under the MIT licence:

```text
MIT License

Copyright (c) 2025 Efe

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

- **What a game is made with, by the names of its files** (`made-rules.ini`): from
  [SteamDB](https://steamdb.info)'s
  [FileDetectionRuleSets](https://github.com/SteamDatabase/FileDetectionRuleSets).
  Unchanged; how Crumpet Fetch reads the rules (`made.rs`) follows SteamDB's own program.

```
MIT License

Copyright (c) 2021 SteamDB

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

- **What is known of games for older consoles and computers** (`game-facts.bin`): from
  [libretro-database](https://github.com/libretro/libretro-database), by the libretro
  project and its contributors, under Creative Commons Attribution-ShareAlike 4.0
  (https://creativecommons.org/licenses/by-sa/4.0/). Changed: cut down to each game's
  name, kind, maker, year and number of players (and, for arcade and ScummVM games, the
  short word its file goes by), with the kinds in fewer words, what several entries
  disagree on left out, and compressed. The file made from it is under the same licence.

- **How well a game runs on Linux**, where Crumpet Market says so, is asked of
  [ProtonDB](https://www.protondb.com) each time, and credited where it is shown.

- **Free-to-play games** listed by [FreeToGame](https://www.freetogame.com) come from its
  list, fetched once a day: "Free for personal and commercial use; attribution to FreeToGame
  required with an active hyperlink" (https://www.freetogame.com/api-doc, read 2026-12-29).
  Each game's page and button lead to its page there. The pictures are shown from there; no
  copy of the list or of a picture is in Crumpet Market.

- **Trailers** are decoded by OpenH264 Video Codec provided by Cisco Systems, Inc.,
  which Crumpet Market fetches from Cisco when one first plays; Crumpet Market does not carry it.
