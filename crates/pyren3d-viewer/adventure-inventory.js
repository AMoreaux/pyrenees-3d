import { storageTabs, storagePanel } from "./adventure-storage.js";
import { acceptsDose, acceptsTablet, dilution, sequenceEditor } from "./adventure-sequence.js";
import { storageLabels } from "./adventure-drag.js";
import { esc } from "./course.js";
import { product, productDetails, productName } from "./race-catalog.js";
import { actions, button, gearTime, clock, drop, drops, head, lanternTime, litres, main, metres, note, num, row } from "./adventure-ui.js";

export const slotNames = {
  ...storageLabels,
  worn: "Sur moi",
  hand: "En main",
  bag: "Dans le sac",
  strap: "Fixation",
  reserve: "Coffre",
  pocket: "Porte-flasque",
  jacket: "Poche de veste",
};
function portionLocations(item) {
  return item.portions?.length > 1
    ? item.portions.map(part => part.qty + " × " + slotNames[part.slot]).join(" · ")
    : slotNames[item.slot];
}

const departments = {
  water: ["bottle", "tablet"],
  food: ["food", "meal"],
  bags: ["bag"],
  layers: ["top"],
  insulation: ["middle"],
  shorts: ["shorts"],
  jackets: ["jacket"],
  shoes: ["shoes"],
  gear: ["poles", "axe", "crampons", "harness", "rope", "helmet", "lanyard", "carabiners", "quickdraws", "alpine", "descender", "climbingShoes", "climbingRope"],
  light: ["lamp", "battery"],
  tools: ["care"],
  navigation: ["chart", "watch", "gps", "binoculars"],
  camp: ["camp"],
};
const captions = {
  water: "Hydratation", food: "Alimentation", bags: "Sacs", layers: "Hauts", insulation: "Isolation",
  jackets: "Vestes", shorts: "Shorts",
  shoes: "Chaussures", gear: "Technique", light: "Éclairage", tools: "Accessoires", navigation: "Orientation", camp: "Bivouac",
};
const strapLabels = { poles: "bâtons", axe: "piolet", crampons: "crampons" };
export function fact(item) {
  const article = product(item.id);
  const carrier = item.kind === "bag";
  const water = article?.hydratation;
  return [
    num(item.massG) + (water ? " g à vide" : " g"),
    article ? productDetails(article) : item.effect,
    item.lanternS && "Recharge gratuite en refuge gardé",
    item.kind === "camp" && !item.setupS && !item.lanternS && (item.bedding ? "Couchage en bivouac" : item.cooking ? "Cuisine au bivouac" : "Transport uniquement"),
    item.volumeMl ? litres(item.volumeMl) + " rangé" : "",
    carrier && !article?.alpinisme?.volume_l && item.capacityMl && litres(item.capacityMl) + " utiles",
    item.pockets && num(item.pockets) + (item.pockets > 1 ? " porte-flasques de 500 ml" : " porte-flasque de 500 ml"),
    carrier && (item.reservoir ? "1 poche à eau avec tuyau" : "Sans logement pour poche à eau"),
    item.accessS && "Retirer et remettre le sac · " + item.accessS + " s avec manipulation",
    item.zones?.filter(z => !["strap","bag","jacket","pocket","flaskright","hose"].includes(z.slot)).map(z => z.label + " " + litres(z.ml) + (z.quick ? " en marche" : " à l’arrêt")).join(", "),
    item.snackCapacity && "Poche de veste · " + item.snackCapacity + (item.snackCapacity > 1 ? " portions identiques" : " portion"),
    carrier && item.straps?.length === 0 && "Sans fixation pour outils",
    item.straps?.length && "Attaches pour " + item.straps.map(s => strapLabels[s]).join(", "),
    item.swayPct && "Ballottement ×" + String(item.swayPct / 100).replace(".", ","),
    (item.hose || water?.type === "poche") && "Accès direct au tuyau dans un sac compatible",
    water?.type === "flasque_filtrante" && "Permet de filtrer les sources non balisées dans le jeu",
    ["poles", "rope"].includes(item.kind) && "Deux mains",
    item.kind !== "meal" && item.defaultSlot && slotNames[item.defaultSlot],
  ].filter(Boolean).join(" · ");
}
// Group only interchangeable portions. Each flavour retains its stock and purchase ID.
function variants(list) {
  const groups = new Map();
  for (const i of list) {
    const food = i.kind === "food" && product(i.id)?.alimentation;
    const key = food
      ? JSON.stringify([food, i.massG, i.volumeMl, i.price, i.defaultSlot, i.exclusive, i.available])
      : i.id;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(i);
  }
  return [...groups.values()];
}

// The guardian, GPS and purchase preview share one reading of the loadout.
// Only the local inventory is known. A teammate can carry the common rope.
export function routeKit(gate, seconds, daylightS, fallback, title = "Matériel conseillé", checks) {
  if (!gate) return "";
  const gear = gate.gear;
  const pack = gear || fallback;
  if (!pack) return "";
  const night = Number.isFinite(daylightS) && seconds > daylightS;
  const rows = [];
  function item(kind, label, slot, equip, ready) {
    const owned = pack.items.filter(i => i.kind === kind);
    const usable = owned.filter(i => i.compatible !== false);
    const active = usable.find(i => i.qty && (!slot || i.slot === slot));
    let status = ready;
    if (active && kind === "lamp") {
      if (active.chargePct === 0 || active.remainingRealS === 0) status = "Batterie à changer";
      else if (pack.light < (gate.light || 1)) status = "Puissance à régler";
      else if (active.remainingRealS < seconds) status = "Autonomie insuffisante";
    } else if (!active) {
      if (kind === "rope") status = "À vérifier avec la cordée";
      else if (usable.some(i => i.qty)) status = equip;
      else if (usable.some(i => i.reserve)) status = "À reprendre dans le coffre";
      else status = owned.length ? "Modèle incompatible" : "À chercher en boutique";
    }
    if (status !== ready && !(kind === "crampons" && gear?.optional)) checks?.push(label);
    rows.push(row(label, status, status === ready ? "av-enough" : "av-short"));
  }
  if (gate.crampons || gear?.crampons) item("crampons", "Crampons", "worn", "À chausser", "Chaussés");
  if (gate.axe || gear?.axe) item("axe", "Piolet", "hand", "À prendre en main", "En main");
  if (gate.light || night) {
    const mode = gate.light === 2 ? " standard" : gate.light ? " éco" : "";
    item("lamp", "Frontale" + mode, "worn", "À mettre sur la tête", "Allumée");
  }
  if (gate.minimum > 1) {
    item("harness", "Baudrier", "worn", "À enfiler", "Enfilé");
    item("rope", "Corde commune", null, null, "Emportée");
  }
  if (!rows.length) return "";
  const context = [];
  if (gate.partyIce) context.push("Pour valider en cordée, chacun doit chausser ses crampons, prendre son piolet en main et synchroniser son sac. Choisis des modèles pour glacier et pente raide.");
  else if (gear?.optional) context.push("Crampons facultatifs sur ce trajet · " + gear.surface + ".");
  else if (gear?.crampons) {
    const terrain = [gear.glacier && "au glacier", gear.axe && "aux pentes raides"].filter(Boolean).join(" et ");
    const tools = gear.axe ? "Crampons et piolet" : "Crampons";
    context.push(tools + " conseillés" + (terrain ? " · modèles adaptés " + terrain : "") + ".");
  }
  if (gear?.risk && (!gate.firstBlock || gear.risk.atM < gate.firstBlock.atM))
    context.push("Risque de glissade vers " + metres(gear.risk.atM) + " sur " + gear.risk.surface + ".");
  if (gate.partyLight) context.push("À cette heure, chaque membre doit avoir une frontale allumée pour valider le passage.");
  if (night && !gate.light) context.push("Trajet prévu en partie de nuit.");
  if ((gate.partyIce || gate.partyLight) && title === "Matériel conseillé") title = "Matériel du passage";
  return "<h4>" + esc(title) + "</h4>" + (context.length ? note(context.join(" ")) : "") + rows.join("");
}

export function returnBudget(plan) {
  if (!plan?.outbound) return "";
  const leg = (name, stock, out, total, unit) => {
    const left = Math.max(0, stock - out);
    const back = Math.max(0, total - out);
    const balance = stock - total;
    const status = balance < 0 ? "Manque " + num(-balance) : "Reste " + num(balance);
    return row(name + " · " + num(left) + unit + " au demi-tour · " + num(back) + unit + " pour rentrer",
      status + unit, balance < 0 ? "av-short" : "av-enough");
  };
  return "<h4>Réserves au retour</h4>" +
    leg("Eau", plan.waterMl, plan.outbound.needMl, plan.needMl, " ml") +
    leg("Glucides", plan.carbsG, plan.outbound.needG, plan.needG, " g") +
    note("Estimation sans ravitaillement. Le manque inclut tout déficit sur l’aller.");
}

export function supplies(plan, title = "Provisions pour l’aller", controls = {}) {
  if (!plan) return "";
  const { waterMl, needMl, carbsG, needG, deficitMl, mixMl } = plan;
  const line = (name, have, need, unit, conditional = false) => {
    if (!need) return row(name + " · " + num(have) + unit + " emportés", "Besoin déjà couvert");
    const missing = Math.max(0, need - have);
    const status = missing ? "Manque " + num(missing) + unit : conditional ? "Vérifie la dilution" : "Suffisant";
    return row(name + " · " + num(have) + " / " + num(need) + unit, status, missing || conditional ? "av-short" : "av-enough");
  };
  return "<h4>" + title + "</h4>" + note("Emporté / besoin estimé sans ravitaillement.") +
    line("Eau", waterMl, needMl, " ml") + (controls.water || "") +
    line("Glucides", carbsG, needG, " g", mixMl > waterMl && needG > 0) + (controls.food || "") +
    returnBudget(plan) +
    (deficitMl ? note("Déficit au départ, hors trajet · " + num(deficitMl) + " ml") : "") + (controls.drink || "") +
    (mixMl > waterMl ? note("Prévoir " + num(mixMl) + " ml d’eau au total pour utiliser toutes les poudres.") : "");
}

