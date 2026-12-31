// node --test. Every channel here is made up, and neither Kick nor Twitch is really asked.

import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { forget } from "./common.mjs";
import worker from "./worker.mjs";

const TWITCH = { TWITCH_CLIENT_ID: "id", TWITCH_CLIENT_SECRET: "hidden" };
const KEYS = { ...TWITCH, KICK_CLIENT_ID: "kid", KICK_CLIENT_SECRET: "kept" };
const PAGE = "https://server.example.com/v1/live?igdb=113112&language=de";

const stream = (slug, viewers, language = "en", more = {}) => ({
  broadcaster_user: { id: 1, username: slug.toUpperCase(), profile_picture: "" },
  category: { id: 7, name: "Example Quest", thumbnail: "" },
  channel: { slug },
  has_mature_content: false,
  language_code: language,
  thumbnail: `https://images.kick.com/video_thumbnails/${slug}.webp`,
  title: "Slow run",
  viewer_count: viewers,
  ...more,
});

let sent;
let kick;
let name;
let tokens;
const outside = globalThis.fetch;
beforeEach(() => {
  forget();
  sent = [];
  name = "Example Quest";
  tokens = 0;
  kick = {
    categories: () => [{ id: 7, name: "Example Quest" }, { id: 8, name: "Example Quest II" }],
    livestreams: (query) =>
      query.get("language_code") ? [stream("near", 5, "de-DE")] : [stream("oldest", 1), stream("near", 5, "de-DE"), stream("busiest", 900)],
  };
  globalThis.fetch = async (address, options) => {
    const url = new URL(address);
    sent.push({ url, headers: options.headers, body: options.body });
    if (url.pathname.endsWith("/token")) return Response.json({ access_token: `token${(tokens += 1)}`, expires_in: 5000 });
    if (url.host === "api.kick.com") {
      const said = await kick[url.pathname.replace("/public/v2/", "")](url.searchParams);
      return Array.isArray(said) ? Response.json({ data: said, message: "OK", pagination: { next_cursor: "" } }) : said;
    }
    const data = {
      "/helix/games": () => [{ id: "g1", name, igdb_id: url.searchParams.get("igdb_id") }],
      "/helix/streams": () =>
        url.searchParams.get("language")
          ? []
          : [{ user_id: "1", user_login: "tw", user_name: "Tw", type: "live", title: "", viewer_count: 40, language: "en", thumbnail_url: "" }],
      "/helix/channels": () => [{ broadcaster_id: "1", content_classification_labels: [] }],
    }[url.pathname]();
    return Response.json({ data });
  };
});
afterEach(() => (globalThis.fetch = outside));

const get = (url = PAGE, env = KEYS) => worker.fetch(new Request(url), env);
const streams = async (...how) => (await (await get(...how)).json()).streams;
const asked = (what) => sent.filter((one) => one.url.host === "api.kick.com" && one.url.pathname.endsWith(what));

test("Kick's streams stand among Twitch's: the person's language first, then the most watched", async () => {
  const all = await streams();
  assert.deepEqual(all.map((one) => `${one.service} ${one.channel}`), ["kick near", "kick busiest", "twitch tw", "kick oldest"]);
  assert.deepEqual(all[0], {
    service: "kick",
    channel: "near",
    name: "NEAR",
    title: "Slow run",
    viewers: 5,
    language: "de-DE",
    picture: "https://images.kick.com/video_thumbnails/near.webp",
    labels: [],
  });
  assert.deepEqual(asked("livestreams").map((one) => one.url.search), [
    "?category_id=7&limit=200&language_code=de",
    "?category_id=7&limit=200",
  ]);
  // The key goes to Kick alone, and Twitch's never there.
  for (const one of asked("s")) assert.match(one.headers.authorization, /^Bearer token\d$/);
  const signed = sent.filter((one) => one.url.host === "id.kick.com");
  assert.deepEqual(signed.map((one) => one.body), ["client_id=kid&client_secret=kept&grant_type=client_credentials"]);
  assert.ok(sent.filter((one) => !one.url.host.endsWith("kick.com")).every((one) => !JSON.stringify([one.url, one.body, one.headers]).includes("kept")));
});

test("a game is taken only where exactly one at Kick goes by that very name", async () => {
  const kicks = async () => (await streams()).filter((one) => one.service === "kick").length;
  kick.categories = () => [{ id: 8, name: "Example Quest II" }, { id: 9, name: "Example" }];
  assert.equal(await kicks(), 0);
  assert.equal(asked("livestreams").length, 0);
  forget();
  kick.categories = () => [{ id: 7, name: "Example Quest" }, { id: 9, name: "EXAMPLE: Quest" }];
  assert.equal(await kicks(), 0, "two of that name");
  forget();
  kick.categories = () => [{ id: 7, name: "Example: Quest!" }];
  assert.equal(await kicks(), 3, "written a little differently");
  // A comma would part it in two there.
  forget();
  sent = [];
  name = "Example 40,000: Quest";
  kick.categories = () => [{ id: 7, name }];
  assert.equal(await kicks(), 3);
  assert.equal(asked("categories")[0].url.searchParams.get("name"), "Example 40,000: Quest");
  forget();
  sent = [];
  name = "Go";
  assert.equal(await kicks(), 0, "too short to be asked for");
  assert.equal(asked("categories").length, 0);
});

