# Mode Trail (US-22)

A runner on the relief, in third person, with two sub-modes:

- **Rejeu** follows a visible track (US-11 GPX or US-12b Coros) at the pace
  of its timestamps, or at an estimated pace when it has none;
- **Course libre** is driven with the keyboard and follows the terrain, with
  a Tobler × 2 speed model and optional snapping to the OSM trails (US-19).

Desktop only (decision 27): no touch, no mobile layout.

## Code map

| Part | File |
| --- | --- |
| Every number of the spec | `crates/pyren3d-terrain/src/trail_mode/spec.rs` |
| Tobler × 2, slope, refusals, one free-run step | `trail_mode/speed.rs` |
| Snapping to the trails | `trail_mode/snap.rs` |
| Replay timeline, stops, gaps, Catmull-Rom, heading, playback | `trail_mode/replay.rs` |
| Animation weights, clip rate, posture rules | `trail_mode/anim.rs` |
| GLB reader (with the outfit's vertex colours), skeleton, blending, foot IK | `trail_mode/glb.rs`, `trail_mode/skeleton.rs` |
| Chase camera | `trail_mode/camera.rs` |
| Keys, layout, texts, settings, replay sun | `trail_mode/keys.rs`, `hud.rs`, `daylight.rs` |
| Frame loop: enter / leave, sub-modes, dock, info | `crates/pyren3d-viewer/src/app_trail.rs` |
| Page: dock, pill, hooks, `localStorage` | `crates/pyren3d-viewer/src/trail_mode.rs`, `trail.css` |
| GPU: skinned runner and its shadow | `crates/pyren3d-viewer/src/runner_gpu.rs`, `runner.wgsl` |
| Vegetation fades around the runner | `vegetation.wgsl` (`veg.runner`), `vegetation_gpu.rs` |

`CameraMode` gained a fourth value, `Trail` (`data-mode="trail"`).

## Entering, leaving, switching

- **R** (`KeyR`, same key in AZERTY and QWERTY) enters the Trail from Carte,
  Vol or Au sol and goes back to the previous mode. Ignored in a text field,
  on auto-repeat and with Ctrl, Alt or Meta.
- The mode pill has a fourth segment « Trail » (decision 22); **G** cycles
  Carte → Vol → Au sol → Trail → Carte. No 1 / 2 / 3 / 4 binding for the
  Trail (decision 23): the existing Digit1 / Digit2 / Digit3 keys are
  unchanged and show « Indisponible en mode Trail » for Digit1 inside the
  Trail (spec keyboard table).
- « Rejouer » ▶ on every row of the Traces panel and in the track card opens
  the Rejeu of that track, shows it if it was hidden and starts playing at
  the end of the transition, from the profile cursor if it was being hovered.
- Entry with at least one visible track: Rejeu, paused, on the active track
  (selected in the panel, else the most recently added visible one), at its
  last playhead of the session, else at the start. Without visible track:
  Course libre and the pill « Aucune trace affichée : Course libre. Affichez
  ou importez une trace (T) pour le Rejeu. » (6 s); the « Rejeu » segment is
  greyed.
- Course libre starts at the walker's place coming from Au sol, else at the
  terrain point at the centre of the screen. A forbidden point (lake, slope
  over 50°, outside the data) moves to the nearest valid point within 50 m,
  else to the nearest trail point.
- Transition: the camera reaches the chase position in 1.2 s (0.4 s with
  `prefers-reduced-motion`); the runner fades in over 0.3 s (dithered).
- Leaving (R, × of the dock, another segment, G): Carte gets an orbit
  centred on the runner, Vol keeps the pose, Au sol puts the walker at the
  runner's place and heading, eye at 1.7 m. Escape keeps its role and does
  not leave the Trail. A search result leaves the Trail for the previous
  mode, then flies as usual. Importing a GPX in the Trail does not frame the
  new track (the camera stays on the runner).
- **B** or the dock's segmented control switch Rejeu ↔ Course libre: the free
  runner starts where the replay runner stands; back to Rejeu, the playhead
  resumes (0.3 s fade). Hiding the active track switches to Course libre in
  place.

## Keys (`KeyboardEvent.code`)

| Action | Code | Context |
| --- | --- | --- |
| Enter / leave the Trail | KeyR | every mode |
| Rejeu ↔ Course libre | KeyB | Trail |
| Play / pause | Space | Trail · Rejeu |
| Multiplier −1 / +1 step | KeyJ / KeyK | Trail · Rejeu |
| −1 % / +1 % of the duration | ArrowLeft / ArrowRight | Trail · Rejeu (a photo card keeps ← → for browsing) |
| Back to the start | Home | Trail · Rejeu |
| Run | KeyW/A/S/D (ZQSD in AZERTY), arrows, Shift | Trail · Course libre |
| Snapping to trails | KeyI | Trail · Course libre |
| Target HR zone −1 / +1 (Z1–Z5) | KeyJ / KeyK | Trail · Réaliste (US-26) |
| Relance (+1 zone, Souffle permitting) | Shift held | Trail · Réaliste |
| Pause (physiological time frozen) | Space | Trail · Réaliste |
| Hide / show the gauges and the dock | KeyU | Trail · Réaliste |
| Autoplay / take the hand back (US-32) | KeyY | Trail · Réaliste |
| End the run: confirmation, X twice ends (US-32) | KeyX | Trail · Réaliste |
| Autoplay multiplier −1 / +1 (US-32) | KeyJ / KeyK | Trail · Réaliste, autoplay only |
| Camera distance | Equal / Minus, wheel | Trail |
| Next mode | KeyG | every mode |
| Unchanged | KeyT, KeyL, KeyV, KeyN, Slash, Escape | Trail |
| « Indisponible en mode Trail » (2 s) | KeyF, KeyH, KeyE, KeyQ, KeyC, Digit1, brackets | Trail |

The Commandes help (`?`) has a Trail section, shown in the Trail; the
movement keys read « ZQSD » or « WASD » after the layout is detected (from
the first `KeyW` / `KeyA` typed, else from the browser language). The
« Changer de mode » line lists the four modes and R.

## Speed model (Course libre, decision 26)

Tobler: `W = 6 · exp(−3.5 · |s + 0.05|)` km/h with `s = tan(slope)` along the
movement, the slope sampled on the DEM at ±1 m and smoothed with a 0.5 s time
constant, then × 2 for a runner (`TRAIL_TOBLER_FACTOR = 2`):

| Slope | km/h | m/s |
| --- | --- | --- |
| 0° | 10.1 | 2.80 |
| −3° (maximum) | 12.0 | 3.33 |
| +10° | 5.4 | 1.51 |
| −10° | 7.7 | 2.14 |
| ≥ +19° or ≤ −24° | floor 3.0 | 0.84 |

Shift × 1.5 (`TRAIL_SHIFT_FACTOR`): 4.2 m/s on the flat, never above 5.0 m/s
(reached only on a gentle descent), 1.26 m/s at the floor. Backward: 50 %.
The runner turns toward the asked direction (relative to the camera) in
0.25 s for a half turn. No jump; Space, E, Q and C do nothing.

Au sol (US-05) is unchanged: 1.4 m/s on the flat, 1.09 m/s at +10°, Shift × 3.

## Limits (Course libre)

- Steeper than 50° along the movement, up or down: the step is refused, the
  runner stands and can turn; pill « Pente trop raide (58°) » or « Pente trop
  raide (58°, descente) » with the accent border, speed 0,0 km/h and the
  slope in orange in the dock.
- Lakes (`natural=water` from the OSM areas of US-21, decision 29, no
  second load): stop at the shore, « Lac : passage impossible ». Streams are
  not areas, so they stay passable.
- Glaciers (`natural=glacier`): pace × 0.7, pill « Glacier · allure × 0,7 ».
  The US-21 névés are visual only.
- Edge of the data: « Limite de la carte ».
- Trees and blocks: no collision (decision 16); they fade around the runner.
- Rejeu: the track is the truth; lakes, glaciers and cliffs are crossed
  without message.

## Snapping to the trails (US-19 ways)

On by default when the Sentiers layer is shown; **I** or the dock switch
toggles it (remembered); greyed with « Sentiers masqués (L) » when L hides
the layer. A way within 8 m attracts the runner (95 % of the offset closed in
0.6 s) and the movement is projected on its tangent. At a fork the branch
closest to the asked heading wins (distance and staying on the same way
weigh in, a segment ending in the direction of travel gives way to the next
one, so chained OSM ways are followed). Pushing more than 35° off the
tangent for 0.5 s detaches; no new attachment for 2 s after that. Dock:
« Sur sentier · T2 » (dot in the US-19 sac_scale colour), « Hors sentier »,
« Accrochage désactivé ».

## Rejeu

- **Path.** The US-11 draped polyline, resampled every metre, interpolated
  with Catmull-Rom; the runner stands on the drawn terrain under that line
  (see Deviations), heading smoothed over 3 s of track (from the point 1.5 s
  before to the one 1.5 s after).
- **Time.** A track is « horodatée » when at least 50 % of its stored points
  have a time and those times increase; points without time between two
  timed ones are interpolated by distance. Otherwise the pace is estimated:
  Tobler × 2 along the track slope (±10 m), no Shift (decision 24); the dock
  shows « Allure estimée (sans horodatage) » and every time with « ≈ ».
- **Speed.** At 1× the recorded speed. Multipliers 0.5×, 1×, 2×, 4×, 8×, 16×,
  32×, 64×, default 1×; J / K and ‹ › step without wrapping.
- **Stops.** Slower than 0.3 m/s for more than 60 s. Real time at 0.5× and 1×
  (runner at rest); from 2× each stop is played in 2 s (or faster when the
  multiplier already does it in less), pill « Arrêt de 18 min · accéléré »
  (3 s); the chronometer moves through the real duration.
- **Gaps.** Two points more than 500 m or 10 min apart: « Signal GPS
  interrompu (340 m) ». Parts outside the DEM (clipped by US-11) are skipped:
  « Hors de la zone couverte ».
- **End.** Runner at rest, paused, « Arrivée · 4:05:12 », ▶ becomes
  « ↺ Rejouer »; no loop.
- **Controls.** Space or ▶ / ❚❚; drag on the playhead; ← / → by 1 %; Home.
  A click on the active track in 3D jumps to its nearest point; a click
  elsewhere recentres the camera. In the Trail a click on the track card's
  profile moves the playhead; the profile cursor follows the runner.
- **Statistics** with the US-11 functions: distance done / total, altitude,
  cumulative D+ (the US-11 5-point median and 5 m hysteresis on the same
  heights, so the end equals the card), pace over the last 30 s of track
  (« 9′45″/km »), signed slope.
- **Rendering.** The active track's part already run keeps the US-11
  opacity, the rest is drawn at 50 %. The tee-shirt takes the track colour.
- **Auto-pauses.** Photo card, Commandes help or search open: pause, resumed
  0.5 s after they close if it was playing. Hidden tab or minimised window:
  pause without resume. The Traces panel (T) does not pause.
- **Photos.** Photos within 30 m of the track get a cyan mark on the dock's
  profile; passing within 30 m shows « Photo · 10 h 42 » for 4 s.
- **Sun (decision 25).** With timestamps, the US-18 sun is set to the
  track's date and time (in 5-minute steps of track time, so the shadow map
  is not redrawn every frame), clamped between one hour after sunrise and
  one hour before sunset; pill « Soleil : heure de la trace ». The pill's
  mode is never changed and the previous light comes back on leaving the
  Rejeu or the Trail.

