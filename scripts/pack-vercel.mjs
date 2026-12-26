// Build Output API v3. The native worker and its server modules stay outside static/.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  cpSync,
  chmodSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { join, relative } from "node:path";
import { assetMap, stagePublicAssets } from "./public-assets.mjs";

const dist = process.argv[2] ?? "crates/pyren3d-viewer/dist";
const output = process.argv[3] ?? ".vercel/output";
assert(!existsSync(output), "Use a fresh output directory to avoid publishing stale files");
const html = readFileSync(join(dist, "index.html"), "utf8");
const { version } = JSON.parse(readFileSync(join(dist, "version.json"), "utf8"));
assert(/^[a-f0-9]{24}$/.test(version) && html.includes(`<meta name="app-version" content="${version}">`),
  "Mobile version does not match the viewer");
const wasm = readdirSync(dist).filter((file) => file.endsWith("_bg.wasm") && html.includes(file));
assert.equal(wasm.length, 1, "Expected one main WebAssembly entry point");
for (const file of [
  wasm[0],
  "route-thread.js",
  "route-worker.js",
  "athlete-profile.js",
  "athlete-profile_bg.wasm",
  "route-times.js",
  "route-times_bg.wasm",
  "wing-school.js",
  "wing-school_bg.wasm",
  "sports/wing.js",
  "sports/wing-scene.js",
  "sports/alpine.js",
  "sports/alpine-engine.js",
  "sports/alpine-scene.js",
  "climbing/game.js",
  "climbing/engine.js",
  "climbing/grip.js",
  "climbing/scene.js",
  "startup.js",
  "analytics.js",
  "analytics-dashboard.js",
  "massif.js",
  "public-assets.js",
  "mobile.js",
  "access.js",
  "auth.js",
  "project.js",
  "feedback.js",
  "home.js",
  "parentheses.js",
  "adventure.js",
  "adventure-avatar.js",
  "gear-models.js",
  "gear-parts.js",
  "gear-render.js",
  "adventure-hud.js",
  "adventure-feed.js",
  "adventure-carnet.js",
  "adventure-flight.js",
  "adventure-paraglider.js",
  "adventure-flight-log.js",
  "adventure-navigation.js",
  "adventure-fallback.js",
  "adventure-exploration.js",
  "adventure-measures.js",
  "adventure-ui.js",
  "adventure-inventory.js",
  "adventure-drag.js",
  "adventure-storage.js",
  "adventure-sequence.js",
  "adventure-expeditions.js",
  "assets/refuge-quests.svg",
  "adventure-services.js",
  "assets/refuge-services.svg",
  "adventure-sync.js",
  "adventure-handoff.js",
  "adventure-cloud.js",
  "adventure-cache.json",
  "adventure-party.js",
  "adventure-relay.js",
  "adventure-presence.js",
  "adventure-records.js",
  "adventure-records-board.js",
  "adventure-verified.js",
  "itineraries.js",
  "assets/itineraries.json",
  "athlete.js",
  "heart-zones.js",
  "assets/athlete-cretes.webp",
  "assets/athlete-sommet.webp",
  "assets/strava.svg",
  "assets/coros.png",
  "assets/cretes-panorama.webp",
  ...JSON.parse(readFileSync(join(dist, "assets/home-routes.json"), "utf8")).routes.map(
    ({ id }) => `assets/route-${id}.webp`,
  ),
  "daily-route.js",
  "competition.js",
  "race-catalog.js",
  "race-routes.js",
  "assets/race-trails.json",
  "assets/race-archive.json",
  "bib-account.js",
  "race-avatar.js",
  "race-pack.js",
  "race-props.js",
  "race-light.js",
  "race-weather.js",
  "donnees/catalogue-equipements.v1.json",
  "race-timeline.js",
  "race-preparation.js",
  "competition-api.js",
  "race-stream.js",
  "race-comparison.js",
  "race-journal.js",
  "race-phone.js",
  "race-vitals.js",
  "race-results.js",
  "run-analysis.js",
  "race-live.js",
  "solo-live.js",
  "race-decisions.js",
  "broadcast.js",
  "foley.js",
  "assets/sons/massif.mp3",
  "race-shot.js",
  "race-alerts.js",
  "race-worker.js",
  "pwa.js",
  "assets/app/mark.png",
  "assets/app/logo.webp",
  "assets/app/dawn.svg",
  "assets/app/icon-180.png",
  "assets/app/icon-192.png",
  "assets/app/icon-512.png",
  "race.webmanifest",
  "sport-import.js",
  "coros.js",
  "calibration.js",
  "calibration-panel.js",
  "supabase/functions/_shared/coros/fit.js",
  "supabase/functions/_shared/coros/segments.js",
  "coros-client.js",
  "coros-return.html",
  "strava-return.html",
  "strava-login.html",
  "supabase/functions/_shared/coros/data.js",
  "supabase/functions/_shared/coros/ratings.js",
  "supabase/functions/_shared/coros/population.js",
  "assets/home-routes.json",
  "assets/home-mobile.webp",
  "assets/home-desktop.webp",
  "assets/maladeta.webp",
  "assets/tempestades.webp",
  "assets/navigation.svg",
  "assets/race-avatars.svg",
  "assets/race-choices.svg",
  "assets/race-pack.svg",
  "chrono.js",
  "course.js",
  "course-ui.js",
  "course-pack.js",
  "assets/trails.geojson",
  "assets/waterways.json",
  "water-audio.js",
  "assets/relief.webp",
  "assets/atlas.webp",
  "assets/style-realiste.webp",
]) {
  assert(statSync(join(dist, file)).size > 0, file);
}

