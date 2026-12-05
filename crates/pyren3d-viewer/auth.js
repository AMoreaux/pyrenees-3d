// Thin bridge between the wasm viewer and Supabase (US-13).
//
// supabase-js (official client, pinned) is loaded on first use from a pinned
// ESM URL, so a blocked CDN only makes the online space "unreachable": the
// relief, the summits and the local copy keep working. Only the publishable
// key goes through here (the wasm passes it in `init`); never a secret key.
//
// Every function returns a JSON string, `{"ok":true,"data":…}` or
// `{"ok":false,"status":…,"code":…,"message":…,"network":…}`, and never
// throws, except `download` and `upload`, which move Blobs and reject with
// the same JSON in the message. Rust owns the logic (pyren3d-terrain
// `account.rs`); this file owns the client, the session and the transport.

export const SUPABASE_JS_URL = "https://esm.sh/@supabase/supabase-js@2.120.0";

let client = null;
let loading = null;

/** Turns whatever supabase-js or fetch threw into the shape Rust reads. */
export function normalizeError(error, status) {
  const message = String((error && error.message) || error || "");
  const httpStatus = (error && (error.status ?? error.statusCode)) ?? status ?? null;
  const retryable = error && error.name === "AuthRetryableFetchError";
  const network =
    (retryable && (!httpStatus || httpStatus === 0)) ||
    /failed to fetch|networkerror|load failed|fetch failed|network request failed/i.test(message);
  const code = (error && (error.code || error.error_code)) || null;
  return {
    ok: false,
    status: network ? null : httpStatus === 0 ? null : httpStatus,
    code: code ? String(code) : null,
    message,
    network: Boolean(network),
  };
}

const ok = (data) => JSON.stringify({ ok: true, data: data === undefined ? null : data });
const fail = (error, status) => JSON.stringify(normalizeError(error, status));

async function load(url, key) {
  if (client) return client;
  if (!loading) {
    loading = import(SUPABASE_JS_URL).then(({ createClient }) => {
      client = createClient(url, key, {
        auth: {
          persistSession: true, // localStorage, restored on reload
          autoRefreshToken: true,
          detectSessionInUrl: false, // the page reads the link itself
        },
      });
      return client;
    });
    loading.catch(() => {
      loading = null;
    });
  }
  return loading;
}

/** Removes the supabase-js session from localStorage (`sb-<ref>-auth-token`). */
export function forgetStoredSession(storage = globalThis.localStorage) {
  try {
    for (const key of Object.keys(storage)) {
      if (/^sb-.+-auth-token(-code-verifier)?$/.test(key)) storage.removeItem(key);
    }
  } catch (_) {
    /* storage refused: nothing to remove */
  }
}

function sessionInfo(session) {
  if (!session || !session.user) return null;
  return {
    uid: session.user.id,
    email: session.user.email || "",
    expires_at: session.expires_at || null,
  };
}

/** The one supabase-js client once loaded, for multiplayer.js (US-24). */
export function currentClient() {
  return client;
}

/** For the unit tests: use a fake client instead of loading supabase-js. */
export function useClientForTests(fake) {
  client = fake;
}

export const backend = {
  /** Loads the client. */
  async init(url, key) {
    try {
      await load(url, key);
      return ok(true);
    } catch (error) {
      return fail(error);
    }
  },

  /** The stored session, without a network call unless a refresh is due. */
  async session() {
    try {
      const { data, error } = await client.auth.getSession();
      if (error) return fail(error);
      return ok(sessionInfo(data.session));
    } catch (error) {
      return fail(error);
    }
  },

  /** `callback(json)` on SIGNED_IN, SIGNED_OUT, … (also from another tab). */
  onAuth(callback) {
    client.auth.onAuthStateChange((event, session) => {
      // Defer: supabase-js must not be re-entered from this callback.
      setTimeout(() => callback(JSON.stringify({ event, session: sessionInfo(session) })), 0);
    });
  },

  /** `signInWithOtp({ email, options: { shouldCreateUser, emailRedirectTo } })`. */
  async requestOtp(optionsJson) {
    try {
      const { error } = await client.auth.signInWithOtp(JSON.parse(optionsJson));
      return error ? fail(error) : ok(true);
    } catch (error) {
      return fail(error);
    }
  },

  /** `{token_hash, type}` for verifyOtp, or `{access_token, refresh_token}`. */
  async completeLink(payloadJson) {
    try {
      const payload = JSON.parse(payloadJson);
      const { data, error } = payload.token_hash
        ? await client.auth.verifyOtp({ token_hash: payload.token_hash, type: payload.type })
        : await client.auth.setSession({
            access_token: payload.access_token,
            refresh_token: payload.refresh_token,
          });
      if (error) return fail(error);
      return ok(sessionInfo(data.session));
    } catch (error) {
      return fail(error);
    }
  },

  /**
   * Closes the session of this browser (the server keeps the account). When
   * the API cannot be reached supabase-js keeps the session, so the stored
   * token is removed here: signing out never depends on the network.
   */
  async signOut() {
    try {
      const { error } = await client.auth.signOut({ scope: "local" });
      if (error) forgetStoredSession();
      return ok(true);
    } catch (error) {
      forgetStoredSession();
      return ok(true);
    }
  },

  /** Is the project answering? Any HTTP answer counts; a failed fetch does not. */
  async ping(url, key) {
    try {
      const response = await fetch(`${url}/auth/v1/health`, { headers: { apikey: key } });
      return response.status >= 500 ? fail(new Error(`HTTP ${response.status}`), response.status) : ok(true);
    } catch (error) {
      return fail(error);
    }
  },

  /** All rows of a table, newest first. Photos are readable by everyone; tracks stay owner-only. */
  async select(table) {
    try {
      const { data, error, status } = await client
        .from(table)
        .select("*")
        .order("created_at", { ascending: false })
        .limit(1000);
      return error ? fail(error, status) : ok(data);
    } catch (error) {
      return fail(error);
    }
  },

  /** One row by `id`, or null. */
  async selectOne(table, id) {
    try {
      const { data, error, status } = await client.from(table).select("*").eq("id", id).maybeSingle();
      return error ? fail(error, status) : ok(data);
    } catch (error) {
      return fail(error);
    }
  },

  /** Insert or update by `id`; answers with the stored row. */
  async upsert(table, rowJson) {
    try {
      const { data, error, status } = await client
        .from(table)
        .upsert(JSON.parse(rowJson), { onConflict: "id" })
        .select()
        .single();
      return error ? fail(error, status) : ok(data);
    } catch (error) {
      return fail(error);
    }
  },

  async remove(table, id) {
    try {
      const { error, status } = await client.from(table).delete().eq("id", id);
      return error ? fail(error, status) : ok(true);
    } catch (error) {
      return fail(error);
    }
  },

  /** Puts a Blob in the `photos` bucket, under `<uid>/…` (owner-only write). */
  async upload(path, blob, contentType) {
    const { error } = await client.storage
      .from("photos")
      .upload(path, blob, { contentType, upsert: true });
    if (error) throw new Error(fail(error));
  },

  /** The Blob at `path` in the public `photos` bucket. */
  async download(path) {
    const { data, error } = await client.storage.from("photos").download(path);
    if (error || !data) throw new Error(fail(error || new Error("empty")));
    return data;
  },

  async removeObjects(paths) {
    try {
      const { error } = await client.storage.from("photos").remove(paths);
      return error ? fail(error) : ok(true);
    } catch (error) {
      return fail(error);
    }
  },
};

if (typeof window !== "undefined") {
  window.pyren3dBackend = backend;
}
