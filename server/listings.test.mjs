// node --test. Every shop and price here is made up.

import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { server } from "./server.mjs";
import { forget } from "./common.mjs";
import { plain } from "./listings.mjs";
import worker from "./worker.mjs";

const KEY = { SHOPIFY_CLIENT_ID: "id", SHOPIFY_CLIENT_SECRET: "hidden" };
const PAGE = "https://listings.example.com/v1/listings?q=Example%20Quest&country=CA&currency=CAD";

const product = (more = {}, offer = {}) => ({
  title: "Example Quest - PS5",
  description: { plain: "Long words nobody asked for" },
  media: [{ type: "image", url: "https://cdn.shopify.com/s/files/a.png?v=1" }],
  variants: [
    {
      price: { amount: 4499, currency: "CAD" },
      list_price: { amount: 5999, currency: "CAD" },
      seller: { name: "Example Games ", domain: "shop.example.com" },
      condition: ["secondhand"],
      url: "https://shop.example.com/p?variant=1&_gsid=a%2Bb",
      availability: { available: true },
      fulfillment: { methods: [{ options: [{ title: "Post", total: { amount: 599, currency: "CAD" } }] }] },
      ...offer,
    },
  ],
  ...more,
});
const found = (products) => Response.json({ jsonrpc: "2.0", id: 1, result: { structuredContent: { products } } });

let sent;
let catalog;
const outside = globalThis.fetch;
beforeEach(() => {
  forget();
  sent = [];
  catalog = () => found([product()]);
  globalThis.fetch = async (url, options) => {
    if (String(url).startsWith("http://127.0.0.1")) return outside(url, options);
    sent.push({ url: String(url), headers: options.headers, body: JSON.parse(options.body) });
    if (String(url).includes("access_token")) return Response.json({ access_token: `token${sent.length}` });
    return catalog();
  };
});
afterEach(() => (globalThis.fetch = outside));

const get = (url = PAGE, env = KEY, headers = {}) => worker.fetch(new Request(url, { headers }), env);

test("a product is passed on with what the app reads, and its link untouched", async () => {
  const answer = await get();
  assert.equal(answer.status, 200);
  assert.equal(answer.headers.get("cache-control"), "no-store");
  assert.deepEqual(await answer.json(), {
    listings: [
      {
        title: "Example Quest - PS5",
        seller: "Example Games",
        price: { amount: 4499, currency: "CAD" },
        usual: { amount: 5999, currency: "CAD" },
        condition: "used",
        link: "https://shop.example.com/p?variant=1&_gsid=a%2Bb",
        picture: "https://cdn.shopify.com/s/files/a.png?v=1&width=360",
        from: "Shopify",
        shipping: [{ name: "Post", amount: 599, currency: "CAD" }],
      },
    ],
  });
});

test("what cannot be sent or bought is left out, and odd products do no harm", () => {
  assert.equal(plain(product({}, { requires_shipping: false })), undefined);
  assert.equal(plain(product({}, { availability: { available: false } })), undefined);
  for (const odd of [undefined, null, {}, { variants: [] }, { variants: [{}] }]) assert.equal(plain(odd), undefined);
  assert.equal(plain(product({ media: undefined }, { fulfillment: undefined })).picture, "");
});

test("the key is asked for once, sent to Shopify alone, and never to the app", async () => {
  const first = await (await get()).text();
  await get(PAGE.replace("Quest", "Other"));
  assert.deepEqual(sent.map((one) => new URL(one.url).host), ["api.shopify.com", "catalog.shopify.com", "catalog.shopify.com"]);
  assert.equal(sent[1].headers.authorization, "Bearer token1");
  assert.equal(sent[1].body.params.arguments.meta["ucp-agent"].profile, "https://listings.example.com/agent.json");
  assert.equal(sent[1].body.params.arguments.catalog.pagination.limit, 40);
  assert.ok(!first.includes("token") && !first.includes("hidden"));
});

test("a token that has run out is replaced, once", async () => {
  let refused = 0;
  catalog = () => (refused++ ? found([]) : new Response("", { status: 401 }));
  assert.equal((await get()).status, 200);
  assert.equal(sent.at(-1).headers.authorization, "Bearer token3");
  forget();
  sent = [];
  catalog = () => new Response("", { status: 401 });
  assert.equal((await get()).status, 503);
  assert.equal(sent.length, 4);
});

test("the same search is answered from memory for five minutes, and no longer", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  await get();
  await get(PAGE.replace("Quest", "QUEST"));
  assert.equal(sent.length, 2);
  await get(PAGE.replace("CA&", "US&"));
  assert.equal(sent.length, 3);
  t.mock.timers.tick(5 * 60 * 1000);
  await get();
  assert.equal(sent.length, 4);
});

