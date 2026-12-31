// Crumpet's server: it asks, for apps built on Crumpet Fetch, what is only given to somebody
// who has a key that must stay secret, and keeps those keys to itself.
//
// It is a Cloudflare Worker, and with server.mjs an ordinary Node program: nothing in it
// needs Cloudflare. It writes nothing down: no questions, no addresses, no answers beyond
// the few minutes each may be kept in memory (which game a number is, a day).

import { said, Trouble } from "./common.mjs";
import { listings, profile } from "./listings.mjs";
import { live } from "./live.mjs";
import { videos } from "./videos.mjs";

// What it can be asked, each in a file of its own: `(request, url, env, ctx) => Response`.
const ASKED = {
  "/v1/listings": listings,
  "/v1/live": live,
  "/v1/videos": videos,
  // (Shopify reads it.)
  "/agent.json": () => said(200, profile(), { "cache-control": "max-age=3600" }),
  "/": () => said(200, { about: "Crumpet's server, for apps built on Crumpet Fetch." }),
};

export default {
  async fetch(request, env = {}, ctx = undefined) {
    const url = new URL(request.url);
    try {
      if (request.method !== "GET") throw new Trouble(405, "Only GET.");
      if (!Object.hasOwn(ASKED, url.pathname)) throw new Trouble(404, "Nothing here.");
      return await ASKED[url.pathname](request, url, env, ctx);
    } catch (trouble) {
      const known = trouble instanceof Trouble;
      const headers = known && trouble.wait ? { "retry-after": String(trouble.wait) } : {};
      return said(known ? trouble.status : 500, { error: known ? trouble.message : "Something went wrong." }, headers);
    }
  },
};
