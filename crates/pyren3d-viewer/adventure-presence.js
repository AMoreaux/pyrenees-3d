import { cloudSession, cloudEnabled } from "./adventure-cloud.js";
// Player positions are advisory. Transfers, party membership and summit
// credit never depend on the displayed position or an invitation packet.
import { accountId } from "./access.js";
import { currentClient } from "./auth.js";
import { MassifRelay } from "./adventure-relay.js";
import { member } from "./project.js";

export const gestures = Object.freeze({
  hello: ["Salut !", "Hi!"],
  nice: ["Bien joué !", "Well done!"],
  thanks: ["Merci !", "Thanks!"],
  rope: ["On s’encorde ?", "Rope up?"],
  wait: ["Attends-moi", "Wait for me"],
  follow: ["Suis-moi", "Follow me"],
  slow: ["Ralentis", "Slow down"],
  pause: ["Faisons une pause", "Take a break"],
  lead: ["Je prends la tête ?", "Can I lead?"],
  back: ["Faisons demi-tour", "Turn back"],
  danger: ["Attention, danger !", "Danger!"],
  water: ["J’ai besoin d’eau", "I need water"],
  food: ["Je n’ai plus de nourriture", "Out of food"],
  tired: ["Je suis épuisé", "I’m exhausted"],
  help: ["J’ai besoin d’aide", "I need help"],
});
export const translate = (key, locale) =>
  typeof key === "string" && Object.hasOwn(gestures, key)
    ? gestures[key][locale?.toLowerCase().startsWith("en") ? 1 : 0]
    : null;
const uid = (id) => typeof id === "string" && /^[a-z0-9-]{1,80}$/i.test(id);
const text = (value, limit) =>
  typeof value === "string" &&
  !!value &&
  Array.from(value).length <= limit &&
  !/[\x00-\x1f\u202a-\u202e]/.test(value);
const finite = (n) => Number.isFinite(n) && Math.abs(n) < 100000;
const distance = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
// Proximity unlocks ground interactions, including invitations. Flying
// overhead must never qualify, even at the exact same map coordinates.
const near = (a, b) => !a.wing && !b.wing && a.room === b.room && distance(a, b) < 30;
const signal = (event, detail) => window.dispatchEvent(new CustomEvent(event, { detail }));
const sample = (event, fields) => {
  const result = JSON.parse(
    window.pyren3dCourse(JSON.stringify({ action: "adventure", op: "presence", event, ...fields })),
  );
  if (result.error) throw Error(result.error);
  return result;
};

function publicLook(look) {
  if (
    !Array.isArray(look?.style) ||
    look.style.length !== 7 ||
    !look.style.every((x) => Number.isInteger(x) && x >= 0 && x <= 5) ||
    !Array.isArray(look.models) ||
    look.models.length !== 14 ||
    !look.models.every((id) => id === "" || uid(id))
  )
    return;
  return {
    style: look.style,
    models: look.models,
    shorts: uid(look.shorts) ? look.shorts : "",
    harness: !!look.harness,
    light: +look.light || 0,
    top: typeof look.top === "string" ? look.top.slice(0, 30) : null,
    zoom: +look.zoom || 0,
  };
}

// Visual codes only, in the same order as the Rust storage animation.
// serial, verb, prop, hand, from, to, slot, stow, total, grip, phase, paused, second prop
const handlingMax = [65535, 13, 31, 2, 18, 18, 18, 1, 600, 12, 1000, 1, 5];
const SERIAL = 0, TOTAL = 8, PAUSED = 11;
function publicHandling(values) {
  if (!Array.isArray(values) || ![13, 14].includes(values.length)) return;
  const pose = handlingMax.map((_, i) => values[i]);
  if (!pose.every((n, i) => Number.isInteger(n) && n >= 0 && n <= handlingMax[i])) return;
  const total = pose[TOTAL], grip = pose[9];
  if (!pose[1] || (total === 0 ? grip !== 0 : ![4, 5, 7, 9, 12].includes(grip) || total < 2 * grip + 4)) return;
  // Optional start/end postures of the current access. No future commands.
  if (values.length === 14) {
    const edges = values[13];
    if (!total || !Number.isInteger(edges) || edges < 1 || edges > 8) return;
    pose.push(edges);
  }
  return pose;
}

function publicPosition(me, profile) {
  const look = publicLook(me?.look);
  if (!look || !uid(me.id) || !text(me.name, 24) || ![me.x, me.y, me.heading].every(finite)) return;
  const point = {
    id: me.id,
    name: me.name,
    x: +me.x.toFixed(2),
    y: +me.y.toFixed(2),
    heading: Math.round(me.heading),
    look,
  };
  if (me.wing !== undefined) {
    // Whitelist only the visible pose. Reject the whole sample if it
    // cannot be drawn, so a bad altitude never creates a walker below.
    const w = me.wing;
    if (!w || me.room !== undefined || !finite(w.altitude) || w.altitude < 0 || w.altitude > 10000 ||
        !finite(w.bank) || Math.abs(w.bank) > 90 || !finite(w.collapse) || Math.abs(w.collapse) > 1 ||
        ![w.inflation, w.seated, w.brake].every(n => Number.isFinite(n) && n >= 0 && n <= 1) ||
        typeof w.reserve !== "boolean" || typeof w.stalled !== "boolean") return;
    const round = n => +n.toFixed(2);
    point.wing = {
      altitude: round(w.altitude), bank: round(w.bank), inflation: round(w.inflation),
      seated: round(w.seated), brake: round(w.brake), collapse: round(w.collapse),
      stalled: w.stalled, reserve: w.reserve,
    };
  } else if (typeof me.room === "string" && /^refuge:(way|node)\/\d{1,16}$/.test(me.room)) point.room = me.room;
  else if (me.room === undefined && me.handling !== undefined) {
    const pose = publicHandling(me.handling);
    if (pose) point.handling = pose;
  }
  const stats = me.profile;
  if (
    profile &&
    Number.isInteger(stats?.rank) &&
    stats.rank >= 1 &&
    stats.rank <= 5 &&
    Number.isInteger(stats.summits) &&
    stats.summits >= 0
  ) {
    point.profile = { rank: stats.rank, summits: stats.summits };
    if (typeof stats.title === "string" && /^(Novice|Explorateur|Aventurier|Confirmé|Vétéran|Légende|Promeneur|Randonneur|Trailer|Montagnard|Alpiniste|Expert|Élite|Guide du Hérisson)$/.test(stats.title))
      point.profile.title = stats.title;
  }
  return point;
}

