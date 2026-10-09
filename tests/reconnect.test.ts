import test from "node:test";
import assert from "node:assert/strict";
import { createErrorSkipper, createWatchdog, delayFor, isDeviceLost, type WatchdogState } from "../src/reconnect.ts";

function harness(results: boolean[], online = () => true) {
  const states: WatchdogState[] = [];
  const timers: { fn: () => void; ms: number; cancelled: boolean }[] = [];
  let calls = 0;
  const dog = createWatchdog({
    connect: async () => {
      if (!results[calls++]) throw new Error("not ready");
    },
    online,
    schedule: (fn, ms) => {
      const t = { fn, ms, cancelled: false };
      timers.push(t);
      return () => (t.cancelled = true);
    },
    onState: (s) => states.push(s),
  });
  return { dog, states, timers, calls: () => calls };
}

test("failed reconnects back off and keep retrying until one succeeds", async () => {
  const h = harness([false, false, false, true]);
  await h.dog.trigger();
  for (let i = 0; i < 3; i++) await h.timers[i].fn();
  assert.deepEqual(h.timers.map((t) => t.ms), [1000, 2000, 5000]);
  assert.equal(h.calls(), 4);
  assert.deepEqual(h.states.at(-1), { kind: "connected" });
  assert.equal(h.dog.pending, false);
});
test("a manual trigger skips the wait and replaces the pending retry", async () => {
  const h = harness([false, true]);
  await h.dog.trigger();
  assert.equal(h.dog.pending, true);
  await h.dog.trigger();
  assert.equal(h.timers[0].cancelled, true);
  assert.deepEqual(h.states.at(-1), { kind: "connected" });
});
test("offline waits for the network instead of retrying", async () => {
  const h = harness([true], () => false);
  await h.dog.trigger();
  assert.equal(h.calls(), 0);
  assert.equal(h.timers.length, 0);
  assert.deepEqual(h.states, [{ kind: "offline" }]);
});
test("backoff holds at one minute", () => {
  assert.equal(delayFor(0), 1000);
  assert.equal(delayFor(40), 60000);
});
test("playback errors skip at most three tracks in a row", () => {
  const skipper = createErrorSkipper();
  assert.deepEqual([1, 2, 3, 4].map(() => skipper.shouldSkip()), [true, true, true, false]);
  skipper.reset();
  assert.equal(skipper.shouldSkip(), true);
});
test("device-lost errors are recognised, others are not", () => {
  assert.ok(isDeviceLost({ kind: "not_found", message: "Spotify returned HTTP 404 for /me/player/play" }));
  assert.ok(isDeviceLost(new Error("Spotify device is not ready. Try reconnecting.")));
  assert.ok(!isDeviceLost({ message: "Spotify returned HTTP 404 for /albums/x" }));
  assert.ok(!isDeviceLost("Spotify rate limited; retry in 30 seconds"));
});
