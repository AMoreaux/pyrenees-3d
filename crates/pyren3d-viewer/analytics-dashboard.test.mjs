import test from "node:test";
import assert from "node:assert/strict";
import { mountDashboard } from "./analytics-dashboard.js";

function fixture() {
  const button = days => ({
    dataset: { days: String(days) },
    setAttribute(name, value) { this[name] = String(value); },
  });
  const slider = { value: "29", setAttribute(name, value) { this[name] = value; } };
  const output = {};
  const buttons = [1, 7, 30].map(button);
  const group = { querySelectorAll: () => buttons };
  const grid = {
    querySelector: key => key === "input" ? slider : output,
    querySelectorAll: () => [],
    replaceChildren() { this.innerHTML = ""; },
  };
  const refresh = {}, online = {}, names = {}, presence = {}, status = {};
  const nodes = { "[role=status]": status, "[role=group]": group, ".ad-grid": grid,
    "[data-refresh]": refresh, "[data-online]": online, ".ad-presence": presence, ".ad-names": names };
  return { root: { querySelector: key => nodes[key] }, group, grid, buttons, slider, output, refresh, online, names, presence, status };
}

function snapshot() {
  return {
    as_of: "2026-03-30T01:00:00+02:00", online: 2, online_players: ["Gypaète", "Isard <img>"],
    daily: Array.from({ length: 30 }, (_, index) => ({
      day: new Date(Date.UTC(2026, 1, 28 + index)).toISOString().slice(0, 10), players: index,
    })),
    periods: [1, 7, 30].map(days => ({
      days, players: days, newcomers: 1, seconds: 4200, modes: { adventure: 1800, trail: 300 },
      loads: 2, errors: 1, load_ms: 7500, distance_m: 2345, ascent_m: 300, summits: 1,
    })),
    funnel: { players: 120, world: 100, movement: 60, achievement: 30, summit: 12 },
    retention: [{ days: 1, returned: 1, eligible: 4 }, { days: 7, returned: 0, eligible: 2 },
      { days: 30, returned: 0, eligible: 0 }],
  };
}

test("the dashboard uses a single UTC snapshot, distinguishes active time and menu time, and explores daily counts", async () => {
  const view = fixture();
  const calls = [];
  await mountDashboard(view.root, { rpc: (...args) => { calls.push(args); return { data: snapshot() }; } });
  assert.match(view.root.innerHTML, /href="\/#accueil"/);
  assert.equal(view.online.textContent, "2 en ligne");
  assert.match(view.names.innerHTML, /Gypaète/);
  assert.match(view.names.innerHTML, /Isard &lt;img&gt;/);
  assert.doesNotMatch(view.names.innerHTML, /<img>/);
  assert.match(view.status.textContent, /29 mars.*23:00 UTC/);
  assert.match(view.grid.innerHTML, /Par joueur actif<\/dt><dd>10 min/);
  assert.match(view.grid.innerHTML, /Trail<\/span><b>5 min/);
  assert.match(view.grid.innerHTML, /Menus<\/span><b>35 min/);
  assert.match(view.grid.innerHTML, /2,3 km/);
  assert.match(view.grid.innerHTML, /3,8 s/);
  assert.doesNotMatch(view.grid.innerHTML, /Taux d’alerte|NaN/);
  assert.match(view.grid.innerHTML, /Premier sommet/);
  assert.match(view.grid.innerHTML, /1 sur 4<\/b>\s*<small>25 %/);
  assert.match(view.grid.innerHTML, /0 sur 2<\/b>\s*<small>0 %/);
  assert.match(view.grid.innerHTML, /0 sur 0<\/b>\s*<small>—/);
  assert.match(view.output.textContent, /29 mars · 29 joueurs/);
  view.slider.value = "1";
  view.slider.oninput();
  assert.match(view.slider["aria-valuetext"], /1 mars · 1 joueur$/);
  for (const button of view.buttons) {
    button.onclick();
    assert.equal(button["aria-pressed"], "true");
    assert.equal(view.grid.innerHTML.match(/ad-current/g).length, Number(button.dataset.days));
  }
  assert.deepEqual(calls, [["analytics_dashboard"]]);
});

