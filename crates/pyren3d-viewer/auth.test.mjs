// Run with: node --test crates/pyren3d-viewer/auth.test.mjs
// No network: supabase-js is replaced by a fake client.
import test from "node:test";
import assert from "node:assert/strict";
import { backend, normalizeError, forgetStoredSession, useClientForTests } from "./auth.js";

test("a failed fetch is a network error, not an HTTP status", () => {
  const e = normalizeError(new TypeError("Failed to fetch"));
  assert.equal(e.network, true);
  assert.equal(e.status, null);
  const retry = normalizeError({ name: "AuthRetryableFetchError", message: "x", status: 0 });
  assert.equal(retry.network, true);
});

test("an HTTP error keeps its status and code", () => {
  const e = normalizeError({ status: 429, code: "over_email_send_rate_limit", message: "email rate limit exceeded" });
  assert.deepEqual(e, {
    ok: false,
    status: 429,
    code: "over_email_send_rate_limit",
    message: "email rate limit exceeded",
    network: false,
  });
});

test("requestOtp passes the options through unchanged", async () => {
  let seen = null;
  useClientForTests({
    auth: {
      signInWithOtp: async (args) => {
        seen = args;
        return { error: null };
      },
    },
  });
  const options = {
    email: "a@exemple.fr",
    options: { shouldCreateUser: false, emailRedirectTo: "http://localhost:8080/" },
  };
  const reply = JSON.parse(await backend.requestOtp(JSON.stringify(options)));
  assert.equal(reply.ok, true);
  assert.deepEqual(seen, options);
  assert.equal(seen.options.shouldCreateUser, false);
});

test("a refused request comes back as a failure object, never a throw", async () => {
  useClientForTests({
    auth: {
      signInWithOtp: async () => ({
        error: { status: 422, code: "otp_disabled", message: "Signups not allowed for otp" },
      }),
    },
  });
  const reply = JSON.parse(await backend.requestOtp('{"email":"x@y.fr"}'));
  assert.equal(reply.ok, false);
  assert.equal(reply.code, "otp_disabled");
});

test("verifyOtp is used for token_hash links, setSession for fragments", async () => {
  const calls = [];
  const session = { user: { id: "u1", email: "a@exemple.fr" }, expires_at: 1 };
  useClientForTests({
    auth: {
      verifyOtp: async (a) => (calls.push(["verify", a]), { data: { session }, error: null }),
      setSession: async (a) => (calls.push(["set", a]), { data: { session }, error: null }),
    },
  });
  const one = JSON.parse(await backend.completeLink('{"token_hash":"h","type":"email"}'));
  assert.deepEqual(one.data, { uid: "u1", email: "a@exemple.fr", expires_at: 1 });
  await backend.completeLink('{"access_token":"a","refresh_token":"r"}');
  assert.deepEqual(calls, [
    ["verify", { token_hash: "h", type: "email" }],
    ["set", { access_token: "a", refresh_token: "r" }],
  ]);
});

test("sign-out removes the stored session even when the API fails", async () => {
  const store = { "sb-ref-auth-token": "{}", "pyren3d.lastSync": "1" };
  forgetStoredSession(new Proxy(store, {
    ownKeys: () => Reflect.ownKeys(store),
    get: (t, k) => (k === "removeItem" ? (key) => delete t[key] : t[k]),
    getOwnPropertyDescriptor: (t, k) => Reflect.getOwnPropertyDescriptor(t, k),
  }));
  assert.deepEqual(Object.keys(store), ["pyren3d.lastSync"]);
  useClientForTests({ auth: { signOut: async () => ({ error: { message: "Failed to fetch" } }) } });
  assert.equal(JSON.parse(await backend.signOut()).ok, true);
});

test("an upsert refused for an unknown column keeps PGRST204 and the message", async () => {
  // What PostgREST answers before 20261201020000_track_point_times.sql is
  // applied; Rust (`is_missing_point_times_column`) then retries without it.
  const sent = [];
  useClientForTests({
    from: (table) => ({
      upsert: (row) => {
        sent.push({ table, row });
        return {
          select: () => ({
            single: async () => ({
              data: null,
              status: 400,
              error: {
                code: "PGRST204",
                message: "Could not find the 'point_times' column of 'tracks' in the schema cache",
              },
            }),
          }),
        };
      },
    }),
  });
  const reply = JSON.parse(await backend.upsert("tracks", JSON.stringify({ id: "t1", point_times: [[1, null]] })));
  assert.equal(reply.ok, false);
  assert.equal(reply.code, "PGRST204");
  assert.equal(reply.status, 400);
  assert.equal(reply.network, false);
  assert.match(reply.message, /point_times/);
  assert.deepEqual(sent[0].row.point_times, [[1, null]]);
});
