# Describing your app: `crumpet.json`

Crumpet Market and anything else built on Crumpet Fetch find apps where they already
are. A project on GitHub, GitLab or Codeberg needs nothing for that. If you would like
its page to say more than a repository can, put a file called `crumpet.json` at the top
of the project, or in its `.github/` folder. Nobody has to approve it, and everything in
it is optional.

```json
{
  "format": 1,
  "name": "Gauge",
  "summary": "Reads the workshop's sensors.",
  "description": "A longer description, in Markdown.",
  "icon": "art/icon.png",
  "screenshots": ["docs/main.png", "docs/settings.png"],
  "categories": ["utilities"],
  "min_age": 7,
  "controls": ["remote", "gamepad"],
  "links": {
    "bugs": "https://example.org/gauge/issues",
    "donate": "https://example.org/gauge/donate",
    "help": "https://example.org/gauge/docs"
  },
  "files": {
    "gauge-*.zip": { "os": "linux", "arch": "x86_64" }
  },
  "listings": ["flathub:org.example.Gauge"]
}
```

| Field | What it is |
|---|---|
| `format` | `1`. A file of a later format is not read by a version that does not know it |
| `name` | The app's name as people know it. Used only if it has the project's or its owner's name in it, or they have it in theirs |
| `summary` | One line, up to 200 letters |
| `description` | Shown above the README |
| `icon`, `screenshots` | Paths of PNG, JPEG or WebP pictures in the project, from its top. Up to ten screenshots. Addresses elsewhere are not used: they would tell that server who looks at the page |
| `categories` | The most telling first, at most two. `crumpet-fetch makers` lists the ones there are |
| `min_age` | The youngest age it is for. It can raise an age already known, never lower it. From 18 on, the app is marked as one for adults |
| `controls` | What it can be worked with besides a mouse and keyboard: `remote`, `gamepad`, `touch` |
| `links` | `bugs`, `donate`, `source` and `help`, each at an `https://` address |
| `files` | Which system and processor a release file is for, by its name; `*` stands for anything, such as the version. `os` is `linux`, `windows`, `macos`, `android` or `ios`; `arch` is `x86_64`, `arm64`, `x86`, `armv7`, `riscv64` or `any` |
| `listings` | The same app elsewhere, so that its page offers all of them. Each counts only if that listing names the project as its home page or among its links. Listings in stores people added themselves don't count |

## What it can't do

It describes the app, and that is all. It does not make the app verified or change what
the page says of its safety. `files` fills in only what a file's own name leaves open: a
file named for Windows is not offered on Linux whatever is written here. The better way
is a name that says it, such as `gauge-2.1-linux-x86_64.zip`, which every other store and
person can read too.

It is read when somebody opens the app's page or looks for updates, not for searches: an
app whose files need `files` to be told apart can be found by its page's address, and is
missing from a search until its files' names say it.

## Checking it

```sh
crumpet-fetch makers crumpet.json            # before publishing it
crumpet-fetch makers github:example/gauge    # as everyone sees it
```

It lists whatever would be left out, and why, in the file as it is at that moment. In
Crumpet Market a change shows within an hour or two.
