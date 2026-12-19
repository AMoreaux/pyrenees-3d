// The browser sends ordinary movement orders. Only this process can
// submit the resulting state and proof to the private journal.
import { randomUUID } from "node:crypto";
import { setTimeout as wait } from "node:timers/promises";
import { adventurePool } from "./adventure-worker.mjs";
import { deflateRawSync, inflateRawSync } from "node:zlib";
import { checkReply, maxStateBytes, protocol } from "./adventure-protocol.mjs";
import { authenticate, LoginRequired } from "./session.mjs";
import { SUPABASE_PUBLISHABLE_KEY, SUPABASE_URL } from "../crates/pyren3d-viewer/project.js";

const fields =
  "temperature_2m,relative_humidity_2m,precipitation,rain,snowfall,weather_code,cloud_cover,wind_speed_10m,wind_direction_10m,wind_gusts_10m";
const forecast =
  "https://api.open-meteo.com/v1/forecast?latitude=42.65&longitude=0.65&current=" +
  fields +
  "&hourly=" +
  fields +
  ",visibility,freezing_level_height&past_hours=12&forecast_hours=48&timezone=GMT&wind_speed_unit=kmh&timeformat=unixtime";
let cached;
function massif() {
  if (!cached || cached.expires <= Date.now()) {
    cached = {
      expires: Date.now() + 3600000,
      value: fetch(forecast, { redirect: "error", signal: AbortSignal.timeout(2500) })
        .then(async (r) => {
          if (!r.ok) throw Error();
          return r.text();
        })
        .catch(() => {
          cached.expires = Date.now() + 60000;
          return null;
        }),
    };
  }
  return cached.value;
}

export const { run: simulate } = adventurePool();

async function journal(authorization, args) {
  const secret = process.env.AVENTURE_SECRET;
  if (!/^[a-f0-9]{64}$/.test(secret)) throw Error();
  const response = await fetch(SUPABASE_URL + "/rest/v1/rpc/adventure_verified", {
    method: "POST",
    redirect: "error",
    signal: AbortSignal.timeout(8000),
    headers: {
      apikey: SUPABASE_PUBLISHABLE_KEY,
      authorization,
      "x-adventure-secret": secret,
      "content-type": "application/json",
    },
    body: JSON.stringify(args),
  });
  if (!response.ok) throw Error();
  return response.json();
}