export class Massif {
  constructor(id, seat, muted = new Set()) {
    this.id = id;
    this.seat = seat;
    this.muted = muted;
    this.members = new Map();
    this.peers = new Map();
    this.agreed = new Map();
    this.latest = new Map();
    this.throttle = new Map();
    this.reported = new Set();
    this.sequence = 0;
    this.sent = 0;
    this.received = 0;
    this.subscribers = 0;
    this.next = 0;
  }
  roster(state) {
    // Count subscriptions, not just distinct names. A replacement socket
    // can overlap the old one during reconnect, so keep a spare listener.
    const all = Object.values(state).flat();
    this.subscribers = all.length;
    const valid = all.filter(
      (x) => uid(x?.id) && uid(x.epoch) && Number.isInteger(x.seat) && x.seat >= 0 && x.seat < 10,
    );
    const members = new Map(valid.map((x) => [x.id, x.epoch]));
    if (members.get(this.id) !== this.members.get(this.id)) this.pendingQuick = null;
    if (members.size !== this.members.size || [...members].some(([id, epoch]) => this.members.get(id) !== epoch)) {
      this.previous = null;
      this.announcement = null;
    }
    for (const [id, epoch] of this.members)
      if (members.get(id) !== epoch) {
        this.peers.delete(id);
        this.agreed.delete(id);
        this.latest.delete(id);
      }
    this.members = members;
  }
  packet(kind, values) {
    return { v: 1, kind, from: this.id, epoch: this.members.get(this.id), seq: ++this.sequence, ...values };
  }
  move(me, now, profile = false) {
    const point = publicPosition(me, profile);
    if (!point || point.id !== this.id) {
      this.pendingQuick = null;
      return;
    }
    // A sip can finish between two walking slots. Queue just the first
    // phase of the newest short action. Long or paused poses are state.
    const pose = point.handling;
    const quick = pose?.[TOTAL] === 0 && !pose[PAUSED];
    if (quick) {
      const previous = this.me?.handling;
      if (previous?.[SERIAL] !== pose[SERIAL] || previous[PAUSED]) this.pendingQuick = { pose, at: now };
    } else if (me.handling !== undefined || me.room !== undefined || point.wing) {
      // An explicit null from the engine cancels a queued action on e.g. entering water.
      this.pendingQuick = null;
    }
    const launching = !this.me?.wing && point.wing;
    this.me = point;
    // A visible gesture shares the flight budget only while someone
    // nearby can see it. At ten seats keep the ordinary walking cadence.
    const handling = (this.pendingQuick || (pose && !pose[PAUSED])) &&
      [...this.peers.values()].some(p => !this.muted.has(p.id) && near(point, p));
    const period = Math.max(
      point.wing || handling ? Math.min(2000, Math.max(500, 200 * this.subscribers)) : 2000,
      Math.ceil((1000 * 10 * (1 + this.subscribers)) / 80),
    );
    if (launching || handling) this.next = Math.min(this.next, now + period);
    if (now < this.next || !this.members.has(this.id)) return;
    const offset = (period * this.seat) / 10;
    if (!this.next) {
      this.next = Math.ceil((now - offset) / period) * period + offset;
      if (now < this.next) return;
    }
    this.next = (Math.floor((now - offset) / period) + 1) * period + offset;
    const sees = [...this.peers.values()]
      .filter((p) => !this.muted.has(p.id) && near(point, p))
      .map((p) => p.id)
      .sort();
    // Keep one-shot cues out of the idle snapshot to avoid a clearing
    // packet. A pause needs a fresh sequence before the remote timeout.
    const pending = this.pendingQuick;
    this.pendingQuick = null;
    const position = quick || pending ? { ...point } : point;
    if (quick) delete position.handling;
    const snapshot = JSON.stringify([position, sees]);
    if (pending && now - pending.at <= period + 500)
      position.handling = pending.pose;
    else if (snapshot === this.previous && !pose?.[PAUSED] && (!point.wing || now - this.lastMove < 4000)) return;
    this.previous = snapshot;
    this.lastMove = now;
    this.sent++;
    return this.packet("move", { point: position, sees });
  }
  expirePilots(now) {
    let changed = false;
    for (const [id, peer] of this.peers) {
      if (!peer.wing || now - peer.at < 12000) continue;
      this.peers.delete(id);
      this.agreed.delete(id);
      changed = true;
    }
    return changed;
  }
  post(listing) {
    if (!this.me || !this.members.has(this.id) || listing === this.announcement) return;
    const changed = !!(this.announcement || listing);
    this.announcement = listing;
    if (changed) return this.packet("board", { listing });
  }
  receive(message, now) {
    const from = message?.from;
    if (
      message?.v !== 1 ||
      from === this.id ||
      !this.members.has(from) ||
      this.members.get(from) !== message.epoch ||
      this.muted.has(from) ||
      !Number.isSafeInteger(message.seq) ||
      message.seq <= (this.latest.get(from) || 0)
    )
      return;
    const peer = this.peers.get(from);
    if (message.kind === "move") {
      const point = publicPosition(message.point, true);
      if (point?.id !== from || !Array.isArray(message.sees) || message.sees.length > 9) return;
      const speed = peer ? Math.min(20, (distance(peer, point) * 1000) / Math.max(1, now - peer.at)) : 0;
      if (point.handling) point.handlingSeq = message.seq;
      this.peers.set(from, {
        ...point,
        speed,
        at: now,
        reciprocal: message.sees.includes(this.id),
        listing: peer?.listing,
      });
      this.latest.set(from, message.seq);
      this.received++;
      return;
    }
    if (message.kind === "board" && peer) {
      const posting = message.listing;
      const at = posting?.at ?? (typeof posting?.departure === "string" ? scheduledDeparture(posting.departure) : NaN);
      const wall = Date.now();
      peer.listing =
        text(posting?.destination, 120) &&
        text(posting?.place, 120) &&
        typeof posting.departure === "string" && Object.hasOwn(departures, posting.departure) &&
        [1, 2, 3].includes(posting.spaces) && activeListing({ at }, wall)
          ? {
              destination: posting.destination,
              place: posting.place,
              departure: posting.departure, at,
              spaces: posting.spaces,
            }
          : null;
      this.latest.set(from, message.seq);
      return;
    }
    if (
      !this.me ||
      !peer ||
      !near(this.me, peer) ||
      !Array.isArray(message.to) ||
      !message.to.includes(this.id) ||
      message.to.length > 9 ||
      now < (this.throttle.get(from) || 0)
    )
      return;
    let action;
    if (
      message.kind === "gesture" &&
      typeof message.gesture === "string" &&
      Object.hasOwn(gestures, message.gesture)
    )
      action = { kind: "gesture", id: from, gesture: message.gesture };
    if (message.kind === "invite" && uid(message.nonce))
      action = { kind: "invite", id: from, nonce: message.nonce };
    if (message.kind === "site" && text(message.site, 120)) action = { kind: "site", id: from, site: message.site };
    if (action) {
      this.throttle.set(from, now + 1600);
      this.latest.set(from, message.seq);
      return action;
    }
  }
  meetings(now) {
    const found = [];
    for (const peer of this.peers.values()) {
      if (!peer.reciprocal || this.muted.has(peer.id) || !this.me || !near(this.me, peer)) {
        this.agreed.delete(peer.id);
        continue;
      }
      if (!this.agreed.has(peer.id)) this.agreed.set(peer.id, now);
      if (!this.reported.has(peer.id) && now - this.agreed.get(peer.id) >= 10000) {
        this.reported.add(peer.id);
        found.push(peer.id);
      }
    }
    return found;
  }
}