## Cameras

| | Rejeu | Course libre |
| --- | --- | --- |
| Behind / above the feet | 7 m / 2.2 m | 5.5 m / 2.0 m |
| Aim | torso, 1.3 m | same |
| Vertical field | 55° | same |
| Damping (critical) | 0.35 s position, 0.6 s heading | same |
| Recentring | after 3 s without mouse, never in pause | progressive (1.5 s) while running forward |

Dragging (left button) orbits around the runner, yaw free, pitch −10° to
60°; wheel, + and − set the distance from 3 to 15 m. No pointer lock. N (or
the compass) points north, then the recentring resumes. The camera stays
1.2 m above the DEM and rises on its arc until the torso is in sight.
`prefers-reduced-motion` doubles the dampings and shortens the transitions to
0.4 s. The position damping applies to the camera's offset from the runner,
so even at 64× the runner stays at the chosen distance.

## Runner model and animation

- **Asset:** `crates/pyren3d-viewer/assets/runner.glb` (427 KB), fetched at
  the first entry, parsed by `trail_mode::glb` (a small GLB reader, no glTF
  crate), skinned on the GPU: 25 joint matrices in a 2 KB uniform buffer
  (WebGL2, no storage buffer in the vertex stage).
- **Mesh:** LOD0 7 136 triangles (4 254 vertices, of which the cap 136
  triangles), LOD1 2 536 triangles for the shadow; 4 influences per vertex;
  one material.