// On-demand pilot tiles must be present in production, outside the offline shell.
const pilot = join(dist, "assets/renclusa");
const entries = readFileSync(join(pilot, "tiles.txt"), "utf8").trim().split("\n");
const names = new Set();
for (const row of entries) {
  const match = /^([a-f0-9]{64})  (\d+_-\d+\.bin)$/.exec(row);
  assert(match, "Bad Renclusa tile manifest");
  const [, digest, name] = match;
  const bytes = readFileSync(join(pilot, name));
  assert.equal(bytes.length, 513 * 513 * 3, name);
  assert.equal(createHash("sha256").update(bytes).digest("hex"), digest, name);
  names.add(name);
}
assert.equal(names.size, 23, "Incomplete Renclusa coverage");
assert(names.has("3072_-1664.bin"), "Missing pilot tile");

// MDT05 covers part of the map. Only levels 0 through 4 are full squares.
const tiles = join(dist, "tiles");
const index = JSON.parse(readFileSync(join(tiles, "index.json"), "utf8"));
assert(index.bounds_wgs84.north >= 42.75, "Northern extension missing");
assert.equal(index.max_level, 6);
assert.equal(index.samples, 65);
assert.deepEqual(
  index.detail.levels.map((entry) => entry.level),
  [5, 6],
);
const base = readFileSync(join(dist, "terrain-v2.bin"));
assert.equal(base.toString("ascii", 0, 4), "PYR2");
let offset = 4;
for (let level = 0; level < index.detail.min_level; level++) {
  for (let y = 0; y < 2 ** level; y++) {
    for (let x = 0; x < 2 ** level; x++) {
      const tile = readFileSync(join(tiles, String(level), String(x), y + ".u16"));
      const decoded = Buffer.alloc(tile.length);
      const n = index.samples;
      for (let i = 0; i < n * n; i++) {
        const code = base[offset + i] | (base[offset + n * n + i] << 8);
        const delta = (code >>> 1) ^ -(code & 1);
        const at = (j) => decoded.readUInt16LE(j * 2);
        const left = i % n !== 0;
        const height = delta + (left ? at(i - 1) : 0) + (i >= n ? at(i - n) : 0)
          - (left && i >= n ? at(i - n - 1) : 0);
        decoded.writeUInt16LE(height & 65535, i * 2);
      }
      assert(decoded.equals(tile), "Mismatched base terrain");
      offset += tile.length;
    }
  }
}
assert.equal(base.length, offset);
let count = 0;
for (let level = 0; level <= index.max_level; level++) {
  const edge = 2 ** level - 1;
  const bounds = index.detail.levels.find((entry) => entry.level === level) ?? {
    x_min: 0,
    y_min: 0,
    x_max: edge,
    y_max: edge,
  };
  for (let x = bounds.x_min; x <= bounds.x_max; x++) {
    for (let y = bounds.y_min; y <= bounds.y_max; y++) {
      const file = join(tiles, String(level), String(x), y + ".u16");
      assert.equal(statSync(file).size, 2 * index.samples ** 2, file);
      count++;
    }
  }
}
assert(count >= 4501, "Reduced terrain coverage");

