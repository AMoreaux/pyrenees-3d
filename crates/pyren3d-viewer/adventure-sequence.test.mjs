import test from "node:test";
import assert from "node:assert/strict";
import { canAdd, packActions, packSequence } from "./adventure-sequence.js";
import { inventory } from "./adventure-inventory.js";

function fixture(refresh) {
  const bar = { id: "snack", name: "Barre <miel>", kind: "food", qty: 2, slot: "bag", retrieveS: 12 };
  const flask = { id: "flask", name: "Flasque", kind: "bottle", qty: 1, slot: "rear", retrieveS: 12,
    capacityMl: 500, waterMl: 250 };
  const pack = { items: [bar, flask], tablets: 1, busyS: 0, sipMl: 150 };
  const status = { busy: 0, packAccess: false };
  const info = { pack, status };
  const live = { adventure: true, runId: "test", journal: status };
  const calls = [], notices = [];
  let refusal;
  const sequence = packSequence((op, data) => {
    if (op === "info") return info;
    calls.push(JSON.parse(JSON.stringify({ op, ...data })));
    if (refusal) throw Error(refusal);
    status.busy = pack.busyS = 12;
    status.packAccess = true;
    return { access: true };
  }, message => notices.push(message), refresh);
  function finish() {
    status.busy = pack.busyS = 0;
    status.packAccess = false;
    sequence.update(live);
  }
  return { bar, flask, info, live, sequence, calls, notices, finish, refuse(reason) { refusal = reason; } };
}

test("les choix du sac suivent les durées, les mains et les portions de chaque poche", () => {
  const { info, bar, flask } = fixture();
  bar.portions = [{ slot: "bag", qty: 1 }, { slot: "shortleft", qty: 1 }];
  flask.untreated = true;
  const [eat, drink, tablet] = packActions(info);
  assert.equal(eat.limit, 1);
  assert.equal(drink.limit, 2);
  assert.match(drink.label, /risque de nausée/);
  assert.equal(tablet.bottle, flask.id);
  assert.equal(tablet.slot, "rear");
  assert.ok(!canAdd([eat], eat));
  assert.ok(canAdd([drink], drink));
  assert.ok(!canAdd([drink, drink], drink));
  const html = inventory(info, "pack", { steps: [eat, drink] });
  assert.match(html, /Enchaîner des actions du sac/);
  assert.match(html, /Barre &lt;miel&gt;/);
  assert.match(html, /Commencer · 2 gestes · 24 s de jeu/);
  assert.match(inventory(info, "pack", { selected: bar.id }), /Sortir et manger/);
  delete flask.retrieveS;
  bar.accessible = false;
  assert.deepEqual(packActions(info), []);
  assert.doesNotMatch(inventory(info, "pack"), /av-sequence/);
});

test("une dose dans le sac vise le bon contenant, même si les deux objets sont enterrés", () => {
  const { info, flask, sequence, live, calls, finish } = fixture();
  const dose = { id: "decathlon-iso-plus-orange", kind: "food", name: "ISO+", slot: "bag", qty: 2, retrieveS: 12 };
  info.pack.items.push(dose, { ...flask, id: "small", capacityMl: 350 });
  const actions = packActions(info);
  const mixes = actions.filter(a => a.id === dose.id);
  assert.equal(mixes.length, 1);
  assert.equal(mixes[0].slot, dose.slot);
  assert.equal(mixes[0].bottle, flask.id);
  assert.ok(!canAdd(mixes, mixes[0]));
  const drink = actions.find(a => a.id === flask.id);
  sequence.start([...mixes, drink], live);
  assert.equal(calls[0].bottle, flask.id);
  dose.qty--;
  flask.drinkName = "ISO+";
  finish();
  assert.equal(calls[1].op, "drink");
  finish();
  delete dose.retrieveS;
  delete flask.drinkName;
  assert.equal(packActions(info).find(a => a.id === dose.id).slot, flask.slot);
});

test("trois gestes distincts sont envoyés un par un après consommation effective", async () => {
  let refreshes = 0;
  const { info, live, sequence, calls, bar, flask, finish } = fixture(() => ++refreshes);
  info.pack.items.push({ id: "pile", kind: "battery", name: "Pile", qty: 2, slot: "bag", retrieveS: 12 });
  const plan = packActions(info);
  sequence.start(plan, live);
  assert.equal(sequence.progress, "1/3");
  assert.equal(sequence.remaining, 2);
  assert.deepEqual(calls, [{ op: "eat", id: bar.id, chainPrev: false, chainNext: true, chainSlot: "rear" }]);
  assert.equal(bar.qty, 2);
  for (let i = 0; i < 10; ++i) sequence.update(live);
  assert.equal(calls.length, 1);
  await Promise.resolve();
  assert.equal(refreshes, 0);
  bar.qty--;
  finish();
  assert.equal(sequence.progress, "2/3");
  assert.deepEqual(calls[1], { op: "drink", id: flask.id, chainPrev: true, chainNext: true, chainSlot: "bag" });
  flask.waterMl -= 150;
  finish();
  assert.equal(sequence.progress, "3/3");
  assert.deepEqual(calls[2], { op: "battery", id: "pile", chainPrev: true, chainNext: false });
  assert.equal(sequence.remaining, 0);
  finish();
  assert.equal(sequence.progress, "");
  await Promise.resolve();
  assert.equal(refreshes, 2);
});

test("arrêt, changement de partie, pause, imprévu et passage technique effacent la suite", () => {
  for (const interrupt of [
    ({ sequence }) => sequence.stop(),
    ({ live }) => { live.runId = "other"; },
    ({ live }) => { live.paused = true; },
    ({ live }) => { live.journal.incident = {}; },
    ({ live }) => { live.quick = { equipment: { handActivity: "En appui" } }; },
    ({ sequence }) => sequence.update(null),
  ]) {
    const f = fixture();
    f.sequence.start(packActions(f.info), f.live);
    interrupt(f);
    f.sequence.update(f.live);
    assert.equal(f.sequence.remaining, 0);
    f.bar.qty--;
    f.finish();
    assert.equal(f.calls.length, 1);
  }
});

test("aucune relance sur échec de consommation, déplacement ou refus du moteur", () => {
  for (const cause of ["stock", "slot", "refusal"]) {
    const { info, live, sequence, calls, notices, bar, flask, finish, refuse } = fixture();
    sequence.start(packActions(info), live);
    if (cause !== "stock") bar.qty--;
    if (cause === "slot") flask.slot = "bag";
    if (cause === "refusal") refuse("Soif insuffisante.");
    finish();
    finish();
    assert.equal(sequence.remaining, 0);
    assert.equal(calls.length, cause === "refusal" ? 2 : 1);
    assert.equal(notices.length, 1);
    assert.match(notices[0], cause === "refusal" ? /Soif insuffisante/ : /Suite interrompue/);
  }
});
