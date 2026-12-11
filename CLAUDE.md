# Crumpet Fetch

The engine behind Crumpet Store and any other Crumpet client: no interface code here.
Written the way Crumpet Store is (see its CONTRIBUTING.md): comments say why, in plain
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
- Words a client shows are passed through `l(...)`; Crumpet Store's
  `scripts/i18n.py` gathers them from the three crates. Keep `#[cfg(test)] mod tests;` at the
  bottom of a file: the script stops reading at the first `#[cfg(test)]`.
- A change here reaches Crumpet Store through a new tag. Pushing, tagging and
  releasing need the maintainer's word.
