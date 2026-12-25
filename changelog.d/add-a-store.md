- Other people's stores can be added by their address: `Catalog::look_at_store` works out
  whether it leads to a Flatpak store, a signed Crumpet store, a list of apps or an F-Droid
  repository, and says who runs it, its key and what to know before it is added.
- Apps from added Flatpak stores are found, shown and installed like any others
  (`SourceKind::FlatpakStore`, `Catalog::use_flatpak_stores`), without an administrator's
  password. `install::add_store` and `install::remove_store` tell Flatpak about a store.
  One Flatpak knew before (`Added::was_here`) stays when it is taken out here. What an
  app needs to run comes from Flathub, or its own store where Flathub does not have it.
- `install::uninstall_flatpak` takes the added Flatpak stores as well, and leaves their
  copies where they are (`install::uninstall_from_store` is for those).
  `source::flathub::is_here` says whether a copy is there that is from none of them.
- Stores can sign their lists (`docs/STORES.md`). Once added, nothing the store's own key
  did not sign is read from it, and an older list than the last one is refused. When the
  person takes one out, save the settings, call `Catalog::forget_store`, and
  `store_account::forget` where that says true: another Crumpet app may have it too.
- Lists of apps can say an app's categories, screenshots, age and links.
  `source::own::Added` has a `key`, empty for a list that is not signed.
- `crumpet-fetch store` adds, removes, checks and signs stores.
- A signed store can answer for itself (`live` in its file): a search of its own, ratings
  and reviews, accounts, and apps it sells (`source::live`, `Catalog::added_stores`,
  `accounts::store_account`). What is bought is bought on the store's own page. No such
  answer can add an app or change a download: those come from what the store signed.
- `Catalog::check_update` says "could not check" where a store's list could not be read
  anew, in place of "up to date" (`Source::up_to_date`).
- `Http::ask_form` is `post_form` for sign-ins that answer "not yet" with an error.
