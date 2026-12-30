// node --test. Every channel and video here is made up, and YouTube is never really asked.

import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { forget, MOST_ADDRESSES, remembered, sparingly, whose } from "./common.mjs";
import { KEPT, seconds } from "./videos.mjs";
import worker from "./worker.mjs";

const CHANNEL = "UCexample-channel_000001";
const PAGE = `https://server.example.com/v1/videos?channel=${CHANNEL}`;
const KEY = { YOUTUBE_KEY: "hidden" };

const video = (id, more = {}) => ({
  id,
  snippet: {
    title: `Video ${id}`,
    channelTitle: "Example Quest",
    publishedAt: "2026-12-20T10:00:00Z",
    liveBroadcastContent: "none",
    thumbnails: { medium: { url: `https://i.ytimg.com/vi/${id}/mqdefault.jpg` } },
    ...more.snippet,
  },
  contentDetails: { duration: "PT2M5S", ...more.contentDetails },
  status: { privacyStatus: "public", ...more.status },
  liveStreamingDetails: more.live,
});

let sent;
let youtube;
const outside = globalThis.fetch;
beforeEach(() => {
  forget();
  sent = [];
  youtube = {
    playlistItems: () => ["a", "b"].map((videoId) => ({ contentDetails: { videoId } })),
    videos: (query) => query.get("id").split(",").map((id) => video(id)),
  };
  globalThis.fetch = async (address, options) => {
    const url = new URL(address);
    sent.push({ url, headers: options.headers });
    const said = youtube[url.pathname.replace("/youtube/v3/", "")](url.searchParams);
    return Array.isArray(said) ? Response.json({ items: said }) : said;
  };
});
afterEach(() => (globalThis.fetch = outside));

const get = (url = PAGE, env = KEY, headers = {}) => worker.fetch(new Request(url, { headers }), env);
const videos = async () => (await (await get()).json()).videos;

test("a channel's newest videos are listed, never searched for", async () => {
  const answer = await get();
  assert.equal(answer.status, 200);
  assert.equal(answer.headers.get("cache-control"), "no-store");
  const { videos } = await answer.json();
  assert.equal(videos.length, 2);
  assert.deepEqual(videos[0], {
    id: "a",
    title: "Video a",
    channel: "Example Quest",
    published: "2026-12-20T10:00:00Z",
    picture: "https://i.ytimg.com/vi/a/mqdefault.jpg",
    live: false,
    seconds: 125,
  });
  assert.deepEqual(sent.map((one) => one.url.pathname), ["/youtube/v3/playlistItems", "/youtube/v3/videos"]);
  assert.equal(sent[0].url.searchParams.get("playlistId"), "UUexample-channel_000001");
  assert.equal(sent[1].url.searchParams.get("id"), "a,b");
  for (const one of sent) {
    assert.equal(one.url.host, "www.googleapis.com");
    assert.deepEqual(one.headers, { "x-goog-api-key": "hidden" });
    assert.ok(!one.url.href.includes("hidden"));
  }
});

test("what is live says so, with how many watch where that may be seen", async () => {
  youtube.videos = () => [
    video("a", { snippet: { liveBroadcastContent: "live" }, contentDetails: { duration: "P0D" }, live: { concurrentViewers: "1204" } }),
    video("b", { snippet: { liveBroadcastContent: "live" }, live: {} }),
    video("c", { live: { concurrentViewers: "5" } }),
  ];
  assert.deepEqual((await videos()).map((one) => [one.live, one.viewers, one.seconds]), [
    [true, 1204, undefined],
    [true, undefined, undefined],
    [false, undefined, 125],
  ]);
});

test("what is not for everyone, or has not begun, is left out", async () => {
  youtube.videos = () => [
    video("adults", { contentDetails: { contentRating: { ytRating: "ytAgeRestricted" } } }),
    video("private", { status: { privacyStatus: "private" } }),
    video("unlisted", { status: { privacyStatus: "unlisted" } }),
    video("unsaid", { status: { privacyStatus: undefined } }),
    video("premiere", { snippet: { liveBroadcastContent: "upcoming" } }),
    null,
    { id: "bare", status: { privacyStatus: "public" } },
    video("fine"),
  ];
  assert.deepEqual((await videos()).map((one) => one.id), ["fine"]);
});