export function comparison({ before, after, wait, route }, balance) {
  const yes = (b) => b ? "Oui" : "Non";
  const values = [
    ["Charge", "g", n => num(n) + " g"],
    ["Volume libre", "room", litres],
    ["Mains libres", "hands", num],
    ["Capacité en eau", "water", litres],
    ["Filtration", "filter", yes],
    ["Baudrier porté", "harness", yes],
    ["Corde emportée", "rope", yes],
    ["Isolation à sec", "clo", n => num(n, 2) + " clo"],
    ["Imperméable", "rain", yes],
    ["Coupe-vent", "wind", yes],
    ["Bâtons en main", "poles", yes],
    ["Piolet en main", "axe", yes],
    ["Crampons portés", "crampons", yes],
    ["Jumelles", "zoom", n => n ? "×" + n : "Aucune"],
    ["Glucides en portions", "food", n => num(n, 1) + " g"],
    ["Glucides à digérer", "carbs", n => num(n, 1) + " g"],
    ["Frontale en mode standard", "lamp", n => n == null ? "Aucune" : clock(n)],
  ];
  const rows = values.filter(([, k]) => before[k] !== after[k])
    .map(([label, k, fmt]) => row(label, fmt(before[k]) + " → " + fmt(after[k])));
  if (balance != null) rows.push(row("Solde après achat", balance < 0 ? "Il manque " + drops(-balance) : drops(balance)));
  if (wait) rows.push(row("Manipulation", num(wait) + " s de jeu"));
  if (route) {
    const status = (gate) => gate.firstBlock?.reason || gate.reason || gate.partyAdvice || gate.advice ||
      (gate.gear?.risk ? "Risque de glissade sur " + gate.gear.risk.surface : "Aucun blocage détecté");
    const old = status(route.current), next = status(route.planned);
    rows.push(
      "<h4>" + metres(route.metres) + " · D+ " + metres(route.up) + "</h4>",
      row("En mouvement", clock(Math.round(route.before)) + " → " + clock(Math.round(route.after))),
      row("Accès", old === next ? next : old + " → " + next),
      note("Estimation à effort constant, hors pauses. Le jeu vérifie chaque passage sur place."),
      route.metres > 0 ? routeKit(route.planned, route.after, route.daylightS, null, "Matériel prévu") : "",
      supplies(route.supplies, "Provisions prévues"),
    );
  }
  return rows.join("");
}

function sleepSite(site) {
  if (!site) return "";
  const points = site.deltaPoints;
  const delta = (points > 0 ? "+" : "") + points + (Math.abs(points) === 1 ? " point" : " points");
  return note([site.direction, site.ground, "Pente " + num(site.slope) + " %", site.wind].filter(Boolean).join(" · ")) +
    row("Effet du site", delta) +
    note("Écart de récupération par rapport à un sol plat et dégagé, par vent de côté.");
}

export function sleepDetails(night, preview) {
  const conditions = night.minTempC == null ? "" : [
    (preview ? "" : "Mini ") + num(night.minTempC) + " °C",
    "Vent " + num(night.peakWindKmh) + " km/h",
    "Précipitations " + num(night.peakRainMmH) + " mm/h",
  ].join(" · ");
  return row(preview ? "Récupération estimée" : "Récupération du sommeil", num(night.qualityPct) + " %") +
    note([night.shelter, night.duvet || "Sans duvet", night.pad || "Sans matelas"].join(" · ")) +
    sleepSite(night.site) +
    (conditions ? note(conditions) : "") +
    (night.weatherMissing ? note(conditions ? "Météo partiellement disponible." : "Météo indisponible · Estimation prudente.") : "") +
    note("Réduction de la fatigue restante des jambes, des bras, du cœur et du mental.");
}

function campWarning(camp) {
  switch (camp?.status) {
    case "noShelter": return "Abri absent";
    case "unknown": return "Terrain indisponible · Recalcule après le chargement";
    case "blocked": return "Change d’étape ou de couchage, aucun emplacement testé ne convient";
    default: return "";
  }
}

function campAdvice(camp) {
  if (!camp) return "";
  const warning = campWarning(camp);
  if (warning) return '<p class="av-warning">' + esc(warning) + ". Suite calculée sans repas au camp ni sommeil.</p>";
  const location = camp.offset ? "Depuis le repère · " + num(camp.offset) + " m · Cap " + camp.bearing : "Au repère d’arrivée";
  return note(location + ". " + camp.shelter + " · Orientation " + camp.direction + " · Pente " + num(camp.slope) + " %") +
    (camp.offset ? note("Aller-retour de " + num(2 * camp.offset) + " m inclus dans la marche de l’étape suivante.") : "");
}

function stayDetails(stay) {
  if (!stay) return "";
  const { night, cost, remaining, closed, missing } = stay;
  const service = night.service === "half-board" ? "Demi-pension" : "Dortoir";
  return row(service + " · " + night.hours + " h", drops(cost)) +
    row("Solde estimé", drops(remaining)) +
    (closed ? note("Service chaud fermé à l’arrivée estimée. Choisis le dortoir ou change ton étape.") : "") +
    (missing ? row("Il manque", drops(missing), "av-short") : "") +
    (closed || missing ? '<p class="av-warning">Suite calculée sans cette nuit ni ses repas.</p>' : "");
}

function hutBudget(cost, balance) {
  if (!cost) return "";
  return row("Nuits en refuge", drops(cost)) +
    row("Solde actuel", drops(balance)) +
    (cost > balance ? row("Il manque au total", drops(cost - balance), "av-short") : "") +
    note("Sans gains futurs ni autres dépenses. Aucune réservation ni dépense automatique.");
}

const campMeals = { dinner: "Dîner", both: "Dîner et petit-déjeuner", breakfast: "Petit-déjeuner", none: "Sans cuisson" };
const campLight = { off: "Éteinte", halfHour: "30 min", hour: "1 h", twoHours: "2 h", overnight: "Jusqu’au réveil" };

function campPicker(options, i, number) {
  const select = (field, label, values) => '<label class="av-night">' + label + '<select data-' + field + '="' + i +
    '" aria-label="' + label + ' au bivouac après l’étape ' + number + '">' +
    Object.entries(values).map(([key, text]) => '<option value="' + key + '"' +
      (options?.[field] === key ? " selected" : "") + '>' + text + '</option>').join("") + '</select></label>';
  return select("meals", "Repas", campMeals) + select("light", "Lanterne", campLight);
}

function campShortage(usage) {
  const lamp = usage?.lantern;
  return usage?.dinner?.missing || usage?.breakfast?.missing || (lamp && lamp.usedS < lamp.needS);
}

// A simmer plus sleep can leave a fraction of a minute. Keep it visible
// when the player is budgeting the last charge.
function campLightTime(seconds) {
  if (seconds < 60 || seconds % 60 === 0) return lanternTime(seconds);
  const hours = Math.floor(seconds / 3600);
  return (hours ? hours + " h " : "") + Math.floor(seconds / 60) % 60 + " min " + seconds % 60 + " s de jeu";
}

function campDetails(budget) {
  if (!budget) return "";
  const { options, usage } = budget;
  const choices = note(campMeals[options.meals] + " · Lanterne · " + campLight[options.light]);
  if (!usage) return choices;
  const { dinner, breakfast, lantern } = usage;
  const meal = (title, result) => result?.served ? row(title, result.served) :
    result?.missing ? row(title, "Repas chaud manquant", "av-short") + note(result.missing) : "";
  return choices + meal("Dîner", dinner) + meal("Petit-déjeuner", breakfast) +
    (!breakfast && ["both", "breakfast"].includes(options.meals) ? note("Pas de petit-déjeuner prévu sans sommeil.") : "") +
    (dinner || breakfast ? row("Gaz utilisé", num(usage.gasUsedG) + " g") +
      note("Reste après le bivouac · " + num(usage.gasLeftG) + " g de gaz · Allumages " + num(usage.ignitionsLeft) +
        " · Dîners " + num(usage.dinnersLeft) + " · Petits-déjeuners " + num(usage.breakfastsLeft)) : "") +
    (lantern ? (lantern.name ? row(lantern.name, lantern.leftS ? "Reste " + campLightTime(lantern.leftS) : "Déchargée") :
      row("Lanterne", "Absente du sac", "av-short")) +
      (lantern.usedS < lantern.needS ? row("Éclairage manquant", campLightTime(lantern.needS - lantern.usedS), "av-short") : "") : "");
}

function campTotals(camps, cooking) {
  const uses = camps.map(leg => leg.supplies.campBudget?.usage).filter(Boolean);
  const meals = uses.flatMap(u => [u.dinner, u.breakfast]).filter(Boolean);
  const served = meals.filter(m => m.served).length;
  const required = meals.length;
  const gasGap = required * cooking.costG - cooking.gasG;
  const sparkGap = required - cooking.ignitions;
  const lamps = uses.map(u => u.lantern).filter(Boolean);
  const light = lamps.reduce((s, l) => s + l.needS, 0);
  const missing = lamps.reduce((s, l) => s + l.needS - l.usedS, 0);
  return (required ? row("Repas chauds au bivouac", served + " / " + required, served < required ? "av-short" : "") +
    row("Allumages nécessaires", num(required)) +
    (cooking.costG ? row("Gaz nécessaire", num(required * cooking.costG) + " g") : "") +
    (gasGap > 0 ? row("Gaz à ajouter", num(gasGap) + " g", "av-short") : "") +
    (sparkGap > 0 ? row("Allumages à ajouter", num(sparkGap), "av-short") : "") : "") +
    (light ? row("Éclairage prévu", campLightTime(light)) +
      (missing ? row("Éclairage manquant", campLightTime(missing), "av-short") : "") +
      note("Le calcul utilise la lanterne la plus chargée du sac, sans recharge ni changement pendant la nuit. Les durées fixes indiquent une consommation de batterie sans ajouter de pause.") : "");
}

function stagePhysiology(f) {
  if (!f.arrival) return "";
  const reading = (label, state) => {
    const balance = (state.balanceMl > 0 ? "+" : "") + num(state.balanceMl) + "\u00a0ml";
    return note(label + " · Glycogène " + num(state.glycogenG) + "\u00a0g · Bilan hydrique " + balance +
      " · Fatigue des jambes " + num(state.legsPct) + "\u00a0%");
  };
  return row("Charge au départ", num(f.startMassG / 1000, 3) + " kg") +
    reading("À l’arrivée", f.arrival) +
    campAdvice(f.camp) +
    (f.approach ? note("Jusqu’au camp · " + num(f.approach.needMl) + " ml d’eau · " + num(f.approach.needG) + " g de glucides") +
      (f.approach.fills.length ? note("Plein vers le camp · " + f.approach.fills.join(", ")) : "") +
      (f.approach.skipped.length ? note("Sans filtre, arrêt écarté · " + f.approach.skipped.join(", ")) : "") : "") +
    (f.campBudget ? campDetails(f.campBudget) : f.meal ? row("Repas prévu", f.meal) : "") +
    stayDetails(f.stay) +
    (f.morning ? (f.refuge ? "" :
      row(f.shelter, "Récupération " + num(f.recoveryPct) + " %")) + reading(f.campBudget?.usage?.breakfast?.served ? "Après le petit-déjeuner" : "Au réveil", f.morning) : "");
}

