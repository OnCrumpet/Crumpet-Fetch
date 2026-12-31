// node --test. What every question to the server has in common.

import assert from "node:assert/strict";
import { test } from "node:test";
import worker from "./worker.mjs";

const get = (path, options) => worker.fetch(new Request(`https://server.example.com${path}`, options));

test("only what is on the list can be asked, and nothing can be sent", async () => {
  assert.equal((await get("/")).status, 200);
  assert.equal((await get("/agent.json")).status, 200);
  for (const path of ["/elsewhere", "/v1", "/constructor", "/__proto__", "/toString"]) {
    assert.equal((await get(path)).status, 404, path);
  }
  assert.equal((await get("/", { method: "POST", body: "{}" })).status, 405);
});

test("what goes wrong inside is not told outside", async () => {
  const answer = await worker.fetch(new Request("https://server.example.com/v1/listings?q=a&country=CA&currency=CAD"), {
    get SHOPIFY_CLIENT_ID() {
      throw new Error("the secret key");
    },
  });
  assert.equal(answer.status, 500);
  assert.deepEqual(await answer.json(), { error: "Something went wrong." });
});