test("the handoff alert rate follows the selected period and distinguishes no attempts from no alerts", async () => {
  const view = fixture();
  const data = snapshot();
  Object.assign(data.periods[0], { handoffs: 0, handoff_alerts: 0 });
  Object.assign(data.periods[1], { handoffs: 3, handoff_alerts: 0 });
  Object.assign(data.periods[2], { handoffs: 12, handoff_alerts: 1 });
  const calls = [];
  await mountDashboard(view.root, { rpc: name => { calls.push(name); return { data }; } });
  assert.match(view.grid.innerHTML, /Derniers pas non confirmés/);
  assert.match(view.grid.innerHTML, /Taux d’alerte<\/dt><dd>0 %/);
  view.buttons[0].onclick();
  assert.match(view.grid.innerHTML, /Taux d’alerte<\/dt><dd>—/);
  view.buttons[2].onclick();
  assert.match(view.grid.innerHTML, /Demandes<\/dt><dd>12<\/dd>/);
  assert.match(view.grid.innerHTML, /Alertes<\/dt><dd>1<\/dd>/);
  assert.match(view.grid.innerHTML, /Taux d’alerte<\/dt><dd>8,3 %/);
  assert.deepEqual(calls, ["analytics_dashboard"]);
});

test("the five-stage funnel compares adjacent steps and computes overall conversion from openings", async () => {
  const view = fixture();
  const data = snapshot();
  data.funnel = { players: 480, world: 437, movement: 349, achievement: 305, purchase: 173, summit: 86 };
  await mountDashboard(view.root, { rpc: () => ({ data }) });
  const chart = () => view.grid.innerHTML.match(/<section class="ad-funnel".*?<\/section>/s)[0];
  const first = chart();
  assert.equal(first.match(/<li/g).length, 5);
  assert.doesNotMatch(first, /achat|173/i);
  assert.match(first, /17,9 %/);
  assert.match(first, /Ouverture du jeu.*Chargement de la 3D.*Premier pas en Aventure.*Premier succès.*Premier sommet/s);
  assert.match(first, /−9 %.*−20,1 %.*−12,6 %.*−71,8 %/s);
  assert.match(first, /219 joueurs/);
  view.buttons[0].onclick();
  assert.equal(chart(), first);
});

test("the funnel distinguishes a flat step, total drop-off and an empty cohort", async () => {
  const view = fixture();
  const data = snapshot();
  data.funnel = { players: 1, world: 1, movement: 0, achievement: 0, summit: 0 };
  await mountDashboard(view.root, { rpc: () => ({ data }) });
  const chart = () => view.grid.innerHTML.match(/<section class="ad-funnel".*?<\/section>/s)[0];
  assert.match(chart(), /−100 %/);
  assert.match(chart(), /1 joueur\b/);
  assert.doesNotMatch(chart(), /−0 %|NaN|Infinity/);
  data.funnel.players = data.funnel.world = 0;
  await view.refresh.onclick();
  assert.doesNotMatch(chart(), /\d+ %|NaN|Infinity/);
  assert.match(chart(), /Aucune ouverture/);
});

test("only an initial permission denial shows the verified account’s short reference as text", async () => {
  const view = fixture();
  const uid = "DeaDBeef-1234-497a-9c33-000000000001";
  const calls = [];
  const client = {
    rpc(...args) {
      calls.push(args);
      return { status: 403, error: { code: "42501", message: "private" } };
    },
  };
  await mountDashboard(view.root, client, undefined, uid);
  assert.deepEqual(calls, [["analytics_dashboard"]]);
  assert.match(view.status.textContent, /Référence de ton compte.*deadbeef1234$/);
  assert.doesNotMatch(view.status.textContent, /497a|private/);
  assert.doesNotMatch(view.root.innerHTML, /deadbeef/i);
  await view.refresh.onclick();
  assert.doesNotMatch(view.status.textContent, /Référence|deadbeef/i);
});

