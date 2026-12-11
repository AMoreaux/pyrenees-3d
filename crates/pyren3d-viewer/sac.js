// Transport of the runner's Sac (US-28), `public.sac`.
//
// Thin on purpose: the wasm decides everything (pyren3d-terrain
// `physio/sac.rs`): what the Sac contains, when it is saved, what to do on a
// failure. This file only moves one row between the wasm and Supabase, on
// the supabase-js client of auth.js (no second auth client, publishable key
// only). One lock of its own: no account (`user_id` empty) means no network
// call at all (visitors keep their Sac in localStorage). Food items are not
// health data: no consent field (unlike profil.js).
//
// Every function returns JSON text, `{"ok":true,"data":…}` or the failure
// shape of auth.js (`normalizeError`), and never throws.
//
// DEV ONLY: `?sac=dev-compte` (or `?profil=dev-compte`) makes the wasm call
// `configure("dev")`: rows live in memory in this tab (an emulated account),
// Supabase is never contacted. `?sac=dev-sans-table` emulates an account
// whose table is missing (every call fails like PostgREST does), to check
// that the app keeps its local copy. Off by default.

import { currentClient, normalizeError } from "./auth.js";

export const TABLE = "sac";

let mode = "supabase";
const devRows = new Map();
let clientSource = () => currentClient();

const ok = (data) => JSON.stringify({ ok: true, data: data === undefined ? null : data });
const fail = (error, status) => JSON.stringify(normalizeError(error, status));
const refuse = (code, message) =>
  JSON.stringify({ ok: false, status: null, code, message, network: false });
const missingTable = () =>
  fail({ status: 404, code: "PGRST205", message: "Could not find the table 'public.sac' in the schema cache" });

/** For the unit tests: a fake supabase-js client. */
export function useClientForTests(fake) {
  clientSource = () => fake;
}

/** For the unit tests: back to the supabase backend, empty dev store. */
export function resetForTests() {
  mode = "supabase";
  devRows.clear();
}

function client() {
  const c = clientSource();
  if (!c) throw new Error("supabase-js indisponible");
  return c;
}

export const sac = {
  /** `"dev"`, `"dev-missing"` or `"supabase"`. */
  configure(which) {
    mode = which === "dev" || which === "dev-missing" ? which : "supabase";
    return ok(mode);
  },

  /** The account's row, or null. */
  async load(uid) {
    if (!uid) return refuse("no_account", "pas de compte : sac local seulement");
    if (mode === "dev") return ok(devRows.get(uid) ?? null);
    if (mode === "dev-missing") return missingTable();
    try {
      const { data, error, status } = await client()
        .from(TABLE)
        .select("*")
        .eq("user_id", uid)
        .maybeSingle();
      return error ? fail(error, status) : ok(data);
    } catch (error) {
      return fail(error);
    }
  },

  /** Insert or update the account's row. */
  async save(rowJson) {
    let row;
    try {
      row = JSON.parse(rowJson);
    } catch (error) {
      return refuse("bad_row", String(error));
    }
    if (!row || !row.user_id) return refuse("no_account", "pas de compte : sac local seulement");
    if (!Array.isArray(row.articles)) return refuse("bad_row", "articles : tableau attendu");
    if (mode === "dev") {
      const stored = { ...row, updated_at: new Date().toISOString() };
      devRows.set(row.user_id, stored);
      return ok(stored);
    }
    if (mode === "dev-missing") return missingTable();
    try {
      const { data, error, status } = await client()
        .from(TABLE)
        .upsert(row, { onConflict: "user_id" })
        .select()
        .single();
      return error ? fail(error, status) : ok(data);
    } catch (error) {
      return fail(error);
    }
  },
};

if (typeof window !== "undefined") {
  window.pyren3dSac = sac;
}
