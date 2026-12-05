// Build crates/pyren3d-viewer/assets/runner.glb, the Trail runner (US-22),
// from Quaternius' « Universal Animation Library » (CC0 1.0).
//
// Source: https://quaternius.itch.io/universal-animation-library
//         (also https://quaternius.com/packs/universalanimationlibrary.html)
// File:   Universal Animation Library[Standard]/Unreal-Godot/UAL1_Standard.glb
//         (the in-place version, without root motion)
//
// Run (Node 20+, dependencies kept out of the repository):
//
//   mkdir -p /tmp/runner-tools && cd /tmp/runner-tools && npm init -y
//   npm install @gltf-transform/core@4 @gltf-transform/functions@4 meshoptimizer
//   cd -   # back to the repository root
//   GLTF_TOOLS_DIR=/tmp/runner-tools node tools/build_runner_glb.mjs \
//     "path/to/UAL1_Standard.glb" crates/pyren3d-viewer/assets/runner.glb
//
// `GLTF_TOOLS_DIR` is the directory whose node_modules holds those packages
// (default: the current directory). What it does, in order:
//   1. keeps the clips Idle_Loop, Walk_Loop and Jog_Fwd_Loop, and derives a
//      fourth, Climb_Loop, from Walk_Loop: torso leaned 16° forward, pelvis
//      4 cm lower, hip and knee swings cut to 70 % (shorter steps). The pack
//      has no steep-climb clip. The jog's swings are cut to 60 % (see
//      JOG_STRIDE);
//   2. drops the 40 finger joints (their weights go to the hand), so the skin
//      has 25 joints, and the scale channels and the constant translation
//      channels;
//   3. removes the texture coordinates (there is no texture), joins the two
//      primitives under one material, welds and simplifies with meshoptimizer
//      to LOD0 (≤ 7 000 triangles) and LOD1 (≈ 2 500, for the shadow);
//   4. stores each clip's ground speed (m/s, measured on the planted foot)
//      in the animation extras (`speed_mps`), for the clip rate v / v_clip.
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import path from 'node:path';

const toolsDir = path.resolve(process.env.GLTF_TOOLS_DIR || '.');
const requireFrom = createRequire(path.join(toolsDir, 'package.json'));
const load = (name) => import(pathToFileURL(requireFrom.resolve(name)).href);
const { NodeIO } = await load('@gltf-transform/core');
const { weld, simplifyPrimitive, joinPrimitives, prune, dedup, resample } = await load('@gltf-transform/functions');
const { MeshoptSimplifier } = await load('meshoptimizer');

const [src, dst] = process.argv.slice(2);
if (!src || !dst) {
  console.error('usage: node tools/build_runner_glb.mjs UAL1_Standard.glb runner.glb');
  process.exit(1);
}
const KEEP = ['Idle_Loop', 'Walk_Loop', 'Jog_Fwd_Loop'];
const LOD0_TRIANGLES = 7000;
const LOD1_TRIANGLES = 2500;
const CLIMB_LEAN_DEG = 16;
const CLIMB_PELVIS_DROP_M = 0.04;
const CLIMB_STRIDE = 0.7;
// The pack's jog covers about 5.9 m/s; shorter swings bring it near a trail
// runner's 3 to 4 m/s, so the clip rate v / v_clip stays inside 0.6–1.8.
const JOG_STRIDE = 0.6;

// --- quaternion helpers ([x, y, z, w]) -------------------------------------
const qmul = (a, b) => [
  a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
  a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
  a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
  a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
];
const qinv = (q) => [-q[0], -q[1], -q[2], q[3]];
const qnorm = (q) => { const l = Math.hypot(...q) || 1; return q.map((v) => v / l); };
const qaxis = (axis, deg) => { const h = (deg * Math.PI) / 360; const s = Math.sin(h); return [axis[0] * s, axis[1] * s, axis[2] * s, Math.cos(h)]; };
const qrot = (q, v) => { const p = qmul(qmul(q, [v[0], v[1], v[2], 0]), qinv(q)); return [p[0], p[1], p[2]]; };
const qslerp = (a, b, t) => {
  let d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
  if (d < 0) { b = b.map((v) => -v); d = -d; }
  if (d > 0.9995) return qnorm(a.map((v, i) => v + (b[i] - v) * t));
  const th = Math.acos(d); const s = Math.sin(th);
  const wa = Math.sin((1 - t) * th) / s; const wb = Math.sin(t * th) / s;
  return a.map((v, i) => v * wa + b[i] * wb);
};

