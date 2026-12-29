// Who is streaming a game right now on Kick, for live.mjs, which has Twitch's.
//
// Kick knows its games by names and numbers of its own, and by nobody else's. So a game is
// looked for by the name Twitch has for it, and taken only where exactly one of Kick's goes
// by that very name.
//
// [Written from Kick's reference, https://api.kick.com/swagger/doc.yaml, as it was on
// 2026-12-29. It was never run against Kick itself: that takes a key.]

import { ask, forgetAlso, rest, Trouble } from "./common.mjs";

const API = "https://api.kick.com/public/v2";
const TOKENS = "https://id.kick.com/oauth/token";

const DAY = 24 * 60 * 60 * 1000;
const HOUR = 60 * 60 * 1000;
// Kick lists the stream that began first at the top, not the most watched. So this many are
// read, and the most watched of them given: of a game with more, a new one may be missing.
const READ = 200;
const ENOUGH = 12;
// How long all of it may take, and how long Kick is then left alone: Twitch's streams wait
// for it.
const PATIENCE = 3000;
const LEFT_ALONE = 60 * 1000;
const MOST_NAMES = 5000;

let token = { value: "", until: 0 };
let quiet = 0;
const categories = new Map();
forgetAlso(() => {
  token = { value: "", until: 0 };
  quiet = 0;
  categories.clear();
});

async function signedIn(env) {
  if (token.until > Date.now()) return token.value;
  const response = await ask(TOKENS, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      client_id: env.KICK_CLIENT_ID,
      client_secret: env.KICK_CLIENT_SECRET,
      grant_type: "client_credentials",
    }).toString(),
  }, "Kick");
  const said = response.ok ? await response.json().catch(() => ({})) : {};
  if (typeof said?.access_token !== "string" || !said.access_token) {
    throw new Trouble(503, "Kick did not take the key.");
  }
  const lasts = Number(said.expires_in) > 0 ? Number(said.expires_in) * 900 : HOUR;
  token = { value: said.access_token, until: Date.now() + Math.min(lasts, DAY) };
  return token.value;
}

// What Kick answers. A question that it `may` refuse (a name it will not have, a language it
// does not know) then has nothing for an answer; any other it refuses is one we ask wrongly.
async function kick(what, query, env, may = false) {
  for (let again = false; ; again = true) {
    if (quiet > Date.now()) throw new Trouble(429, "Too many questions.", Math.ceil((quiet - Date.now()) / 1000));
    const response = await ask(`${API}/${what}?${new URLSearchParams(query)}`, {
      headers: { authorization: `Bearer ${await signedIn(env)}` },
    }, "Kick");
    if (response.status === 401 && !again) {
      token.until = 0;
      continue;
    }
    if (response.status === 429) {
      const wait = rest(response);
      quiet = Date.now() + wait * 1000;
      throw new Trouble(429, "Too many questions.", wait);
    }
    if (may && [400, 422].includes(response.status)) return [];
    const answer = response.ok ? await response.json().catch(() => undefined) : undefined;
    if (!Array.isArray(answer?.data)) throw new Trouble(503, "Kick did not answer.");
    return answer.data;
  }
}

const plain = (name) => String(name ?? "").normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();

// Kick's own number for the game of that name.
async function known(name, env) {
  const wanted = plain(name);
  const here = categories.get(wanted);
  if (here?.until > Date.now()) return here.id;
  // (A comma parts one name from the next there, so a name with one is asked for in pieces,
  // and the whole looked for in what comes. A piece of under three letters is refused.)
  const pieces = name.split(",").map((piece) => piece.trim()).filter((piece) => piece.length >= 3 && piece.length <= 100);
  const found = pieces.length ? await kick("categories", { name: pieces.join(","), limit: "100" }, env, true) : [];
  const same = found.filter((one) => plain(one?.name) === wanted && Number.isSafeInteger(one.id));
  const id = same.length === 1 ? same[0].id : undefined;
  categories.delete(wanted);
  if (categories.size >= MOST_NAMES) categories.delete(categories.keys().next().value);
  categories.set(wanted, { id, until: Date.now() + (id ? DAY : HOUR) });
  return id;
}

// The streams of the games with these names, as live.mjs gives them. None where Kick is in
// trouble or takes long: it takes nothing from what Twitch says.
export async function onKick(names, language, env) {
  if (!env.KICK_CLIENT_ID || !env.KICK_CLIENT_SECRET || quiet > Date.now()) return [];
  let late;
  const tooLong = new Promise((_, no) => {
    late = setTimeout(() => no(new Trouble(503, "Kick did not answer.")), PATIENCE);
  });
  const asked = streaming(names, language, env);
  // (What comes of it after that is nobody's.)
  asked.catch(() => {});
  try {
    return await Promise.race([asked, tooLong]);
  } catch {
    quiet = Math.max(quiet, Date.now() + LEFT_ALONE);
    return [];
  } finally {
    clearTimeout(late);
  }
}

async function streaming(names, language, env) {
  const ids = [];
  for (const name of new Set(names.map(String))) if (plain(name)) ids.push(await known(name, env));
  const games = [...new Set(ids.filter(Boolean))].map((id) => ["category_id", String(id)]);
  if (!games.length) return [];
  const asked = [...games, ["limit", String(READ)]];
  // Kick has one word for all that is not for everybody. Those are left out here already, and
  // so are those it does not say it of: the app shows none, and they would take the places
  // of others.
  const listed = async (query, may) =>
    (await kick("livestreams", query, env, may)).filter((one) => one?.channel?.slug && one.has_mature_content === false);
  const near = await listed([...asked, ["language_code", language]], true);
  const all = near.length >= ENOUGH ? near : [...near, ...(await listed(asked))];
  const live = new Map();
  for (const one of all) if (!live.has(one.channel.slug)) live.set(one.channel.slug, one);
  return [...live.values()].map((one) => ({
    service: "kick",
    channel: String(one.channel.slug),
    name: String(one.broadcaster_user?.username ?? ""),
    title: String(one.title ?? ""),
    viewers: Number(one.viewer_count) || 0,
    language: String(one.language_code ?? ""),
    picture: String(one.thumbnail ?? ""),
    labels: [],
  }));
}
