import test from "node:test";
import assert from "node:assert/strict";
import { sleepDue, sleepFrom } from "../src/sleep.ts";

test("end-of-track sleep fires when the track changes", () => {
  const sleep = sleepFrom("track", 0, "a");
  assert.equal(sleepDue(sleep, 0, "a"), false);
  assert.equal(sleepDue(sleep, 0, "b"), true);
  assert.equal(sleepFrom("track", 0, null), null);
});
test("timed sleep fires once the minutes have passed", () => {
  const sleep = sleepFrom("15", 1000, "a");
  assert.equal(sleepDue(sleep, 1000 + 14 * 60000, "b"), false);
  assert.equal(sleepDue(sleep, 1000 + 15 * 60000, "b"), true);
  assert.equal(sleepFrom("off", 0, "a"), null);
});