let current;
// Render only the public outfit already shared on the massif channel.
export function guests(world, room) {
  if (!world?.me || !room) return [];
  return [...world.peers.values()]
    .filter(p => !world.muted.has(p.id) && p.room === room && near(world.me, p))
    .map(({ id, name, look, profile }) => ({ id, name, look, ...(profile?.title ? { title: profile.title } : {}) }));
}

export const roomGuests = room => guests(current?.world, room);

// Keep the socket out of public presence events.
export function partyRelay() {
  return current?.relay;
}
export function people() {
  const state = current,
    world = state?.world;
  const peers = world?.me
    ? [...world.peers.values()]
        .filter((p) => !world.muted.has(p.id))
        .map((p) => {
          const point = (!p.wing && state.party.has(p.id) && state.relay?.position(p.id)) || p;
          return {
            id: p.id,
            name: p.name,
            x: point.x,
            y: point.y,
            heading: p.heading,
            speed: p.speed,
            distance: distance(world.me, point),
            nearby: near(world.me, p),
            outdoors: !world.me.room && !p.room,
            altitude: p.wing?.altitude,
          };
        })
    : [];
  return { self: state?.id, session: state?.session, online: !!state?.online, flying: !!world?.me?.wing, peers };
}
export function setParty(ids) {
  if (current) current.party = new Set(ids.filter(uid).slice(0, 4));
}
export function sendInvite(id, nonce) {
  if (uid(id) && uid(nonce)) return current?.send("invite", [id], { nonce });
  return false;
}
const storageKey = (owner) => "pyren3d.aventure.visibility." + owner;
const visual = "http://www.w3.org/2000/svg";
function element(tag, parent, attrs = {}) {
  const html = document.createElementNS(visual, tag);
  for (const [k, v] of Object.entries(attrs)) html.setAttribute(k, v);
  parent.append(html);
  return html;
}

function overlay() {
  const svg = element("svg", document.body, { id: "av-people", "aria-hidden": true });
  element("path", svg, { id: "av-rope" });
  element("path", svg, { id: "av-leader", d: "M-7 -4L0 3L7 -4", transform: "translate(-999 -999)" });
  return svg;
}

