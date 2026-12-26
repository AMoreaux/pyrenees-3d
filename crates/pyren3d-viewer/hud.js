import { hungerAdvice } from "./adventure-guide.js";
import { coursePip } from "./course-pip.js";
import { actionEffect, pocketKeys, mountHands, mobileActions, drawPocketItems, pocketArt } from "./hud-hands.js";
import { hudLayout } from "./hud-layout.js";
import { localReadings, mountReadings } from "./race-vitals.js";
import { adventureCommand, adventureDesk, packStatus } from "./adventure.js";
import { adventureClock, adventureHelp, adventurePanorama, adventureSheet, fatigueLevel, mountCampDream, paintAdventure, slopePercent } from "./adventure-hud.js";
import { courseLimit, mountSoloLive, routeProgress, runnerNotice } from "./solo-live.js";
import { packEditor } from "./pack-editor.js";
import { adventureViews, initialMobileCamera, mobileView, setMobileViews } from "./mobile.js";
import { soloPanel } from "./solo-events.js";
import { mountJournal, recentAlerts, soloJournal, soloShortcut } from "./race-journal.js";
import { icons, esc } from "./course.js";
const paths = {
  ...icons,
  expandScreen: "M9 4H4v5M15 4h5v5M4 15v5h5M20 15v5h-5",
  shrinkScreen: "M4 9h5V4M20 9h-5V4M9 20v-5H4M15 20v-5h5",
  adjustments: "M3 7h3m6 0h9M3 17h9m6 0h3M12 7a3 3 0 1 1-6 0 3 3 0 1 1 6 0M18 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
  camera: "M3 7h4l2-3h6l2 3h4v13H3z M16 13a4 4 0 1 1-8 0 4 4 0 0 1 8 0",
  center: "M12 2v3m0 14v3M2 12h3m14 0h3 M20 12a8 8 0 1 1-16 0 8 8 0 1 1 16 0 M14 12a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
  pip: "M2 4h20v16H2z M12 11h7v6h-7z",
  pause: "M8 5v14M16 5v14",
  more: "M4 12h1m6 0h1m6 0h1",
  heart: "M12 21 3 12C-2 4 8 1 12 7c4-6 14-3 9 5Z",
  pulse: "M2 12h5l3-9 4 18 3-9h5",
  thermometer: "M9 14V5a3 3 0 0 1 6 0v9a5 5 0 1 1-6 0ZM12 10v8m6-12h2m-2 4h2",
  bolt: "M14 2 4 14h7l-1 8 10-13h-7z",
  tent: "M2 20 14 3M22 20 10 3M2 20h20M8 20l4-7 4 7",
  ridge: "M1 19 9 5l5 8 3-5 6 11ZM6 10l3 2 3-2",
  arrow: "m6 9 6 6 6-6",
  stop: "M6 6h12v12H6z",
  cloud: "M5 18a4 4 0 0 1 0-8A6 6 0 0 1 17 9a4.5 4.5 0 0 1 1 9Z",
};
const icon = (k) => `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${paths[k]}"/></svg>`;
const num = (n, d = 0) =>
  n == null ? "?" : (n + 0).toLocaleString("fr-FR", { maximumFractionDigits: d });
const km = (m) => num(m / 1000, 1) + " km";
const dist = (m) => (m < 1000 ? num(Math.max(0, m)) + " m" : km(m));
const pad = (n) => String(n).padStart(2, "0");
export const elapsed = (t) =>
  [Math.floor(t / 3600), Math.floor(t / 60) % 60, t % 60].map(pad).join(":");
const paris = new Intl.DateTimeFormat("fr-FR", {
  timeZone: "Europe/Paris",
  hour: "2-digit",
  minute: "2-digit",
});
const local = (t) => paris.format(t * 1000);
const speeds = [1, 2, 5, 10, 20, 50];
function pulseBand(s) {
  const z = s.actual || 0;
  const name = s.zoneNames[z];
  return !z || name === "Z" + z ? name : "Z" + z + " · " + name;
}
const colors = ["#9caec0", "#89c9ff", "#70dfab", "#ffc966", "#ff9554", "#ff727e"];
const weatherIcon = (text) =>
  /pluie|averse|bruine|orage/i.test(text)
    ? "rain"
    : /neige/i.test(text)
      ? "snow"
      : /clair|soleil|dégagé/i.test(text)
        ? "sun"
        : "cloud";
const press = (key, body, attrs = "") =>
  `<button type="button" data-h="${key}" ${attrs}>${body}</button>`;
const slider = (id, label) =>
  `<input class="rh-slider" id="${id}" type="range" min="0" max="100" step="1" aria-label="${label}" value="65">`;
function updateSlider(el, n) {
  if (+el.value !== n) el.value = n;
  el.style.setProperty("--amount", n + "%");
  el.setAttribute("aria-valuetext", n + " %");
}
const by = (id) => document.getElementById(id);
const read = (id) => by(id)?.textContent || "";
const set = (id, value) => {
  const el = by(id);
  if (el.textContent !== String(value)) el.textContent = value;
};
const call = (cmd, intensity, extra) =>
  JSON.parse(window.pyren3dCourse(JSON.stringify({ action: "hud-" + cmd, intensity, ...extra })));
const control = (name, value) => call("control", undefined, { name, value });

