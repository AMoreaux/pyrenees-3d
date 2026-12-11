// Run with: node --test crates/pyren3d-viewer/sac.test.mjs
// No network: supabase-js is replaced by a fake client that records calls.
import test from "node:test";
import assert from "node:assert/strict";
import { sac, useClientForTests, resetForTests, TABLE } from "./sac.js";

function fakeClient(answer = { data: null, error: null, status: 200 }) {
  const calls = [];
  const chain = (table) => {
    const q = {
      select: (...a) => (calls.push(["select", table, ...a]), q),
      eq: (...a) => (calls.push(["eq", ...a]), q),
      upsert: (row, opts) => (calls.push(["upsert", table, row, opts]), q),
      maybeSingle: async () => answer,
      single: async () => answer,
    };
    return q;
  };
  return { calls, from: (table) => chain(table) };
}

const row = {
  user_id: "u1",
  articles: [
    { nom: "Gel", glucides_g_par_portion: 25, kind: "glucose_fructose", masse_g_par_portion: 32, quantite: 4 },
  ],
  rappel_actif: true,
  duree_prevue_h: 4,
};

test("the table is public.sac", () => {
  assert.equal(TABLE, "sac");
});

test("a visitor (no account) never calls the network", async () => {
  resetForTests();
  const fake = fakeClient();
  useClientForTests(fake);
  for (const reply of [
    await sac.load(""),
    await sac.load(null),
    await sac.save(JSON.stringify({ ...row, user_id: "" })),
  ]) {
    const r = JSON.parse(reply);
    assert.equal(r.ok, false);
    assert.equal(r.code, "no_account");
  }
  assert.deepEqual(fake.calls, []);
});

test("the row is upserted on user_id; a bad row is refused", async () => {
  resetForTests();
  const fake = fakeClient({ data: row, error: null, status: 201 });
  useClientForTests(fake);
  const r = JSON.parse(await sac.save(JSON.stringify(row)));
  assert.equal(r.ok, true);
  assert.equal(fake.calls[0][0], "upsert");
  assert.equal(fake.calls[0][1], TABLE);
  assert.deepEqual(fake.calls[0][3], { onConflict: "user_id" });
  const bad = JSON.parse(await sac.save(JSON.stringify({ ...row, articles: "x" })));
  assert.equal(bad.code, "bad_row");
  assert.equal(JSON.parse(await sac.save("{nope")).code, "bad_row");
});

test("load reads one row; failures never throw", async () => {
  resetForTests();
  const fake = fakeClient({ data: row, error: null, status: 200 });
  useClientForTests(fake);
  const r = JSON.parse(await sac.load("u1"));
  assert.equal(r.data.articles[0].nom, "Gel");
  assert.deepEqual(fake.calls[1], ["eq", "user_id", "u1"]);
  useClientForTests(fakeClient({ data: null, error: { code: "PGRST205", message: "no table" }, status: 404 }));
  const missing = JSON.parse(await sac.load("u1"));
  assert.equal(missing.ok, false);
  assert.equal(missing.code, "PGRST205");
  useClientForTests({ from: () => { throw new TypeError("Failed to fetch"); } });
  const down = JSON.parse(await sac.load("u1"));
  assert.equal(down.network, true);
});

test("dev stores (?sac=dev-compte, dev-sans-table) never touch the client", async () => {
  resetForTests();
  const fake = fakeClient();
  useClientForTests(fake);
  sac.configure("dev");
  assert.equal(JSON.parse(await sac.load("dev-compte")).data, null);
  assert.equal(JSON.parse(await sac.save(JSON.stringify({ ...row, user_id: "dev-compte" }))).ok, true);
  assert.equal(JSON.parse(await sac.load("dev-compte")).data.articles.length, 1);
  sac.configure("dev-missing");
  const r = JSON.parse(await sac.load("dev-compte"));
  assert.equal(r.ok, false);
  assert.equal(r.code, "PGRST205");
  assert.equal(JSON.parse(await sac.save(JSON.stringify(row))).ok, false);
  assert.deepEqual(fake.calls, []);
  resetForTests();
});
