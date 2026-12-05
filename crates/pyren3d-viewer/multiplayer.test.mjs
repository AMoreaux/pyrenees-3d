// Run with: node --test crates/pyren3d-viewer/multiplayer.test.mjs
// No network: the supabase-js client and BroadcastChannel are fakes.
import test from "node:test";
import assert from "node:assert/strict";
import { useClientForTests } from "./auth.js";
import {
  multiplayer,
  onPageHide,
  useBroadcastChannelForTests,
  CHANNEL,
  DEV_CHANNEL,
} from "./multiplayer.js";

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

function fakeClient(session) {
  const calls = [];
  const handlers = [];
  const channel = {
    on(type, filter, callback) {
      handlers.push({ type, event: filter.event, callback });
      return channel;
    },
    subscribe(callback) {
      calls.push(["subscribe"]);
      callback("SUBSCRIBED");
      return channel;
    },
    send: async (message) => {
      calls.push(["send", message]);
      return "ok";
    },
    track: async (payload) => {
      calls.push(["track", payload]);
      return "ok";
    },
    untrack: async () => {
      calls.push(["untrack"]);
      return "ok";
    },
    presenceState: () => ({ u1: [{ v: 1, prenom: "Julien", t0: 1 }] }),
  };
  const client = {
    auth: { getSession: async () => ({ data: { session } }) },
    realtime: { setAuth: async (token) => calls.push(["setAuth", token]) },
    channel(name, options) {
      calls.push(["channel", name, options]);
      return channel;
    },
    removeChannel: async () => calls.push(["removeChannel"]),
  };
  return { client, calls, handlers };
}

async function joined(role, session) {
  const fake = fakeClient(session);
  useClientForTests(fake.client);
  const events = [];
  multiplayer.onEvent((json) => events.push(JSON.parse(json)));
  multiplayer.setInvisible(false);
  assert.equal(await multiplayer.join(JSON.stringify({ transport: "supabase", role })), true);
  return { ...fake, events };
}

const account = {
  access_token: "jwt",
  user: { id: "sub-1", email: "antoine@exemple.fr", user_metadata: { first_name: "Antoine" } },
};

test("the channel is private, monde-maladeta, with the session's JWT", async () => {
  const { calls, events } = await joined("account", account);
  const [, name, options] = calls.find((c) => c[0] === "channel");
  assert.equal(name, CHANNEL);
  assert.equal(options.config.private, true);
  assert.equal(options.config.presence.key, "sub-1");
  assert.deepEqual(calls.find((c) => c[0] === "setAuth"), ["setAuth", "jwt"]);
  assert.deepEqual(events[0], {
    type: "identity",
    sub: "sub-1",
    email: "antoine@exemple.fr",
    meta: { first_name: "Antoine" },
  });
  assert.ok(events.some((e) => e.type === "status" && e.status === "SUBSCRIBED"));
  await multiplayer.disconnect(null);
});

test("an account tracks; packets and presence go through as text", async () => {
  const { calls, events, handlers } = await joined("account", account);
  assert.equal(multiplayer.track('{"v":1,"prenom":"Antoine","t0":1}'), true);
  multiplayer.send('{"v":1,"id":"sub-1","p":[1,2,3,4,5,2,0]}');
  await tick();
  assert.deepEqual(calls.find((c) => c[0] === "track"), ["track", { v: 1, prenom: "Antoine", t0: 1 }]);
  const sent = calls.find((c) => c[0] === "send")[1];
  assert.equal(sent.type, "broadcast");
  assert.equal(sent.event, "p");
  handlers.find((h) => h.event === "p").callback({ payload: { v: 1, id: "x", p: [1, 2, 3, 4, 5, 2, 0] } });
  handlers.find((h) => h.event === "sync").callback();
  assert.ok(events.some((e) => e.type === "p" && JSON.parse(e.payload).id === "x"));
  assert.ok(events.some((e) => e.type === "presence" && e.state.u1[0].prenom === "Julien"));
  await multiplayer.disconnect(null);
});

test("a visitor never calls track (anon key, no presence key)", async () => {
  const { calls } = await joined("visitor", null);
  const [, , options] = calls.find((c) => c[0] === "channel");
  assert.equal(options.config.private, true);
  assert.deepEqual(options.config.presence, {});
  assert.deepEqual(calls.find((c) => c[0] === "setAuth"), ["setAuth", null]);
  assert.equal(multiplayer.track('{"v":1,"prenom":"Visiteur","t0":1}'), false);
  assert.equal(multiplayer.untrack(), false);
  // An « account » role without a session is a visitor too.
  await multiplayer.disconnect(null);
  const again = await joined("account", null);
  assert.equal(multiplayer.track('{"v":1,"prenom":"X","t0":1}'), false);
  await multiplayer.disconnect('{"v":1,"id":"v","x":[2,3]}');
  assert.equal(again.calls.filter((c) => c[0] === "track" || c[0] === "untrack").length, 0);
  assert.equal(calls.filter((c) => c[0] === "track").length, 0);
});

