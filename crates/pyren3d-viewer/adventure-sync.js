import { cloudEnabled, cloudSession, startCloud, endCloud } from "./adventure-cloud.js";
import { handoffChannel } from "./adventure-handoff.js";
// The engine owns the checkpoint. Never parse and re-serialize it for storage:
// JavaScript would round the 64-bit simulation seeds. The small receipt next
// to it describes the last server acknowledgement, not another save slot.
import { accountId, offlineOwner } from "./access.js";
import { currentClient } from "./auth.js";
import { member, SUPABASE_PUBLISHABLE_KEY, SUPABASE_URL } from "./project.js";

// Only used to recover saves from versions that allowed guest play.
export const visitor = "visitor";
export const saveKey = (owner) => "pyren3d.aventure.v1." + owner;
const local = "Enregistré sur cet appareil";
const synced = "Synchronisé";
const conflict = "Conflit à résoudre";
const invalid = "Sauvegarde illisible ou version incompatible. La copie est conservée.";
const busy = "Aventure est déjà ouverte dans un autre onglet. Ferme-le avant de reprendre.";
const inactive = "La session a changé. Rouvre Aventure.";
const keyOf = (owner, suffix) => saveKey(owner) + "." + suffix;
const random = () => crypto.randomUUID();
const digest = async (text) => {
  const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return Array.from(new Uint8Array(bytes), (x) => x.toString(16).padStart(2, "0")).join("");
};