await MeshoptSimplifier.ready;
const io = new NodeIO();
const doc = await io.read(src);
const root = doc.getRoot();
const byName = (name) => root.listNodes().find((n) => n.getName() === name);

// --- 1. clips ---------------------------------------------------------------
for (const anim of root.listAnimations()) {
  if (KEEP.includes(anim.getName())) continue;
  for (const c of anim.listChannels()) c.dispose();
  for (const sampler of anim.listSamplers()) sampler.dispose();
  anim.dispose();
}
const channel = (anim, node, path) =>
  anim.listChannels().find((c) => c.getTargetNode() === node && c.getTargetPath() === path);

function cloneAnimation(anim, name) {
  const out = doc.createAnimation(name);
  for (const c of anim.listChannels()) {
    const s = c.getSampler();
    const sampler = doc.createAnimationSampler()
      .setInput(s.getInput())
      .setOutput(s.getOutput().clone())
      .setInterpolation(s.getInterpolation());
    out.addSampler(sampler);
    out.addChannel(doc.createAnimationChannel().setTargetNode(c.getTargetNode()).setTargetPath(c.getTargetPath()).setSampler(sampler));
  }
  return out;
}

const walk = root.listAnimations().find((a) => a.getName() === 'Walk_Loop');
const climb = cloneAnimation(walk, 'Climb_Loop');
{
  const rootNode = byName('root');
  const pelvis = byName('pelvis');
  const spine = byName('spine_01');
  // Global rotation above the pelvis (Armature × root), static.
  let above = [0, 0, 0, 1];
  for (let n = rootNode; n; n = n.getParentNode()) above = qmul(n.getRotation(), above);
  const lean = qaxis([1, 0, 0], CLIMB_LEAN_DEG); // +X is the model's left: head toward +Z
  const pelvisRot = channel(climb, pelvis, 'rotation').getSampler().getOutput();
  const spineRot = channel(climb, spine, 'rotation').getSampler().getOutput();
  for (let i = 0; i < spineRot.getCount(); i++) {
    const k = Math.min(i, pelvisRot.getCount() - 1);
    const gp = qmul(above, pelvisRot.getElement(k, []));
    const q = spineRot.getElement(i, []);
    spineRot.setElement(i, qnorm(qmul(qmul(qmul(qinv(gp), lean), gp), q)));
  }
  // Pelvis lower: in the root frame Z is up.
  const pelvisPos = channel(climb, pelvis, 'translation').getSampler().getOutput();
  for (let i = 0; i < pelvisPos.getCount(); i++) {
    const p = pelvisPos.getElement(i, []);
    pelvisPos.setElement(i, [p[0], p[1], p[2] - CLIMB_PELVIS_DROP_M]);
  }
  }
// Shorter steps: hip and knee swings pulled toward their mean.
function shortenStride(anim, factor) {
  for (const name of ['thigh_l', 'thigh_r', 'calf_l', 'calf_r']) {
    const out = channel(anim, byName(name), 'rotation').getSampler().getOutput();
    let mean = [0, 0, 0, 0];
    const first = out.getElement(0, []);
    for (let i = 0; i < out.getCount(); i++) {
      let q = out.getElement(i, []);
      if (q[0] * first[0] + q[1] * first[1] + q[2] * first[2] + q[3] * first[3] < 0) q = q.map((v) => -v);
      mean = mean.map((v, j) => v + q[j]);
    }
    mean = qnorm(mean);
    for (let i = 0; i < out.getCount(); i++) out.setElement(i, qslerp(mean, out.getElement(i, []), factor));
  }
}
shortenStride(climb, CLIMB_STRIDE);
shortenStride(root.listAnimations().find((a) => a.getName() === 'Jog_Fwd_Loop'), JOG_STRIDE);

