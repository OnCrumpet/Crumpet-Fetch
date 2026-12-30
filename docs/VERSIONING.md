# Versioning what is published online

Every copy of Crumpet Market reads lists that are published online, and many copies
never update themselves. A list changed for a new release must not take anything
away from the copies before it. This is how that is made sure, for every list Crumpet
publishes for Crumpet Fetch to read:

- the shared recipes, from
  [Crumpet-Fetch-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Recipes)
  (`crate::recipe`);
- the shared run recipes, from
  [Crumpet-Fetch-Run-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Run-Recipes)
  (`crate::runrecipe`), and beside them the list of the games played through their
  makers' launchers (`launchers.json`, `crate::launchers`; form 2 from its start);
- the tests Crumpet's own testers did, published beside the recipes (`tested.json`,
  `crate::tested`; form 2 from its start). Of these no last good copy is kept test by
  test: one a copy cannot read is left out, and the whole list that last worked stands
  in only where none can be had;
- the apps for a home server, published beside the recipes (`servers.json`,
  `crate::servers`; form 2 from its start). The last good copy is kept app by app, and an
  app the list no longer has goes on running where it is installed: what it needs is
  written down there.

The way they are read is in `crates/fetch/src/published.rs`.

The list of podcasts (`crate::listen::podcasts`) is made by a program from somebody else's
index, once a week, and holds nothing that is for one version and not another. Of the below
only 2 and 4 are for it: its form is in its name (`podcasts-1.gz`) and on its first line, and
a field added at the end of a line is passed by.

## The promise

**Nothing a supported release reads is refused by it.** Every change to a list is
checked, before it is published, with the reading code of every supported release,
built from that release's tag (the recipes repository's `scripts/readers.sh`).

1. **An entry says which versions it is for.** `"fetch": ">=0.11.0"` is matched
   against the version of the Crumpet Fetch reading it. Each part is `>=`, `>`,
   `<=`, `<` or `=` with a version, joined by commas, all holding:
   `">=0.10.0, <0.11.0"`. `"*"`, or no `fetch`, is every version. Several copies of
   one entry (one id) may stand side by side for versions that do not overlap; a
   reader takes the one that fits it (should two fit, the one starting later).
2. **A change of the list's form goes in a new file.** The form a file is in never
   changes while a supported release reads it. Releases before 0.10.2 read
   `index.json` (form 1); from 0.10.2 on, `index-v2.json` (form 2), and `index.json`
   only where `index-v2.json` cannot be had. A form 3 would be `index-v3.json`.
3. **The reader is tolerant** (from 0.10.2):
   - an entry it cannot use is skipped alone, never the whole list;
   - the copy of each entry that last worked is kept (`recipes-kept.json` in the
     cache), and stands in for an entry that comes in a form it cannot use, and for
     the whole list where it cannot be fetched;
   - fields it does not know are passed by, in the list, a recipe and a recipe's
     file. Inside a lookup (`page`, `redirect`, `json`), and anywhere in a run
     recipe, every field changes what is done, so an unknown one makes the entry
     one this copy cannot use: it is skipped alone, and its last good copy stands;
   - a list saying it is in a newer form than the copy reads is not read, and the
     last good copies stand: a new form belongs in a new file.
4. **Only a change of meaning bumps a number.** A field an older copy can pass by
   without doing anything wrong is added as it is. One whose absence would make an
   older copy do the wrong thing (a torrent taken for a program to run) raises the
   entry's `format`. A change to how the list itself is laid out is a new file.

## The support window

The latest two minor versions of Crumpet Fetch, every release of each, and `main`.
Now that is every 0.12, every 0.13 and `main`; once 0.14.0 is out, 0.13.x and 0.14.x. A file
read only by releases that have left the window is frozen: it stays where it is and
is no longer updated. Copies of those releases keep what it last held.

Crumpet Market names the Fetch tag it is built on, so a Market release is in the
window when its Fetch is.

## How the releases before 0.10.2 read a list

Found with their own code (tags v0.10.0 and v0.10.1, which read recipes and run
recipes the same way), and what the recipes repository therefore puts in
`index.json` for them:

| In the list | 0.10.0 and 0.10.1 |
|---|---|
| A field of the list's own they do not know, or its `format` | Passed by: they never look at the list's `format` |
| `recipes` not a list, or no JSON | The whole list is passed by, and the one that came with the release is used |
| An entry that is broken | Skipped alone |
| A recipe in a newer `format` than 2 | Skipped alone |
| A field they do not know on a recipe or a file (`fetch`, `adds_source`) | Passed by |
| A field they do not know inside a lookup, or a new kind of lookup | The recipe is skipped alone |
| A field they do not know in a run recipe (`fetch` too) | The run recipe is skipped alone |
| Two entries with one id | The first they can use, whatever it is for |
| A recipe that worked and now cannot be read | Gone until the list is mended: nothing is kept but what came with the release |

So `index.json` holds, for each id, only the copy for those releases, with no
`fetch`. Copies side by side need `index-v2.json`, which only 0.10.2 on reads.

## Adding a release, or a form

- A new release joins the window in the recipes repository's `scripts/readers.sh`
  (`READERS`) as soon as it is out, the small ones too;
  the oldest minor's releases leave it there. The file only they read is then frozen.
- A new form: a new file name in `recipe::SHARED` (and `runrecipe::SHARED`), the
  newer reader added to `scripts/readers.sh`, and the previous file still put
  together for as long as a release in the window reads it.
- Before a release, the bundled lists (`data/recipes.json`, `data/run-recipes.json`, `data/launchers.json`,
  `data/servers.json`)
  are refreshed from the published newest file.