function notify(message, action) {
  document.getElementById("av-message")?.remove();
  const toast = document.createElement(action ? "button" : "div");
  toast.id = "av-message";
  toast.setAttribute("role", action ? "button" : "status");
  toast.textContent = message;
  if (action)
    toast.onclick = () => {
      toast.remove();
      action();
    };
  document.body.append(toast);
  setTimeout(() => toast.remove(), action ? 12000 : 3800);
}

function showMessage(state, from, gesture) {
  const peer = state.world?.peers.get(from);
  const label = translate(gesture, navigator.language);
  if (!peer || state.muted.has(from) || !label) return;
  notify(peer.name + " · " + label);
}

export function connectPeople(owner, lifetime, eligible) {
  const cloud = cloudSession(owner);
  if (cloudEnabled() && !cloud) return;
  if (lifetime.aborted || owner !== accountId() || (!cloud && !currentClient())) return;
  const state = {
    owner,
    session: crypto.randomUUID(),
    party: new Set(),
    members: [],
    muted: new Set(),
    visible: false,
    profile: false,
    online: false,
    listing: null,
    reason: "Connexion en cours…",
  };
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey(owner)));
    state.visible = saved?.visible ?? localStorage.getItem("pyrenees3d.multijoueur.invisible") !== "1";
    state.profile = !!saved?.profile;
    state.muted = new Set((saved?.muted || []).filter(uid).slice(0, 100));
  } catch {}
  current = state;
  const client = currentClient(),
    svg = overlay();
  let channel = null,
    renew = 0,
    validUntil = 0,
    joining = false,
    next = 0,
    throttle = 0,
    last = "";
  const valid = () => !lifetime.aborted && current === state && owner === accountId();
  const wanted = () => valid() && state.visible && navigator.onLine && !document.hidden && eligible();
  function store() {
    try {
      localStorage.setItem(
        storageKey(owner),
        JSON.stringify({ visible: state.visible, profile: state.profile, muted: [...state.muted] }),
      );
    } catch {}
  }
  let legacy = false, relayFailures = 0;
  async function rpc(leave) {
    const args = {
      p_owner: owner,
      p_avatar: state.id,
      p_session: state.session,
      p_leave: leave,
    };
    if (cloud) return cloud.rpc("seat", args, lifetime);
    if (!legacy && !leave) {
      const result = await client.rpc("adventure_massif", args);
      // A cached viewer may run against a database predating this migration.
      if (result.error?.code !== "PGRST202") return result;
      legacy = true;
    }
    return client.rpc("adventure_seat", args);
  }
  function render() {
    state.updateDialog?.();
    const world = state.world;
    const now = performance.now();
    const peers = world
      ? [...world.peers.values()]
          .filter((p) => !p.room && !state.muted.has(p.id))
          .map((p) => {
            const member = state.members.find((m) => m.id === p.id && !m.absent);
            const privatePosition = !p.wing && member && (state.relay?.position(p.id) ?? member);
            const xy =
              privatePosition && finite(privatePosition.x) && finite(privatePosition.y)
                ? [privatePosition.x, privatePosition.y]
                : [p.x, p.y];
            // A party update can refresh a cached walker after the pose expired.
            const handling = now - p.at < 6000 ? p.handling : undefined;
            return {
              id: p.id,
              name: p.name,
              x: xy[0],
              y: xy[1],
              heading: p.heading,
              look: p.look,
              partner: !p.wing && state.party.has(p.id),
              wing: p.wing,
              handling,
              handlingSeq: handling && p.handlingSeq,
            };
          })
      : [];
    const record = { peers, line: state.line || [], leader: state.leader || "" };
    const signature = JSON.stringify(record);
    if (signature === last) return;
    last = signature;
    for (const node of svg.querySelectorAll("text"))
      if (!peers.some((p) => node.id === "av-tag-" + p.id)) node.remove();
    for (const peer of peers) {
      const label =
        document.getElementById("av-tag-" + peer.id) ||
        element("text", svg, { id: "av-tag-" + peer.id, transform: "translate(-999 -999)" });
      const name = peer.wing ? peer.name + " · " + Math.round(peer.wing.altitude) + " m" : peer.name;
      if (label.textContent !== name) label.textContent = name;
    }
    try {
      sample("move", record);
    } catch {
      /* The engine may have just detached. */
    }
    signal("adventure-people", people());
  }
  function disconnect(reason, leave = true) {
    const previous = channel;
    channel = null;
    const online = state.online;
    state.online = false;
    state.reason = reason;
    state.world = null;
    renew = validUntil = 0;
    state.line = state.members = [];
    state.leader = "";
    if (online) signal("adventure-online", { online: false });
    if (previous) {
      if (state.relay) {
        state.relay.close();
        state.relay = null;
      } else client.removeChannel(previous).catch(() => {});
      if (leave && navigator.onLine && owner === accountId()) Promise.resolve(rpc(true)).catch(() => {});
    }
    render();
  }
  function retry(reason) {
    // A Worker quota outage must not turn into a loop of seat renewals.
    const delay = Math.min(60000, 5000 * 2 ** relayFailures);
    next = performance.now() + delay + Math.random() * 2000;
    disconnect(reason, false);
  }
  function broadcast(packet) {
    const target = channel;
    if (!target || !state.online || !wanted()) return false;
    if (state.relay) return state.relay.broadcast(packet);
    target
      .send({ type: "broadcast", event: "adventure", payload: packet })
      .then((reply) => {
        if (target === channel && reply !== "ok") retry("Reconnexion au massif…");
      })
      .catch(() => {
        if (target === channel) retry("Reconnexion au massif…");
      });
    return true;
  }
  state.send = (kind, ids, values) => {
    const to = people()
      .peers.filter((p) => p.nearby && ids.includes(p.id))
      .map((p) => p.id);
    if (!to.length || !state.online || performance.now() < throttle) return false;
    throttle = performance.now() + 1800;
    return broadcast(state.world.packet(kind, { to, ...values }));
  };
  state.store = store;
  state.render = render;
  state.toggle = () => {
    state.visible = !state.visible;
    if (!state.visible) disconnect("Tu es invisible.");
    else state.reason = "Connexion en cours…";
    next = 0;
    store();
  };
  state.canRetry = () => !joining && !channel && wanted();
  state.reconnect = () => {
    if (!state.canRetry()) return;
    next = 0;
    tick();
  };
  function subscribe(id, seat, admission) {
    const world = (state.world = new Massif(id, seat, state.muted));
    const check = () => active === channel && wanted();
    function connected() {
      if (state.online) return;
      relayFailures = 0;
      state.online = true;
      state.reason = "";
      signal("adventure-online", { online: true });
      state.updateDialog?.();
    }
    function receive(payload) {
      if (!check()) return;
      const action = world.receive(payload, performance.now());
      if (action?.kind === "invite") signal("adventure-invite", { id: action.id, nonce: action.nonce });
      if (action?.kind === "gesture") showMessage(state, action.id, action.gesture);
      if (action?.kind === "site") {
        try {
          const { name } = sample("site", { id: action.site });
          notify(world.peers.get(action.id).name + " · Découvrir « " + name + " » ?", () => {
            if (check() && people().peers.some(p => p.id === action.id && p.nearby))
              sample("site", { id: action.site, accept: true });
          });
        } catch {}
      }
      render();
    }
    let active;
    if (admission?.endpoint) {
      active = channel = state.relay = new MassifRelay(admission, {
        roster(members) {
          if (!check()) return;
          world.roster(members);
          if (!world.members.has(id)) return retry("Reconnexion au massif…");
          connected();
          render();
        },
        receive,
        render() { if (check()) render(); },
        failed() {
          if (!check()) return;
          retry("Relais indisponible. Reconnexion au massif…");
          relayFailures = Math.min(4, relayFailures + 1);
        },
      });
      return;
    }
    const epoch = crypto.randomUUID();
    active = channel = client.channel("aventure-maladeta", {
      config: { private: true, broadcast: { self: false, ack: false }, presence: { key: id } },
    });
    active.on("presence", { event: "sync" }, () => {
      if (!check()) return;
      world.roster(active.presenceState());
      render();
    });
    active.on("broadcast", { event: "adventure" }, ({ payload }) => receive(payload));

    active.subscribe(async (status) => {
      if (!check()) return;
      if (status === "SUBSCRIBED") {
        try {
          const reply = await active.track({ id, seat, epoch });
          if (!check()) return;
          if (reply !== "ok") throw Error("presence");
          connected();
        } catch {
          if (check()) retry("Reconnexion au massif…");
        }
      } else if (["CHANNEL_ERROR", "TIMED_OUT", "CLOSED"].includes(status)) retry("Reconnexion au massif…");
    });
  }
  async function admit(now) {
    joining = true;
    if (!channel) {
      if (state.reason === offline) state.reason = "Connexion en cours…";
      state.updateDialog?.();
    }
    const id = state.id;
    try {
      const data = cloud ? null : (await client.auth.getSession()).data;
      if (!wanted() || (!cloud && (data?.session?.user?.id !== owner || !member(data.session.user)))) throw Error("session");
      const { data: admission, error } = await rpc(false);
      const seat = admission?.seat ?? admission;
      if (!wanted() || state.id !== id) return;
      if (error || !Number.isInteger(seat)) throw Error("seat");
      if (seat < 0) {
        // A refusal alone doesn't tell us whether this account already holds a seat.
        const { data: mine, error: lookupError } = cloud ? { data: !!admission.mine } : await client.rpc("adventure_admitted");
        if (!wanted() || state.id !== id) return;
        if (lookupError || typeof mine !== "boolean") throw Error("admission");
        return retry(
          mine
            ? "Ce compte a déjà une place. Ferme l’autre onglet ou l’application sur l’autre appareil. Si tu viens de le faire, attends jusqu’à 32 secondes."
            : "Aucune place disponible dans le massif pour le moment. Tu peux continuer en solo.",
        );
      }
      renew = now + 12000;
      validUntil = now + 30000;
      if (channel && (state.world.seat !== seat || admission.endpoint !== state.relay?.endpoint)) return retry("Changement de relais…");
      if (state.relay) state.relay.renew(admission.ticket);
      else if (!channel) {
        if (cloud && !admission.endpoint) throw Error("admission");
        if (!admission.endpoint) await client.realtime.setAuth(data.session.access_token);
        if (wanted() && state.id === id) subscribe(id, seat, admission);
      }
    } catch {
      if (wanted() && state.id === id) retry("Connexion indisponible. Tu continues en solo.");
    } finally {
      joining = false;
      if (valid()) state.updateDialog?.();
    }
  }
  const offline = "Hors ligne. Tu peux continuer en solo.";
  function tick() {
    if (!wanted()) {
      if (channel) disconnect("Partie en solo.");
      if (state.visible && !navigator.onLine && state.reason !== offline) {
        state.reason = offline;
        state.updateDialog?.();
      }
      return;
    }
    const now = performance.now();
    if (now < next) return;
    let me;
    try {
      me = sample("self", { profile: state.profile });
    } catch {
      return;
    }
    if (!uid(me.id)) return;
    if (state.id !== me.id) {
      if (channel) disconnect("Nouveau personnage.");
      state.id = me.id;
      state.listing = null;
      last = "";
    }
    if (channel && now > validUntil) return retry("Reconnexion au massif…");
    if (!joining && now >= renew) void admit(now);
    const world = state.world;
    if (!state.online || !world) return;
    const firstPosition = !world.me;
    const wasFlying = !!world.me?.wing;
    const packet = world.move(me, Date.now(), state.profile);
    if (world.expirePilots(now)) render();
    if (firstPosition && world.me) state.updateDialog?.();
    if (packet) broadcast(packet);
    // Drop stale invitations at launch, even before our next public slot.
    if (wasFlying !== !!world.me?.wing || (packet && world.peers.size))
      signal("adventure-people", people());
    if (world.previous) {
      if (state.listing && !activeListing(state.listing, Date.now())) state.listing = null;
      const posting = world.post(state.listing);
      if (posting) broadcast(posting);
    }
    if (world.meetings(now).length) sample("meeting");
  }
  const timer = setInterval(tick, 180);
  document.addEventListener("visibilitychange", tick, { signal: lifetime });
  window.addEventListener("offline", tick, { signal: lifetime });
  window.addEventListener("online", tick, { signal: lifetime });
  window.addEventListener(
    "adventure-private-message",
    (e) => {
      if (state.party.has(e.detail?.from)) showMessage(state, e.detail.from, e.detail.gesture);
    },
    { signal: lifetime },
  );
  window.addEventListener(
    "adventure-party",
    (e) => {
      const { ids, members, confirmed, leader } = e.detail;
      setParty(ids);
      state.members = members;
      state.line = confirmed ? members.map((m) => (m.absent ? "" : m.id)) : [];
      state.leader = confirmed ? leader : "";
      render();
    },
    { signal: lifetime },
  );
  lifetime.addEventListener(
    "abort",
    () => {
      clearInterval(timer);
      disconnect("");
      if (current === state) current = null;
      svg.remove();
      document.getElementById("av-message")?.remove();
      document.getElementById("av-social")?.remove();
    },
    { once: true },
  );
  tick();
}