test("a channel with nothing, or that is gone, has no videos", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  youtube.playlistItems = () => [];
  assert.deepEqual(await videos(), []);
  forget();
  youtube.playlistItems = () => Response.json({ error: { errors: [{ reason: "playlistNotFound" }] } }, { status: 404 });
  assert.deepEqual(await videos(), []);
  assert.equal(sent.length, 2);
  // One that is gone is not asked for again that day.
  t.mock.timers.tick(23 * 60 * 60 * 1000);
  assert.deepEqual(await videos(), []);
  assert.equal(sent.length, 2);
  t.mock.timers.tick(60 * 60 * 1000);
  await videos();
  assert.equal(sent.length, 3);
});

test("one address can have so many channels asked for in an hour, and no more", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  const channel = (n) => `https://server.example.com/v1/videos?channel=UC${String(n).padStart(22, "0")}`;
  const from = (n, address) => get(channel(n), KEY, { "cf-connecting-ip": address });
  for (let n = 0; n < 60; n += 1) assert.equal((await from(n, "192.0.2.7")).status, 200);
  const refused = await from(60, "192.0.2.7");
  assert.deepEqual([refused.status, refused.headers.get("retry-after")], [429, "3600"]);
  assert.equal(sent.length, 120);
  // What is in memory is still given, and others are still answered.
  assert.equal((await from(3, "192.0.2.7")).status, 200);
  assert.equal((await from(60, "192.0.2.8")).status, 200);
  t.mock.timers.tick(60 * 60 * 1000);
  assert.equal((await from(61, "192.0.2.7")).status, 200);
});

test("a line of the newer kind has all its addresses counted together, and they are forgotten", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  const by = (address) => whose(new Request("https://server.example.com", { headers: { "cf-connecting-ip": address } }));
  assert.equal(by("2001:db8:0:7::1"), "2001:db8:0:0::");
  assert.equal(by("2001:DB8:0000:0007:a:b:c:d"), "2001:db8:0:0::");
  assert.equal(by("2001:db8::7:1"), "2001:db8:0:0::");
  assert.equal(by("::1"), "0:0:0:0::");
  assert.equal(by("2001:db8:0:1207::1"), "2001:db8:0:1200::");
  assert.equal(by("::ffff:192.0.2.7"), "::ffff:192.0.2.7");
  assert.equal(by("192.0.2.7"), "192.0.2.7");
  assert.equal(whose(new Request("https://server.example.com")), "");

  const ask = (request) => sparingly("videos", request, 60);
  const from = (address) => new Request("https://server.example.com", { headers: { "cf-connecting-ip": address } });
  for (let n = 0; n < 60; n += 1) ask(from(`2001:db8:0:7::${n.toString(16)}`));
  assert.throws(() => ask(from("2001:db8:0:7:ffff::1")), { status: 429 });
  ask(from("2001:db8:0:108::1"));
  assert.equal(remembered(), 2);
  // Whatever is asked for next, once the hour is over.
  t.mock.timers.tick(60 * 60 * 1000);
  await get(PAGE.replace(/channel=.*/, "channel=UC0000000000000000000009"));
  assert.equal(remembered(), 0);
  // And never more than so many at once.
  for (let n = 0; n < MOST_ADDRESSES + 5; n += 1) ask(from(`10.${n >> 16}.${(n >> 8) & 255}.${n & 255}`));
  assert.equal(remembered(), MOST_ADDRESSES);
});

test("told that it asked too much, in whatever words, it leaves YouTube alone for an hour", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  youtube.playlistItems = () => new Response("", { status: 429 });
  const answer = await get();
  assert.deepEqual([answer.status, answer.headers.get("retry-after")], [429, "3600"]);
  t.mock.timers.tick(3599 * 1000);
  assert.equal((await get()).status, 429);
  assert.equal(sent.length, 1);
});

