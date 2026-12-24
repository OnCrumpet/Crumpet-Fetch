- Other people's stores can be added by their address: `Catalog::look_at_store` works out
  whether it leads to a Flatpak store, a signed Crumpet store, a list of apps or an F-Droid
  repository, and says who runs it, its key and what to know before it is added.
- Apps from added Flatpak stores are found, shown and installed like any others
  (`SourceKind::FlatpakStore`, `Catalog::use_flatpak_stores`), without an administrator's
  password. `install::add_store` and `install::remove_store` tell Flatpak about a store.
- Stores can sign their lists (`docs/STORES.md`). Once added, nothing the store's own key
  did not sign is read from it, and an older list than the last one is refused.
- Lists of apps can say an app's categories, screenshots, age and links.
  `source::own::Added` has a `key`, empty for a list that is not signed.
- `crumpet-fetch store` adds, removes, checks and signs stores.
- A signed store can answer for itself (`live` in its file): a search of its own, ratings
  and reviews, accounts, and apps it sells (`source::live`, `Catalog::added_stores`,
  `accounts::store_account`). What is bought is bought on the store's own page. No such
  answer can add an app or change a download: those come from what the store signed.
- `Http::ask_form` is `post_form` for sign-ins that answer "not yet" with an error.
