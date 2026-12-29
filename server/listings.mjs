// Physical copies for sale (games, films, records), from Shopify's Global Catalog. What the
// app does with the answer is in crates/fetch/src/listings.rs.

import { answered, ask, fairly, forgetAlso, rest, Trouble, within } from "./common.mjs";

const CATALOG = "https://catalog.shopify.com/api/ucp/mcp";
const TOKENS = "https://api.shopify.com/auth/access_token";
const VERSION = "2026-08-25";
const EXAMPLE = `https://shopify.dev/ucp/agent-profiles/examples/${VERSION}/valid-with-capabilities.json`;

// Shopify lets a price be kept ten minutes. The app keeps and shows an answer seven, so three
// are left.
export const KEPT = 3 * 60;

// (Searches that come at the same moment each ask for themselves: Cloudflare lets no
// question wait for what another one has sent for.)
let token = { value: "", until: 0 };
let quiet = 0;
let refused = 0;
forgetAlso(() => {
  token = { value: "", until: 0 };
  quiet = refused = 0;
});

// What an app is told apart from the shops not answering: trying again does not help.
const NO_KEY = 501;

// ---- Shopify's Global Catalog ----

// The key was not taken. It is left alone for a minute.
function refusal() {
  refused = Date.now() + 60 * 1000;
  // (It may be allowed more by then, which only a new sign-in shows.)
  token.until = 0;
  return new Trouble(NO_KEY, "The catalog did not take the key.");
}

async function signedIn(env) {
  if (token.until > Date.now()) return token.value;
  const response = await ask(TOKENS, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      client_id: env.SHOPIFY_CLIENT_ID,
      client_secret: env.SHOPIFY_CLIENT_SECRET,
      grant_type: "client_credentials",
    }),
  }, "The catalog");
  // (Nothing of what was said goes on to the app: it may name the key.)
  if ([400, 401, 403].includes(response.status)) throw refusal();
  const value = response.ok ? (await response.json().catch(() => undefined))?.access_token : undefined;
  if (typeof value !== "string" || !value) throw new Trouble(503, "The catalog did not answer.");
  // It lasts an hour.
  token = { value, until: Date.now() + 50 * 60 * 1000 };
  return value;
}

// One product as the app reads it. The link is passed on exactly as it came: its ending says
// which app sent the person, and Shopify's terms want it left alone.
export function plain(product) {
  const offer = product?.variants?.[0];
  if (!offer?.price || offer.requires_shipping === false || offer.availability?.available === false) return undefined;
  const amount = (money) => ({ amount: money.amount, currency: money.currency });
  const conditions = [offer.condition ?? []].flat();
  const pictures = [...(product.media ?? []), ...(offer.media ?? [])];
  const picture = pictures.find((one) => one?.type === "image" && typeof one.url === "string")?.url ?? "";
  const ways = (offer.fulfillment?.methods ?? []).flatMap((method) => method?.options ?? []);
  return {
    title: String(product.title ?? offer.title ?? ""),
    seller: String(offer.seller?.name ?? offer.seller?.domain ?? "").trim(),
    price: amount(offer.price),
    ...(offer.list_price ? { usual: amount(offer.list_price) } : {}),
    // (Often nobody says; then neither does this.)
    condition: conditions.some((one) => ["secondhand", "refurbished", "used"].includes(one))
      ? "used"
      : conditions.includes("new") ? "new" : "",
    link: offer.url ?? product.url ?? "",
    picture: smaller(picture),
    from: "Shopify",
    shipping: ways
      .filter((way) => Number.isInteger(way?.total?.amount))
      .slice(0, 8)
      .map((way) => ({ name: String(way.title ?? ""), ...amount(way.total) })),
  };
}

// (A product that is not what it should be takes none of the others with it.)
function sorted(product) {
  try {
    return plain(product);
  } catch {
    return undefined;
  }
}

// Shopify's picture server makes a picture as small as it is asked for.
function smaller(picture) {
  if (!picture.startsWith("https://cdn.shopify.com/")) return picture;
  const url = new URL(picture);
  url.searchParams.set("width", "360");
  return url.href;
}