test("invisible: nothing is tracked or sent, reception stays", async () => {
  const fake = fakeClient(account);
  useClientForTests(fake.client);
  const events = [];
  multiplayer.onEvent((json) => events.push(JSON.parse(json)));
  multiplayer.setInvisible(true);
  await multiplayer.join(JSON.stringify({ transport: "supabase", role: "account" }));
  assert.equal(multiplayer.track('{"v":1,"prenom":"Antoine","t0":1}'), false);
  assert.equal(multiplayer.send('{"v":1,"id":"sub-1","p":[1,2,3,4,5,2,0]}'), false);
  multiplayer.setLeave('{"v":1,"id":"sub-1","x":[2,3]}');
  fake.handlers.find((h) => h.event === "p").callback({ payload: { v: 1, id: "y", p: [1, 2, 3, 4, 5, 2, 0] } });
  await onPageHide();
  assert.equal(fake.calls.filter((c) => c[0] === "track" || c[0] === "send").length, 0);
  assert.ok(events.some((e) => e.type === "p"));
  multiplayer.setInvisible(false);
});

test("pagehide sends the leave packet, untracks and closes", async () => {
  const { calls } = await joined("account", account);
  multiplayer.track('{"v":1,"prenom":"Antoine","t0":1}');
  multiplayer.setLeave('{"v":1,"id":"sub-1","x":[9,10]}');
  await onPageHide();
  const names = calls.map((c) => c[0]);
  const leave = calls.filter((c) => c[0] === "send").pop()[1];
  assert.deepEqual(leave.payload, { v: 1, id: "sub-1", x: [9, 10] });
  assert.ok(names.indexOf("untrack") > names.indexOf("track"));
  assert.ok(names.indexOf("removeChannel") > names.lastIndexOf("send"));
  assert.equal(multiplayer.joined(), null);
});

test("a rate error (tenant_events) is reported", async () => {
  const fake = fakeClient(null);
  fake.client.channel = (name, options) => {
    fake.calls.push(["channel", name, options]);
    const ch = {
      on: () => ch,
      subscribe: (cb) => {
        cb("CHANNEL_ERROR", new Error("tenant_events: Too many messages per second"));
        return ch;
      },
    };
    return ch;
  };
  useClientForTests(fake.client);
  const events = [];
  multiplayer.onEvent((json) => events.push(JSON.parse(json)));
  await multiplayer.join(JSON.stringify({ transport: "supabase", role: "visitor" }));
  assert.ok(events.some((e) => e.type === "rate"));
  assert.ok(events.some((e) => e.type === "status" && e.status === "CHANNEL_ERROR"));
  await multiplayer.disconnect(null);
});

test("dev local transport (?mp=local) emulates presence and broadcast between tabs", async () => {
  const buses = [];
  useBroadcastChannelForTests((name) => {
    assert.equal(name, DEV_CHANNEL);
    const bus = {
      onmessage: null,
      postMessage(data) {
        for (const other of buses) if (other !== bus && other.onmessage) other.onmessage({ data });
      },
      close() {
        buses.splice(buses.indexOf(bus), 1);
      },
    };
    buses.push(bus);
    return bus;
  });
  // A foreign tab, already there, listening.
  const seen = [];
  const other = { onmessage: (e) => seen.push(e.data), postMessage() {}, close() {} };
  buses.push(other);
  const events = [];
  multiplayer.onEvent((json) => events.push(JSON.parse(json)));
  await multiplayer.join(JSON.stringify({ transport: "local", role: "account", as: "Julien" }));
  await tick();
  assert.equal(multiplayer.joined(), "local");
  assert.deepEqual(events[0], { type: "identity", sub: "local-julien", email: "", meta: { first_name: "Julien" } });
  multiplayer.track('{"v":1,"prenom":"Julien","t0":1}');
  multiplayer.send('{"v":1,"id":"local-julien","p":[1,2,3,4,5,2,0]}');
  await tick();
  assert.ok(seen.some((m) => m.kind === "presence" && m.key === "local-julien"));
  assert.ok(seen.some((m) => m.kind === "p"));
  // The other tab announces itself and sends a packet.
  const mine = buses.find((b) => b !== other);
  mine.onmessage({ data: { kind: "presence", key: "local-ana", meta: { v: 1, prenom: "Ana", t0: 2 } } });
  mine.onmessage({ data: { kind: "p", payload: '{"v":1,"id":"local-ana","p":[1,2,3,4,5,2,0]}' } });
  const last = events.filter((e) => e.type === "presence").pop();
  assert.equal(last.state["local-ana"][0].prenom, "Ana");
  assert.ok(events.some((e) => e.type === "p"));
  multiplayer.setLeave('{"v":1,"id":"local-julien","x":[2,3]}');
  await onPageHide();
  assert.ok(seen.some((m) => m.kind === "untrack"));
  assert.ok(seen.some((m) => m.kind === "p" && m.payload.includes('"x"')));
  // A visitor on the local transport cannot track.
  await multiplayer.join(JSON.stringify({ transport: "local", role: "visitor" }));
  assert.equal(multiplayer.track('{"v":1,"prenom":"X","t0":1}'), false);
  await multiplayer.disconnect(null);
});