export function upcoming(route, cursor) {
  if (!route) return [];
  return [
    ...route.water.map((w) => ({
      ...w,
      title: w.potable ? "Point d’eau" : "Source · potabilité inconnue",
      icon: "drop",
    })),
    ...route.huts.map((h) => ({ ...h, title: h.name, icon: "ridge" })),
  ]
    .filter((e) => e.m > cursor + 1)
    .sort((a, b) => a.m - b.m);
}
export function remaining(profile, d) {
  const progress = routeProgress(profile, d);
  return progress ? progress.climb.total - progress.climb.done : 0;
}
function graph(route, cursor, large = false) {
  const pts = route?.profile;
  if (!pts?.length || !pts.at(-1)[0]) return "";
  const min = Math.min(...pts.map((p) => p[1])),
    max = Math.max(...pts.map((p) => p[1]));
  const width = large ? 840 : 260,
    height = large ? 126 : 34;
  const x = (d) => Math.min(width, (width * d) / pts.at(-1)[0]),
    y = (h) => height - 5 - ((height - 10) * (h - min)) / Math.max(max - min, 1);
  const line = pts.map(([d, h]) => x(d).toFixed(1) + "," + y(h).toFixed(1)).join(" ");
  const idx = pts.findIndex((p) => p[0] >= cursor);
  const here = pts[idx < 0 ? pts.length - 1 : idx],
    mark = x(cursor);
  const id = large ? "rh-big" : "rh-mini";
  return `<svg class="rh-chart" viewBox="0 0 ${width} ${height}" preserveAspectRatio="none" role="img" aria-label="Profil de ${num(min)} à ${num(max)} mètres">
 <defs><linearGradient id="${id}" x2="0" y2="1"><stop stop-color="#ff995e" stop-opacity=".42"/><stop offset="1" stop-color="#ff8546" stop-opacity=".03"/></linearGradient>
 <clipPath id="${id}-past"><rect width="${mark}" height="${height}"/></clipPath></defs>
 <polygon fill="url(#${id})" points="0,${height} ${line} ${width},${height}"/>
 <polyline stroke="#f69c68" stroke-width="1.6" points="${line}" fill="none"/>
 <polyline clip-path="url(#${id}-past)" stroke="#fff" stroke-width="2" points="${line}" fill="none"/>
 ${
   large
     ? upcoming(route, cursor)
         .map(
           (p) =>
             `<circle cx="${x(p.m)}" cy="${y((pts.find((q) => q[0] >= p.m) || here)[1])}" r="4" fill="${p.icon === "drop" ? "#70ceff" : "#b9a2ff"}"><title>${esc(p.title)} · ${km(p.m)}</title></circle>`,
         )
         .join("")
     : ""
 }
 <line x1="${mark}" x2="${mark}" y1="0" y2="${height}" stroke="#fff" stroke-dasharray="2 3"/>
 <circle r="${large ? 5 : 3.5}" cx="${mark}" cy="${y(here[1])}" stroke="#fff" stroke-width="1.5" fill="#ff803b"/></svg>`;
}

const clothing = {
  maillot_court: ["T-shirt", "tee"],
  maillot_long: ["Maillot", "shirt"],
  short: ["Short", "short"],
  collant: ["Collant", "tights"],
  pantalon: ["Pantalon", "pants"],
  polaire: ["Polaire", "fleece"],
  veste: ["Veste", "layer"],
  veste_isolante: ["Doudoune", "down"],
  autre: ["Couche", "shirt"],
};
const equipment = {
  crampons: ["6", "Crampons"],
  batons: ["7", "Bâtons"],
  piolet: ["8", "Piolet"],
};
const sleeves = `<path fill="currentColor" d="m11 4 5 3 5-3 6 4 4 17-5 1-4-12 1 15H9l1-15-4 12-5-1L5 8z"/>`;
const quickArt = {
  cup: `<path fill="none" stroke="currentColor" stroke-width="2.5" d="M5 8h17v11a8 8 0 0 1-8 8h-1a8 8 0 0 1-8-8Zm17 2h3a5 5 0 0 1 0 10h-3"/>
    <path fill="currentColor" d="M8 14q3-2 6 0t5 0v5a5 5 0 0 1-5 5h-1a5 5 0 0 1-5-5Z"/>`,
  fill: `<path fill="none" stroke="currentColor" stroke-width="2.5" stroke-linejoin="round" d="M7 4h9v5l4 5v13a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V14l4-5Zm0 5h9"/>
    <path fill="currentColor" d="M6 17h11v9H6zM23 4h3v7h4l-5.5 6-5.5-6h4Z"/>`,
  water: `<path fill="currentColor" d="M16 2C13 8 6 14 6 20a10 10 0 0 0 20 0c0-6-7-12-10-18Z"/>
    <path d="M10 19q0 5 5 6" stroke="white" stroke-width="2.4"/>`,
  food: `<g transform="rotate(32 16 16)" fill="currentColor">
    <path d="M9 2h14l-2 4H11zM11 8h10l2 17H9zM9 27h14v3H9z"/>
    <path fill="#673414" d="m17 9-5 8h3l-1 6 6-9h-4z"/></g>`,
  layer: `<path fill="currentColor" d="m11 5 2-3h6l2 3 6 3 4 16-5 2-4-12 1 15H9l1-15-4 12-5-2L5 8z"/>
    <path stroke="#124637" stroke-width="1.8" d="m11 5 5 4 5-4M16 9v20m-6-6 3-3m9 3-3-3"/>`,
  tee: `<path fill="currentColor" d="m11 4 5 3 5-3 6 3 4 8-6 3-2-4v15H9V14l-2 4-6-3 4-8z"/>`,
  shirt: sleeves,
  fleece: sleeves + `<path d="M11 3h10v5H11z" fill="currentColor"/><path stroke="#124637" stroke-width="2" d="M16 5v10m2-3h4"/>`,
  down: sleeves + `<path stroke="#124637" stroke-width="1.6" d="M16 7v22M9 12h14M9 17h14M9 22h14M9 27h14M4 13l5 1m-6 4 5 1m15-5 5-1m-4 6 5-1"/>`,
  short: `<path fill="currentColor" d="M8 5h16l4 21H18l-2-9-2 9H4z"/><path d="M8 9h16" stroke="#15404a" stroke-width="2"/>`,
  tights: `<path fill="currentColor" d="M9 3h14l1 11-2 16h-5l-1-18-1 18h-5L8 14z"/>`,
  pants: `<path fill="currentColor" d="M8 3h16l3 27h-9l-2-17-2 17H5z"/><path d="M8 7h16M8 18h5m6 0h5" stroke="#15404a" stroke-width="2"/>`,
  batons: `<g stroke="currentColor" stroke-linecap="round"><path stroke-width="2" d="m8 4 14 26M24 4 10 30m-2-6 6 3m4 0 6-3"/><path stroke-width="4" d="m7 3 3 6m15-6-3 6"/></g>`,
  piolet: `<path fill="currentColor" d="M4 4q12-4 24 6l-2 6-6-6-6 17-4 4 1-6 6-17Q10 5 2 7z"/><path d="m12 22 4 1" stroke="#443057" stroke-width="2"/>`,
  crampons: `<path fill="currentColor" d="M4 5h10l2 7 6 4 6 1 2 5H3zM2 24h28l-3 6-2-4h-5l-2 4-2-4H9l-2 4-2-4H2Z"/>
    <path stroke="#40345f" stroke-width="2" d="m10 11 5-2m-4 6 6-3m-2 6 6-4M4 19h7"/>`,
};
export function riverAction(s, buttons) {
  if (!s.free || !s.quick || s.discovery || s.ready || s.finished || s.paused || s.quick.busy) return "";
  const refill = buttons.find(b => b.key === "ravitailler");
  if (!refill?.enabled || !refill.river || buttons.some(b => b.progress != null)) return "";
  const action = refill.river.filter ? "Remplir et filtrer" : "Remplir les flasques";
  return action + " · arrêt " + num(refill.river.seconds) + " s";
}

function foldButton(label, symbol) {
  return `<button type="button" class="rh-fold" data-symbol="${symbol}" aria-expanded="true" aria-label="Réduire · ${label}" title="Réduire · ${label}"><span>${label}</span>${icon("minus")}</button>`;
}

// Keep live controls and their listeners when switching between Adventure and Race.
function desktopPanels(root) {
  const groups = [
    ["rh-character", "Personnage", "pulse", ["#rh-readings", ".rh-effort"]],
    ["rh-hotbar", "Actions et équipement", "bag", ["#rh-passage", "#rh-hands", "#rh-quick"]],
    ["rh-navigation", "Activité et guidage", "pin", ["#rh-field", "#rh-stats-info"]],
  ];
  const placements = [];
  for (const [id, label, symbol, selectors] of groups) {
    const section = document.createElement("section");
    section.id = id;
    section.className = "rh-dock rh-glass";
    section.setAttribute("aria-label", label);
    section.innerHTML = foldButton(label, symbol);
    root.append(section);
    for (const selector of selectors) placements.push([root.querySelector(selector), section]);
  }
  root.querySelector("#rh-character").insertAdjacentHTML("beforeend",
    `<button id="rh-summary" type="button" aria-controls="rh-readings">${icon("arrow")}</button>`);
  const weather = root.querySelector(".rh-weather");
  const sound = weather.querySelector(".sound-toggle");
  for (const selector of ["#rh-center", "#rh-view-toggle", "#rh-view-list"])
    placements.push([root.querySelector(selector), weather, sound]);
  placements.push([root.querySelector("#rh-more"), weather]);
  const anchors = new Map();
  return active => {
    if (active === !!anchors.size) return;
    for (const [node, destination, before = null] of placements) {
      if (active) {
        const anchor = document.createComment(node.id || node.className);
        node.before(anchor);
        anchors.set(node, anchor);
        destination.insertBefore(node, before);
      } else {
        anchors.get(node).replaceWith(node);
        anchors.delete(node);
      }
    }
    const options = root.querySelector("#rh-more");
    options.innerHTML = icon(active ? "adjustments" : "more");
    options.title = active ? "Réglages" : "Options";
    options.setAttribute("aria-label", options.title);
  };
}

function quickBar() {
  return `<div id="rh-quick" role="group" aria-label="Actions rapides" hidden>
    ${press("follow", '<span></span>Auto', 'id="rh-follow" hidden')}
    <div id="rh-slots"></div>
    ${press("camp-kit", icon("tent") + "Bivouac", 'id="rh-camp-kit" hidden')}
    ${press("gear", '<kbd>B</kbd>' + icon("bag") + "Sac", 'id="rh-gear" aria-label="Équipement" aria-keyshortcuts="B O" hidden')}
    ${press("river", icon("drop") + '<span><b id="rh-river-action"></b><small>Rivière · potabilité non garantie</small></span>', 'id="rh-river" hidden')}
  </div>`;
}

function quickButton(id, slot) {
  const key = slot.key ? `<kbd>${slot.key}</kbd>` : "";
  return press(
    "quick:" + id,
    slot.item ? key + pocketArt(slot.item) + "<span></span>" : `${key}<svg viewBox="0 0 32 32" aria-hidden="true">${quickArt[slot.art]}</svg><span></span>`,
    `id="rh-quick-${id}" data-kind="${slot.kind}"` + (slot.key ? ` aria-keyshortcuts="${slot.key}"` : ""),
  );
}

export function followAction(s) {
  if (!s.free || !s.canFollow || s.finished || s.discovery) return null;
  if (!s.auto || s.ready) return { control: "autoplay", label: "Suivre le tracé en automatique", icon: "play" };
  return s.paused
    ? { control: "pause", label: "Reprendre la course en automatique", icon: "play" }
    : { control: "pause", label: "Mettre la course en pause", icon: "pause" };
}

export function quickActions(s, buttons) {
  if (!s.free || s.finished || s.ready || !s.quick) return {};
  const { food, water, layers = [], gear = [], busy } = s.quick;
  const stop = buttons.find(b => b.progress != null);
  const blocked = s.paused ? "Reprends la partie pour agir" : busy || stop ? "Action en cours" : "";
  const actions = {};
  function add(id, item, { kind = id, key, badge, label, art = kind, reason }) {
    const active = kind === "layer" ? stop?.key === "vetement" && item.changing : stop?.key === kind;
    const progress = active ? stop.progress : null;
    actions[id] = {
      kind, key, art, progress, index: item?.index ?? 0, worn: !!item?.worn,
      badge: progress != null ? num(progress * 100) + " %" : badge,
      label: blocked && item ? `${item.name || badge} · ${blocked}` : reason || label,
      enabled: !!item && !blocked && !reason,
    };
  }
  if (!s.adventure && (water || s.capacity)) {
    const volume = s.water < 0.1 ? num(s.water * 1000) + " ml" : num(s.water, 2) + " L";
    add("water", water, {
      key: "3", badge: water ? volume : "Vide",
      label: water ? "Boire " + num(water.sip) + " ml" : "Flasques vides",
    });
  }
  if (!s.adventure && (food || s.quick.hasFood)) {
    add("food", food, {
      key: "4", badge: food ? "×" + food.count : "Vide",
      label: food ? `Manger · ${food.name} · ${num(food.g)} g de glucides` : "Aucune portion dans le sac",
    });
  }
  if (s.adventure) {
    const { fill, cup, equipment } = s.quick;
    const items = equipment?.items || [];
    const pockets = ["jacket", "hose", "pocket", "flaskright", "waist", "coatleft", "coatright", "shortleft", "shortright", "shortback", "sideleft", "sideright"];
    const carried = items.filter(i => i.qty !== 0 && i.quick !== false &&
      (i.hose || (pockets.includes(i.slot) && (i.quick || ["jacket", "pocket", "flaskright"].includes(i.slot)))));
    const order = i => pockets.indexOf(i.hose ? "hose" : i.slot);
    carried.sort((a,b) => order(a) - order(b));
    let flask = 0, index = 0;
    for (const item of carried) {
      const bottle = item.kind === "bottle";
      const kind = bottle ? "drink" : item.kind === "food" ? "eat" : item.kind === "battery" ? "battery"
        : item.id === "couverture" ? "blanket" : "inspect";
      const verb = { drink: "Boire", eat: "Manger", battery: "Changer la batterie", blanket: "Déplier", inspect: "Examiner" }[kind];
      const risk = bottle && item.waterMl && item.untreated ? " · Risque de nausée" : "";
      const amount = bottle ? item.waterMl ? num(item.waterMl) + " ml" : "Vide" : "×" + item.qty;
      const base = item.hose ? "hose" : item.slot === "pocket" ? "flask-" + (++flask)
        : item.slot === "flaskright" ? "flask-2" : item.slot;
      const id = actions[base] ? base + "-" + index : base;
      const empty = bottle && !item.waterMl;
      add(id, item, {
        kind, key: "34567890"[index++], art: bottle ? "water" : "food",
        badge: amount + risk, label: (empty ? "" : verb + " · ") + item.name + " · " + amount + risk,
        reason: empty && item.name + " vide",
      });
      Object.assign(actions[id], { itemId: item.id, item });
    }
    if (cup) add("cup", {}, {
      badge: "Eau gratuite", label: "Boire gratuitement au refuge · " + num(cup) + " ml",
    });
    if (fill) add("fill", fill, {
      badge: fill.raw ? "Remplir sans traiter" : fill.tablet ? "Purifier" : !fill.allowed ? "Filtre requis" : fill.filter ? "Filtrer" : "Remplir",
      label: fill.raw ? "Remplir sans traiter · risque en buvant" : fill.tablet ? "Remplir avec une pastille" : fill.filter ? "Filtrer et remplir les flasques" : "Remplir les flasques",
      reason: !fill.allowed && "Emporte une flasque filtrante pour utiliser cette source",
    });
    for (const slot of Object.values(actions)) {
      const reason = slot.item?.handError || equipment?.handErrors?.[slot.kind];
      if (!slot.enabled || !reason || slot.kind === "inspect") continue;
      slot.enabled = false;
      slot.handBlocked = reason;
      slot.label += " · " + reason;
    }
    return actions;
  }
  function garment(item, key) {
    const [badge, art] = clothing[item.type] || clothing.autre;
    const label = `${item.worn ? "Retirer" : "Mettre"} · ${item.name} · arrêt ${num(s.quick.change)} s`;
    add("layer-" + item.index, item, { kind: "layer", key, badge, label, art });
  }
  if (layers.length) garment(layers[0], "5");
  for (const [kind, [key, badge]] of Object.entries(equipment)) {
    const item = gear.find(g => g.key === kind);
    if (!item) continue;
    const action = buttons.find(b => b.key === kind);
    let reason = action?.enabled ? "" : action?.state || "Indisponible";
    if (kind === "batons" && !item.worn) {
      if (item.hands) reason = "Passage technique · mains libres";
      else if (gear.some(g => g.key === "piolet" && g.worn)) reason = "Range le piolet pour sortir les bâtons";
    }
    const label = [action?.label, item.name, action?.state].filter(Boolean).join(" · ");
    add(kind, item, { key, badge, label, reason: reason && badge + " · " + reason });
  }
  layers.slice(1).forEach((item, i) => garment(item, "90"[i]));
  return actions;
}

const loads = [
  ["cardio", "Cardio"],
  ["legs", "Jambes"],
  ["arms", "Bras"],
  ["mental", "Mental"],
  ["gut", "Digestion"],
  ["thermal", "Thermique"],
];
const pct = (n, d = 0) => num(n * 100, d) + " %";
const fatigueSources = loads.filter(([key]) => key !== "thermal");

const gauges = [
  ["hydration", "drop", "Hydratation", "Marge avant le seuil de déshydratation du simulateur. L’eau bue agit au fil de son absorption."],
  ["carbs", "bolt", "Glucides", "Glycogène restant. Après digestion, les glucides consommés ralentissent la baisse de la réserve."],
  ["thermal", "thermometer", "Thermique", "La barre indique ton confort thermique. Les degrés indiquent la température de l’air. Ajuste tes couches si tu as froid ou chaud."],
  ["freshness", "pulse", "Fraîcheur", "La fatigue la plus élevée détermine ta fraîcheur. Ralentis pour récupérer. Le confort thermique a sa propre jauge."],
];

function gaugePanel() {
  return `<section id="rh-gauges" aria-label="État du coureur">
    ${gauges.map(([key, symbol, label, hint]) =>
      `<div id="rh-gauge-${key}" title="${hint}">
        ${icon(symbol)}
        <div class="rh-gauge-caption">${label}<small id="rh-${key}-note"></small><b id="rh-${key}-value"></b></div>
        <div class="rh-gauge-track" role="meter" aria-label="${label}" aria-description="${hint}" aria-valuemin="0" aria-valuemax="100"><i></i></div>
      </div>`).join("")}
  </section>`;
}

// All four gauges show remaining capacity. Ingested amounts stay separate
// until the simulation absorbs them. The pack itself has its own counters.
export function gaugeReadings(s) {
  const { fatigue, comfort } = s;
  const [key, name] = fatigueSources.reduce((a, b) => fatigue[a[0]] >= fatigue[b[0]] ? a : b);
  const air = s.weather?.temp;
  return {
    hydration: {
      level: s.hydrationLimit > 0 ? Math.max(0, 1 - s.deficit / s.hydrationLimit) : null,
      note: s.absorbing >= 0.001 ? num(s.absorbing * 1000) + " ml à absorber" : "",
    },
    carbs: {
      level: s.energy,
      note: s.digesting >= 0.5 ? num(s.digesting) + " g à digérer" : "",
    },
    thermal: {
      level: comfort || air != null ? 1 - fatigue.thermal : null,
      note: [comfortLabels[comfort], air != null && num(air, 1) + " °C"].filter(Boolean).join(" · "),
    },
    freshness: { level: 1 - fatigue[key], note: fatigue[key] >= 0.005 ? name : "" },
  };
}

function paintGauges(readings) {
  for (const [key, { level, note }] of Object.entries(readings)) {
    const gauge = by("rh-gauge-" + key);
    const track = gauge.lastElementChild;
    const percent = level == null ? null : Math.max(0, Math.min(100, level * 100));
    const label = percent == null ? "Indispo." : num(percent) + " %";
    set("rh-" + key + "-value", label);
    set("rh-" + key + "-note", note);
    track.hidden = percent == null;
    gauge.classList.toggle("rh-low", percent != null && percent <= 20);
    if (percent == null) continue;
    track.setAttribute("aria-valuenow", percent.toFixed(1));
    track.setAttribute("aria-valuetext", [label, note].filter(Boolean).join(" · "));
    track.firstElementChild.style.width = percent + "%";
  }
}

const markup = () => `
  <section class="rh-route rh-glass" aria-label="Parcours">
  ${press("route",icon("trail")+'<span id="rh-route-label">Parcours</span>'+icon("arrow"),'id="rh-route" aria-label="Parcours" title="Parcours" aria-controls="rh-route-info" aria-expanded="false"')}
  <div id="rh-route-info" hidden>
  <header>${icon("trail")}<strong id="rh-name"></strong></header>
  <div id="rh-profile"></div><div class="rh-between"><span id="rh-left"></span><span id="rh-up"></span></div>
  <div id="rh-eta" class="rh-between" hidden><span>Arrivée estimée</span><b id="rh-eta-time"></b></div>
  </div></section>
  <div class="rh-clock rh-glass">
  ${press("pause", icon("pause"), 'id="rh-pause" aria-label="Pause" title="Pause · Espace"')}
  <div id="rh-adv-clock" hidden>
    <time id="rh-adv-hour" title="Heure locale du massif"></time>
    <small id="rh-daylight"></small>
  </div>
  <time id="rh-timer"></time>
  <button type="button" id="rh-pip" hidden title="Fenêtre flottante" aria-label="Fenêtre flottante">${icon("pip")}</button>
  ${press("speed", '<b id="rh-mult"></b>' + icon("arrow"), 'id="rh-speed" aria-controls="rh-speeds" aria-expanded="false" aria-label="Vitesse de simulation"')}
  ${press("end", icon("stop"), 'title="Terminer la sortie · X" aria-label="Terminer la sortie"')}
  ${press("reset", "↺", 'class="rh-discovery" aria-label="Remettre les compteurs à zéro" title="Remettre les compteurs à zéro"')}
  <div class="rh-pop rh-glass" id="rh-speeds" hidden>${speeds.map((x, i) => press("s" + i, "×" + x)).join("")}</div></div>
  <section class="rh-weather rh-glass">
    ${press("weather",'<span id="rh-sky"></span><b id="rh-temp"></b><time id="rh-hour"></time>'+icon("arrow"),'id="rh-weather" title="Météo et heure" aria-controls="rh-conditions" aria-expanded="false"')}
    <button type="button" class="sound-toggle" aria-label="Régler les sons" title="Régler les sons" aria-controls="reglages-drawer" aria-expanded="false"><svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 9h4l5-4v14l-5-4H3zM16 8a6 6 0 0 1 0 8M19 5a10 10 0 0 1 0 14"/></svg></button>
    <button type="button" id="rh-fullscreen" hidden></button>
    <button type="button" id="rh-map-toggle" popovertarget="rh-map-tools" aria-label="Outils de la carte" title="Outils de la carte" hidden>${icon("adjustments")}</button>
    <div id="rh-conditions" hidden>
      <span>${icon("wind")} Vent <b id="rh-wind"></b></span>
      <small id="rh-condition"></small>
      <button type="button" class="rh-discovery" popovertarget="explore-weather">Modifier la météo</button>
      <a target="_blank" rel="noopener" href="https://open-meteo.com/">Open-Meteo · CC BY 4.0</a>
    </div>
  </section>
  <aside id="rh-near" hidden>${press("bag", icon("pin") + '<span id="rh-next"></span>' + icon("next"))}</aside>
  <div class="rh-stats rh-glass">
    <section id="rh-journal" hidden></section>
    ${gaugePanel()}
    ${press("state", icon("pulse") + "Jauges" + icon("arrow"), 'id="rh-state" aria-controls="rh-readings" aria-expanded="false"')}
    <div id="rh-readings" hidden></div>
    ${press("stats",'<span class="rh-course">'+icon("heart")+'<b id="rh-pulse"></b> bpm</span><span class="rh-discovery">'+icon("ridge")+'<b id="rh-elevation"></b></span><span id="rh-covered"></span><span id="rh-stats-label">Mesures</span>'+icon("arrow"),'id="rh-stats" aria-controls="rh-stats-info" aria-expanded="false"')}
    <section id="rh-stats-info" hidden aria-label="Mesures en direct">
    <div class="rh-health rh-discovery" aria-label="Mesures du parcours">
    <div>${icon("ridge")}<span>Altitude</span><b id="rh-alt"></b></div>
    <div>${icon("up")}<span>Dénivelé +</span><b id="rh-climb"></b></div>
    <div>${icon("trail")}<span>Distance</span><b id="rh-distance"></b></div>
  </div>
  <div class="rh-discovery rh-travel">
    <div class="rh-between"><b id="rh-terrain"></b>${press("snap","Sentiers · I",'id="rh-snap" aria-label="Accrochage aux sentiers"')}</div>
    <svg id="rh-history" viewBox="0 0 200 40" preserveAspectRatio="none" aria-label="Altitude du dernier kilomètre"><polyline fill="none" stroke="currentColor" stroke-width="2" vector-effect="non-scaling-stroke"/></svg>
    <div class="rh-data"><span id="rh-walk"></span><span id="rh-slope"></span><span id="rh-velocity"></span></div>
    <small id="rh-move-help"></small>
  </div>
  <div class="rh-health rh-course" aria-label="État du coureur">
  <div>${icon("heart")}<b id="rh-hr"></b><span>bpm</span><strong id="rh-zone"></strong></div>
  <div><span>Déficit hydrique</span><b id="rh-deficit"></b></div>
  <div><span>Fatigue</span><b id="rh-fatigue"></b></div>
  <div><span>Sac</span><b id="rh-stock-now"></b></div>
  ${press("athlete", icon("user") + " Fiche athlète " + icon("next"), 'id="rh-athlete" aria-controls="rh-runner" aria-expanded="false"')}
  </div>
  <div class="rh-course rh-travel">
    <div class="rh-data"><span id="rh-pace"></span><span id="rh-grade"></span><span id="rh-speed-val"></span></div>
    <div class="rh-between rh-compact-distance"><small>Distance</small><b id="rh-run-distance"></b></div>
    <div class="rh-between"><small>En mouvement</small><b id="rh-moving"></b></div>
    <div class="rh-between"><small title="Ralentis pour reconstituer la réserve. La récupération dépend de la fatigue et de l’intensité.">Réserve intense</small><b id="rh-breath"></b></div>
    <div class="rh-between"><small>Altitude</small><b id="rh-location"></b></div>
    <small id="rh-ground"></small>
    <small id="rh-equipment"></small>
  </div>
  </section></div>
  <div class="rh-controls rh-course">
  <div id="rh-passage" hidden>
    <div><b></b><small></small><progress aria-label="Progression du passage" max="100"></progress></div>
  </div>
  <div id="rh-field" hidden><div id="rh-destination"></div></div>
  <section class="rh-effort rh-glass">
  <div class="rh-between"><label id="rh-target-label" for="rh-power" title="J et K pour ajuster par pas de 1 %">Intensité</label><small id="rh-current-pace" title="Allure ou vitesse et pente"></small><strong id="rh-target"></strong></div>
  ${slider("rh-power", "Intensité")}
  <button type="button" id="rh-effort" data-h="effort" aria-controls="rh-explain" aria-expanded="false" aria-label="Comprendre mon effort réel">
  <span class="rh-between"><b>Effort réel ${icon("arrow")}</b><span id="rh-band"></span><strong id="rh-load"></strong></span>
  <span class="rh-meter" id="rh-meter" role="meter" aria-label="Effort réel" aria-valuemin="0" aria-valuemax="100"><span></span></span></button>
  <div id="rh-limit" role="status" hidden></div></section>
  <div id="rh-hands" role="group" aria-label="Équipement rapide" hidden>
    <div class="rh-cells"></div>
  </div>
  ${quickBar()}
  </div>
  <nav class="rh-tools" aria-label="Actions Trail">
  ${press("plan", icon("pulse") + "Stratégie", 'id="rh-plan" title="Stratégie · Tab"')}
  ${press("bag", icon("bag") + "Mon sac", 'id="rh-bag" title="Sac · B ou O" aria-keyshortcuts="B O" aria-controls="rh-pack"')}
  ${press("more", icon("more"), 'id="rh-more" title="Options" aria-controls="rh-options" aria-expanded="false" aria-label="Options"')}
  </nav>
  ${press("incidents", "", 'id="rh-incident-now" hidden aria-live="polite"')}
  <div id="rh-options" class="rh-pop rh-glass" hidden>
  ${press("settings", "Réglages", 'aria-controls="reglages-drawer"')}
  ${press("feedback", "Donner un avis", 'id="rh-feedback" hidden')}
  ${press("layout", "Déplacer les commandes")}
  ${press("home", "Retour à l’accueil")}
  ${press("incidents", "Imprévus de course", 'class="rh-course" id="rh-incidents-open" aria-haspopup="dialog"')}
  <small class="rh-course">Décisions en course</small>
  <div class="rh-course">${press("auto", "Auto")}${press("ask", "Me demander")}</div>
  ${press("online", "Courir ensemble")}
  ${press("last", "Dernière sortie", 'id="rh-last"')}
  ${press("search", "Rechercher un lieu")}

  ${press("help", "Commandes")}
  </div>
  <aside class="rh-glass" id="rh-runner" hidden aria-label="Fiche athlète">
    <header class="rh-between">${icon("user")}<b>Fiche athlète</b>${press("athlete", icon("close"), 'aria-label="Fermer la fiche athlète"')}</header>
    <div id="rh-athlete-scroll" tabindex="0">
      <div id="rh-athlete-now" class="rh-between"></div>
      <div id="rh-athlete-card"></div>
    </div>
    <footer class="rh-between"><small>Profil au départ · lecture seule</small>${press("effort", icon("pulse") + " Effort et fatigue")}</footer>
  </aside>
  <aside class="rh-glass" id="rh-explain" hidden aria-label="Comprendre mon effort">
    <header class="rh-between">${icon("pulse")}<b>Mon effort</b>${press("effort", icon("close"), 'aria-label="Fermer le détail de l’effort"')}</header>
    <div id="rh-analysis" tabindex="0"></div>
    <footer class="rh-between"><small>Simulation · selon ton profil</small>${press("bag", icon("bag") + " Ouvrir le sac")}</footer>
  </aside>
  <aside class="rh-glass" id="rh-pack" hidden aria-label="Mon sac">
    <div id="rh-bag-head">${icon("bag")}<b>Mon sac</b><span id="rh-weight"></span>${press("bag", icon("close"), 'aria-label="Fermer le sac"')}</div>
    <div id="rh-comfort"></div><div id="rh-pack-status" hidden><span id="rh-message" role="status"></span>${press("cancel-action", "Annuler", 'id="rh-undo" hidden')}</div>
    <div id="rh-inventory"></div>
  </aside>
  <dialog id="rh-strategy" aria-labelledby="rh-title">
  <header><div><small>STRATÉGIE · EN PAUSE</small><h2 id="rh-title"></h2></div>${press("cancel", icon("close"), 'aria-label="Fermer la stratégie"')}</header>
  <div class="rh-body">
  <div class="rh-plan-top"><div><label for="rh-trial" id="rh-trial-label"></label>${slider("rh-trial", "Intensité à la reprise")}<small id="rh-preview-zone"></small></div><div id="rh-projected" aria-live="polite"></div></div>
  <div class="rh-between" id="rh-remaining"></div><div id="rh-plot"></div>
  <div id="rh-weather-row"></div>
  <div class="rh-grid"><section><h3>Prochains événements</h3><div id="rh-events"></div></section>
  <section><h3>Autonomie</h3><div id="rh-stock"></div><h3>Points de passage</h3><div id="rh-stops"></div></section></div>
  </div>
  <footer><small>Projection en gestion automatique · <a target="_blank" rel="noopener" href="https://open-meteo.com/">Open-Meteo (CC BY 4.0)</a></small>${press("apply", "", 'id="rh-apply"')}</footer></dialog>`;

function row(symbol, title, label) {
  return `<div class="rh-item">${icon(symbol)}<span>${esc(title)}</span><b>${esc(label)}</b></div>`;
}
function renderPlan(live, plan) {
  const { scene, time } = live;
  const events = plan.events || [];
  set(
    "rh-preview-zone",
    plan.error
      ? ""
      : `Effort moyen ${num(plan.mean * 100)} % · ${plan.zone ? "Z" + plan.zone : "Sous Z1"}`,
  );
  const at = (e) => local(scene + e.seconds - time);
  const actual = plan.arrived ? "Arrivée estimée" : "Arrêt prévu";
  const shortages = ["flasques-vides", "sac-vide"]
    .map((code) => events.find((e) => e.code === code))
    .filter(Boolean);
  const stock = plan.error
    ? ""
    : row("drop", "Eau à l’" + (plan.arrived ? "arrivée" : "arrêt"), num(plan.water, 2) + " L") +
      row("bolt", "Réserves finales", num(plan.energy) + " %");
  by("rh-projected").innerHTML = plan.error
    ? esc(plan.error)
    : `<div><small>${actual}</small><b>${plan.arrived ? at(plan) : km(plan.distance)}</b></div><div><small>Temps restant</small><b>${elapsed(Math.max(0, plan.seconds - time))}</b></div>`;
  by("rh-stock").innerHTML =
    row("drop", "Eau disponible", num(live.water, 2) + " / " + num(live.capacity, 2) + " L") +
    row("drop", "Déficit hydrique", num(live.deficit * 100, 1) + " %") +
    row("bag", "Glucides en sac", num(live.food) + " g") +
    row("pulse", "En absorption", num(live.digesting) + " g") +
    stock +
    shortages
      .map((e) =>
        row(
          "flag",
          e.code === "flasques-vides" ? "Flasques vides" : "Vivres épuisés",
          km(e.m) + " · " + at(e),
        ),
      )
      .join("");
  by("rh-weather-row").innerHTML = (plan.weather || [])
    .map(
      (w) =>
        `<div><small>${w.at == null ? "Tendance" : local(w.at) + " · " + km(w.m)}</small><b>${icon(weatherIcon(w.label))}${num(Math.round(w.temp) || 0)} °C</b><span>${esc(w.label)} · ${num(w.wind)} km/h</span></div>`,
    )
    .join("");
  by("rh-events").innerHTML =
    events
      .map((e) =>
        row(
          {
            water: "drop",
            food: "bag",
            warning: "flag",
            finish: "flag",
            gear: "layers",
            weather: "wind",
          }[e.kind],
          e.text.replace(/ \(auto\)$/, ""),
          km(e.m) + " · " + at(e),
        ),
      )
      .join("") ||
    (plan.error ? "Suivre le tracé pour afficher la suite." : "Aucun événement prévu.");
}

const comfortLabels = { froid: "Froid", confort: "Confort", chaud: "Chaud" };
const advice = {
  froid: "Récupération du souffle ralentie",
  confort: "Isolation adaptée",
  chaud: "Transpiration et effort accrus",
};
export function packRows(pack, actions) {
  function group(title, symbol, content, none) {
    return `<section><h3>${icon(symbol)}${title}</h3>${content.join("") || `<small>${none}</small>`}</section>`;
  }
  function line(name, meta, kind, i, title, disabled, bar = "") {
    return `<div class="rh-piece"><div><b>${esc(name)}</b><small>${esc(meta)}</small>${bar}</div>${press(
      `use:${kind}:${i}`,
      esc(title),
      `aria-label="${esc(title + " · " + name)}" ${pack.paused || disabled ? "disabled" : ""}`,
    )}</div>`;
  }
  const kit = (worn) => [
    ...pack.layers
      .filter((l) => l.worn === worn)
      .map((l) => {
        const after = l.after;
        const forecast = after
          ? `Prévision · ${comfortLabels[after.state]}${after.wet ? " · isolant mouillé" : ""}${after.state === "chaud" ? " · effort accru" : after.state === "froid" ? " · récupération ralentie" : ""}`
          : `${num(l.g)} g${l.shell ? " · imperméable" : ""}`;
        return line(
          l.name,
          forecast,
          "layer",
          l.index,
          (worn ? "Retirer" : "Mettre") + (pack.busy ? "" : ` · ${pack.change} s`),
          pack.busy,
        );
      }),
    ...pack.gear
      .filter((g) => g.worn === worn)
      .map((g) => {
        const state = actions[g.key];
        const label =
          ["chaussures", "sac"].includes(g.key) ? "Porté" : g.key === "crampons" ? (worn ? "Déchausser" : "Chausser") : worn ? "Ranger" : "Sortir";
        const blocked = g.key === "batons" && g.hands && !worn;
        const meta = blocked
          ? "Passage technique · mains libres"
          : [g.label, state?.detail || num(g.g) + " g", g.usages].filter(Boolean).join(" · ");
        return line(g.name, meta, g.key, 0, label, blocked || pack.busy || !state?.enabled);
      }),
  ];
  const water = pack.water.map((c, i) => {
    const name = c.name + (c.number ? " n°" + c.number : "");
    const bar = `<div class="rh-fill"><i style="width:${(100 * c.ml) / c.max}%"></i></div>`;
    return line(
      name,
      `${num(c.ml)} / ${num(c.max)} ml`,
      "water",
      i,
      c.ml ? `Boire ${num(c.sip)} ml` : "Vide",
      !c.ml || pack.busy,
      bar,
    );
  });
  const refill = actions.ravitailler;
  if (refill)
    water.push(
      line(
        refill.label,
        refill.detail,
        "ravitailler",
        0,
        refill.enabled ? "Accéder" : "Indisponible",
        !refill.enabled || pack.busy,
      ),
    );
  const food = pack.food.map((f, i) =>
    line(
      f.name + " × " + f.qty,
      `${num(f.g)} g de glucides · sans arrêt`,
      "food",
      i,
      f.qty ? "Manger" : "Épuisé",
      !f.qty || pack.busy,
    ),
  );
  return (
    group("Sur moi", "layers", kit(true), "Aucun vêtement ou accessoire porté.") +
    group("Dans mon sac", "bag", kit(false), "Aucun équipement rangé.") +
    group("Hydratation", "drop", water, "Aucun contenant emporté.") +
    group("Alimentation", "bolt", food, "Aucune portion emportée.")
  );
}
// Only blocking dialogs take control of a race. Map cards and side panels
// can stay open across HUD refreshes, including a refuge's destination preview.
const raceDialogs = [
  "sortie-overlay", "sortie-bilan", "help", "sac-dialog", "auth-dialog", "profil-dialog",
];
export function raceMenuBlocked(free, lookup = by) {
  return !free || raceDialogs.some((id) => lookup(id)?.hidden === false);
}

// Keep the full resource readings in Mesures until there is a reason to act.
export function hungerWarning(s) {
  const h = s.vitals?.hunger;
  if (!h || s.finished || s.ready) return "";
  return "Fringale · " + hungerAdvice(s);
}

export function resourceWarning(s) {
  if (s.breath <= 0.3) return s.velocity === 0
    ? "Réserve intense · Profite de la pause pour reprendre ton souffle."
    : "Réserve intense · Garde une allure facile pour retrouver ton souffle.";
  if (s.energy <= 0.25) return s.vitals?.digestingG
    ? "Énergie · Laisse ton dernier apport faire effet."
    : "Énergie · Ménage tes forces pour tenir jusqu’au prochain arrêt.";
  if (s.capacity > 0 && s.water <= 0.15 * s.capacity) {
    const action = s.quick?.fill?.allowed ? "Refais le plein ici" : "Repère un point d’eau";
    return (s.water > 0 ? "Eau rare" : "Plus d’eau") + " · " + action + " pour pouvoir boire en chemin.";
  }
  return "";
}

export function seatWarning(s) {
  const j = s?.journal;
  if (!s?.adventure || !j) return "";
  const alert = j.cold?.alert || j.cold?.danger || j.cold?.blanket || (j.lampPct != null && j.lampPct <= 20);
  return [alert && packStatus(j), resourceWarning(s), j.effect?.title].filter(Boolean).join(" · ");
}

export function trailView(s) {
  if (!s) return "off";
  if (s.adventure) return "adventure";
  return s.discovery ? "discovery" : s.ready ? "ready" : "race";
}

const cameraNames = { orbit: "Orbitale", chase: "Poursuite", free: "Libre", eyes: "Immersive" };

export function walkBanner(s) {
  const active = s.walkRemaining != null;
  const saved = s.adventure && s.suspendedWalk;
  if (!active && !saved) return null;
  const waiting = s.journal?.following ? "Suivi du partenaire" : "Guidage en pause";
  return {
    active,
    resume: !!saved,
    name: saved || s.walkName || "Destination",
    detail: saved ? (active ? "Détour · " + dist(s.walkRemaining) : waiting) : gpsSummary(s),
  };
}

export function pipIndicators(s) {
  if (!s.adventure) return null;
  let route = "";
  if (s.walkRemaining > 0) {
    route = dist(s.walkRemaining) + " restants";
    // adventureEtaS is real time. The massif clock advances at climate::RATE.
    if (!s.walkPaused && Number.isFinite(s.adventureEtaS) && s.adventureEtaS >= 0) {
      const arrival = adventureClock(s.scene + 6 * s.adventureEtaS).hour;
      route += " · Arrivée ≈ " + arrival;
    }
  }
  const v = s.vitals, c = v?.current;
  const balance = v?.balanceMl;
  const water = Number.isFinite(balance) && Number.isFinite(c?.water) ? {
    text: (balance > 0 ? "+" : balance < 0 ? "−" : "") + num(Math.abs(balance)) + " ml",
    level: 50 + c.water / 20,
    alert: v.dilution > 0 || c.water <= -1000,
  } : null;
  const energy = Number.isFinite(c?.carbs) ? {
    text: num(c.carbs / 10) + " %",
    level: c.carbs / 10,
    alert: c.carbs <= 250,
  } : null;
  return { route, water, energy };
}

export function gpsSummary({ walkRemaining, walkProfile, walkPaused, adventure, adventureEtaS, speed = 0 }) {
  if (walkRemaining == null) return "";
  const [up, seconds, down] = walkProfile;
  const remaining = dist(walkRemaining) + " · D+ " + num(up) + " m" +
    (adventure && Number.isFinite(down) ? " · D− " + num(down) + " m" : "");
  if (walkPaused) return remaining + " · En pause";
  // The adventure estimate already includes the common time multiplier.
  const duration = adventure ? adventureEtaS : seconds / speeds[speed];
  if (!Number.isFinite(duration) || duration < 0) return remaining;
  const total = Math.ceil(duration);
  const minutes = Math.floor(total / 60);
  const eta = total < 60 ? total + " s"
    : total < 600 && total % 60 ? minutes + " min " + total % 60 + " s"
    : Math.round(total / 60) + " min";
  return remaining + " · ≈ " + eta;
}

const drawers = { route: "rh-route-info", weather: "rh-conditions", stats: "rh-stats-info", state: "rh-readings" };

// Keep the same controls and event handlers in both camera modes.
function mobileMapTools(view) {
  const menu = document.createElement("section");
  menu.id = "rh-map-tools";
  menu.popover = "auto";
  menu.setAttribute("aria-label", "Outils de la carte");
  menu.innerHTML = '<label>Caméra</label><div class="rh-display"></div>';
  document.body.append(menu);
  const toggle = by("rh-map-toggle");
  const settings = document.createElement("button");
  settings.type = "button";
  settings.textContent = "Options";
  settings.onclick = () => by("rh-more").click();
  menu.querySelector(".rh-display").append(settings);
  const zoom = document.querySelector("#av-compass .av-map-tools");
  const explore = by("av-map-switch");
  const north = zoom.querySelector(".av-north");
  const scale = document.querySelector("#av-compass .av-scale");
  menu.addEventListener("click", e => {
    if (e.target.closest("#av-map-switch,.rh-display")) menu.hidePopover();
  });
  let active = false;
  return on => {
    if (active === on) return;
    active = on;
    toggle.hidden = !on;
    north.textContent = on ? "Nord" : "N";
    if (on) {
      menu.querySelector("label").append(view);
      menu.querySelector(".rh-display").before(explore, zoom);
    } else {
      menu.hidePopover();
      by("rh-views").append(view);
      scale.before(zoom);
      document.body.append(explore);
    }
  };
}

function mountFullscreen(button) {
  const page = document.documentElement;
  const enter = page.requestFullscreen || page.webkitRequestFullscreen;
  const exit = document.exitFullscreen || document.webkitExitFullscreen;
  if (!enter || !exit || !(document.fullscreenEnabled ?? document.webkitFullscreenEnabled)) return;
  const active = () => document.fullscreenElement || document.webkitFullscreenElement;
  function sync() {
    button.title = active() ? "Quitter le plein écran" : "Plein écran";
    button.setAttribute("aria-label", button.title);
    button.innerHTML = icon(active() ? "shrinkScreen" : "expandScreen");
  }
  button.onclick = async () => {
    button.disabled = true;
    try {
      if (active()) await exit.call(document);
      else await enter.call(page);
      sync();
    } catch {
      button.title = "Plein écran indisponible";
      button.setAttribute("aria-label", button.title);
    } finally {
      button.disabled = false;
    }
  };
  document.addEventListener("fullscreenchange", sync);
  document.addEventListener("webkitfullscreenchange", sync);
  sync();
  button.hidden = false;
}

function init() {
  const body = document.body,
    root = document.createElement("div");
  root.id = "race-hud";
  root.lang = "fr";
  root.hidden = true;
  root.innerHTML = markup() + `
    <div id="rh-access" class="rh-glass" role="status" hidden></div>
    <div id="rh-ridge">${icon("ridge")}<b id="rh-ridge-alt"></b><span id="rh-ridge-distance"></span></div>
    <button id="rh-scenery" type="button" aria-expanded="false">${icon("layers")}<span>Commandes</span></button>
    <div id="rh-views">
      ${press("sit",'<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M3 5h18v6H3zM2 15h20M6 11v9m12-9v9"/></svg>S’asseoir','id="rh-sit" class="rh-discovery"')}
      ${press("view:center",icon("center"),'id="rh-center" aria-label="Recentrer sur le coureur" title="Recentrer sur le coureur"')}
      ${press("views",icon("camera")+'<span id="rh-view-label"></span>'+icon("arrow"),'id="rh-view-toggle" aria-expanded="false" aria-controls="rh-view-list" title="Changer de caméra · C"')}
      <div id="rh-view-list" hidden role="group" aria-label="Caméras"></div>
    </div>
    <div id="rh-stop-walk" class="rh-discovery" hidden role="group" aria-label="Guidage">
      ${icon("pin")}
      <div><b id="rh-walk-name"></b><small id="rh-walk-left"></small><progress hidden id="rh-journey" aria-label="Progression du trajet"></progress></div>
      ${press("pause-walk",icon("pause"),'id="rh-walk-pause" aria-keyshortcuts="Space"')}
      ${press("resume-route","<span>Reprendre le guidage</span>",'id="rh-resume-route" hidden')}
      ${press("cancel-route",icon("close"),'id="rh-cancel-route" aria-label="Annuler l’itinéraire" title="Annuler l’itinéraire" hidden')}
      ${press("stop-walk",icon("close")+'<span>Arrêter</span>','aria-label="Arrêter le trajet" title="Arrêter · Échap" aria-keyshortcuts="Escape"')}
    </div>
    <div id="rh-fork" hidden>Bifurcation · Garde ↑ et choisis avec ← ou →</div>
    <div id="rh-keys">Clic pour avancer · Glisser pour regarder · C Caméra · M Carte</div>`;
  by("navigation-runner").addEventListener("dblclick", () => control("camera", "center"));
  const seat = document.createElement("dialog");
  seat.id = "landscape-seat";
  seat.setAttribute("aria-label", "Pause dans le paysage");
  seat.innerHTML = `<div>
    <aside id="seat-camp" hidden aria-label="Mon bivouac">
      <div class="camp-row">
        <strong>Mon bivouac</strong>
        <div role="group" aria-label="Couleur de la tente">
          ${["Ocre","Sapin","Framboise"].map((name,i) => `<button data-fabric="${i}" aria-label="${name}" title="${name}" aria-pressed="${i===0}"></button>`).join("")}
        </div>
      </div>
      <small id="camp-note" role="status"></small>
      <div class="camp-row">
        <button data-camp="pitch">Installer ici</button>
        <button data-camp="fire" hidden>Allumer le feu</button>
        <button data-camp="sleep" hidden>Dormir jusqu’à l’aube</button>
      </div>
      <div class="camp-row">
        <button data-camp="pack" hidden>Replier</button>
        <button data-camp="reset" hidden>Heure réelle</button>
      </div>
    </aside>
    <p>Glisse pour regarder · Touche le paysage pour afficher les commandes</p>
    <section aria-label="Commandes de l’assise">
      <time></time>
      ${[1, 60, 600].map(rate => `<button data-rate="${rate}" aria-pressed="${rate === 60}">×${rate}</button>`).join("")}
      <button id="seat-tent" aria-controls="seat-camp" aria-expanded="false" aria-label="Bivouac">${icon("tent")}<span>Bivouac</span></button>
      <button id="seat-stand">Se relever</button>
    </section>
  </div><output id="seat-warning" hidden></output>`;
  body.append(seat);
  const controls = seat.firstElementChild;
  let timer, drag, fabric = 0, campError = "";
  const tent = by("seat-tent"), camp = by("seat-camp");
  const campButton = name => camp.querySelector(`[data-camp="${name}"]`);
  function showCamp(open) {
    camp.hidden = !open;
    tent.setAttribute("aria-expanded", String(open));
    campError = "";
    revealSeat();
  }
  function paintCamp(state) {
    if (!state) return;
    if (state.near) fabric = state.fabric;
    for (const b of camp.querySelectorAll("[data-fabric]"))
      b.setAttribute("aria-pressed", String(Number(b.dataset.fabric) === fabric));
    for (const b of seat.querySelectorAll("[data-rate]"))
      b.setAttribute("aria-pressed", String(Number(b.dataset.rate) === state.rate));
    const pitched = state.fabric != null;
    campButton("pitch").hidden = state.near;
    campButton("pitch").textContent = pitched ? "Déplacer ici" : "Installer ici";
    campButton("pack").hidden = !pitched;
    campButton("reset").hidden = !state.shifted;
    campButton("sleep").hidden = campButton("fire").hidden = !state.near;
    campButton("fire").disabled = !state.canLight && !state.lit;
    campButton("fire").textContent = state.lit ? "Éteindre le feu" : "Allumer le feu";
    const hint = !pitched ? "Choisis la couleur de ta tente."
      : !state.near ? `Ton bivouac est à ${dist(state.distance)}.`
      : !state.canLight ? "Feu éteint à cause de la météo."
      : state.shifted ? "Réveil au lever du soleil." : "Ton camp reste ici quand tu te relèves.";
    set("camp-note",campError || hint);
  }
  tent.onclick = () => {showCamp(camp.hidden); tick();};
  camp.onclick = e => {
    const button = e.target.closest("button");
    if (!button) return;
    const action = button.dataset.camp || "fabric";
    campError = "";
    if (action === "fabric") {
      fabric = Number(button.dataset.fabric);
      if (!live?.camp?.near) {paintCamp(live?.camp); return;}
    }
    const result = control("camp", {action, fabric});
    if (result.error) campError = result.error;
    else {
      paintCamp(result);
      if (action === "sleep") {
        seat.animate([{backgroundColor:"#07111b"},{backgroundColor:"transparent"}],
          {duration:matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 1250});
        showCamp(false);
        seat.focus();
      }
    }
    tick();
  };
  function revealSeat() {
    controls.hidden = false;
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (camp.hidden && !controls.contains(document.activeElement)) controls.hidden = true;
    }, 4500);
  }
  function stand() {
    clearTimeout(timer);
    drag = null;
    control("stand");
    seat.close();
  }
  seat.oncancel = e => { e.preventDefault(); if (camp.hidden) stand(); else { showCamp(false); seat.focus(); } };
  by("seat-stand").onclick = stand;
  seat.querySelectorAll("[data-rate]").forEach(button => {
    button.onclick = e => {
      control("sun-speed", Number(button.dataset.rate));
      for (const b of seat.querySelectorAll("[data-rate]")) b.setAttribute("aria-pressed", String(b === button));
      if (e.detail) button.blur();
      revealSeat();
    };
  });
  seat.onpointerdown = e => {
    if (e.target !== seat || !e.isPrimary) return;
    seat.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, y: e.clientY, moved: false };
  };
  seat.onpointermove = e => {
    if (!drag || !e.isPrimary) return;
    const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
    if (!drag.moved && Math.hypot(dx, dy) < 4) return;
    drag = { x: e.clientX, y: e.clientY, moved: true };
    control("gaze", [-dx * 0.2, dy * 0.2]);
  };
  seat.onpointerup = e => {
    if (!e.isPrimary) return;
    if (drag && !drag.moved) revealSeat();
    drag = null;
  };
  seat.onpointercancel = () => { drag = null; };
  const desktop = !body.hasAttribute("data-mobile") && desktopPanels(root);
  function setExpanded(button, open) {
    button.setAttribute("aria-expanded", String(open));
    button.querySelector("path").setAttribute("d", paths[open ? "minus" : button.dataset.symbol]);
    button.title = (open ? "Réduire" : "Afficher") + " · " + button.querySelector("span").textContent;
    button.setAttribute("aria-label", button.title);
  }
  const scenery = root.querySelector("#rh-scenery");
  function expandControls(open) {
    if (menu) panel();
    scenery.setAttribute("aria-expanded", String(open));
    scenery.querySelector("span").textContent = open ? "Paysage" : "Commandes";
  }
  scenery.onclick = (event) => {
    expandControls(scenery.getAttribute("aria-expanded") !== "true");
    if (event.detail) scenery.blur();
  };
  const narrowScreen = matchMedia("(max-width: 640px)");
  const touchView = body.hasAttribute("data-mobile") ? mobileView(key => activate("view:" + key)) : null;
  let mobileSheet;
  if (touchView) {
    root.querySelector("#rh-snap").textContent = "Sentiers";
    touchView.id = "rh-mobile-view";
    root.querySelector("#rh-views").append(touchView);
    const toggle = document.createElement("button");
    toggle.id = "rh-mobile-toggle";
    toggle.setAttribute("aria-expanded", "false");
    toggle.textContent = "Actions";
    toggle.onclick = () => {
      const open = root.toggleAttribute("data-expanded");
      by("viewport").toggleAttribute("data-sheet", open);
      toggle.setAttribute("aria-expanded", String(open));
      toggle.textContent = open ? "Réduire" : "Actions";
      panel();
    };
    const sheet = document.createElement("div");
    sheet.id = "rh-mobile";
    const tools = root.querySelector(".rh-tools");
    tools.prepend(toggle);
    const content = document.createElement("div");
    content.id = "rh-sheet-body";
    content.append(root.querySelector(".rh-stats"), root.querySelector(".rh-controls"), tools);
    sheet.append(content);
    mobileSheet = adventureSheet(sheet, content, by("viewport"), icon, () => menu, panel);
    root.append(sheet);
  }
  body.append(root);
  const pip = coursePip(by("rh-pip"), () => control("pause"), {
    colors, changeIntensity,
    readAdventure: () => call("now"),
    consume(kind, id) {
      const effect = actionEffect(live.quick, kind, id);
      const result = adventureCommand(kind, { id });
      tick();
      if (result.access && live?.quick?.busy) return "Accès au sac en cours";
      return effect;
    },
  });
  mountFullscreen(by("rh-fullscreen"));
  by("rh-options").addEventListener("click", event => {
    if (event.target.closest(".sound-toggle,#rh-fullscreen")) showOptions(false);
  });
  const bindings = new Map();
  const hands = mountHands(by("rh-hands"), adventureCommand, message => {
    if (message) {
      supplyNotice = message;
      supplyUntil = performance.now() + 3200;
    }
    tick();
  }, id => id ? by("av-quick").dispatchEvent(new CustomEvent("inspect-pocket", { detail: id })) : activate("gear"));
  hands.bindPockets(by("rh-slots"));
  const pages = mobileSheet && mobileActions(root, hands.cancel);
  const layout = hudLayout(root, hands.cancel, setExpanded);
  const adventure = adventureDesk(() => control("stop-walk"), step => {
    if (!mobileSheet) return;
    if (step === "free") return mobileSheet.fold(false);
    if (step < 3) return mobileSheet.fold(true);
    if ([3, 4, 7, 9, 10].includes(step)) {
      pages.show(step === 7 ? 0 : 2);
      if (step === 7) by("rh-sheet-body").setAttribute("data-compact", "");
      mobileSheet.fold(false);
    }
  }, hands.offer, tick);
  const mapTools = touchView && mobileMapTools(touchView);
  const dream = mountCampDream(
    departing => { adventureCommand(departing ? "camp-departure-skip" : "camp-view"); tick(); },
    () => { control("pause"); tick(); },
    () => { adventureCommand("cook", { id: "ration-cafe" }); tick(); },
    inside => { adventureCommand(inside ? "camp-inside" : "camp-dream"); tick(); },
  );
  const panorama = adventurePanorama(by("viewport"));
  const renderReadings = mountReadings(by("rh-readings"), true);
  const summary = root.querySelector("#rh-summary");
  const updateReadings = state => renderReadings(state, summary?.getAttribute("aria-expanded") === "false");
  by("help").querySelector(".help-card").insertAdjacentHTML("beforeend", adventureHelp);
  const dialog = by("rh-strategy");
  const kit = packEditor();
  // Rust can request a bag while it is still processing the terrain frame.
  window.addEventListener("trail-pack-open", () => queueMicrotask(() => {
    if (live && !root.hidden && !kit.open && !dialog.open && !raceMenuBlocked(live.free) && menu !== "bag") activate("bag");
  }));
  window.addEventListener("trail-pack-close", () => kit.close());
  const tools = document.createElement("button");
  tools.id = "rh-explore";
  tools.innerHTML = icon("layers") + "Outils";
  tools.setAttribute("aria-expanded", "false");
  by("traces-toggle").before(tools);
  function explore(open) {
    tools.setAttribute("aria-expanded", open);
    body.classList.toggle("rh-explore-open", open);
  }
  tools.onclick = () => explore(!body.classList.contains("rh-explore-open"));
  let live,
    route,
    key,
    drawn,
    menu = "",
    planFrame,
    resume,
    choice;

  let rows = "",
    lastMessage = "",
    until = 0;
  function packActions() {
    return JSON.parse(window.pyren3dActionsInfo?.() || "{}").buttons || [];
  }
  const incidents = soloPanel(root, call, tick);
  let snapshot, previousIncidents, lastRun, solo;
  const log = by("rh-journal");
  let count = -1, lastTime = 0, alerts = [], shortcuts = new Map();
  const journal = mountJournal(log, {
    categories: ["me", "decisions", "actions", "race", "weather"],
    actionFor: e => (e.pending || e.lamp) && live?.free
      ? {incident:true, label:e.lamp ? "Gérer la frontale" : "Prendre une décision"}
      : shortcuts.get(e.id),
    activate: (e, action) => action.incident ? incidents.open(live,e) : runQuick("quick:" + action.key),
  });
  function paintJournal(s, actions) {
    log.hidden = s.ready || s.finished;
    if (log.hidden) return;
    let entries;
    const signature = snapshot && JSON.stringify([snapshot.raceEvents, snapshot.feed, s.free]);
    if (count !== s.events || s.time < lastTime || signature !== previousIncidents) {
      previousIncidents = signature;
      const events = call("journal");
      if (!Array.isArray(events)) return;
      count = s.events;
      entries = soloJournal(events, snapshot, !s.finished);
      alerts = recentAlerts(entries);
      shortcuts.clear();
    }
    let changed = false;
    for (const item of alerts) {
      const action = soloShortcut(item, s, actions);
      const old = shortcuts.get(item.id);
      if (old?.key === action?.key && old?.label === action?.label) continue;
      if (action) shortcuts.set(item.id, action);
      else shortcuts.delete(item.id);
      changed = true;
    }
    if (entries) journal.update(entries);
    else if (changed) journal.refresh();
    lastTime = s.time;
  }
  let slotLayout = "", supplyNotice = "", supplyUntil = 0;
  function paintQuick(s, buttons, actions) {
    if (s.adventure) pocketKeys(actions, bindings);
    hands.paint(s);
    const river = riverAction(s, buttons);
    by("rh-river").hidden = !river;
    if (river) set("rh-river-action", river);
    const bar = by("rh-quick");
    const follow = followAction(s);
    const slots = Object.entries(actions);
    by("rh-gear").hidden = !s.adventure;
    by("rh-camp-kit").hidden = !s.adventure || !s.quick?.shelter;
    bar.hidden = !s.adventure && !follow && !slots.length;
    if (bar.hidden) return;
    const auto = by("rh-follow");
    auto.hidden = !follow;
    if (follow && auto.getAttribute("aria-label") !== follow.label) {
      auto.setAttribute("aria-label", follow.label);
      auto.firstElementChild.innerHTML = icon(follow.icon);
    }
    // Keep focus and pointer capture through the frequent state refreshes.
    const layout = slots.map(([id, slot]) => id + slot.art + slot.kind + slot.key + (slot.itemId || "")).join("/");
    if (layout !== slotLayout) {
      by("rh-slots").innerHTML = slots.map(([id, slot]) => quickButton(id, slot)).join("");
      if (s.adventure && s.quick?.equipment) drawPocketItems(by("rh-slots"), s.quick.equipment);
      slotLayout = layout;
    }
    for (const [id, slot] of slots) {
      const button = by("rh-quick-" + id);
      if (button.getAttribute("aria-label") !== slot.label) button.setAttribute("aria-label", slot.label);
      if (slot.itemId && button.title !== slot.label) button.title = slot.label;
      button.toggleAttribute("data-risk", !!(slot.item?.untreated && slot.item.waterMl));
      const current = s.vitals?.current;
      button.toggleAttribute("data-need", !!s.adventure && slot.enabled &&
        ((slot.kind === "eat" && current?.carbs <= 250) ||
         (slot.kind === "drink" && current?.water <= -1000 && !s.vitals.dilution)));
      if (button.lastElementChild.textContent !== slot.badge) button.lastElementChild.textContent = slot.badge;
      button.toggleAttribute("disabled", !slot.enabled && !slot.handBlocked);
      button.toggleAttribute("data-hand-lock", !!slot.handBlocked);
      if (!s.adventure && slot.kind !== "water" && slot.kind !== "food" && button.ariaPressed !== String(slot.worn)) {
        button.ariaPressed = String(slot.worn);
      }
      button.classList.toggle("rh-changing", slot.progress != null);
      if (slot.progress != null) button.style.setProperty("--done", slot.progress * 100 + "%");
    }
  }

  function runQuick(action) {
    if (dialog.open || by("rh-quick").hidden || raceMenuBlocked(live.free)) return;
    if (action === "follow") {
      const follow = followAction(live);
      if (follow) control(follow.control);
      return;
    }
    const slot = quickActions(live, live.adventure ? [] : packActions())[action.slice("quick:".length)];
    if (slot?.handBlocked) {
      const verb = { drink: "boire", eat: "manger", battery: "changer la pile", blanket: "déplier la couverture", fill: "remplir" }[slot.kind];
      if (verb && hands.offer(by("rh-quick-" + action.slice(6)),
          { op: slot.kind, id: slot.itemId }, slot.item?.name || slot.badge, verb, slot.handBlocked)) return;
      supplyNotice = slot.handBlocked;
      supplyUntil = performance.now() + 2200;
      return tick();
    }
    if (!slot?.enabled) return;
    if (live.adventure) {
      if (hands.menu.open) return;
      try {
        if (slot.kind === "inspect") return hands.inspect(by("rh-quick-" + action.slice(6)), slot.itemId);
        const result = adventureCommand(slot.kind, { id: slot.itemId });
        supplyNotice = result.access ? "Accès au sac en cours" : actionEffect(live.quick, slot.kind, slot.itemId) || {
          battery: "Batterie remplacée",
          blanket: "Couverture dépliée",
          cup: "Eau du refuge · absorption en cours",
          fill: "Remplissage en cours",
        }[slot.kind];
      } catch (error) {
        supplyNotice = error.message;
      }
      supplyUntil = performance.now() + 3200;
      return tick();
    }
    const reply = call("use", undefined, { kind: slot.kind, index: slot.index });
    if (reply.error) {
      panel("bag");
      paintPack(reply.error);
    }
    tick();
  }
  function paintPack(error) {
    const p = call("pack");
    if (p.error) return;
    const buttons = packActions();
    const actions = Object.fromEntries(buttons.map(b => [b.key, {
      label: b.label,
      detail: b.progress == null ? b.state : "En cours",
      enabled: b.enabled && b.progress == null,
    }]));
    set("rh-weight", num(p.kg, 2) + " kg");
    const thermal = by("rh-comfort");
    thermal.dataset.state = p.comfort || "";
    const text = p.comfort
      ? `${comfortLabels[p.comfort]} · ${advice[p.comfort]}`
      : "Bilan thermique indisponible";
    set("rh-comfort", text);
    if (error) {
      lastMessage = error;
      until = performance.now() + 3600;
    }
    const message = p.paused
      ? "Reprends la course pour agir."
      : performance.now() < until
        ? lastMessage
        : p.busy
          ? "Action en cours…"
          : "";
    const status = by("rh-pack-status");
    status.hidden = !message;
    set("rh-message", message);
    const undo = by("rh-undo");
    undo.hidden = !p.busy || p.paused;
    if (undo.hidden) set("rh-undo", "Annuler");
    const next = packRows(p, actions);
    const list = by("rh-inventory");
    if (rows !== next && !list.querySelector("button:active")) {
      const was = list.contains(document.activeElement) && document.activeElement.dataset.h;
      rows = next;
      const scroll = list.scrollTop;
      list.innerHTML = next;
      list.scrollTop = scroll;
      if (was) list.querySelector(`[data-h="${was}"]`)?.focus({ preventScroll: true });
    }
  }
  function drawIntensity(value) {
    set("rh-target", value + " %");
    updateSlider(by("rh-power"), value);
  }
  function changeIntensity(value, commit = true) {
    if (!call("intensity", value, { commit }).error) drawIntensity(value);
  }
  by("rh-power").oninput = (e) => changeIntensity(e.target.valueAsNumber, false);
  by("rh-power").onchange = (e) => changeIntensity(e.target.valueAsNumber);
  by("rh-trial").oninput = (e) => project(e.target.valueAsNumber);
  document.addEventListener("input", (e) => {
    const el = e.target;
    if (el.dataset.intensity === "alert")
      el.closest(".so-effort").querySelector("output").textContent = el.value + " %";
  });
  document.addEventListener("change", (e) => {
    const el = e.target;
    if (el.matches("input[data-intensity]")) changeIntensity(el.valueAsNumber);
  });
  let explainedAt;
  function paintEffort() {
    if (explainedAt === live.time) return;
    const d = call("effort");
    if (d.error) return;
    by("rh-analysis").innerHTML = effortMarkup(d, live.adventure);
    explainedAt = live.time;
  }
  function paintAthlete(s) {
    const zone = s.actual || 0;
    set(
      "rh-athlete-now",
      `${num(s.hr)} bpm · ${pulseBand(s)} · Effort ${num(100 * s.effort)} %`,
    );
    const card = by("rh-athlete-card");
    if (card.dataset.zone !== String(zone)) {
      card.dataset.zone = zone;
      card
        .querySelectorAll(".ath-zone")
        .forEach((row) => row.classList.toggle("is-current", Number(row.dataset.zone) === zone));
    }
  }
  function showOptions(open) {
    by("rh-options").hidden = !open;
    by("rh-more").setAttribute("aria-expanded", String(open));
  }
  let defaultReadings = false;
  function panel(name = "", automatic = false) {
    defaultReadings = automatic && name === "state";
    const runner = by("rh-runner");
    const soloToggle = (key) => root.querySelector('#solo-live .solo-state [data-h="' + key + '"]');
    if (name === "state" && live?.adventure) updateReadings(localReadings(live));
    if (name === "athlete") {
      const result = call("athlete");
      const card = by("rh-athlete-card");
      delete card.dataset.zone;
      if (result.html) card.innerHTML = result.html;
      else card.textContent = result.error || "Profil indisponible.";
      paintAthlete(live);
      runner.hidden = false;
      by("rh-athlete-scroll").scrollTop = 0;
      runner.querySelector("button").focus({ preventScroll: true });
    } else {
      if (menu === "athlete" && !name && runner.contains(document.activeElement))
        (soloToggle("athlete") || by("rh-stats")).focus({ preventScroll: true });
      runner.hidden = true;
      by("rh-athlete-card").replaceChildren();
    }
    const closingEffort =
      menu === "effort" && !name && by("rh-explain").contains(document.activeElement);
    by("rh-explain").hidden = name !== "effort";
    if (name === "effort") {
      explainedAt = null;
      paintEffort();
      by("rh-analysis").scrollTop = 0;
      by("rh-explain").querySelector("button").focus({ preventScroll: true });
    } else if (closingEffort) (soloToggle("effort") || by("rh-effort")).focus({ preventScroll: true });
    for (const [k, id] of Object.entries(drawers)) {
      const toggle = by("rh-" + k), content = by(id);
      if (!name && menu === k && content.contains(document.activeElement))
        toggle.focus({ preventScroll: true });
      content.hidden = k !== name && !(root.dataset.view === "adventure" && (k === "state" || k === "stats"));
      toggle.setAttribute("aria-expanded", k === name);
    }
    menu = name;
    by("rh-speeds").hidden = name !== "speed";
    showOptions(name === "more");
    by("rh-pack").hidden = name !== "bag";
    if (name === "bag") {
      by("rh-pack-status").hidden = true;
      until = 0;
      set("rh-undo", "Annuler");
      paintPack();
      by("rh-inventory").scrollTop = 0;
    }
    body.classList.toggle("rh-packed", name === "bag" || name === "effort" || name === "athlete");
    for (const k of ["bag", "speed", "effort", "athlete"])
      (soloToggle(k) || by("rh-" + k)).setAttribute("aria-expanded", name === k);
  }
  function project(z) {
    choice = z;
    updateSlider(by("rh-trial"), z);
    set("rh-trial-label", "Intensité · " + z + " %");
    set("rh-preview-zone", "");
    cancelAnimationFrame(planFrame);
    set("rh-apply", (resume ? "Reprendre" : "Valider") + " à " + z + " %");
    set("rh-projected", "Calcul de la suite…");
    for (const id of ["rh-weather-row", "rh-events", "rh-stock"]) by(id).replaceChildren();
    const snapshot = live;
    function step(cmd) {
      const plan = call(cmd, z);
      if (plan.waiting) planFrame = requestAnimationFrame(() => step("next"));
      else renderPlan(snapshot, plan);
    }
    planFrame = requestAnimationFrame(() => step("plan"));
  }
  window.holdForJournal = () => {
    const held = call("pause");
    if (held.resume) return () => call("resume");
    return null;
  };
  function openStrategy() {
    const held = call("pause");
    if (held.error) return;
    clearEta();
    resume = held.resume;
    live = call("now");
    panel();
    set("rh-title", live.name || "Sortie libre");
    by("rh-remaining").innerHTML =
      `<b>${km(live.distance)} parcourus</b><span>${live.length ? dist(Math.max(0, live.length - live.cursor)) + " restants · D+ " + num(remaining(route.profile, live.cursor)) + " m" : "Altitude " + num(live.alt) + " m"}</span>`;
    by("rh-plot").innerHTML = graph(route, live.cursor, true);
    by("rh-stops").innerHTML =
      upcoming(route, live.cursor)
        .map((p) => row(p.icon, p.title, "dans " + dist(p.m - live.cursor)))
        .join("") || "Aucun point à venir sur ce tracé.";
    dialog.showModal();
    by("rh-plot").parentElement.scrollTop = 0;
    project(live.intensity);
  }
  function closeStrategy(apply = false, abort = false) {
    cancelAnimationFrame(planFrame);
    call("cancel");
    if (apply) changeIntensity(choice);
    dialog.close();
    if (resume && !abort) call("resume");
    if (solo && !abort) {
      const plan = by("rh-plan");
      (plan.closest("[hidden]") ? root.querySelector("#solo-live [data-pane][aria-pressed=true]") : plan)
        .focus({ preventScroll: true });
    } else by("rh-plan").blur();
  }
  dialog.oncancel = (e) => {
    e.preventDefault();
    closeStrategy();
  };
  function showViews(open) {
    by("rh-view-list").hidden = !open;
    by("rh-view-toggle").setAttribute("aria-expanded", open);
  }
  function activate(action) {
    // Options can sit above either instrument panel without replacing it.
    if (live?.adventure && (!menu || menu === "state" || menu === "stats")) {
      if (action === "more") return showOptions(by("rh-options").hidden);
      if (!by("rh-options").hidden) showOptions(false);
      if (action === "layout") return layout.start();
    }
    if (action === "incidents") {
      panel();
      return incidents.open(live);
    }
    if (action === "feedback") {
      panel();
      return by("feedback-open").click();
    }
    if (action === "gear" || action === "camp-kit") {
      if (!live.adventure || document.querySelector("dialog[open]")) return;
      by("av-quick").querySelector('[data-av="pack"]').click();
      if (action === "camp-kit") by("av-dialog").querySelector(".av-camp-heading")?.focus();
      return;
    }
    if (action === "sit") {
      showViews(false);
      if (!control("sit").seated) return;
      showCamp(false);
      tent.hidden = !!live.adventure;
      for (const b of seat.querySelectorAll("[data-rate]")) {
        b.hidden = !!live.adventure;
        b.setAttribute("aria-pressed", String(b.dataset.rate === "60"));
      }
      seat.showModal();
      seat.focus();
      revealSeat();
      return tick();
    }
    if (action === "views") {
      if (live?.adventure && !touchView && menu === "weather") panel();
      return showViews(by("rh-view-list").hidden);
    }
    if (action.startsWith("view:")) {
      showViews(false);
      control("camera", action.slice(5));
      return tick();
    }
    if (action === "river") {
      if (dialog.open || raceMenuBlocked(live.free) || !riverAction(live, packActions())) return;
      call("use", undefined, { kind: "river" });
      return tick();
    }
    if (action === "follow" || action.startsWith("quick:")) return runQuick(action);
    if (action === "bag" && live.discovery) return;
    if (action === "bag" && live.ready) {
      panel();
      return kit.edit();
    }
    if (action === "plan" && (live.discovery || live.ready)) return;
    if (action.startsWith("use:")) {
      const [, kind, index] = action.split(":");
      const reply = call("use", undefined, { kind, index: Number(index) });
      paintPack(reply.error);
      return;
    }
    if (Object.hasOwn(drawers, action) || ["speed", "more", "bag", "effort", "athlete"].includes(action))
      return panel(menu === action ? "" : action);
    if (/^s\d$/.test(action)) control("mult", action[1]);
    switch (action) {
      case "layout":
        panel();
        return layout.start();
      case "online":
        panel("");
        return by("mp-toggle")?.click();
      case "cancel-action":
        if (read("rh-undo") !== "Confirmer") return set("rh-undo", "Confirmer");
        call("use", undefined, { kind: "cancel-stop" });
        set("rh-undo", "Annuler");
        clearEta();
        paintPack();
        return;
      case "plan":
        return openStrategy();
      case "apply":
        return closeStrategy(true);
      case "cancel":
        return closeStrategy();
      case "home":
      case "pause":
      case "end":
        control(action);
        break;
      case "auto":
      case "ask":
        control("gestion", action === "ask" ? "demander" : "auto");
        return;
      case "pause-walk":
      case "resume-route":
      case "cancel-route":
      case "stop-walk":
      case "snap":
      case "reset":
      case "last":
        control(action);
        break;
      case "search":
        by("summit-query").focus();
        break;
      case "help":
        by("help-open").click();
        break;
      case "settings":
        by("reglages-toggle").click();
        break;
    }
    if (menu !== "state") panel();
  }
  root.addEventListener("click", (e) => {
    const button = e.target.closest("[data-h]");
    if (!button) return;
    e.stopPropagation();
    if (e.detail && !dialog.open && !solo) button.blur();
    activate(button.dataset.h);
  });
  document.addEventListener(
    "pointerdown",
    (e) => {
      if (layout.open) return;
      if (menu !== "more" && !by("rh-options").hidden && !e.target.closest("#rh-more,#rh-options"))
        showOptions(false);
      if (!by("rh-view-list").hidden && !e.target.closest("#rh-view-toggle, #rh-view-list")) showViews(false);
      if (menu && menu !== "state" && !root.contains(e.target) && !e.target.closest?.("#av-compass .av-dial")) panel();
      if (
        ![tools, by("traces-toggle"), by("trails-toggle"), by("mp-toggle"), by("profil-pill")].some(
          (el) => el?.contains(e.target),
        )
      )
        explore(false);
    },
    true,
  );
  window.addEventListener(
    "keydown",
    (e) => {
      if (layout.open) return;
      if (e.target.closest?.("#av-wing")) return;
      if (dream.key(e)) return;
      if (seat.open) {
        e.stopImmediatePropagation();
        if (e.key === "Tab") revealSeat();
        if (live?.adventure && e.code === "Space" && e.target === seat && !e.repeat) {
          e.preventDefault();
          control("pause");
          stand();
          tick();
        }
        return;
      }
      if (document.body.hasAttribute("data-race-shot")) return;
      if (kit.open) {
        e.stopImmediatePropagation();
        if (e.code === "KeyO" || e.code === "KeyB") kit.close();
        return;
      }
      if (e.target.closest?.("#feedback, #prairie-climb, #alpine-school, #wing-school")) return;
      if (e.key === "Escape" && !by("rh-view-list").hidden) {
        e.preventDefault();
        e.stopImmediatePropagation();
        showViews(false);
        by("rh-view-toggle").focus();
        return;
      }
      if (e.key === "Escape" && body.classList.contains("rh-explore-open")) {
        explore(false);
        return;
      }
      if (!live || e.altKey || e.ctrlKey || e.metaKey || e.isComposing) return;
      const bagKey = e.code === "KeyB" || e.code === "KeyO";
      if (root.hidden) return;
      if (dialog.open || hands.menu.open || incidents.dialog.open || e.target.closest?.(".gauge-detail")) {
        e.stopImmediatePropagation();
        return;
      }
      if (
        e.target.matches('input[type="range"]') &&
        [
          "ArrowRight",
          "ArrowLeft",
          "ArrowUp",
          "ArrowDown",
          "Home",
          "End",
          "PageUp",
          "PageDown",
        ].includes(e.key)
      ) {
        e.stopImmediatePropagation();
        return;
      }
      if (e.target.closest('input:not([type="range"]),textarea,select,[contenteditable=true]'))
        return;
      const inPanel = e.target.closest(
        "#reglages-drawer,#explore-weather,#traces-panel,#mp-panel,#discover-panel,#dest-card,#realiste-card,#fantome-pop",
      );
      // Own both shortcuts during a race, even while a decision blocks the
      // inventory. Otherwise the viewer opens preparation or changes Trail mode.
      if (bagKey) {
        e.stopImmediatePropagation();
        if (inPanel) return;
        e.preventDefault();
        if (e.repeat) return;
        if (raceMenuBlocked(live.free)) return;
        return activate(live.adventure ? "gear" : "bag");
      }
      if (inPanel || raceMenuBlocked(live.free)) return;
      if (live.adventure && e.key.toLowerCase() === "m" && !document.querySelector("dialog[open]")) {
        e.preventDefault();
        e.stopImmediatePropagation();
        if (!e.repeat && !live.journal?.sight && !live.journal?.room) document.getElementById("av-compass")?.dispatchEvent(new Event("av-toggle-map"));
        return;
      }
      const handKey = /^(?:Digit|Numpad)([12])$/.test(e.code);
      if (live.adventure && (handKey || (e.shiftKey && /^Digit[34]$/.test(e.code))) &&
          hands.shortcut(Number(e.code.at(-1)) - 1, e.repeat)) {
        e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      if (live.quick && !e.shiftKey && !["bag", "more", "athlete", "effort"].includes(menu)) {
        const digit = /^(?:Digit|Numpad)([03-9])$/.exec(e.code)?.[1];
        const shortcut = digit && by("rh-slots").querySelector(`[aria-keyshortcuts="${digit}"]`);
        if (shortcut) {
          e.preventDefault();
          e.stopImmediatePropagation();
          if (!e.repeat && !shortcut.disabled) activate(shortcut.dataset.h);
          return;
        }
      }
      if ((!live.discovery || live.adventure) && ["KeyJ", "KeyK"].includes(e.code)) {
        e.preventDefault();
        e.stopImmediatePropagation();
        changeIntensity(
          Math.min(100, Math.max(0, +by("rh-power").value + (e.code === "KeyK" ? 1 : -1))),
        );
        return;
      }
      const terrain = e.target === body || e.target.tagName === "CANVAS";
      let action = e.key === "Tab" && !live.discovery && !live.ready && terrain && !e.shiftKey && !menu ? "plan" : null;
      if (e.key === "Escape" && !by("rh-options").hidden) {
        action = "more";
      } else if (e.key === "Escape" && live.adventure && !menu && !document.querySelector("dialog[open]")) {
        const back = root.querySelector('#party-actions:not([hidden]) .party-back, #av-expedition [data-action="back"]');
        if (back?.getClientRects().length) {
          e.preventDefault();
          e.stopImmediatePropagation();
          if (!e.repeat) back.click();
          return;
        }
      } else if (e.key === "Escape" && menu) {
        if (menu === "state" && live.walkRemaining != null) return;
        action = menu;
      }
      if (!action) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (!e.repeat) activate(action);
    },
    true,
  );
  // Separate, time-sliced simulation. Wait for the slider to settle and
  // discard obsolete jobs when the route, intensity or equipment changes.
  let etaFrame, etaTimer, etaKey, etaTime;
  function clearEta() {
    clearTimeout(etaTimer);
    cancelAnimationFrame(etaFrame);
    if (etaKey) call("eta-clear");
    etaKey = null;
  }
  function updateEta(s) {
    const line = by("rh-eta");
    line.hidden = !s.auto || !s.length || s.finished;
    if (line.hidden || !s.free) return clearEta();
    const id = [key, s.intensity, s.events].join("/");
    if (etaKey === id && s.time >= etaTime && s.time - etaTime < 120) return;
    if (etaKey !== id) set("rh-eta-time", "Calcul…");
    clearEta();
    etaKey = id;
    etaTime = s.time;
    function slice(cmd) {
      const result = call(cmd);
      if (result.waiting) {
        etaFrame = requestAnimationFrame(() => slice("eta-next"));
        return;
      }
      line.firstElementChild.textContent = result.stop != null ? "Arrêt prévu" : "Arrivée estimée";
      set(
        "rh-eta-time",
        result.arrival != null
          ? local(result.arrival)
          : result.stop != null
            ? km(result.stop)
            : "Indisponible",
      );
    }
    etaTimer = setTimeout(() => slice("eta"), 320);
  }
  function paintPause(s) {
    const pause = by("rh-pause"),
      label = s.ready ? "Démarrer" : s.paused ? "Reprendre" : "Pause";
    if (pause.dataset.label !== label) {
      pause.dataset.label = label;
      pause.title = label + " · Espace";
      pause.setAttribute("aria-label", label);
      pause.innerHTML = icon(s.ready || s.paused ? "play" : "pause") + (s.ready ? "Démarrer" : "");
    }
  }
  function paintEffortGauge(s) {
    drawIntensity(s.intensity);
    const load = Math.round(s.effort * 100);
    set("rh-load", load + " %");
    set("rh-band", pulseBand(s));
    const meter = by("rh-meter");
    meter.setAttribute("aria-valuenow", load);
    meter.setAttribute("aria-valuetext", load + " % · " + read("rh-band"));
    if (meter.dataset.thresholds !== s.thresholds.join(",")) {
      meter.dataset.thresholds = s.thresholds.join(",");
      const bounds = s.thresholds.slice(0, 5);
      meter.title =
        "Réserve cardiaque · " +
        bounds.map((x, i) => "Z" + (i + 1) + " à " + num(x * 100, 1) + " %").join(" · ");
      meter.querySelectorAll("i").forEach((el) => el.remove());
      for (const edge of bounds) {
        const tick = document.createElement("i");
        tick.style.left = edge * 100 + "%";
        meter.append(tick);
      }
    }
    meter.firstElementChild.style.width = 100 * s.effort + "%";
    meter.parentElement.style.setProperty("--zone", colors[s.actual]);
  }
  function paintShared(s) {
    root.toggleAttribute("data-map", s.camera === "map");
    const aerial = !!s.adventure && s.camera === "map";
    mobileSheet?.map(aerial);
    mapTools?.(aerial);
    set("rh-keys", s.map2d ? "Clic pour marcher · Glisser pour explorer · Molette pour zoomer · M Carte"
      : s.camera === "map" && s.adventure
      ? "Lieu visité pour le rejoindre · Glisser pour explorer · M Retour"
      : s.camera === "map" && s.discovery && !s.adventure
      ? "Sommet ou refuge pour se téléporter · Terrain pour marcher · M Retour"
      : "Clic pour avancer · Glisser pour regarder · C Caméra · M Carte");
    set("rh-view-label", s.adventure ? adventureViews[s.camera] : s.camera === "map" ? "Caméra" : cameraNames[s.camera]);
    const cameraToggle = by("rh-view-toggle");
    const cameraTitle = s.adventure ? "Changer de caméra · " + adventureViews[s.camera] + " · C" : "Changer de caméra · C";
    if (cameraToggle.title !== cameraTitle) {
      cameraToggle.title = cameraTitle;
      cameraToggle.setAttribute("aria-label", cameraTitle);
    }
    for (const b of by("rh-view-list").children)
      b.setAttribute("aria-pressed", b.dataset.h === "view:" + s.camera);
    if (touchView) {
      if (touchView.value !== s.camera) touchView.value = s.camera;
    }
    by("rh-center").hidden = s.map2d ? false : touchView
      ? aerial && s.following !== false
      : s.camera !== "free" && s.camera !== "map" && !(s.adventure && s.camera === "drone");
    by("rh-fork").hidden = !s.fork || !!s.auto || !!s.paused || !!s.ready;
    const discovery = !!s.discovery;
    const preparing = discovery || !!s.ready;
    const bag = by("rh-bag");
    by("rh-feedback").hidden = !s.adventure;
    bag.hidden = discovery;
    bag.setAttribute("aria-controls", preparing ? "rh-kit" : "rh-pack");
    if (preparing) bag.setAttribute("aria-haspopup", "dialog");
    else bag.removeAttribute("aria-haspopup");
    const compactClock = s.adventure && touchView && narrowScreen.matches;
    by("rh-adv-clock").hidden = !s.adventure;
    if (s.adventure) {
      const { hour, light } = adventureClock(s.scene, s.daylightS, compactClock);
      set("rh-adv-hour", s.season && !compactClock ? hour + " · " + s.season : hour);
      set("rh-daylight", s.daylightS > 0 ? light : "");
    }
    if (!s.adventure) set("rh-timer", elapsed(Math.floor(s.time)));
    by("rh-plan").hidden = preparing;
    by("rh-pause").hidden = discovery && !s.adventure;
    if (!by("rh-pause").hidden) paintPause(s);
    const canSetSpeed = !s.ready && !s.adventure;
    by("rh-speed").hidden = !canSetSpeed;
    if (!canSetSpeed && menu === "speed") panel();
    if (canSetSpeed) {
      set("rh-mult", "×" + speeds[s.speed]);
      for (const b of by("rh-speeds").children)
        b.setAttribute("aria-pressed", +b.dataset.h[1] === s.speed);
    }
    by("rh-timer").hidden = !!s.ready || !!s.adventure;
    if (!s.adventure)
      set("rh-route-label", discovery ? "Exploration" : s.length ? dist(Math.max(0, s.length - s.cursor)) + " restants" : "Parcours");
    if (!s.adventure) set("rh-covered", dist(s.distance));
    set("rh-elevation", num(s.alt) + " m");
    if (discovery && !s.adventure) by("rh-quick").hidden = true;
    const { snapped: on, snapAvailable, report } = s.metrics;
    by("rh-last").hidden = !s.ready || !report;
    root.querySelector('[data-h="end"]').hidden = preparing;
    by("rh-snap").hidden = !snapAvailable;
    by("rh-snap").setAttribute("aria-pressed", on);
    const w = s.weather;
    const sky = by("rh-sky"), symbol = weatherIcon(w?.label);
    if (sky.dataset.symbol !== symbol) {
      sky.dataset.symbol = symbol;
      sky.innerHTML = icon(symbol);
    }
    set("rh-temp", w ? num(w.temp) + " °C" : "Indisponible");
    set("rh-wind", w ? num(w.wind) + " km/h" : "Indisponible");
    if (!s.adventure) set("rh-hour", local(s.scene));
    const detail = s.adventure
      ? document.getElementById("meteo-source")?.textContent
      : document.querySelector("#meteo-pill .mp-note")?.textContent;
    set("rh-condition", [compactClock && s.season, w?.label, detail].filter(Boolean).join(" · "));
  }
  function paintDiscovery(s) {
    by("rh-sit").hidden = s.adventure || !s.canSit;
    if (seat.open) {
      seat.querySelector("time").textContent = local(s.scene);
      const warning = by("seat-warning");
      const message = seatWarning(s);
      if (warning.textContent !== message) warning.textContent = message;
      warning.hidden = !message;
      paintCamp(s.camp);
    }
    const stop = by("rh-stop-walk");
    const banner = walkBanner(s);
    stop.hidden = !banner;
    if (banner) {
      set("rh-walk-name", banner.name);
      // Wrap between metrics, keeping each elevation and its unit together.
      set("rh-walk-left", s.adventure && !banner.resume
        ? banner.detail.split(" · ").map(part => part.replaceAll(" ", "\u00a0")).join("\u00a0· ")
        : banner.detail);
      stop.toggleAttribute("data-detour", banner.resume);
      by("rh-resume-route").hidden = !banner.resume;
      by("rh-cancel-route").hidden = !banner.resume;
      const halt = stop.querySelector('[data-h="stop-walk"]');
      halt.hidden = !banner.active;
      const label = banner.resume ? "Arrêter le détour" : s.adventure ? "Arrêter le guidage" : "Arrêter le trajet";
      if (halt.getAttribute("aria-label") !== label) {
        halt.querySelector("span").textContent = s.adventure && !banner.resume ? label : "Arrêter";
        halt.setAttribute("aria-label", label);
        halt.title = label + " · Échap";
      }
      const progress = by("rh-journey");
      progress.hidden = banner.resume || !s.adventure || !(s.walkTotal > 0);
      if (!progress.hidden) {
        progress.max = s.walkTotal;
        progress.value = Math.max(0, s.walkTotal - s.walkRemaining);
      }
      const button = by("rh-walk-pause");
      const action = s.walkPaused ? "Reprendre" : "Pause";
      if (button.getAttribute("aria-label") !== action) {
        button.setAttribute("aria-label", action);
        button.title = action + " · Espace";
        button.innerHTML = icon(s.walkPaused ? "play" : "pause");
      }
    }
    set("rh-ridge-alt", num(s.alt) + " m");
    set("rh-ridge-distance", dist(s.distance));
    if (!s.adventure) {
      set("rh-name", s.swimming ? "Nage libre" : "Exploration libre");
      set("rh-left", "Choisis un point à rejoindre, même hors sentier.");
      set("rh-up", "");
    }
    set("rh-alt", num(s.alt) + " m");
    const recording = s.journal?.recording;
    set("rh-climb", s.adventure && !recording ? "·" : num(recording?.up ?? s.ascent) + " m");
    set("rh-distance", s.adventure && !recording ? "·" : dist(recording?.meters ?? s.distance));
    set("rh-terrain", s.metrics.terrain || "Terrain libre");
    const points = s.adventure ? "" : s.metrics.history || "";
    const history = by("rh-history");
    history.style.display = points.trim().includes(" ") ? "block" : "none";
    history.firstElementChild.setAttribute("points", points);
    by("rh-walk").parentElement.hidden = !!s.adventure && !s.swimming;
    set("rh-walk", s.swimming ? "Brasse" : s.velocity ? "En mouvement" : "À l’arrêt");
    set("rh-slope", s.swimming ? (s.velocity ? s.metrics.paceOrSlope + " /100 m" : "Sur place") : [s.metrics.paceOrSlope, slopePercent(s)].filter(Boolean).join(" · "));
    set("rh-velocity", num(s.velocity * 3.6, 1) + " km/h");
    set("rh-move-help", s.map2d ? (touchView
      ? "Touche la carte pour avancer. Glisse pour explorer, pince pour zoomer."
      : "Clique sur la carte pour avancer. Glisse pour explorer, utilise la molette pour zoomer.")
      : body.hasAttribute("data-mobile")
      ? "Touche le terrain pour avancer. Glisse pour déplacer la caméra."
      : s.adventure ? "Clic pour avancer, ZQSD ou flèches pour marcher. J et K règlent l’intensité."
      : "Clic pour avancer, ZQSD ou flèches · Maj pour " + (s.swimming ? "accélérer" : "courir"));
    if (s.adventure) {
      paintQuick(s, [], quickActions(s, []));
      const feedback = s.fall || (performance.now() < supplyUntil ? supplyNotice : s.stumbleReason || hungerWarning(s) || s.footing || "");
      by("rh-limit").hidden = !feedback;
      set("rh-limit", feedback);
      paintAdventure(s, { set, read, num, mobile: !!touchView });
      if (touchView) set("rh-mini-speed", read("rh-current-pace"));
      updateReadings(localReadings(s));
    }
  }
  function paint(s) {
    const hunger = hungerWarning(s) && !s.paused ? s.vitals.hunger.level : 0;
    root.style.setProperty("--hunger", String(hunger));
    root.toggleAttribute("data-falling", Boolean(s.fall));
    root.toggleAttribute("data-stumble", Boolean(s.stumbleReason && !s.fall));
    paintShared(s);
    if (!s.discovery || s.adventure) {
      paintEffortGauge(s);
      if (menu === "effort") paintEffort();
    }
    if (s.discovery) return paintDiscovery(s);
    const nextKey = [s.name, s.length].join("/");
    if (key !== nextKey) {
      key = nextKey;
      route = s.length ? call("route") : null;
      drawn = null;
      set("rh-name", s.name || "Départ libre");
    }
    const showLive = !s.ready && route;
    if (!showLive) updateEta(s);
    if (!showLive && drawn !== Math.floor(s.cursor / 10)) {
      drawn = Math.floor(s.cursor / 10);
      by("rh-profile").innerHTML = graph(route, s.cursor);
    }
    const left = Math.max(0, s.length - s.cursor);
    set(
      "rh-left",
      s.finished
        ? "Arrivée"
        : s.length
          ? dist(left) + " restants"
          : dist(s.distance) + " parcourus",
    );
    set(
      "rh-up",
      s.length
        ? "D+ " + num(remaining(route.profile, s.cursor)) + " m"
        : "Alt. " + num(s.alt) + " m",
    );
    for (const b of by("rh-options").querySelectorAll(":scope > div > button"))
      b.setAttribute("aria-pressed", (b.dataset.h === "ask") === s.asking);
    const near = s.auto && upcoming(route, s.cursor)[0];
    by("rh-near").hidden = !near || near.m - s.cursor > 175 || !!menu;
    if (!by("rh-near").hidden) set("rh-next", near.title + " dans " + dist(near.m - s.cursor));
    set("rh-hr", num(s.hr));
    set("rh-pulse", read("rh-hr"));
    set("rh-zone", s.actual ? "Z" + s.actual : s.zoneNames[0]);
    by("rh-zone").style.color = colors[s.actual || 0];
    const readings = gaugeReadings(s);
    if (!s.ready) paintGauges(readings);
    if (menu === "bag") paintPack();
    if (menu === "athlete") paintAthlete(s);
    const pace = s.swimming && s.velocity > 0 ? Math.round(100 / s.velocity) : 0;
    const swimPace = pace ? Math.floor(pace / 60) + "′" + pad(pace % 60) + "″ /100 m" : "Sur place";
    set("rh-pace", s.ready ? "Au départ" : s.swimming ? swimPace : s.velocity > 0 ? s.metrics.course.pace + " /km" : "À l’arrêt");
    set("rh-grade", s.swimming ? "Nage" : (s.slope > 0 ? "+" : "") + num(s.slope * 100) + " %");
    set("rh-speed-val", num(s.velocity * 3.6, 1) + " km/h");
    set("rh-current-pace", s.ready ? "" : read("rh-pace"));
    if (menu === "stats") {
      set("rh-run-distance", dist(s.distance));
      set("rh-moving", elapsed(s.metrics.course.moving));
      set("rh-breath", num(s.breath * 100) + " %");
      const { ground, equipment } = s.metrics.course;
      const { freshness } = readings;
      set("rh-deficit", s.hydrationLimit ? pct(s.deficit, 2) + " / " + pct(s.hydrationLimit) : "Indisponible");
      set("rh-fatigue", [freshness.note, pct(1 - freshness.level)].filter(Boolean).join(" · "));
      set("rh-stock-now", num(s.water, 2) + " L · " + num(s.food) + " g de glucides");
      set("rh-location", num(s.alt) + " m");
      set("rh-ground", ground.split(" · ").slice(2).join(" · "));
      set("rh-equipment", equipment || "");
    }
    const limit = s.metrics.course.limit
      .replace(/^(Z\d · [^·]+|sous Z1)\s*·?\s*/, "")
      .trim();
    const buttons = packActions();
    const actions = quickActions(s, buttons);
    paintQuick(s, buttons, actions);
    paintJournal(s, actions);
    // A staffed refuge has its own countdown next to the interruption controls.
    const stop = buttons.find(b => b.progress != null);
    const refugeTimer = stop?.key === "ravitailler" && by("rv-left");
    const constraint = showLive ? courseLimit(limit) : limit.replace(/chaleur \+(\d+)/, "Chaleur +$1 bpm");
    const note = s.ready || refugeTimer
      ? ""
      : stop?.state || hungerWarning(s) || constraint || resourceWarning(s) || (showLive ? runnerNotice(s.vitals) : "");
    by("rh-limit").hidden = !note;
    set("rh-limit", note);
    if (showLive) {
      solo ??= mountSoloLive({ root, route, journal, log, control, call, tick, quickArt, openLamp: () => incidents.open(live, { lamp: true }) });
      solo.update(s, actions, near, snapshot);
    }
  }
  function tick() {
    const active = body.hasAttribute("data-trail-live") && window.pyren3dCourse && !body.matches(".course-mode, .home-mode");
    const state = active ? call("now") : null;
    if (seat.open && !state?.seated) stand();
    if (active && state?.error && live) {
      pip(null);
      return panorama(null);
    }
    const next = state && !state.error ? state : null;
    if (trailView(next) !== trailView(live) || next?.runId !== lastRun) {
      if (kit.open) kit.close();
      bindings.clear();
      hands.reset();
      lastRun = next?.runId;
      count = -1;
      log.hidden = true;
      root.querySelector(".gauge-detail[open]")?.close();
      solo?.destroy();
      solo = null;
      journal.reset();
      by("explore-weather")?.hidePopover?.();
      if (dialog.open) closeStrategy(false, true);
      panel();
      clearEta();
      key = drawn = route = null;
      by("rh-profile").replaceChildren();
      by("rh-near").hidden = true;
      showViews(false);
      explore(false);
      root.hidden = !next;
      root.dataset.view = trailView(next);
      by("rh-stop-walk").querySelector("svg path").setAttribute("d",
        next?.adventure ? "m3 10 18-7-7 18-3-8z" : paths.pin);
      const names = next?.adventure ? adventureViews : cameraNames;
      by("rh-view-list").innerHTML = Object.entries(names).map(([key, label]) => press("view:" + key, label)).join("");
      if (touchView) setMobileViews(touchView, next?.adventure);
      root.querySelector('[data-h="layout"]').textContent = next?.adventure ? "Réinitialiser la disposition" : "Déplacer les commandes";
      set("rh-stats-label", next?.adventure ? "Activité" : "Mesures");
      set("rh-target-label", next?.adventure ? "Consigne" : "Intensité");
      by("rh-power").setAttribute("aria-label", next?.adventure ? "Consigne d’intensité" : "Intensité");
      mobileSheet?.reset(!!next?.adventure);
      root.querySelector(".rh-route").hidden = !!next?.adventure;
      if (desktop) desktop(!!next?.adventure);
      if (next?.adventure) {
        by("rh-field").hidden = false;
        const field = by("rh-field");
        by("rh-destination").prepend(by("av-goal"));
        field.append(by("rh-stop-walk"));
        if (mobileSheet) {
          by("rh-more").innerHTML = icon("adjustments");
          by("rh-map-toggle").before(by("rh-more"));
          root.querySelector(".rh-controls").prepend(by("rh-quick"), by("rh-hands"));
          by("rh-options").append(root.querySelector(".sound-toggle"), by("rh-fullscreen"));
          pages.mount();
          by("rh-sheet-body").before(by("rh-limit"), by("rh-stop-walk"), by("rh-passage"));
        }
      } else if (live?.adventure) {
        by("rh-passage").hidden = true;
        by("rh-field").hidden = true;
        by("rh-fork").before(by("rh-stop-walk"));
        by("av-quick").append(by("av-goal"));
        mapTools?.(false);
        hands.menu.close();
        pages?.unmount();
        if (mobileSheet) {
          by("rh-map-toggle").before(root.querySelector(".sound-toggle"), by("rh-fullscreen"));
          by("rh-more").innerHTML = icon("more");
          root.querySelector(".rh-tools").append(by("rh-more"));
        }
        if (mobileSheet) root.querySelector(".rh-effort").append(by("rh-limit"));
        by("rh-hands").hidden = true;
        root.querySelector(".rh-controls").append(by("rh-hands"), by("rh-quick"));
      }
      if (next && body.hasAttribute("data-mobile")) {
        // Keep a single speed selector and leave the map clear on small screens.
        if (next.discovery) root.querySelector(".rh-tools").prepend(by("rh-speed"));
        else by("rh-timer").after(by("rh-speed"));
        by("viewport").toggleAttribute("data-sheet", next.adventure || (root.hasAttribute("data-expanded") && !next.discovery));
        const initialCamera = initialMobileCamera(next.adventure);
        if (next.camera !== initialCamera) control("camera", initialCamera);
      }
      if (next?.discovery) expandControls(body.hasAttribute("data-mobile"));
      if (next?.adventure) {
        by("rh-readings").hidden = by("rh-stats-info").hidden = false;
        if (mobileSheet) panel("state", true);
      } else {
        by("rh-readings").hidden = by("rh-stats-info").hidden = true;
      }
      body.classList.toggle("rh-live", !!next);
    }
    live = next;
    dream.update(live?.journal);
    adventure(live);
    const access = live?.journal?.packAccess && !live.journal.incident && !live.journal.distress &&
      !live.journal.camp && live.camera !== "map" && !matchMedia("(prefers-reduced-motion: reduce)").matches;
    root.toggleAttribute("data-pack-access", !!access);
    by("rh-access").hidden = !access;
    if (access) set("rh-access", by("av-goal").firstElementChild.textContent);
    snapshot = live?.incidents ? call("incidents") : null;
    const incident = incidents.update(live, snapshot);
    if (live?.adventure || (trailView(live) === "race" && !live.finished && live.length)) {
      const overlay = by("sortie-overlay");
      const alert = !overlay.hidden && overlay.querySelector("#so-alert-t, #so-guard-t")?.textContent;
      const adventure = live.adventure;
      const event = adventure && live.journal?.incident;
      pip({
        id: adventure ? "adventure" : live.runId,
        adventure,
        timer: adventure ? adventureClock(live.scene, live.daylightS, true).hour : elapsed(Math.floor(live.time)),
        intensity: live.intensity,
        indicators: pipIndicators(live),
        quick: live.quick,
        zone: live.actual || 0,
        band: pulseBand(live),
        bpm: Math.round(live.hr),
        effort: live.effort,
        thresholds: live.thresholds,
        stats: adventure ? num(live.alt) + " m" : dist(live.distance) + " · D+ " + num(live.ascent) + " m",
        paused: live.paused,
        blocked: adventure ? !!event : !live.free || dialog.open || incidents.dialog.open || !overlay.hidden,
        detail: event?.reason,
        reason: adventure ? event?.title || (live.journal?.distress && "Secours en cours") : alert || incident || (dialog.open ? "Stratégie" : incidents.dialog.open ? "Imprévus de course" : ""),
      });
    } else pip(null);
    if (!live) return panorama(null);
    if (menu && raceMenuBlocked(live.free)) panel();
    if (dialog.open && !live.free) closeStrategy(false, true);
    if (!dialog.open) paint(live);
    panorama(live, !by("rh-options").hidden || (menu && !defaultReadings) || (live.adventure && resourceWarning(live)));
  }
  new MutationObserver(tick).observe(body, { attributes: true, attributeFilter: ["data-trail-live"] });
  setInterval(tick, 160);
}
if (typeof document !== "undefined") init();

const signed = (n, unit) => (n < 0 ? "−" : "+") + num(Math.abs(n) * 100, 1) + " " + unit;

function effortHint(d) {
  const l = d.load;
  if (d.swimming) return d.speed > 0 ? "Brasse · la résistance de l’eau et la fatigue des bras limitent ton allure." : "Nage sur place · avance pour repartir.";
  if (!l.moving) return "À l’arrêt, le cœur revient progressivement au repos.";
  if (d.limit) return d.limit + " · le moteur limite ta puissance.";
  if (d.capped) return "Allure limitée par le terrain ou le matériel. En descente, les jambes travaillent encore pour freiner.";
  if (d.hands) return "Passage technique, les mains doivent rester libres.";
  if (l.poles_cost > 0.005) return "Les bâtons coûtent de l’énergie ici. Tu peux les ranger.";
  const [main] = loads.reduce((a, b) => (l.costs[a[0]] >= l.costs[b[0]] ? a : b));
  if (l.costs[main] >= 0.015) {
    switch (main) {
      case "arms":
        return d.worn ? "Range les bâtons pour laisser récupérer tes bras." : "Ménage tes bras pour retrouver de la force.";
      case "legs":
        return "Réduis l’intensité pour soulager tes jambes.";
      case "cardio":
        return "Lève le pied pour faire redescendre le cardio.";
      case "mental":
        return "Garde une allure maîtrisée pour rester attentif aux appuis.";
      case "gut":
        return "Ménage ton effort pour faciliter la digestion.";
      case "thermal":
        if (d.heat > 0 && d.comfort !== "chaud")
          return "La chaleur augmente le coût de l’effort. Réduis l’intensité.";
        return d.comfort === "confort"
          ? "Le stress thermique se dissipe progressivement."
          : "Ajuste tes couches pour retrouver ton confort thermique.";
    }
  }
  if (d.packed && !d.worn && !d.axe && l.grade > 0.035)
    return "Sors les bâtons en montée pour soulager tes jambes.";
  if (Math.abs(d.lag) > 0.03)
    return "Ton cœur réagit avec un décalage aux changements d’intensité et de pente.";
  return "L’effort suit ta fréquence cardiaque, entre repos et maximum.";
}

function skillComparison(change) {
  if (!Number.isFinite(change)) return "";
  const neutral = Math.abs(change) < 0.0005;
  const tone = neutral ? "" : change > 0 ? "rh-good" : "rh-tax";
  return `<div class="rh-between rh-caption"><b>Effet des aptitudes sur la vitesse</b>
    <strong class="${tone}">${neutral ? "0 %" : signed(change, "%")}</strong></div>
    <small>Comparaison avec 50/100 partout, à intensité et fatigue identiques.</small>`;
}

function enduranceMarkup(d) {
  const e = d.endurance;
  if (!e || Math.max(e.central, e.peripheral, e.metabolic) < 0.005) return "";
  const rows = [
    ["Centrale", e.central, "Capacité à maintenir la commande de l’effort"],
    ["Périphérique", e.peripheral, "Force des muscles sollicités à chaque appui"],
    ["Métabolique", e.metabolic, "Pression sur les réserves après utilisation des glucides absorbés"],
  ];
  return `<div class="rh-between rh-caption"><b>Fatigue de longue durée</b></div>
    ${rows.map(([label, level, explanation]) =>
      `<div class="rh-between" title="${explanation}"><span>${label}</span><b>${pct(level)}</b></div>`
    ).join("")}
    <small class="rh-note">Plafond d’effort réduit de ${pct(d.powerLoss, 1)}.${
      !d.swimming && d.strideLoss >= 0.0005 ? " Foulée raccourcie de " + pct(d.strideLoss, 1) + " à puissance égale." : ""
    }</small>`;
}

function fatigueHeading(fatigue) {
  const peak = Math.max(...Object.values(fatigue));
  const sources = loads.filter(([key]) => fatigue[key] === peak);
  return peak >= 0.005 && sources.length === 1 ? "Fatigue · " + sources[0][1] : "Fatigue";
}

export function effortMarkup(d, adventure = false) {
  if (d.waiting) return "<p>Les premières données apparaîtront dès le départ.</p>";
  const l = d.load;
  const factors = [
    ["Pente", l.grade],
    [d.swimming ? "Résistance de l’eau" : "Technicité du terrain", l.terrain],
    [l.wind < 0 ? "Vent favorable" : "Résistance du vent", l.wind ?? 0],
    ["Altitude", l.altitude],
    ["Poids porté", l.pack],
    ["Bâtons", l.poles],
    ["Fatigue cumulée", l.fatigue],
    [d.limit || (d.capped ? "Limite du terrain" : "Plafond d’effort"), d.cap],
    ["Dérive cardiaque", d.drift],
    ["Chaleur", d.heat],
    ["Réponse à l’effort", d.exercise ?? 0],
    ["Réglage personnel", d.personal],
    [d.swimming ? "Variation d’effort" : "Changement de pente", d.transition],
    ["Réponse du cœur", d.lag],
  ];
  const delta = (label, n, unit) =>
    `<div class="rh-between"><span>${esc(label)}</span><b class="${n < 0 ? "rh-good" : "rh-tax"}">${signed(n, unit)}</b></div>`;
  // Keep the labels still as the runner crosses irregular slopes.
  const active = factors.filter(([, v]) => Math.abs(v) >= 0.0005);
  const hint = effortHint(d);
  const costs = loads.reduce((v, [k]) => v + l.costs[k], 0);
  const poleLine = d.swimming ? "Nage · mains libres" : d.hands
    ? "Mains libres · passage technique"
    : l.using_poles
      ? `Bâtons · ${signed(l.poles_cost, "%")} de coût${l.leg_relief > 0.005 ? ` · ${pct(l.leg_relief)} de charge en moins sur les jambes` : ""}`
      : d.worn
        ? "Bâtons en main"
        : "Bâtons rangés · poids toujours porté";
  return `<div class="rh-between rh-vitals"><strong>${pct(d.effort)}</strong><span>${num(d.hr)} bpm<small>Repos ${num(d.rest)} · Max ${num(d.max)}</small></span><b>${num(d.speed, 1)} km/h</b></div>
    <p class="rh-tip">${esc(hint)}</p>
    ${l.moving && Number.isFinite(d.metabolic) ? `<small>VO₂ de réserve utilisée ${pct(d.metabolic)} · Seuil estimé ${pct(d.sustainable)}</small>` : ""}
    ${l.moving ? skillComparison(l.skill_speed_delta) : ""}
    ${
      l.moving
        ? `<div class="rh-between rh-caption"><b>Effort cardiaque</b><span>Base ${pct(l.base, 1)}</span></div>
    ${active.map(([label, n]) => delta(label, n, "pt")).join("") || "<small>Aucun ajustement sensible</small>"}`
        : ""
    }
    <div class="rh-between rh-caption"><b>${adventure ? fatigueHeading(d.fatigue) : "Fatigue"}</b><span>${l.moving ? "Coût +" + pct(costs, 1) : "Récupération"}</span></div>
    ${loads
      .map(([key, label]) => {
        const v = d.fatigue[key];
        const level = adventure ? fatigueLevel(v) : {
          label: pct(v),
          color: v > 0.65 ? "#ff907c" : v > 0.35 ? "#ffcd81" : "#72d7ca",
        };
        return `<div class="rh-strain"><span>${label}</span><i><i style="width:${v * 100}%;background:${level.color}"></i></i><b>${level.label}</b><small>${l.moving && l.costs[key] >= 0.0005 ? "+" + pct(l.costs[key], 1) : "·"}</small></div>`;
      })
      .join("")}
    <small class="rh-note">À droite, le surcoût de déplacement à puissance égale.</small>
    ${d.ecc >= 0.005 ? `<div class="rh-between"><span>Usure musculaire ${pct(d.ecc)}</span><b>${l.moving && !d.swimming && d.penalty > 0 ? "+" + pct(d.penalty, 1) : ""}</b></div>` : ""}
    ${!d.swimming && l.moving && l.grade < -0.005
      ? '<small class="rh-note">Plus tu descends vite, plus le freinage fatigue tes jambes pour la prochaine montée.</small>'
      : !d.swimming && d.ecc >= 0.005
        ? '<small class="rh-note">Ralentir soulage tes jambes. L’usure musculaire reste jusqu’à la fin de la sortie.</small>'
        : ""}
    ${!d.swimming && d.overload >= 0.01
      ? `<small class="rh-note">Fatigue des efforts intenses · ${pct(d.overload)}<br>Ralentis pour récupérer. Cette fatigue persiste après le retour du souffle.</small>`
      : ""}
    ${d.debt >= 0.01 ? `<small class="rh-note">Dette d’effort prolongé · ${pct(d.debt)}</small>` : ""}
    ${d.strainReason ? `<small class="rh-note">${d.recoveryS > 0 ? "Récupération imposée · " + Math.ceil(d.recoveryS) + " s" : d.walking ? "Marche imposée" : "Alerte"} · ${esc(d.strainReason)}</small>` : ""}
    ${enduranceMarkup(d)}
    ${d.packed ? `<p class="rh-poles">${poleLine}</p>` : ""}
    <small class="rh-note">Réserves ${pct(d.energy)} · En digestion ${num(d.pending)} g<br>${d.deficit == null ? "" : "Déficit hydrique " + pct(d.deficit, 2) + " · "}${comfortLabels[d.comfort] || ""}</small>`;
}