- **Trail outfit (US-23):** no texture in the source, so the colours are
  vertex colours (`COLOR_0`, linear RGB in bytes) baked by the build script,
  where the palette is authored: skin `#C99A7A`; shorts `#2B3440` (pelvis,
  and thighs above mid-thigh, 0.70 m in the bind pose); shoes `#E6E9EE` with
  a `#22C7E0` sole (feet and balls, the sole under 3 cm); a cap `#1E2630`.
  The cap is geometry added by the script (a half-ellipsoid fitted over the
  skull and a front brim, 91 vertices on LOD0, 31 on LOD1), skinned to the
  `Head` joint with weight 1. The alpha of `COLOR_0` is the tee-shirt mask
  (torso, collar bones and upper arms): there the shader uses the tee-shirt
  colour, the track colour in Rejeu, `#FF7A3D` in Course libre. Still a
  CC0 derivative of the Quaternius mesh, with no other asset.
- **Clips (in place, 30 fps):** `Idle_Loop`, `Walk_Loop`, `Jog_Fwd_Loop`
  and `Climb_Loop`, the steep climb derived from the walk by the build
  script. Each clip carries its ground speed (`extras.speed_mps`: walk
  0.98 m/s, climb 0.68 m/s, jog 3.67 m/s).
- **Blend:** rest below 0.2 m/s; walk from 0.2 to 2.2 m/s; walk → run from 2.2
  to 2.6 m/s; run beyond. Climb weight `smoothstep(12°, 25°, slope)` taken
  from the walk. Descent steeper than −15°: pelvis 3 cm lower, torso 6°
  straighter. Transitions 0.25 s. Clip rate `v / v_clip` within 0.6–1.8; in
  an accelerated replay the cadence is × min(multiplier, 2) and the feet
  slide beyond (accepted). Above 25 km/h recorded the animation stays a run.
