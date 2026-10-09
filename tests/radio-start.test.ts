import test from "node:test";
import assert from "node:assert/strict";
import { beginRadio } from "../src/radio-start.ts";

test("a search quota prevents player activation and Radio generation", async () => {
  const calls: string[] = [];
  const error = { kind: "internal", message: "Spotify quota exceeded for /search; retry in 1408 seconds. This endpoint is paused." };
  await assert.rejects(beginRadio({
    check: async () => { calls.push("check"); throw error; },
    activate: async () => { calls.push("activate"); },
    start: async () => { calls.push("start"); },
  }), value => value === error);
  assert.deepEqual(calls, ["check"]);
});
test("successful availability checks precede activation and generation", async () => {
  const calls: string[] = [];
  await beginRadio({
    check: async () => { calls.push("check"); },
    activate: async () => { calls.push("activate"); },
    start: async () => { calls.push("start"); },
  });
  assert.deepEqual(calls, ["check", "activate", "start"]);
});
test("an activation error cannot start a Radio job", async () => {
  let starts = 0;
  await assert.rejects(beginRadio({
    check: async () => {},
    activate: async () => { throw new Error("Player unavailable"); },
    start: async () => { starts++; },
  }), /Player unavailable/);
  assert.equal(starts, 0);
});
