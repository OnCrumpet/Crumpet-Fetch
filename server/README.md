# Crumpet's server

Some of what an app shows is only given out to somebody with a key that has to stay secret, and
nothing in an app people download is secret. This small server has those keys and passes
questions on. Apps built on Crumpet Fetch work without it: only what is listed here is missing.

It makes no list of its own and writes nothing down. An answer stays in its memory for a few
minutes, and which game a number is for a day. It sees what any website sees of whoever asks: the question and their network address.

| It is asked | For | File |
|---|---|---|
| `GET /v1/listings?q=Example%20Quest&country=CA&currency=CAD` | physical copies for sale: a game on a disc or a cartridge, a film on Blu-ray, an album on vinyl or CD | [`listings.mjs`](listings.mjs), read by [`listings.rs`](../crates/fetch/src/listings.rs) |
| `GET /v1/live?igdb=113112&language=de` | who is streaming a game right now on Twitch, by the game's number at IGDB; `igdb` up to five times | [`live.mjs`](live.mjs), read by [`live.rs`](../crates/fetch/src/live.rs) |
| `GET /agent.json` | what this server is, for Shopify, which asks it of everyone who searches | [`listings.mjs`](listings.mjs) |

| Answer | Means |
|---|---|
| 200 | what was asked for, as JSON |
| 400 | the question is not whole; `error` says what is missing |
| 429 | too many questions; `Retry-After` says how many seconds to wait |
| 503 | those it asks did not answer, or it has no key for them yet |

## Adding something to ask

A file of its own beside `listings.mjs`, with a function `(request, url, env, ctx) => Response`,
and a line for its address in `ASKED` in [`worker.mjs`](worker.mjs). [`common.mjs`](common.mjs)
has what they share: `fairly` (nobody uses up everybody's share), `answered` (the memory, with
how many seconds an answer may be kept), `ask` and `Trouble`. Then a test file, `*.test.mjs`.

## The keys

Each is for one thing to ask. Without it that one answers 503 and the others work.

**From Shopify**, for `/v1/listings`, free: in the [Dev Dashboard](https://dev.shopify.com/dashboard/) choose
**Agents**, then **New identity**. It gives a client ID and a client secret
([Shopify's own steps](https://shopify.dev/docs/agents/get-started/authentication)). One key
may search five times a second, for everybody who uses the server together.

**From Twitch**, for `/v1/live`, free: in the [developer console](https://dev.twitch.tv/console/apps),
with two-factor sign-in on, register an application under a name nobody else has. The address to
return to is never used, as nobody signs in: `http://localhost` does. Where it asks for the client
type, it is confidential. Then **Manage** and **New Secret** give a client ID and a client secret ([Twitch's own steps](https://dev.twitch.tv/docs/authentication/register-app/)).

## On Cloudflare

The free plan is enough to begin with: 100,000 requests a day. In this folder:

```sh
npx wrangler login
npx wrangler secret put SHOPIFY_CLIENT_ID
npx wrangler secret put SHOPIFY_CLIENT_SECRET
npx wrangler secret put TWITCH_CLIENT_ID
npx wrangler secret put TWITCH_CLIENT_SECRET
npx wrangler deploy
```

The last one prints the server's address. `wrangler.toml` limits each network address to 30
questions a minute and switches Cloudflare's logs off.

## On a machine of your own

Node 20 or newer, and nothing to install:

```sh
SHOPIFY_CLIENT_ID=... SHOPIFY_CLIENT_SECRET=... HOST=0.0.0.0 node server.mjs
```

(`TWITCH_CLIENT_ID` and `TWITCH_CLIENT_SECRET` the same way.) It listens on port 8787 (`PORT`). Without `HOST` only that machine reaches it. Shopify has to be
able to read `agent.json`: on a machine the internet cannot reach, put a copy of it on any
website and give its address in `AGENT_PROFILE`.

To try it without a key, `TRY_WITHOUT_KEY=1 node server.mjs`. It then finds ten things at most,
and Shopify asks that nobody uses it this way every day.

Then tell Crumpet Market the address, under Settings, or the command:

```sh
CRUMPET_SERVER=http://127.0.0.1:8787 crumpet-fetch copies game Example Quest
```

## What Shopify asks

From its [API terms](https://www.shopify.com/legal/api-terms) and the
[catalog's documentation](https://shopify.dev/docs/agents/catalog), as they were in December
2026. Whoever changes this server keeps to them:

- A price is kept ten minutes at most: five here and five in the app.
- Titles and pictures are kept a day at most, and a picture is shown only with its own listing.
- Links are opened exactly as they came, with everything at their end.
- No list of one's own is made from the answers, and they are not sold or used to train a model.

## What Twitch asks

From its [developer agreement](https://legal.twitch.com/legal/developer-agreement/), as it was in
December 2026:

- Nothing is kept longer than a day. Here an answer is kept a minute, and which game a number is
  a day; the app keeps nothing on disk.
- Every stream is said to be on Twitch and leads to its page there. Only Twitch's own player
  plays it.
- What it answers is not handed on as data. This server answers Crumpet's own apps and is no
  open door to Twitch for others.
- An app that sells things for others through what Twitch answers needs an agreement of its
  own, and a channel is not used to advertise a product without its owner's leave. **Ask
  Twitch about both before an app that shows this earns money.**

## Checking it

`node --test` in this folder. Nobody is really asked anything.
