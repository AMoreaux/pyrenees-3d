import test from "node:test";
import assert from "node:assert/strict";
import { counters, gameMode, startAnalytics } from "./analytics.js";

test("only fixed modes are counted, never routes or athlete details", () => {
  for (const [hash, mode] of Object.entries({
    "#aventure": "adventure", "#course/custom": "trail", "#explorer": "trail",
    "#competition/abcdef": "competition", "#vallee/aigle": "stories",
    "#vallee/recits": "menu", "#athlete": "menu", "#": "menu",
  })) assert.equal(gameMode(hash), mode);
  assert.equal(gameMode("#explorer", true), "competition");
  const state = counters(0, "adventure", true);
  state.progress({ summit: 4252339778, distance_m: 200, ascent_m: 11, achievement: true,
    purchase: true, gps: [1, 2], email: "private", heart: 153 });
  state.world(1250.6);
  state.tick(20000, "menu", true);
  state.tick(30000, "menu", true);
  assert.deepEqual(state.take(), { adventure: 20, trail: 0, competition: 0, stories: 0,
    menu: 10, distance_m: 200, ascent_m: 11, peaks: [4252339778], achievement: true, load_ms: 1251 });
  assert.equal(state.take(), undefined);
});

test("handoffs alone form a batch with both counts, bounded and reset together", () => {
  const state = counters(0, "adventure", true);
  state.take();
  state.handoff(false);
  state.handoff(true);
  state.handoff(false);
  const batch = state.take();
  assert.equal(batch.handoffs, 3);
  assert.equal(batch.handoff_alerts, 1);
  assert.equal(state.take(), undefined);
  state.handoff(false);
  assert.equal(state.take().handoff_alerts, 0);
  for (let i = 0; i < 101; i++) state.handoff(true);
  const capped = state.take();
  assert.equal(capped.handoffs, 100);
  assert.equal(capped.handoff_alerts, 100);
});

test("inactivity caps time, background tabs stop counting, fractions survive a flush", () => {
  const state = counters(0, "menu", false);
  assert.equal(state.take(), undefined);
  state.tick(5000, "stories", true);
  state.tick(5550, "stories", true);
  assert.equal(state.take(), undefined);
  state.tick(67000, "stories", true);
  assert.equal(state.take().stories, 60);
  state.tick(97000, "stories", true, true);
  assert.equal(state.take(), undefined);
  state.tick(100000, "stories", false);
  state.progress({ distance_m: 30 });
  state.tick(300000, "menu", true);
  const batch = state.take();
  assert.equal(batch.stories, 3);
  assert.equal(batch.menu, 0);
  assert.equal(batch.distance_m, 0);
  state.world();
  assert.equal(state.take().failed, true);
});