function add(parent, tag, content) {
  const node = document.createElement(tag);
  if (content) node.textContent = content;
  parent.append(node);
  return node;
}
function button(parent, label, action) {
  const node = add(parent, "button", label);
  node.type = "button";
  node.onclick = action;
  return node;
}
function select(parent, label, entries) {
  const select = add(add(parent, "label", label), "select");
  for (const [id, title] of entries) select.add(new Option(title, id));
  return select;
}
const departures = { now: "Maintenant", 15: "Dans 15 min", 30: "Dans 30 min", 60: "Dans une heure" };

const minute = 60_000;
const grace = 5 * minute;
const departureTime = new Intl.DateTimeFormat("fr-FR", { hour: "2-digit", minute: "2-digit" });

export function scheduledDeparture(delay, now = Date.now()) {
  return now + (delay === "now" ? 0 : Number(delay)) * minute;
}

export function departureLabel(at, now = Date.now()) {
  const wait = Math.ceil((at - now) / minute);
  return departureTime.format(at) + (wait > 0 ? " · dans " + wait + " min" : " · maintenant");
}

function activeListing(listing, now) {
  return listing && Number.isSafeInteger(listing.at) && listing.at + grace > now && listing.at <= now + 61 * minute;
}

export function departuresFor(world, muted, now = Date.now()) {
  if (!world?.me) return [];
  return [...world.peers.values()]
    .filter(p => !muted.has(p.id) && activeListing(p.listing, now))
    .map(({ id, name, listing }) => ({ id, name, listing }))
    .sort((a, b) => a.listing.at - b.listing.at);
}

