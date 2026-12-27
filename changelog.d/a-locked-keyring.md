- Signing in to GOG, Epic or Amazon, or giving a key such as Steam's, where the system's
  keyring is locked, as on a computer or a TV that logs in by itself, is no longer lost at its
  end: the key is kept in the private file `secrets.json`, and used from there, until the
  keyring takes it.
- For whoever builds on Fetch: `epic_account::Kept` also says how often the person has signed
  out, so that a session renewed at that moment is not kept.
