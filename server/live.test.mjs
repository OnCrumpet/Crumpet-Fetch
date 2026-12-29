// node --test. Every channel here is made up, and Twitch is never really asked.

import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { forget } from "./common.mjs";
import { MOST_GAMES } from "./live.mjs";
import worker from "./worker.mjs";

const KEY = { TWITCH_CLIENT_ID: "id", TWITCH_CLIENT_SECRET: "hidden" };
const PAGE = "https://server.example.com/v1/live?igdb=113112&language=de";

const stream = (number, more = {}) => ({
  id: `s${number}`,
  user_id: `${number}`,
  user_login: `channel_${number}`,
  user_name: `Channel ${number}`,
  game_id: "g113112",
  type: "live",
  title: "First time in the mines",
  viewer_count: 1000 - number,
  language: "de",
  thumbnail_url: `https://static-cdn.jtvnw.net/previews-ttv/live_user_channel_${number}-{width}x{height}.jpg`,
  is_mature: false,
  ...more,
});
const streams = (from, to, more) => Array.from({ length: to - from }, (_, n) => stream(from + n, more));

let sent;
let twitch;
let tokens;
const outside = globalThis.fetch;
beforeEach(() => {
  forget();
  sent = [];
  tokens = () => Response.json({ access_token: `token${sent.length}`, expires_in: 5_000_000, token_type: "bearer" });
  twitch = {
    games: (query) => query.getAll("igdb_id").map((number) => ({ id: `g${number}`, name: "Example Quest", igdb_id: number })),
    streams: (query) => (query.get("language") ? streams(1, 3) : streams(2, 5, { language: "en" })),
    channels: (query) =>
      query.getAll("broadcaster_id").map((id) => ({
        broadcaster_id: id,
        content_classification_labels: id === "2" ? ["Gambling"] : [],
      })),
  };
  globalThis.fetch = async (address, options) => {
    const url = new URL(address);
    sent.push({ url, headers: options.headers, body: options.body });
    if (url.host === "id.twitch.tv") return tokens();
    const said = twitch[url.pathname.replace("/helix/", "")](url.searchParams);
    return Array.isArray(said) ? Response.json({ data: said, pagination: {} }) : said;
  };
});
afterEach(() => (globalThis.fetch = outside));

const get = (url = PAGE, env = KEY, headers = {}) => worker.fetch(new Request(url, { headers }), env);
const asked = (what) => sent.filter((one) => one.url.pathname === `/helix/${what}`);

test("a game's streams are given with what the app reads, the person's language first", async () => {
  const answer = await get();
  assert.equal(answer.status, 200);
  assert.equal(answer.headers.get("cache-control"), "no-store");
  const { streams } = await answer.json();
  assert.deepEqual(streams[0], {
    service: "twitch",
    channel: "channel_1",
    name: "Channel 1",
    title: "First time in the mines",
    viewers: 999,
    language: "de",
    picture: "https://static-cdn.jtvnw.net/previews-ttv/live_user_channel_1-{width}x{height}.jpg",
    labels: [],
  });
  // The second is in both lists, and is given once.
  assert.deepEqual(streams.map((one) => one.channel), ["channel_1", "channel_2", "channel_3", "channel_4"]);
  assert.deepEqual(streams[1].labels, ["Gambling"]);
  assert.deepEqual(asked("streams").map((one) => one.url.search), [
    "?game_id=g113112&first=20&language=de",
    "?game_id=g113112&first=20",
  ]);
});

test("where enough speak the person's language, nobody else is asked for", async () => {
  twitch.streams = () => streams(1, 13);
  assert.equal((await (await get()).json()).streams.length, 12);
  assert.equal(asked("streams").length, 1);
});

test("a channel that Twitch says nothing of goes without labels", async () => {
  twitch.channels = () => [{ broadcaster_id: "1", content_classification_labels: ["MatureGame"] }, null];
  const { streams } = await (await get()).json();
  assert.deepEqual(streams.map((one) => one.labels), [["MatureGame"], undefined, undefined, undefined]);
});

test("a game with two numbers is asked for by both, and one Twitch does not have by none", async () => {
  await get(PAGE.replace("igdb=113112", "igdb=9&igdb=113112&igdb=9"));
  assert.equal(asked("games")[0].url.search, "?igdb_id=113112&igdb_id=9");
  assert.deepEqual(asked("streams")[0].url.searchParams.getAll("game_id"), ["g113112", "g9"]);
  forget();
  sent = [];
  twitch.games = () => [];
  assert.deepEqual(await (await get()).json(), { streams: [] });
  assert.equal(asked("streams").length, 0);
});

test("a game Twitch does not have is looked for again after an hour", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  const { games } = twitch;
  twitch.games = () => [];
  await get();
  t.mock.timers.tick(59 * 60 * 1000);
  await get();
  assert.equal(asked("games").length, 1);
  t.mock.timers.tick(60 * 1000);
  twitch.games = games;
  assert.equal((await (await get()).json()).streams.length, 4);
});

