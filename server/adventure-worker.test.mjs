import test from "node:test";
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { PassThrough } from "node:stream";
import { adventurePool } from "./adventure-worker.mjs";

const batch = { protocol: 1, inputs: [], previous: null };
const unavailable = /simulation Aventure indisponible/;
function setup(t, options = {}) {
  const processes = [];
  function spawn(path, args, { env }) {
    assert.match(path, /\/release\/adventure$/);
    assert.deepEqual(args, ["--worker"]);
    assert.deepEqual(env, {});
    const proc = Object.assign(new EventEmitter(), {
      stdin: new PassThrough(),
      stdout: new PassThrough(),
      kill() {
        this.killed = true;
      },
      sent() {
        return JSON.parse(this.stdin.read());
      },
      reply(sequence, error = "refus") {
        this.stdout.write(JSON.stringify({ sequence, reply: { protocol: 1, error } }) + "\n");
      },
    });
    processes.push(proc);
    return proc;
  }
  const pool = adventurePool({ spawn, size: 1, ...options });
  t.after(() => pool.close());
  return { ...pool, processes };
}

test("deux moteurs à la demande, une commande à la fois et une file FIFO bornée", async (t) => {
  const { run, processes } = setup(t, { size: 2, maxWaiting: 2 });
  assert.equal(processes.length, 0);
  const jobs = ["a", "b", "c", "d"].map((trip) => run({ ...batch, trip }));
  await assert.rejects(run(batch), unavailable);
  assert.equal(processes.length, 2);
  const [a, b] = processes;
  assert.equal(a.sent().trip, "a");
  assert.equal(b.sent().trip, "b");
  b.reply(1, "B");
  assert.equal((await jobs[1]).error, "B");
  assert.equal(b.sent().trip, "c");
  a.reply(1, "A");
  assert.equal((await jobs[0]).error, "A");
  assert.equal(a.sent().trip, "d");
  b.reply(2, "C");
  a.reply(2, "D");
  assert.deepEqual(
    (await Promise.all(jobs)).map((r) => r.error),
    ["A", "B", "C", "D"],
  );
  assert.equal(processes.length, 2);
});

test("une réponse UTF-8 peut traverser deux lectures, un doublon tardif invalide le processus", async (t) => {
  const { run, processes } = setup(t);
  const first = run(batch);
  const [p] = processes;
  const bytes = Buffer.from('{"sequence":1,"reply":{"protocol":1,"error":"été"}}\n');
  const i = bytes.indexOf("é") + 1;
  p.stdout.write(bytes.subarray(0, i));
  p.stdout.write(bytes.subarray(i));
  assert.equal((await first).error, "été");
  const second = run(batch);
  p.reply(1);
  await assert.rejects(second, unavailable);
  assert(p.killed);
});

test("panne, sortie invalide ou trop longue, aucune réémission et reprise isolée du lot suivant", async (t) => {
  const { run, processes } = setup(t, { maxReplyBytes: 128 });
  for (const fail of [
    (p) => p.emit("exit", 1),
    (p) => p.emit("error", Error("secret")),
    (p) => p.stdin.emit("error", Error("secret")),
    (p) => p.stdout.emit("error", Error("secret")),
    (p) => p.stdout.end("incomplet"),
    (p) => p.stdout.write("secret\n"),
    (p) => p.stdout.write(Buffer.from('{"sequence":1,"reply":{"protocol":1,"error":"\xff"}}\n', "latin1")),
    (p) => p.stdout.write("é".repeat(65)),
    (p) => p.stdout.write("{}\n{}\n"),
    (p) => p.stdout.write('{"sequence":1,"reply":{"protocol":1}}\n'),
  ]) {
    const first = run({ ...batch, trip: "one" });
    const p = processes.at(-1);
    const second = run({ ...batch, trip: "two" });
    assert.equal(p.sent().trip, "one");
    fail(p);
    await assert.rejects(first, unavailable);
    assert(p.killed);
    const next = processes.at(-1);
    assert.notEqual(p, next);
    p.emit("exit", 1);
    assert.equal(next.sent().trip, "two");
    next.reply(1, "second");
    assert.equal((await second).error, "second");
    next.emit("exit", 0);
  }
});

test("attente, délai total et inactivité sont bornés", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { run, processes } = setup(t, {
    timeoutMs: 100,
    idleMs: 50,
    maxWaitingBytes: Buffer.byteLength(JSON.stringify(batch)) + 1,
  });
  const first = run(batch);
  const [old] = processes;
  await assert.rejects(run({ ...batch, previous: "12345" }), unavailable);
  t.mock.timers.tick(20);
  const second = run(batch);
  t.mock.timers.tick(80);
  await assert.rejects(first, unavailable);
  assert(old.killed);
  assert.equal(processes.length, 2);
  t.mock.timers.tick(20);
  await assert.rejects(second, unavailable);
  const third = run(batch);
  processes[2].reply(1);
  await third;
  t.mock.timers.tick(50);
  assert(processes[2].killed);
});

test("la fermeture refuse les travaux actifs, en attente et futurs", async (t) => {
  const { run, close, processes } = setup(t);
  const jobs = [run(batch), run(batch)];
  close();
  assert(processes[0].killed);
  for (const job of [...jobs, run(batch)]) await assert.rejects(job, unavailable);
  assert.equal(processes.length, 1);
});

test("une réponse après l’échéance ne lance pas un autre lot déjà expiré", async (t) => {
  let now = 0;
  t.mock.method(performance, "now", () => now);
  const { run, processes } = setup(t, { timeoutMs: 1000 });
  const first = run(batch);
  const waiting = run(batch);
  now = 1001;
  processes[0].reply(1);
  await assert.rejects(first, unavailable);
  await assert.rejects(waiting, unavailable);
  assert.equal(processes.length, 1);
  assert(processes[0].killed);
});

test("une erreur de lancement laisse la place libre pour la commande suivante", async (t) => {
  let attempts = 0;
  const { run } = setup(t, {
    spawn() {
      attempts++;
      throw Error("secret");
    },
  });
  await assert.rejects(run(batch), unavailable);
  await assert.rejects(run(batch), unavailable);
  assert.equal(attempts, 2);
});