test("no reference for invalid accounts, signed-out clients or failed requests", async () => {
  const uid = "deadbeef-1234-497a-9c33-000000000001";
  const denied = () => ({ error: { code: "42501" } });
  for (const [account, rpc] of [
    [undefined, denied], [uid.slice(0, 13), denied], [uid + "<img>", denied],
    [uid, () => ({ ...denied(), status: 401 })], [uid, () => { throw Error("offline"); }],
    [uid, () => ({ data: snapshot() })],
  ]) {
    const view = fixture();
    await mountDashboard(view.root, { rpc }, undefined, account);
    assert.doesNotMatch(view.status.textContent, /Référence|deadbeef/i);
  }
  const view = fixture();
  const controller = new AbortController();
  await mountDashboard(view.root, { rpc: denied }, controller.signal, uid);
  controller.abort();
  assert.doesNotMatch(view.status.textContent, /Référence|deadbeef/i);
});

test("refresh clears private aggregates on lost permission and can recover after a network error", async () => {
  const view = fixture();
  let response = { data: snapshot() };
  await mountDashboard(view.root, { rpc: () => response });
  response = { data: snapshot(), error: { code: "42501", message: "private" } };
  await view.refresh.onclick();
  assert.match(view.status.textContent, /réservé/);
  assert.doesNotMatch(view.status.textContent, /private/);
  assert.equal(view.online.textContent, "");
  assert.equal(view.names.innerHTML, "");
  assert.equal(view.presence.hidden, true);
  assert.equal(view.grid.innerHTML, "");
  assert.equal(view.group.hidden, true);
  assert.equal(view.buttons[0].onclick, null);
  response = Promise.reject(new Error("network"));
  await view.refresh.onclick();
  assert.match(view.status.textContent, /indisponibles/);
  assert.equal(view.refresh.disabled, false);
  response = { data: snapshot() };
  await view.refresh.onclick();
  assert.equal(view.group.hidden, false);
  assert.match(view.grid.innerHTML, /Temps par mode/);
});

test("presence refreshes separately, pauses in the background and clears on loss of access", async t => {
  const view = fixture();
  const page = view.root.ownerDocument = new EventTarget();
  const calls = [];
  let response = { data: [] };
  t.mock.timers.enable({ apis: ["setTimeout"] });
  await mountDashboard(view.root, {
    rpc(name) {
      calls.push(name);
      return name === "analytics_dashboard" ? { data: snapshot() } : response;
    },
  });
  view.buttons[2].onclick();
  view.slider.value = "5";
  view.slider.oninput();
  const day = view.output.textContent;
  t.mock.timers.tick(30000);
  await Promise.resolve();
  assert.deepEqual(calls, ["analytics_dashboard", "analytics_online"]);
  assert.equal(view.names.innerHTML, "");
  assert.equal(view.online.textContent, "Personne en ligne");
  assert.equal(view.output.textContent, day);
  assert.equal(view.buttons[2]["aria-pressed"], "true");
  page.hidden = true;
  page.dispatchEvent(new Event("visibilitychange"));
  t.mock.timers.tick(60000);
  assert.equal(calls.length, 2);
  response = { data: ["Marmotte"] };
  page.hidden = false;
  page.dispatchEvent(new Event("visibilitychange"));
  await Promise.resolve();
  assert.match(view.names.innerHTML, /Marmotte/);
  response = { error: { code: "42501" } };
  t.mock.timers.tick(30000);
  await Promise.resolve();
  assert.equal(view.names.innerHTML, "");
  assert.equal(view.grid.innerHTML, "");
  assert.equal(view.presence.hidden, true);
  assert.match(view.status.textContent, /réservé/);
  t.mock.timers.tick(30000);
  assert.equal(calls.length, 4);
});

test("an empty period distinguishes an observed zero from an undefined average", async () => {
  const view = fixture();
  const data = snapshot();
  Object.assign(data.periods[1], { players: 0, newcomers: 0, seconds: 0, modes: {}, loads: 0, load_ms: 0 });
  for (const day of data.daily) day.players = 0;
  await mountDashboard(view.root, { rpc: () => ({ data }) });
  assert.match(view.grid.innerHTML, /Temps actif<\/dt><dd>0 s/);
  assert.match(view.grid.innerHTML, /Par joueur actif<\/dt><dd>—/);
  assert.match(view.grid.innerHTML, /Durée moyenne<\/dt><dd>—/);
  assert.doesNotMatch(view.grid.innerHTML, /NaN|Infinity|∞/);
});