function stageReport(s, legs) {
  const { cooking, shelters, duvet, pad, comfortC, supplies: stock } = s.autonomy;
  const offset = s.stages.saved?.plan.completed ?? 0;
  const nights = legs.length - 1;
  const camps = legs.slice(0, -1).filter(leg => !leg.supplies.refuge);
  const shortage = legs.findIndex(leg =>
    leg.supplies.stay?.missing || leg.supplies.missingMl || leg.supplies.missingG ||
    leg.supplies.approach?.missingMl || leg.supplies.approach?.missingG || campShortage(leg.supplies.campBudget?.usage));
  let first = -1;
  let total = 0, climb = 0;
  const rows = legs.map(({ name, metres: length, up, seconds, supplies: f, temperature, direct, access }, i) => {
    total += length;
    climb += up;
    const camp = i < nights && !f.refuge;
    const warnings = [];
    if (access.firstBlock || access.reason) warnings.push(access.firstBlock?.reason || access.reason);
    else if (access.closed || access.minimum > s.status.size || access.unresolvedM)
      warnings.push("Accès à vérifier avant le départ");
    if (direct) warnings.push("Liaison directe hors réseau");
    if (f.approach?.missingMl) warnings.push("Vers le camp · Manque " + num(f.approach.missingMl) + " ml d’eau");
    if (f.approach?.missingG) warnings.push("Vers le camp · Manque " + num(f.approach.missingG) + " g de glucides");
    if (camp && !f.camp && !shelters.length) warnings.push("Abri absent · Aucune récupération nocturne prévue");
    if (f.sleepWalkS) warnings.push("Nuit impossible · Il manque " + num(Math.ceil(f.sleepWalkS / 60)) + " min de marche. La suite est calculée sans sommeil.");
    const issue = campWarning(f.camp);
    const pitch = camp && !issue;
    if (pitch && (!duvet || !pad)) warnings.push("Couchage incomplet");
    if (pitch && temperature != null && comfortC != null && temperature < comfortC)
      warnings.push("À l’arrivée, " + num(temperature, 1) + " °C actuellement. Confort du duvet à partir de " + num(comfortC) + " °C.");
    const gap = Math.max(f.capacityGapMl || 0, f.approach?.capacityGapMl || 0);
    if (gap) warnings.push("Capacité à ajouter entre deux pleins · " + num(gap) + " ml");
    const alert = issue || campShortage(f.campBudget?.usage) || f.stay?.closed || f.stay?.missing || warnings.length || f.missingMl || f.missingG;
    if (alert && first < 0) first = i;
    const open = shortage >= 0 ? i === shortage : i === first;
    const line = (label, need, left, missing, unit) => row(label + " · " + num(need) + unit,
      missing ? "Manque " + num(missing) + unit : "Reste " + num(left) + unit, missing ? "av-short" : "");
    return '<details' + (open ? " open" : "") + '><summary>' +
      esc((offset + i + 1) + ". " + name) +
      (pitch ? " · Bivouac" : f.refuge ? " · Nuit en refuge" : "") +
      (alert ? " <span>" + (issue ? "Bivouac à revoir" : "À vérifier") + "</span>" : "") + "</summary>" +
      note(metres(length) + " · D+ " + num(up) + " m · " + clock(Math.ceil(seconds)) + " en marche") +
      line("Eau", f.needMl, f.leftMl, f.missingMl, " ml") +
      line("Glucides", f.needG, f.leftG, f.missingG, " g") +
      (f.fills.length ? note("Faire le plein · " + f.fills.join(", ")) : note("Aucun plein prévu.")) +
      (f.skipped.length ? note("Sans filtre, arrêt écarté · " + f.skipped.join(", ")) : "") +
      stagePhysiology(f) +
      warnings.map(w => '<p class="av-warning">' + esc(w) + "</p>").join("") + "</details>";
  });
  return '<div class="av-stages-result" tabindex="-1" role="region" aria-label="Bilan de l’itinéraire">' +
    row(metres(total) + " · D+ " + num(climb) + " m", shortage >= 0 ? "Manque dès l’étape " + (offset + shortage + 1)
      : first < 0 ? "Provisions suffisantes" : "Vérifier l’étape " + (offset + first + 1),
      first < 0 ? "av-enough" : "av-short") +
    hutBudget(legs.reduce((sum, leg) => sum + (leg.supplies.stay?.cost ?? 0), 0), s.status.drops) +
    campTotals(camps, cooking) +
    (stock.deficitMl ? note("Déficit initial de " + num(stock.deficitMl) + " ml ajouté aux besoins de marche.") : "") +
    rows.join("") +
    (stock.mixMl ? note("Pour utiliser toutes tes poudres, vérifie que tu peux préparer " + num(stock.mixMl) + " ml de boisson.") : "") +
    note("Effort et météo du moment. Le calcul suit le sac et la fatigue, avec des prises régulières. Aucun achat de provisions prévu." +
      (camps.length ? " Les emplacements sont indicatifs. Vérifie le terrain et l’orientation sur place avant de monter ton abri." : "")) +
    "</div>";
}

// Comparisons use the saved reference. A fresh estimate is displayed separately.
function comparisonTable(title, planned, actual) {
  function metric(label, target, measured, format = num, suffix = "") {
    const delta = measured - target;
    const sign = delta < 0 ? "−" : delta > 0 ? "+" : "";
    return '<tr><th scope="row">' + label + "</th><td>" + format(target) + "</td>" +
      (actual ? "<td>" + format(measured) + "</td><td>" + sign + format(Math.abs(delta)) + suffix + "</td>" : "") + "</tr>";
  }
  const p = planned.form;
  const a = actual?.form;
  return '<table class="av-plan-table" aria-label="' + esc(title) + '"><thead><tr>' +
    '<th scope="col">Marche</th><th scope="col">Prévu</th>' +
    (actual ? '<th scope="col">Réel</th><th scope="col">Écart</th>' : "") + "</tr></thead><tbody>" +
    metric("Distance (m)", planned.metres, actual?.metres) +
    metric("D+ (m)", planned.up, actual?.up) +
    metric("Durée", planned.seconds, actual?.seconds, clock) +
    (p ? '<tr><th colspan="' + (actual ? 4 : 2) + '">À l’arrivée</th></tr>' +
      metric("Glycogène (g)", p.glycogenG, a?.glycogenG) +
      metric("Bilan hydrique (ml)", p.balanceMl, a?.balanceMl) +
      metric("Fatigue des jambes (%)", p.legsPct, a?.legsPct, num, " pt") : "") +
    "</tbody></table>";
}

function planProgress({ plan, names }) {
  const { completed, comparisons = [] } = plan;
  const list = names.map((name, i) => {
    const title = (i + 1) + ". " + (name || "Lieu indisponible");
    const status = i < completed ? "Validée" : i === completed ? "Prochaine" : "À venir";
    const leg = comparisons[i];
    if (!leg) return row(title, status, i < completed ? "av-enough" : "");
    const { planned, actual, direct, interrupted } = leg;
    let lodging = "";
    if (i + 1 < names.length) {
      if (leg.refuge) lodging = leg.stay?.closed || leg.stay?.missing ? " · Nuit en refuge à revoir" : " · Nuit prévue en refuge";
      else lodging = campWarning(leg.camp) || campShortage(leg.campBudget?.usage) ? " · Bivouac à revoir" : " · Bivouac prévu";
    }
    return "<details><summary>" + esc(title) + "<small>" + status +
      (actual ? " · " + metres(actual.metres) + " · " + clock(actual.seconds) : " · Prévision enregistrée") +
      lodging +
      "</small></summary>" + stayDetails(leg.stay) + campAdvice(leg.camp) + campDetails(leg.campBudget) + comparisonTable(title, planned, actual) +
      (actual ? note("Le GPS prévoit le trajet jusqu’au repère. La mesure s’arrête dès que le passeport valide l’arrivée dans son périmètre.") : "") +
      (direct ? note("Prévision en liaison directe hors réseau.") : "") +
      (interrupted ? note("Retour par les secours pendant cette étape. Seule la marche est comptée.") : "") + "</details>";
  }).join("");
  const done = comparisons.slice(0, completed).filter(c => c?.actual);
  const sum = key => done.reduce((total, c) => ({
    metres: total.metres + c[key].metres, up: total.up + c[key].up, seconds: total.seconds + c[key].seconds,
  }), { metres: 0, up: 0, seconds: 0 });
  const title = "Cumul des " + done.length + " étapes comparées";
  return list + (done.length > 1 ? "<details><summary>" + title + "</summary>" +
      comparisonTable(title, sum("planned"), sum("actual")) + "</details>" : "") +
    (done.length ? note("Un écart positif indique une valeur supérieure à la prévision. Durées hors pauses et nuits. Écart de fatigue en points de pourcentage.") : "") +
    (comparisons.filter(Boolean).length < names.length ? note("Les étapes enregistrées sans prévision restent sans comparaison.") : "");
}

function traverseProgress(saved) {
  const { completed, comparisons } = saved.plan;
  return saved.names.map((name, i) => {
    const leg = comparisons[i];
    const measure = leg.actual || leg.planned;
    const label = i < completed ? "Validée" : i === completed ? "Prochaine" : "Prévue";
    return row((i + 1) + ". " + name, label + " · " + num(measure.metres / 1000, 1) + " km",
      i === completed ? "av-enough" : "") +
      (leg.direct && !leg.actual ? note("Liaison hors réseau") : "");
  }).join("");
}

function savedItinerary(s) {
  const { saved, places, result, confirm } = s.stages;
  const { ids, completed } = saved.plan;
  if (confirm && saved.plan.traverse && completed < ids.length)
    return note("Abandonner la traversée ? Tes visites, tes records et ta sortie restent enregistrés.") +
      actions(button("plan-cancel", "Annuler"), button("plan-clear", "Abandonner"));
  if (confirm) return note("Effacer ce plan, ses prévisions et ses bilans ? Tes visites et ton guidage restent inchangés.") +
    actions(button("plan-cancel", "Annuler"), button("plan-clear", "Effacer le plan"));
  const done = completed === ids.length;
  const next = ids[completed];
  const canEstimate = !done && ids.slice(completed).every((id, i) => places.some(p => p.id === id && (i || !p.here)));
  const guide = !done && saved.names[completed] && !s.status.camp;
  const remaining = saved.plan.comparisons?.slice(completed) ?? [];
  const cost = remaining.reduce((sum, leg) => sum + (leg?.stay?.cost ?? 0), 0);
  const trek = saved.plan.traverse;
  return (trek ? "<h3>" + (done ? "Traversée terminée" : "Traversée · " + ids.length + " jours") + "</h3>" : "") +
    (trek ? row("Marche en jeu", saved.elapsed == null ? "Hors classement · Secours" : clock(saved.elapsed)) : "") +
    (saved.best ? row("Record personnel", clock(saved.best.seconds)) : "") +
    row(done ? "Plan terminé" : "Étapes validées", completed + " / " + ids.length) +
    (cost && !result ? row("Nuits à venir · Plan enregistré", drops(cost)) : "") +
    (trek ? traverseProgress(saved) : planProgress(saved)) +
    (done ? "" : note("Rejoins chaque arrivée dans l’ordre, à pied ou avec le guidage. Le carnet valide le passage sur place.")) +
    (!done && s.status.camp ? note("Replie ton abri pour lancer le guidage.") : "") +
    (!done && !canEstimate ? note("Pour recalculer la suite, porte un GPS ou consulte le gardien. Vérifie que le prochain lieu est disponible et que tu as quitté son périmètre.") : "") +
    (guide || canEstimate ? actions(guide ? main("plan-guide", "Guider vers l’étape " + (completed + 1), next) : "",
      canEstimate ? button("stage-estimate", "Recalculer la suite") : "") : "") +
    actions(!trek && !done && places.length ? button("plan-edit", "Modifier la suite") : "", button("plan-forget", trek && !done ? "Abandonner la traversée" : "Effacer le plan")) +
    (result ? note("Nouvelle estimation depuis ta position. Les prévisions enregistrées restent inchangées.") + stageReport(s, result) : "");
}

