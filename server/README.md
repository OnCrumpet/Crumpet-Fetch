# Crumpet's server

Some of what an app shows is only given out to somebody with a key that has to stay secret, and
nothing in an app people download is secret. This small server has those keys and passes
questions on. Apps built on Crumpet Fetch work without it: only what is listed here is missing.

It makes no list of its own and writes nothing down. An answer stays in its memory for a few
minutes. It sees what any website sees of whoever asks: the question and their network address.

| It is asked | For | File |
|---|---|---|
| `GET /v1/listings?q=Example%20Quest&country=CA&currency=CAD` | physical copies for sale: a game on a disc or a cartridge, a film on Blu-ray, an album on vinyl or CD | [`listings.mjs`](listings.mjs), read by [`listings.rs`](../crates/fetch/src/listings.rs) |
| `GET /agent.json` | what this server is, for Shopify, which asks it of everyone who searches | [`listings.mjs`](listings.mjs) |

| Answer | Means |
|---|---|
| 200 | what was asked for, as JSON |
| 400 | the question is not whole; `error` says what is missing |
| 429 | too many questions; `Retry-After` says how many seconds to wait |
| 501 | it has no key for those it would ask, or they did not take it; `error` says which |
| 503 | those it asks did not answer |

## Adding something to ask

A file of its own beside `listings.mjs`, with a function `(request, url, env, ctx) => Response`,
and a line for its address in `ASKED` in [`worker.mjs`](worker.mjs). [`common.mjs`](common.mjs)
has what they share: `fairly` (nobody uses up everybody's share), `within` (everybody together
stays under what a service allows), `answered` (the memory, with
how many seconds an answer may be kept), `ask` and `Trouble`. Then a test file, `*.test.mjs`.

## The key

From Shopify, for `/v1/listings`, free: in the [Dev Dashboard](https://dev.shopify.com/dashboard/) choose
**Agents**, then **New identity**. It gives a client ID and a client secret
([Shopify's own steps](https://shopify.dev/docs/agents/get-started/authentication)). One key
may search five times a second, for everybody who uses the server together.

## On Cloudflare

The free plan is enough to begin with: 100,000 requests a day. In this folder:

```sh
npx wrangler login
npx wrangler secret put SHOPIFY_CLIENT_ID
npx wrangler secret put SHOPIFY_CLIENT_SECRET
npx wrangler deploy
```

The last one prints the server's address. `wrangler.toml` limits each network address to 30
questions a minute, all searches together to 240 at each of Cloudflare's places, and switches Cloudflare's logs off.

## On a machine of your own

Node 20 or newer, and nothing to install:

```sh
SHOPIFY_CLIENT_ID=... SHOPIFY_CLIENT_SECRET=... HOST=0.0.0.0 node server.mjs
```

It listens on port 8787 (`PORT`). Without `HOST` only that machine reaches it. Shopify has to be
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

- A price is kept ten minutes at most: three here, and seven in the app, which then takes it off
  the screen too.
- Titles and pictures are kept a day at most, and a picture is shown only with its own listing.
- Links are opened exactly as they came, with everything at their end.
- No list of one's own is made from the answers, and they are not sold or used to train a model.

## Checking it

`node --test` in this folder. Nobody is really asked anything.
