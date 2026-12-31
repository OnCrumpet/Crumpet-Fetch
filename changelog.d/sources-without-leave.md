- Three sources are gone, because their terms do not allow an app that earns money to use
  them. What a person already has from them stays, starts and can be removed.
  - **Xbox Game Pass and cloud games** are no longer listed, and nothing says any more that a
    game is included with Game Pass. The one link left is the website Xbox Cloud Gaming, which
    now opens at Xbox's page of games. Gone: `gamepass`, `source::xcloud::XboxCloud`,
    `merge::Why::ToHave`.
  - **Google Play's pages** are no longer read: no descriptions, pictures, ratings, prices or
    ages (its lists and kinds went in 0.14.0). The well-known apps are still found by name,
    and Google Play has their details and installs them. `source::play::GooglePlay` has
    nothing to be made with any more: `GooglePlay::new` and `in_country` are gone, and so are
    `parental::age_on_google_play` and `standing::Inside::ads`. With an age chosen, Family
    mode shows these apps no longer, as it does others nobody says the age of.
  - **Signing in to Amazon Games** is gone, with the list of what an account owns, installing
    and updating: `source::amazon`, `account::AmazonGame`, `AmazonAccount::owned`,
    `Catalog::set_amazon_owned`, `Format::AmazonGame`, `Action::AmazonGame`,
    `told::Account::Amazon`, `my_games::Places::amazon`, `phone::What::Amazon`, the sign-in
    window's `amazon`, and most of `amazon_account` and `nile`.
  - What earlier versions kept of these places in the cache is deleted when `Catalog::live_for`
    makes a catalog: Google Play's pages and screenshots, and Microsoft's lists for Game Pass.
    A client has nothing to do for it, if it keeps screenshots in the cache's `screenshots`.
- New, for a client to call:
  - `nile::forget_amazon`, at every start: ends a sign-in to Amazon that was kept, and says
    what came of it. Only Amazon's own answer counts as taken off the account. It does
    nothing where nobody was signed in. `install::remove_app` takes Amazon's own parts away
    with the last of its games.
  - `Catalog::set_theirs`, whenever the library changes: gives the games of Amazon's and of
    Xbox's cloud that are in it their pages.
  - `InstalledApp::without_updates` says of which entries nobody looks for a newer version:
    a client leaves them out of the check, offers no choice of updates and does not call
    them up to date. Of a game from Amazon, `source::theirs::NO_MORE_UPDATES` is what to say.
    `InstalledApp::version_to_show` is empty for them.
  - `SourceKind::lists_nothing` says of which kinds that is so. They are not among
    `Catalog::available_sources`.
  - `Favourite::adult`: that an app is for adults stays known of one that is still marked after
    it was removed. `Favourite::of` and `Library::remove` fill it.
- A search at F-Droid no longer lists a well-known app that F-Droid does not have: Netflix's
  page offered it there, and nothing was behind it.