- **Foot IK:** one DEM height read per foot, the pelvis lowered by the lower
  foot's offset, analytic two-bone IK (thigh, calf), the foot tilted onto the
  DEM normal within ±30°. Off from 4× and at rest seen from more than 10 m
  (faded over 0.25 s).
- **Shadow and light:** lit like the US-21 vegetation (sun, sky, bounce,
  haze) and receiving the terrain's cast shadow from the US-18 map. Its own
  shadow is the LOD1 mesh flattened along the sun onto the ground plane under
  it (DEM normal), 42 % dark, drawn after the runner with depth writes so
  overlapping triangles darken once; faded out when the sun is under 2–8°.

## Vegetation fades around the runner (US-21)

The near-camera fade stays. Two fades with the same dithered law are added in
`fs_veg`, from a per-draw uniform (`veg.runner`: torso position, on flag):
around the torso (whole beyond 1.6 m, gone within 0.8 m) and in the cylinder
between the camera and the bust (whole beyond 1.2 m, gone within 0.6 m).
Trees, snags, blocks and impostors fade; scree and névés do not. KeyV and the
density are unchanged.

## Dock and pills

Glass like the other panels (#0E141E at 62 %, 14 px blur), 640 px wide, just
above the mode pill, the bottom status line hidden in the Trail.

- Rejeu: colour dot and track menu (a `<select>` of the visible tracks),
  state (« En pause », « Lecture », « Arrivée »), « Allure estimée » when
  relevant, Rejeu | Course libre, ×; ▶ / ❚❚, elapsed time, playhead on the
  profile silhouette (played part at 80 %, rest at 30 %, grey stops, cyan
  photos), total duration, ‹ multiplier ›; distance, altitude, D+, pace,
  slope.
- Course libre: snapping state and switch, « Maj : courir (× 1,5) », the same
  control and ×; altitude of the last kilometre; speed (« Tobler × 2 »),
  slope, altitude, distance, D+, time; ↺ resets distance, D+ and time.
- Credit line « Coureur : Quaternius (CC0) ».
- Pills at the top centre, 28 px, 2 to 6 s; accent border for refusals.

## Remembered settings

`localStorage["pyrenees3d.trail"]` (JSON): `sousMode` (`rejeu` / `libre`),
`multiplicateur` (index of the multiplier), `accrochage`, `distance` (camera
distance, m). Restored after a reload. The remembered « libre » wins over the
« Rejeu on entry » rule (the user chose it); « rejeu » applies when a track is
visible.

## Debug hooks

- `window.pyren3dTrailInfo()` → JSON: `active`, `submode`, `previous`,
  `multiplier`, `playing`, `ended`, `runner` (`lon`, `lat`, `alt`, `x`, `z`,
  `heading`), `speedMps`, `slopeDeg`, `snapEnabled`, `snapStatus`, `snapped`,
  `sacScale`, `blocked` (`slope-up`, `slope-down`, `lake`, `edge`),
  `glacier`, `anim` (idle / walk / climb / run weights), `ik`,
  `cameraDistance`, `cameraYawOffset`, `fade`, `modelLoaded`, `joints`,
  `track` (`id`, `name`, `timed`, `t`, `duration`, `progress`, `distanceM`,
  `totalM`, `ascentM`, `stops`, `gaps`), `free` (`distanceM`, `ascentM`,
  `timeS`), `sunOverrideMs`, `pill`, `layout`, `physio` (Réaliste only,
  US-25: model readout — `speedMps`, `gait`, `vo2r`, `hr`, `zone`,
  `glycogenFrac`, `vo2maxRatio`, `mTech`, `grade`, `surface`, flags; US-26:
  `targetZone`, `askedZone`, `boost`, `paused`, `session`; never
  broadcast).
- `window.pyren3dTrailSubmode()` → `"rejeu"`, `"libre"` or `"realiste"`;
  with an argument, asks for that sub-mode (US-25).
- `window.pyren3dTrailSet({...})`: any of `enter: true`, `exit: true`,
  `submode: "rejeu" | "libre" | "realiste"`, `track: id`, `multiplier: 8`, `play: bool`,
  `seek: 0..1`, `snap: bool`, `distance: m`, `lon` / `lat` (+ `heading`) to
  place the free runner, and `keys: ["KeyW", "ShiftLeft"], seconds: 5` to hold
  keys for a while (a headless test can make the runner run on a trail).

## Réaliste: mode jeu réaliste (US-26)

The pure part is `crates/pyren3d-terrain/src/physio/session.rs` (effort,
pause, session, bilan, breadcrumb), `physio/compare.rs` (matching and
comparison) and `physio/realiste_ui.rs` (texts and markup); the frame loop
is in `app_trail.rs`.

- **Effort by HR zone** (PO choice 6.4 B). J / K move the target zone
  between Z1 and Z5 (Z2 at entry). The intensity is solved so that the
  *displayed* HR, drift included, sits at the middle of the zone:
  `f = clamp(((HRrest + m_z·(HRmax − HRrest)) / (1 + drift) − HRrest) / (HRmax − HRrest), 0, 1)`.
  Before 15 min, Z2 gives the US-25 reference effort (0,65 VO2R); then the
  drift lowers `f`, so the runner slows down at a constant zone. The US-25
  low-reserve cap and the emptied Souffle (back to the threshold) apply
  after the law.
- **Maj held = relance**: +1 zone (at most Z5) while the Souffle is not
  emptied; emptied, Maj does nothing.
- **Space = pause**: nothing advances (glycogen, drift and recovery clocks,
  Souffle, movement, session time). A card « Pause · Espace pour reprendre »
  offers « Terminer la sortie ».
- **Gauges** (MockJauges) replace the US-25 readout: FC (zone colour),
  zone bars (▲ target, outlined actual, dashed relance), Énergie
  (glycogen %), Allure (min/km, course / marche / arrêt / pause), Souffle
  (only when not full), then the line altitude · pente · VO2 dispo ·
  technicité · surface, the US-25 notes, chrono · distance · D+. U hides the
  dock (the pause card stays).
- **Session and bilan**: a session runs from entering the Réaliste (or the
  last bilan) to leaving it (B, another segment, leaving the Trail, a
  profile change) or « Terminer la sortie » (dock, pause card,
  `pyren3dRealisteEnd()`). The bilan (moving and total time, distance,
  D+ / D− with the US-11 5 m hysteresis, average pace, time per zone, glycogen
  start → end) shows for 8 s, then « Dernière sortie » in the dock reopens it.
  Memory only, last bilan only (PO 6.6 A). A session with less than 1 s of
  movement and 1 m gives no bilan. The next session starts rested.
- **Breadcrumb**: a point every 10 m (position, ground height, distance,
  moving time), at most 16 384 points (beyond, every other point is dropped
  and the step doubles).
- **Comparer à cette trace**: offered for every visible track whose
  polyline the run's first and last points are within 50 m of, with at
  least 80 % of the run's length within a 25 m corridor, and a common
  section of at least 50 m (either direction). Crumbs are projected on the
  track (continuity along it when it passes twice); the view shows altitude
  and pace profiles against the distance along the run, the time gap (run
  moving time − track elapsed time), D+ and average pace of each. Without
  timestamps: altitude only, « Trace sans horodatage ». No score, ranking or
  calibration.
- **Multiplayer**: unchanged by hand; the Réaliste broadcasts like the
  Course libre (paused: speed 0). No HR, zone, energy, effort or pause state
  is sent. US-32: beyond ×1 the autoplay sends one packet of mode
  « autoplay » and then no position.

**US-32** ([`sortie.md`](sortie.md)): the session became a run (Prête / En
cours / En pause / Terminée) whose single 1 s step advances the model by
hand (position every frame, model at 1 Hz) and in the autoplay (Y, ×1 to
×50 along the US-27 route or the active track, chase camera, IK off from ×4,
cadence ×2 at most). The 8 s bilan card is replaced by the bilan screen
(kept until closed, « Dernière sortie » in the dock, one `localStorage`
slot); « Comparer à cette trace » is offered from it (ghost tracks
excluded). Leaving the Réaliste during a run asks first (guard).

Hooks (never broadcast): `pyren3dRealisteInfo()` → JSON `active`,
`paused`, `hudHidden`, `physio` (readout plus `targetZone`, `askedZone`,
`boost`, `souffleEmpty`, `session`), `lastBilan`, `candidates` (track ids),
`card` (`bilan`, `derniere-sortie`, `compare`), `comparison`, `driving`;
`pyren3dRealisteEnd()`; `pyren3dRealisteCompare(trackId)`;
`pyren3dRealisteSet({ zone, pause, boost, seconds, hud, closeCard, drive })`.
`drive: { track, fromM, metres, timeScale }` is a **test hook (dev only)**:
it starts a new session at the track's point and runs the runner along the
track polyline with the real model step, `timeScale` (1–60) simulated
frames per frame, so a headless test can produce a matching run.

## Runner asset: source, licence, rebuild

« Universal Animation Library » (Standard) by **Quaternius**, licence
**CC0 1.0** (public domain dedication; `License.txt` in the pack, and the
pages <https://quaternius.itch.io/universal-animation-library> and
<https://quaternius.com/packs/universalanimationlibrary.html> both state CC0;
decision 28). CC0 needs no attribution; it is credited anyway in the dock,
in `crates/pyren3d-viewer/assets/CREDITS.md` and in the README.

The runtime file is built from `Unreal-Godot/UAL1_Standard.glb` (in-place
version) by `tools/build_runner_glb.mjs`:

```sh
mkdir -p /tmp/runner-tools && cd /tmp/runner-tools && npm init -y
npm install @gltf-transform/core@4 @gltf-transform/functions@4 meshoptimizer
cd -   # repository root
GLTF_TOOLS_DIR=/tmp/runner-tools node tools/build_runner_glb.mjs \
  "path/to/Universal Animation Library[Standard]/Unreal-Godot/UAL1_Standard.glb" \
  crates/pyren3d-viewer/assets/runner.glb
```

The Node packages stay outside the repository. The script keeps Idle, Walk
and Jog, derives Climb from Walk (torso 16° forward, pelvis 4 cm lower, hip
and knee swings at 70 %), shortens the jog's swings to 60 % (the pack's jog
covers 5.9 m/s), drops the 40 finger joints (their weights go to the hand:
25 joints left, under the 48 of the budget), the scale channels and the
constant translation channels, removes the texture coordinates, joins the two
primitives under one material, welds and simplifies with meshoptimizer to
LOD0 (7 000) and LOD1 (2 500), writes each clip's ground speed, then adds
the cap and bakes the outfit colours (US-23, above). The build is
deterministic: the same source gives the same bytes. The native tests
`trail_mode::skeleton::tests::asset_fits_the_budget` (≤ 48 joints,
≤ 8 000 triangles, the four clips, < 1.5 MB) and
`the_trail_outfit_is_baked_in_the_vertex_colours` check the result.