function board(dialog, state, selected) {
  const { huts, sites, here } = sample("board");
  const names = new Map([...sites, ...huts].map(s => [s.id, s.name]));
  const list = add(dialog, "div");
  list.className = "av-departures";
  let signature, showTime;
  function refreshBoard() {
    const now = Date.now();
    const listings = departuresFor(state.world, state.muted, now);
    const rows = listings.map(({ id, name, listing }) => ({
      id, name, listing, when: departureLabel(listing.at, now),
      invite: !state.party.has(id) && near(state.world.me, state.world.peers.get(id)),
    }));
    const own = activeListing(state.listing, now) ? state.listing : null;
    const key = JSON.stringify([rows, own, own && departureLabel(own.at, now), state.online]);
    if (signature === key) return;
    signature = key;
    list.replaceChildren();
    if (!state.online) {
      add(list, "p", "Rétablis la connexion et rends-toi visible pour consulter les annonces.");
      return;
    }
    const label = id => {
      if (!names.has(id)) names.set(id, sample("site", { id }).name);
      return names.get(id);
    };
    if (own) {
      add(list, "h3", "Mon départ · " + departureLabel(own.at, now));
      add(list, "p", label(own.destination) + " · " + label(own.place) + " · " + own.spaces + " place(s)");
      button(list, "Retirer mon annonce", () => {
        state.listing = null;
        dialog.close();
      });
    }
    if (!rows.length) add(list, "p", "Aucune autre annonce en ce moment.");
    for (const { id, name, listing, when, invite } of rows) {
      let place, destination;
      try {
        place = label(listing.place);
        destination = label(listing.destination);
      } catch {
        continue;
      }
      add(list, "h3", destination + " · " + when);
      add(list, "p", name + " · Rendez-vous à " + place + " · " + listing.spaces + " place(s)");
      if (invite) button(list, "Inviter " + name + " dans le groupe", async () => {
        dialog.close();
        await (await import("./adventure-party.js")).invite(id);
      });
      else if (!state.party.has(id)) add(list, "small", "Rapprochez-vous pour former le groupe.");
    }
  }
  refreshBoard();
  if (state.online && huts.some(s => s.id === here) && sites.length) {
    add(dialog, "h3", "Chercher des partenaires");
    const entries = list => list.map(x => [x.id, x.name]);
    const destination = select(dialog, "Destination", entries(sites));
    const target = selected || state.listing?.destination;
    if (sites.some(site => site.id === target)) destination.value = target;
    else if (target) {
      destination.add(new Option("Choisis un lieu du massif", ""), 0);
      destination.value = "";
    }
    const place = select(dialog, "Rendez-vous", entries(huts));
    place.value = state.listing?.place || here;
    const departure = select(dialog, "Départ", Object.entries(departures));
    departure.value = "now";
    const spaces = select(dialog, "Places libres", [[1, "1"], [2, "2"], [3, "3"]]);
    spaces.value = String(state.listing?.spaces || 1);
    const preview = add(dialog, "p");
    showTime = () => {
      preview.textContent = "Heure locale réelle · " + departureTime.format(scheduledDeparture(departure.value));
    };
    departure.onchange = showTime;
    showTime();
    add(dialog, "small", "Ton pseudo et ces choix sont visibles dans le massif pendant ta présence, jusqu’à 5 min après le départ.");
    const publish = button(dialog, state.listing ? "Modifier l’annonce" : "Publier mon annonce", () => {
      if (!state.online || !dialog.open || !destination.value || !place.value) return;
      if (!sample("board").here) return dialog.close();
      state.listing = {
        destination: destination.value, place: place.value,
        departure: departure.value, at: scheduledDeparture(departure.value), spaces: +spaces.value,
      };
      dialog.close();
    });
    publish.className = "av-send";
    destination.onchange = () => { publish.disabled = !destination.value; };
    destination.onchange();
  }
  const timer = setInterval(() => {
    if (!dialog.isConnected) clearInterval(timer);
    else { refreshBoard(); showTime?.(); }
  }, 1000);
  dialog.addEventListener("close", () => clearInterval(timer), { once: true });
}

