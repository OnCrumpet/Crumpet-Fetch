// Who is streaming a game right now, from Twitch, and from Kick (kick.mjs). What the app does with the answer is in
// crates/fetch/src/live.rs.
//
// [Written from Twitch's reference, https://dev.twitch.tv/docs/api/reference/, as it was on
// 2026-12-29. It was never run against Twitch itself: that takes a key.]

import { answered, ask, fairly, forgetAlso, NO_KEY, Trouble } from "./common.mjs";
import { onKick } from "./kick.mjs";

const API = "https://api.twitch.tv/helix";
const TOKENS = "https://id.twitch.tv/oauth2/token";

// How many seconds an answer is kept: Twitch renews its own list every minute or so.
export const KEPT = 60;
// Which game a number is changes hardly ever; a game Twitch does not have may come to it.
const DAY = 24 * 60 * 60 * 1000;
const HOUR = 60 * 60 * 1000;
// The most streams asked for at a time, and so many are enough in the person's language.
const MOST = 20;
const ENOUGH = 12;
// The most games remembered.
export const MOST_GAMES = 5000;

let token = { value: "", until: 0 };
let quiet = 0;
const games = new Map();
forgetAlso(() => {
  token = { value: "", until: 0 };
  quiet = 0;
  games.clear();
});

async function signedIn(env) {
  if (token.until > Date.now()) return token.value;
  const response = await ask(TOKENS, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      client_id: env.TWITCH_CLIENT_ID,
      client_secret: env.TWITCH_CLIENT_SECRET,
      grant_type: "client_credentials",
    }).toString(),
  }, "Twitch");
  if ([400, 401, 403].includes(response.status)) throw new Trouble(NO_KEY, "Twitch did not take the key.");
  const said = response.ok ? await response.json().catch(() => ({})) : {};
  // (Nothing of what was said goes on to the app: it may name the key.)
  if (typeof said?.access_token !== "string" || !said.access_token) {
    throw new Trouble(503, "Twitch did not answer.");
  }
  // It lasts about two months. A new one a day is no trouble, and less if it lasts less.
  const lasts = Number(said.expires_in) > 0 ? Number(said.expires_in) * 900 : HOUR;
  token = { value: said.access_token, until: Date.now() + Math.min(lasts, DAY) };
  return token.value;
}

// How many seconds until Twitch may be asked again: it says at which second.
const rest = (response) => {
  const wait = Math.ceil(Number(response.headers.get("ratelimit-reset")) - Date.now() / 1000);
  return wait > 0 ? Math.min(wait, 600) : 30;
};

async function twitch(what, query, env) {
  for (let again = false; ; again = true) {
    if (quiet > Date.now()) throw new Trouble(429, "Too many questions.", Math.ceil((quiet - Date.now()) / 1000));
    const response = await ask(`${API}/${what}?${new URLSearchParams(query)}`, {
      headers: { authorization: `Bearer ${await signedIn(env)}`, "client-id": env.TWITCH_CLIENT_ID },
    }, "Twitch");
    if (response.status === 401 && !again) {
      token.until = 0;
      continue;
    }
    if (response.status === 429) {
      const wait = rest(response);
      quiet = Date.now() + wait * 1000;
      throw new Trouble(429, "Too many questions.", wait);
    }
    const answer = response.ok ? await response.json().catch(() => undefined) : undefined;
    if (!Array.isArray(answer?.data)) throw new Trouble(503, "Twitch did not answer.");
    return answer.data;
  }
}

// What Twitch has of the games with these numbers at IGDB: its own number, and the name.
async function known(igdb, env) {
  // (What this question needs is held here too: what is forgotten below to make room may be
  // part of it.)
  const ids = new Map(igdb.map((number) => [number, games.get(number)]));
  const unknown = igdb.filter((number) => !(ids.get(number)?.until > Date.now()));
  if (unknown.length) {
    const found = await twitch("games", unknown.map((number) => ["igdb_id", number]), env);
    for (const number of unknown) {
      const { id, name } = found.find((game) => String(game?.igdb_id) === number) ?? {};
      const game = { id, name, until: Date.now() + (id ? DAY : HOUR) };
      ids.set(number, game);
      games.delete(number);
      if (games.size >= MOST_GAMES) games.delete(games.keys().next().value);
      games.set(number, game);
    }
  }
  return igdb.map((number) => ids.get(number)).filter((game) => game?.id);
}

async function streaming({ igdb, language }, env) {
  if (!env.TWITCH_CLIENT_ID || !env.TWITCH_CLIENT_SECRET) throw new Trouble(NO_KEY, "This server has no key yet.");
  const games = await known(igdb, env);
  if (!games.length) return [];
  const [twitchs, kicks] = await Promise.all([
    onTwitch(games.map((game) => game.id), language, env),
    onKick(games.map((game) => game.name).filter(Boolean), language, env),
  ]);
  if (!kicks.length) return twitchs;
  // One list of both, in the order each has: the person's language first, then the most
  // watched. (The app shows a dozen, and Twitch's are few enough already. Kick's are cut
  // before they are joined, so that however many they are, Twitch's are all in the answer.)
  const near = (one) => (one.language.slice(0, 2).toLowerCase() === language ? 0 : 1);
  const order = (a, b) => near(a) - near(b) || b.viewers - a.viewers;
  return [...twitchs, ...kicks.sort(order).slice(0, MOST)].sort(order);
}

async function onTwitch(ids, language, env) {
  const asked = [...ids.map((id) => ["game_id", id]), ["first", String(MOST)]];
  // Those in the person's language first, then the most watched in any.
  const near = await twitch("streams", [...asked, ["language", language]], env);
  const all = near.length >= ENOUGH ? near : [...near, ...(await twitch("streams", asked, env))];
  // (One in both is there once, at its first place.)
  const live = new Map();
  for (const one of all) if (one?.user_id && one.type === "live") live.set(one.user_id, one);
  if (!live.size) return [];
  // What a channel says is in its streams (gambling, sexual themes...) is not with the
  // streams. One without an answer goes on without `labels`, and the app leaves it out.
  const channels = await twitch("channels", [...live.keys()].map((id) => ["broadcaster_id", id]), env);
  const labels = new Map(channels.map((one) => [one?.broadcaster_id, one?.content_classification_labels]));
  return [...live.values()].map((one) => ({
    service: "twitch",
    channel: String(one.user_login ?? ""),
    name: String(one.user_name ?? ""),
    title: String(one.title ?? ""),
    viewers: Number(one.viewer_count) || 0,
    language: String(one.language ?? ""),
    picture: String(one.thumbnail_url ?? ""),
    labels: labels.get(one.user_id),
  }));
}

function wanted(url) {
  const igdb = [...new Set(url.searchParams.getAll("igdb"))].sort();
  const language = url.searchParams.get("language") ?? "";
  if (igdb.length < 1 || igdb.length > 5 || !igdb.every((number) => /^[1-9]\d{0,11}$/.test(number))) {
    throw new Trouble(400, "igdb: the game's number at IGDB, as in 113112, at most five of them.");
  }
  if (!/^[a-z]{2,3}$/.test(language)) throw new Trouble(400, "language: two small letters, as in de.");
  return { igdb, language };
}

export async function live(request, url, env, ctx) {
  const game = wanted(url);
  await fairly(request, env);
  const same = { igdb: game.igdb.join(","), language: game.language };
  return answered({ about: "live", wanted: same, seconds: KEPT, ctx }, async () => ({
    streams: await streaming(game, env),
  }));
}
