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
  other two; what all three need lives in finding. The player (`crates/listen`) stands
  beside them and uses finding only.
- All three must build for phones, finding without default features (CI checks Android
  and iOS).
- Words a client shows are passed through `l(...)`; Crumpet Market's
  `scripts/i18n.py` gathers them from those crates. Keep `#[cfg(test)] mod tests;` at the
  bottom of a file: the script stops reading at the first `#[cfg(test)]`.
- A change somebody building on Fetch would notice gets a file of its own in
  `changelog.d/` (see its README), not a line in `CHANGELOG.md`: the release joins them.
  `python3 scripts/changelog.py --check` says whether it is in shape.
- A change here reaches Crumpet Market through a new tag. Pushing, tagging and
  releasing need the maintainer's word.

## Review before asking for a merge

- A change to code is read by a Claude that did not write it before the maintainer is asked
  to merge: `/code-review high`, which follows `REVIEW.md` as it is on `main`. Where that file
  asks for two reviewers, start one for security and one for the tests, with the file as
  their list, and then a third that tries to prove their findings wrong. Words, pictures and
  translations alone need none.
- Mend what is Important, and have the mend read again: mends have faults of their own.
- **A new test must be seen to fail.** Run it once with the fault put back, and say so.
- The pull request says what the review found and what was left, except a security problem,
  which goes to the maintainer in private. It also lists what you decided without asking:
  what, why, and how to undo it.
- A fault that got past the review sharpens a line of `REVIEW.md`, or adds one.

## How things are done here

- **Words are checked for legal trouble.** Text on screen, comments, tests, demo data,
  commit messages, changelogs and docs never present a source as a way to get paid
  things free or to get round a shop, and never use pirated release names or groups
  as examples. Torrents and other people's uploads are described for what they are.
  Read new wording for this before committing.
