import test from "node:test";
import assert from "node:assert/strict";
import { createMediaSession, type MediaState } from "../src/player/media-session.ts";

function harness() {
  const handlers = new Map<string, (d: any) => void>();
  const positions: any[] = [];
  const calls: string[] = [];
  let made = 0;
  const session: any = {
    metadata: null,
    playbackState: "none",
    setActionHandler: (a: string, fn: any) => {
      if (a === "seekto") throw new Error("unsupported");
      handlers.set(a, fn);
    },
    setPositionState: (p: any) => positions.push(p),
  };
  const media = createMediaSession(
    session,
    (init) => (made++, init as any),
    {
      play: () => calls.push("play"),
      pause: () => calls.push("pause"),
      step: (d) => calls.push(d),
      seek: (ms) => calls.push(`seek ${ms}`),
    },
  );
  return { session, media, handlers, positions, calls, made: () => made };
}

const track: MediaState = {
  id: "a",
  name: "Song",
  artist: "One, Two",
  album: "Album",
  images: [{ url: "https://i.scdn.co/x", width: 300, height: 300 }, { url: "https://i.scdn.co/y" }],
  paused: false,
  position: 61000,
  duration: 180000,
};

test("metadata is built once per track and state follows playback", () => {
  const h = harness();
  h.media.update(track);
  h.media.update({ ...track, paused: true, position: 70000 });
  assert.equal(h.made(), 1);
  assert.deepEqual(h.session.metadata, {
    title: "Song",
    artist: "One, Two",
    album: "Album",
    artwork: [
      { src: "https://i.scdn.co/x", sizes: "300x300", type: "image/jpeg" },
      { src: "https://i.scdn.co/y" },
    ],
  });
  assert.equal(h.session.playbackState, "paused");
  assert.deepEqual(h.positions.at(-1), { duration: 180, position: 70, playbackRate: 1 });
  h.media.update({ ...track, id: "b" });
  assert.equal(h.made(), 2);
});

test("position is clamped to the duration", () => {
  const h = harness();
  h.media.update({ ...track, position: 200000 });
  assert.deepEqual(h.positions.at(-1), { duration: 180, position: 180, playbackRate: 1 });
});

test("clearing resets the session", () => {
  const h = harness();
  h.media.update(track);
  h.media.update(null);
  assert.equal(h.session.metadata, null);
  assert.equal(h.session.playbackState, "none");
  h.media.update(track);
  assert.equal(h.made(), 2);
});

test("actions route to the player and unsupported ones are skipped", () => {
  const h = harness();
  for (const a of ["play", "pause", "nexttrack", "previoustrack"]) h.handlers.get(a)!({ action: a });
  assert.deepEqual(h.calls, ["play", "pause", "next", "previous"]);
  assert.equal(h.handlers.has("seekto"), false);
});

test("missing mediaSession is a no-op", () => {
  const media = createMediaSession(undefined, () => {
    throw new Error("unused");
  }, { play() {}, pause() {}, step() {}, seek() {} });
  media.update(track);
});
