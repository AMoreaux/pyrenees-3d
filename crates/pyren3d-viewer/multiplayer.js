// Transport of « Multijoueur simple » (US-24).
//
// Thin on purpose: this file only moves opaque strings between Supabase
// Realtime and the wasm viewer, which decides everything (who joins, what
// is sent and when, names, states; pyren3d-terrain `multiplayer/`).
//
// One private channel, `monde-maladeta` (`config: { private: true }`), on
// the supabase-js client of auth.js (no second auth client): the socket
// carries the current session's JWT, so a signed-in tab joins as
// `authenticated` and a visitor as `anon` (the publishable key). Accounts
// track `{ v: 1, prenom, t0 }` in Presence under their `sub`; visitors
// never call `track`. Positions go through Broadcast, event `p`.
//
// Events sent to the wasm (`onEvent(callback)`, JSON text):
//   {type:"identity", sub, email, meta}  the session the channel uses
//   {type:"status", status, message}     SUBSCRIBED, CHANNEL_ERROR, …
//   {type:"rate", message}               tenant_events / rate limit
//   {type:"presence", state}             the whole Presence state
//   {type:"p", payload}                  a packet, as JSON text
//
// DEV ONLY: with `?mp=local` in the address the wasm asks for the `local`
// transport, a BroadcastChannel between the tabs of this browser that
// emulates Presence and Broadcast (`&mp_as=<prénom>` emulates an account,
// otherwise a visitor). It never talks to Supabase and is off by default.

import { currentClient } from "./auth.js";

export const CHANNEL = "monde-maladeta";
export const EVENT = "p";
export const DEV_CHANNEL = "pyren3d-mp-dev";

let listener = null;
let transport = null;
let leavePacket = null;
// « Rester invisible », set by the wasm before any connection: a second
// lock under the wasm's own decision, so no Presence or Broadcast leaves.
let invisible = false;
let channelFactory = (name) => new BroadcastChannel(name);

function emit(event) {
  if (listener) {
    try {
      listener(JSON.stringify(event));
    } catch (_) {
      /* the wasm is gone */
    }
  }
}

const RATE = /tenant_events|too many|rate limit|ratelimit/i;