// Rust writes this fixed header even on a pause with no new steps. Ignore
// just its timestamp for local comparisons. Never round-trip the JSON.
const progress = raw => raw?.replace(
  /^(\{"format":\d+,"rules":\d+,"trip_id":"[\w-]*","saved_s":)[\d.eE+-]+,/, "$1null,",
);

function receipt(raw) {
  if (!raw) return {};
  try {
    const data = JSON.parse(raw);
    if (
      data.version === 1 &&
      Number.isSafeInteger(data.revision) &&
      data.revision >= 0 &&
      (!data.revision || (typeof data.id === "string" && /^[a-f0-9]{64}$/.test(data.hash)))
    )
      return data;
  } catch {}
  throw new Error("Historique de synchronisation illisible. La partie est conservée.");
}

export function summary(raw, date) {
  try {
    const { avatar, stats, runner, journey, saved_s, book, gps, simulation, pending_m } = JSON.parse(raw);
    if (saved_s) date = saved_s * 1000;
    const when = date && new Date(date);
    const at = when && Number.isFinite(when.getTime()) ? when.toLocaleString("fr-FR") : "Date inconnue";
    const m = Math.floor((simulation?.clock_s ?? stats?.time ?? 0) / 60);
    const metres = (x) => Math.round(x).toLocaleString("fr-FR") + " m";
    // Stamps name nearby places. A GPS label only describes the destination.
    const name = id => journey?.stamps?.[id]?.name;
    const nearby = [book?.shelter, ...(book?.inside ?? [])].map(name).find(Boolean);
    const lastHut = name(journey?.last_hut);
    const place = nearby || (gps?.[1] && "Vers " + gps[1]) || (lastHut && "Dernier refuge · " + lastHut) ||
      "Est " + metres(runner.x) + ", nord " + metres(runner.y);
    const height = simulation?.last?.h ?? stats?.history?.at(-1)?.[1] ?? simulation?.origin?.h;
    const distance = simulation?.last ? simulation.last.d + (pending_m ?? 0) : stats?.distance;
    return [
      avatar?.name || "Aventurier",
      at,
      place,
      Number.isFinite(height) && "Altitude " + metres(height),
      Number.isFinite(distance) && (distance / 1000).toLocaleString("fr-FR", { maximumFractionDigits: 2 }) + " km",
      Math.floor(m / 60) + " h " + String(m % 60).padStart(2, "0") + " min",
      (journey?.drops ?? 0) + " gouttes",
    ].filter(Boolean).join(" · ");
  } catch {
    return "Copie illisible";
  }
}

// A fixed owner and bearer for each request. The server independently checks
// the subject. Neither an auth refresh nor a sign-out can redirect an upload.
export async function exchange(owner, fields, signal, auth = currentClient()?.auth, request = fetch) {
  const cloud = cloudSession(owner);
  const compact = !!(fields.p_session && fields.p_write && typeof fields.p_payload === "string");
  if (cloud) {
    const row = await cloud.call("sync", compact ? { ...fields, p_compact: true } : fields, signal);
    return compact ? confirmPayload(row, fields) : row;
  }
  if (cloudEnabled() && fields.p_session) throw new Error(inactive);
  if (!owner || owner === visitor || !auth) throw new Error(inactive);
  const { data, error } = await auth.getSession();
  const session = data?.session;
  if (
    error ||
    session?.user?.id !== owner ||
    !member(session.user) ||
    !session.access_token ||
    signal.aborted
  )
    throw new Error(inactive);
  const send = (method) => request(SUPABASE_URL + "/rest/v1/rpc/" + method, {
    method: "POST",
    cache: "no-store",
    credentials: "omit",
    redirect: "error",
    signal: AbortSignal.any([signal, AbortSignal.timeout(12000)]),
    headers: {
      "Content-Type": "application/json",
      apikey: SUPABASE_PUBLISHABLE_KEY,
      Authorization: "Bearer " + session.access_token,
    },
    body: JSON.stringify({ ...fields, p_owner: owner }),
  });
  let response = await send(compact ? "adventure_save" : "adventure_sync");
  // Only retry a missing RPC. An ambiguous write is reconciled by SaveReplica.
  if (compact && response.status === 404 && (await response.json()).code === "PGRST202")
    response = await send("adventure_sync");
  if (!response.ok) throw new Error("Le serveur n’a pas confirmé la sauvegarde.");
  const row = await response.json();
  if (compact) await confirmPayload(row, fields);
  if (
    signal.aborted ||
    !Number.isSafeInteger(row?.revision) ||
    row.revision < 0 ||
    (row.revision > 0 && (!row.id || !row.write || typeof row.payload !== "string"))
  )
    throw new Error("Réponse de synchronisation incomplète.");
  return row;
}

async function confirmPayload(row, fields) {
  if (row?.payloadSha256 !== undefined) {
    if (row.conflict !== false || row.write !== fields.p_write || row.id !== fields.p_adventure ||
        row.revision !== fields.p_revision + 1 || row.payload !== undefined ||
        row.payloadSha256 !== await digest(fields.p_payload))
      throw new Error("Envoi non confirmé.");
    // Use the bytes sent by this call, even if a newer local save already exists.
    row.payload = fields.p_payload;
  }
  return row;
}

// One instance for the lifetime of the tab's exclusive lock. A lost response
// is reconciled by its write ID and exact digest, even after another local
// checkpoint. Server time and device time are never used to pick a winner.
export class SaveReplica {
  constructor(owner, storage, request, valid = () => true) {
    if (!owner || owner === visitor) throw new Error(inactive);
    this.owner = owner;
    this.key = saveKey(owner);
    this.storage = storage;
    this.request = request;
    this.valid = valid;
    this.receipt = receipt(storage.getItem(keyOf(owner, "receipt")));
  }
  guard() {
    if (!this.valid()) throw new Error(inactive);
  }
  read() {
    this.guard();
    return this.storage.getItem(this.key);
  }
  remember(value) {
    this.guard();
    const meta = { version: 1, revision: 0, ...value };
    this.storage.setItem(keyOf(this.owner, "receipt"), JSON.stringify(meta));
    this.receipt = meta;
  }
  async acknowledge(row, hash, progressHash) {
    const content = progress(row.payload);
    this.remember({
      id: row.id, revision: row.revision, updated: row.updated,
      hash: hash ?? await digest(row.payload),
      progressHash: progressHash ?? await digest(content),
    });
    return progress(this.read()) === content;
  }
  async inspect(snapshot) {
    this.guard();
    const row = snapshot ?? await this.request({});
    const raw = this.read();
    const meta = this.receipt;
    if (!row.revision) return { kind: meta.revision ? "missing" : raw ? "local" : "empty", row };
    if (raw === null) return { kind: "remote", row };
    if (progress(raw) === progress(row.payload)) {
      return { kind: await this.acknowledge(row) ? "same" : "local", row };
    }
    const pending = meta.pending;
    if (
      pending &&
      pending.write === row.write &&
      pending.id === row.id &&
      pending.hash === (await digest(row.payload))
    ) {
      await this.acknowledge(row, pending.hash);
      return { kind: "local", row };
    }
    if (meta.id && meta.id !== row.id) return { kind: "replaced", row };
    if (meta.revision === row.revision && meta.id === row.id) return { kind: "local", row };
    // Only a clean local snapshot can be fast-forwarded, never during play.
    if (row.revision > meta.revision && meta.hash &&
        (meta.progressHash ? meta.progressHash === await digest(progress(raw)) : meta.hash === await digest(raw)))
      return { kind: "remote", row };
    return { kind: "conflict", row };
  }
  async useRemote(row) {
    if (!row.revision || !row.payload) throw new Error(invalid);
    const hash = await digest(row.payload);
    this.guard();
    // An interrupted receipt update is harmless. On the next open inspect()
    // recognizes the identical payload before attempting another write.
    this.storage.setItem(this.key, row.payload);
    await this.acknowledge(row, hash);
  }
  async push(overwrite) {
    const raw = this.read();
    if (!raw) return local;
    const base = overwrite || this.receipt;
    const progressHash = await digest(progress(raw));
    if (!overwrite && !base.pending && base.progressHash === progressHash)
      return this.read() === raw ? synced : local;
    const hash = await digest(raw);
    const previous = this.receipt.pending;
    const id = base.id || previous?.id || random();
    const write =
      previous?.hash === hash && previous?.id === id && previous?.revision === (base.revision || 0)
        ? previous.write
        : random();
    const pending = { id, write, hash, revision: base.revision || 0 };
    this.remember({ ...this.receipt, pending });
    const row = await this.request({
      p_revision: pending.revision,
      p_adventure: id,
      p_write: write,
      p_payload: raw,
      ...(overwrite && cloudSession(this.owner) && { p_action: "resolve" }),
    });
    this.guard();
    if (row.conflict) return conflict;
    if (!row.revision || row.id !== id || row.write !== write || row.payload !== raw)
      throw new Error("Envoi non confirmé.");
    return (await this.acknowledge(row, hash, progressHash)) ? synced : local;
  }
  // Start a new lineage only with the server's acknowledgement. A stale
  // offline device has no implicit path to publish the previous character.
  async replace(raw, base, restoring = false) {
    this.guard();
    const write = random(),
      id = random();
    const row = await this.request({
      p_revision: base.revision || 0,
      p_adventure: id,
      p_write: write,
      p_payload: raw,
      p_replace: !!base.revision,
      ...(restoring && { p_action: "restore" }),
    });
    this.guard();
    if (row.conflict || row.write !== write || row.id !== id || row.payload !== raw)
      throw new Error("Le compte a changé. Rouvre Aventure pour comparer les versions.");
    await this.useRemote(row);
  }
}

// The lock lives as long as the engine, including the final upload. An
// unsupported browser must not silently open a second writable simulator.
export function lockSave(owner, locks = navigator.locks) {
  if (!locks) return Promise.reject(new Error("Le verrou de sauvegarde nécessite un navigateur récent."));
  return new Promise((resolve, reject) => {
    locks
      .request(saveKey(owner), { ifAvailable: true }, (lock) => {
        if (!lock) return reject(new Error(busy));
        return new Promise((release) => resolve(release));
      })
      .catch(reject);
  });
}

function command(action, fields) {
  const reply = JSON.parse(window.pyren3dCourse(JSON.stringify({ action, ...fields })));
  if (reply.error) throw new Error(reply.error);
  return reply;
}
function usable(payload) {
  try {
    command("validate-adventure", { payload });
    return true;
  } catch {
    return false;
  }
}

// All dynamic strings (in particular names and remote data) are text nodes.
function choose(title, lines, actions, signal) {
  if (signal.aborted) return Promise.resolve("");
  const box = document.createElement("dialog");
  box.className = "adventure-sync";
  box.setAttribute("aria-label", title);
  const add = (type, text) => {
    const node = document.createElement(type);
    node.textContent = text;
    box.append(node);
    return node;
  };
  add("h2", title);
  for (const line of lines.filter(Boolean)) add("p", line);
  for (const [value, label, style] of actions) {
    const b = add("button", label);
    b.type = "button";
    if (style) b.className = style;
    b.onclick = () => box.close(value);
  }
  document.body.append(box);
  return new Promise((resolve) => {
    const cancel = () => box.close("");
    signal.addEventListener("abort", cancel, { once: true });
    box.onclose = () => {
      signal.removeEventListener("abort", cancel);
      box.remove();
      resolve(box.returnValue);
    };
    box.showModal();
  });
}

export async function confirmReplacement(character, ask, attaching = false) {
  const reason = attaching ? "Rattacher la partie visiteur" : "Recommencer l’aventure";
  if (
    (await ask(
      reason,
      [
        character,
        "Tu perdras le personnage, les gouttes, le matériel, les aptitudes, les exploits, le passeport et l’historique de cette aventure.",
      ],
      [
        ["", "Annuler"],
        ["next", "Continuer", "danger"],
      ],
    )) !== "next"
  )
    return false;
  return (
    (await ask(
      "Confirmer le remplacement",
      [character, "La sauvegarde du compte rejoindra l’historique limité aux cinq versions précédentes."],
      [
        ["", "Conserver mon personnage"],
        ["replace", "Remplacer le personnage", "danger"],
      ],
    )) === "replace"
  );
}

const retryMessage = "Synchronisation indisponible. Réessaie avant de changer d’appareil.";
let current;

function startCache(callback, signal) {
  if (!navigator.onLine || !navigator.serviceWorker || location.search.startsWith("?aventure=")) return;
  const version = document.querySelector('meta[name="app-version"]')?.content;
  if (!version) return;
  const worker = navigator.serviceWorker;
  worker.addEventListener(
    "message",
    (event) => {
      if (event.data?.type === "adventure-cache" && event.data.version === version)
        callback(event.data.ready);
    },
    { signal },
  );
  worker
    .register("/race-worker.js")
    .then(() => worker.ready)
    .then((registration) => {
      if (!signal.aborted) registration.active?.postMessage({ type: "prepare-adventure", version });
    })
    .catch(() => callback(false));
}

export async function accountHasAdventure(owner) {
  if (!owner || owner !== accountId() || !navigator.onLine) return false;
  const row = await exchange(owner, {}, new AbortController().signal);
  return accountId() === owner && row.revision > 0;
}

export function openAdventureSync() {
  return current?.manage();
}

export function adventureStatus() {
  return current?.status() ?? local;
}

// Party operations must read a confirmed revision and re-read the owner's
// save after an authoritative transfer. No local inventory is rebased here.
export async function partySync() {
  if (!current) throw new Error(inactive);
  return current.reconcile(false);
}
export async function partyChanged() {
  if (!current) throw new Error(inactive);
  return current.reconcile(true);
}

export async function startAdventure(createAvatar, valid = () => true) {
  const owner = document.body.dataset.account;
  const offline = document.body.hasAttribute("data-adventure-only");
  const authorized = () => owner === (offline ? offlineOwner() : accountId());
  if (!owner || owner === visitor || !authorized()) throw new Error(inactive);
  const release = await lockSave(owner);
  const lifetime = new AbortController();
  const { signal } = lifetime;
  const active = () =>
    !signal.aborted && document.body.dataset.account === owner && authorized();
  const remote = !offline;
  const ask = (title, lines, buttons) => choose(title, lines, buttons, signal);
  const key = saveKey(owner);
  let replica,
    joined = false,
    operating = false,
    closing = false,
    ready = location.search.startsWith("?aventure=");
  let timer,
    pending,
    lastAttempt = -Infinity,
    retryAt = 0,
    status = local,
    warning = "",
    unsaved = false;
  function visibleStatus() {
    if (unsaved) return "Sauvegarde impossible · Réessayer";
    if (displaced) return occupied;
    const updated = Date.parse(replica?.receipt.updated);
    if (status !== synced || !Number.isFinite(updated)) return status;
    return "Synchronisé à " + new Date(updated).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  }
  const check = () => {
    if (!active() || (!joined && !valid()) || closing) throw new Error(inactive);
  };
  function update(value, message = "") {
    status = value;
    warning = message;
    if (!active()) return;
    const label = document.getElementById("adventure-status");
    if (label) {
      label.textContent = visibleStatus();
      label.toggleAttribute("data-synced", !unsaved && !displaced && status === synced);
    }
  }
  const token = random();
  let cloud, requestHandoff;
  const sessionKey = keyOf(owner, "session");
  const occupied = "Session active sur un autre appareil";
  const handoffMessage = "Reprendre ici mettra l’autre appareil en pause pour sauvegarder tes derniers pas.";
  let held = false, heartbeat, displaced = false, lastRenewal = -Infinity;

  function transferred() {
    held = false;
    displaced = true;
    if (joined && active() && !closing) {
      update(local, occupied);
      if (!command("hud-now").paused) command("hud-control", { name: "pause" });
    }
  }

  async function sessionRequest(fields) {
    const row = await exchange(owner, { ...fields, p_session: token }, signal);
    if (row.busy) {
      transferred();
      throw new Error(occupied);
    }
    // Supabase extends the lease on every authenticated sync. Cloudflare
    // renews separately so frequent steps don't rewrite the lease row.
    if (!cloud) lastRenewal = performance.now();
    return row;
  }

  // Only yield a live session after the account has accepted the final
  // checkpoint. A write already in flight may contain an earlier position.
  async function handoff(until) {
    if (!active() || !joined || !held || operating || closing || !navigator.onLine || status === conflict)
      return false;
    operating = true;
    clearTimeout(timer);
    timer = undefined;
    try {
      if (!command("hud-now").paused) command("hud-control", { name: "pause" });
      command("save-adventure");
      await pending;
      check();
      await upload();
      check();
      if (!held || unsaved || status !== synced || !command("hud-now").paused || Date.now() >= until)
        return false;
      // The Cloudflare journal releases the lease when it accepts the ack.
      if (!cloud) {
        await sessionRequest({ p_action: "release" });
        transferred();
      }
      return true;
    } finally {
      operating = false;
      if (status === local) schedule(60000);
    }
  }

  async function acquire(interactive) {
    const alreadyAsked = joined && displaced;
    let row;
    try {
      // The Web Lock proves that this browser no longer has a live writer.
      row = await sessionRequest({ p_action: "claim", p_previous: localStorage.getItem(sessionKey) });
    } catch (error) {
      if (error.message !== occupied || !interactive) throw error;
      if (!alreadyAsked && await ask(occupied, [handoffMessage],
        [["", "Annuler"], ["take", "Reprendre ici", "primary"]]) !== "take") return null;
      check();
      const ready = await requestHandoff().catch(() => false);
      check();
      const warning = ready ? null : ask("Derniers pas non confirmés", [
        "Pour les récupérer, ouvre l’autre appareil et choisis « Synchroniser maintenant » dans le carnet.",
        "Si tu continues, tu reprendras la dernière sauvegarde du compte. Les pas non envoyés resteront sur l’autre appareil.",
      ], [["", "Annuler"], ["take", "Reprendre la dernière sauvegarde"]]);
      // One outcome on the requesting device, even if the player now cancels.
      window.dispatchEvent(new CustomEvent("adventure-handoff", { detail: { alert: !ready } }));
      if (warning && (await warning) !== "take") return null;
      check();
      row = await sessionRequest({ p_action: ready ? "claim" : "takeover" });
    }
    check();
    held = true;
    localStorage.setItem(sessionKey, token);
    displaced = false;
    return replica.inspect(row);
  }

  function stop() {
    clearInterval(heartbeat);
    const closingCloud = cloud;
    const finished = held && navigator.onLine && active()
      ? exchange(owner, { p_session: token, p_action: "release" }, new AbortController().signal)
      : Promise.resolve();
    held = false;
    void finished.catch(() => {}).finally(() => {
      if (closingCloud?.session === token) endCloud(owner);
    });
    clearTimeout(timer);
    lifetime.abort();
    if (current?.close === close) current = null;
    release();
  }
  function schedule(delay) {
    if (displaced || unsaved || operating || closing || !active() || !remote || !navigator.onLine || status === conflict)
      return;
    if (timer != null && delay >= 60000) return;
    clearTimeout(timer);
    timer = setTimeout(() => {
      timer = undefined;
      void flush();
    }, delay);
  }
  function saved(e) {
    if (!active()) return;
    unsaved = false;
    try {
      localStorage.setItem(keyOf(owner, "date"), new Date().toISOString());
    } catch {
      /* The engine already committed the checkpoint atomically. */
    }
    update(status === conflict ? conflict : local, displaced ? occupied : "");
    if (e.type === "adventure-checkpoint") return schedule(350);
    // Reuse the engine's 15 s snapshots. Keep the slower cadence for
    // stationary play and large journals, with no second polling loop.
    if (!remote || operating || closing || displaced || !navigator.onLine) return;
    const raw = replica.read();
    const moving = raw && raw.length <= 65536 && JSON.parse(raw).runner?.speed > 0;
    const now = performance.now();
    const delay = moving ? Math.max(350, lastAttempt + 15000 - now) : 60000;
    schedule(Math.max(delay, retryAt - now));
  }
  async function flush() {
    if (pending) await pending;
    if (status !== synced) await upload();
  }
  function upload() {
    if (displaced || unsaved || !remote || !navigator.onLine || !active() || status === conflict) return;
    if (pending) return pending;
    lastAttempt = performance.now();
    retryAt = 0;
    pending = (async () => {
      try {
        // After a timeout, the previous write might already be committed.
        if (!held || replica.receipt.pending) {
          const result = held ? await replica.inspect() : await acquire(false);
          if (result.kind === "same") return update(synced);
          if (result.kind !== "local") return update(conflict);
        }
        update(await replica.push());
      } catch {
        retryAt = performance.now() + 60000;
        update(local, displaced ? occupied : retryMessage);
        schedule(60000);
      } finally {
        pending = null;
      }
    })();
    return pending;
  }
  function close() {
    if (closing) return;
    if (operating) return false;
    if (joined) {
      try {
        command("leave-adventure");
      } catch (error) {
        if (!window.confirm(error.message + "\nQuitter sans enregistrer les derniers pas ?")) return false;
        command("leave-adventure", { discard: true });
      }
    }
    joined = false;
    closing = true;
    delete document.body.dataset.adventure;
    clearTimeout(timer);
    if (!remote || !navigator.onLine || !active()) stop();
    else {
      // If the previous write was still in flight, flush the final snapshot too.
      void flush().finally(stop);
    }
  }
  function localSummary() {
    return summary(replica.read(), localStorage.getItem(keyOf(owner, "date")));
  }
  function join(avatar, created = !!avatar) {
    command("join-adventure", { avatar });
    joined = true;
    window.dispatchEvent(new CustomEvent("adventure-joined", { detail: { created } }));
  }
  function relaunch(created = false) {
    if (!joined) return;
    const paused = command("hud-now").paused;
    document.getElementById("av-dialog")?.close();
    command("leave-adventure", { discard: true });
    joined = false;
    join(undefined, created);
    if (paused && !command("hud-now").paused) command("hud-control", { name: "pause" });
  }

  async function recover(result) {
    const raw = replica.read();
    const row = result?.row;
    const brokenLocal = raw !== null && !usable(raw);
    const brokenRemote = row?.revision && !usable(row.payload);
    if (!brokenLocal && !brokenRemote) return true;
    const restore = brokenLocal && row?.revision && !brokenRemote;
    const choices = [
      ["", "Conserver et quitter"],
      ["download", "Télécharger la copie illisible"],
    ];
    if (restore) choices.push(["restore", "Restaurer la copie du compte", "primary"]);
    const decision = await ask(
      "Récupérer ma partie",
      [
        brokenLocal ? invalid : "La version du compte est incompatible. Les deux copies restent intactes.",
        restore && summary(row.payload, row.updated),
      ],
      choices,
    );
    check();
    if (decision === "download") {
      const link = document.createElement("a");
      link.href = URL.createObjectURL(
        new Blob([brokenLocal ? raw : row.payload], { type: "application/json" }),
      );
      link.download = "aventure-recuperation.json";
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 5000);
    }
    if (decision !== "restore" || !restore) return false;
    // Keep an unreadable checkpoint even after an explicit recovery.
    // If there is no space to preserve it, don't change the active slot.
    localStorage.setItem(keyOf(owner, "recovery." + random()), raw);
    await replica.useRemote(row);
    result.kind = "same";
    return true;
  }
  async function resolve(result, entering) {
    const { row, kind } = result;
    check();
    if (kind === "same") {
      update(synced);
      return true;
    }
    if (kind === "local" || kind === "empty") {
      update(local);
      return true;
    }
    if (kind === "missing")
      throw new Error("La sauvegarde distante est introuvable. La partie locale est conservée.");
    if (!usable(row.payload))
      throw new Error("Version du compte incompatible. Les deux copies sont conservées.");
    if (kind === "remote" && (entering || command("hud-now").paused)) {
      await replica.useRemote(row);
      relaunch();
      update(synced);
      return true;
    }
    update(conflict);
    // A replacement permanently fences the previous generation. Its local
    // copy is left intact until the player explicitly accepts the successor.
    const options = [["remote", "Reprendre la version du compte", "primary"]];
    const allowLocal = kind !== "replaced" && usable(replica.read());
    if (allowLocal) options.push(["local", "Conserver la version de cet appareil"]);
    options.push(["", "Décider plus tard"]);
    const choice = await ask(
      conflict,
      [
        kind === "replaced"
          ? "Ce personnage a été remplacé sur un autre appareil. L’ancienne partie ne peut plus être publiée."
          : "Les progressions sont différentes. L’autre version sera conservée dans les cinq sauvegardes précédentes.",
        "Compte · " + summary(row.payload, row.updated),
        "Cet appareil · " + localSummary(),
      ],
      options,
    );
    check();
    if (!choice) return false;
    if (
      (await ask(
        "Confirmer mon choix",
        [
          choice === "local"
            ? "La copie de cet appareil remplacera celle du compte."
            : "La copie du compte remplacera celle de cet appareil.",
        ],
        [
          ["", "Annuler"],
          ["yes", "Reprendre la version choisie", "primary"],
        ],
      )) !== "yes"
    )
      return false;
    check();
    if (choice === "local" && allowLocal) {
      const status = await replica.push(row);
      if (status !== synced) throw new Error("Le compte a progressé. Compare de nouveau les deux versions.");
    } else {
      if (kind !== "replaced" && usable(replica.read())) {
        await sessionRequest({ p_action: "archive", p_revision: row.revision, p_payload: replica.read() });
      }
      await replica.useRemote(row);
      relaunch();
    }
    update(synced);
    return true;
  }

  async function attach(base) {
    // Don't read a visitor checkpoint while another tab is updating it.
    if (!localStorage.getItem(saveKey(visitor))) return;
    const unlock = await lockSave(visitor).catch(() => null);
    if (!unlock) return;
    try {
      check();
      const raw = localStorage.getItem(saveKey(visitor));
      if (!raw || !usable(raw)) return;
      const declined = keyOf(owner, "declined");
      const hash = await digest(raw);
      if (localStorage.getItem(declined) === hash) return;
      const existing = replica.read();
      const choice = await ask(
        "Partie visiteur sur cet appareil",
        [
          existing && "Compte · " + localSummary(),
          "Visiteur · " + summary(raw, localStorage.getItem(keyOf(visitor, "date"))),
          existing
            ? "La partie visiteur restera sur cet appareil si tu reprends celle du compte."
            : "Rattacher la partie la déplace vers ton compte pour la retrouver sur tes autres appareils.",
        ],
        [
          [
            "account",
            existing ? "Reprendre la partie du compte" : "Commencer séparément",
            existing && "primary",
          ],
          ["attach", "Rattacher la partie visiteur", existing ? "danger" : "primary"],
        ],
      );
      check();
      if (choice !== "attach") {
        if (choice === "account") localStorage.setItem(declined, hash);
        return;
      }
      if (existing && !(await confirmReplacement(localSummary(), ask, true))) return;
      check();
      await replica.replace(raw, base);
      check();
      if (localStorage.getItem(saveKey(visitor)) === raw) {
        localStorage.removeItem(saveKey(visitor));
        localStorage.removeItem(keyOf(visitor, "date"));
      }
      localStorage.removeItem(declined);
      update(synced);
    } finally {
      unlock();
    }
  }

  async function history() {
    const base = replica.receipt;
    let index = 0;
    while (true) {
      const row = await sessionRequest({ p_action: "history", p_index: index });
      check();
      const actions = [];
      const currentPack = JSON.parse(replica.read())?.pack;
      const validSave = row.payload && usable(row.payload);
      const previousPack = validSave ? JSON.parse(row.payload)?.pack : null;
      const blocked = currentPack?.loan || previousPack?.loan ||
        (currentPack?.transfer_seq ?? 0) !== (previousPack?.transfer_seq ?? 0);
      if (validSave && !blocked)
        actions.push(["restore", "Restaurer cette sauvegarde", "primary"]);
      if (row.payload && index < 4) actions.push(["older", "Plus ancienne"]);
      if (index) actions.push(["newer", "Plus récente"]);
      actions.push(["", "Fermer"]);
      const choice = await ask("Historique des sauvegardes",
        [row.payload ? summary(row.payload, row.updated) : "Aucune sauvegarde plus ancienne.",
          row.payload && blocked && "Restauration indisponible en raison d’un prêt ou d’un transfert de matériel."],
        actions);
      check();
      if (!choice) return;
      if (choice === "restore") {
        if (await ask("Restaurer cette aventure ?", [
          summary(row.payload, row.updated),
          "Ta partie actuelle rejoindra l’historique. Les autres appareils devront reprendre la version restaurée.",
        ], [["", "Annuler"], ["yes", "Restaurer", "primary"]]) !== "yes") return;
        check();
        await replica.replace(row.payload, base, true);
        check();
        relaunch();
        update(synced);
        return;
      }
      index += choice === "older" ? 1 : -1;
    }
  }

  async function manage() {
    if (!joined || operating || closing || !active()) return;
    operating = true;
    clearTimeout(timer);
    timer = undefined;
    try {
      if (!command("hud-now").paused) command("hud-control", { name: "pause" });
      await pending;
      check();
      const actions = [];
      if (unsaved) actions.push(["retry", "Réessayer la sauvegarde", "primary"]);
      if (remote && navigator.onLine)
        actions.push([
          "sync",
          displaced ? "Reprendre ici" : status === conflict ? "Comparer les versions" : "Synchroniser maintenant",
          "primary",
        ]);
      if (offline && navigator.onLine) actions.push(["online", "Revenir en ligne", "primary"]);
      if (held && navigator.onLine && status !== conflict && !unsaved) {
        actions.push(["history", "Historique des sauvegardes"]);
        actions.push(["restart", "Recommencer l’aventure", "danger"]);
      }
      actions.push(["", "Fermer"]);
      const selected = await ask(
        "Mon aventure",
        [
          localSummary(),
          visibleStatus(),
          unsaved && "Progression récente en mémoire seulement. Garde cet onglet ouvert.",
          displaced ? handoffMessage : warning,
          (offline || !navigator.onLine) && "Hors connexion. Seule la copie locale est disponible.",
          ready
            ? "Terrain de base disponible hors ligne."
            : "La réouverture hors ligne nécessite encore une connexion pour charger le terrain.",
        ],
        actions,
      );
      check();
      if (!selected) return;
      command("save-adventure");
      if (selected === "online") {
        location.replace("/#aventure");
        return;
      }
      if (selected === "sync" || selected === "history") {
        const result = held ? await replica.inspect() : await acquire(true);
        if (!result || !(await resolve(result, false))) return;
        if (result.kind === "local") update(await replica.push());
        if (selected === "history" && status === synced) await history();
        return;
      }
      if (selected === "restart") {
        if (!(await confirmReplacement(localSummary(), ask))) return;
        check();
        const avatar = await createAvatar(signal);
        if (!avatar) return;
        check();
        const { payload } = command("new-adventure", { avatar });
        if (!usable(payload)) throw new Error(invalid);
        // Only replace the lineage whose revision was known *before* the
        // confirmations. A newer checkpoint on a second device wins the CAS.
        await replica.replace(payload, replica.receipt);
        check();
        relaunch(true);
      }
    } catch (error) {
      if (active()) await ask("Action interrompue", [error.message || retryMessage], [["", "Fermer"]]);
    } finally {
      operating = false;
      if (status === local) schedule(350);
    }
  }

  async function reconcile(after) {
    if (!remote || !held || !navigator.onLine || operating || !joined || closing || !active())
      throw new Error(retryMessage);
    if (!after && status === conflict) throw new Error(conflict);
    operating = true;
    clearTimeout(timer);
    timer = undefined;
    try {
      await pending;
      check();
      if (!after) {
        if (!command("hud-now").paused) command("hud-control", { name: "pause" });
        command("save-adventure");
        await upload();
        if (status !== synced) throw new Error(status);
      }
      const { kind, row } = await replica.inspect();
      check();
      if (after && kind === "remote" && usable(row.payload)) {
        await replica.useRemote(row);
        relaunch();
      } else if (kind !== "same") {
        update(conflict);
        throw new Error(conflict);
      }
      return row;
    } finally {
      operating = false;
      if (status === local) schedule(350);
    }
  }

  try {
    check();
    if (remote && (navigator.onLine || cloudSession(owner))) cloud = await startCloud(owner, token, currentClient()?.auth);
    check();
    replica = new SaveReplica(owner, localStorage, sessionRequest, active);
    if (cloud) {
      cloud.onHandoff = handoff;
      cloud.onTransferred = transferred;
      requestHandoff = async () => (await cloud.call("handoff", {}, signal)).ready;
    } else if (remote && !cloudEnabled()) {
      requestHandoff = handoffChannel(currentClient(), owner, signal, handoff);
    }
    window.addEventListener("adventure-locked", stop, { signal });
    // Back can be pressed before the router has received a session to close.
    window.addEventListener("hashchange", () => {
      if (!joined && !valid()) lifetime.abort();
    }, { signal });
    let result;
    while (remote && navigator.onLine) {
      try {
        result = await acquire(true);
        if (!result) return null;
        break;
      } catch (error) {
        if (displaced) throw error;
        check();
        if (replica.read() !== null) {
          update(local, retryMessage);
          break;
        }
        // Never create a new account save while its remote slot is unknown.
        const choice = await ask(
          "Sauvegarde du compte indisponible",
          [],
          [["retry", "Réessayer", "primary"], ["", "Retour à l’accueil"]],
        );
        check();
        if (choice === "retry") continue;
        return null;
      }
    }
    if (!(await recover(result))) return null;
    if (result) {
      if (!(await resolve(result, true))) return null;
      if (result.kind === "local") {
        try {
          const state = await replica.push();
          if (state === conflict) throw new Error(conflict);
          update(state);
        } catch (error) {
          if (displaced || error.message === conflict) throw error;
          update(local, retryMessage);
        }
      }
      if (!replica.receipt.pending) await attach(replica.receipt);
    }
    check();
    const raw = replica.read();
    if ((offline || !navigator.onLine) && !raw)
      throw new Error("Aucune copie locale. Reconnecte-toi pour retrouver ta partie.");
    const avatar = raw === null ? await createAvatar(signal) : null;
    if (raw === null && !avatar) return null;
    check();
    window.addEventListener(
      "adventure-unsaved",
      () => {
        unsaved = true;
        clearTimeout(timer);
        timer = undefined;
        update(status, warning);
      },
      { signal },
    );
    window.addEventListener("adventure-saved", saved, { signal });
    window.addEventListener("adventure-checkpoint", saved, { signal });
    window.addEventListener(
      "online",
      () => {
        if (!offline) return schedule(350);
        if (!active() || operating || closing) return;
        try {
          command("save-adventure");
          location.replace("/#aventure");
        } catch (error) {
          update(local, error.message);
        }
      },
      { signal },
    );
    join(avatar);
    // A player can open Records before the first delayed autosave. Register
    // the avatar immediately so the initial verified read sees its owner.
    if (cloud && held && (avatar || !JSON.parse(raw)?.avatar?.id)) {
      try {
        command("save-adventure");
        cloud.registration = upload();
      } catch {
        update(local, retryMessage);
      }
    }
    document.body.dataset.adventure = "";
    if (remote) {
      window.addEventListener("visibilitychange", () => {
        if (document.hidden && !operating && !closing && active() && !displaced) {
          try {
            command("save-adventure");
            void flush();
          } catch {
            update(local, retryMessage);
          }
        }
      }, { signal });
      const renew = async () => {
        if (!active() || closing || !held || !navigator.onLine || operating || pending) return;
        try {
          await sessionRequest({ p_action: "renew" });
        } catch {
          if (active() && !displaced) update(local, retryMessage);
        }
      };
      heartbeat = setInterval(() => {
        if (performance.now() - lastRenewal >= 25000) void renew();
      }, 30000);
      window.addEventListener("focus", renew, { signal });
    }
    current = { close, manage, reconcile, status: visibleStatus };
    update(status, warning);
    startCache((value) => {
      ready = value;
    }, signal);
    if (remote)
      import("./adventure-presence.js")
        .then(({ connectPeople }) => {
          if (active() && !closing)
            connectPeople(
              owner,
              signal,
              () => held && active() && !closing && status !== conflict && replica.receipt.revision > 0,
            );
        })
        .catch(() => {
          /* Keep the solo game available. */
        });
    return current;
  } finally {
    if (!joined) stop();
  }
}
