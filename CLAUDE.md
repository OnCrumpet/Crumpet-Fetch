# Crumpet Fetch

The engine behind Crumpet Market (formerly Crumpet Store) and any other Crumpet client: no interface code here.
Written the way Crumpet Market is (see its CONTRIBUTING.md): comments say why, in plain
words, and call whoever uses a client "the person".

## Check before saying something is done

```sh
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

- Tests run on Linux, Windows and macOS: a test that needs something only one system
  has is marked `#[cfg(target_os = "linux")]` or `#[cfg(unix)]`.
- Three layers, each using only those before it: finding (`crates/fetch`), accounts
  (`crates/accounts`), installing (`crates/install`). Nothing in finding may use the
  other two; what all three need lives in finding.
- All three must build for phones, finding without default features (CI checks Android
  and iOS).
- Words a client shows are passed through `l(...)`; Crumpet Market's
  `scripts/i18n.py` gathers them from the three crates. Keep `#[cfg(test)] mod tests;` at the
  bottom of a file: the script stops reading at the first `#[cfg(test)]`.
- A change somebody building on Fetch would notice gets a file of its own in
  `changelog.d/` (see its README), not a line in `CHANGELOG.md`: the release joins them.
  `python3 scripts/changelog.py --check` says whether it is in shape.
- A change here reaches Crumpet Market through a new tag. Pushing, tagging and
  releasing need the maintainer's word.

## How things are done here

- **Words are checked for legal trouble.** Text on screen, comments, tests, demo data,
  commit messages, changelogs and docs never present a source as a way to get paid
  things free or to get round a shop, and never use pirated release names or groups
  as examples. Torrents and other people's uploads are described for what they are.
  Read new wording for this before committing.
