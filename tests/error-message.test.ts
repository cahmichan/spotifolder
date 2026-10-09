import test from "node:test";
import assert from "node:assert/strict";
import { errorMessage } from "../src/error-message.ts";

test("native search errors preserve quota and retry details", () => {
  const message = "Spotify quota exceeded for /search; retry in 70106 seconds. This endpoint is paused.";
  assert.equal(errorMessage({ kind: "internal", message }), message);
  assert.equal(errorMessage({ kind: "rate_limited", message: "Spotify rate limited; retry in 30 seconds" }), "Spotify rate limited; retry in 30 seconds");
});
test("JavaScript and string rejections remain readable", () => {
  assert.equal(errorMessage(new Error("Cannot reach Spotify")), "Cannot reach Spotify");
  assert.equal(errorMessage("Sign in to search"), "Sign in to search");
});
test("unknown objects never render object Object or leak arbitrary properties", () => {
  for (const error of [{ token: "private" }, { message: {} }, null, undefined, { message: "" }]) {
    assert.equal(errorMessage(error), "The request failed. See Diagnostics for details.");
  }
});
test("search uses the existing URL redaction and message length limit", () => {
  assert.equal(errorMessage({ message: "Failed https://example.com/?token=private" }), "Failed [URL]");
  assert.equal(errorMessage({ message: "x".repeat(400) }).length, 300);
});