const config = JSON.parse(readFileSync("vercel.json", "utf8"));
// Convert the current named path patterns to Build Output regular expressions.
const routes = [{ src: "^/admin/analytics/?$", status: 307, headers: { Location: "/?admin=analytics" } }];
const cdnDir = process.argv[4];
assert.equal(Boolean(cdnDir), Boolean(assetMap(html)), "Provide a fresh CDN directory for CloudFront builds");
if (cdnDir) assert(!existsSync(cdnDir), "Use a fresh CDN directory");
const staged = cdnDir ? stagePublicAssets(dist, html, cdnDir, routes) : new Set();
routes.push(...config.headers.map(({ source, headers }) => {
  const pattern = source.replace(/\.(json|bin)$/, "\\.$1").replace(/:\w+\(/g, "(");
  assert(!pattern.includes(":"), "Unsupported Vercel route: " + source);
  const src = "^" + pattern + "$";
  new RegExp(src);
  return {
    src,
    headers: Object.fromEntries(headers.map(({ key, value }) => [key, value])),
    continue: true,
  };
}));
routes.push({ handle: "filesystem" });
mkdirSync(output, { recursive: true });
cpSync(dist, join(output, "static"), {
  recursive: true,
  filter: (file) => !file.split("/").pop().startsWith(".") && !staged.has(relative(dist, file)),
});
// Change the worker revision when its public offline resources change.
const worker = join(output, "static", "race-worker.js");
const source = readFileSync(worker, "utf8");
const revision = createHash("sha256");
for (const file of [
  "offline.html", "offline.css", "offline.js", "itineraries.js",
  "assets/itineraries.json", "assets/cretes-panorama.webp", "assets/app/mark.png",
]) {
  revision.update(readFileSync(join(dist, file)));
}
writeFileSync(worker, source.replace("catalogue-v1", revision.digest("hex").slice(0, 16)));

// Keep /api/lidar working for pages cached before the CloudFront switch.
const { base: releaseBase, cdnBase } = await import("../server/lidar.mjs");
const lidar = html.match(/data-lidar="([^"]+)"/)?.[1];
if (lidar?.startsWith("api/lidar?") || lidar === cdnBase) {
  assert(lidar === releaseBase || lidar === cdnBase, "Inconsistent terrain version");
  const fn = join(output, "functions/api/lidar.func");
  mkdirSync(fn, { recursive: true });
  for (const file of ["lidar.mjs", "lidar-index.json"]) cpSync(join("server", file), join(fn, file));
  writeFileSync(join(fn, ".vc-config.json"), JSON.stringify({
    handler: "lidar.mjs",
    runtime: "nodejs24.x",
    architecture: "arm64",
    launcherType: "Nodejs",
    shouldAddHelpers: false,
    maxDuration: 12,
  }));
}
const competition = (process.env.COMPETITION_CLOUD ?? process.env.ANETO_CLOUD) === "1";
if (html.includes('<meta name="aventure-cloud"'))
  assert(competition || process.env.AVENTURE_CLOUD === "1", "Missing expedition API");