function nightPicker(plan, i, number) {
  const stay = plan.stays?.[i];
  const option = (service, label) => '<option value="' + service + '"' +
    (stay?.service === service ? " selected" : "") + '>' + label + ' · ' + drops(plan.rates[service]) + '</option>';
  const picker = '<label class="av-night">Nuit<select data-night="' + i + '" aria-label="Nuit après l’étape ' + number + '">' +
    '<option value="camp">Bivouac</option>' + option("sleep", "Dortoir") + option("half-board", "Demi-pension") + '</select></label>';
  if (!stay) return picker;
  const hours = [4, 5, 6, 7, 8].map(h => '<option value="' + h + '"' + (stay.hours === h ? " selected" : "") + '>' + h + ' h</option>');
  return picker + '<label class="av-night">Sommeil<select data-hours="' + i + '" aria-label="Sommeil après l’étape ' +
    number + '">' + hours.join("") + '</select></label>' +
    (stay.service === "half-board" ? '<small class="av-night">Dîner et petit-déjeuner inclus si le service chaud est ouvert à l’arrivée.</small>' : "");
}

export function itinerary(s) {
  const plan = s.stages;
  if (!plan) return "";
  const saved = plan.saved?.plan;
  const offset = saved?.completed ?? 0;
  if (saved?.ids.length && !plan.editing) return savedItinerary(s);
  if (!plan.places.some(p => !p.here && p.id !== saved?.ids[offset - 1]))
    return note("Porte un GPS et découvre des lieux ou consulte le gardien d’un refuge pour préparer un itinéraire.") +
      (saved?.ids.length ? actions(button("plan-cancel", "Annuler")) : "");
  const ids = plan.ids || [""];
  const fields = ids.map((id, i) => {
    const places = plan.places.filter(p => i ? p.id !== ids[i - 1] : !p.here && p.id !== saved?.ids[offset - 1]);
    const night = !id || i + 1 === ids.length ? "" : places.find(p => p.id === id)?.guarded
      ? nightPicker(plan, i, offset + i + 1)
      : '<small class="av-night">Nuit en bivouac</small>';
    const controls = night && !plan.stays?.[i] ? campPicker(plan.camps?.[i], i, offset + i + 1) : "";
    return '<div class="av-leg-picker"><label><span>' + (offset + i + 1) + '</span><select data-stage="' + i +
      '" aria-label="Arrivée de l’étape ' + (offset + i + 1) + '"><option value="">Choisir une arrivée</option>' +
      places.map(p => '<option value="' + esc(p.id) + '"' + (id === p.id ? " selected" : "") + '>' +
        esc(p.name + " · " + p.kind) + "</option>").join("") + "</select></label>" +
      (ids.length > 1 ? button("stage-remove", "×", String(i), 'aria-label="Retirer l’étape ' + (offset + i + 1) + '"') : "") + night + controls + "</div>";
  });
  const ready = ids.every(Boolean);
  const cost = plan.stays?.reduce((sum, stay) => sum + (stay ? plan.rates[stay.service] : 0), 0);
  return (saved?.ids.length ? note("Enregistrer la suite remplace ses prévisions et redémarre la mesure ici. Les étapes validées et leurs bilans sont conservés.") : "") + note("Départ ici · " + plan.limit + " étapes maximum. Ravitaillement aux sources accessibles et aux refuges gardés intermédiaires.") +
    '<div class="av-stages">' + fields.join("") + (plan.result ? "" : hutBudget(cost, s.status.drops)) + actions(
      ids.length + offset < plan.limit ? button("stage-add", "+ Étape", "", ready ? "" : "disabled") : "",
      button("stage-estimate", "Estimer", "", 'class="av-primary"' + (ready ? "" : " disabled"))) +
    actions(saved?.ids.length ? button("plan-cancel", "Annuler") : "",
      button("plan-save", saved?.ids.length ? "Enregistrer la suite" : "Enregistrer le plan", "", ready ? "" : "disabled")) +
    (plan.result ? stageReport(s, plan.result) : "") + "</div>";
}

function provisions(s) {
  if (!s.autonomy) return "";
  const { cooking: k, shelters, duvet, pad, capacityMl, supplies: food } = s.autonomy;
  const alerts = [];
  if (!capacityMl) alerts.push("Aucun contenant pour l’eau");
  else if (!food.waterMl) alerts.push("Réserve d’eau vide");
  else if (food.mixMl > food.waterMl) alerts.push("Il manque " + num(food.mixMl - food.waterMl) + " ml pour les poudres");
  if (food.deficitMl) alerts.push("Déficit hydrique · " + num(food.deficitMl) + " ml");
  const cooking = k.portions || k.stove || k.gasG || k.ignitions;
  if (cooking) {
    const missing = [];
    if (!shelters.length) missing.push("un abri");
    if (!k.stove) missing.push("un réchaud");
    if (!k.portions) missing.push("une ration");
    const gas = k.costG * k.portions - k.gasG;
    if (gas > 0) missing.push(num(gas) + " g de gaz");
    else if (!k.gasG) missing.push("du gaz");
    const lights = k.portions - k.ignitions;
    if (lights > 0) missing.push(num(lights) + (lights > 1 ? " allumages" : " allumage"));
    else if (!k.ignitions) missing.push("un briquet");
    if (missing.length) alerts.push("Pour cuisiner, il manque " + new Intl.ListFormat("fr").format(missing));
  }
  if (!shelters.length && !cooking && (duvet || pad)) alerts.push("Bivouac · abri manquant");
  if (shelters.length && (!duvet || !pad))
    alerts.push("Couchage · " + (!duvet && !pad ? "sans duvet ni matelas" : !duvet ? "sans duvet" : "sans matelas"));
  if (s.pack.items.some(i => i.qty && i.lanternS && !i.remainingS)) alerts.push("Lanterne à recharger");
  const value = (label, text) => `<span>${label} <b>${text}</b></span>`;
  return `<div class="av-provisions" aria-label="Provisions emportées">
    ${value("Glucides", num(food.carbsG || 0) + " g")}
    ${s.hasFilter ? "<span>Filtration disponible</span>" : ""}
    ${cooking ? value("Repas chauds", num(k.meals) + " / " + num(k.portions)) : ""}
    ${k.stove ? value("Gaz", num(k.gasG) + " g") + value("Allumages", num(k.ignitions)) : ""}
    ${alerts.map(text => `<small>${esc(text)}</small>`).join("")}
  </div>`;
}

function lanternRow(label, item, active) {
  return row(label, lanternTime(active?.remaining ?? item.remainingS), active ? "av-lantern-time" : "");
}

function campLighting(s) {
  const lamps = s.pack.items.filter(i => i.lanternS && i.qty && i.slot === "bag");
  if (!lamps.length) return "";
  const { camp, rest } = s.status;
  const rows = lamps.map(i => {
    const active = camp.lantern?.id === i.id ? camp.lantern : null;
    const runtime = lanternRow(i.name + (active ? " · Allumée" : ""), i, active);
    if (!i.remainingS || camp.cooking || rest) return runtime;
    return runtime + actions(active ? button("lantern-off", "Éteindre", i.id) :
      button("lantern-on", camp.lantern ? "Changer de lanterne" : "Allumer", i.id));
  });
  return "<h3>Éclairage</h3>" + rows.join("") +
    (camp.lantern ? note("La lanterne reste allumée pendant le sommeil.") : "") +
    (lamps.some(i => !i.remainingS) ? note("Recharge gratuite en refuge gardé.") : "");
}

function kitchen(k) {
  if (!k) return "";
  const ingredients = row("Gaz disponible", num(k.gasG) + " g") +
    row("Allumages disponibles", num(k.ignitions));
  const cost = k.stove ? row(k.stove, num(k.costG) + " g de gaz par repas") : "";
  return "<h3>Cuisine</h3>" + cost + ingredients + (k.error ? note(k.error) :
    note(k.igniter + " · Un allumage par repas. Tu manges dès la fin de la cuisson.") +
    actions(...k.meals.map(m => button("cook", "Cuisiner · " + m.name + " (" + m.qty + ") · " +
      num(m.carbsG) + " g de glucides · " + clock(Math.ceil(m.seconds / 3.25)), m.id))));
}

function siteEstimate(site) {
  const recovery = site.qualityPct == null ? "" : "Récupération estimée · " + num(site.qualityPct) + " %";
  return [site.wind, recovery, site.weatherMissing ? "Météo indisponible" : ""].filter(Boolean).join(" · ");
}

function pitchChoices(item, sites) {
  const name = esc(item.name);
  if (!sites?.length) return note("Terrain indisponible. Actualise les emplacements.");
  const valid = sites.filter(site => !site.error);
  if (!valid.length) {
    const reasons = [...new Set(sites.map(site => site.error))];
    return "<h4>" + name + "</h4>" + note("Aucun emplacement disponible. " + reasons.join(" ")) +
      note("Après un déplacement ou le chargement du terrain, actualise la liste.") +
      button("camp-preview", "Examiner en 3D", item.id);
  }
  const options = sites.map(site => {
    const description = site.error || [num(site.slope) + " %", site.ground].join(" · ");
    return '<option value="' + site.site + '" data-estimate="' + esc(siteEstimate(site)) + '"' +
      (site.error ? " disabled" : "") + ">" + esc(site.direction + " · " + description) + "</option>";
  });
  return '<div class="av-camp-sites"><label>' + name +
    '<select data-camp-site aria-label="Emplacement pour ' + name + '">' + options.join("") + '</select></label>' +
    '<span data-site-estimate aria-live="polite">' + esc(siteEstimate(valid[0])) + '</span>' +
    actions(button("camp-preview", "Aperçu 3D", item.id),
      main("pitch", "Monter · " + item.setupS / 60 + " min de jeu", item.id)) + "</div>";
}

