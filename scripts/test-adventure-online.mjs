// Run the actual HTTP adapter, authorizer, RPC and native simulator with
// disposable credentials and localhost-only services. No project requests.
import assert from "node:assert/strict";
import { randomBytes, randomUUID } from "node:crypto";
import { createServer } from "node:http";
import { once } from "node:events";
import { setTimeout as wait } from "node:timers/promises";
import { withStack } from "./bench-adventure-stack.mjs";
import { SUPABASE_URL } from "../crates/pyren3d-viewer/project.js";

await withStack(async ({ ports, sql, key }) => {
  const http = globalThis.fetch;
  const secret = randomBytes(32).toString("hex");
  const old = process.env.AVENTURE_SECRET;
  process.env.AVENTURE_SECRET = secret;
  const ten = process.argv.includes("--ten");
  const users = Array.from({ length: ten ? 10 : 1 }, () => ({
    email: "chronos-" + randomUUID() + "@example.test",
    password: randomBytes(20).toString("hex"),
  }));
  const request = async (url, params, token) => {
    assert.equal(new URL(url).hostname, "127.0.0.1");
    const response = await http(url, {
      method: "POST",
      redirect: "error",
      headers: {
        apikey: key,
        "content-type": "application/json",
        ...(token ? { authorization: "Bearer " + token } : {}),
      },
      body: JSON.stringify(params),
    });
    assert(response.ok, "Local service returned " + response.status);
    return response.json();
  };
  for (const user of users) await request(ports.auth + "/signup", user);
  sql(`insert into auth.identities(user_id, provider_id, provider, identity_data, created_at, updated_at)
        select id, id::text, 'custom:coros', jsonb_build_object('sub', id::text), now(), now()
        from auth.users;
        insert into adventure_private.config(digest) values(encode(sha256(convert_to('${secret}','UTF8')),'hex'));`);
  async function register(user) {
    const credentials = await request(ports.auth + "/token?grant_type=password", user);
    const owner = credentials.user.id,
      avatar = randomUUID(),
      lineage = randomUUID();
    const token = credentials.access_token;
    const seed = await request(
      ports.rest + "/rpc/adventure_sync",
      {
        p_owner: owner,
        p_adventure: lineage,
        p_write: randomUUID(),
        p_revision: 0,
        p_payload: JSON.stringify({
          avatar: { id: avatar, name: "Joueuse locale" },
          simulation: {},
          runner: {},
          journey: { drops: 99999 },
        }),
      },
      token,
    );
    assert.equal(seed.id, lineage);
    assert.notEqual(seed.id, avatar);
    return { owner, avatar, token };
  }
  const players = [];
  for (const user of users) players.push(await register(user));
  const { owner, avatar, token } = players[0];
  const denied = await http(ports.rest + "/rpc/adventure_verified", {
    method: "POST",
    redirect: "error",
    headers: { authorization: "Bearer " + token, "content-type": "application/json" },
    body: JSON.stringify({ p_owner: owner, p_avatar: avatar, p_write: null }),
  });
  assert.equal(denied.status, 403);
  globalThis.fetch = async (url, options) => {
    const u = new URL(url);
    if (u.hostname === "api.open-meteo.com") throw Error("Offline test");
    assert.equal(u.origin, SUPABASE_URL);
    const [, name, path] = /^\/(auth|rest)\/v1(\/.*)$/.exec(u.pathname);
    return http(ports[name] + path, {
      ...options,
      redirect: "error",
      headers: { ...options.headers, apikey: key },
    });
  };
  const standalone = process.argv.includes("--standalone");
  const handler = standalone
    ? (await import("../server/adventure.mjs")).default
    : (await import("../server/api.mjs")).api({});
  const listener = createServer(handler);
  listener.listen(0, "127.0.0.1");
  await once(listener, "listening");
  const url = "http://127.0.0.1:" + listener.address().port + "/api/aneto";
  async function send(body, status = 200, session = token) {
    const r = await http(url, {
      method: "POST",
      headers: { authorization: "Bearer " + session, "x-aventure": "1", "content-type": "application/json" },
      body: JSON.stringify({ owner, avatar, ...body }),
    });
    const data = await r.json();
    assert.equal(r.status, status, JSON.stringify(data));
    return data;
  }
  try {
    if (standalone) {
      assert.equal((await http(url, { method: "POST" })).status, 404);
      delete process.env.AVENTURE_SECRET;
      const response = await http(url, { method: "POST", headers: { "x-aventure": "1" } });
      assert.equal(response.status, 503);
      process.env.AVENTURE_SECRET = secret;
    }
    await send({ op: "read" }, 401, "invalid");
    await send({ op: "read", owner: randomUUID() }, 400);
    const line = "start:besurta-sentier";
    const fresh = await send({ op: "begin", nonce: randomUUID(), line, revision: 0 });
    assert.equal(fresh.display.drops, 0);
    const [x, y] = fresh.display.position;
    const inputs = [{ aim: [x + 1, y], effort: 65, boost: false }];
    await wait(340);
    const batch = { op: "walk", revision: 1, nonce: randomUUID(), inputs };
    const walked = await send(batch);
    assert.equal(walked.display.seconds, 1);
    assert.deepEqual(await send(batch), walked);
    assert.equal(walked.revision, 2);
    assert(walked.display.distance > 0 && walked.display.distance <= 1.01);
    await send({ ...batch, nonce: randomUUID() }, 400);
    await send({ ...batch, nonce: randomUUID(), revision: 2, proofs: [] }, 400);
    assert.equal((await send({ op: "read" })).revision, 2);
    console.log("HTTP, GoTrue, sept migrations, PostgREST et simulation native validés.");
    if (ten) {
      // Synchronized traffic deliberately queues more players than available workers.
      // Keep origin, identity and per-player state checks on every request.
      const durations = [];
      const runners = await Promise.all(
        players.map(async ({ owner, avatar, token }, index) => {
          const advance = (body) => send({ owner, avatar, nonce: randomUUID(), ...body }, 200, token);
          const row = await advance({ op: "begin", line, revision: index === 0 ? 2 : 0 });
          return { row, advance };
        }),
      );
      const start = performance.now();
      await Promise.all(
        runners.map(async ({ row, advance }, index) => {
          for (let wave = 1; wave <= 5; wave++) {
            await wait(Math.max(0, start + 3500 * wave - performance.now()));
            const [east, north] = row.display.position;
            const inputs = Array.from({ length: 11 }, (_, step) => ({
              aim: [east + (step + 1) * 0.45, north],
              effort: 60 + index,
              boost: false,
            }));
            const t = performance.now();
            const next = await advance({ op: "walk", revision: row.revision, inputs });
            durations.push(performance.now() - t);
            assert.equal(next.revision, row.revision + 1);
            assert.equal(next.display.seconds, wave * 11);
            assert(next.display.distance > row.display.distance);
            row = next;
          }
        }),
      );
      assert.equal(durations.length, 50);
      durations.sort((a, b) => a - b);
      console.log(
        "10 comptes, 50 lots de marche, p95",
        Math.round(durations[47]),
        "ms, max",
        Math.round(durations.at(-1)),
        "ms",
      );
    }
  } finally {
    listener.close();
    globalThis.fetch = http;
    if (old === undefined) delete process.env.AVENTURE_SECRET;
    else process.env.AVENTURE_SECRET = old;
  }
});