// --- 2. joints --------------------------------------------------------------
const skin = root.listSkins()[0];
const oldJoints = skin.listJoints();
const isFinger = (name) => /^(index|middle|pinky|ring|thumb)_/.test(name);
const handOf = (node) => { let n = node; while (n && !/^hand_/.test(n.getName())) n = n.getParentNode(); return n; };
const kept = oldJoints.filter((j) => !isFinger(j.getName()));
const remap = oldJoints.map((j) => kept.indexOf(isFinger(j.getName()) ? handOf(j) : j));
if (remap.some((i) => i < 0)) throw new Error('joint remap failed');
const oldIbm = skin.getInverseBindMatrices();
const ibm = new Float32Array(kept.length * 16);
kept.forEach((j, i) => ibm.set(oldIbm.getElement(oldJoints.indexOf(j), []), i * 16));
for (const prim of root.listMeshes()[0].listPrimitives()) {
  const J = prim.getAttribute('JOINTS_0');
  const W = prim.getAttribute('WEIGHTS_0');
  const joints = new Uint8Array(J.getCount() * 4);
  const weights = new Float32Array(W.getCount() * 4);
  for (let v = 0; v < J.getCount(); v++) {
    const j = J.getElement(v, []);
    const w = W.getElement(v, []);
    const acc = new Map();
    for (let k = 0; k < 4; k++) if (w[k] > 0) acc.set(remap[j[k]], (acc.get(remap[j[k]]) || 0) + w[k]);
    const list = [...acc.entries()].sort((a, b) => b[1] - a[1]).slice(0, 4);
    const sum = list.reduce((s, e) => s + e[1], 0) || 1;
    list.forEach(([ji, wi], k) => { joints[v * 4 + k] = ji; weights[v * 4 + k] = wi / sum; });
  }
  J.setArray(joints);
  W.setArray(weights);
  prim.setAttribute('TEXCOORD_0', null).setAttribute('TEXCOORD_1', null);
}
for (const j of oldJoints) skin.removeJoint(j);
for (const j of kept) skin.addJoint(j);
skin.setInverseBindMatrices(doc.createAccessor('ibm').setType('MAT4').setArray(ibm).setBuffer(root.listBuffers()[0]));
for (const anim of root.listAnimations()) {
  for (const c of anim.listChannels()) {
    const node = c.getTargetNode();
    const path = c.getTargetPath();
    let drop = isFinger(node.getName()) || path === 'scale';
    if (!drop && path === 'translation' && node.getName() !== 'pelvis') {
      const out = c.getSampler().getOutput();
      const rest = node.getTranslation();
      drop = true;
      for (let i = 0; i < out.getCount(); i++) {
        const p = out.getElement(i, []);
        if (Math.hypot(p[0] - rest[0], p[1] - rest[1], p[2] - rest[2]) > 1e-3) { drop = false; break; }
      }
    }
    if (drop) { c.getSampler().dispose(); c.dispose(); }
  }
}
for (const j of oldJoints) if (isFinger(j.getName())) j.dispose();

// --- 3. mesh ----------------------------------------------------------------
const mesh = root.listMeshes()[0];
const material = root.listMaterials()[0].setName('M_Runner').setBaseColorFactor([0.8, 0.8, 0.8, 1]);
for (const prim of mesh.listPrimitives()) prim.setMaterial(material);
const joined = joinPrimitives(mesh.listPrimitives());
for (const prim of mesh.listPrimitives()) prim.dispose();
mesh.addPrimitive(joined);
for (const m of root.listMaterials()) if (m !== material) m.dispose();
await doc.transform(weld());
const triangles = (prim) => prim.getIndices().getCount() / 3;
// A deep copy for LOD1: clone() shares primitives and accessors.
const lodMesh = doc.createMesh('Mannequin_LOD1');
{
  const prim = mesh.listPrimitives()[0];
  const copy = doc.createPrimitive().setMaterial(material).setIndices(prim.getIndices().clone());
  for (const semantic of prim.listSemantics()) copy.setAttribute(semantic, prim.getAttribute(semantic).clone());
  lodMesh.addPrimitive(copy);
}
const simplifyTo = (prim, target) => {
  let error = 0.002;
  for (let i = 0; i < 40 && triangles(prim) > target; i++) {
    simplifyPrimitive(prim, { simplifier: MeshoptSimplifier, ratio: target / triangles(prim), error, lockBorder: false });
    error *= 1.3;
  }
};
simplifyTo(mesh.listPrimitives()[0], LOD0_TRIANGLES);
simplifyTo(lodMesh.listPrimitives()[0], LOD1_TRIANGLES);
const meshNode = root.listNodes().find((n) => n.getMesh() === mesh);
const lodNode = doc.createNode('Mannequin_LOD1').setMesh(lodMesh).setSkin(skin);
meshNode.getParentNode().addChild(lodNode);