## Deviations from the spec

- **Textures.** The source has no texture, so there is no KTX2 albedo,
  normal or ORM map: one material with the outfit in vertex colours, whose
  alpha is the tee-shirt mask (above). GPU memory is about 0.6 MB.
- **Steep-climb clip.** The pack has none: `Climb_Loop` is derived from
  `Walk_Loop` in the build script (lean, lower pelvis, shorter steps).
- **Jog stride.** The pack's jog is a fast run (5.9 m/s); its swings are cut
  to 60 % so the 0.6–1.8 clip-rate range covers 2.2 to 5 m/s. Sprint is not
  used.
- **Runner shadow.** The US-18 shadow map is one map over the whole drawn
  terrain with metre-scale texels, cached until the sun or the tiles change;
  drawing a 1.8 m runner into it every frame would cost a full redraw and
  stay invisible. The runner's shadow is the LOD1 mesh projected along the
  sun on the local ground plane instead (it can float or sink a little on
  very uneven ground under a low sun). The runner receives the terrain's
  shadow but not the trees' (US-21 trees do not cast into the map either)
  nor its own.
- **Feet height.** The runner stands on the drawn terrain mesh (the same
  triangles as the GPU, as US-21 does for trees) rather than on the
  bilinear DEM, so a coarse mesh (« Économe ») does not hide its legs; in
  Rejeu its horizontal position is the draped line's.
