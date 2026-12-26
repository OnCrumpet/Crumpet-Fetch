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

A store can have up to 64 lists, 64 MB of them together.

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
name alone: people type `apps.example.org`. The lists go beside it there too.

Upload the lists first, then `crumpet-store.json` and its `.sig`. In the moment between,
a store that does not match its signature is read as it was before.

## The first time

Nothing can prove that the first key somebody sees is yours. They are shown its
fingerprint before they add the store, so publish it where they can compare it, such as
on your home page. A link that ends in `#key=` and the fingerprint does it for them: a
store with another key is refused.

## Changing the key

Sign with both for a while: `crumpet-fetch store sign crumpet-store.json old.key new.key`
names the new key beside the old one, and signs with each. Everyone who reads the store
in that time learns the new key, and you can then stop signing with the old one. Whoever
did not read it in that time has to add the store again.

A key you have named once goes on counting for the people who read the store then, for as
long as they have it: leaving it out of a later file does not take it back. If a key got
into somebody else's hands, ask people to remove the store and add it again with your new
one. Name no key you don't keep as safe as the first.

## Answering for yourself: search, reviews, accounts, paid apps

All of the above needs no program on your server. If you run one, the signed file can say
where it answers, in a `live` part. Each address is optional, `https://`, and may be
written beside the file (`api/search`).

Everything a sign-in goes to has to be **on one server**: `device`, `token`, `owned`,
`files`, `reviews`, and the page where people type the code. The same name and the same
port, whichever server the signed file itself is on. Otherwise nobody can sign in to your
store, and `crumpet-fetch store check` says which address it is. (`search` and `ratings`,
and the address a bought file comes from, can be anywhere.)

```json
"live": {
  "search": "api/search",
  "ratings": "api/ratings",
  "reviews": "api/reviews",
  "owned": "api/owned",
  "files": "api/files",
  "sign_in": {
    "device": "api/device",
    "token": "api/token",
    "client_id": "crumpet",
    "scope": ""
  }
}
```

| Address | Asked | Answers |
|---|---|---|
| `search` | `GET ?q=<words>&limit=<number>` | `{ "apps": ["gauge", "kettle"] }`, best first. Only ids that are in your signed lists are shown |
| `ratings` | `GET` | `{ "gauge": { "average": 4.5, "count": 12, "spread": [0, 1, 0, 3, 8] } }`, where `spread` is how many gave one star, two, and so on |
| `reviews` | `GET ?app=<id>&language=<code>`, and `&after=<next>` for the next page | `{ "reviews": [ { "stars": 5, "title": "", "text": "", "author": "", "date": "2026-12-01", "version": "", "language": "en", "link": "" } ], "next": "" }` |
| `reviews` | `POST`, signed in: `{ "app", "stars", "title", "text", "version", "language" }` | `{}`, or `{ "error": "why not, in words" }` |
| `owned` | `GET`, signed in | `{ "apps": ["almanac"], "account": "the name to show" }` |
| `files` | `GET ?app=<id>&version=<version>&file=<name>`, signed in | `{ "url": "https://…" }`, an address that works for a short while |

"Signed in" is an `Authorization: Bearer` header. Answer `401` when a sign-in has run out,
and `403` for an app the person hasn't bought.

**Accounts** use the OAuth device flow ([RFC 8628](https://www.rfc-editor.org/rfc/rfc8628)),
with refresh tokens ([RFC 6749](https://www.rfc-editor.org/rfc/rfc6749#section-6)) if you
hand them out. People type a short code on your own page, on any device, so no password
passes through Crumpet Market and a TV needs no keyboard.

**Paid apps** have two more fields in the list:

```json
{ "id": "almanac", "name": "Garden Almanac", "price": "€4.99", "buy": "https://example.org/buy/almanac", "releases": [ … ] }
```

`price` is shown as you write it. Until somebody has bought the app, its button opens the
`buy` page in their browser; you take the payment there, and Crumpet Market neither asks
for nor sees anything of it. Once `owned` names the app, it is installed like any other,
from the address `files` gives, and it still has to have the `sha256` in your signed list.

A server can be broken into where a signed file can't be changed unnoticed. That is why
none of these answers can add an app or change a download: they can only choose among what
your key has signed.