test("which game a name is is asked for once a day", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  await get();
  t.mock.timers.tick(61 * 1000);
  await get();
  assert.equal(asked("categories").length, 1);
  assert.equal(asked("livestreams").length, 4);
});

test("what is not for everybody, or not said to be, is left out and takes no other's place", async () => {
  kick.livestreams = () => [
    stream("adults", 3, "de", { has_mature_content: true }),
    stream("unsaid", 2, "de", { has_mature_content: undefined }),
    null,
    { title: "no channel" },
  ];
  assert.deepEqual((await streams()).map((one) => one.service), ["twitch"]);

  // However many there are, and however many watch them, Twitch's is still among them.
  forget();
  kick.livestreams = () => Array.from({ length: 60 }, (_, n) => stream(`many${n}`, 1000 + n, "de"));
  const all = await streams();
  assert.equal(all.filter((one) => one.service === "twitch").length, 1);
  assert.deepEqual([all.length, all[0].channel, all[0].labels], [21, "many59", []]);
});

test("a clean stream in another language is found where the near ones are not for everybody", async () => {
  kick.livestreams = (query) =>
    query.get("language_code")
      ? Array.from({ length: 12 }, (_, n) => stream(`adults${n}`, 9, "de", { has_mature_content: true }))
      : [stream("clean", 4)];
  assert.deepEqual((await streams()).map((one) => one.channel), ["tw", "clean"]);
});

test("a name Kick will not have leaves other games their streams, and is not asked again soon", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  const well = kick.categories;
  kick.categories = () => new Response("", { status: 400 });
  assert.deepEqual((await streams()).map((one) => one.service), ["twitch"]);
  kick.categories = well;
  t.mock.timers.tick(61 * 1000);
  await get();
  assert.equal(asked("categories").length, 1);
  name = "Example Quest II";
  const other = "https://server.example.com/v1/live?igdb=113113&language=de";
  assert.ok((await streams(other)).some((one) => one.service === "kick"));

  // Nor does a language it does not know; but a question it never has is trouble.
  forget();
  kick.livestreams = (query) => (query.get("language_code") ? new Response("", { status: 422 }) : [stream("busiest", 900)]);
  assert.deepEqual((await streams()).map((one) => one.channel), ["busiest", "tw"]);
  kick.livestreams = () => new Response("", { status: 400 });
  t.mock.timers.tick(61 * 1000);
  assert.deepEqual((await streams()).map((one) => one.channel), ["tw"]);
  sent = [];
  await get(PAGE.replace("language=de", "language=fr"));
  assert.equal(asked("s").length, 0, "left alone for a minute");
});

test("Kick's token that has run out is replaced, once", async () => {
  const well = kick.categories;
  kick.categories = (query) => (tokens < 3 ? new Response("", { status: 401 }) : well(query));
  assert.ok((await streams()).some((one) => one.service === "kick"));
  // (One of the three is Twitch's.)
  assert.equal(tokens, 3);
});

test("a Kick that takes long is not waited for, and left alone for a minute", async (t) => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: 1_000_000 });
  let begun;
  const waiting = new Promise((yes) => (begun = yes));
  kick.categories = () => (begun(), new Promise(() => {}));
  const answer = streams();
  await waiting;
  t.mock.timers.tick(3000);
  assert.deepEqual((await answer).map((one) => one.service), ["twitch"]);
  kick.categories = () => [{ id: 7, name: "Example Quest" }];
  sent = [];
  t.mock.timers.tick(59 * 1000);
  const another = "https://server.example.com/v1/live?igdb=113112&language=fr";
  await get(another);
  assert.equal(asked("categories").length, 0);
  t.mock.timers.tick(61 * 1000);
  assert.ok((await streams(another)).some((one) => one.service === "kick"));
});

test("without Kick's key, or with Kick in trouble, Twitch's are still given", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  const only = async (env) => (await streams(PAGE, env)).map((one) => one.service);
  assert.deepEqual(await only(TWITCH), ["twitch"]);
  assert.ok(sent.every((one) => !one.url.host.endsWith("kick.com")));
  for (const what of ["categories", "livestreams"]) {
    const well = kick[what];
    for (const trouble of [() => new Response("<html>"), () => new Response("", { status: 500 }), () => new Response("", { status: 401 })]) {
      forget();
      kick[what] = trouble;
      assert.deepEqual(await only(KEYS), ["twitch"], what);
    }
    kick[what] = well;
  }
  // Told to wait, it asks Kick nothing until then.
  forget();
  kick.categories = () => new Response("", { status: 429, headers: { "retry-after": "90" } });
  await get();
  sent = [];
  t.mock.timers.tick(61 * 1000);
  assert.deepEqual(await only(KEYS), ["twitch"]);
  assert.equal(asked("categories").length, 0);
});