function campFire({ camp, campFire, rest }) {
  if (!camp || camp.remaining || rest || !campFire) return "";
  if (campFire === "weather") return note("Feu éteint à cause du vent, de la pluie ou de la neige.");
  if (campFire === "ground") return note("Pas assez de terrain plat pour le feu.");
  if (campFire === "building") return "";
  return actions(button("camp-fire", campFire === "lit" ? "Éteindre le feu" : "Allumer le feu")) +
    note("Le feu éclaire le camp sans te réchauffer. Il s’éteint quand tu t’endors.");
}

function campRest(s, camp) {
  const { stage, sleepWalkS, napWalkS } = s.campRest || {};
  const wait = (seconds, goal) => note("Encore " + Math.ceil(seconds / 60) + " min de marche avant " + goal + ".");
  const night = sleepWalkS > 0
    ? wait(sleepWalkS, "la prochaine nuit")
    : (s.night ? sleepDetails(s.night, true) : "") +
      note("Dormir termine l’étape. Le froid peut persister au réveil.") +
      note("Pour le petit déjeuner au réveil, prévois une ration Café et tartines, un réchaud, du gaz et un allumage.");
  const nap = napWalkS === null ? note("Sieste déjà prise pendant cette étape.")
    : napWalkS > 0 ? wait(napWalkS, "la sieste")
    : napWalkS === 0 ? note("La sieste repose le mental selon le confort du bivouac, sans terminer l’étape.") : "";
  return row(camp.name, stage ? "Étape " + stage : "Abri installé") + night + nap +
    actions(sleepWalkS > 0 ? "" : main("camp-sleep", "Dormir · 2 min", camp.id),
      napWalkS === 0 ? button("camp-nap", "Sieste · 30 s", camp.id) : "",
      button("fold", "Replier l’abri", camp.id));
}

function bivouac(s) {
  const camp = s.status?.camp;
  const title = '<h3 class="av-camp-heading" tabindex="-1">Bivouac</h3>' + (camp?.direction && !s.night?.site ? row("Emplacement", camp.direction) : "") + (camp ? actions(button("camp-view", "Voir le bivouac en 3D")) : "");
  if (camp) {
    const lighting = camp.remaining ? "" : campLighting(s);
    const hearth = campFire(s.status);
    if (camp.cooking)
      return title + hearth + row("Cuisson en cours", camp.cooking.name) +
        '<p>Repas dans <b data-cook-time>' + clock(Math.ceil(camp.cooking.remaining / 3.25)) + "</b></p>" +
        note("Tu mangeras automatiquement à la fin de la cuisson.") + lighting;
    if (s.status.rest)
      return title + row(s.status.rest.kind === "nap" ? "Sieste en cours" : "Sommeil en cours", camp.name) +
        '<p>Réveil dans <b class="av-remain">' + clock(Math.ceil(s.status.rest.remaining)) + "</b></p>" +
        (s.status.rest.kind === "sleep" ? actions(main("camp-dream", "Rêver"), button("camp-inside", "Sous la toile")) : "") + lighting;
    if (camp.remaining > 0)
      return title + row(camp.name, "Montage en cours") +
        '<p>Temps restant · <b data-camp-time>' + clock(Math.ceil(camp.remaining / 3.25)) + "</b></p>" +
        actions(main("fold", "Annuler le montage", camp.id));
    return title + hearth + campRest(s, camp) + lighting + kitchen(s.pack.kitchen);
  }
  const shelters = s.pack.items.filter(i => i.setupS && i.qty);
  if (!shelters.length)
    return s.pack.items.some(i => i.qty && i.kind === "camp") ? title + note("Emporte une tente ou un tarp pour installer ton bivouac.") : "";
  const packed = shelters.filter(i => i.qty && i.slot === "bag");
  if (!packed.length) return "";
  if (s.here || s.atHut) return title + note("Éloigne-toi du refuge pour installer ton bivouac.");
  if (s.waterOrGlacier) return title + note("Rejoins la terre ferme, hors glacier, pour installer ton bivouac.");
  return title +
    note("Arrête-toi et choisis le côté où monter ton abri, à 3,6 m de toi. L’entrée te fera face. Les pentes estimées sont classées de la plus faible à la plus forte.") +
    packed.map(i => pitchChoices(i, s.campSites?.[i.id])).join("") +
    actions(button("camp-refresh", "Actualiser les emplacements"));
}

const emptySlots = { shorts: "shorts", bottle: "flask", jacket: "jacket", middle: "insulation", top: "base", bag: "sac", shoes: "chaussures", lamp: "lamp" };
export function art(i) {
  if (!i.id) return `<svg class="av-art" viewBox="0 0 64 64" aria-hidden="true"><use href="assets/race-pack.svg#${emptySlots[i.kind]}"/></svg>`;
  return `<canvas class="av-art" width="160" height="160" data-product="${esc(i.id)}" aria-hidden="true"></canvas>`;
}

const fold = (text = "") => text.toLocaleLowerCase("fr").normalize("NFD").replace(/\p{M}/gu, "");
function fullName(i) {
  const article = i.name?.endsWith("…") && product(i.id);
  return article ? [productName(article), article.variante].filter(Boolean).join(" · ") : i.name;
}
const matches = (i, key) => !key || departments[key]?.includes(i.kind);
const soldInShop = i => i.price > 0 || i.sponsored;
function inventoryRows(s, section) {
  const { items = [], shop = [] } = s.pack;
  if (section === "pack") {
    const carried = items.filter(i => i.qty);
    if (s.pack.tablets) carried.push({ id: "pastille-eau", kind: "tablet", name: "Pastille de purification", slot: "bag", qty: s.pack.tablets });
    return carried;
  }
  if (section === "shop")
    return shop.filter(i => soldInShop(i) && i.available && !i.owned && !i.seller && i.unlocked !== false);

  const stored = items.filter(i => i.reserve);
  const ids = new Set(stored.map(i => i.id));
  const offers = shop.filter(i => !i.owned && !ids.has(i.id) && !soldInShop(i)).map(i => {
    const reason = i.unlocked === false ? i.requirement || "Succès requis" : i.seller ||
      (!i.available ? "Hors service" : "");
    return { ...i, offer: true, reason };
  });
  return [...stored, ...offers.sort((a, b) => Number(!!a.reason) - Number(!!b.reason))];
}

function groups(ui, stock) {
  const query = fold(ui.query || "").trim();
  const shopping = ui.section === "shop";
  const list = stock.filter(i =>
    matches(i, ui.category) && (!query || fold(fullName(i)).includes(query)));
  if (!shopping) return list.map(i => [i]);
  list.sort((a, b) => {
    if (ui.sort === "mass") return a.massG - b.massG;
    return a.price - b.price;
  });
  if (!ui.sort && !ui.category && !query) {
    // Surface one entry per family before the rest of the price-sorted catalogue.
    const kinds = ["bottle", "food", "care", "battery", "camp", "meal"];
    const first = kinds.map(kind => list.find(i => i.kind === kind)).filter(Boolean);
    return variants([...first, ...list.filter(i => !first.includes(i))]);
  }
  return variants(list);
}

function tile(group, selected, section, sort, balance) {
  const i = group.find(x => x.id === selected) || group[0];
  if (i.kind === "tablet") return `<button class="av-item" data-av="tablet-pick" data-id="pastille-eau">
    <svg class="av-art" viewBox="0 0 64 64" aria-hidden="true">
      <ellipse cx="32" cy="38" rx="23" ry="17" fill="#709fb7"/>
      <ellipse cx="32" cy="32" rx="23" ry="17" fill="#e1f4fc"/>
      <path d="M17 44L47 20" stroke="#90bace" stroke-width="3"/>
    </svg><strong>${i.name}</strong><span class="av-meta">Glisser sur un contenant</span><b>×${num(i.qty)}</b>
  </button>`;
  const shop = section === "shop" || i.offer;
  const qty = section === "reserve" ? i.reserve : i.qty;
  const carbs = i.kind === "food" && (i.carbsG ?? product(i.id)?.alimentation?.glucides_g);
  const unit = shop && sort === "mass" ? num(i.massG) + " g"
    : shop && i.kind === "bag" ? litres(i.capacityMl)
    : shop && i.kind === "bottle" ? num(i.capacityMl) + " ml"
    : carbs ? num(carbs, 1) + " g de glucides"
    : i.kind === "meal" ? "Sur place"
    : i.kind === "bottle" && !shop ? esc(contentsLabel(i)) + (i.untreated ? " · non traitée" : "")
    : i.kind === "lamp" && !shop ? num(i.chargePct) + " %" : num(i.massG) + " g";
  const locked = i.reason;
  const slot = section === "reserve" ? "reserve" : i.slot;
  const location = slot === "reserve" ? slotNames.reserve : portionLocations(i);
  const short = i.price > balance;
  const price = locked ? (i.unlocked === false ? "Verrouillé" : "Indisponible") : i.offer ? "À retirer" : i.sponsored ? "Offert"
    : `<span class="av-price" ${short ? "data-short" : ""} aria-label="${drops(i.price)}${short ? ", solde insuffisant" : ""}">${drop}${num(i.price)}</span>`;
  return `<button class="av-item" ${i.kind === "bottle" ? "data-tutorial-bottle" : ""} ${i.drinkName ? "data-mixed" : ""} ${locked ? 'data-locked="true" disabled' : ""} data-av="pick" data-id="${esc(i.id)}" aria-pressed="${selected === i.id}">
    ${art(i)}<strong>${esc(i.name)}</strong>
    <span class="av-meta">${shop ? price : `<span data-slot="${esc(slot)}">${esc(location)}</span>`}
      <span>${unit}</span></span>
    ${locked ? `<small>${esc(locked)}</small>` : ""}
    ${group.length > 1 ? `<b>${group.length} goûts</b>` : qty > 1 ? `<b>×${qty}</b>` : ""}
    ${i.exclusive ? "<em>Exclusif</em>" : ""}
  </button>`;
}

const verbs = {
  ...storageLabels,
  hose: "Brancher le tuyau", worn: "Équiper", hand: "Prendre en main", bag: "Ranger dans le sac",
  strap: "Fixer au sac", pocket: "Fixer au porte-flasque", jacket: "Mettre dans la poche de veste", reserve: "Déposer dans le coffre",
};

function addToWater(id, bottle, label) {
  return button("eat", label, id, `data-bottle="${esc(bottle.id)}"`);
}

function additions(item, pack) {
  const carried = pack.items.filter(i => i.qty);
  const ops = [];
  if (item.kind === "food") {
    const ml = dilution(item);
    if (!ml) return [main("eat", item.slot === "bag" ? "Sortir et manger" : "Manger", item.id)];
    for (const b of carried.filter(b => acceptsDose(b, ml)))
      ops.push(addToWater(item.id, b, "Ajouter à " + b.name + " · " + (b.waterMl ? num(b.waterMl) + " ml" : "vide")));
    if (!ops.length) ops.push(note("Il faut un contenant de " + num(ml) + " ml minimum sans boisson préparée."));
  }
  if (item.kind === "bottle") {
    if (acceptsTablet(item, pack))
      ops.push(addToWater("pastille-eau", item, "Ajouter une pastille de purification"));
    for (const powder of carried.filter(i => i.kind === "food" && dilution(i) > 0 && acceptsDose(item, dilution(i))))
      ops.push(addToWater(powder.id, item, "Ajouter " + powder.name));
  }
  return ops;
}

