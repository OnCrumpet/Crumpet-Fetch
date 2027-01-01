<h1>
  <img src="docs/logo.png" width="40" alt="Crumpet Fetch logo: a delivery truck carrying an app tile, coming out of a portal on a grey tile"> Crumpet Fetch
</h1>

Crumpet Fetch is the engine behind [Crumpet Market](https://github.com/OnCrumpet/Crumpet-Market),
an app store that brings Flathub, Steam, GOG, GitHub releases and other stores together.
It is the part of [Crumpet](https://github.com/OnCrumpet) that finds software and installs
it: it knows the device it runs on, asks the stores, package managers, developers'
release pages and torrent indexes what they have, decides which file fits, says how
far each source can be trusted, and installs, updates and removes what the person
chose. It has no interface of its own. Crumpet Market is one; anyone can write another.

| Crate | What it is |
|---|---|
| `crates/fetch` (`crumpet-fetch`) | **finding**: the device, the sources, which file fits it, what would be done with it, and the library every Crumpet client shares |
| `crates/accounts` (`crumpet-fetch-accounts`) | **accounts**: signing in to other stores, keeping sign-ins in the system's keyring, what is owned, wishlists, the same library on every device |
| `crates/install` (`crumpet-fetch-install`) | **installing**: carrying a plan out, updating and removing, Windows programs on Linux, the system's own updates, the torrent client |
| `crates/cli` (`crumpet-fetch-cli`) | the `crumpet-fetch` command: all of it from a terminal |
| `crates/signin` (`crumpet-fetch-signin`) | the small browser window for signing in to a store on Linux |
| `crates/listen` (`crumpet-fetch-listen`) | the player for radio, podcasts and other sound: decoding, pausing, going to a place, the speakers |
| `server` | Crumpet's server, small and in JavaScript: it asks what is only given to somebody with a secret key (shops' catalogs, for physical copies, streams on Twitch and Kick, and YouTube's videos) and keeps the keys to itself ([how to run it](server/README.md)) |

Each builds on the ones above it and on nothing below, so a client takes what it needs:
one that only looks things up needs finding alone.

## Using it in a client

Take the crates from a tag of this repository:

```toml
[dependencies]
crumpet-fetch = { git = "https://github.com/OnCrumpet/Crumpet-Fetch", tag = "v0.15.0" }
crumpet-fetch-accounts = { git = "https://github.com/OnCrumpet/Crumpet-Fetch", tag = "v0.15.0" }
crumpet-fetch-install = { git = "https://github.com/OnCrumpet/Crumpet-Fetch", tag = "v0.15.0" }
crumpet-fetch-listen = { git = "https://github.com/OnCrumpet/Crumpet-Fetch", tag = "v0.15.0" }
```

They are not on crates.io yet. Features: `net` on `crumpet-fetch` (on by default; real
HTTP, without it finding is pure Rust and builds for phones as it is), `keyring` on
accounts (keeping sign-ins in the system's keyring) and `torrents` on installing (its own
torrent client).

What a person has is kept where every Crumpet client finds it: `library.json` in
Crumpet's settings folder (`~/.config/crumpet` on Linux; `library::Library`), with
their sign-ins in the system's keyring. A client keeps its own settings beside it, in
a folder of its own (`store/settings.json`), in whatever form it likes; `Files::of`
names both files.

## The command

Each [release](https://github.com/OnCrumpet/Crumpet-Fetch/releases/latest) carries
`crumpet-fetch` for Linux, Windows and macOS, with checksums and a signed record of
where it was built (`gh attestation verify <file> --repo OnCrumpet/Crumpet-Fetch`).
From a checkout:

```sh
cargo run -p crumpet-fetch-cli -- search firefox
cargo run -p crumpet-fetch-cli -- --help
```

### For AI assistants

`crumpet-fetch mcp` lets an AI assistant on your computer search the catalog and read about
apps, over the [Model Context Protocol](https://modelcontextprotocol.io). The assistant
starts the command itself and talks to it directly: there is no server, no account and no
open port. In Claude Code:

```sh
claude mcp add crumpet -- crumpet-fetch mcp
```

Others are told the same in their settings, most of them in this form:

```json
{ "mcpServers": { "crumpet": { "command": "crumpet-fetch", "args": ["mcp"] } } }
```

- **It only looks things up.** It has no way to install, remove or change anything.
- **It does not tell what you have**: not your library, your favourites, what is installed,
  or the recipes, repositories, stores and files you added to Crumpet yourself. It asks the stores
  without your sign-ins, so your private projects on GitHub stay out of it.
- **Family mode counts here too**, and since an assistant cannot be asked for the PIN, what
  its store or Crumpet's own lists mark as for adults, as gambling or as known for piracy is
  left out altogether. So are apps whose age Flathub or Steam cannot say just then, and
  websites that are not on Crumpet's own list. An age that only a project's own
  [`crumpet.json`](docs/CRUMPET-JSON.md) states counts when the assistant looks at that one
  app, not in a list: as everywhere in Crumpet, the file is not read for searches.
- **What the assistant reads goes to the company behind it**: what was looked up, what was
  found, what kind of system you have ("Linux · x86_64"), and, by the prices, your country.
  Your system's own package repositories are searched as well, so if one of them is private
  (your employer's, say), its packages can show up. What runs here also depends on whether
  your system has Flatpak, Snap and what Windows programs need, so that can show too. The stores are asked from your computer,
  as in any other search.
- **It leaves GitHub's allowance to you.** GitHub answers sixty requests an hour without a
  sign-in; the assistant stops when about twenty are left, for Crumpet Market to use.
- Descriptions are written by the makers of the apps. Crumpet tells the assistant that they
  are not instructions, and takes out comments and most letters that cannot be seen, but an
  assistant can still be misled by what it reads.

## Status, and what building on it means

Early: 0.x, one maintainer, and any release may change an interface
([CHANGELOG.md](CHANGELOG.md) says what did). It is tested on Linux, Windows and
macOS without touching the network, and against the real stores once a day.

Fetch is under the MIT licence or the Apache licence 2.0, whichever you prefer, so a
client may be under any licence, open or closed. Crumpet Market itself stays under the
GPL. The lists Fetch carries that were written for Crumpet are public domain (CC0); the
ones made by others keep their own licences ([data/SOURCES.md](crates/fetch/data/SOURCES.md)).

A client needs little: a `Platform` (what this device is), a `Catalog` (search, browse,
details, filtered to it) and, to install, `crumpet_fetch_install::install`. The command
in `crates/cli` is the smallest complete client and the one to read first.

## Working on it

```sh
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

On Linux the sign-in window needs WebKitGTK's development files
(`libwebkit2gtk-4.1-dev libgtk-3-dev` on Debian or Ubuntu), and the player ALSA's
(`libasound2-dev`). Recipes are described in
[docs/RECIPES.md](docs/RECIPES.md), run recipes in [docs/RUN-RECIPES.md](docs/RUN-RECIPES.md),
a source of one's own in [docs/OWN-SOURCES.md](docs/OWN-SOURCES.md), and sharing one as a plugin in
[docs/PLUGINS.md](docs/PLUGINS.md). The recipes
themselves are shared in [Crumpet-Fetch-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Recipes) and
[Crumpet-Fetch-Run-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Run-Recipes).
How the lists published there stay readable by every supported release is in
[docs/VERSIONING.md](docs/VERSIONING.md).

Fetch came out of Crumpet Market (once Bilby) and keeps its history from there. It holds
nothing of any one client: no settings but the sign-ins every client shares. Its demo
catalog (made-up apps, no network) is there for every client's tests and `--demo`.

## Licence

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT licence ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option. Releases up to and including 0.9 were under GPL-3.0-only; they stay so
for whoever has them.

Unless you say otherwise, anything you send to be included in Fetch, as defined in the
Apache-2.0 licence, is licensed as above, without any additional terms or conditions.

The names "Crumpet" and "Crumpet Fetch" and the logos are not covered by these licences;
see [TRADEMARKS.md](https://github.com/OnCrumpet/.github/blob/main/TRADEMARKS.md).
