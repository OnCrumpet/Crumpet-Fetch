# Running a store

Anyone can run a store for Crumpet Market, and nobody has to be asked. It is a few files
on any web server, and people add it by its address. There are three ways:

- **A list of apps** ([OWN-SOURCES.md](OWN-SOURCES.md)): one JSON file. The quickest.
- **A signed store**, described here: the same lists, and a key of yours that signs them.
  Once somebody has added your store, nothing that your key did not sign is read from
  it, even if someone else gets into your server.
- **A Flatpak repository or an F-Droid one**, if you already have it. People add it by
  its `.flatpakrepo` address or its repository address. Nothing of this page is needed.

## The files

```
crumpet-store.json        who the store is, and its lists
crumpet-store.json.sig    your signature over that file
apps.json                 a list of apps, as in OWN-SOURCES.md
```

`crumpet-store.json`:

```json
{
  "format": 1,
  "name": "Workshop",
  "summary": "Tools from the workshop.",
  "homepage": "https://example.org",
  "operator": { "name": "The workshop", "contact": "hello@example.org" },
  "policies": { "privacy": "https://example.org/privacy" },
  "apps": [ { "url": "apps.json" } ]
}
```

`crumpet-fetch store sign` fills in the rest: your public key (`keys`), a number that
goes up with each publishing (`serial`), and the SHA-256 of each list.

Every file in the lists needs its `sha256`. One without is left out, because a signature
over a list says nothing of a file it does not pin down.

## Publishing

```sh
crumpet-fetch store key ~/workshop.key                      # once
crumpet-fetch store sign crumpet-store.json ~/workshop.key  # after every change
crumpet-fetch store check https://apps.example.org/crumpet-store.json
```

Keep the key file off the server, and keep a copy of it somewhere safe. Whoever has it
can publish as your store. If it is lost, people have to remove your store and add it
again.

At `https://apps.example.org/.well-known/crumpet-store.json`, the store is found by its
name alone: people type `apps.example.org`.

Upload the lists first, then `crumpet-store.json` and its `.sig`. In the moment between,
a store that does not match its signature is read as it was before.

## The first time

Nothing can prove that the first key somebody sees is yours. They are shown its
fingerprint before they add the store, so publish it where they can compare it, such as
on your home page. A link that ends in `#key=` and the fingerprint does it for them: a
store with another key is refused.

## Changing the key

Sign with both for a while: `crumpet-fetch store sign crumpet-store.json old.key new.key`
names the new key beside the old one, and signs with each. Everyone who reads the store in that time learns the new key, and you can then stop
signing with the old one. Whoever did not read it in that time has to add the store
again.

## What is not in it

Version 1 is lists of apps that are downloaded as they are. It has no search on your
server, no reviews, no accounts and no payments, and a store cannot ask Crumpet Market to
do anything else.