const canRefill = i => i.kind === "bottle" && i.qty && (i.waterMl || 0) < i.capacityMl;

function useItem(i, s, reserve) {
  if (reserve && !s.here?.guarded) return "";
  const ops = [];
  if (!reserve) {
    if (i.accessible !== false && i.id === "couverture" && !s.status?.cold?.blanket)
      ops.push(main("blanket", "Déplier la couverture · 15 min de jeu", i.id));
    if (i.retrieveS) ops.push(note("Retirer et remettre le sac · " + i.retrieveS + " s de jeu"));
    if (i.accessible === false && (["food", "bottle", "battery", "lamp"].includes(i.kind) || i.id === "couverture")) {
      const usable = i.kind === "food" && !dilution(i) ||
        i.kind === "bottle" && i.waterMl || i.kind === "battery" || i.id === "couverture";
      if (i.handError && usable && !s.pack.handActivity)
        ops.push(main("free-hands", "Libérer les mains" + (i.untreated ? " · risque de nausée" : ""), i.id));
      else ops.push(note(i.handError || "Libère une main."));
    } else if (i.kind === "food" || i.kind === "bottle") ops.push(...additions(i, s.pack));
    if (i.kind === "bottle" && i.waterMl && i.accessible !== false) {
      const action = i.slot === "bag" && !i.hose ? "Sortir et boire" : "Boire une gorgée";
      ops.push(main("drink", action + (i.untreated ? " · risque de nausée" : ""), i.id));
    }
    if (s.here?.guarded && canRefill(i)) ops.push(button("fill", "Remplir gratuitement"));
    if (i.lanternS && i.remainingS < i.lanternS && s.here?.guarded)
      ops.push(main("lantern-charge", "Recharger gratuitement", i.id));
    if (i.accessible !== false && i.kind === "battery") ops.push(main("battery", "Changer la batterie", i.id));
    if (i.accessible !== false && i.kind === "lamp" && i.slot === "worn") {
      ops.push(...["Éteindre", "Éco", "Standard", "Puissant"].map((label, mode) =>
        button("light", label, i.id, `data-mode="${mode}" aria-pressed="${s.pack.light === mode}"`)));
    }
  }
  if (!reserve && i.portions) ops.push(note("Ces boutons déplacent toute la pile. Pour déplacer une portion, utilise les onglets de rangement."));
  const blocked = new Set();
  for (const move of i.moves || []) {
    const take = move.slot === i.slot || !i.qty;
    if (take !== reserve || (!s.here?.guarded && move.slot === "reserve")) continue;
    if (move.error && !s.pack.capacityMl && ["pocket", "strap", "bag"].includes(move.slot)) {
      blocked.add("Sac compatible requis pour le rangement.");
      continue;
    }
    if (move.error) {
      blocked.add(move.error + (move.excessMl ? " · " + litres(move.excessMl) + " de trop" : ""));
      continue;
    }
    if (!reserve && move.slot === "hand" && i.qty === 1 && !["poles", "rope"].includes(i.kind)) {
      for (const [side, label] of [["left", "Main gauche"], ["right", "Main droite"]]) {
        if (!s.pack.items.some(item => item.slot === "hand" && item.side === side))
          ops.push(button("move", label, i.id, `data-slot="hand" data-side="${side}"`));
      }
      continue;
    }
    const label = (take && i.qty ? "Reprendre une unité" : verbs[move.slot]) + (move.seconds ? " · " + move.seconds + " s" : "");
    ops.push(button("move", label, i.id, `data-slot="${esc(move.slot)}"${reserve && !ops.length ? ' class="av-primary"' : ""}`));
  }
  return (ops.length ? actions(...ops) : "") + [...blocked].map(note).join("");
}

function replacement(item) {
  const worn = item.replace;
  const delta = item.massG - worn.massG;
  const diff = delta === 0 ? "Même poids" : (delta > 0 ? "+" : "−") + num(Math.abs(delta)) + " g";
  return `<div class="av-duel">
    <div><small>Équipé</small><b>${esc(worn.name)}</b>${num(worn.massG)} g</div>
    <div><small>À l’essai · ${diff}</small><b>${esc(fullName(item))}</b>${num(item.massG)} g</div>
  </div>`;
}

const techniques = { equippedRock: "Voie équipée", rappel: "Rappel", viaFerrata: "Via ferrata", steepIce: "Glace raide" };
const climbingLabels = {
  helmet: "casque", harness: "baudrier", climbingRope: "corde d’escalade", lanyard: "longe",
  quickdraws: "dégaines", carabiners: "mousquetons", descender: "assureur-descendeur",
  alpine: "matériel alpin", climbingShoes: "chaussons", axe: "piolet", crampons: "crampons",
};

function climbingDetails(kind, checks = []) {
  const relevant = checks.filter(check => check.requires.includes(kind));
  if (!relevant.length) return "";
  const names = kinds => kinds.map(k => climbingLabels[k]).join(", ");
  const options = relevant.filter(c => c.ready && c.technique !== "rappel");
  const trial = options.length ? `<div data-trial>
    <div data-trial-start>${note("Essai sur 12 m avec une copie de ton sac et de tes jauges. Ta sortie reste inchangée.")}
      ${actions(...options.map(c => button("climb-trial", "Essayer · " + techniques[c.technique], c.technique)))}
    </div>
    <div data-trial-result tabindex="-1" aria-live="polite" hidden></div>
  </div>` : "";
  return `<details><summary>Matériel emporté pour l’escalade</summary>${relevant.map(check =>
    row(techniques[check.technique], check.ready ? "Kit de base complet" : "Incomplet") +
    (check.missing.length ? note("À emporter · " + names(check.missing)) : "") +
    (check.equip.length ? note("À équiper · " + names(check.equip)) : "") +
    (check.incompatible.length ? note("Modèle incompatible · " + names(check.incompatible)) : "")
  ).join("")}${note("Simulation uniquement. La carte indique la via ferrata de Sacs, des voies rocheuses fictives avec rappel et des cascades de glace fictives accessibles en hiver.")}${trial}</details>`;
}

export function climbingTrial({ technique, seconds, arms, legs, decision, ended }) {
  const { aboveLowerM, toUpperM, choices } = decision;
  if (ended) return note("Essai terminé après 30 minutes simulées.") + actions(button("climb-trial", "Fermer l’essai", "close"));
  const position = !aboveLowerM ? "Pied de voie" : !toUpperM ? "Relais atteint" : "En paroi";
  const labels = { climb: aboveLowerM ? "Continuer à monter" : "Grimper", downclimb: "Désescalader",
    rest: "Récupérer 1 min", leave: "Quitter la voie" };
  return row("Essai · " + techniques[technique], clock(seconds)) +
    row(position, num(aboveLowerM, 1) + " m sur " + num(aboveLowerM + toUpperM, 1) + " m") +
    row("Forme des bras", num(arms * 100) + " %") + row("Forme des jambes", num(legs * 100) + " %") +
    note("Chaque mouvement simule une minute au maximum et s’arrête au relais ou au pied de la voie.") +
    actions(...choices.map(choice => button("climb-choose", labels[choice], choice, `data-clock="${Number(decision.clock)}"`)),
      ...(choices.includes("leave") ? [] : [button("climb-trial", "Fermer l’essai", "close")]));
}

function describe(i, s, ui, group) {
  const shop = ui.section === "shop" || i.offer;
  const reserve = ui.section === "reserve";
  const stock = s.pack.items?.find(a => a.id === i.id);
  const owned = [stock?.qty && (stock.qty > 1 && !(stock.portions?.length > 1) ? stock.qty + " · " : "") + portionLocations(stock),
    s.here?.guarded && stock?.reserve && stock.reserve + " dans le coffre"].filter(Boolean).join(" / ");
  const manage = shop && stock && !s.store && !s.pack.busyS
    ? button("manage", stock.qty ? "Voir dans l’équipement" : "Voir dans le coffre", i.id,
      'data-stock="' + (stock.qty ? "pack" : "reserve") + '"') : "";
  const canTry = !["meal", "camp"].includes(i.kind) && !i.consumable && i.slots?.some(slot => ["worn", "hand", "strap", "pocket"].includes(slot));
  const visual =
    `<canvas width="800" height="480" tabindex="0" aria-label="${esc(fullName(i))} en 3D. Glisse ou utilise les flèches pour tourner."></canvas>
     ${canTry ? button("try", "Essayer", i.id) : ""}`;
  const choices = group.length < 2 ? "" :
    `<select data-variant aria-label="Choisir le goût">${group.map(a =>
      `<option value="${esc(a.id)}" ${a.id === i.id ? "selected" : ""}>${esc(a.name)}</option>`).join("")}</select>`;
  const lamp = !shop && i.kind === "lamp"
    ? row(i.low ? "Batterie faible" : "Charge", num(i.chargePct) + " %" +
      (i.remainingRealS ? " · " + clock(i.remainingRealS) + " réelles" : "")) : "";
  const pay = shop && !s.store && s.here?.guarded && !i.owned;
  return `<section class="av-detail" ${shop ? "data-offer" : ""} data-item="${esc(i.id)}" aria-label="Fiche objet">
    <button class="av-sheet-close" data-av="item-close" aria-label="Retour à la liste">⌄</button>
    <div class="av-info" tabindex="-1" aria-label="${esc(fullName(i))}">
      <div class="av-stage">${visual}</div>
      <h3>${esc(fullName(i))}</h3>${choices}
      ${shop && i.replace ? replacement(i) : ""}
      ${shop && i.requirement && !i.owned ? `<p class="av-unlock">${i.verified ? (i.unlocked ? "Succès vérifié" : "À valider en suivi vérifié") : (i.unlocked ? "Succès obtenu" : "Succès à obtenir")} · <strong>${esc(i.requirement)}</strong></p>` : ""}
      ${shop && i.seller ? note("Exclusivité · " + i.seller) : ""}
      ${owned && !(pay && i.consumable && !i.sponsored && i.price && i.kind !== "meal") ? `<strong class="av-stock">${esc(owned)}</strong>` : ""}
      ${!shop && i.kind === "bottle" ? row("Contenu", contentsLabel(i)) : ""}${lamp}
      ${!shop && i.lanternS ? lanternRow("Autonomie", i, s.status?.camp?.lantern?.id === i.id ? s.status.camp.lantern : null) : ""}
      ${!shop && i.unit ? row(reserve ? "Restant dans le coffre" : "Restant dans le sac",
        num(reserve ? i.unitsReserve : i.unitsLeft) + " " + i.unit) : ""}
      ${!shop ? useItem(i, s, reserve) : ""}
      ${note(fact({ ...i, defaultSlot: null }))}
      ${climbingDetails(i.kind, s.pack.climbing)}
      ${manage}
      ${pay ? quantityPicker(s, i) : ""}
      ${shop && !i.owned && !i.seller && (s.store || s.here?.guarded) ? '<div class="av-compare"></div>' : ""}
    </div>
    ${pay ? `<div class="av-checkout"><span data-destination></span>
      <button class="av-primary" data-av="pay" data-id="${esc(i.id)}" disabled>${i.offer ? "Retirer gratuitement" : i.sponsored ? "Prendre gratuitement" : "Acheter · " + drops(i.price)}</button></div>` : ""}
  </section>`;
}