- **Vegetation fades** are per fragment (dithered by distance of each
  fragment to the torso and to the camera–bust segment), not per instance:
  a crown is opened where it would cross the body or the view, the rest of
  the tree stays.
- **Gaps** are found on the stored points, which US-11 simplified at 5 m: a
  long straight stretch is one segment, so a segment over 500 m or 10 min is
  a gap only when its speed is also more than twice off the track's median
  moving speed (`GAP_SPEED_RATIO`). Stops are found on the same points.
- **Stop compression** plays a stop in 2 s from 2×, or faster when the
  multiplier alone is faster (a 60 s stop at 64×).
- **Replay sun** moves in 5-minute steps of track time.
- **32× tile preloading** of the vegetation is not done (tiles come as the
  camera moves, inside the existing 40 ms budget).
- **U (hide the HUD)** does not exist in the app; nothing to extend.
- **G inside the Trail** goes to Carte (the four-mode cycle of decision 22),
  where R and × go back to the previous mode.
- **Entry sub-mode.** A remembered « Course libre » is kept on entry even
  with a visible track (persistence of the sub-mode); otherwise the entry
  rule (Rejeu with a visible track) applies.
- **Track menu** is a native `<select>` (keyboard accessible) rather than a
  custom « ▾ » menu, and the card's « ▶ Rejouer » sits on its own row above
  « Cadrer la trace », « Masquer » and « Supprimer ».
- **Performance** (Iris Xe budget) was not measured here: the checks ran in
  headless Chrome with SwiftShader (1–7 fps).
- **Saved view.** A view saved by the account (US-13) while in the Trail
  restores the Trail mode.

## US-37: destination by click and action panel

In Trail · Réaliste a click (≤ 5 px) poses a provisional pin with its
route and arrival time; « Aller ici » starts the guidance (a US-32
autoplay). The dock's Zone block is the effort slider (Z1–Z5 + Relance), a
rail of actions sits right of the dock. Rejeu and Course libre keep the
US-22 clicks. See [`destination.md`](destination.md).

## US-34: gear in the Réaliste

In the Réaliste only, each frame reads the class and θ of the runner's 2 m
cell (cached) and applies the gear matrix (malus, 0,6 / 1,2 m/s caps,
walking in crampons); a step into a point whose gear is missing is refused
after the US-22 checks (the 50° rule stays first), with the persistent
pill « Crampons requis · glacier 14° » and the HUD line « glacier · 31° ·
crampons aux pieds · piolet au sac » (θ and speed in accent). Course libre
arcade (glacier × 0,7, 50°, névés without effect) and Rejeu are unchanged.
See [`materiel.md`](materiel.md).
