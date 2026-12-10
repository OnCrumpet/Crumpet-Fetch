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
| `crates/fetch` (`crumpet-fetch`) | the library: the device, the sources, which file fits, installing it, sign-ins |
| `crates/cli` (`crumpet-fetch-cli`) | the `crumpet-fetch` command: the same from a terminal |
| `crates/signin` (`crumpet-fetch-signin`) | the small browser window for signing in to a store on Linux |

## Using it in a client

Take it from a tag of this repository:

```toml
[dependencies]
crumpet-fetch = { git = "https://github.com/OnCrumpet/Crumpet-Fetch", tag = "v0.6.0" }
```

It is not on crates.io yet. Features: `net` (on by default; real HTTP), `torrents`
(its own torrent client) and `keyring` (keeping sign-ins in the system's keyring).
Without `net` it is pure Rust and builds for phones as it is.

## The command

```sh
cargo run -p crumpet-fetch-cli -- search firefox
cargo run -p crumpet-fetch-cli -- --help
```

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

Fetch came out of Crumpet Store (once Bilby) and keeps its history from there. Some of
what it holds is still the Store's own, such as how the Store updates itself; that moves
back to the Store as Fetch is split into layers (finding, installing, accounts).

## Licence

GPL-3.0-only. See [LICENSE](LICENSE).