function kitEditor(items, kit, plan) {
  const layout = kit.layout ?? plan?.items ?? {};
  const rows = items.map(i => {
    const chosen = layout[i.id];
    const total = (i.qty || 0) + (i.reserve || 0);
    const slots = (i.slots || [chosen?.[0], i.slot]).filter(slot => slot && slot !== "reserve");
    const preferred = slots[0] === "pocket" && slots.includes("hand") ? "hand" : slots[0];
    const slot = chosen?.[0] || (i.qty ? i.slot : preferred);
    const split = chosen?.[2] ?? (i.portions?.length > 1 && !chosen ? i.portions.slice(1).map(p => [p.slot,p.qty]) : null);
    const name = esc(fullName(i));
    const location = [i.qty && portionLocations(i), i.reserve && "Coffre"].filter(Boolean).join(" · ");
    return `<div class="av-kit-choice" data-kit-id="${esc(i.id)}" ${split ? `data-split="${esc(JSON.stringify([slot, chosen?.[1] ?? i.qty, split]))}"` : ""}>
      <label><input type="checkbox" ${chosen ? "checked" : ""}>${art(i)}
        <span>${name}<small>${location}</small></span></label>
      <div ${chosen ? "" : "hidden"}>
        <select aria-label="Emplacement de ${name}" ${slots.length === 1 ? "disabled" : ""}>
          ${slots.map(s => `<option value="${s}" ${slot === s ? "selected" : ""}>${slotNames[s]}</option>`).join("")}
        </select>
        ${total > 1 ? `<input type="number" required aria-label="Quantité de ${name}" min="1" max="${total}" value="${chosen?.[1] ?? (split ? i.qty : 1)}" inputmode="numeric"> / ${total}` : ""}
      </div>
    </div>`;
  }).join("");
  const count = items.filter(i => layout[i.id]).length;
  const absent = plan?.missing?.filter(m => !items.some(i => i.id === m.id)) || [];
  return `<section class="av-workbench av-kit-editor av-kits" data-selected>
    <div class="av-kit-title">${plan ? `<h3>Modifier « ${esc(plan.name)} »</h3>` :
      '<input id="av-config" maxlength="40" placeholder="Nom du kit" aria-label="Nom du kit" autocomplete="off">'}
      <output aria-label="Objets sélectionnés">${count} / ${items.length}</output></div>
    ${absent.length ? note("Retirés du kit à l’enregistrement faute de stock · " + absent.map(i => i.name).join(", ")) : ""}
    <div class="av-info" tabindex="-1">${rows || note("Aucun objet disponible.")}</div>
    <div class="av-kit-actions">${button("kit-cancel", "Annuler")}
      ${main("save", plan ? "Enregistrer" : "Créer le kit")}</div>
  </section>`;
}

function kitPanel(s, plan) {
  const { items, plans = [] } = s.pack;
  const guarded = s.here?.guarded;
  const current = items.filter(i => i.qty);
  const same = Object.keys(plan.items).length === current.length &&
    current.every(i => plan.items[i.id]?.[0] === i.slot && plan.items[i.id][1] === i.qty &&
      JSON.stringify(plan.items[i.id][2] ?? []) === JSON.stringify(i.portions?.slice(1).map(p => [p.slot,p.qty]) ?? []));
  const layout = Object.entries(plan.items);
  const rows = layout.map(([id, [slot, qty, extra = []]]) => {
    const item = items.find(i => i.id === id);
    if (!item) return "";
    const primary = qty - extra.reduce((sum, [,n]) => sum + n, 0);
    const location = portionLocations({slot, portions:[[slot, primary], ...extra].map(([slot,qty]) => ({slot,qty}))});
    return `<div>${art(item)}<span>${qty > 1 ? qty + " × " : ""}${esc(item.name)}</span><small>${location}</small></div>`;
  }).join("");
  const picker = plans.length ? `<div class="av-kit-picker">
    <select aria-label="Kit" data-kit-picker>
      ${plans.map(p => `<option ${plan === p ? "selected" : ""} value="${esc(p.name)}">${esc(p.name)}</option>`).join("")}
    </select>
    ${guarded && plan ? button("kit-new", "Nouveau") : ""}</div>` : "";

  let heading = "", buttons = "";
  if (!guarded) {
    heading = note("Rejoins un refuge gardé pour modifier ou équiper tes kits.");
  } else {
    buttons = button("kit-update", "Modifier") +
      (same || plan.error ? "" : button("load", "Équiper", "", `class="av-primary" data-name="${esc(plan.name)}"`));
  }
  const missing = plan.missing.map(i => note("Il manque " + i.qty + " × " + i.name)).join("");
  const summary = missing || (plan.error ? note(plan.error)
    : row(same ? "Équipé" : "Charge prévue", num(plan.massG) + " g · " + litres(plan.usedMl) + " / " + litres(plan.capacityMl)));
  return `<section class="av-detail av-kits" aria-label="Mes kits">
    <div class="av-info" tabindex="-1">
      <div class="av-kit-heading"><h3>Mes kits</h3>${button("kit-close", "Retour")}</div>
      ${picker}${heading}${summary}
      <div class="av-kit">${rows || (!missing ? note("Aucun objet emporté.") : "")}</div>
    </div>
    ${buttons ? `<div class="av-kit-actions">${buttons}</div>` : ""}
  </section>`;
}

function contentsLabel(i) {
  const volume = i.waterMl ? num(i.waterMl) + " ml" : "Vide";
  const label = i.drinkName ? i.drinkName + " · " + (i.waterMl ? volume : "À remplir") + " · " + num(i.drinkCarbsG, 1) + " g de glucides" : volume;
  return label + (i.pendingTablet ? " · Pastille en attente" : "");
}

function fieldTools(s, kitsOpen) {
  const cold = s.status?.cold;
  const tools = [];
  if (s.here?.guarded)
    tools.push(`<button data-av="kits" aria-pressed="${kitsOpen}">
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
        stroke-linejoin="round" stroke-linecap="round" aria-hidden="true">
        <path d="m2 7 10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5"/>
      </svg>Mes kits</button>`);
  const tablets = s.pack.tablets || 0;
  let warning = "";
  if (s.here?.guarded && s.pack.items.some(canRefill)) tools.push(button("fill", "Remplir d’eau"));
  else if (!s.here?.guarded && s.water) {
    const treat = s.filteredSource && !s.hasFilter;
    if (treat && !tablets) warning += note("Eau non traitée · risque de nausée uniquement si tu la bois.");
    const label = !s.filteredSource ? "Remplir" : s.hasFilter ? "Filtrer et remplir"
      : tablets ? "Remplir avec une pastille" : "Remplir sans traiter";
    tools.push(button("fill", label + " · " + s.water));
  }
  if (s.pack.zoom) tools.push(button("sight", "Jumelles ×" + s.pack.zoom));
  return (cold?.alert || cold?.blanket ? row("Thermique", cold.label) + note(cold.advice) : "")
    + warning + (tools.length ? actions(...tools) : "") + bivouac(s);
}

function quantityPicker(s, item) {
  if (!item.consumable || item.sponsored || !item.price || item.kind === "meal") return "";
  const owned = s.pack.items?.find(i => i.id === item.id);
  const max = Math.min(9, Math.floor((s.journey?.drops ?? 0) / item.price));
  const stock = `Sac ${owned?.qty || 0} · Coffre ${owned?.reserve || 0}`;
  return `<div class="av-quantity">${stock}${max > 1 ? `<label>Quantité <select data-quantity>
    ${Array.from({ length: max }, (_, i) => `<option>${i + 1}</option>`).join("")}</select></label>` : ""}</div>`;
}

function departmentsBar(ui, stock) {
  const links = Object.entries(captions).map(([id, name]) => {
    const item = stock.find(i => matches(i, id));
    return item ? `<button type="button" data-av="department" data-id="${id}" aria-pressed="${ui.category === id}">${art(item)}${name}</button>` : "";
  });
  return `<div class="av-departments" role="group" aria-label="Rayons">${links.join("")}</div>`;
}

function filters(ui, stock, sellsTablets) {
  const shop = ui.section === "shop";
  return `<div class="av-filters">
    <input type="search" data-field="query" aria-label="Rechercher un objet" placeholder="Rechercher…" value="${esc(ui.query || "")}">
    <select aria-label="Catégorie" data-field="category">${Object.entries({ "": "Tout", ...captions }).filter(([key]) => !key || key === ui.category || (key === "water" && sellsTablets) || stock.some(i => matches(i, key))).map(
      ([key, label]) => `<option value="${key}" ${key === ui.category ? "selected" : ""}>${label}</option>`).join("")}</select>
    ${shop ? `<select data-field="sort" aria-label="Trier les articles">
      <option value="">Suggestions</option><option value="price" ${ui.sort === "price" ? "selected" : ""}>Prix croissant</option>
      <option value="mass" ${ui.sort === "mass" ? "selected" : ""}>Poids croissant</option></select>` : ""}
    </div>`;
}

function loadout(pack, capacity) {
  return `<div class="av-load">
    <span>Charge <b>${num(pack.massG)} g</b></span>
    <span>Sac <b>${pack.capacityMl ? litres(pack.usedMl) + " / " + litres(pack.capacityMl) : "Aucun"}</b>
      ${pack.capacityMl ? `<progress aria-label="Volume utilisé" value="${pack.usedMl}" max="${pack.capacityMl}"></progress>` : ""}</span>
    <span>Eau <b>${capacity ? litres(pack.waterMl) + " / " + litres(capacity) : num(pack.waterMl) + " ml"}</b></span>
  </div>`;
}