class Refused extends Error {}
const ensure = (ok, message = "Commande de vérification invalide.") => {
  if (!ok) throw new Refused(message);
};
const uuid = (v) => typeof v === "string" && /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/.test(v);
const display = (row) => ({ revision: row.revision, display: row.display, accepted: row.accepted ?? 0 });
export function verification({
  identify = authenticate,
  exchange = journal,
  worker,
  weather = massif,
  sleep = wait,
} = {}) {
  async function replay(batch) {
    const request = { ...batch, protocol };
    const result = await (worker ?? simulate)(request);
    // The pool validates before releasing a process. Injected workers
    // must meet the same contract.
    if (worker) checkReply(batch, result);
    ensure(!result.error, result.error);
    return result;
  }

  // One clock wait and one ticket refresh per request, in either order.
  // Re-enter through authentication and the journal on every attempt.
  async function advance(token, body, attempt) {
    const { uid } = await identify(token);
    ensure(uid && uid === body?.owner && uuid(body.avatar), "Compte ou personnage différent.");
    const { op, avatar, revision, nonce, line, inputs } = body;
    ensure(
      ["read", "begin", "walk"].includes(op) &&
        Object.keys(body).every((k) =>
          ["op", "owner", "avatar", "revision", "nonce", "line", "inputs"].includes(k),
        ),
    );
    const args = { p_owner: uid, p_avatar: avatar };
    const row = await exchange(token, { ...args, p_write: null });
    ensure(row && !row.error, "Synchronise d’abord ton personnage avec ton compte.");
    const previous = () =>
      inflateRawSync(Buffer.from(row.previous, "base64"), { maxOutputLength: maxStateBytes }).toString();
    if (op !== "read") ensure(uuid(nonce) && Number.isSafeInteger(revision) && revision >= 0);
    if (op === "read" || nonce === row.nonce) {
      // A pre-upgrade question used the private draw seed in its choices.
      // Rebuild just the open question without advancing or writing a step.
      if (row.display?.incident && !row.display.incident.episode) {
        const restored = await replay({
          trip: attempt.trip,
          now: row.now,
          previous: previous(),
          inventory: row.inventory,
          roster: row.roster,
          team: row.team,
          inputs: [],
        });
        ensure(restored.display?.incident?.episode, "Reprise de l’imprévu impossible.");
        return display({ ...row, display: { ...row.display, incident: restored.display.incident } });
      }
      return display(row);
    }
    ensure(revision === row.revision, "Une autre session a progressé. Reprends le suivi dans le carnet.");
    const fresh = op === "begin";
    ensure(
      fresh
        ? ["parking:way/1530149422", "start:besurta-sentier"].includes(line) && !inputs
        : row.previous && !line && Array.isArray(inputs) && inputs.length > 0 && inputs.length <= 96,
    );
    // A tab cannot accrue a movement budget while it is suspended.
    // Fractional tick and network jitter carry over, at most one second.
    const available = fresh ? 0 : Math.min(15000, Math.max(0, row.now - row.at) + row.credit);
    const result = await replay({
      trip: attempt.trip,
      inventory: fresh ? null : row.inventory,
      award: fresh ? null : row.award,
      now: row.now,
      weather: await weather(),
      previous: fresh ? null : previous(),
      roster: row.roster,
      team: row.team,
      line: fresh ? line : null,
      inputs: fresh ? [] : inputs,
    });
    // A partial simulation tick at activation or a shorter round trip can
    // put a valid batch a fraction of a second ahead. Wait, then re-read the
    // DB clock and roster. Never grant extra ticks or reuse stale authority.
    const short = result.duration - available;
    if (!attempt.waited && short > 0.001 && short <= 1000) {
      await sleep(Math.ceil(short));
      return advance(token, body, { ...attempt, waited: true });
    }
    ensure(short <= 0.001, "Le temps du serveur ne permet pas de vérifier ces pas.");
    // The full batch passed the time check. Leave the unplayed suffix
    // on the DB clock, without moving the journal back or minting credit.
    const deferred = result.deferredMs;
    const at = fresh ? row.now : Math.max(row.at, row.now - Math.floor(deferred));
    const next = await exchange(token, {
      ...args,
      p_write: {
        nonce,
        revision,
        at,
        roster: row.roster,
        team: row.team,
        credit: Math.min(1000, Math.max(0, available - result.duration + deferred - (row.now - at))),
        previous: deflateRawSync(result.saved).toString("base64"),
        display: result.display,
        proofs: result.proofs,
        ticket: row.ticket,
        positions: result.positions,
        inventory: result.inventory,
      },
    });
    if (next?.error === "ticket") {
      // A new departure deliberately discards the old pack. Never retry
      // that reset over a transfer or summit receipt that just arrived.
      ensure(
        !fresh && !attempt.refreshed,
        "L’inventaire ou le résultat de la cordée a changé. Actualise le suivi dans le carnet.",
      );
      return advance(token, body, { ...attempt, refreshed: true });
    }
    ensure(next && !next.error, "Le personnage ou la cordée a changé. Reprends le suivi dans le carnet.");
    return display(next);
  }
  return (token, body) => advance(token, body, { trip: randomUUID() });
}
const verify = verification();
export async function adventure(req, res, processOrder = verify) {
  res.setHeader("Cache-Control", "no-store");
  res.setHeader("Content-Type", "application/json; charset=utf-8");
  try {
    ensure(
      req.method === "POST" &&
        req.headers["content-type"] === "application/json" &&
        (!req.headers.origin || new URL(req.headers.origin).host === req.headers.host),
    );
    req.setEncoding("utf8");
    let text = "";
    for await (const part of req) {
      text += part;
      ensure(text.length <= 24576);
    }
    const data = await processOrder(req.headers.authorization, JSON.parse(text));
    res.end(JSON.stringify(data));
  } catch (e) {
    res.statusCode =
      e instanceof LoginRequired ? 401 : e instanceof Refused || e instanceof SyntaxError ? 400 : 503;
    res.end(
      JSON.stringify({
        error:
          e instanceof Refused
            ? e.message
            : res.statusCode === 401
              ? "Reconnecte-toi pour vérifier la sortie."
              : "Vérification indisponible. Le carnet personnel reste actif.",
      }),
    );
  }
}

// The standalone beta has no competition journal or Web Push credentials.
export default function handle(req, res) {
  if (req.headers["x-aventure"] !== "1" || !/^[a-f0-9]{64}$/.test(process.env.AVENTURE_SECRET ?? "")) {
    res.setHeader("Cache-Control", "no-store");
    res.statusCode = req.headers["x-aventure"] === "1" ? 503 : 404;
    return res.end();
  }
  return adventure(req, res);
}
