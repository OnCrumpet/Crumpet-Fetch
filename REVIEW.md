# Review instructions

For whoever reviews a change here, a person or a Claude. The working rules are in
CLAUDE.md; this file says what to look for and what counts. It is read from `main`,
so a change to it counts only once it is merged.

## What Important means here

Someone using the app loses something they saved, is told something untrue, cannot
go on, or is less protected than the app says. Also Important: a test that passes
while what it tests is broken. Wording, naming and layout of code are Nits, five at
most in one review.

## Do not report

- What the checks already refuse: layout, lint, missing translations, licences.
- Lock files and generated files.

## How to report

- Show it: the file and line, what someone does, and what then happens. Where you can,
  run it. Say which findings you only read. A stranger's change is read first, and run only
  on a throwaway machine with nothing signed in.
- Then try to prove each finding wrong, and leave out the ones that fall.
- Do not change the code. Whoever wrote the change fixes it, and the fix is read again.
- A security problem goes to the maintainer in private, never into a public comment or a
  pull request.

## Always ask

Questions that find the most faults in apps like this one.

1. **Is it true?** Does every "done", "up to date", "removed" or "nothing found" still
   come out when the step failed, was refused or was never tried?
2. **Is there another way in?** A PIN, an age limit, a question or a safety check holds on
   every road to the same thing.
3. **What if it stops half way?** Power cut, full disk, window closed, connection gone,
   program killed. A settings file that cannot be read is kept, never replaced with
   an empty one. The old copy goes only once the new one works.
4. **What if two happen at once?** A second press, a second window, the other Crumpet app,
   a late answer to an earlier question, an automatic update meanwhile.
5. **Which one is it?** Apps, files and folders are told apart by an id, never only by a
   name, a file name, an address or how a name begins.
6. **What comes from outside?** Text, pictures, lists and pages may be huge, broken or
   hostile. One bad entry must not lose the rest, stop the app or widen what was allowed.
7. **Does it match on words?** Other programs answer in the person's language. Accents,
   Chinese, Japanese and Korean names, and spaces that are not plain spaces turn up.
8. **Does undo undo it all?** Sign out, clear, remove and switch off reach every copy, at
   once, and stay so after a restart. What the person chose is kept by updates too.
9. **Does it hold on the others?** Another system, an older or newer version of it, another
   distribution, a processor of the other kind.
10. **Does it recover?** A failed fetch is tried again later, and a list that changed is
    read again, without starting the app anew.
11. **Can the test fail?** Ask to see it fail with the fault put in. An answer the test
    could not read is a failure. It waits for the thing itself, with a limit, never for
    a fixed time.
12. **Was anything left out?** What the change does not say it tried, and which promise in
    the README or the privacy text it changes.

## In Crumpet Fetch

- **Installing, updating and removing:** the update lands where the program already is, and
  removing takes only what this app put there.
- **System updates:** never leave a computer that cannot start. Other updaters may be
  running. What the person told the package manager to hold stays held. Tried on a real
  machine in the Lab, or said not to be.
- **Joining sources into one app:** what makes these two the same app, other than the name?
- Another program's output is asked for in a fixed language, or read without its words.
- Keys and passwords are in the keyring and nowhere else, unless the person was told.
- No file that won't run on the device is offered, a client is told plainly when an app runs
  through a helper such as Proton or Teacake, and every hidden file has its reason.

## Two reviewers

One for security and one for the tests, when a change touches: `crates/install`,
`crates/accounts`, or in `crates/fetch` `merge.rs`, `library.rs`, `guard.rs`,
`parental.rs`, `safety.rs`, `published.rs`, `runrecipe.rs`, `torrent*.rs`, `indexers`, or
`.github/workflows/` and the scripts they run. Everything
else gets one.