function character(s) {
  const anchors = [
    ["lamp", "Lampe", "light"], ["top", "Haut", "layers"], ["middle", "Isolation", "insulation"], ["jacket", "Veste", "jackets"],
    ["bag", "Sac", "bags"], ["bottle", "Eau", "water"], ["shorts", "Short", "shorts"], ["shoes", "Pieds", "shoes"],
  ];
  const slots = anchors.map(([kind, label, category]) => {
    const item = s.pack.items?.find(i => i.kind === kind && i.qty && !["bag", "strap"].includes(i.slot));
    const pockets = item && s.pack.storage?.some(model => model.id === item.id);
    const alternatives = kind === "shoes" && s.here?.guarded;
    const action = s.store ? "disabled" : pockets ? 'data-av="storage" data-id="' + esc(item.id) + '"' :
      alternatives ? 'data-av="browse" data-id="shoes"' : item ? 'data-av="pick" data-id="' + esc(item.id) + '"' :
      s.here?.guarded ? 'data-av="browse" data-id="' + category + '"' : "disabled";
    const hint = pockets ? "Compartiments · " + item.name : alternatives ? "Chaussures du coffre" : item ? item.name : label + (s.here?.guarded ? " · Voir dans le coffre" : " · Non équipé");
    return `<button ${action} title="${esc(hint)}" aria-label="${esc(hint)}" class="av-anchor" ${item ? "data-equipped" : ""} ${item && kind === "bottle" ? "data-tutorial-bottle" : ""}>
      ${art(item || { kind })}<span>${label}</span></button>`;
  });
  return `<div class="av-doll"><div>${slots.slice(0, 4).join("")}</div><canvas width="380" height="480" data-model aria-label="Mon équipement en 3D, glisser pour tourner"></canvas><div>${slots.slice(4).join("")}</div></div>`;
}

function empty(s, ui) {
  if (ui.query || ui.category)
    return `<div class="av-empty"><h3>Aucun résultat</h3>${button("clear", "Effacer les filtres")}</div>`;
  if (ui.section === "shop") return '<div class="av-empty"><h3>Aucun article disponible</h3></div>';
  const reserve = ui.section === "reserve";
  return `<div class="av-empty"><svg viewBox="0 0 300 136" aria-hidden="true"><use href="assets/race-pack.svg#empty"/></svg>
    <h3>${reserve ? "Coffre vide" : "Aucun objet emporté"}</h3>
    ${reserve ? note("Dépose ici des objets depuis ton équipement.") : s.here?.guarded
      ? main("shop", "Ouvrir la boutique") : note("Rejoins un refuge gardé pour t’équiper.")}</div>`;
}

const wornLabels = {
  lamp: "Frontale", top: "Haut", middle: "Isolation", jacket: "Veste", bag: "Sac",
  shorts: "Bas", shoes: "Pieds", crampons: "Crampons", harness: "Baudrier", helmet: "Casque",
  watch: "Montre", gps: "GPS", binoculars: "Jumelles", chart: "Carte",
};

export function fieldCharacter(stock, handsFree) {
  const order = Object.keys(wornLabels);
  const worn = stock.filter(i => i.slot === "worn").sort((a, b) => order.indexOf(a.kind) - order.indexOf(b.kind));
  const hands = stock.filter(i => i.slot === "hand");
  const slot = (i, label) => {
    const details = label.includes(fullName(i)) ? [label] : [label, fullName(i)];
    if (i.kind === "bottle") details.push(contentsLabel(i), i.untreated ? "Eau non traitée" : "");
    const hint = esc(details.filter(Boolean).join(" · "));
    return `<button ${i.kind === "bottle" ? "data-tutorial-bottle" : ""} ${i.drinkName ? "data-mixed" : ""} data-av="pick" data-id="${esc(i.id)}" title="${hint}" aria-label="${hint}">${art(i)}<span>${esc(label)}</span></button>`;
  };
  const free = label => `<span>${label}</span>`;
  const split = Math.ceil(worn.length / 2);
  const clothes = worn.map(i => slot(i, wornLabels[i.kind] || i.name));
  const held = hands.some(i => i.side) ? ["left", "right"].map(side => {
    const item = hands.find(i => i.side === side || ["poles", "rope"].includes(i.kind) || i.qty === 2);
    const label = side === "left" ? "Gauche" : "Droite";
    return item ? slot(item, label + " · " + fullName(item)) : free(label + " · Libre");
  }).join("") : free("Main libre").repeat(handsFree) + hands.map(i => slot(i, i.kind === "poles" ? "Bâtons · 2 mains" : fullName(i))).join("");

  return `<section class="av-walker" aria-label="Personnage équipé">
    <h3>Sur moi</h3>
    <div class="av-wear">
      <div>${clothes.slice(0, split).join("")}</div>
      <canvas data-model width="380" height="520" tabindex="0" aria-label="Tourner le personnage avec le doigt, la souris ou les flèches"></canvas>
      <div>${clothes.slice(split).join("")}</div>
    </div>
    <h3>En main</h3>
    <div class="av-hands">${held}</div>
  </section>`;
}

function fieldPack(s, ui, wait) {
  const stock = inventoryRows(s, "pack");
  const cargo = stock.filter(i => !["worn", "hand"].includes(i.slot));
  const options = { section: "pack", query: ui.query, category: ui.category };
  const rows = groups(options, cargo);
  const item = stock.find(i => i.id === ui.selected);
  const sections = [
    ["Dans le sac", ["bag", "strap"]],
    ["Porte-flasques", ["pocket", "flaskright"]],
    ["Poche à eau", ["hose"]],
    ["Poches du sac", ["waist", "sideleft", "sideright", "rear"]],
    ["Poche de veste", ["jacket", "coatleft", "coatright"]],
    ["Poches du short", ["shortleft", "shortright", "shortback"]],
  ];
  const contents = sections.map(([title, slots]) => {
    const cards = rows.filter(([i]) => slots.includes(i.slot)).map(group => tile(group, item?.id, "pack")).join("");
    return cards ? `<section><h3>${title}</h3><div class="av-grid">${cards}</div></section>` : "";
  }).join("");
  const filtered = ui.query || ui.category;
  const tools = fieldTools(s, false);
  return wait + loadout(s.pack, s.autonomy?.capacityMl) + `<div class="av-workbench av-field-pack" data-inventory ${item ? "data-selected" : ""}>
    <div class="av-browse">
      ${filtered || cargo.length > 6 ? filters(options, cargo) : ""}
      <div class="av-list" tabindex="0" aria-label="Sac et équipement">
        <div class="av-cargo">
          ${!filtered || ui.steps?.length ? sequenceEditor(s, ui.steps) : ""}
          ${!filtered ? provisions(s) : ""}
          ${contents || (filtered ? empty(s, options) : `<p class="av-empty">${stock.length ? "Sac vide" : "Aucun objet emporté."}</p>`)}
          ${!filtered && tools ? `<div class="av-field-tools">${tools}</div>` : ""}
        </div>
        ${item ? "" : fieldCharacter(stock, s.pack.handsFree)}
      </div>
    </div>
    ${item ? describe(item, s, options, [item]) : "<div hidden></div>"}
  </div>`;
}

export function inventory(s, view, ui = {}) {
  const shop = view === "shop";
  const hut = s.store || s.here;
  const outside = !hut?.guarded;
  const wait = s.pack.busyS && !s.status?.camp?.cooking ? `<span data-gear-time>${esc(gearTime(s.pack.busyLabel, s.pack.busyS))}</span>` : "";
  const storage = !shop && ui.section !== "reserve" && !ui.kit && !ui.selected;
  const model = storage && s.pack.storage?.find(m => m.id === ui.storage);
  const tabs3d = storage ? storageTabs(s.pack, model?.id) : "";
  if (!shop && !s.here?.guarded)
    return model ? wait + tabs3d + storagePanel(s.pack, model, art) : tabs3d + fieldPack(s, ui, wait);
  const section = shop ? "shop" : ui.section === "reserve" ? "reserve" : "pack";
  // In the single-column shop the first item is not visible until selected.
  const compact = shop && ui.compact;
  const stock = inventoryRows(s, section);
  const list = groups({ ...ui, section }, stock);
  if (shop && ui.category === "food" && !ui.sort && !ui.query)
    list.sort(([a], [b]) => Number(a.kind === "meal") - Number(b.kind === "meal"));
  const selected = ui.selected && list.find(group => group.some(i => i.id === ui.selected && !i.reason));
  const group = selected || (shop && !compact && !ui.selected ? list[0] : null);
  const item = group && (group.find(i => i.id === ui.selected) || group[0]);
  const kitsOpen = section === "pack" && !!ui.kit && !!(s.here?.guarded || s.pack.plans?.length);


  const tabs = { pack: "Équipement", reserve: "Coffre", shop: "Boutique" };
  const nav = s.store ? "" : `<nav aria-label="Matériel">${Object.entries(tabs).map(([key, title]) => {
    return button("section", key === "shop" && outside ? "Catalogue" : title, key, `aria-pressed="${key === section}"`);
  }).join("")}</nav>`;
  const plan = kitsOpen && s.pack.plans?.find(p => p.name === ui.kit.name);
  if (kitsOpen && s.here?.guarded && (ui.kit.updating || !plan))
    return nav + wait + kitEditor(s.pack.items, ui.kit, plan);
  const panel = plan ? kitPanel(s, plan) : item ? describe(item, s, { ...ui, section }, group)
    : shop ? "<div hidden></div>" : character(s);
  if (compact && ui.panelOnly) return panel;
  if (model) return nav + wait + tabs3d + storagePanel(s.pack, model, art);
  const top = nav + wait + tabs3d + loadout(s.pack, s.autonomy?.capacityMl);
  const tiles = list.map(g => tile(g, compact ? null : item?.id, section, ui.sort, s.journey?.drops)).join("");
  const tabletName = "Pastille de purification";
  const sellsTablets = shop && !s.store && s.here?.guarded;
  const tablet = sellsTablets && (!ui.category || ui.category === "water") &&
    fold(tabletName).includes(fold(ui.query).trim());
  const heading = shop ? `<div class="av-shop-name">${outside ? "Achat en refuge uniquement." : esc(hut.name) + (s.store ? " · Achat sur place uniquement" : "")}</div>` : "";
  const showFilters = ui.query || ui.category || (shop ? list.length > 0 || sellsTablets : list.length > 6);
  const doll = section === "pack" && !item && !kitsOpen;
  return top + `<div class="av-workbench" ${section === "pack" && !kitsOpen ? "data-inventory" : ""} ${shop ? "data-shop" : ""} ${doll ? "data-outfit" : ""} ${selected || kitsOpen ? "data-selected" : ""}>
    <div class="av-browse">${heading}${showFilters ? filters({ ...ui, section }, stock, sellsTablets) : ""}
      <div class="av-list" tabindex="0" aria-label="${tabs[section]}">
      ${shop && !ui.query && !ui.category && !ui.sort ? departmentsBar(ui, stock) : ""}
      ${tablet ? button("tablet", tabletName + " · 1 goutte", "", s.journey?.drops >= 1 ? "" : "disabled") : ""}
      ${section === "pack" ? (kitsOpen || ui.query || ui.category ? "" : provisions(s)) + fieldTools(s, kitsOpen) : ""}
      ${tiles ? `<div class="av-grid">${tiles}</div>` : tablet ? "" : empty(s, { ...ui, section })}
      </div>
    </div>
    ${panel}
    </div>`;
}