if (competition || process.env.AVENTURE_CLOUD === "1") {
  for (const file of ["qrcode.js", "qr-scanner.min.js", "qr-scanner-worker.min.js", "qr-scanner-license.txt"]) {
    assert(existsSync(join(dist, file)), `Missing ${file}. Run npm ci before building the race service`);
  }
  routes.unshift({ src: "^/api/aneto$", dest: "/api/competition" });
  const fn = join(output, "functions/api/competition.func");
  for (const name of competition ? ["aneto", "aneto-140", "aneto-171", "adventure"] : ["adventure"]) {
    const binary = join("target/aarch64-unknown-linux-musl/release", name);
    const elf = readFileSync(binary);
    assert(elf.readUInt32BE(0) === 0x7f454c46 && elf.readUInt16LE(18) === 183, "Expected a Linux ARM64 worker " + name);
    const executable = join(fn, "target/release", name);
    cpSync(binary, executable);
    chmodSync(executable, 0o755);
  }
  // Package the reference DEM used by the headless Aventure simulation.
  const dem = "data/tiles/maladeta";
  cpSync(join(dem, "index.json"), join(fn, dem, "index.json"));
  for (let level = 0; level <= 4; level++) {
    for (let x = 0; x < 2 ** level; x++) {
      for (let y = 0; y < 2 ** level; y++) {
        const file = join(dem, String(level), String(x), y + ".u16");
        cpSync(file, join(fn, file));
      }
    }
  }
  const handler = competition ? "server/cloud.mjs" : "server/adventure.mjs";
  writeFileSync(
    join(fn, ".vc-config.json"),
    JSON.stringify({
      handler,
      runtime: "nodejs24.x",
      architecture: "arm64",
      launcherType: "Nodejs",
      shouldAddHelpers: false,
      maxDuration: 120,
    }),
  );
  for (const path of [
    "server/adventure.mjs",
    "server/adventure-cloud.mjs",
    "server/adventure-protocol.mjs",
    "server/adventure-worker.mjs",
    "server/session.mjs",
    "crates/pyren3d-viewer/project.js",
    "package.json",
  ])
    cpSync(path, join(fn, path));
  if (competition) packageCompetition(fn);
}

function packageCompetition(fn) {
  for (const name of [
    "api",
    "alerts",
    "cloud",
    "competition-cloud",
    "commentary",
    "diagnostics",
    "qualification",
    "live-reads",
    "local-journal",
    "race-access",
    "race-commands",
    "race-engine",
    "race-plan",
    "race-rules",
    "race-views",
    "races",
    "sectors",
    "simulation",
    "competition-worker",
    "worker-contract",
    "simulation-queue",
  ]) {
    cpSync("server/" + name + ".mjs", join(fn, "server/" + name + ".mjs"));
  }
  for (const file of ["aneto.json", "paderna.json"]) {
    cpSync("server/" + file, join(fn, "server/" + file));
  }
  for (const file of [
    "race-avatar.js", "race-catalog.js", "donnees/catalogue-equipements.v1.json",
    "race-routes.js", "itineraries.js", "course-map.js", "public-assets.js",
    "assets/race-trails.json", "assets/race-archive.json", "assets/itineraries.json", "assets/home-routes.json",
  ]) {
    const path = "crates/pyren3d-viewer/" + file;
    cpSync(path, join(fn, path));
  }
  // Only dependencies in the locked production graph. Never include a local .env.
  const packages = JSON.parse(readFileSync("package-lock.json", "utf8")).packages;
  for (const [path, meta] of Object.entries(packages)) {
    if (path.startsWith("node_modules/") && !meta.dev)
      cpSync(path, join(fn, path), {
        recursive: true,
        filter: (file) => !file.split("/").pop().startsWith(".") && !file.endsWith("/node_modules"),
      });
  }
  assert(html.includes("<head>"));
  const page = html.replace("<head>", '<head><meta name="competition-server" content="1">');
  writeFileSync(join(output, "static/index.html"), page);
  // Trunk stamps the offline manifest before we add the competition flag.
  const path = join(output, "static/adventure-cache.json");
  const manifest = JSON.parse(readFileSync(path, "utf8"));
  const entry = manifest.files.find(file => file.path === "/index.html");
  assert(entry, "Missing Aventure entry point");
  entry.sha = createHash("sha256").update(page).digest("hex");
  writeFileSync(path, JSON.stringify(manifest));
}

// Validate the bytes the service worker will actually receive, including query-versioned terrain.
const bundle = JSON.parse(readFileSync(join(output, "static/adventure-cache.json"), "utf8"));
assert.equal(bundle.version, version);
for (const { path, sha, cdn } of bundle.files) {
  const file = path.slice(1).split("?")[0];
  assert.equal(!!cdn, staged.has(file), "Wrong offline origin for " + path);
  const bytes = readFileSync(cdn ? join(cdnDir, sha, file) : join(output, "static", file));
  assert.equal(createHash("sha256").update(bytes).digest("hex"), sha, "Stale Aventure asset: " + path);
}
writeFileSync(join(output, "config.json"), JSON.stringify({ version: 3, routes }));
console.log("Verified " + wasm[0] + " and " + count + " terrain tiles");
