// Transport of the runner profile (US-25), `public.profil_physio`.
//
// Thin on purpose: the wasm decides everything (pyren3d-terrain
// `physio/storage.rs`): who may send, when, and what. This file only moves
// one row between the wasm and Supabase, on the supabase-js client of
// auth.js (no second auth client, publishable key only). Two locks of its
// own, under the wasm's decision:
//   * no account (`user_id` empty): no network call at all (visitors);
//   * no `consent_at` in a row: it is never sent (health data, GDPR art. 9).
// Revoking the consent is `remove(uid)`: the row is deleted.
//
// Every function returns JSON text, `{"ok":true,"data":…}` or the failure
// shape of auth.js (`normalizeError`), and never throws.
//
// DEV ONLY: with `?profil=dev-compte` in the address the wasm calls
// `configure("dev")`: the rows then live in memory in this tab (an emulated
// account, for headless screenshots of the consent flow), and Supabase is
// never contacted. Off by default.

import { currentClient, normalizeError } from "./auth.js";

export const TABLE = "profil_physio";

let mode = "supabase";
const devRows = new Map();
let clientSource = () => currentClient();

const ok = (data) => JSON.stringify({ ok: true, data: data === undefined ? null : data });
const fail = (error, status) => JSON.stringify(normalizeError(error, status));
const refuse = (code, message) =>
  JSON.stringify({ ok: false, status: null, code, message, network: false });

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

export const profil = {
  /** `"dev"` (in-memory account, `?profil=dev-compte`) or `"supabase"`. */
  configure(which) {
    mode = which === "dev" ? "dev" : "supabase";
    return ok(mode);
  },

  /** The account's row, or null. */
  async load(uid) {
    if (!uid) return refuse("no_account", "pas de compte : profil local seulement");
    if (mode === "dev") return ok(devRows.get(uid) ?? null);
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

  /** Insert or update the account's row; only with `consent_at`. */
  async save(rowJson) {
    let row;
    try {
      row = JSON.parse(rowJson);
    } catch (error) {
      return refuse("bad_row", String(error));
    }
    if (!row || !row.user_id) return refuse("no_account", "pas de compte : profil local seulement");
    if (!row.consent_at) return refuse("consent_required", "consentement requis");
    if (mode === "dev") {
      const stored = { ...row, updated_at: new Date().toISOString() };
      devRows.set(row.user_id, stored);
      return ok(stored);
    }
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

  /** Revoked consent: the row is deleted. */
  async remove(uid) {
    if (!uid) return refuse("no_account", "pas de compte : profil local seulement");
    if (mode === "dev") {
      devRows.delete(uid);
      return ok(true);
    }
    try {
      const { error, status } = await client().from(TABLE).delete().eq("user_id", uid);
      return error ? fail(error, status) : ok(true);
    } catch (error) {
      return fail(error);
    }
  },
};

if (typeof window !== "undefined") {
  window.pyren3dProfil = profil;
}
