import { mountParaglider } from "./adventure-paraglider.js";
import { showReturnFlight } from "./adventure-flight.js";
import { formReading } from "./race-vitals.js";
import { mountTutorial } from "./adventure-tutorial.js";
import { mountStorage } from "./adventure-storage.js";
import { canAdd, packActions, packSequence, sequenceEditor } from "./adventure-sequence.js";
import { climbingTrial } from "./adventure-inventory.js";
import { wallSurface } from "./climbing/grip.js";
import { inventoryDrag } from "./adventure-drag.js";
import { exploration } from "./adventure-exploration.js";
import { mountFeed, trailEvents } from "./adventure-feed.js";
import { adventureProgress, analyticsEnabled } from "./analytics.js";
import { adventureRoute, loadSport } from "./home.js";
import { orderButton, refreshReadings, serviceView, sleepLabel } from "./adventure-services.js";
import { navigation } from "./adventure-navigation.js";
import { fallbackMap } from "./adventure-fallback.js";
import { refugeRoom } from "./adventure-room.js";
import { button, gearTime, drop, lanternTime, setText } from "./adventure-ui.js";
import { esc } from "./course.js";
import { expeditionCard, expeditionProgress, groupBriefing, previewOffers, traverseStages } from "./adventure-expeditions.js";
import {
  activityLabel, activityProfile, activityStats, activitySummary, renderBook, journalHighlights, journalMission, summitChoices, chapters, milestones,
  routePreview,
  metres,
  num,
  drops,
  names,
  clock,
  slotNames,
  comparison,
  searchPlaces,
} from "./adventure-carnet.js";

const command = (op, extra = {}) => {
  const response = JSON.parse(window.pyren3dCourse(JSON.stringify({ action: "adventure", op, ...extra })));
  if (response.error) throw new Error(response.error);
  if (response.journey?.guide) {
    for (const item of response.pack?.shop ?? []) {
      if (item.price > 0) {
        item.sponsored = true;
        item.price = 0;
      }
    }
  }
  return response;
};
export { command as adventureCommand };

// The game can hold the ordinary pitch between moves. Only the simulation
// advances position, checks gear and records effort, incidents and rewards.
export function prairieAvailable(s) {
  const j = s?.journal, r = j?.rock;
  return !!(s?.adventure && !s.paused && !s.fall && j?.size === 1 && !j.waiting &&
    !j.incident && !j.distress && !j.busy && !j.rest && !j.camp && !j.room &&
    r?.id === "prairie" && !r.closure && r.action === "rest" && r.section === 0 &&
    j.entryEquipped && !r.manual);
}

export function prairieSession(mount, send = command) {
  send("rock", { rock: "climb", manual: true });
  let active = true, dispose;
  function exit(status) {
    if (!active) return;
    active = false;
    try { send("manual-pitch", { exit: status }); }
    catch { /* The pitch or the Aventure session already ended. */ }
  }
  function interrupt() {
    exit("interrupt");
    dispose?.();
  }
  try {
    dispose = mount({
      adventure: true,
      onProgress(fraction) {
        if (!active || !Number.isFinite(fraction)) return;
        try { send("manual-pitch", { fraction }); }
        catch { interrupt(); }
      },
      onExit: exit,
    });
  } catch (error) {
    exit("interrupt");
    throw error;
  }
  return s => {
    const j = s?.journal, r = j?.rock;
    if (active && (!s?.adventure || s.paused || s.fall || j?.size !== 1 || j.waiting ||
      j.incident || j.distress || j.busy || j.rest || j.camp || j.room ||
      !r?.manual || r.id !== "prairie" || r.closure ||
      !(r.action === "climb" || (r.action === "rest" && r.section === 0)))) interrupt();
    return active;
  };
}

const heading = ["N", "NE", "E", "SE", "S", "SO", "O", "NO"];
const book =
  '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 4a2 2 0 0 1 2-2h12v17H7a2 2 0 0 0 0 4h12M5 4v17m3-8 3-5 2 3 1-1 2 3H8Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/></svg>';

export function mapPlace(place, route, enter = false) {
  const kinds = { rock: "Voie fictive · Départ", ferrata: "Via ferrata · Départ", refuge: place.guarded ? "Refuge gardé" : "Refuge", sommet: "Sommet", lac: "Lac", col: "Col", eau: "Point d’eau", bivouac: "Bivouac" };
  const details = [kinds[place.kind] || "Lieu visité"];
  if (place.alt != null) details.push((place.estimated ? "≈ " : "") + num(place.alt) + " m");
  const metrics = enter ? ["Sur place"] : route
    ? [metres(route.metres), "D+ " + num(route.up) + " m", "≈ " + clock(route.seconds)]
    : [metres(place.distance) + " à vol d’oiseau"];
  const info = '<button class="av-pin-close" aria-label="Fermer">×</button><small>' + esc(details.join(" · ")) +
    '</small><h2 id="av-place-title">' + esc(place.name) + '</h2><strong>' + esc(metrics.join(" · ")) +
    '</strong>';
  if (place.referenceOnly && !enter) return info;
  const services = place.ice
    ? `Cascade fictive · ${Number(place.total)} longueurs. En hiver, le gel doit atteindre le pied de la voie. Vérifie le kit Glace raide dans ton sac. Retour en désescalade uniquement.`
    : place.school
    ? `Initiation · ${Number(place.total)} longueur${place.total === 1 ? "" : "s"} · Corde de ${Number(place.rope)} m dans le jeu. Kit gratuit auprès du gardien.`
    : place.kind === "rock"
    ? `${Number(place.total)} longueurs · Corde de ${Number(place.rope)} m minimum dans le jeu. Vérifie le kit Voie équipée dans ton sac. Rejoins le pied à vue. Arrêt à chaque relais.`
    : place.kind === "ferrata"
    ? "Dans le jeu, équipe le casque et le baudrier, garde la longe de via ferrata dans le sac et libère tes mains. Rejoins le départ à pied pour grimper."
    : place.kind === "eau" ? (place.potable ? "Eau potable dans le jeu" : "Eau non garantie") : place.guarded ? ["Eau", place.meal && "Repas", "Repos"].filter(Boolean).join(" · ") : "";
  const warning = route?.access?.firstBlock?.reason || route?.access?.reason;
  return info + (services ? "<p>" + services + "</p>" : "") +
    (warning ? '<p role="status">' + esc(warning) + '</p>' : "") +
    '<button class="av-pin-go">' + (enter ? "Entrer au refuge" : warning ? "Approcher" : "Rejoindre") + '</button>';
}

export function wallPlan(plan, gps) {
  if (!Number.isFinite(plan?.length)) return "";
  const time = plan.seconds > 0 ? " · ≈ " + clock(Math.ceil(plan.seconds / 3.25)) : "";
  const gear = plan.schoolKit ? (plan.equipped ? "Kit réservé sur place" : "Kit réservé · Libère tes deux mains")
    : plan.school && !plan.equipped ? "Réserve le kit gratuit au refuge ou prépare ton matériel personnel."
    : plan.equipped ? "Matériel prêt" : "Vérifie ton équipement et tes mains";
  return "<p>Paroi seule, hors pauses et imprévus · " + metres(plan.length) + " · D+ " + num(plan.gain) + " m" + time +
    "</p><p>" + gear + (plan.closure ? " · " + esc(plan.closure) : "") + "</p>" +
    (gps ? '<div class="av-wall-path"><button data-path="approach">Approche GPS</button><button data-path="bypass">Contourner</button></div><p role="status" hidden></p>' : "");
}

export function mapPlayer(peer) {
  const heading = '<button class="av-pin-close" aria-label="Fermer">×</button><small>Joueur · ' +
    esc(metres(peer.distance)) + ' à vol d’oiseau</small><h2 id="av-place-title">' +
    esc(peer.name) + '</h2>';
  if (Number.isFinite(peer.altitude))
    return heading + '<p>Parapente à ' + Math.round(peer.altitude) + ' m d’altitude. Tu pourras le rejoindre après son atterrissage.</p>';
  return heading + '<p role="status">Le trajet s’adapte à ses déplacements. À moins de 30 m, tu le suis automatiquement.</p>' +
    '<button class="av-pin-go">Rejoindre</button>';
}

function placeIcon(kind) {
  const shape = {
    player: "M16 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 21v-2a8 5 0 0 1 16 0v2",
    refuge: "M3 11 12 3 21 11M5 10V21H19V10M10 21V14H14V21",
    sommet: "M2 20 12 3 22 20ZM8 10 11 12 14 10 16 11",
    lac: "M2 10 8 4 14 10 18 6 22 10M2 14Q5 12 9 14T16 14T22 14M2 19Q5 17 9 19T16 19T22 19",
    col: "M2 5 10 14H14L22 5M12 14V3M12 3H18L16 6H12",
  }[kind] || "M12 22S4 14 4 10A8 8 0 1 1 20 10Q20 14 12 22ZM15 10A3 3 0 1 1 9 10A3 3 0 1 1 15 10";
  const ns = "http://www.w3.org/2000/svg";
  const icon = document.createElementNS(ns, "svg");
  const path = document.createElementNS(ns, "path");
  icon.setAttribute("viewBox", "0 0 24 24");
  icon.setAttribute("aria-hidden", "true");
  path.setAttribute("d", shape);
  icon.append(path);
  return icon;
}

export function lampStatus(j) {
  if (j.lampPct == null) return "";
  if (!j.lampPct) return "Frontale vide";
  if (j.lampPct <= 20) return "Frontale faible · " + j.lampPct + " %";
  return j.lamp ? "Frontale · " + j.lampPct + " %" : "";
}

export function packStatus(j) {
  if (j.rest?.kind === "recovery") return "";
  const c = j.cold;
  const protection = c?.blanket ? "Couverture " + clock(Math.ceil(c.blanket / 3.25)) : "";
  const lantern = j.camp?.lantern;
  const lighting = lantern && "Lanterne · " + lanternTime(lantern.remaining);
  return [c?.alert && c.label, protection, lampStatus(j), lighting].filter(Boolean).join(" · ");
}

export function nextStep(j, gps, walkName) {
  const canApproach = gps == null || walkName === "À vue";
  if (j.distress) return "Secours · " + clock(Math.ceil(j.distress.remaining));
  if (j.incident) return "Imprévu · " + j.incident.title;
  if (j.camp && j.rest?.kind === "nap") return "Sieste · " + clock(Math.ceil(j.rest.remaining));
  if (j.camp && j.rest?.kind === "sleep") return "Sommeil · " + clock(Math.ceil(j.rest.remaining));
  if (j.camp?.cooking) return "Cuisson · " + clock(Math.ceil(j.camp.cooking.remaining / 3.25));
  if (j.busy > 0) return gearTime(j.busyLabel, j.busy);
  if (j.camp) return j.camp.remaining > 0
    ? "Montage · " + clock(Math.ceil(j.camp.remaining / 3.25))
    : "Bivouac · " + j.camp.name;
  if (j.door && !j.busy && !j.rest) {
    if (j.door.ready) return "Entrer au refuge";
    if (canApproach) return "Vers la porte · " + metres(j.door.distance);
  }
  if (j.waiting) return "Cordée en attente";
  if (j.effect) return j.effect.title + " · " + clock(j.effect.remaining / 3.25);
  if (j.rest?.kind === "recovery" && j.rescueCause)
    return j.rescueCause[0].toUpperCase() + j.rescueCause.slice(1) + " · Récupération " + clock(Math.ceil(j.rest.remaining));
  if (j.rest)
    return (
      (j.rest.kind === "nap" ? "Sieste" : j.rest.kind === "sleep" ? "Sommeil" : "Récupération") +
      " · " +
      clock(Math.ceil(j.rest.remaining))
    );
  if (j.guarded) return "Refuge · Boutique";
  if (j.goal && canApproach)
    return "Rejoindre · " + (j.goal.name || "Hospice de France") + " · " + metres(j.goal.distance) + " " + heading[Math.round(j.goal.bearing / 45) % 8];
  return j.snow ? j.snow + " · " + j.technique : "";
}

// Blocked sectors can be inspected. Only the engine can authorise setup.
export function campPreviewPanel(row, sites) {
  const sectors = heading.map((label, index) => {
    const site = index === row.site ? row : sites.find(s => s.site === index);
    if (!site) return "";
    const title = esc(site.direction + (site.error ? " · " + site.error : ""));
    return button("camp-turn", label, String(index),
      'aria-label="' + title + '" title="' + title + '" aria-pressed="' + (index === row.site) +
      '" class="' + (site.error ? "blocked" : "open") + '"');
  }).join("");
  const wind = row.windKmh == null ? "Météo indisponible" :
    row.windKmh ? "Vent " + esc(row.windFrom) + " · " + num(row.windKmh) + " km/h" : "Vent calme";
  const detail = row.error ? esc(row.error) : "Pente " + num(row.slope) + " % · " + esc(row.ground);
  const verdict = row.error ? "Bloqué" : "Disponible";
  return '<header><span>Aperçu 3D · ' + esc(row.name) + '</span><strong>' + verdict + '</strong></header>' +
    '<div class="av-bearings" role="group" aria-label="Direction de l’abri">' + sectors + '</div>' +
    '<div class="av-survey" role="status"><div><b>' + esc(row.direction) + '</b> · ' + detail + '</div>' +
    '<div>Entrée ' + esc(row.entrance) + ' · ' + wind + '</div>' +
    (row.error ? "" : '<div>' + (row.wind ? esc(row.wind) + ' · ' : '') +
      'Récupération estimée <b>' + num(row.qualityPct) + ' %</b></div>') + '</div>' +
    '<footer>' + button("camp-cancel", "Annuler") +
    button("camp-confirm", "Monter · " + num(row.minutes) + " min de jeu", "", row.error ? "disabled" : "") +
    '</footer>';
}

