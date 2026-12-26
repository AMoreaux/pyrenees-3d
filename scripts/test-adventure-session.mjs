// Exercise the real dialogs and storage with an isolated account and simulator.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright";

const browser = await chromium.launch();
async function device(width) {
  const page = await browser.newPage({ viewport: { width, height: 720 } });
  page.setDefaultTimeout(4000);
  await page.route("**/*", async route => {
    const file = new URL(route.request().url()).pathname.slice(1);
    const stubs = {
      "access.js": 'export const accountId = () => "alice", offlineOwner = accountId;',
      "auth.js": `export const currentClient = () => ({ channel: window.channel, auth: { getSession: async () => ({
        data: { session: { user: { id: "alice" }, access_token: "test" } }
      }) } });`,
      "project.js": 'export const member = () => true, SUPABASE_URL = "", SUPABASE_PUBLISHABLE_KEY = "";',
      "adventure-presence.js": "export function connectPeople() {}",
    };
    if (!file) return route.fulfill({ contentType: "text/html",
      body: '<link rel="stylesheet" href="adventure-sync.css"><body data-account="alice"><span id="adventure-status"></span>' });
    if (!(file in stubs) && !/^adventure-(cloud|handoff|sync)\.(js|css)$/.test(file)) return route.abort();
    await route.fulfill({
      contentType: file.endsWith(".css") ? "text/css" : "text/javascript",
      body: stubs[file] ?? await readFile(new URL("../crates/pyren3d-viewer/" + file, import.meta.url)),
    });
  });
  await page.goto("https://game.test/");
  await page.evaluate(() => {
    window.handoffs = [];
    window.addEventListener("adventure-handoff", ({ detail }) => handoffs.push(detail));
  });
  return page;
}

try {
  for (const width of [1280, 360]) {
    const page = await device(width);
    await page.evaluate(async () => {
      const { startAdventure, saveKey } = await import("./adventure-sync.js");
      const payload = x => JSON.stringify({ runner: { x, y: 1 }, simulation: {} });
      window.key = saveKey("alice");
      window.events = [];
      window.joins = [];
      window.addEventListener("adventure-joined", ({ detail }) => joins.push(detail.created));
      window.fetch = async (_, options) => {
        const f = JSON.parse(options.body);
        events.push(f.p_action || "sync");
        if (f.p_action === "claim") return Response.json({ revision: 0, busy: true });
        if (f.p_action === "history") return Response.json({ revision: 0, payload: payload(5) });
        if (f.p_replace) return Response.json({
          revision: 3, payload: f.p_payload, id: f.p_adventure, write: f.p_write,
        });
        return Response.json({ revision: 2, id: "id", write: "write", payload: payload(10) });
      };
      window.pyren3dCourse = raw => {
        events.push(JSON.parse(raw).action);
        return '{"paused":true}';
      };
      window.start = () => startAdventure(() => { throw Error("Unexpected avatar"); });
      window.opening = start();
    });
    const click = name => page.getByRole("button", { name, exact: true }).click();
    const reopen = async () => {
      assert.equal(await page.evaluate(() => opening), null);
      await page.waitForFunction(async () => !(await navigator.locks.query()).held.length);
      await page.evaluate(() => { events.length = 0; window.opening = start(); });
    };
    await click("Annuler");
    await reopen();
    assert.deepEqual(await page.evaluate(() => handoffs), []);
    await click("Reprendre ici");
    await page.getByRole("dialog", { name: "Derniers pas non confirmés" }).waitFor();
    assert.deepEqual(await page.evaluate(() => handoffs), [{ alert: true }]);
    await click("Annuler");
    await reopen();
    await click("Reprendre ici");
    await click("Reprendre la dernière sauvegarde");
    await page.evaluate(async () => { window.game = await opening; window.managing = game.manage(); });
    await click("Historique des sauvegardes");
    await click("Restaurer cette sauvegarde");
    await click("Restaurer");
    await page.waitForFunction(() => JSON.parse(localStorage.getItem(key)).runner.x === 5);
    assert.deepEqual(await page.evaluate(() => events.filter(e => e !== "validate-adventure").slice(0, 3)),
      ["claim", "takeover", "join-adventure"]);
    assert.deepEqual(await page.evaluate(() => joins), [false, false]);
    await page.context().setOffline(true);
    await page.evaluate(async () => {
      await managing;
      game.close();
    });
    await page.waitForFunction(async () => !(await navigator.locks.query()).held.length && !navigator.onLine);
    await page.evaluate(async () => {
      events.length = 0;
      window.game = await start();
    });
    assert.deepEqual(await page.evaluate(() => events), ["validate-adventure", "join-adventure"]);
    // Advance offline, then reopen with no concurrent changes on the account.
    await page.evaluate(() => {
      game.close();
      window.base = localStorage.getItem(key);
      localStorage.setItem(key, base.replace('"x":5', '"x":9'));
    });
    await page.context().setOffline(false);
    await page.waitForFunction(async () => !(await navigator.locks.query()).held.length && navigator.onLine);
    await page.evaluate(async () => {
      events.length = 0;
      const receipt = JSON.parse(localStorage.getItem(key + ".receipt"));
      window.fetch = async (_, options) => {
        const f = JSON.parse(options.body);
        events.push(f.p_action || "sync");
        if (f.p_action === "renew") return Response.json({ revision: 0, busy: true });
        if (f.p_action === "claim")
          return Response.json({ revision: 3, id: receipt.id, write: "old", payload: base });
        const sha = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(f.p_payload));
        const payloadSha256 = Array.from(new Uint8Array(sha), b => b.toString(16).padStart(2, "0")).join("");
        return Response.json({ revision: 4, id: receipt.id, write: f.p_write, conflict: false, payloadSha256 });
      };
      window.game = await start();
    });
    assert.deepEqual(await page.evaluate(() => events.filter(e => e !== "validate-adventure")),
      ["claim", "sync", "join-adventure"]);
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await page.waitForFunction(() => game.status().includes("autre appareil"));
    assert.deepEqual(await page.evaluate(() => handoffs), [{ alert: true }, { alert: true }]);
    await page.close();
    console.log("Session, restauration et reprise hors ligne validées à", width, "px");
  }
  await switchDevices();
} finally {
  await browser.close();
}

