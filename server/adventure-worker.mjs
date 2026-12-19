// One immutable world per process. Never pipeline two players on one pipe
// or resubmit an interrupted command outside the verified journal.
import { spawn as spawnProcess } from "node:child_process";
import { fileURLToPath } from "node:url";
import { checkReply } from "./adventure-protocol.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));
const utf8 = new TextDecoder("utf-8", { fatal: true });
const unavailable = () => Error("Service de simulation Aventure indisponible.");

export function adventurePool({
  spawn = spawnProcess,
  size = 2,
  maxWaiting = 16,
  maxWaitingBytes = 32_000_000,
  maxReplyBytes = 16_000_000,
  timeoutMs = 10_000,
  idleMs = 30_000,
} = {}) {
  const workers = new Set();
  const waiting = [];
  let queuedBytes = 0;
  let closed = false;

  function reject(job) {
    clearTimeout(job.timer);
    job.reject(unavailable());
  }

  function retire(worker) {
    if (!workers.delete(worker)) return;
    clearTimeout(worker.idle);
    if (worker.job) reject(worker.job);
    worker.job = undefined;
    worker.proc.kill("SIGKILL");
    dispatch();
  }

  function receive(worker, chunk) {
    const job = worker.job;
    if (!job || performance.now() >= job.deadline) return retire(worker);
    job.bytes += chunk.length;
    if (job.bytes > maxReplyBytes) return retire(worker);
    const end = chunk.indexOf(10);
    job.chunks.push(chunk);
    if (end < 0) return;
    if (end !== chunk.length - 1) return retire(worker);
    try {
      const bytes = job.chunks.length === 1 ? chunk : Buffer.concat(job.chunks, job.bytes);
      const { sequence, reply } = JSON.parse(utf8.decode(bytes));
      if (sequence !== worker.sequence) return retire(worker);
      checkReply(job.batch, reply);
      if (performance.now() >= job.deadline) return retire(worker);
      clearTimeout(job.timer);
      worker.job = undefined;
      job.resolve(reply);
    } catch {
      return retire(worker);
    }
    worker.idle = setTimeout(() => retire(worker), idleMs);
    worker.idle.unref();
    dispatch();
  }

  function start() {
    const proc = spawn(root + "target/release/adventure", ["--worker"], {
      cwd: root,
      env: {},
      stdio: ["pipe", "pipe", "ignore"],
    });
    const worker = { proc, sequence: 0 };
    workers.add(worker);
    const fail = () => retire(worker);
    proc.on("error", fail).on("exit", fail);
    proc.stdin.on("error", fail);
    proc.stdout
      .on("error", fail)
      .on("close", fail)
      .on("data", (chunk) => receive(worker, chunk));
    // The active job's deadline keeps Node alive. An idle process must
    // not block script shutdown. Rust exits on EOF when the host exits.
    proc.unref?.();
    proc.stdin.unref?.();
    proc.stdout.unref?.();
    return worker;
  }

  function take(index) {
    const [job] = waiting.splice(index, 1);
    queuedBytes -= job.length;
    return job;
  }

  function dispatch() {
    while (!closed && waiting.length) {
      let worker = [...workers].find((w) => !w.job);
      if (!worker && workers.size >= size) return;
      const job = take(0);
      if (performance.now() >= job.deadline) {
        reject(job);
        continue;
      }
      try {
        worker ??= start();
        clearTimeout(worker.idle);
        worker.job = job;
        worker.sequence++;
        worker.proc.stdin.write(job.line);
        job.line = undefined;
      } catch {
        if (worker) retire(worker);
        else reject(job);
      }
    }
  }

  function expire(job) {
    const index = waiting.indexOf(job);
    if (index >= 0) return reject(take(index));
    for (const worker of workers) if (worker.job === job) return retire(worker);
  }

  async function run(batch) {
    const busy = workers.size >= size && [...workers].every((w) => w.job);
    if (closed || (busy && waiting.length >= maxWaiting)) throw unavailable();
    const line = JSON.stringify(batch) + "\n";
    const length = Buffer.byteLength(line);
    if (busy && queuedBytes + length > maxWaitingBytes) throw unavailable();
    const job = {
      ...Promise.withResolvers(),
      batch,
      line,
      length,
      deadline: performance.now() + timeoutMs,
      bytes: 0,
      chunks: [],
    };
    job.timer = setTimeout(() => expire(job), timeoutMs);
    waiting.push(job);
    queuedBytes += length;
    dispatch();
    return job.promise;
  }

  function close() {
    closed = true;
    while (waiting.length) reject(take(0));
    for (const worker of workers) retire(worker);
  }

  return { run, close };
}