test("told to wait, it waits and says how long", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  catalog = () => new Response("", { status: 429, headers: { "retry-after": "20" } });
  const first = await get();
  assert.equal(first.status, 429);
  assert.equal(first.headers.get("retry-after"), "20");
  // Nothing more is asked meanwhile, whoever asks.
  assert.equal((await get(PAGE.replace("Quest", "Other"))).status, 429);
  assert.equal(sent.length, 2);
  t.mock.timers.tick(20_000);
  catalog = () => found([]);
  assert.equal((await get()).status, 200);
});

test("a catalog in trouble is said to be, and is not remembered", async () => {
  for (const trouble of [
    () => new Response("<html>", { status: 502 }),
    () => new Response("<html>"),
    () => Response.json({ error: { message: "secret detail" } }),
    () => Promise.reject(new Error("secret detail")),
  ]) {
    catalog = trouble;
    const answer = await get();
    assert.equal(answer.status, 503);
    assert.ok(!(await answer.text()).includes("secret"));
  }
  catalog = () => found([]);
  assert.equal((await get()).status, 200);
});

test("without a key nothing is asked, unless it is only being tried", async () => {
  assert.equal((await get(PAGE, {})).status, 503);
  assert.equal(sent.length, 0);
  assert.equal((await get(PAGE, { TRY_WITHOUT_KEY: "1" })).status, 200);
  assert.equal(sent[0].headers.authorization, undefined);
  assert.equal(sent[0].body.params.arguments.catalog.pagination.limit, 10);
});

test("only a whole question is passed on", async () => {
  const at = (query) => `https://listings.example.com/v1/listings?${query}`;
  for (const [url, status] of [
    [at("country=CA&currency=CAD"), 400],
    [at("q=%20%00&country=CA&currency=CAD"), 400],
    [at(`q=${"a".repeat(201)}&country=CA&currency=CAD`), 400],
    [at("q=a&country=Canada&currency=CAD"), 400],
    [at("q=a&country=CA&currency=$"), 400],
    ["https://listings.example.com/elsewhere", 404],
  ]) {
    assert.equal((await get(url)).status, status, url);
  }
  assert.equal((await worker.fetch(new Request(PAGE, { method: "POST" }), KEY)).status, 405);
  assert.equal(sent.length, 0);
});

test("one address cannot use up everybody's share", async () => {
  const keys = [];
  const LIMITER = { limit: async ({ key }) => ({ success: keys.push(key) < 2 }) };
  const from = { "cf-connecting-ip": "192.0.2.7" };
  assert.equal((await get(PAGE, { ...KEY, LIMITER }, from)).status, 200);
  assert.equal((await get(PAGE, { ...KEY, LIMITER }, from)).status, 429);
  assert.deepEqual(keys, ["192.0.2.7", "192.0.2.7"]);
});

test("Cloudflare's cache is used where there is one, for no longer", async () => {
  const stored = new Map();
  globalThis.caches = {
    default: { match: async (key) => stored.get(key)?.clone(), put: async (key, value) => void stored.set(key, value) },
  };
  try {
    const waiting = [];
    const ctx = { waitUntil: (promise) => waiting.push(promise) };
    await worker.fetch(new Request(PAGE), KEY, ctx);
    await Promise.all(waiting);
    assert.equal([...stored.values()][0].headers.get("cache-control"), "max-age=300");
    forget();
    assert.equal((await (await get()).json()).listings.length, 1);
    assert.equal(sent.length, 2);
  } finally {
    delete globalThis.caches;
  }
});

test("it says what it is to Shopify", async () => {
  const { ucp } = await (await get("https://listings.example.com/agent.json")).json();
  assert.deepEqual(Object.keys(ucp.capabilities), [
    "dev.ucp.shopping.catalog.search",
    "dev.ucp.shopping.catalog.lookup",
    "dev.shopify.catalog.global",
  ]);
});

test("it runs on a machine of one's own", async () => {
  await new Promise((up) => server.listen(0, "127.0.0.1", up));
  try {
    const at = `http://127.0.0.1:${server.address().port}`;
    process.env.TRY_WITHOUT_KEY = "1";
    const answer = await fetch(`${at}/v1/listings?q=Example&country=CA&currency=CAD`);
    assert.equal(answer.status, 200);
    assert.equal((await answer.json()).listings.length, 1);
    assert.equal((await fetch(`${at}/elsewhere`)).status, 404);
  } finally {
    delete process.env.TRY_WITHOUT_KEY;
    server.close();
    server.closeAllConnections();
  }
});
