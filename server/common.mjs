// What every question to this server shares: how it answers, what it keeps for a moment, and
// how it asks others.

// How long others may take to answer.
const PATIENCE = 8000;

export const said = (status, body, headers = {}) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...headers },
  });

// Something the app is told, with how many seconds to wait where that is known.
export class Trouble extends Error {
  constructor(status, message, wait) {
    super(message);
    this.status = status;
    this.wait = wait;
  }
}

// ---- answers, kept in memory (Cloudflare has a cache of its own beside it) ----

const answers = new Map();

async function kept(key) {
  const here = answers.get(key);
  if (here && here.until > Date.now()) return here.body;
  answers.delete(key);
  const found = globalThis.caches?.default && (await caches.default.match(key).catch(() => undefined));
  return found ? found.text() : undefined;
}

function keep(key, body, seconds, ctx) {
  for (const [old, { until }] of answers) if (until <= Date.now() || answers.size >= 200) answers.delete(old);
  answers.set(key, { body, until: Date.now() + seconds * 1000 });
  if (globalThis.caches?.default) {
    const copy = new Response(body, { headers: { "cache-control": `max-age=${seconds}` } });
    ctx?.waitUntil?.(caches.default.put(key, copy).catch(() => {}));
  }
}

// The answer to one question, asked with `make` where it is not in memory. `about` is the
// question's own name and `wanted` all that the answer depends on, and nothing of who asked.
export async function answered({ about, wanted, seconds, ctx }, make) {
  const key = `https://${about}.invalid/v1?${new URLSearchParams(wanted)}`;
  let body = await kept(key);
  if (body === undefined) {
    body = JSON.stringify(await make());
    keep(key, body, seconds, ctx);
  }
  return new Response(body, {
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" },
  });
}

// Whose question it is, as far as it is counted: the address, and of a newer one (IPv6) its
// first half, as each line has all of the other half to itself.
export function whose(request) {
  const from = request.headers.get("cf-connecting-ip") ?? "";
  if (!from.includes(":") || from.includes(".")) return from;
  const [before, after] = from.toLowerCase().split("::").map((part) => part.split(":").filter(Boolean));
  const between = after ? Array(Math.max(0, 8 - before.length - after.length)).fill("0") : [];
  const whole = [...before, ...between, ...(after ?? [])];
  return `${whole.slice(0, 4).map((group) => group.replace(/^0+(?=.)/, "")).join(":")}::/64`;
}

// Nobody may use up everybody's share. (Cloudflare counts, in its memory, by address;
// without it there is one person's own network to serve.)
export async function fairly(request, env) {
  forgetOld();
  const from = whose(request);
  if (from) await within(env.LIMITER, household(from));
}

// All that is asked of one service in everybody's name, together (at each of Cloudflare's
// places, which count for themselves): `within(env.TOGETHER, "x")`.
export async function within(limiter, key) {
  if (limiter && !(await limiter.limit({ key })).success) throw new Trouble(429, "Too many questions.", 60);
}

// Who counts as one: an address, and of the newer kind its first 56 bits, since a home has all
// the addresses behind those to itself and could ask from another one each time. (Some have
// more: `within` holds for them too.)
function household(address) {
  if (!address.includes(":") || address.includes(".")) return address;
  const [front, back = []] = address.split("::").map((half) => half.split(":").filter(Boolean));
  const parts = [...front, ...Array(Math.max(8 - front.length - back.length, 0)).fill("0"), ...back];
  const bits = parts.slice(0, 4).map((part) => parseInt(part, 16));
  bits[3] &= 0xff00;
  return bits.map((part) => part.toString(16)).join(":") + "::";
}

// The same for what is asked of somebody who counts by the day: at most `most` times an hour
// from one address. (Counted in the memory of whichever copy of this server answers, so it
// is a brake and not a wall. It is gone from there with the first question after that hour.)
const HOUR = 60 * 60 * 1000;
export const MOST_ADDRESSES = 20_000;
const counted = new Map();

// (The oldest come first. Where there are too many, those go before their hour is over.)
function forgetOld() {
  for (const [old, { until }] of counted) {
    if (until > Date.now() && counted.size < MOST_ADDRESSES) break;
    counted.delete(old);
  }
}

export function sparingly(about, request, most) {
  const from = whose(request);
  if (!from) return;
  const key = `${about} ${from}`;
  const now = Date.now();
  forgetOld();
  const here = counted.get(key) ?? { times: 0, until: now + HOUR };
  if (here.times >= most) throw new Trouble(429, "Too many questions.", Math.ceil((here.until - now) / 1000));
  here.times += 1;
  counted.set(key, here);
}

// ---- asking others ----

// How many seconds they want to be left alone.
export const rest = (response) => {
  const wait = Number(response.headers.get("retry-after"));
  return Number.isFinite(wait) && wait > 0 ? Math.min(Math.ceil(wait), 600) : 30;
};

export async function ask(url, options, who) {
  try {
    return await fetch(url, { ...options, signal: AbortSignal.timeout(PATIENCE) });
  } catch {
    throw new Trouble(503, `${who} did not answer.`);
  }
}

// ---- for the tests: as though the server had just started ----

export const remembered = () => counted.size;
const afresh = [() => answers.clear(), () => counted.clear()];
export const forgetAlso = (what) => afresh.push(what);
export const forget = () => afresh.forEach((what) => what());