function wheel(dialog, state, site) {
  const peers = people().peers.filter((p) => p.nearby);
  const partners = [...state.party].filter((id) => id !== state.id);
  if (!peers.length && (!partners.length || site)) {
    add(dialog, "p", "Aucun aventurier visible à moins de 30 m.");
    return;
  }
  const options = [];
  if (peers.length) options.push(["all", "À proximité · " + peers.length]);
  if (partners.length && !site) options.push(["party", "Mon groupe uniquement"]);
  for (const peer of peers) options.push([peer.id, peer.name + " · " + Math.round(peer.distance) + " m"]);
  const to = select(dialog, "Destinataire", options);
  const targets = () => (to.value === "all" ? peers.map((p) => p.id) : [to.value]);
  const send = (kind, values) => {
    if (to.value === "party") {
      signal("adventure-party-gesture", values);
    } else if (!state.send(kind, targets(), values)) {
      note.textContent = "Attends un instant ou vérifie la proximité du destinataire.";
      return;
    }
    dialog.close();
  };
  const note = add(dialog, "p");
  note.setAttribute("role", "status");
  if (site) {
    add(dialog, "p", "Repère proposé · " + sample("site", { id: site }).name);
    button(dialog, "Partager ce repère", () => send("site", { site })).className = "av-send";
    return;
  }
  const categories = {
    Rencontres: ["hello", "nice", "thanks", "rope"],
    Coordination: ["wait", "follow", "slow", "pause", "lead", "back", "danger"],
    Besoins: ["water", "food", "tired", "help"],
  };
  const ring = add(dialog, "div");
  ring.className = "av-wheel";
  const choices = add(dialog, "div");
  choices.className = "av-phrases";
  const show = (items) => {
    choices.replaceChildren();
    const cancel = button(choices, "Annuler", () => dialog.close());
    cancel.className = "av-cancel";
    // Keep a full touch target between the two lower spokes, even when
    // the translated labels wrap over three lines on a small phone.
    const xs = items.length === 7 ? [50, 82, 84, 67, 33, 16, 18] : [50, 84, 50, 16];
    const ys = items.length === 7 ? [11, 29, 60, 86, 86, 60, 29] : [13, 50, 87, 50];
    for (const [i, gesture] of items.entries()) {
      const b = button(choices, translate(gesture, navigator.language), () => send("gesture", { gesture }));
      b.style.left = xs[i] + "%";
      b.style.top = ys[i] + "%";
    }
  };
  for (const [label, keys] of Object.entries(categories))
    button(ring, label, (e) => {
      for (const b of ring.children) b.setAttribute("aria-pressed", String(e.target === b));
      show(keys);
    });
  ring.firstChild.click();
  add(dialog, "p", "Les messages ne déclenchent aucune action de jeu.");
}