export function consumablePreview(pack, item, count = 1) {
  const before = { g: pack.massG, room: pack.capacityMl - pack.usedMl };
  const after = { ...before };
  if (item.kind !== "meal" && item.defaultSlot !== "reserve") {
    after.g += count * item.deltaG;
    if (item.defaultSlot === "bag") after.room -= count * item.volumeMl;
  }
  return { before, after };
}

function finishOuting(load, command, notice, quest) {
  command("record", { id: "finish" });
  load("outings", "");
  notice(quest ? "Sortie enregistrée. L’expédition continue." : "Sortie enregistrée.");
}

export function mountActivity(load, command, notice, warning = () => "", shared = () => "") {
  const panel = document.createElement("section");
  panel.id = "av-activity";
  const icon = path => `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${path}"/></svg>`;
  panel.innerHTML = `
    <div class="av-quest-panel" hidden>
      <button data-action="details" aria-controls="av-expedition">
        ${icon("M5 21V4q3-2 7 0t7 0v10q-3 2-7 0t-7 0")}<b>Expédition</b><span></span>${icon("m9 6 6 6-6 6")}
      </button>
      <button id="av-group-status" type="button" hidden></button>
      <div id="av-expedition" hidden></div>
    </div>
    <section class="av-recording" aria-label="Sortie">
      <div class="av-reading" hidden>
        <b></b><time></time>
        <svg class="rh-chart" viewBox="0 0 200 34" preserveAspectRatio="none" role="img" aria-label="Profil de la sortie"><polyline fill="none" stroke="currentColor" stroke-width="1.5" vector-effect="non-scaling-stroke"/></svg>
        <output></output>
      </div>
      <div class="av-actions-row">
        <button data-action="start">${icon("M7 4l12 8-12 8Z")}Enregistrer ma sortie</button>
        <button data-action="pause" aria-label="Suspendre l’enregistrement">${icon("M8 5v14M16 5v14")}Pause</button>
        <button data-action="resume">${icon("M7 4l12 8-12 8Z")}Reprendre l’enregistrement</button>
        <button data-action="finish" aria-label="Terminer la sortie">${icon("M6 6h12v12H6z")}Terminer</button>
        <button data-action="outings" title="Historique des sorties" aria-label="Historique des sorties">${icon("M3 5v5h5M3 10a9 9 0 1 1 2 8M12 7v5l3 2")}</button>
      </div>
    </section>
    <small role="alert"></small>`;
  document.getElementById("rh-stats-info").prepend(panel);
  const buttons = Object.fromEntries([...panel.querySelectorAll("button")].map(b => [b.dataset.action, b]));
  const reading = panel.querySelector(".av-reading");
  const profile = reading.querySelector("polyline");
  const error = panel.querySelector("small");
  const objective = panel.querySelector(".av-quest-panel");
  const card = panel.querySelector("#av-expedition");
  const partners = panel.querySelector("#av-group-status");
  let quest, meter, abandonButtons;
  function showExpedition(html = "") {
    card.innerHTML = html ? `
      <button data-action="back" aria-label="Retour à l’activité">${icon("m15 6-6 6 6 6")}Activité</button>
      <strong></strong><div class="av-shared"></div>${html}` : "";
    card.hidden = !html;
    meter = card.querySelector("progress");
    abandonButtons = card.querySelectorAll('[data-action="abandon"], [data-action="confirm"]');
    if (html) card.querySelector("button").focus({ preventScroll: true });
  }
  function confirmAbandon(ask) {
    const [actions, confirmation] = card.querySelectorAll(".av-quest-actions");
    const reason = card.querySelector(".av-group-warning");
    reason.textContent = ask ? warning() : "";
    reason.hidden = !reason.textContent;
    actions.hidden = ask;
    confirmation.hidden = !ask;
    (ask ? confirmation : actions).querySelector("button").focus({ preventScroll: true });
  }
  panel.onclick = event => {
    const action = event.target.closest("button")?.dataset.action;
    if (!action) return;
    event.stopPropagation();
    error.textContent = "";
    try {
      if (action === "back") {
        showExpedition();
        buttons.details.focus({ preventScroll: true });
        return;
      }
      if (action === "details") {
        if (!quest) return load("autonomy", "");
        const state = command("info", { view: "board" });
        if (state.journey.pin === quest) showExpedition(expeditionCard(state, command));
        return;
      }
      if (action === "more") {
        if (quest === "isard") return load("animals", "");
        if (quest === "dplus1500") return load("athlete", "");
        return load("board", "", false, "board", quest);
      }
      if (action === "abandon" || action === "cancel") return confirmAbandon(action === "abandon");
      if (action === "confirm") {
        if (card.querySelector(".av-group-warning").textContent !== warning()) return confirmAbandon(true);
        command("pin", { id: "" });
        return showExpedition();
      }
      if (action === "outings") return load(action, "");
      if (action === "finish") return finishOuting(load, command, notice, quest);
      command("record", { id: action });
    } catch (e) {
      error.textContent = e.message;
    }
  };
  return function updateActivity(j) {
    if (quest !== j.quest) {
      if (!card.hidden) showExpedition();
      error.textContent = "";
    }
    quest = j.quest;
    const r = j.recording;
    const goal = expeditionProgress(j);
    const timer = document.getElementById("rh-trip-time");
    if (timer) {
      timer.hidden = !r;
      setText(timer, r ? (r.paused ? "Ⅱ " : "● ") + clock(r.seconds) : "");
    }
    if (!card.hidden) {
      setText(card.querySelector("strong"), j.objective?.id === quest
        ? j.objective.name + " · " + metres(j.objective.distance) + " à vol d’oiseau" : goal);
      setText(card.querySelector(".av-shared"), shared(quest));
      if (meter && meter.value !== Math.floor(j.climbed)) meter.value = Math.floor(j.climbed);
      const blocked = !!(j.rest || j.busy || j.incident);
      for (const button of abandonButtons) {
        if (button.disabled !== blocked) button.disabled = blocked;
      }
    }
    buttons.details.toggleAttribute("hidden", !goal);
    objective.toggleAttribute("hidden", !goal && partners.hidden);
    objective.toggleAttribute("data-site", !!quest && j.objective?.id === quest);
    const target = j.objective?.id === quest && j.objective?.name;
    setText(buttons.details.querySelector("span"), target && (j.guidedQuest || j.suspendedQuest) ? target : goal);
    const focus = document.activeElement;
    const recordingControl = focus === buttons.start || focus === buttons.pause || focus === buttons.resume;
    buttons.start.toggleAttribute("hidden", !!r);
    buttons.pause.toggleAttribute("hidden", !r || r.paused);
    buttons.resume.toggleAttribute("hidden", !r?.paused);
    buttons.finish.toggleAttribute("hidden", !r);
    reading.toggleAttribute("hidden", !r);
    if (recordingControl && focus.hidden) {
      const next = !r ? buttons.start : r.paused ? buttons.resume : buttons.pause;
      next.focus({ preventScroll: true });
    }
    if (!r) return;
    reading.classList.toggle("av-paused", r.paused);
    setText(reading.querySelector("b"), r.paused ? "En pause" : "Enregistrement");
    setText(reading.querySelector("time"), clock(r.seconds));
    setText(reading.querySelector("output"), activityStats(r));
    const line = activityProfile(r.profile);
    if (profile.getAttribute("points") !== line) profile.setAttribute("points", line);
  };
}

// Open once per idle period. Escape dismisses the notice without resuming.
export function returnBrief(s) {
  const j = s.journal;
  if (!j || j.room || j.camp || j.rest || j.incident || j.distress || j.dream || j.wake || j.departure || j.evening) return null;
  const walking = s.walkRemaining > 0;
  const dark = Number.isFinite(s.daylightS) && s.daylightS <= Math.max(1800, s.adventureEtaS || 0);
  const warning = j.cold?.alert ? j.cold.label : dark && j.lampPct <= 20 && lampStatus(j);
  const name = j.rock?.pitch ? j.rock.name : j.sacs?.active ? "Via ferrata de Sacs" :
    walking ? s.walkName || "Trajet en cours" : j.quest ? j.objective?.name : s.suspendedWalk;
  if (!name && !warning) return null;
  const night = dark && (s.daylightS <= 0 ? "Il fait nuit" : `Nuit dans ${Math.ceil(s.daylightS / 60)} min`);
  return ["Retour dans les Pyrénées", name || warning,
    [walking && metres(s.walkRemaining) + " à parcourir", night, name && warning].filter(Boolean).join(" · ")];
}

export function passageInfo(rock, cable, support, equipped) {
  if (!rock && !cable) return support ? { title: "Passage en appui", detail: "Équilibre · Mains occupées" } : null;
  const { pitch, section, total } = rock || cable;
  const up = rock ? rock.action === "climb" : cable.forward;
  const active = rock ? rock.action !== "rest" : cable.active;
  const kind = !rock ? "Via ferrata" : rock.action === "rappel" ? "Rappel" : rock.ice ? "Glace" : "Escalade";
  const title = active ? `${kind} · ${section}/${total}` : kind;
  const gear = !rock ? "Longe" : rock.schoolKit ? "Kit école" : rock.ice ? "Piolet et crampons" : "Corde";
  const anchor = up ? section : section - 1;
  const next = anchor === total ? "Sortie" : anchor === 0 ? "Pied" : rock ? "Relais " + anchor : "Ancrage " + anchor;
  const progress = pitch?.length > 0 ? 1 - pitch.left / pitch.length : 0;
  const fraction = active ? (up ? section - 1 + progress : section - progress) : (rock ? section : up ? 0 : total);
  const missing = equipped === false && !active;
  const warning = rock?.closure || (cable?.closed && "Orage ou vent fort") ||
    (missing && (rock?.schoolKit ? "Libère tes deux mains" : "Vérifie ton équipement"));
  const distance = pitch ? `${next} à ${Math.ceil(pitch.left)} m` : "";
  const kit = active ? gear : !rock ? "Casque, baudrier et longe" : !rock.schoolKit && !rock.ice ? `Corde de ${rock.rope} m min.` : gear;
  return { title, checkPack: missing && !rock?.closure && !cable?.closed, detail: warning || [distance, kit].filter(Boolean).join(" · "), warning: !!warning,
    percent: total > 0 ? Math.round(100 * fraction / total) : null };
}

function showPassage(bar, goal, info, actionable) {
  if (!bar) return;
  if (info && actionable) {
    if (goal.parentNode !== bar) bar.append(goal);
  } else if (goal.parentNode === bar) document.getElementById("rh-destination").prepend(goal);
  bar.toggleAttribute("hidden", !info);
  if (!info) return;
  bar.toggleAttribute("data-warning", !!info.warning);
  const [title, detail, progress] = bar.firstElementChild.children;
  setText(title, info.title);
  setText(detail, info.detail);
  progress.toggleAttribute("hidden", info.percent == null);
  if (info.percent != null && progress.value !== info.percent) progress.value = info.percent;
}

export function idleNotice(dialog, resume) {
  let idle = false;
  let pending = false;
  dialog.querySelector("button").addEventListener("click", () => {
    if (!idle || pending) return;
    pending = true;
    resume();
  });
  return (s) => {
    const next = !!(s?.adventure && s.idlePaused);
    if (idle === next) return;
    idle = next;
    pending = false;
    if (idle) {
      const brief = returnBrief(s);
      const reason = dialog.querySelector("#av-idle-reason");
      reason.textContent = brief ? brief.slice(1).filter(Boolean).join(" · ") : "Pause automatique après 3 minutes d’inactivité.";
      dialog.showModal();
    }
    else if (dialog.open) dialog.close();
  };
}