test("an answer is kept for a quarter of an hour", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  await get();
  t.mock.timers.tick((KEPT - 1) * 1000);
  await get();
  assert.equal(sent.length, 2);
  t.mock.timers.tick(1000);
  await get();
  assert.equal(sent.length, 4);
});

test("with the day's share used up, YouTube is left alone for an hour", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  youtube.playlistItems = () => Response.json({ error: { errors: [{ reason: "quotaExceeded" }], message: "secret detail" } }, { status: 403 });
  const answer = await get();
  assert.equal(answer.status, 429);
  assert.equal(answer.headers.get("retry-after"), "3600");
  assert.ok(!(await answer.text()).includes("secret"));
  youtube.playlistItems = () => [];
  t.mock.timers.tick(3599 * 1000);
  assert.equal((await get()).status, 429);
  assert.equal(sent.length, 1);
  t.mock.timers.tick(1000);
  assert.equal((await get()).status, 200);
});

test("YouTube in trouble is said to be, and is not remembered", async () => {
  const troubles = [
    () => new Response("<html>", { status: 502 }),
    () => new Response("<html>"),
    () => Response.json({ message: "secret detail" }),
    () => Response.json({ error: { errors: [{ reason: "forbidden" }], message: "secret detail" } }, { status: 403 }),
    () => {
      throw new Error("secret detail");
    },
  ];
  for (const what of ["playlistItems", "videos"]) {
    const well = youtube[what];
    for (const trouble of troubles) {
      youtube[what] = trouble;
      const answer = await get();
      assert.equal(answer.status, 503, what);
      assert.ok(!(await answer.text()).includes("secret"));
    }
    youtube[what] = well;
  }
  assert.equal((await get()).status, 200);
});

test("a key YouTube does not take is said to be, without a word of it, and left alone for a minute", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  // (The first as YouTube answered a made-up key.)
  const refusals = [
    [400, { errors: [{ reason: "badRequest" }], details: [{ reason: "API_KEY_INVALID" }, { locale: "en-US" }] }],
    [403, { errors: [{ reason: "forbidden" }], details: [{ reason: "API_KEY_SERVICE_BLOCKED" }] }],
    [403, { errors: [{ reason: "accessNotConfigured" }] }],
  ];
  const well = youtube.playlistItems;
  for (const [status, error] of refusals) {
    youtube.playlistItems = () => Response.json({ error: { ...error, message: "hidden is no key" } }, { status });
    sent = [];
    const answer = await get();
    assert.equal(answer.status, 501);
    assert.deepEqual(await answer.json(), { error: "YouTube did not take the key." });
    youtube.playlistItems = well;
    assert.equal((await get()).status, 501);
    assert.equal(sent.length, 1);
    t.mock.timers.tick(60_000);
  }
  // Another bad question says nothing of the key.
  youtube.playlistItems = () => Response.json({ error: { errors: [{ reason: "badRequest" }] } }, { status: 400 });
  assert.equal((await get()).status, 503);
  youtube.playlistItems = well;
  assert.equal((await get()).status, 200);
});

test("without a key, for no channel, or for somebody who asks too much, nothing is asked", async () => {
  assert.equal((await get(PAGE, {})).status, 501);
  for (const channel of ["", "UC", "@example", `${CHANNEL}toolong`, "UUexample-channel_000001", "UCexample%26id=1_000001"]) {
    assert.equal((await get(`https://server.example.com/v1/videos?channel=${channel}`)).status, 400, channel);
  }
  const YOUTUBE = { limit: async () => ({ success: false }) };
  assert.equal((await get(PAGE, { ...KEY, YOUTUBE })).status, 429);
  const LIMITER = { limit: async () => ({ success: false }) };
  assert.equal((await get(PAGE, { ...KEY, LIMITER }, { "cf-connecting-ip": "192.0.2.7" })).status, 429);
  assert.equal(sent.length, 0);
});

test("a length is read as YouTube writes it", () => {
  assert.deepEqual(["PT45S", "PT1H", "PT1H2M3S", "P1DT1S", "P0D", "", undefined, "2:05"].map(seconds), [
    45, 3600, 3723, 86401, undefined, undefined, undefined, undefined,
  ]);
});
