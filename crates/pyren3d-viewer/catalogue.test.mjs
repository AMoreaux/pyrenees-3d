// Run with: node --test crates/pyren3d-viewer/catalogue.test.mjs
// No network: the shipped catalogue and its id registry are read from donnees/.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { verify } from "../../tools/catalogue-verifier.mjs";

const DIR = fileURLToPath(new URL("./donnees/", import.meta.url));
const catalogue = JSON.parse(readFileSync(`${DIR}catalogue-equipements.v1.json`, "utf8"));
const idsList = readFileSync(`${DIR}catalogue-equipements.ids.txt`, "utf8")
  .split("\n").map((l) => l.trim()).filter((l) => l.length > 0);

const clone = () => JSON.parse(JSON.stringify(catalogue));

test("the shipped catalogue passes the verifier", () => {
  assert.deepEqual(verify(catalogue, idsList), []);
});

test("a duplicate id fails", () => {
  const c = clone();
  c.articles.push({ ...c.articles[0] });
  assert.ok(verify(c, idsList).some((e) => e.includes("déjà présent")));
});

test("a missing (disappeared) id fails", () => {
  const c = clone();
  c.articles = c.articles.filter((a) => a.id !== "petzl-ride-45");
  assert.ok(verify(c, idsList).some((e) => e.includes("petzl-ride-45") && e.includes("absent")));
});

test("a verifie entry without source fails", () => {
  const c = clone();
  delete c.articles[0].source;
  assert.ok(verify(c, idsList).some((e) => e.includes("source") && e.includes("verifie")));
  const c2 = clone();
  c2.articles[0].verification.le = undefined;
  delete c2.articles[0].verification.le;
  assert.ok(verify(c2, idsList).some((e) => e.includes("verification.le")));
});

test("a clo number without clo_origine fails", () => {
  const c = clone();
  const v = c.articles.find((a) => a.categorie === "vetement");
  v.vetement.clo = 0.32;
  assert.ok(verify(c, idsList).some((e) => e.includes("clo_origine")));
  v.vetement.clo_origine = "mesure personnelle";
  assert.deepEqual(verify(c, idsList), []);
});

test("a bad categorie fails", () => {
  const c = clone();
  c.articles[0].categorie = "nourriture";
  assert.ok(verify(c, idsList).some((e) => e.includes("categorie")));
});

test("counts per category are 7 / 6 / 6 / 7", () => {
  const per = { alimentation: 0, hydratation: 0, vetement: 0, alpinisme: 0 };
  for (const a of catalogue.articles) per[a.categorie] += 1;
  assert.deepEqual(per, { alimentation: 7, hydratation: 6, vetement: 6, alpinisme: 7 });
  assert.deepEqual(idsList.length, catalogue.articles.length);
});