test("disabled by default, authenticated batches retry without mixing accounts or losing new activity", async t => {
  const calls = [];
  let allowed = true;
  const client = {
    async rpc(method, args) {
      if (method === "analytics_allowed") return { data: allowed };
      calls.push({ method, args: structuredClone(args) });
      if (calls.length === 1) throw Error("offline");
      return { data: true };
    },
  };
  startAnalytics(client, "player"); // Disabled build has no document or timers.
  let flush, time = 0;
  const win = new EventTarget();
  const doc = Object.assign(new EventTarget(), {
    hidden: false, getElementById: () => ({}), querySelector: () => ({}), body: { classList: { contains: () => false } },
  });
  const globals = {
    localStorage: { getItem: key => key.endsWith(".player") || key.endsWith(".excluded") ? "yes"
      : key.endsWith(".other") ? "no" : null },
    MutationObserver: class { observe() {} disconnect() {} },
    performance: { now: () => time }, window: win, document: doc, location: { hash: "#aventure" },
    setInterval(fn, ms) { assert.equal(ms, 30000); flush = fn; return 123; },
    clearInterval(id) { assert.equal(id, 123); flush = null; },
  };
  for (const [key, value] of Object.entries(globals)) {
    const saved = Object.getOwnPropertyDescriptor(globalThis, key);
    t.after(() => saved ? Object.defineProperty(globalThis, key, saved) : delete globalThis[key]);
    Object.defineProperty(globalThis, key, { value, configurable: true });
  }
  const enabled = await import("./analytics.js?test");
  const handoff = alert => win.dispatchEvent(new CustomEvent("adventure-handoff", { detail: { alert } }));
  enabled.startAnalytics(client, null);
  enabled.startAnalytics(client, "undecided");
  enabled.startAnalytics(client, "other");
  handoff(true);
  assert.equal(flush, undefined);
  enabled.startAnalytics(client, "player");
  await Promise.resolve();
  enabled.watchWorld();
  time = 1200;
  win.dispatchEvent(new Event("pyren3d-world-ready"));
  time = 30000;
  enabled.adventureProgress({ distance_m: 21 });
  handoff(true);
  assert.equal(calls.length, 0);
  await flush();
  time = 60000;
  enabled.adventureProgress({ distance_m: 8 });
  handoff(false);
  await flush();
  await Promise.resolve();
  assert.equal(calls.length, 3);
  assert.equal(calls[0].method, "analytics_record");
  assert.equal(calls[0].args.p_owner, "player");
  assert.equal(calls[0].args.p_metrics.distance_m, 21);
  assert.equal(calls[0].args.p_metrics.handoffs, 1);
  assert.equal(calls[0].args.p_metrics.handoff_alerts, 1);
  assert.equal(calls[0].args.p_metrics.load_ms, 1200);
  assert.equal(calls[0].args.p_metrics.delay, 0);
  assert.equal(calls[1].args.p_metrics.delay, 30);
  calls[1].args.p_metrics.delay = 0;
  assert.deepEqual(calls[0], calls[1]);
  assert.notEqual(calls[0].args.p_batch, calls[2].args.p_batch);
  assert.equal(calls[2].args.p_metrics.distance_m, 8);
  assert.equal(calls[2].args.p_metrics.handoffs, 1);
  assert.equal(calls[2].args.p_metrics.handoff_alerts, 0);
  assert.equal(calls[2].args.p_metrics.load_ms, undefined);
  enabled.adventureProgress({ ascent_m: 4 });
  win.dispatchEvent(new Event("adventure-cloud-closed"));
  await Promise.resolve();
  assert.equal(calls[3].args.p_metrics.ascent_m, 4);
  assert.equal(calls[3].args.p_metrics.handoffs, undefined);
  win.dispatchEvent(new Event("adventure-locked"));
  assert.equal(flush, null);
  allowed = false;
  enabled.startAnalytics(client, "excluded");
  await Promise.resolve();
  assert.equal(flush, null);
  assert.equal(calls.length, 4);
  allowed = true;
  enabled.startAnalytics(client, "player");
  await Promise.resolve();
  const revoke = key => win.dispatchEvent(Object.assign(new Event("storage"), { key, newValue: "no" }));
  revoke("pyren3d.analytics.v1.other");
  assert.equal(typeof flush, "function");
  revoke("pyren3d.analytics.v1.player");
  assert.equal(flush, null);
});

test("a delayed eligibility reply cannot prevent the next withdrawal", async t => {
  const win = new EventTarget();
  const buttons = [{ value: "yes" }, { value: "no" }];
  const details = { querySelectorAll: () => buttons, querySelector: () => ({ focus() {} }) };
  const doc = Object.assign(new EventTarget(), {
    body: { classList: { contains: () => false } }, querySelector: () => ({}), createElement: () => details,
  });
  const timers = new Set(), values = new Map();
  const globals = {
    window: win, document: doc, location: { hash: "#accueil" },
    localStorage: { getItem: key => values.get(key), setItem: (key, value) => values.set(key, value) },
    setInterval(fn) { timers.add(fn); return fn; }, clearInterval(fn) { timers.delete(fn); },
  };
  for (const [key, value] of Object.entries(globals)) {
    const saved = Object.getOwnPropertyDescriptor(globalThis, key);
    t.after(() => saved ? Object.defineProperty(globalThis, key, saved) : delete globalThis[key]);
    Object.defineProperty(globalThis, key, { value, configurable: true });
  }
  const { mountAnalyticsChoice } = await import("./analytics.js?choice");
  const first = Promise.withResolvers();
  const calls = [];
  mountAnalyticsChoice({ before() {}, after() {} }, {
    rpc(name) {
      calls.push(name);
      return calls.length === 1 ? first.promise : { data: true };
    },
  }, "player");
  assert.equal(details.open, true);
  assert.deepEqual(calls, []);
  buttons[0].onclick();
  buttons[1].onclick();
  buttons[0].onclick();
  first.resolve({ data: false });
  await Promise.resolve();
  assert.equal(timers.size, 1);
  buttons[1].onclick();
  win.dispatchEvent(new Event("pagehide"));
  assert.equal(timers.size, 0);
  assert.equal(values.get("pyren3d.analytics.v1.player"), "no");
  assert.deepEqual(calls, ["analytics_allowed", "analytics_allowed"]);
});
