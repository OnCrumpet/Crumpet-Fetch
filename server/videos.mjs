// The newest videos of one YouTube channel, and what it has live now. Which channel is a
// game's own, and what the app does with the answer, is in crates/fetch/src/videos.rs.
//
// A channel is listed, never searched: a search costs a hundredth of the day's share, a list
// a ten-thousandth.
//
// [Written from YouTube's reference, https://developers.google.com/youtube/v3/docs, as it was
// on 2026-12-29. It never had an answer from YouTube but that a key is not one: any other takes a key. That a channel's
// list of uploads holds what it has live now is what others report, not what that page says.]

import { answered, ask, fairly, forgetAlso, NO_KEY, sparingly, Trouble, within } from "./common.mjs";

const API = "https://www.googleapis.com/youtube/v3";

// How many seconds an answer is kept. Two questions of the day's 10,000 go into each, so this
// is what decides how many channels a day can be asked for.
export const KEPT = 15 * 60;
// The most videos looked at: the most one question may ask for.
const MOST = 50;
const HOUR = 60 * 60 * 1000;
// How many channels one address may have YouTube asked for in an hour. (One that is in
// memory already counts for nothing.) The day's 10,000 questions are everybody's together.
const AN_HOUR = 60;
// Channels that are not there: a day, and no question of the day's share, as long as it is known.
const MOST_GONE = 5000;
const gone = new Map();

let quiet = 0;
let refused = 0;
forgetAlso(() => {
  quiet = 0;
  refused = 0;
  gone.clear();
});

async function youtube(what, query, env) {
  if (refused > Date.now()) throw refusal();
  if (quiet > Date.now()) throw new Trouble(429, "Too many questions.", Math.ceil((quiet - Date.now()) / 1000));
  const response = await ask(`${API}/${what}?${new URLSearchParams(query)}`, {
    // (In a header, so that no address holds the key.)
    headers: { "x-goog-api-key": env.YOUTUBE_KEY },
  }, "YouTube");
  if (response.status === 404) return undefined;
  const answer = await response.json().catch(() => undefined);
  if (response.status === 429 || (response.status === 403 && usedUp(answer))) {
    // (The day's share comes back at midnight in California. Once an hour is often enough
    // to see whether it has.)
    quiet = Date.now() + HOUR;
    throw new Trouble(429, "Too many questions.", HOUR / 1000);
  }
  if ((response.status === 400 || response.status === 403) && notTaken(answer)) {
    refused = Date.now() + 60 * 1000;
    throw refusal();
  }
  if (!response.ok || !Array.isArray(answer?.items)) throw new Trouble(503, "YouTube did not answer.");
  return answer.items;
}

const usedUp = (answer) =>
  [answer?.error?.errors].flat().some((one) => ["quotaExceeded", "rateLimitExceeded", "dailyLimitExceeded"].includes(one?.reason));

const refusal = () => new Trouble(NO_KEY, "YouTube did not take the key.");

// A key that is not one (asked for real with a made-up key on 2026-12-30), one that may not be
// used for this, and a project YouTube is not switched on for (those two as Google's list of
// reasons has them:
// https://github.com/googleapis/googleapis/blob/master/google/api/error_reason.proto).
const notTaken = (answer) =>
  [answer?.error?.details].flat().some((one) => /^(API_KEY_|SERVICE_DISABLED$)/.test(one?.reason ?? "")) ||
  [answer?.error?.errors].flat().some((one) => one?.reason === "accessNotConfigured");

// "PT1H2M3S" in seconds; nothing for what is still going on.
export function seconds(duration) {
  const parts = /^P(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?$/.exec(duration ?? "");
  if (!parts) return undefined;
  const [days, hours, minutes, rest] = parts.slice(1).map((part) => Number(part ?? 0));
  return ((days * 24 + hours) * 60 + minutes) * 60 + rest || undefined;
}

async function newest(channel, env) {
  if (!env.YOUTUBE_KEY) throw new Trouble(NO_KEY, "This server has no key yet.");
  // (What a channel has uploaded is a list of its own, named as the channel is but for the
  // second letter.)
  const listed = await youtube("playlistItems", {
    part: "contentDetails",
    playlistId: `UU${channel.slice(2)}`,
    maxResults: String(MOST),
    fields: "items/contentDetails/videoId",
  }, env);
  if (!listed) {
    if (gone.size >= MOST_GONE) gone.delete(gone.keys().next().value);
    gone.set(channel, Date.now() + 24 * HOUR);
    return [];
  }
  const ids = listed.map((one) => one?.contentDetails?.videoId).filter((id) => typeof id === "string" && id);
  if (!ids.length) return [];
  const found = await youtube("videos", {
    part: "snippet,contentDetails,status,liveStreamingDetails",
    id: ids.join(","),
    maxResults: String(MOST),
    fields:
      "items(id,snippet(title,channelTitle,publishedAt,liveBroadcastContent,thumbnails/medium/url)," +
      "contentDetails(duration,contentRating/ytRating),status/privacyStatus,liveStreamingDetails/concurrentViewers)",
  }, env);
  return (found ?? [])
    // For everyone to see, begun, and not for adults only.
    .filter((one) => one?.status?.privacyStatus === "public" && one.snippet)
    .filter((one) => one.snippet.liveBroadcastContent !== "upcoming" && !one.contentDetails?.contentRating?.ytRating)
    .map((one) => {
      const live = one.snippet.liveBroadcastContent === "live";
      return {
        id: String(one.id ?? ""),
        title: String(one.snippet.title ?? ""),
        channel: String(one.snippet.channelTitle ?? ""),
        published: String(one.snippet.publishedAt ?? ""),
        picture: String(one.snippet.thumbnails?.medium?.url ?? ""),
        live,
        seconds: live ? undefined : seconds(one.contentDetails?.duration),
        // (Only while it is live, and only where the channel lets it be seen.)
        viewers: live && one.liveStreamingDetails?.concurrentViewers ? Number(one.liveStreamingDetails.concurrentViewers) || 0 : undefined,
      };
    });
}

export async function videos(request, url, env, ctx) {
  const channel = url.searchParams.get("channel") ?? "";
  if (!/^UC[\w-]{22}$/.test(channel)) {
    throw new Trouble(400, "channel: the channel's id at YouTube, UC and 22 more letters.");
  }
  await fairly(request, env);
  return answered({ about: "videos", wanted: { channel }, seconds: KEPT, ctx }, async () => {
    if (gone.get(channel) > Date.now()) return { videos: [] };
    sparingly("videos", request, AN_HOUR);
    await within(env.YOUTUBE, "all");
    return { videos: await newest(channel, env) };
  });
}
