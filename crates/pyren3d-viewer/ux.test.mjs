// US-33 « Passe UX globale »: the pure helpers of ux.js (collisions of the
// HUD rects, digit hints of the mode bar). The DOM side runs in the page.
import { test } from "node:test";
import assert from "node:assert/strict";

import {
  collisions,
  intersects,
  modeKeys,
  railLeft,
  cardLeft,
  DRAWER_KEY,
  WELCOME_KEY,
  WATCHED,
} from "./ux.js";

const r = (x, y, w, h, visible = true) => ({ x, y, w, h, visible });

test("rects overlap only when they share area", () => {
  assert.equal(intersects(r(0, 0, 10, 10), r(5, 5, 10, 10)), true);
  // Touching edges are not a collision.
  assert.equal(intersects(r(0, 0, 10, 10), r(10, 0, 10, 10)), false);
  assert.equal(intersects(r(0, 0, 10, 10), r(0, 10, 10, 10)), false);
  assert.equal(intersects(r(0, 0, 10, 10), r(30, 30, 5, 5)), false);
});

test("collisions list visible overlapping pairs, sorted, minus allowed ones", () => {
  const rects = {
    drawer: r(1152, 253, 272, 555),
    actionRail: r(1048, 412, 150, 374),
    dock: r(400, 590, 640, 196),
    credits: r(1068, 869, 360, 21),
    // Hidden: never counted.
    welcomeCard: r(1100, 300, 300, 300, false),
  };
  assert.deepEqual(collisions(rects), [["actionRail", "drawer"]]);
  assert.deepEqual(collisions(rects, [["drawer", "actionRail"]]), []);
  assert.deepEqual(collisions({}), []);
});

test("mode keys follow the bar's labels", () => {
  const keys = modeKeys([
    { label: "Carte", key: "1" },
    { label: "Vol", key: "2" },
    { label: "Au sol", key: "3" },
    { label: "Trail", key: "4" },
  ]);
  assert.deepEqual(keys, { Carte: "1", Vol: "2", "Au sol": "3", Trail: "4" });
});

test("storage keys and watched elements are the documented ones", () => {
  assert.equal(DRAWER_KEY, "pyrenees3d.reglages.ouvert");
  assert.equal(WELCOME_KEY, "pyrenees3d.bienvenue.vue");
  for (const k of [
    "drawer",
    "drawerToggle",
    "actionRail",
    "dock",
    "destCard",
    "refugeCard",
    "credits",
    "modeBar",
    "weatherPill",
    "searchBox",
    "decouvrirPanel",
    "welcomeCard",
    "profilPill",
  ]) {
    assert.ok(WATCHED[k], k);
  }
});

test("the action rail sits right of the dock, left of the open drawer", () => {
  // 1440 × 900, drawer closed: dock 400–1040 → rail at 1048.
  assert.equal(railLeft(1040, 1440), 1048);
  // Drawer open (left 1152 − 12 px gap): dock 258–898 → 906, clear of it.
  assert.equal(railLeft(898, 1140), 906);
  assert.ok(railLeft(898, 1140) + 150 <= 1140);
  // No room right of the dock: pushed left of the drawer.
  assert.equal(railLeft(1040, 1140), 982);
  assert.equal(railLeft(100, 50), 0);
});

test("a card stays 8 px from the left edge and the drawer", () => {
  assert.equal(cardLeft(570, 300, 1440), 570);
  assert.equal(cardLeft(1000, 300, 1140), 832);
  assert.equal(cardLeft(-20, 300, 1140), 8);
  assert.equal(cardLeft(500, 300, 200), 8);
});