async function shopify({ q, country, currency }, env, origin) {
  const keyed = Boolean(env.SHOPIFY_CLIENT_ID && env.SHOPIFY_CLIENT_SECRET);
  if (!keyed && env.TRY_WITHOUT_KEY !== "1") throw new Trouble(NO_KEY, "This server has no key yet.");
  if (keyed && refused > Date.now()) throw new Trouble(NO_KEY, "The catalog did not take the key.");
  if (quiet > Date.now()) throw new Trouble(429, "Too many searches.", Math.ceil((quiet - Date.now()) / 1000));
  await within(env.TOGETHER, "shopify");
  const body = JSON.stringify({
    jsonrpc: "2.0",
    id: 1,
    method: "tools/call",
    params: {
      name: "search_catalog",
      arguments: {
        meta: { "ucp-agent": { profile: env.AGENT_PROFILE || (keyed ? `${origin}/agent.json` : EXAMPLE) } },
        catalog: {
          query: q,
          view: "compact",
          filters: { ships_to: { country }, available: true },
          context: { address_country: country, currency },
          // (Ten is the most without a key.)
          pagination: { limit: keyed ? 40 : 10 },
        },
      },
    },
  });
  for (let again = false; ; again = true) {
    const headers = { "content-type": "application/json", accept: "application/json" };
    if (keyed) headers.authorization = `Bearer ${await signedIn(env)}`;
    const response = await ask(CATALOG, { method: "POST", headers, body }, "The catalog");
    if (response.status === 401 && keyed && !again) {
      token.until = 0;
      continue;
    }
    // (Also a key that may sign in and not search.)
    if (response.status === 401 || response.status === 403) throw refusal();
    if (response.status === 429) {
      const wait = rest(response);
      quiet = Date.now() + wait * 1000;
      throw new Trouble(429, "Too many searches.", wait);
    }
    const answer = response.ok ? await response.json().catch(() => undefined) : undefined;
    const products = answer?.result?.structuredContent?.products;
    if (!Array.isArray(products)) throw new Trouble(503, "The catalog did not answer.");
    return products.map(sorted).filter(Boolean);
  }
}

// ---- what an app may ask ----

function asked(url) {
  const q = (url.searchParams.get("q") ?? "").replace(/[\s\p{Cc}]+/gu, " ").trim();
  const country = url.searchParams.get("country") ?? "";
  const currency = url.searchParams.get("currency") ?? "";
  if (!q || q.length > 200) throw new Trouble(400, "q: what to look for, at most 200 letters.");
  if (!/^[A-Z]{2}$/.test(country)) throw new Trouble(400, "country: two capital letters, as in CA.");
  if (!/^[A-Z]{3}$/.test(currency)) throw new Trouble(400, "currency: three capital letters, as in CAD.");
  return { q, country, currency };
}

// Says to Shopify what this server is: a searcher, which sells and buys nothing.
export const profile = () => {
  const one = (more = {}) => [{ version: VERSION, ...more }];
  const spec = "https://ucp.dev/" + VERSION;
  return {
    ucp: {
      version: VERSION,
      services: {
        "dev.ucp.shopping": one({
          spec: `${spec}/specification/overview`,
          transport: "mcp",
          schema: `${spec}/services/shopping/mcp.openrpc.json`,
        }),
      },
      capabilities: {
        "dev.ucp.shopping.catalog.search": one({
          spec: `${spec}/specification/catalog/search`,
          schema: `${spec}/schemas/shopping/catalog_search.json`,
        }),
        "dev.ucp.shopping.catalog.lookup": one({
          spec: `${spec}/specification/catalog/lookup`,
          schema: `${spec}/schemas/shopping/catalog_lookup.json`,
        }),
        "dev.shopify.catalog.global": one({
          spec: "https://shopify.dev/docs/agents/catalog/global-catalog",
          schema: `https://shopify.dev/ucp/schemas/${VERSION}/shopify_catalog_global.json`,
          extends: ["dev.ucp.shopping.catalog.lookup", "dev.ucp.shopping.catalog.search"],
        }),
      },
      payment_handlers: {},
    },
  };
};

export async function listings(request, url, env, ctx) {
  const wanted = asked(url);
  await fairly(request, env);
  const same = { ...wanted, q: wanted.q.toLowerCase() };
  return answered({ about: "listings", wanted: same, seconds: KEPT, ctx }, async () => ({
    listings: await shopify(wanted, env, url.origin),
  }));
}
