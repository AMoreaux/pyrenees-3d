// Fixed local workload with the release binary and Maladeta tiles. Compare
// complete responses, including the private save. Timings are informational.
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { adventurePool } from "../server/adventure-worker.mjs";
import { checkReply, protocol } from "../server/adventure-protocol.mjs";

function cold(batch) {
  return new Promise((resolve, reject) => {
    const child = execFile(
      "target/release/adventure",
      [],
      {
        timeout: 10000,
        maxBuffer: 16000000,
        env: {},
      },
      (error, stdout) => (error ? reject(error) : resolve(stdout)),
    );
    child.stdin.on("error", reject);
    child.stdin.end(JSON.stringify(batch) + "\n");
  }).then((text) => {
    const reply = JSON.parse(text);
    checkReply(batch, reply);
    return reply;
  });
}

async function timed(run, batch, times) {
  const start = performance.now();
  const reply = await run(batch);
  times.push(performance.now() - start);
  assert(!reply.error, reply.error);
  return reply;
}

function stats(times) {
  times.sort((a, b) => a - b);
  return [0.5, 0.95].map((p) => times[Math.ceil(p * times.length) - 1].toFixed(2)).join(" / ");
}

let starts = 0;
const pool = adventurePool({
  spawn(...args) {
    starts++;
    return spawn(...args);
  },
});
try {
  const players = Array.from({ length: 10 }, (_, i) => ({
    protocol,
    trip: "bench-" + i,
    now: 1797700126500,
    team: 1,
    roster: "solo",
    line: i % 2 ? "start:besurta-sentier" : "parking:way/1530149422",
    inputs: [],
  }));
  const rows = await Promise.all(players.map(pool.run));
  for (const [i, row] of rows.entries()) {
    assert(!row.error, row.error);
    assert.equal(JSON.parse(row.saved).trip, players[i].trip);
  }
  const fresh = [],
    reused = [];
  for (let wave = 0; wave < 5; wave++) {
    const inputs = rows.map(({ display, inventory, saved }, i) => {
      const [x, y] = display.position;
      return {
        ...players[i],
        line: null,
        now: players[i].now + (wave + 1) * 3500,
        previous: saved,
        inventory,
        inputs: Array.from({ length: 11 }, (_, j) => ({
          aim: [x + (j + 1) * 0.45, y],
          effort: 60 + i,
          boost: false,
        })),
      };
    });
    const expected = await Promise.all(inputs.map((b) => timed(cold, b, fresh)));
    // A refused order must not replace the next player's checkpoint.
    assert((await pool.run({ ...inputs[0], inputs: [{ unknown: true }] })).error);
    const actual = await Promise.all(inputs.map((b) => timed(pool.run, b, reused)));
    assert.deepEqual(actual, expected);
    rows.splice(0, rows.length, ...actual);
  }
  assert.equal(starts, 2);
  console.log("50 lots identiques, processus neufs puis réutilisés [p50 / p95 en ms]");
  console.log("50 démarrages", stats(fresh));
  console.log(starts, "démarrages, terrain déjà chargé", stats(reused));
} finally {
  pool.close();
}
