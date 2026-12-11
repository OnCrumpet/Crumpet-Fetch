<h1>
  <img src="docs/logo.png" width="40" alt="Crumpet Fetch logo: a delivery truck carrying an app tile, coming out of a portal on a grey tile"> Crumpet Fetch
</h1>

The part of [Crumpet](https://github.com/OnCrumpet) that finds software and installs
it: it knows the device it runs on, asks the stores, package managers, developers'
release pages and torrent indexes what they have, decides which file fits, says how
far each source can be trusted, and installs, updates and removes what the person
chose. It has no interface of its own. [Crumpet Store](https://github.com/OnCrumpet/Crumpet-Store)
is one; anyone can write another.

| Crate | What it is |
|---|---|
| `crates/fetch` (`crumpet-fetch`) | **finding**: the device, the sources, which file fits it, what would be done with it, and the library every Crumpet client shares |
| `crates/accounts` (`crumpet-fetch-accounts`) | **accounts**: signing in to other stores, keeping sign-ins in the system's keyring, what is owned, wishlists, the same library on every device |
| `crates/install` (`crumpet-fetch-install`) | **installing**: carrying a plan out, updating and removing, Windows programs on Linux, the system's own updates, the torrent client |
| `crates/cli` (`crumpet-fetch-cli`) | the `crumpet-fetch` command: all of it from a terminal |
| `crates/signin` (`crumpet-fetch-signin`) | the small browser window for signing in to a store on Linux |

Each builds on the ones above it and on nothing below, so a client takes what it needs:
one that only looks things up needs finding alone.

## Using it in a client

Take the crates from a tag of this repository:

```toml
[dependencies]
crumpet-fetch = { git = "https://github.com/OnCrumpet/Crumpet-Fetch", tag = "v0.8.1" }
crumpet-fetch-accounts = { git = "https://github.com/OnCrumpet/Crumpet-Fetch", tag = "v0.8.1" }
crumpet-fetch-install = { git = "https://github.com/OnCrumpet/Crumpet-Fetch", tag = "v0.8.1" }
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

## Status, and what building on it means

Early: 0.x, one maintainer, and any release may change an interface
([CHANGELOG.md](CHANGELOG.md) says what did). It is tested on Linux, Windows and
macOS without touching the network, and against the real stores once a day.

Fetch is under the GPL, version 3 only. A program that links it is a combined work, so
it must be offered under terms the GPL allows (in practice: GPL-3.0 itself). The
`crumpet-fetch` command is a separate program and can be run by anything.

A client needs little: a `Platform` (what this device is), a `Catalog` (search, browse,
details, filtered to it) and, to install, `crumpet_fetch_install::install`. The command
in `crates/cli` is the smallest complete client and the one to read first.

## Working on it

```sh
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

On Linux the sign-in window needs WebKitGTK's development files
(`libwebkit2gtk-4.1-dev libgtk-3-dev` on Debian or Ubuntu). Recipes are described in
[docs/RECIPES.md](docs/RECIPES.md), run recipes in [docs/RUN-RECIPES.md](docs/RUN-RECIPES.md),
and a source of one's own in [docs/OWN-SOURCES.md](docs/OWN-SOURCES.md). The recipes
themselves are shared in [Crumpet-Fetch-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Recipes) and
[Crumpet-Fetch-Run-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Run-Recipes).

Fetch came out of Crumpet Store (once Bilby) and keeps its history from there. It holds
nothing of any one client: no settings but the sign-ins every client shares. Its demo
catalog (made-up apps, no network) is there for every client's tests and `--demo`.

## Licence

GPL-3.0-only. See [LICENSE](LICENSE).
