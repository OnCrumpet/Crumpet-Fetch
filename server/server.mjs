// The same server on a machine of your own: `node server.mjs`. Needs Node 20 or newer and
// nothing else.
//
//   PORT                   8787 unless you say otherwise
//   HOST                   127.0.0.1: this machine only. 0.0.0.0 for your home network
//   SHOPIFY_CLIENT_ID      your key (see README.md)
//   SHOPIFY_CLIENT_SECRET
//   TWITCH_CLIENT_ID       the same from Twitch
//   TWITCH_CLIENT_SECRET
//   KICK_CLIENT_ID         the same from Kick
//   KICK_CLIENT_SECRET
//   YOUTUBE_KEY            a key from Google
//   AGENT_PROFILE          a public address of agent.json, where this machine has none
//   TRY_WITHOUT_KEY=1      to try it: ten results, and not for everyday use

import { createServer } from "node:http";
import worker from "./worker.mjs";

export const server = createServer(async (incoming, outgoing) => {
  let answer;
  try {
    const url = new URL(incoming.url, `http://${incoming.headers.host ?? "localhost"}`);
    answer = await worker.fetch(new Request(url, { method: incoming.method }), process.env);
  } catch {
    answer = new Response("", { status: 400 });
  }
  outgoing.writeHead(answer.status, Object.fromEntries(answer.headers));
  outgoing.end(Buffer.from(await answer.arrayBuffer()));
});

if (import.meta.main ?? process.argv[1]?.endsWith("server.mjs")) {
  const [host, port] = [process.env.HOST || "127.0.0.1", Number(process.env.PORT) || 8787];
  server.listen(port, host, () => console.log(`Listening on http://${host}:${port}`));
}