test("a full memory forgets the oldest game, never one it is being asked for", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: Date.now() });
  twitch.games = (query) => query.getAll("igdb_id").filter((number) => number !== "9").map((number) => ({ id: `g${number}`, igdb_id: number }));
  const two = "https://server.example.com/v1/live?igdb=9&igdb=113112&language=de";
  assert.notEqual((await (await get(two)).json()).streams.length, 0);
  for (let at = 0; at < MOST_GAMES - 2; at += 5) {
    const five = Array.from({ length: Math.min(5, MOST_GAMES - 2 - at) }, (_, n) => `igdb=${1_000_000 + at + n}`);
    await get(`https://server.example.com/v1/live?${five.join("&")}&language=de`);
  }
  // Now 113112 is among the oldest, and 9 has to be looked for again.
  t.mock.timers.tick(61 * 60 * 1000);
  sent = [];
  assert.notEqual((await (await get(two)).json()).streams.length, 0);
  assert.deepEqual(asked("games").map((one) => one.url.searchParams.getAll("igdb_id")), [["9"]]);
  // One more than it holds makes the oldest go, which that same question is about too.
  const more = await get("https://server.example.com/v1/live?igdb=9&igdb=113112&igdb=8&language=de");
  assert.notEqual((await more.json()).streams.length, 0);
  assert.deepEqual(asked("streams").at(-1).url.searchParams.getAll("game_id"), ["g113112", "g8"]);
  sent = [];
  await get("https://server.example.com/v1/live?igdb=113112&language=de");
  await get("https://server.example.com/v1/live?igdb=1000400&language=de");
  assert.deepEqual(asked("games").map((one) => one.url.searchParams.getAll("igdb_id")), [["113112"]]);
});

test("nobody streaming it is an answer", async () => {
  twitch.streams = () => [];
  const answer = await get();
  assert.equal(answer.status, 200);
  assert.deepEqual(await answer.json(), { streams: [] });
  assert.equal(asked("channels").length, 0);
});

test("the key is asked for once, sent to Twitch alone, and never to the app", async () => {
  const first = await (await get()).text();
  await get(PAGE.replace("=de", "=fr"));
  assert.deepEqual([...new Set(sent.map((one) => one.url.host))], ["id.twitch.tv", "api.twitch.tv"]);
  assert.equal(sent.filter((one) => one.url.host === "id.twitch.tv").length, 1);
  assert.equal(sent[0].body, "client_id=id&client_secret=hidden&grant_type=client_credentials");
  for (const one of sent.slice(1)) {
    assert.deepEqual(one.headers, { authorization: "Bearer token1", "client-id": "id" });
    assert.ok(!one.url.href.includes("hidden"));
  }
  assert.ok(!first.includes("token") && !first.includes("hidden"));
});

test("a token that has run out is replaced, once", async () => {
  let refused = 0;
  const { games } = twitch;
  twitch.games = (query) => (refused++ ? games(query) : new Response("", { status: 401 }));
  assert.equal((await get()).status, 200);
  assert.equal(sent.at(-1).headers.authorization, "Bearer token3");
  forget();
  sent = [];
  twitch.games = () => new Response("", { status: 401 });
  assert.equal((await get()).status, 503);
  assert.equal(sent.length, 4);
});

test("an answer is kept for a minute, and which game a number is for a day", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  await get();
  const before = sent.length;
  await get();
  assert.equal(sent.length, before);
  t.mock.timers.tick(60 * 1000);
  await get();
  assert.equal(asked("streams").length, 4);
  assert.equal(asked("games").length, 1);
  t.mock.timers.tick(24 * 60 * 60 * 1000);
  await get();
  assert.equal(asked("games").length, 2);
});

test("told to wait, it waits until the second Twitch names", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  twitch.streams = () => new Response("", { status: 429, headers: { "ratelimit-reset": "1020" } });
  const first = await get();
  assert.equal(first.status, 429);
  assert.equal(first.headers.get("retry-after"), "20");
  const before = sent.length;
  assert.equal((await get(PAGE.replace("113112", "7"))).status, 429);
  assert.equal(sent.length, before);
  t.mock.timers.tick(20_000);
  twitch.streams = () => [];
  assert.equal((await get()).status, 200);
});

test("Twitch in trouble is said to be, and is not remembered", async () => {
  const troubles = [
    () => new Response("<html>", { status: 502 }),
    () => new Response("<html>"),
    () => Response.json({ message: "secret detail" }),
    () => {
      throw new Error("secret detail");
    },
  ];
  for (const what of ["games", "streams", "channels"]) {
    const well = twitch[what];
    for (const trouble of troubles) {
      twitch[what] = trouble;
      const answer = await get();
      assert.equal(answer.status, 503, what);
      assert.ok(!(await answer.text()).includes("secret"));
    }
    twitch[what] = well;
  }
  assert.equal((await get()).status, 200);
  forget();
  tokens = () => Response.json({ message: "secret detail" }, { status: 403 });
  const answer = await get();
  assert.equal(answer.status, 503);
  assert.ok(!(await answer.text()).includes("secret"));
});

test("without a key nothing is asked", async () => {
  assert.equal((await get(PAGE, {})).status, 503);
  assert.equal((await get(PAGE, { TWITCH_CLIENT_ID: "id" })).status, 503);
  assert.equal(sent.length, 0);
});

test("only a whole question is passed on", async () => {
  const at = (query) => `https://server.example.com/v1/live?${query}`;
  for (const url of [
    at("language=de"),
    at("igdb=&language=de"),
    at("igdb=hades&language=de"),
    at("igdb=0&language=de"),
    at("igdb=1%26first%3D100&language=de"),
    at("igdb=1&igdb=2&igdb=3&igdb=4&igdb=5&igdb=6&language=de"),
    at("igdb=1"),
    at("igdb=1&language=German"),
    at("igdb=1&language=d%26"),
  ]) {
    assert.equal((await get(url)).status, 400, url);
  }
  assert.equal(sent.length, 0);
});

test("one address cannot use up everybody's share", async () => {
  const LIMITER = { limit: async () => ({ success: false }) };
  assert.equal((await get(PAGE, { ...KEY, LIMITER }, { "cf-connecting-ip": "192.0.2.7" })).status, 429);
  assert.equal(sent.length, 0);
});