/** Waits for auth.js's client (loaded by the account boot). */
async function waitClient(timeoutMs = 20000) {
  const start = Date.now();
  while (!currentClient()) {
    if (Date.now() - start > timeoutMs) throw new Error("supabase-js indisponible");
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  return currentClient();
}

function identityOf(session) {
  const user = session && session.user;
  if (!user) return { type: "identity", sub: null, email: "", meta: {} };
  return { type: "identity", sub: user.id, email: user.email || "", meta: user.user_metadata || {} };
}

/** Supabase Realtime: the private channel. */
async function supabaseTransport(config) {
  const client = await waitClient();
  const { data } = await client.auth.getSession();
  const session = data && data.session;
  const identity = identityOf(session);
  emit(identity);
  const account = config.role === "account" && identity.sub;
  // The socket uses the session's JWT (authenticated), else the
  // publishable key (anon); RLS on realtime.messages decides.
  if (client.realtime && typeof client.realtime.setAuth === "function") {
    await client.realtime.setAuth(session ? session.access_token : null);
  }
  const options = {
    config: {
      private: true,
      broadcast: { self: false, ack: false },
      presence: account ? { key: identity.sub } : {},
    },
  };
  const channel = client.channel(CHANNEL, options);
  channel.on("presence", { event: "sync" }, () => {
    emit({ type: "presence", state: channel.presenceState() });
  });
  channel.on("broadcast", { event: EVENT }, (message) => {
    const payload = message && message.payload;
    if (payload && typeof payload === "object") emit({ type: "p", payload: JSON.stringify(payload) });
  });
  channel.subscribe((status, error) => {
    const message = String((error && error.message) || "");
    emit({ type: "status", status: String(status), message });
    if (RATE.test(message)) emit({ type: "rate", message });
  });
  return {
    kind: "supabase",
    canTrack: Boolean(account),
    async send(json) {
      const reply = await channel.send({ type: "broadcast", event: EVENT, payload: JSON.parse(json) });
      if (reply && reply !== "ok" && RATE.test(String(reply))) emit({ type: "rate", message: String(reply) });
      return reply;
    },
    track(json) {
      return channel.track(JSON.parse(json));
    },
    untrack() {
      return channel.untrack();
    },
    close() {
      return client.removeChannel(channel);
    },
  };
}

/** DEV ONLY (`?mp=local`): Presence and Broadcast between tabs. */
function localTransport(config) {
  const bus = channelFactory(DEV_CHANNEL);
  const account = config.role === "account" && config.as;
  const sub = account ? `local-${config.as.toLowerCase().replace(/[^a-z0-9]+/g, "-")}` : null;
  emit({ type: "identity", sub, email: "", meta: account ? { first_name: config.as } : {} });
  const presence = new Map(); // key -> { meta, seen }
  let mine = null;
  let beat = null;
  const publish = () => {
    const state = {};
    for (const [key, entry] of presence) state[key] = [entry.meta];
    if (mine) state[sub] = [mine];
    emit({ type: "presence", state });
  };
  const announce = () => mine && bus.postMessage({ kind: "presence", key: sub, meta: mine });
  bus.onmessage = (event) => {
    const m = event.data || {};
    if (m.kind === "p" && typeof m.payload === "string") emit({ type: "p", payload: m.payload });
    if (m.kind === "presence" && m.key && m.key !== sub) {
      const known = presence.has(m.key);
      presence.set(m.key, { meta: m.meta, seen: Date.now() });
      if (!known) publish();
    }
    if (m.kind === "untrack" && presence.delete(m.key)) publish();
    if (m.kind === "hello") announce();
  };
  beat = setInterval(() => {
    announce();
    let changed = false;
    for (const [key, entry] of presence) {
      if (Date.now() - entry.seen > 3500) changed = presence.delete(key) || changed;
    }
    if (changed) publish();
  }, 1000);
  bus.postMessage({ kind: "hello" });
  setTimeout(() => {
    emit({ type: "status", status: "SUBSCRIBED", message: "" });
    publish();
  }, 0);
  return {
    kind: "local",
    canTrack: Boolean(account),
    async send(json) {
      bus.postMessage({ kind: "p", payload: json });
      return "ok";
    },
    async track(json) {
      mine = JSON.parse(json);
      announce();
      publish();
    },
    async untrack() {
      if (!mine) return;
      mine = null;
      bus.postMessage({ kind: "untrack", key: sub });
      publish();
    },
    async close() {
      clearInterval(beat);
      bus.close();
    },
  };
}

export const multiplayer = {
  /** `callback(json)` for every event above. */
  onEvent(callback) {
    listener = callback;
  },

  /** `{transport:"supabase"|"local", role:"account"|"visitor", as}`. */
  async join(configJson) {
    try {
      if (transport) await multiplayer.disconnect(null);
      const config = JSON.parse(configJson);
      transport = config.transport === "local" ? localTransport(config) : await supabaseTransport(config);
      return true;
    } catch (error) {
      transport = null;
      emit({ type: "status", status: "CHANNEL_ERROR", message: String((error && error.message) || error) });
      return false;
    }
  },

  /** « Rester invisible »: no `track`, no `send` while it is on. */
  setInvisible(on) {
    invisible = Boolean(on);
  },

  /** A packet `p` (JSON text). Never for a tab that is not joined. */
  send(json) {
    if (!transport || invisible) return false;
    transport.send(json).catch((error) => emit({ type: "status", status: "SEND_ERROR", message: String(error) }));
    return true;
  },

  /** The leave packet sent on `pagehide` (kept up to date by the wasm). */
  setLeave(json) {
    leavePacket = json || null;
  },

  /** Presence `{ v: 1, prenom, t0 }`: accounts only, never a visitor. */
  track(json) {
    if (!transport || !transport.canTrack || invisible) return false;
    Promise.resolve(transport.track(json)).catch(() => {});
    return true;
  },

  untrack() {
    if (!transport || !transport.canTrack) return false;
    Promise.resolve(transport.untrack()).catch(() => {});
    return true;
  },

  /** Leave packet at best, `untrack`, then close the channel. */
  async disconnect(leaveJson) {
    const current = transport;
    transport = null;
    if (!current) return;
    // Both pushed at once (a closing page may not wait for a promise).
    const pending = [];
    try {
      if (leaveJson && !invisible) pending.push(current.send(leaveJson));
      if (current.canTrack) pending.push(current.untrack());
    } catch (_) {
      /* best effort */
    }
    await Promise.allSettled(pending);
    try {
      await current.close();
    } catch (_) {
      /* already closed */
    }
  },

  joined() {
    return transport ? transport.kind : null;
  },
};

/** `pagehide`: the leave packet at best, then `untrack`. */
export function onPageHide() {
  const leave = leavePacket;
  leavePacket = null;
  return multiplayer.disconnect(leave);
}

/** For the unit tests: a fake BroadcastChannel. */
export function useBroadcastChannelForTests(factory) {
  channelFactory = factory;
}

if (typeof window !== "undefined") {
  window.pyren3dMultiplayer = multiplayer;
  window.addEventListener("pagehide", () => {
    onPageHide();
  });
}