export function openPeople(view = "people", site) {
  const state = current;
  if (state) state.updateDialog = null;
  document.getElementById("av-social")?.remove();
  const dialog = add(document.body, "dialog");
  dialog.id = "av-social";
  dialog.setAttribute("aria-label", "Rencontres");
  dialog.addEventListener("keydown", (event) => event.stopPropagation());
  dialog.onclose = () => {
    if (state?.updateDialog === update) state.updateDialog = null;
    dialog.remove();
  };
  add(dialog, "h2", view === "board" ? "Tableau des départs" : site ? "Partager un repère" : "Rencontres");
  const refresh = () => {
    dialog.remove();
    openPeople(view, site);
  };
  // The first position can arrive after the subscription. Once the wheel
  // is in use, don't reset a player's chosen recipient on incoming moves.
  const online = state?.online;
  const awaitingPeers = view !== "board" && online && !people().peers.length;
  let note, reconnect;
  const update = () => {
    if (!dialog.open || document.getElementById("av-social") !== dialog || current !== state) return;
    if (state.online !== online || (awaitingPeers && people().peers.length)) return refresh();
    if (view === "board") return;
    if (!online && state.visible) {
      if (note.textContent !== state.reason) note.textContent = state.reason;
      if (reconnect) {
        reconnect.disabled = !state.canRetry();
        reconnect.textContent = reconnect.disabled && navigator.onLine ? "Connexion en cours…" : "Réessayer";
      }
    }
  };
  if (!state) {
    add(dialog, "p", "Les rencontres et les annonces demandent une connexion à ton compte.");
  } else if (view === "board") {
    state.updateDialog = update;
    board(dialog, state, site);
  } else {
    state.updateDialog = update;
    note = add(
      dialog,
      "p",
      !state.visible
        ? "Tu es invisible. Aucune position n’est partagée."
        : state.online
          ? people().peers.length + 1 + " / 10 dans le massif · G pour les gestes"
          : state.reason,
    );
    if (state.visible && !state.online) {
      note.setAttribute("role", "status");
      add(dialog, "p", "Le jeu réessaie automatiquement.");
      reconnect = button(dialog, "Réessayer", state.reconnect);
    }
    if (!site)
      button(dialog, state.visible ? "Rester invisible" : "Me rendre visible", () => {
        state.updateDialog = null;
        state.toggle();
        refresh();
      });
    if (state.visible && state.online) {
      wheel(dialog, state, site);
      if (!site) {
        for (const peer of people().peers.sort((a, b) => a.distance - b.distance)) {
          const stats = state.world.peers.get(peer.id)?.profile;
          const row = add(dialog, "div");
          row.className = "av-neighbour";
          add(
            row,
            "span",
            peer.name +
              " · " +
              Math.round(peer.distance) +
              " m" +
              (peer.altitude == null ? "" : " · Parapente à " + Math.round(peer.altitude) + " m d’altitude") +
              (stats?.title ? " · " + stats.title : "") +
              (stats ? " · Montée " + stats.rank + " · " + stats.summits + " sommets" : ""),
          );
          if (peer.nearby && !state.party.has(peer.id)) {
            button(row, "Inviter", async () => {
              dialog.close();
              try {
                await (await import("./adventure-party.js")).invite(peer.id);
              } catch (error) {
                notify(error.message);
              }
            });
          }
          if (peer.nearby && peer.outdoors) {
            button(row, "Suivre", async () => {
              const party = await import("./adventure-party.js");
              dialog.close();
              party.followPlayer(peer.id);
            });
          }
          button(row, "Masquer", () => {
            state.muted.add(peer.id);
            state.world?.agreed.delete(peer.id);
            const cached = state.world?.peers.get(peer.id);
            if (cached) {
              delete cached.handling;
              delete cached.handlingSeq;
            }
            state.store();
            state.render();
            refresh();
          });
        }
        button(
          dialog,
          state.profile ? "Masquer mon statut, mon rang et mes sommets" : "Partager mon statut, mon rang et mon nombre de sommets",
          () => {
            state.profile = !state.profile;
            state.store();
            refresh();
          },
        );
      }
    }
    if (!site && state.muted.size)
      button(dialog, "Réafficher les joueurs masqués", () => {
        state.muted.clear();
        state.store();
        state.render();
        refresh();
      });
    if (state.online && !site) button(dialog, "Actualiser", refresh);
  }
  button(dialog, "Fermer", () => dialog.close());
  dialog.showModal();
  state?.updateDialog?.();
}
export function shareSite(id) {
  openPeople("people", id);
}
if (typeof window !== "undefined")
  window.addEventListener(
    "keydown",
    (event) => {
      if (
        event.code !== "KeyG" ||
        !document.body.hasAttribute("data-adventure") ||
        event.repeat ||
        event.altKey ||
        event.shiftKey ||
        event.ctrlKey ||
        event.metaKey ||
        event.target?.closest?.("input,textarea,select") ||
        document.querySelector("dialog[open]")
      )
        return;
      event.preventDefault();
      event.stopImmediatePropagation();
      openPeople();
    },
    true,
  );