// --- 4. tidy, clip speeds ---------------------------------------------------
await doc.transform(resample({ tolerance: 1e-4 }), prune({ keepLeaves: true }), dedup());

// Forward kinematics of a clip at time t: world position of a node.
function sampleChannel(c, t) {
  const s = c.getSampler(); const input = s.getInput(); const out = s.getOutput();
  const n = input.getCount();
  let i = 0;
  while (i < n - 1 && input.getScalar(i + 1) <= t) i++;
  if (i >= n - 1) return out.getElement(n - 1, []);
  const t0 = input.getScalar(i); const t1 = input.getScalar(i + 1);
  const u = t1 > t0 ? (t - t0) / (t1 - t0) : 0;
  const a = out.getElement(i, []); const b = out.getElement(i + 1, []);
  return c.getTargetPath() === 'rotation' ? qslerp(a, b, u) : a.map((v, k) => v + (b[k] - v) * u);
}
function worldPos(anim, node, t) {
  const chain = [];
  for (let n = node; n; n = n.getParentNode()) chain.unshift(n);
  let pos = [0, 0, 0]; let rot = [0, 0, 0, 1];
  for (const n of chain) {
    let tr = n.getTranslation(); let r = n.getRotation();
    const ct = channel(anim, n, 'translation'); if (ct) tr = sampleChannel(ct, t);
    const cr = channel(anim, n, 'rotation'); if (cr) r = sampleChannel(cr, t);
    const off = qrot(rot, tr);
    pos = pos.map((v, k) => v + off[k]);
    rot = qmul(rot, r);
  }
  return pos;
}
for (const anim of root.listAnimations()) {
  const duration = Math.max(...anim.listSamplers().map((s) => s.getInput().getMax([])[0]));
  let speed = 0;
  if (anim.getName() !== 'Idle_Loop') {
    // Planted foot: the lower ball, its backward slide is the ground speed.
    const steps = 120; const dt = duration / steps; const samples = [];
    for (const side of ['l', 'r']) {
      const ball = byName(`ball_${side}`);
      for (let i = 0; i < steps; i++) {
        const a = worldPos(anim, ball, i * dt); const b = worldPos(anim, ball, (i + 1) * dt);
        samples.push({ y: a[1], v: -(b[2] - a[2]) / dt });
      }
    }
    samples.sort((a, b) => a.y - b.y);
    const low = samples.slice(0, Math.floor(samples.length * 0.25)).map((s) => s.v).sort((a, b) => a - b);
    speed = low[Math.floor(low.length / 2)];
  }
  anim.setExtras({ speed_mps: Math.round(speed * 100) / 100, duration_s: Math.round(duration * 1000) / 1000 });
  console.log(`clip ${anim.getName()}: ${duration.toFixed(3)} s, ${anim.listChannels().length} channels, ground speed ${speed.toFixed(2)} m/s`);
}
root.getAsset().generator = 'tools/build_runner_glb.mjs (Pyrénées 3D) from Quaternius UAL1_Standard.glb, CC0 1.0';
root.getAsset().extras = { license: 'CC0 1.0', author: 'Quaternius', source: 'https://quaternius.itch.io/universal-animation-library' };
await io.write(dst, doc);
console.log(`LOD0 ${triangles(mesh.listPrimitives()[0])} triangles, ${mesh.listPrimitives()[0].getAttribute('POSITION').getCount()} vertices`);
console.log(`LOD1 ${triangles(lodMesh.listPrimitives()[0])} triangles`);
console.log(`joints ${skin.listJoints().length}: ${skin.listJoints().map((j) => j.getName()).join(' ')}`);