// Two separate browser contexts with independent storage and the real client.
// Hold the first upload in flight while the phone takes its last steps.
async function switchDevices() {
  const phone = await device(360), desktop = await device(1280);
  let holder, row = { revision: 1, id: "id", write: "initial",
    payload: '{"format":2,"rules":1,"trip_id":"abc","saved_s":1,"runner":{"x":1,"speed":1}}' };
  const writes = [], first = Promise.withResolvers();
  for (const [page, other] of [[phone, desktop], [desktop, phone]]) {
    await page.exposeFunction("relay", async message => {
      await other.evaluate(m => { void window.handlers[m.event](m); }, message);
      return "ok";
    });
    await page.exposeFunction("sync", async f => {
      if (f.p_action === "claim" && !holder) holder = f.p_session;
      if (f.p_session !== holder) return { revision: 0, busy: true };
      if (f.p_action === "release") {
        holder = null;
        return { revision: 0 };
      }
      if (f.p_write) {
        assert.equal(f.p_revision, row.revision);
        writes.push(JSON.parse(f.p_payload).runner.x);
        if (writes.length === 1) await first.promise;
        row = { revision: row.revision + 1, id: row.id, write: f.p_write, payload: f.p_payload,
          updated: new Date().toISOString() };
      }
      return row;
    });
    await page.evaluate(async () => {
      const { startAdventure, saveKey } = await import("./adventure-sync.js");
      window.handlers = {};
      window.channel = () => ({
        on: (_, { event }, handler) => { handlers[event] = handler; },
        subscribe: callback => callback("SUBSCRIBED"),
        send: window.relay,
      });
      window.fetch = async (_, options) => Response.json(await sync(JSON.parse(options.body)));
      const key = saveKey("alice");
      window.paused = false;
      window.save = () => {
        const save = JSON.parse(localStorage.getItem(key));
        save.runner.x = window.x;
        save.saved_s++;
        localStorage.setItem(key, JSON.stringify(save));
        window.dispatchEvent(new Event("adventure-saved"));
      };
      window.pyren3dCourse = raw => {
        const { action } = JSON.parse(raw);
        if (action === "join-adventure") window.x = JSON.parse(localStorage.getItem(key)).runner.x;
        if (action === "hud-control") window.paused = true;
        if (action === "save-adventure") save();
        return JSON.stringify({ paused: window.paused });
      };
      window.start = () => { window.opening = startAdventure().then(game => window.game = game); };
    });
  }
  await phone.evaluate(() => { start(); });
  await phone.waitForFunction(() => window.game && x === 1);
  await phone.evaluate(() => { window.x = 2; save(); });
  await phone.waitForFunction(() => !!JSON.parse(localStorage.getItem("pyren3d.aventure.v1.alice.receipt")).pending);
  await phone.evaluate(() => { window.x = 3; });
  await desktop.evaluate(() => { start(); });
  await desktop.getByRole("button", { name: "Reprendre ici" }).click();
  await phone.waitForFunction(() => paused);
  first.resolve();
  await desktop.waitForFunction(() => window.game && x === 3);
  assert.deepEqual(writes, [2, 3]);
  assert.match(await desktop.locator("#adventure-status").textContent(), /Synchronisé à \d\d:\d\d/);
  assert.match(await phone.evaluate(() => game.status()), /autre appareil/);

  // Return from the phone's still-open notebook. Its timestamp alone changed.
  await desktop.evaluate(() => { window.x = 4; });
  await phone.evaluate(() => { void game.manage(); });
  await phone.getByRole("button", { name: "Reprendre ici" }).click();
  await phone.waitForFunction(() => x === 4);
  assert.deepEqual(writes, [2, 3, 4]);
  for (const page of [phone, desktop])
    assert.deepEqual(await page.evaluate(() => handoffs), [{ alert: false }]);
  await Promise.all([desktop.close(), phone.close()]);
  console.log("Téléphone → ordinateur → téléphone validé pendant un envoi");
}