export function adventureDesk(stopWalk, showControls, offer, refresh) {
  const idleDialog = document.createElement("dialog");
  idleDialog.id = "av-idle";
  idleDialog.setAttribute("aria-labelledby", "av-idle-title");
  idleDialog.setAttribute("aria-describedby", "av-idle-reason");
  idleDialog.innerHTML = `
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 4h4v16H6zm8 0h4v16h-4z"/></svg>
    <h2 id="av-idle-title">Aventure en pause</h2>
    <p id="av-idle-reason"></p>
    <button type="button" autofocus><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 4l13 8-13 8z"/></svg>Reprendre</button>`;
  document.body.append(idleDialog);
  const updateIdle = idleNotice(idleDialog, () => document.getElementById("rh-pause").click());
  const controls = document.createElement("section");
  controls.id = "av-quick";
  controls.hidden = true;
  controls.setAttribute("aria-label", "Aventure");
  controls.innerHTML =
    `<div class="av-shortcuts">
      <button data-av="character" type="button" aria-label="Personnage" title="Personnage">
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><circle cx="12" cy="7" r="5"/><path d="M2 22v-2q0-6 10-6t10 6v2Z"/></svg>
      </button><button data-av="book" type="button">` +
    book +
    "Carnet <span>" +
    drop +
    '<b>0</b></span></button><button type="button" data-av="rescue" title="Secours" aria-label="Secours">SOS</button></div><button type="button" id="av-goal" class="av-goal" data-av="suggest" hidden><span></span><small hidden>Expéditions au refuge</small></button>';
  const dialog = document.createElement("dialog");
  dialog.id = "av-dialog";
  dialog.className = "av-dialog";
  dialog.setAttribute("aria-labelledby", "av-heading");
  dialog.innerHTML =
    `<header><button type="button" data-av="back" aria-label="Retour au carnet">‹</button><h2 id="av-heading"></h2><strong>` +
    drop +
    `<b id="av-balance"></b></strong><button type="button" aria-label="Fermer" data-av="close">×</button></header>
    <div class="av-scroll" tabindex="-1"></div>
    <button data-av="resume" class="av-primary" hidden>Pause automatique · Reprendre</button>
    <p class="av-notice" role="status" hidden></p>
    <footer><button type="button" data-av="sync" id="adventure-sync">
      <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M7 18H6a5 5 0 0 1-.7-9.95A7 7 0 0 1 19 10a4 4 0 0 1-1 8h-1M12 20V10m-4 4 4-4 4 4"/></svg>
      <span id="adventure-status">Enregistré sur cet appareil</span> ›</button></footer>`;
  const party = document.createElement("section");
  party.id = "adventure-party";
  party.hidden = true;
  const optics = document.createElement("div");
  optics.id = "av-optics";
  optics.hidden = true;
  optics.innerHTML =
    '<button data-av="observe">Identifier</button><button data-av="sight">Ranger</button><span role="status"></span>';
  const marker = document.createElement("div");
  marker.id = "av-reticle";
  marker.hidden = true;
  const gap = document.createElement("span");
  gap.className = "av-gap";
  const pack = document.createElement("button");
  pack.type = "button";
  pack.dataset.av = "pack";
  pack.hidden = true;
  controls.append(pack, gap);
  const wing = document.createElement("button");
  wing.dataset.av = "paraglider";
  wing.type = "button";
  wing.textContent = "Parapente";
  wing.hidden = true;
  controls.append(wing);
  let partyUI;
  const paraglider = mountParaglider((op, data) => {
    if (data.command === "launch" && partyUI?.partyRequestPending())
      throw Error("Vérification du groupe en cours. Réessaie dans un instant.");
    return command(op, data);
  });
  const progress = analyticsEnabled ? adventureProgress : null;
  const feed = mountFeed(controls, progress);
  const sequence = packSequence(command, name => feed.announce({ kind: "context", name }), refresh);
  const stopSequence = document.createElement("button");
  stopSequence.type = "button";
  stopSequence.dataset.av = "sequence-stop";
  stopSequence.hidden = true;
  controls.append(stopSequence);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) sequence.stop("Suite interrompue.");
  });
  const onTrail = trailEvents(feed.announce, progress);
  const passage = document.getElementById("rh-passage");
  let returning = false;
  window.addEventListener("adventure-joined", e => {
    onTrail(null);
    returning = !e.detail.created;
  });
  const warning = () => partyUI?.abandonWarning() || "";
  const updateActivity = mountActivity(load, command, notice, warning, id => partyUI?.sharedObjective(id) || "");
  let sleepingSkills, sleepForm;
  const placement = document.createElement("section");
  placement.id = "av-placement";
  placement.hidden = true;
  placement.setAttribute("aria-label", "Aperçu de l’emplacement du bivouac");
  document.body.append(controls, dialog, optics, marker, placement);
  let group, syncParty;
  function enableGroup() {
    group = import("./adventure-party.js")
      .then((m) => {
        m.installParty(command, compass, {
          stopWalk,
          alert: title => feed.announce({ kind: "context", name: title + " · Volet Activité" }),
          briefing: id => groupBriefing(command("info", { view: "board" }), id, command),
          pack: (id, detailed) => {
            if (detailed) {
              load("board", "", false, "board", id);
              selectQuest(id, command("info", { view: "reserve" }).pack);
            } else load("pack", "");
            dialog.addEventListener("close", () => {
              if (live?.journal?.room && !dialog.open) m.showGroup();
            }, { once: true });
          },
          guide: id => travel(id),
        });
        partyUI = m;
        syncParty = m.updateParty;
        syncParty(live);
        return m;
      })
      .catch(() => {
        group = null;
        notice("Cordées momentanément indisponibles.");
      });
  }
  const at = (s) => dialog.querySelector(s),
    content = at(".av-scroll"),
    resume = at('[data-av="resume"]'),
    goal = controls.querySelector(".av-goal");
  let live = null,
    state,
    page = "book",
    remote = "",
    questOrder = "ready",
    gear = {},
    sections = {},
    serial = 0,
    timer,
    lastIncident,
    lastReport;
  function notice(text) {
    clearTimeout(timer);
    at(".av-notice").textContent = text;
    at(".av-notice").hidden = !text;
    if (text) timer = setTimeout(() => notice(""), 4700);
  }
  let thumbnails;
  function showProducts() {
    thumbnails?.disconnect();
    const canvases = content.querySelectorAll("canvas[data-product]");
    if (!canvases.length) return;
    const pack = gear.stock || state.pack;
    const catalogue = gear.stock || page === "feats" || page === "shop" || page === "kitchen" || gear.section === "reserve";
    const rows = catalogue ? [...pack.items, ...pack.shop] : pack.items;
    const items = new Map(rows.map(item => [item.id, item]));
    import("./adventure-avatar.js").then(({ thumbnail }) => {
      if (!dialog.open || !canvases[0].isConnected) return;
      // Only draw nearby cards, once each, including after a filter change.
      thumbnails = new IntersectionObserver((entries, observer) => {
        for (const { target, isIntersecting } of entries) {
          if (!isIntersecting || !target.isConnected) continue;
          observer.unobserve(target);
          thumbnail(target, items.get(target.dataset.product));
        }
      }, { root: content, rootMargin: "200px" });
      for (const canvas of canvases) thumbnails.observe(canvas);
    });
  }
  const trail = [];
  let itineraryTrip, draftStages = [];
  const stageRequest = () => draftStages.map(({ id, stay, options }) => {
    if (stay) return { id, night: "refuge", stay };
    return options ? { id, night: "camp", options } : id;
  });
  function stageDraft(info, suggested, editing = false) {
    const plan = info.stages;
    const { ids, completed, comparisons } = plan.saved.plan;
    const nights = comparisons?.map(c => c?.refuge ? c.stay?.night ?? { service: "sleep", hours: 8 } : null);
    const camps = comparisons?.map(c => c?.campBudget?.options);
    const key = JSON.stringify([info.trip, ids, completed, nights, camps]);
    if (itineraryTrip !== key) {
      draftStages = [];
      itineraryTrip = key;
      editing = false;
    }
    plan.editing = editing;
    if (ids.length && !editing) {
      draftStages = ids.slice(completed).map((id, i) => ({ id, stay: nights?.[completed + i], options: camps?.[completed + i] }));
    } else {
      const available = (id, index) => plan.places.find(p => p.id === id && (index || !p.here && id !== ids[completed - 1]));
      if (!ids.length && suggested && available(suggested, 0) && suggested !== draftStages[0]?.id) draftStages = [{ id: suggested }];
      if (!draftStages.length) draftStages = [{ id: info.journey.pin || "" }];
      draftStages = draftStages.map(({ id, stay, options }, i) => {
        const site = available(id, i);
        if (!site || draftStages[i - 1]?.id === id) return { id: "" };
        if (i + 1 === draftStages.length) return { id };
        return { id, stay: site.guarded ? stay : null, options };
      });
    }
    plan.ids = draftStages.map(stage => stage.id);
    plan.stays = draftStages.map(stage => stage.stay);
    plan.camps = draftStages.map(stage => stage.options);
  }
  function editStages(index, field = "stage") {
    stageDraft(state, null, true);
    delete state.stages.result;
    const selector = '[data-' + field + '="' + index + '"]';
    paint(true, selector);
    at(selector)?.scrollIntoView({ block: "nearest" });
  }
  const questPage = () => page === "advice" || page === "board";
  const singleColumn = () => window.matchMedia("(max-width: 760px)").matches;
  const hasList = () => page === "board" && state.here?.guarded && gear.quest && singleColumn();
  let originPage = "";
  let fromRoom = false;
  const backToRoom = () => state.status.room && !originPage &&
    (questPage() || serviceView(page) || (fromRoom && ["pack", "shop", "map"].includes(page)));
  let swipe;
  content.addEventListener("touchstart", e => {
    swipe = Object.hasOwn(chapters, page) && !e.target.closest(".av-entries") && e.touches.length === 1 ? e.touches[0] : null;
  }, { passive: true });
  content.addEventListener("touchend", e => {
    const start = swipe;
    swipe = null;
    if (!start || !dialog.open) return;
    const dx = e.changedTouches[0].clientX - start.clientX;
    const dy = e.changedTouches[0].clientY - start.clientY;
    if (Math.abs(dx) < Math.max(55, 1.6 * Math.abs(dy))) return;
    const pages = Object.keys(chapters);
    const next = pages[pages.indexOf(page) - Math.sign(dx)];
    if (next) load(next, "");
  }, { passive: true });
  function load(view = page, id = remote, keep = false, section = view, quest = "") {
    // The map and equipment can open either from the room or from the journal.
    // Keep that origin when returning from a subpage such as the route conditions.
    const journalRoot = Object.hasOwn(chapters, view) || view === "character";
    if (!dialog.open || journalRoot) {
      fromRoom = !journalRoot && !!live?.journal?.room;
      originPage = "";
    } else if (view === originPage) originPage = "";
    const editing = keep && state?.stages?.editing;
    const chest = view === "pack" && (keep ? gear.section : section) === "reserve";
    const source = { guide: "book", outings: "passport", collections: "records", character: "book", feats: "shop" };
    state = command("info", { view: chest ? "reserve" : source[view] || view, id });
    state.dailyRoute = adventureRoute;
    if (view === "passport") state.discovery = id;
    if (view === "guide" || view === "incident") state.tutorial = tutorial.progress();
    if (state.status.distress) {
      view = "rescue";
      trail.length = 0;
    }
    if (["incident", "book", "report"].includes(view) || !state.here?.guarded) trail.length = 0;
    const guide = tutorial.progress();
    const firstKm = !keep && view === "feats" && state.journey.achievements?.includes("1 km") &&
      (section === "first-km" || (guide.mode === "playing" && guide.step === 9));
    if (!keep) {
      sections = {};
      const completed = firstKm || ((view === "rewards" || (page === "rewards" && view === "feats")) && gear.completed);
      if (firstKm) section = "first-km";
      gear = { section, quest, completed };
    }
    if (view === "autonomy" && state.stages) stageDraft(state, !keep && trail.at(-1)?.target, editing);
    page = view;
    remote = id;
    if (page === "kitchen" || page === "dorm") gear.minute = Math.floor((live?.scene || 0) / 60);
    if (questPage()) {
      state.canPropose = partyUI?.canPropose();
      state.preparingGoal = partyUI?.preparingGoal();
      gear.order = questOrder;
      gear.trips = previewOffers(state, command);
      if (gear.stock) gear.stock = state.status.room && state.here?.guarded &&
        gear.trips.some(t => t.site.id === gear.quest) ? command("info", { view: "reserve" }).pack : null;
      if (gear.quest && !gear.trips.some(item => item.site.id === gear.quest) &&
          !state.traverses?.some(t => t.id === gear.quest) && !["isard", "dplus1500"].includes(gear.quest)) gear.quest = "";
    }
    paint(keep);
    if (firstKm) {
      feed.dismissReward();
      at('.av-achievements [data-first-km] [aria-pressed="true"]')?.focus({ preventScroll: true });
    }
  }
  // Keep this breakpoint in sync with .av-workbench in adventure.css.
  const compactShop = window.matchMedia("(max-width: 800px), (max-height: 510px)");
  compactShop.addEventListener("change", () => {
    if (dialog.open && page === "shop") paint(true);
  });
  function closeTrial() {
    if (at("[data-trial-result]:not([hidden])")) {
      try { command("climb-trial", { id: "close" }); } catch { /* Session already closed. */ }
    }
  }
  function paint(keep, focus, change) {
    closeTrial();
    resetInventoryDrag();
    const y = keep ? content.scrollTop : 0;
    const questScroll = keep && questPage() ? [...content.querySelectorAll(".av-quests > div")].map(panel => panel.scrollTop) : [];
    if (keep && at(".av-list")?.clientHeight) gear.scroll = at(".av-list").scrollTop;
    const detailTop = keep && !focus && change !== "filter" ? at(".av-info")?.scrollTop : 0;
    const active = keep ? document.activeElement : null;
    const field = active?.dataset?.field;
    const caret = active?.selectionStart;
    const draft = keep && at("#av-config")?.value;
    const isGear = page === "pack" || page === "shop";
    dialog.toggleAttribute("data-gear", isGear);
    dialog.toggleAttribute("data-quests", questPage());
    dialog.toggleAttribute("data-service", serviceView(page));
    const token = ++serial;
    const fieldPack = page === "pack" && !state.here?.guarded;
    at("#av-balance").parentElement.hidden = fieldPack;
    const inBook = Object.hasOwn(chapters, page);
    at("#av-heading").textContent = inBook ? "Carnet" : fieldPack ? "Mon sac" : isGear && !state.store ? "Matériel" : names[page] || "Carnet";
    dialog.toggleAttribute("data-book", inBook);
    dialog.toggleAttribute("data-character", page === "character");
    const emergency = !!state.status.distress;
    at("[data-av=back]").hidden = emergency || inBook || page === "character" || page === "incident";
    at("[data-av=close]").hidden = emergency;
    dialog.toggleAttribute("data-emergency", emergency);
    at("#av-balance").textContent = state.journey.guide ? "∞" : state.journey.drops;
    if (fieldPack) {
      gear.kit = null;
      gear.section = "pack";
    }
    const compact = page === "shop" && compactShop.matches;
    const panelOnly = compact && change === "selection";
    const layers = page === "map" && !state.status.room && !state.status.distress && !live?.journal?.campPreview;
    if (layers) {
      if (live?.camera !== "map") command("explore-view");
      explorer.start(state);
    }
    dialog.toggleAttribute("data-layers", layers);
    if (page === "outings") state.moments = feed.moments;
    const markup = layers ? explorer.panel(state) : renderBook(page, state, compact ? { ...gear, compact, panelOnly } : gear, command);
    if (panelOnly) {
      // Only a local selection changed. The grid and its drawn canvases remain valid.
      const workbench = at(".av-workbench");
      workbench.lastElementChild.outerHTML = markup;
      workbench.toggleAttribute("data-selected", !!at(".av-detail[data-item]"));
    } else if (change === "filter") {
      // Keep the search field mounted while typing, including mobile IME composition.
      const fragment = document.createElement("template");
      fragment.innerHTML = markup;
      const next = fragment.content.querySelector(".av-workbench");
      at(".av-list").replaceWith(next.querySelector(".av-list"));
      const workbench = at(".av-workbench");
      workbench.lastElementChild.replaceWith(next.lastElementChild);
      workbench.removeAttribute("data-selected");
      workbench.toggleAttribute("data-outfit", next.hasAttribute("data-outfit"));
    } else content.innerHTML = markup;
    const expedition = trail.at(-1);
    if (isGear && expedition?.need && !panelOnly && change !== "filter") {
      const strip = document.createElement("button");
      strip.className = "av-return-trip";
      strip.dataset.av = "back-trip";
      strip.textContent = "Retour à l’expédition";
      try {
        const { name, supplies: plan } = command("preview", { id: expedition.target, outing: true });
        const water = expedition.need === "water";
        const missing = water ? plan.needMl - plan.waterMl : plan.needG - plan.carbsG;
        strip.textContent = "‹ " + name + " · " + (missing > 0 ? "Manque " + num(missing) + (water ? " ml" : " g de glucides") : water ? "Eau suffisante" : "Glucides suffisants");
      } catch { /* The route may have become unavailable. */ }
      at(".av-workbench, .av-storage").before(strip);
    }
    if (serviceView(page)) refreshReadings(content, live?.vitals, page);
    const card = at(".av-detail[data-item]");
    if (card) {
      const item = (card.hasAttribute("data-offer") ? state.pack.shop : state.pack.items).find(i => i.id === card.dataset.item);
      card.item = item;
      if (card.querySelector(".av-compare")) compare(card, item);
      if (card.querySelector("canvas")) inspect(card, false);
    }
    if (isGear && !at("[data-selected]")) gear.origin = gear.selected = "";
    for (const b of content.querySelectorAll("button[data-av]")) {
      const { av, id } = b.dataset;
      // A visited destination or a refuge itinerary can bypass the handheld GPS.
      if (av === "gps") continue;
      const reason = av === "decide" ? state.status?.incident?.choices?.find(c => c.id === id)?.handError
        : av === "move" ? state.pack?.items?.find(i => i.id === id)?.moveError
        : state.pack?.handErrors?.[av];
      if (!reason || b.disabled) continue;
      b.dataset.handError = reason;
      b.setAttribute("aria-disabled", "true");
      b.title = reason;
    }
    if (isGear && state.pack.busyS) {
      for (const b of content.querySelectorAll("button[data-av]"))
        if (["pitch", "lantern-on", "lantern-off", "lantern-charge", "cook", "fold", "camp-sleep", "camp-nap", "fill", "drink", "move", "eat", "light", "battery", "blanket", "load", "save", "kit-new", "kit-update", "pay"].includes(b.dataset.av))
          b.disabled = true;
    }
    const parent = trail.at(-1)?.page;
    const backLabel = page === "rewards" ? "Retour aux exploits" : !parent && originPage ? "Retour · " + (chapters[originPage] || names[originPage]) : parent === "pack" ? (state.here?.guarded ? "Retour à l’équipement" : "Retour au sac")
      : parent === "board" ? "Retour aux expéditions" : parent === "advice" ? "Retour au gardien"
      : parent === "dorm" ? "Retour au dortoir" : parent === "bench" ? "Retour au coin du feu"
      : parent === "refuge" || backToRoom() ? "Retour au refuge" : "Retour au carnet";
    at("[data-av=back]").setAttribute("aria-label", gear.kit ? "Retour à l’équipement"
      : gear.stock || gear.scores ? "Retour à l’expédition" : gear.selected || hasList() ? "Retour à la liste" : backLabel);
    if (!dialog.open) dialog.showModal();
    if (page === "report") feed.move(dialog);
    if (at(".av-list")) at(".av-list").scrollTop = gear.scroll || 0;
    if (at(".av-info")) at(".av-info").scrollTop = detailTop || 0;
    if (draft && at("#av-config")) at("#av-config").value = draft;
    const restore = field ? at('[data-field="' + field + '"]') : active?.id === "av-config" ? at("#av-config") : null;
    const questButton = keep && questPage() && ["pin", "identify"].includes(active?.dataset.av)
      ? at('[data-av="' + active.dataset.av + '"]') : null;
    const serviceFocus = keep && serviceView(page) && active?.closest(".av-service")
      ? active.id === "sleep-hours" ? at("#sleep-hours")
        : active.name === "meal" ? at('input[name="meal"]:checked') : at('[data-av="' + active.dataset.av + '"]')
      : null;
    const target = restore || questButton || serviceFocus || (focus && at(focus));
    (target?.getClientRects().length ? target : content).focus({ preventScroll: true });
    if (restore && caret != null) restore.setSelectionRange(caret, caret);
    content.scrollTop = y;
    if (questScroll.length) content.querySelectorAll(".av-quests > div").forEach((panel, i) => {
      panel.scrollTop = questScroll[i] || 0;
    });
    if (!panelOnly) showProducts();
    const storage = at(".av-storage");
    if (storage) mountStorage(storage, state.pack, gear, moveInventory, notice)
      .catch(() => notice("Vue 3D indisponible. Utilise la liste des emplacements."));
    if (page === "records")
      import("./adventure-records.js")
        .then((m) => {
          if (token === serial) m.records(content, state.records, command, notice);
        })
        .catch(() => notice("Chronos momentanément indisponibles."));
    for (const slot of content.querySelectorAll("[data-preview]")) {
      try {
        slot.innerHTML = routePreview(command("preview", { id: slot.dataset.preview }));
      } catch (e) {
        slot.textContent = e.message;
      }
    }
    const canvas = content.querySelector("canvas[data-model]");
    if (canvas)
      import("./adventure-avatar.js").then((m) => {
        if (token === serial) m.inspect(canvas, state.avatar, state.pack.items);
      });
  }
  function goBack() {
    if (gear.storage) { gear.storage = ""; return paint(true); }
    if (gear.kit || gear.selected) return toList();
    if (questPage() && (gear.stock || gear.scores)) return selectQuest(gear.quest);
    if (hasList()) {
      const id = gear.quest;
      gear.quest = "";
      paint(false);
      const entry = at('.av-quest-row[data-id="' + CSS.escape(id) + '"]');
      entry?.focus();
      return;
    }
    const previous = trail.pop();
    if (previous && state.here?.guarded) {
      load(previous.page, "", false, previous.page, previous.quest);
      const origin = previous.target && previous.action === "autonomy"
        ? at('.av-gear-links [data-av="autonomy"]') : at('[data-av="' + previous.action + '"]');
      origin?.focus();
      return;
    }
    if (backToRoom()) return dialog.close();
    if (page === "rewards") return load("feats", "");
    load(originPage || "book", "");
  }
  function change(op, data, message) {
    const item = state?.pack?.items?.find(i => i.id === data?.id);
    const result = command(op, data);
    if (result.access) return dialog.close();
    if (op === "move" && item?.kind === "jacket")
      message = data.slot === "worn" ? "Veste enfilée · Isolation renforcée" : "Veste retirée";
    if (op === "drink" && item?.waterMl && state.pack.sipMl)
      message = num(Math.min(item.waterMl, state.pack.sipMl)) + " ml bus";
    if (op === "eat" && !data.bottle && item?.carbsG)
      message = num(item.carbsG) + " g de glucides · Digestion";
    if (op === "drink" || op === "fill") tutorial.event(op);
    if (result.gesture) return dialog.close();
    load(page, remote, true);
    notice(state.pack?.busyS ? gearTime(state.pack.busyLabel, state.pack.busyS) : message);
  }
  function switchSection(section, options) {
    if (at(".av-list")?.clientHeight) gear.scroll = at(".av-list").scrollTop;
    sections[gear.section] = { ...gear, selected: "", kit: null };
    const view = section === "shop" ? "shop" : "pack";
    state = command("info", { view: section, id: "" });
    page = view;
    remote = "";
    gear = options ? { section, ...options } : sections[section] || { section };
    paint(false, gear.selected ? ".av-info" : '[data-av=section][aria-pressed=true]');
  }
  function showKit(name, updating = false) {
    gear.selected = "";
    gear.kit = { name, updating };
    paint(true, name ? ".av-info" : "#av-config");
  }
  function toList() {
    if (gear.kit) {
      gear.kit = null;
      return paint(true, "[data-av=kits]");
    }
    const id = gear.origin || gear.selected;
    gear.origin = gear.selected = "";
    paint(true, '[data-av=pick][data-id="' + CSS.escape(id) + '"]', "selection");
  }
  function compare(card, item) {
    const pane = card.querySelector(".av-compare");
    const pay = card.querySelector("[data-av=pay]");
    const swap = item.replace
      ? `<label><input type="checkbox"> Équiper et ranger l’ancien au coffre</label>` : "";
    pane.innerHTML = `${swap}<div aria-live="polite"></div>`;
    const result = pane.querySelector("[aria-live]");
    const quantity = card.querySelector("[data-quantity]");
    const update = () => {
      const count = Number(quantity?.value || 1);
      const balance = state.journey.drops - item.price * count;
      if (quantity && pay) pay.textContent = "Acheter · " + drops(item.price * count);
      const replace = pane.querySelector("input")?.checked ? item.replace.id : undefined;
      const destination = card.querySelector("[data-destination]");
      if (destination) destination.textContent = item.kind === "meal" ? "Sur place" : slotNames[replace ? "worn" : item.defaultSlot];
      if (pay) {
        pay.disabled = true;
        destination.toggleAttribute("data-short", balance < 0);
        if (balance < 0) destination.textContent = "Il te manque " + drops(-balance);
      }
      try {
        // Consumables already carry their delivery slot and mass delta in the offer.
        const trial = item.consumable
          ? consumablePreview(state.pack, item, count)
          : command("compare", { id: item.id, replace, hut: remote });
        const reserve = !replace && item.defaultSlot === "reserve" && item.kind !== "meal";
        result.innerHTML = (reserve && !pay ? "<p>Cet objet restera dans le coffre.</p>" : "") +
          comparison(trial, state.journey.guide || item.requirement || (pay && balance < 0) ? null : balance) +
          (!item.available && !item.requirement ? "<p>Indisponible pour le moment.</p>" : "");
        if (pay) {
          card.replaceId = replace;
          pay.disabled = !item.available || balance < 0 || !!state.pack.busyS;
        }
      } catch (e) {
        result.textContent = e.message;
      }
    };
    quantity?.addEventListener("change", update);
    pane.addEventListener("change", update);
    update();
  }
  async function inspect(card, tryOn) {
    const { inspect } = await import("./adventure-avatar.js");
    if (!card.isConnected) return;
    const item = card.item;
    const visible = ["worn", "hand", "pocket", "strap"];
    const slot = [item.slot, item.defaultSlot, ...(item.slots || [])].find(s => visible.includes(s)) || "worn";
    const outfit = tryOn ? state.pack.items.filter(i => i.qty && i.id !== item.id &&
      !(slot === "worn" && i.slot === "worn" && i.kind === item.kind)) : [];
    const canvas = card.querySelector("canvas");
    const fresh = canvas.cloneNode();
    canvas.replaceWith(fresh);
    inspect(fresh, tryOn ? state.avatar : null, [...outfit, { ...item, slot }]);
  }
  let candidate;
  function showPlacement(id, site) {
    const { candidate: row } = command("camp-preview", { id, site });
    candidate = { id, site };
    placement.innerHTML = campPreviewPanel(row, state.campSites[id]);
    placement.classList.toggle("blocked", !!row.error);
    placement.hidden = false;
    if (dialog.open) dialog.close();
    placement.querySelector('[aria-pressed="true"]').focus({ preventScroll:true });
  }
  function hidePlacement() {
    placement.hidden = true;
    placement.replaceChildren();
    candidate = null;
  }
  function cancelPlacement() {
    const {id, site} = candidate;
    command("camp-preview-close");
    hidePlacement();
    load("pack", "", true);
    const origin = at('[data-av="camp-preview"][data-id="' + CSS.escape(id) + '"]');
    const select = origin?.closest(".av-camp-sites")?.querySelector("select");
    if (select?.querySelector('option[value="' + site + '"]:enabled')) {
      select.value = String(site);
      select.dispatchEvent(new Event("change", { bubbles:true }));
    }
    origin?.focus();
  }
  function selectQuest(id, stock = null, scores = null) {
    gear.scores = scores;
    gear.stock = stock;
    const list = at(".av-quest-list");
    const scroll = list?.scrollTop;
    gear.quest = id;
    paint(false, ".av-quest-detail");
    if (list && !singleColumn()) at(".av-quest-list").scrollTop = scroll;
    if (!list && singleColumn()) at(".av-quest-detail").scrollIntoView({ block: "start" });
  }
  function confirmObjective(id) {
    if (state.journey.pin && state.journey.pin !== id && warning()) {
      return window.confirm(warning() + (id ? " Remplacer ton objectif ?" : " Abandonner ton objectif ?"));
    }
    return !id || !state.journey.pin || state.journey.pin === id ||
      window.confirm("Remplacer l’objectif actuel ? La progression de sa prime sera réinitialisée.");
  }
  function travel(id, op = "gps", { activate, path, record } = {}) {
    const current = live.suspendedWalk || (live.walkRemaining != null && live.walkName !== "À vue" && live.walkName);
    if (current && !window.confirm("Remplacer l’itinéraire « " + current + " » par ce trajet ?")) return;
    let activated = false;
    try {
      if (activate) {
        if (!confirmObjective(id)) return;
        command("pin", { id });
        activated = true;
      }
      command(op, op === "plan-guide" ? { id, trip: state.trip, expected: state.stages.saved.plan } : { id, wall: path, record });
      if (op === "gps" && id.startsWith("hospice-")) tutorial.event("loop");
      compass.aim(null);
      if (live.paused) document.getElementById("rh-pause").click();
      dialog.close();
    } catch (error) {
      if (activated) {
        gear.quest = id;
        load(page, remote, true);
        return notice("Objectif activé. Départ impossible. " + error.message);
      }
      if (!dialog.open) load("map", "");
      notice(error.message);
    }
  }
  // Paint before sampling routes. A canceled or edited draft must not be saved.
  async function beginProjection(el) {
    const token = serial;
    el.disabled = true;
    el.textContent = "Calcul en cours…";
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    return dialog.open && token === serial;
  }

  // Keep the guardian underneath the exercise. Neither school sends
  // movement, equipment or completion commands to the expedition.
  let practice;
  function closePractice() {
    practice?.();
    practice = null;
  }
  async function practiceAtHut(button, sport) {
    if (practice || !state.here?.guarded || state.store || page !== "advice") return;
    const token = serial;
    button.disabled = true;
    try {
      const mount = await loadSport(sport);
      if (practice || !dialog.open || token !== serial || !button.isConnected) return;
      practice = mount(document.body, {
        owner: document.body.dataset.account, fromRefuge: true, onExit: closePractice,
      });
    } finally {
      button.disabled = false;
    }
  }

  async function action(e) {
    const lesson = e.target.closest("[data-lesson]");
    if (lesson) return tutorial.handle(lesson.dataset.lesson);
    const el = e.target.closest("[data-av]");
    if (!el || el.disabled) return;
    e.preventDefault();
    e.stopPropagation();
    if (el.dataset.av === "free-hands") {
      const item = state.pack.items.find(i => i.id === el.dataset.id);
      if (!item) return;
      const op = item.kind === "food" ? "eat" : item.kind === "bottle" ? "drink" : item.kind === "battery" ? "battery" : "blanket";
      const verb = { eat: "manger", drink: "boire", battery: "changer la pile", blanket: "déplier la couverture" }[op];
      if (!offer?.(el, { op, id: item.id }, item.name, verb, item.handError, () => dialog.close()))
        notice(item.handError);
      return;
    }
    if (el.dataset.handError) return notice(el.dataset.handError);
    const { av, id = "", slot, name, mode } = el.dataset;
    notice("");
    try {
      if (av === "sequence-stop") {
        stopSequence.hidden = true;
        return sequence.stop();
      }
      if (av === "sequence-start") {
        sequence.start(gear.steps, live);
        gear.steps = [];
        return dialog.close();
      }
      if (av === "sequence-add" || av === "sequence-remove") {
        const steps = gear.steps ??= [];
        if (av === "sequence-add") {
          const step = packActions(state)[id];
          if (!canAdd(steps, step)) return;
          steps.push(step);
        } else steps.splice(Number(id), 1);
        const editor = at(".av-sequence");
        editor.outerHTML = sequenceEditor(state, steps);
        at(".av-sequence").open = true;
        const focus = at(`[data-av="${av}"][data-id="${id}"]:enabled`) ||
          at(".av-sequence button:enabled") || at(".av-sequence summary");
        focus.focus({ preventScroll: true });
        return;
      }
      if (av === "paraglider") {
        dialog.close();
        paraglider.open();
        return;
      }
      if (av === "rock") {
        const r = live.journal.rock;
        if (!r || e.detail > 1 || r.action === "rappel") return;
        if (r.action === "rest") return wallChoices(r);
        command("rock", { rock: r.action === "climb" ? "downclimb" : "climb" });
        return;
      }
      if (av === "sacs") {
        const route = live.journal.sacs;
        if (route && e.detail <= 1) {
          command("sacs", { forward: route.active ? !route.forward : route.forward });
          compass.aim(null);
        }
        return;
      }
      if (av === "climb-trial" || av === "climb-choose") {
        if (e.detail > 1) return;
        const panel = el.closest("[data-trial]");
        const start = panel.querySelector("[data-trial-start]");
        const result = panel.querySelector("[data-trial-result]");
        const trial = command("climb-trial", av === "climb-choose"
          ? { id: "choose", choice: id, clock: Number(el.dataset.clock) } : { id });
        start.hidden = !trial.left;
        result.hidden = !!trial.left;
        result.innerHTML = trial.left ? "" : climbingTrial(trial);
        (trial.left ? start.querySelector("button") : result).focus();
        return;
      }
      if (av === "finish-outing") {
        finishOuting(load, command, notice, state.journey.pin);
        at(".av-entries [aria-pressed=true]")?.focus();
        return;
      }
      if (av === "entry") {
        gear.entry = Number(id);
        paint(true, ".av-log-detail");
        at('.av-entries [aria-pressed=true]').scrollIntoView({ block: "nearest", inline: "nearest" });
        at(".av-log-detail").scrollIntoView({ block: "nearest" });
        return;
      }
      if (av === "first-loop") return load("board", "", false, "board", "hospice-loop");
      if (av === "resume" || av === "sos-pause") return document.getElementById("rh-pause").click();
      if (av === "show-map") return dialog.close();
      if (av === "explore-view") return toggleMap();
      if (av === "exit") return command("exit");
      if (av === "close") return dialog.close();
      if (av === "back-trip") {
        gear.selected = gear.kit = null;
        return goBack();
      }
      if (av === "back" || av === "item-close") return goBack();
      if (av === "quest-scores") {
        const trek = state.traverses?.find(t => t.id === id);
        const stops = trek?.stops || [gear.trips.find(t => t.site.id === id).site];
        const from = state.here;
        const { attempts } = command("info", { view: "records" }).records;
        const token = serial;
        const { expeditionScores } = await import("./adventure-records-board.js");
        if (!dialog.open || token !== serial) return;
        const scores = {
          id, category: state.traverseTeam > 1 ? "rope" : "solo",
          result: { board: [], status: "Chargement…" },
          get html() {
            return expeditionScores(from, stops, trek?.times, attempts, this.result.board, this.result.status, this.category);
          },
        };
        selectQuest(id, null, scores);
        const result = await import("./adventure-records.js").then(m => m.publishedTimes())
          .catch(() => ({ board: [], status: "Classement indisponible" }));
        if (dialog.open && gear.scores === scores && at("[data-scores]")) {
          scores.result = result;
          at("[data-scores]").innerHTML = scores.html;
        }
        return;
      }
      if (av === "traverse-estimate" || av === "traverse-start") {
        const trek = state.traverses.find(t => t.id === id);
        const stages = traverseStages(trek);
        if (!await beginProjection(el)) return;
        try {
          if (av === "traverse-estimate") {
            gear.estimate = { id, legs: command("itinerary", { stages }).stages };
            return selectQuest(id);
          }
          command(av, { trip: state.trip, from: state.here.id, expected: state.savedPlan, stages });
          itineraryTrip = null;
          load("autonomy", "");
          notice("Traversée démarrée. Le carnet suit tes étapes, même après une nuit.");
        } catch (error) {
          selectQuest(id);
          throw error;
        }
        return;
      }
      if (av === "quest" || av === "quest-ready") return selectQuest(id);
      if (av === "group-return") {
        dialog.close();
        return partyUI?.showGroup();
      }
      if (av === "group-quest") {
        const party = await group;
        if (!party?.canPropose()) return notice("Vérifie ton groupe et ta connexion.");
        dialog.close();
        return party.proposeQuest(id);
      }
      if (av === "quest-start") return travel(id, "gps", { activate: true });
      if (av === "loop-override") {
        const choices = el.closest(".av-depart").querySelector("[data-override]");
        choices.hidden = false;
        el.hidden = true;
        choices.querySelector("button").focus();
        return;
      }
      if (av === "quest-pack") return selectQuest(id, command("info", { view: "reserve" }).pack);
      if (av === "practice") return await practiceAtHut(el, id);
      if (av === "school-kit") {
        if (e.detail > 1 || !state.here?.guarded || state.store) return;
        const reserve = !state.journey.schoolKit;
        return change("school-kit", { reserve }, reserve ? "Kit réservé · Cherche Le Rocher de la prairie sur la carte" : "Réservation annulée");
      }
      if (av === "tablet") return change("buy", { id: "pastille-eau" }, "Pastille de purification · −1 goutte");
      if (av === "quest-buy") {
        const offer = gear.stock?.shop.find(i => i.id === id);
        if (!offer?.available || !state.here?.guarded) return;
        return change("buy", { id }, offer.name + (offer.price ? " · −" + drops(offer.price) : " · Offert"));
      }
      if (av === "plan-guide") return travel(id, av);
      if (av === "plan-edit") return editStages(0);
      if (av === "plan-cancel") {
        if (state.stages.editing) delete state.stages.result;
        stageDraft(state);
        delete state.stages.confirm;
        return paint(true, '[data-av="plan-edit"]');
      }
      if (av === "plan-forget") {
        state.stages.confirm = true;
        return paint(true, '[data-av="plan-cancel"]');
      }
      if (av === "plan-save" || av === "plan-clear") {
        const clear = av === "plan-clear";
        const request = { trip: state.trip, expected: state.stages.saved.plan, stages: stageRequest() };
        if (!clear && !await beginProjection(el)) return;
        try {
          command(av, request);
        } catch (error) {
          paint(true, '[data-av="' + av + '"]');
          throw error;
        }
        itineraryTrip = null;
        load("autonomy", "");
        notice(clear ? "Plan effacé. Tes visites restent dans le carnet." : "Plan et prévisions enregistrés dans le carnet.");
        return;
      }
      if (av === "equip-plan") {
        const plan = gear.trips.find(t => t.site.id === id)?.route?.forecast?.plan;
        if (!plan) return;
        gear.quest = id;
        return change("equip-plan", { layout: plan.layout }, "Équipement ajusté. Estimation mise à jour.");
      }
      if (av === "ambition") {
        command("ambition", { id: id === "clear" ? "" : id });
        load(page, remote);
        notice(id === "clear" ? "Sommet retiré." : "Sommet enregistré.");
      }
      if (av === "stage-add") {
        if (draftStages.length + state.stages.saved.plan.completed < state.stages.limit) draftStages.push({ id: "" });
        return editStages(draftStages.length - 1);
      }
      if (av === "stage-remove") {
        draftStages.splice(Number(id), 1);
        return editStages(Math.min(Number(id), draftStages.length - 1));
      }
      if (av === "stage-estimate") {
        if (!await beginProjection(el)) return;
        try {
          const info = command("info", { view: "autonomy" });
          stageDraft(info, null, state.stages.editing);
          state = info;
          state.stages.result = command("itinerary", { stages: stageRequest() }).stages;
        } catch (error) {
          delete state.stages.result;
          paint(true, '[data-av="stage-estimate"]');
          throw error;
        }
        paint(true, ".av-stages-result");
        at(".av-stages-result").scrollIntoView({ block: "start" });
        return;
      }
      if (el.dataset.section) return load(av, id, false, el.dataset.section);
      if (av === "section") {
        const need = trail.at(-1)?.need;
        return switchSection(id, need && !sections[id] ? { category: need } : undefined);
      }
      if (av === "prepare" && questPage()) {
        const target = at(".av-quest-detail").dataset.target;
        const stock = state.pack.items.some(i => i.reserve && i.kind === (id === "water" ? "bottle" : "food"));
        trail.push({ page, action: av, quest: target, target, need: id });
        return switchSection(stock || id === "water" ? "reserve" : "shop", { category: id });
      }
      if (av === "department") {
        const select = at('[data-field="category"]');
        select.value = select.value === id ? "" : id;
        select.dispatchEvent(new Event("input", { bubbles: true }));
        return;
      }
      if (av === "browse") return switchSection("reserve", { category: id });
      if (av === "manage") return switchSection(el.dataset.stock, { selected: id });
      if (av === "clear") {
        gear = { section: gear.section };
        return paint(false, ".av-list");
      }
      if (av === "sync") return (await import("./adventure-sync.js")).openAdventureSync();
      if (av === "people" || av === "notices" || av === "share") {
        const m = await import("./adventure-presence.js");
        if (av === "share") return m.shareSite(id);
        return av === "notices" ? m.openPeople("board", id || gear.quest) : m.openPeople();
      }
      if (av === "sight") {
        command("sight");
        optics.querySelector("span").textContent = "";
        return dialog.close();
      }
      if (av === "observe") {
        let result;
        try {
          const target = command("observe");
          result = target.name + " · " + (target.access.reason || target.access.level);
        } catch (e) {
          result = e.message;
        }
        optics.querySelector("span").textContent = result;
        return;
      }
      if (av === "identify") return change("identify", { id }, "Repère ajouté à ta carte.");
      if (av === "journal-door") {
        dialog.close();
        return goal.click();
      }
      if (av === "suggest") {
        if (live.journal.distress) return load("rescue", "");
        if (live.journal.incident) return load("incident", "");
        if (live.journal.camp) return load("pack", "");
        const door = live.journal.door;
        if (door && !live.journal.busy && !live.journal.rest) {
          const result = command(door.ready ? "enter" : "door", { id: door.id });
          if (result.starter) starter = true;
          if (live.paused) document.getElementById("rh-pause").click();
          return;
        }
        if (live.journal.effect || live.journal.waiting) return load("book", "");
        if (live.journal.rest?.kind === "recovery") return load("report", "");
        if (live.journal.rest || live.journal.busy) return load("book", "");
        if (live.journal.guarded) return load("refuge", "");
        if (live.journal.goal) return travel("", "approach");
        return load("start", "");
      }
      if (av === "storage") {
        gear.storage = id;
        gear.yaw = 0;
        gear.scroll = 0;
        return paint(false, ".av-storage canvas[tabindex]");
      }
      if (av === "stow") return;
      if (av === "loot") {
        const group = el.closest(".av-loot");
        group.querySelector('[aria-pressed="true"]').setAttribute("aria-pressed", "false");
        el.setAttribute("aria-pressed", "true");
        group.querySelector("small").textContent = el.getAttribute("aria-label");
        return;
      }
      if (av === "feat-list") {
        gear.completed = id === "done";
        return paint(false, '.av-feat-switch [aria-pressed="true"]');
      }
      if (av === "pick") {
        if (page === "character") {
          originPage = page;
          return switchSection("pack", { selected: id, origin: id });
        }
        if (el.matches(".av-anchor")) return switchSection("pack", { selected: id });
        gear.kit = null;
        gear.origin = id;
        gear.selected = id;
        return paint(true, ".av-info", "selection");
      }
      if (av === "try") {
        const on = el.dataset.trying !== "true";
        el.dataset.trying = String(on);
        el.textContent = on ? "Voir l’objet" : "Essayer";
        return inspect(el.closest(".av-detail"), on);
      }
      if (av === "cancel") return el.closest(".av-preview").remove();
      if (av === "pay") {
        const item = state.pack.shop.find(row => row.id === id);
        const detail = el.closest(".av-detail");
        const replace = detail.replaceId;
        const count = Number(detail.querySelector("[data-quantity]")?.value || 1);
        if (count > 1 && count <= 9 && item.consumable && item.kind !== "meal" && !item.sponsored) {
          // Each purchase is validated separately by the engine, including bag capacity.
          let bought = 0, reason = "";
          try {
            for (; bought < count; bought++) command("buy", { id });
          } catch (error) {
            reason = " · " + error.message;
          }
          load(page, remote, true);
          return notice(`${item.name} ×${bought} · −${drops(item.price * bought)}${reason}`);
        }
        const place = item.kind === "meal" ? "Consommé sur place" : slotNames[replace ? "worn" : item.defaultSlot];
        return change("buy", { id, replace }, item.name + " · " + place + (item.sponsored ? " · Offert par le Hérisson" : item.requirement ? " · Retrait gratuit" : " · −" + drops(item.price)));
      }
      if (av === "bearing") {
        compass.aim(state.places.find(x => x.id === id));
        return dialog.close();
      }
      if (av === "route") {
        const route = command("preview", { id });
        content.querySelector(".av-preview")?.remove();
        const card = document.createElement("section");
        card.className = "av-preview";
        card.innerHTML =
          "<h3>" +
          esc(route.name) +
          "</h3>" +
          routePreview(route) +
          '<div class="av-actions"><button data-av="cancel">Retour</button>' +
          '<button class="av-primary" data-av="gps" data-id="' +
          esc(id) +
          '">' +
          (live.journal.room ? "Sortir et lancer le GPS" : route.access?.reason ? "Approcher au GPS" : "Lancer le GPS") +
          "</button></div>";
        content.prepend(card);
        content.scrollTop = 0;
        return;
      }
      if (["gps", "approach", "follow"].includes(av)) {
        return travel(id, av, { record: el.dataset.record });
      }
      if (av === "stop") {
        document.querySelector('[data-h="stop-walk"]').click();
        return dialog.close();
      }
      if (av === "camp-refresh") return load("pack", "", true);
      if (av === "camp-cancel") return cancelPlacement();
      if (av === "camp-turn") return showPlacement(candidate.id, Number(id));
      if (av === "camp-confirm") {
        command("camp-confirm");
        return hidePlacement();
      }
      if (av === "pitch" || av === "camp-preview") {
        const site = el.closest(".av-camp-sites")?.querySelector("[data-camp-site]")?.value ?? state.campSites[id][0].site;
        const now = command("info");
        if (Math.hypot(now.p[0] - state.p[0], now.p[1] - state.p[1]) > 0.5) {
          load("pack", "", true);
          return notice("Tu as bougé. Arrête-toi et choisis à nouveau ton emplacement.");
        }
        if (av === "camp-preview") return showPlacement(id, Number(site));
        command("pitch", {id, site:Number(site)});
        return dialog.close();
      }
      if (av === "camp-view" || av === "camp-inside" || av === "camp-dream" || av === "camp-fire" || av === "cook") {
        command(av, { id });
        return dialog.close();
      }
      if (av === "fold") {
        const message = state.status.camp?.remaining ? "Montage annulé." : "Abri replié.";
        if (command(av, { id }).departure) return dialog.close();
        load(page, remote, true);
        return notice(message);
      }
      if (av === "half-board" || av === "sleep" || av === "nap" || av === "camp-sleep" || av === "camp-nap") {
        command(av, (av === "sleep" || av === "half-board") ? { hours: at("#sleep-hours").valueAsNumber } : av.startsWith("camp-") ? { id } : {});
        return dialog.close();
      }
      if (av === "call") {
        command("rescue", {
          trip: state.trip, fee: state.journey.rescueCost, destination: state.journey.destination.id,
        });
        return dialog.close();
      }
      if (av === "rename") {
        const { createAvatar } = await import("./adventure-avatar.js");
        const avatar = await createAvatar(state.avatar);
        if (avatar) change("avatar", { avatar }, "Pseudo enregistré.");
        return;
      }
      if (av === "pin") {
        if (!confirmObjective(id)) return;
        compass.aim(null);
        if (!id && !state.here?.guarded && questPage()) {
          command("pin", { id });
          return dialog.close();
        }
        if (questPage()) gear.quest = id || state.journey.pin;
        return change("pin", { id }, id ? "Expédition démarrée." : "Expédition abandonnée.");
      }
      if (av === "decide") {
        command("decide", { choice: id });
        return dialog.close();
      }
      if (av === "serve") {
        const meal = state.pack.shop.find(i => i.id === id && i.kind === "meal");
        if (!meal?.available || id !== at('input[name="meal"]:checked')?.value) return;
        command("buy", { id });
        // A second serving always requires a new selection.
        gear.meal = "";
        load(page, remote, true);
        return notice(meal.name + (meal.sponsored ? " · Offert par le Hérisson" : " · −" + drops(meal.price)));
      }
      if (av === "solidarity") return change(av, {}, "Repas solidaire servi");
      if (av === "cup") return change("cup", {}, "Eau du refuge · " + num(state.pack.sipMl) + " ml");
      if (av === "kits") return gear.kit ? toList() : showKit(state.pack.plans[0]?.name || "");
      if (av === "kit-close") return toList();
      if (av === "kit-cancel") {
        const previous = gear.kit.name || state.pack.plans[0]?.name;
        return previous ? showKit(previous) : toList();
      }
      if (["kit-new", "kit-update", "save", "load"].includes(av) && !state.here?.guarded)
        return notice("Rejoins un refuge gardé pour modifier ou équiper tes kits.");
      if (av === "kit-new") return showKit("");
      if (av === "kit-update") return showKit(gear.kit.name, true);
      if (av === "save") {
        const { updating } = gear.kit;
        const kitName = updating ? gear.kit.name : at("#av-config").value.trim();
        if (!updating && state.pack.plans.some(p => p.name === kitName))
          return notice("Ce nom de kit existe déjà.");
        const invalid = at(".av-kit-choice:has(input:checked) input:invalid");
        if (invalid) return invalid.reportValidity();
        const layout = readKit();
        if (!Object.keys(layout).length) return notice("Sélectionne au moins un objet.");
        command("save", { name: kitName, layout });
        gear.kit = { name: kitName };
        load(page, remote, true);
        return notice(updating ? "Kit mis à jour." : "Kit créé.");
      }
      if (av === "load") {
        if (command("load", { name }).access) return dialog.close();
        gear.kit = null;
        load(page, remote, true);
        return notice(state.pack.busyS ? "Changement d’équipement en cours." : "Kit équipé.");
      }
      if (av === "view-track") {
        if (state.status.room) command("exit");
        if (live?.camera !== "map") command("explore-view");
        explorer.start(command("info", { view: "map" }), id);
        return dialog.close();
      }
      if (["lantern-on", "lantern-off", "lantern-charge", "fill", "drink", "move", "eat", "light", "battery", "blanket"].includes(av)) {
        return change(
          av,
          { id, slot, side: el.dataset.side, name, bottle: el.dataset.bottle, mode: mode == null ? undefined : Number(mode) },
          {
            fill: "Contenants remplis.",
            drink: "Gorgée prise.",
            eat: el.dataset.bottle && !state.pack.items.find(i => i.id === el.dataset.bottle)?.waterMl ? "Produit ajouté. Remplis le contenant." : id === "pastille-eau" ? "Eau traitée dans le contenant choisi." : el.dataset.bottle ? "Boisson préparée. Bois pour absorber les glucides." : "Apport enregistré.",
            "lantern-charge": "Lanterne rechargée.",
            "lantern-on": "Lanterne allumée.",
            "lantern-off": "Lanterne éteinte.",
            battery: "Batterie remplacée.",
            blanket: "Couverture dépliée. Tu te réchauffes progressivement.",
            light: "Éclairage réglé.",
            move: "Emplacement modifié.",
          }[av],
        );
      }
      if (Object.hasOwn(names, av)) {
        if (dialog.open && (page === "guide" || page === "collections" || page === "outings" || page === "character" || page === "map")) originPage = page;
        if (Object.hasOwn(chapters, av)) {
          load(av, "");
          at(".av-pages [aria-current]")?.focus({ preventScroll: true });
          return;
        }
        const target = el.hasAttribute("data-plan-list") ? "" : at(".av-quest-detail")?.dataset.target;
        if (dialog.open && (serviceView(page) || page === "autonomy") && trail.at(-1)?.page === av) return goBack();
        if (dialog.open && (questPage() || serviceView(page) ||
          page === "refuge" && (serviceView(av) || ["board", "advice"].includes(av)))) {
          trail.push({ page, action: av, quest: gear.quest, target });
        }
        load(av, id, false, av, av === "board" && !singleColumn() ? target : "");
      }
    } catch (error) {
      if (candidate) cancelPlacement();
      else if (!dialog.open) load("book", "");
      notice(error.message);
    }
  }
  let starter = false;
  const room = refugeRoom(action, party);
  const tutorial = mountTutorial(dialog, (view, km) => {
    if (view === "isard") return load("board", "", false, "board", "isard");
    if (view === "loop" || view === "meadow")
      return load("board", "", false, "board", km || view === "meadow" ? "hospice-2" : "hospice-loop");
    load(view, "");
  }, showControls, name => feed.announce({ kind: "context", name }), () => command("verification").avatar);
  const pins = document.createElement("section");
  pins.id = "av-visited";
  pins.hidden = true;
  pins.setAttribute("aria-label", "Joueurs et lieux sur la carte");
  const players = document.createElement("div");
  const placesLayer = document.createElement("div");
  pins.append(players, placesLayer);
  document.body.append(pins);
  const flat = fallbackMap(command, name => feed.announce({ kind: "context", name }), () => tutorial.event("map-pan"));
  const explorer = exploration(flat.control, () => load("map", ""), () => { delete pins.dataset.rev; });
  const placeCard = document.createElement("dialog");
  placeCard.id = "av-place";
  placeCard.setAttribute("aria-labelledby", "av-place-title");
  document.body.append(placeCard);
  placeCard.onclick = e => {
    if (e.target !== placeCard) return;
    const r = placeCard.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) placeCard.close();
  };
  const playerPins = new Map();
  window.addEventListener("adventure-people", ({ detail }) => {
    const visible = new Set();
    for (const peer of detail?.peers || []) {
      if (!peer.outdoors) continue;
      visible.add(peer.id);
      let pin = playerPins.get(peer.id);
      if (!pin) {
        pin = document.createElement("button");
        pin.id = "av-peer-" + peer.id;
        pin.className = "av-player";
        pin.type = "button";
        pin.setAttribute("aria-haspopup", "dialog");
        pin.append(placeIcon("player"), document.createElement("span"));
        players.append(pin);
        playerPins.set(peer.id, pin);
      }
      setText(pin.lastChild, peer.altitude == null ? peer.name : peer.name + " · " + Math.round(peer.altitude) + " m");
      pin.onclick = () => {
        placeCard.innerHTML = mapPlayer(peer);
        placeCard.querySelector(".av-pin-close").onclick = () => placeCard.close();
        const go = placeCard.querySelector(".av-pin-go");
        if (go) go.onclick = () => {
          try {
            command("presence", { event: "rendezvous", id: peer.id });
            placeCard.close();
          } catch (error) {
            placeCard.querySelector('[role="status"]').textContent = error.message;
          }
        };
        placeCard.showModal();
      };
    }
    for (const [id, pin] of playerPins) {
      if (visible.has(id)) continue;
      pin.remove();
      playerPins.delete(id);
    }
  });
  const wall = document.createElement("dialog");
  let manualPitch;
  wall.className = "av-dialog";
  wall.id = "av-wall";
  wall.setAttribute("aria-labelledby", "av-wall-title");
  document.body.append(wall);
  function goalControl(s, info, rock, cable) {
    if (s.idlePaused) return ["resume", resume.textContent];
    if ((rock || cable) && s.paused) return ["resume", "Reprendre"];
    if (info?.checkPack) return ["pack", "Ouvrir le sac"];
    if (rock) return ["rock", wallLabel(rock), rock.action === "rappel"];
    if (cable?.closed) return ["sacs", "Voie fermée", true];
    if (cable) return ["sacs", cable.active ? "Demi-tour" : cable.forward ? "Sacs · Grimper" : "Sacs · Désescalader"];
    return ["suggest", nextStep(s.journal, s.walkRemaining ?? (s.suspendedWalk ? 0 : null), s.walkName)];
  }

  function wallLabel({ action, section, total, closure, name, ice, belayed, belayedAscent, relay }) {
    if (belayed) return "Assuré · Demi-tour";
    if (relay && partyUI?.relayPartners().some(p => p.active)) {
      const station = section === 0 ? "Pied" : section === total ? "Sommet" : `Relais ${section}`;
      return station + " · Assurage en cours";
    }
    if (belayedAscent) return `Longueur ${section + 1}/${total} · Assuré · Grimper`;
    if (action === "rappel") return "En rappel";
    if (action !== "rest") return "Demi-tour";
    if (section > 0 && section < total) return `Relais ${section} · Choisir`;
    if (closure) return ice ? "Glace fermée · Détails" : "Voie fermée · Détails";
    return section === total ? "Sommet · Descendre" : name + " · Grimper";
  }
  function wallChoices(r) {
    const top = r.section === r.total;
    const relay = r.section > 0 && !top;
    const manual = prairieAvailable(live);
    const kit = r.schoolKit ? "Kit réservé sur place · Garde les mains libres" : r.ice ? "Glace raide · Casque, baudrier et crampons équipés, piolet en main" : `Corde de ${r.rope} m minimum`;
    const closed = r.closure;
    const partners = r.action === "rest" && r.relay && live.journal.size > 1 ? partyUI?.relayPartners() || [] : [];
    const active = partners.find(p => p.active);
    wall.innerHTML = `<header><h2 id="av-wall-title">${esc(r.name)}</h2></header>
      <div class="av-scroll"><p>Voie fictive · ${r.total} longueur${r.total === 1 ? "" : "s"} · ${esc(kit)}</p>
      ${manual ? `<p>Fatigue des bras au départ · <strong data-pitch-fatigue>${armFatigueLabel()}</strong></p>
        <p data-pitch-surface>${surfaceAdvice()}</p>` : ""}
      ${closed ? "<p>" + esc(r.closure) + "</p>" : ""}
      ${relay ? "<p>Repos au relais " + r.section + ". Tu récupères tant que le temps avance.</p>" : ""}
      ${!relay && !r.ice && !r.relay && live.journal.size > 1 ? "<p>Pour assurer, arrête-toi à un mètre au plus du pied ou du sommet, mains libres et kit prêt.</p>" : ""}
      ${partners.length ? `<p>${active ? "Tu assures " + esc(active.name) + ". Si tu pars, l’assurage prend fin." : "Reste ici pour retenir une glissade sur une longueur voisine."}</p>
      ${active ? '<button data-assure="">Arrêter d’assurer</button>' :
        partners.map(p => `<button data-assure="${esc(p.id)}">Assurer ${esc(p.name)}</button>`).join("")}` : ""}
      <p data-ascent-belay role="status" ${r.belayedAscent ? "" : "hidden"}>Assurage confirmé pour la montée.</p>
      <p class="av-notice" role="status" hidden></p></div>
      ${manual ? '<button data-manual-pitch>Grimper prise par prise · 3</button>' : ""}
      ${top || closed ? "" : '<button class="av-primary" data-rock="climb">Grimper la longueur ' + (r.section + 1) + '</button>'}
      ${r.section && !r.ice && (relay || !closed) ? '<button class="av-primary" data-rock="rappel">Descendre en rappel</button>' : ""}
      ${relay || (top && !closed) ? '<button data-rock="downclimb">Désescalader</button>' : ""}
      ${relay && live.journal.size > 1 ? '<button data-belay>Signaler « Suis-moi »</button>' : ""}
      <button value="close">${relay ? "Rester au relais" : "Fermer"}</button>`;
    wall.dataset.closure = r.closure || "";
    wall.showModal();
  }
  function armFatigueLabel() {
    return Math.round(100 * (live.fatigue?.arms ?? 0)) + " %";
  }
  function surfaceAdvice() {
    const surface = wallSurface(live.weather);
    return surface.label + (surface.severity
      ? " · Privilégie les gros bacs. Les prises marquées d’une goutte fatiguent davantage les bras."
      : " · Bonne adhérence des prises.");
  }
  wall.onclick = async e => {
    const button = e.target.closest("button");
    if (!button) return;
    try {
      if (button.hasAttribute("data-manual-pitch")) {
        button.disabled = true;
        const { mountClimb } = await import("./climbing/game.js");
        if (!wall.open || !button.isConnected) return;
        if (!prairieAvailable(live)) throw new Error("Vérifie les conditions au pied de la voie.");
        manualPitch = prairieSession(options => mountClimb(document.body, {
          ...options, readArmFatigue: () => live?.fatigue?.arms, readWeather: () => live?.weather,
        }));
        compass.aim(null);
      }
      if (button.hasAttribute("data-belay") && live.journal.size > 1) {
        window.dispatchEvent(new CustomEvent("adventure-party-gesture", { detail: { gesture: "follow" } }));
      }
      if (button.hasAttribute("data-assure")) {
        partyUI.assure(button.dataset.assure, live.journal.rock?.relay);
      }
      if (button.dataset.rock) {
        command("rock", { rock: button.dataset.rock });
        partyUI?.assure(null);
        compass.aim(null);
      }
      wall.close();
    } catch (error) {
      button.disabled = false;
      const problem = wall.querySelector(".av-notice");
      problem.textContent = error.message;
      problem.hidden = false;
    }
  };
  let sacsPin, rockPins = [], mapPlaces = [];
  placesLayer.addEventListener("click", e => {
    const id = e.target.closest("button")?.dataset.id;
    if (!id) return;
    const known = id === "sacs" ? sacsPin : rockPins.find(p => p.id === id) || explorer.known(id);
    const place = known && !known.visited ? known : command("visited", { id }).place;
    if (!place) return;
    let route;
    const enter = live.journal.door?.id === id && goal.classList.contains("av-enter");
    const direct = ["eau", "ferrata", "rock"].includes(place.kind);
    if (!place.referenceOnly && !direct && !enter && (live.journal.gps || live.journal.door?.ready)) {
      try { route = command("preview", { id }); } catch { /* Distance directe si le calcul est indisponible. */ }
    }
    if (direct) {
      const [x,y] = live.journal.position;
      place.distance = Math.hypot(place.xy[0]-x, place.xy[1]-y);
    }
    placeCard.innerHTML = mapPlace(place, route, enter);
    placeCard.querySelector(".av-pin-close").onclick = () => placeCard.close();
    const go = placeCard.querySelector(".av-pin-go");
    if (!go) return placeCard.showModal();
    const bearing = !enter && known && !known.visited && (!live.journal.gps || direct);
    if (bearing) go.textContent = "Indiquer le cap";
    go.onclick = () => {
      placeCard.close();
      if (bearing) return compass.aim(place);
      if (!enter) travel(id);
      else if (live.journal.door?.id === id && goal.classList.contains("av-enter")) goal.click();
    };
    if (["rock", "ferrata"].includes(place.kind)) {
      const plan = command("wall-plan", { id });
      go.insertAdjacentHTML("beforebegin", wallPlan(plan, live.journal.gps));
      for (const button of placeCard.querySelectorAll("[data-path]")) button.onclick = () => {
        const path = button.dataset.path;
        const status = placeCard.querySelector('[role="status"]');
        status.hidden = false;
        try {
          const preview = command("preview", { id, wall: path });
          const block = preview.access?.firstBlock?.reason || preview.access?.reason;
          if (block) { status.textContent = block; return; }
          if (!window.confirm(button.textContent + " · " + metres(preview.metres) + " · ≈ " + clock(preview.seconds) + " ?")) return;
          placeCard.close();
          travel(id, "gps", { path });
        } catch (error) { status.textContent = error.message; }
      };
    }
    placeCard.showModal();
  });
  function toggleMap() {
    try {
      command("explore-view");
      if (dialog.open) dialog.close();
    } catch (error) {
      if (dialog.open) notice(error.message);
      else load("map", "");
    }
  }
  const compass = navigation(flat.control, toggleMap);
  dialog.addEventListener("change", ({target}) => {
    if (target.matches("[data-score-category]") && gear.scores) {
      gear.scores.category = target.value;
      at("[data-scores]").innerHTML = gear.scores.html;
      return;
    }
    if (target.matches("[data-quest-sort]")) {
      questOrder = gear.order = target.value;
      paint(true, "[data-quest-sort]");
      return;
    }
    if (target.matches(".av-family")) {
      for (const section of content.querySelectorAll("[data-family]"))
        section.hidden = section.dataset.family !== target.value;
      return;
    }
    if (target.matches("[data-stage]")) {
      const index = Number(target.dataset.stage);
      draftStages[index] = { id: target.value };
      return editStages(index);
    }
    if (target.matches("[data-night]")) {
      const index = Number(target.dataset.night);
      const stage = draftStages[index];
      stage.stay = target.value === "camp" ? null : { service: target.value, hours: stage.stay?.hours ?? 8 };
      return editStages(index, "night");
    }
    if (target.matches("[data-meals], [data-light]")) {
      const field = target.hasAttribute("data-meals") ? "meals" : "light";
      const index = Number(target.dataset[field]);
      const stage = draftStages[index];
      stage.options = { meals: "dinner", light: "off", ...stage.options, [field]: target.value };
      return editStages(index, field);
    }
    if (target.matches("[data-hours]")) {
      const index = Number(target.dataset.hours);
      const stage = draftStages[index];
      stage.stay = { ...stage.stay, hours: Number(target.value) };
      return editStages(index, "hours");
    }
    if (target.matches("[data-keeper-destination]")) return selectQuest(target.value);
    if (target.matches("[data-camp-site]")) {
      target.closest(".av-camp-sites").querySelector("[data-site-estimate]").textContent =
        target.selectedOptions[0]?.dataset.estimate || "";
    }
  });
  placement.addEventListener("click", action);
  window.addEventListener("adventure-shop-progress", () => {
    if (dialog.open && (page === "shop" || gear.section === "reserve")) load(page, remote, true);
  });
  window.addEventListener("keydown", event => {
    if (!candidate || event.key !== "Escape") return;
    event.preventDefault();
    event.stopImmediatePropagation();
    placement.querySelector('[data-av="camp-cancel"]').click();
  }, true);
  function moveInventory(op, data, message) {
    try {
      change(op, data, message);
    } catch (error) {
      notice(error.message);
    }
  }
  const resetInventoryDrag = inventoryDrag(dialog, () => state?.pack, moveInventory, notice);
  dialog.addEventListener("click", action);
  controls.addEventListener("click", action);
  controls.addEventListener("inspect-pocket", ({ detail: id }) => {
    if (dialog.open || !id) return;
    originPage = "";
    load("pack", "");
    if (page === "pack" && state.pack.items.some(item => item.id === id && item.qty)) {
      gear.selected = gear.origin = id;
      paint(true, ".av-info", "selection");
    }
  });
  goal.addEventListener("click", action);
  optics.addEventListener("click", action);
  function readKit() {
    return Object.fromEntries([...dialog.querySelectorAll(".av-kit-choice input:checked")].map(box => {
      const row = box.closest("[data-kit-id]");
      const slot = row.querySelector("select").value;
      const qty = row.querySelector("input[type=number]")?.valueAsNumber ?? 1;
      const split = row.dataset.split && JSON.parse(row.dataset.split);
      return [row.dataset.kitId, split && split[0] === slot && split[1] === qty ? split : [slot, qty]];
    }));
  }

  dialog.addEventListener("input", (e) => {
    if (e.target.matches(".av-summit-search")) {
      at(".av-summits").innerHTML = summitChoices(state, e.target.value);
      return;
    }
    const choice = e.target.closest(".av-kit-choice");
    if (choice) {
      choice.querySelector("div").hidden = !choice.querySelector("input").checked;
      gear.kit.layout = readKit();
      at(".av-kit-title output").value = Object.keys(gear.kit.layout).length + " / " + state.pack.items.length;
      return;
    }
    if (e.target.id === "sleep-hours") {
      gear.sleepHours = e.target.valueAsNumber;
      const label = sleepLabel(e.target.valueAsNumber);
      at(".av-sleep output").value = label;
      e.target.setAttribute("aria-valuetext", label);
      return;
    }
    const field = e.target.dataset.field;
    if (field && e.target.closest(".av-filters")) {
      gear.kit = null;
      gear[field] = e.target.type === "checkbox" ? e.target.checked : e.target.value;
      gear.selected = "";
      paint(true, null, "filter");
      at(".av-list").scrollTop = 0;
    }
    if (e.target.matches(".av-search")) at(".av-results").innerHTML = !e.target.value && page === "map" && dialog.hasAttribute("data-layers") ? "" : searchPlaces(state, e.target.value);
  });
  dialog.addEventListener("keydown", (event) => {
    event.stopPropagation();
    if (event.key === "Enter" && event.target.id === "av-config" && !event.isComposing) {
      event.preventDefault();
      at("[data-av=save]")?.click();
    }
  });
  dialog.addEventListener("cancel", (e) => {
    if (state?.status.distress) return e.preventDefault();
    if (!gear.selected && !gear.kit && !hasList() && !trail.length) return;
    e.preventDefault();
    goBack();
  });
  dialog.addEventListener("close", () => {
    // close is queued. A new panel may have opened in the meantime.
    if (dialog.open) return;
    closePractice();
    trail.length = 0;
    ++serial;
    thumbnails?.disconnect();
    thumbnails = null;
    closeTrial();
    if (dialog.hasAttribute("data-gear")) content.replaceChildren();
    notice("");
  });
  dialog.addEventListener("change", (e) => {
    if (e.target.matches('input[name="meal"]')) {
      gear.meal = e.target.value;
      const item = state.pack.shop.find(i => i.id === gear.meal && i.kind === "meal" && i.available);
      at(".av-order").innerHTML = orderButton(item);
      notice("");
      return;
    }
    if (e.target.matches("[data-kit-picker]")) return showKit(e.target.value);
    if (e.target.matches("[data-variant]")) {
      gear.selected = e.target.value;
      paint(true, "[data-variant]", "selection");
    }
    // Search results update on input. Redrawing on blur would replace the
    // selected button between pointerdown and click.
    if (e.target.matches('.av-layer-panel select, .av-layer-panel [type="checkbox"]')) return explorer.change(e.target, state);
  });
  return (s) => {
    const changeSession = !!live?.journal !== !!s?.journal;
    live = s;
    sequence.update(s);
    stopSequence.toggleAttribute("hidden", !sequence.remaining);
    if (sequence.remaining) setText(stopSequence, "Annuler la suite · " + sequence.remaining +
      (sequence.remaining > 1 ? " gestes restants" : " geste restant"));
    if (practice && (changeSession || !s?.adventure || page !== "advice" || !dialog.open)) closePractice();
    if (manualPitch && !manualPitch(s)) manualPitch = null;
    updateIdle(s);
    if (candidate && (!s?.adventure || !s.journal?.campPreview)) hidePlacement();
    room(s, starter);
    if (s?.adventure) s.map2d = document.documentElement.dataset.renderMode === "2d";
    tutorial.tick(s, page);
    feed.move(dialog.open && page === "report" ? dialog :
      s?.journal?.room ? document.getElementById("av-room") : null, dialog.open ? dialog : null);
    onTrail(s);
    if (changeSession) sleepingSkills = sleepForm = null;
    if (!s?.adventure || s.journal?.room) starter = false;
    const overview = s?.adventure && s.camera === "map" && !s.journal?.room;
    const explored = explorer.sync(overview, s?.journal);
    if (!overview && placeCard.open) placeCard.close();
    if (overview && (pins.hidden || pins.dataset.rev !== String(s.journal.rev) || pins.hasAttribute("data-flat") !== s.map2d)) {
      const places = [...(explored || command("visited").places)];
      const { xy, name, routes = [] } = command("sacs-map");
      rockPins = routes.map(r => ({ ...r, kind: "rock" }));
      places.push(...rockPins);
      if (xy) {
        sacsPin = { id: "sacs", xy, kind: "ferrata", name: name || "Via ferrata de Sacs" };
        places.push(sacsPin);
      }
      pins.dataset.rev = String(s.journal.rev);
      pins.toggleAttribute("data-flat", s.map2d);
      mapPlaces = places;
      placesLayer.replaceChildren(...places.map(place => {
        const pin = document.createElement("button");
        pin.id = "av-visit-" + place.id;
        pin.setAttribute("aria-haspopup", "dialog");
        pin.dataset.id = place.id;
        const landmark = place.kind === "refuge" || place.legendary;
        if ((explored || landmark) && !place.visited) pin.classList.add("av-identified");
        pin.append(placeIcon(place.kind));
        if (landmark || s.map2d) {
          pin.classList.add("av-landmark", "av-" + place.kind);
          pin.setAttribute("aria-label", place.name);
          const label = document.createElement("span");
          label.textContent = place.name;
          pin.append(label);
        } else pin.append(place.name);
        pin.title = "Voir la fiche de " + place.name;
        return pin;
      }));
    }
    const scale = flat.update(s, placesLayer, mapPlaces);
    if (scale) s.journal.mapScale = scale;
    compass.update(s);
    pins.toggleAttribute("data-wide", !!overview && s.journal.mapScale * 94 >= 1000);
    pins.toggleAttribute("hidden", !overview);
    if (changeSession && group) group.then((m) => m?.updateParty(s));
    else syncParty?.(s);
    if (!s?.journal || !s.adventure) {
      paraglider.close();
      if (wall.open) wall.close();
      if (changeSession) feed.clear();
      marker.hidden = optics.hidden = true;
      controls.hidden = true;
      if (dialog.open) dialog.close();
      lastIncident = lastReport = null;
      return;
    }
    const j = s.journal;
    feed.update(s);
    if (returning) {
      returning = false;
      const brief = returnBrief(s);
      if (brief && !s.idlePaused && !adventureRoute && !dialog.open) feed.welcome(brief);
    }
    updateActivity(j);
    if (!group) enableGroup();
    controls.toggleAttribute("hidden", false);
    marker.toggleAttribute("hidden", !j.sight);
    optics.toggleAttribute("hidden", !j.sight);
    const labelPack = packStatus(j);
    pack.toggleAttribute("hidden", !labelPack);
    setText(pack, labelPack);
    const title = j.cold?.alert ? j.cold.effect + " " + j.cold.advice : "Équipement";
    if (pack.title !== title) pack.title = title;
    pack.classList.toggle("av-low", !!j.cold?.danger || (j.lampPct != null && j.lampPct <= 20));
    gap.toggleAttribute("hidden", !j.ghost);
    setText(gap, j.ghost || "");
    if (j.sight) setText(optics.querySelector("button"), "Identifier ×" + j.sight);
    resume.toggleAttribute("hidden", !s.idlePaused);
    const available = !j.incident && !j.distress && !j.busy && !j.rest && !j.camp && !j.room;
    wing.toggleAttribute("hidden", !available || !j.paraglider || !!j.sight || !!j.rock || !!j.sacs?.active);
    const cable = available && !s.idlePaused && j.sacs;
    const rock = available && !s.idlePaused && j.rock;
    if (wall.open && (rock?.action !== "rest" || changeSession || wall.dataset.closure !== (rock.closure || ""))) wall.close();
    if (wall.open) {
      wall.querySelector("[data-ascent-belay]").toggleAttribute("hidden", !rock.belayedAscent);
      const fatigue = wall.querySelector("[data-pitch-fatigue]");
      if (fatigue) setText(fatigue, armFatigueLabel());
      const surface = wall.querySelector("[data-pitch-surface]");
      if (surface) setText(surface, surfaceAdvice());
    }
    const support = available && !s.idlePaused && !s.fall && s.quick?.equipment?.handActivity === "En appui";
    const info = passageInfo(rock, cable, support, j.entryEquipped);
    const [action, label, disabled = false] = goalControl(s, info, rock, cable);
    showPassage(passage, goal, info, rock || cable);
    goal.toggleAttribute("disabled", disabled);
    if (goal.dataset.av !== action) goal.dataset.av = action;
    goal.classList.toggle("av-enter", !!j.door?.ready && !s.idlePaused && !j.incident && !j.camp && !j.busy && !j.rest);
    goal.toggleAttribute("hidden", !label);
    setText(goal.firstElementChild, sequence.progress && j.packAccess ? sequence.progress + " · " + label : label);
    const refuge = label === "Entrer au refuge" || label.startsWith("Vers la porte ·") ||
      (j.goal?.guarded && label.startsWith("Rejoindre ·"));
    goal.lastElementChild.toggleAttribute("hidden", !!j.quest || !refuge);
    setText(controls.querySelector("b"), j.guide ? "∞" : String(j.drops));
    if (paraglider.opened && j.incident && !j.distress) return;
    if (j.distress) {
      if (paraglider.opened) paraglider.close();
      if (!dialog.open || !at(".av-distress")) load("rescue", "");
      const timer = at(".av-distress");
      if (timer) {
        timer.textContent = clock(Math.ceil(j.distress.remaining));
        at("[data-av=sos-pause]").textContent = s.paused ? "Reprendre" : "Pause";
        at("[data-av=call]").disabled = j.distress.remaining <= 0;
      }
      lastReport = null;
      lastIncident = null;
      return;
    }
    if (dialog.open && at(".av-distress")) {
      // The room opens above the distress prompt. Put the result on top.
      dialog.close();
      if (j.room && !j.rest) {
        const destination = state.journey.destination.name;
        load("report", "");
        if (state.journey.last?.died) showReturnFlight(dialog, destination);
      }
      return;
    }
    if (j.incident && !lastIncident) load("incident", "");
    else if (changeSession && adventureRoute && !j.incident && !dialog.open)
      load("map", "");
    lastIncident = j.incident;
    if (j.rest && sleepForm == null && s.vitals?.current)
      sleepForm = Math.round(formReading(s.vitals).value / 10);
    if (j.rest?.kind === "sleep" && !sleepingSkills)
      sleepingSkills = command("info", { view: "athlete" }).journey.skills;
    if (j.wake) {
      lastReport = "sleep";
      if (dialog.open) dialog.close();
      return;
    }
    if (lastReport === "sleep" && !j.rest && !j.incident) {
      load("report", "");
      for (const skill of state.journey.skills) {
        const previous = sleepingSkills?.find(old => old.name === skill.name);
        if (previous && skill.active > previous.active)
          feed.announce({ kind: "skill", name: skill.name + " · " + skill.active, amount: 0 });
      }
      sleepingSkills = null;
    }
    if (!j.rest && sleepForm != null) {
      if (!j.incident && s.vitals?.current && dialog.open)
        notice(`Forme · ${sleepForm} % → ${Math.round(formReading(s.vitals).value / 10)} %`);
      sleepForm = null;
    }
    lastReport = j.rest?.kind;
    if (dialog.open) {
      if (page === "outings") {
        if (!!state.status.recording !== !!j.recording) return load("outings", "");
        if ((j.trip && state.trip !== j.trip) || state.status.climbRev !== j.climbRev) return load("outings", "", true);
        if (state.status.rev !== j.rev) {
          const fresh = command("info", { view: "book" });
          state.status = fresh.status;
          state.journey = fresh.journey;
          setText(at("[data-earned]"), drops(fresh.journey.earned));
          const highlights = at("[data-highlights]");
          const html = journalHighlights(fresh.journey, feed.moments);
          if (highlights && highlights.innerHTML !== html) highlights.innerHTML = html;
        }
        state.status.recording = j.recording;
        setText(at("[data-trip-label]"), activityLabel(j.recording));
        setText(at("[data-trip]"), j.recording ? activitySummary(j.recording) : "");
      }
      if (page === "book") {
        if (state.status.rev !== j.rev || state.status.mapped !== j.mapped || state.status.room !== j.room) {
          if (state.status.mapped !== j.mapped || state.status.room !== j.room) load("book", "", true);
          else {
            const fresh = command("info", { view: "book" });
            const changed = ["guideCount", "pendingReturn", "pin", "ascentPaid"].some(key =>
              state.journey[key] !== fresh.journey[key]) || state.journey.animals?.length !== fresh.journey.animals?.length;
            state = fresh;
            if (changed) paint(true);
            else {
              const goals = at("[data-goals]");
              if (goals) goals.innerHTML = milestones(fresh.journey);
            }
          }
        }
        const distance = at("[data-target-distance]");
        if (distance && j.objective) setText(distance, metres(j.objective.distance) + " à vol d’oiseau");
        const ascent = at("[data-ascent]");
        if (ascent) {
          ascent.value = j.climbed ?? s.ascent;
          setText(at("[data-ascent-left]"), "Encore " + num(Math.max(0, 1500 - ascent.value)) + " m D+");
        }
        const mission = at(".av-mission");
        const html = journalMission(j, s, state.journey.pin);
        if (mission && mission.dataset.last !== html) {
          mission.innerHTML = html;
          mission.dataset.last = html;
        }
      }
      at("#av-balance").textContent = j.guide ? "∞" : j.drops;
      if (serviceView(page)) refreshReadings(content, s.vitals, page);
      if (at(".av-remain")) at(".av-remain").textContent = j.rest ? clock(j.rest.remaining) : "Terminé";
      const busy = at("[data-gear-time]");
      if (busy) busy.textContent = gearTime(j.busyLabel, j.busy);
      if (j.camp?.lantern) {
        const time = lanternTime(j.camp.lantern.remaining);
        for (const label of dialog.querySelectorAll(".av-lantern-time"))
          if (label.textContent !== time) label.textContent = time;
      }
      const cooking = at("[data-cook-time]");
      if (cooking && j.camp?.cooking) cooking.textContent = clock(Math.ceil(j.camp.cooking.remaining / 3.25));
      const countdown = at("[data-camp-time]");
      if (countdown && j.camp?.remaining) countdown.textContent = clock(Math.ceil(j.camp.remaining / 3.25));
      const campChanged = page === "pack" && (state.status.camp?.id !== j.camp?.id ||
        state.status.campFire !== j.campFire ||
        state.status.camp?.lantern?.id !== j.camp?.lantern?.id ||
        state.status.rest?.kind !== j.rest?.kind ||
        !!state.status.camp?.cooking !== !!j.camp?.cooking ||
        !!state.status.camp?.remaining !== !!j.camp?.remaining);
      const coldChanged = page === "pack" && (state.status.cold?.label !== j.cold?.label ||
        !!state.status.cold?.blanket !== !!j.cold?.blanket);
      const questChanged = questPage() && (!!state.status.busy !== !!j.busy || state.status.size !== j.size || state.status.waiting !== j.waiting ||
        !!state.status.rest !== !!j.rest || state.status.guarded !== j.guarded);
      const minute = Math.floor((s.scene || 0) / 60);
      let menuChanged = page === "kitchen" && gear.minute !== minute;
      // Ne pas recréer le curseur en pleine manipulation à chaque minute de jeu.
      if (page === "dorm" && gear.minute !== minute && state.here?.guarded) {
        gear.minute = minute;
        menuChanged = state.here.meal !== command("info", { view: "dorm" }).here?.meal;
      }
      const serviceChanged = serviceView(page) && (!!state.status.rest !== !!j.rest ||
        !!state.status.busy !== !!j.busy || state.status.guarded !== j.guarded ||
        state.journey.guide !== j.guide || state.journey.drops !== j.drops || menuChanged);
      // The passport can be restored before lake and pass labels finish loading.
      const planChanged = page === "autonomy" && (state.status.planStep !== j.planStep ||
        state.status.rev !== j.rev && state.stages.saved.names.includes(null));
      if (planChanged || serviceChanged || questChanged || campChanged || coldChanged || state?.status?.at !== j.at || (state?.status?.busy && !j.busy)) load(page, remote, true);
    }
  };
}
