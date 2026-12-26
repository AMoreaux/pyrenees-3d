# Mode Trail (US-22)

On the home screen, choose **Disciplines → Trail** (`#course`) to [prepare a solo run](preparation-course.md).
During a session, switching between Carte and Trail only changes the camera.

- [**Aventure**](aventure-marche.md) (`#aventure`) offers a short approach to La Rencluse
  or a start at La Besurta. Returning players resume their own expedition.
  Steer manually or follow GPS directions. The pace and fatigue come from the
  simulated runner at ×3.25. Sun and weather follow civil time in the massif.
  The notebook holds supplies, equipment, discoveries and expedition history.
- **Itinéraire** (internal key `realiste`) starts automatically after
  preparation. The athlete follows the route while the player manages
  effort, supplies, equipment and decisions.
- **Compétition** follows the shared course and live clock.
- **Rejeu** plays a recorded track separately from these sessions.

Leave the current activity through the menu before choosing another one.
Returning home stores the adventure on this browser.

The standalone Contemplatif mode has been retired. Its old link returns to the menu. References below describe the internal free movement engine still used to load Parenthèses.


## Code map

| Part | File |
| --- | --- |
| Every number of the spec | `crates/pyren3d-terrain/src/trail_mode/spec.rs` |
| Tobler × 2, slope, refusals, one free-run step | `trail_mode/speed.rs` |
| Contemplatif clock, GPS and manual movement | `trail_mode/exploration.rs` |
| Shared guidance and outing counters | `trail_mode/movement.rs` |
| Snapping to the trails | `trail_mode/snap.rs` |
| Replay timeline, stops, gaps, Catmull-Rom, heading, playback | `trail_mode/replay.rs` |
| Animation weights, clip rate, posture rules | `trail_mode/anim.rs` |
| GLB reader (with the outfit's vertex colours), skeleton, blending, foot IK | `trail_mode/glb.rs`, `trail_mode/skeleton.rs` |
| Chase camera | `trail_mode/camera.rs` |
| Keys, layout, texts, settings, replay sun | `trail_mode/keys.rs`, `hud.rs`, `daylight.rs` |
| Frame loop: enter / leave, sub-modes, dock, info | `crates/pyren3d-viewer/src/app_trail.rs` |
| Contemplatif visibility, controls and placement | `crates/pyren3d-viewer/src/app_exploration.rs` |
| Manual physiological step for Aventure and Course | `crates/pyren3d-viewer/src/app_physio_step.rs` |
| Page: dock, pill, hooks, `localStorage` | `crates/pyren3d-viewer/src/trail_mode.rs`, `trail.css` |
| GPU: skinned runner and its shadow | `crates/pyren3d-viewer/src/runner_gpu.rs`, `runner.wgsl` |
| Vegetation fades around the runner | `vegetation.wgsl` (`veg.runner`), `vegetation_gpu.rs` |

`CameraMode` gained a fourth value, `Trail` (`data-mode="trail"`).

## Entering, leaving, switching

- On desktop, the same Carte / Trail switch stays at the top right in
  both views, including Contemplatif with its controls collapsed. Press 1
  for Carte or 2 for Trail. M, R and G toggle the view. While a runner is
  active, Carte is an overhead view of the same session. Leaving a running
  course still requires confirmation.
- « Rejouer » ▶ on every row of the Traces panel and in the track card opens
  the Rejeu of that track, shows it if it was hidden and starts playing at
  the end of the transition, from the profile cursor if it was being hovered.
- Entering Trail without a configured route opens Contemplatif. Mapped lakes allow swimming.
- Contemplatif starts at the current position or the point in the centre
  of the view. Only missing terrain data requires a fallback start.
- Entering Trail takes 1.2 s (0.4 s with `prefers-reduced-motion`). Subsequent
  camera changes take 0.55 s or are immediate with reduced motion.
- B and O open the pack in Course only. Before departure
  they open preparation, during a race they open the live inventory.

## Keys (`KeyboardEvent.code`)

| Action | Code | Context |
| --- | --- | --- |
| Switch between Carte and Trail | M, KeyR or KeyG | Contemplatif, Aventure or Course |
| Select Carte / Trail | Digit1 / Digit2 | Contemplatif, Aventure or Course |
| Cycle runner cameras | KeyC | Contemplatif, Aventure or Course |
| Pause / resume GPS | Space | Contemplatif with an active destination |
| Pack | KeyB / KeyO | Trail · Course |
| Play / pause | Space | Trail · Rejeu |
| Multiplier −1 / +1 step | KeyJ / KeyK | Trail · Rejeu |
| −1 % / +1 % of the duration | ArrowLeft / ArrowRight | Trail · Rejeu |
| Back to the start | Home | Trail · Rejeu |
| Go to a point | Left-click terrain | Trail · Contemplatif or Aventure |
| Stop the approach | Escape, movement keys or Arrêter | Trail · Contemplatif or Aventure |
| Steer | KeyW/A/S/D (ZQSD in AZERTY), arrows | Trail · Contemplatif or Aventure |
| Run faster | Shift | Trail · Contemplatif |
| Snapping to trails | KeyI | Trail · Contemplatif or Aventure |
| Intensity −1 / +1 point | KeyJ / KeyK | Trail · Aventure or Course (US-26) |
| Pause (physiological time frozen) | Space | Trail · Aventure or Course |
| Hide / show the gauges and the dock | KeyU | Trail · Course |
| End the run: confirmation, X twice ends (US-32) | KeyX | Trail · Course |
| Camera distance | Equal / Minus, wheel | Trail |
| Unchanged | KeyT, KeyL, KeyV, KeyN, Slash, Escape | Trail |
| « Indisponible en mode Trail » (2 s) | KeyF, KeyH, KeyE, KeyQ, brackets | Trail |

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
The body turns in 0.25 s for a half turn. Holding a diagonal or a side
key on ZQSD / WASD keeps a straight line. Backward movement on land reverses the gait.
The forward axis stays independent of body rotation and camera lag.
Press **C** to toggle first person.

Au sol (US-05) is unchanged: 1.4 m/s on the flat, 1.09 m/s at +10°, Shift × 3.

## Contemplatif simulation

The viewer chooses the driver once per frame. Contemplatif takes real-time
steering and scaled elapsed time into `WalkFrame`. The native engine advances
the route and counters, reports shore changes and signals when to clear a
finished route. The viewer places the runner on the drawn mesh once per frame.
Aventure and Course keep their physiological steps, equipment checks and
session clocks. All three use the same path guidance and view direction rules.

## Terrain in Contemplatif

- Both manual steering and GPS can cross steep grades and ice without gear.
- In Contemplatif, mapped lake polygons switch the runner to breaststroke
  (0.85 m/s, 1.25 with Shift). Islands and the far shore
  return the runner to land. Trail snapping is suspended in water.
  Réaliste uses a cubic power law, no pole benefit, increased arm load
  and a low effort while treading. Streams mapped as lines remain passable.
- Glaciers (`natural=glacier`) slow the runner to 70% of normal pace.
  The US-21 névés are visual only.
- Edge of the data: « Limite de la carte ».
- Trees and blocks: no collision (decision 16); they fade around the runner.
- Rejeu: the track is the truth; lakes, glaciers and cliffs are crossed
  without message.

## Snapping to the trails (US-19 ways)

In Contemplatif, the visible Sentiers layer paints the local trail network
directly on the ground. Illustré uses the same dirt and packed snow as Course.
Photo blends the tread with the aerial imagery. Distant paths continue beyond
the local terrain mask. The GPS progress line appears only in Carte.

On desktop, Contemplatif and Aventure start in Poursuite, facing the direction of travel.
This also applies when resuming an adventure. In Contemplatif, the
left and right arrows turn the runner even when standing still. In Orbitale
the camera follows the runner’s position but holds its bearing through turns.
Drag to rotate around the runner and scroll to zoom. Libre detaches the camera
and Immersive uses eye level. Mobile starts in Carte.
Carte keeps the simulation running and follows the runner until you pan.
The crosshair resumes tracking. Returning to Trail restores the previous
camera. The map shows completed travel in grey and the remaining route in
orange.

In Contemplatif and Aventure, the map samples the GPS line at most 10 m
apart for display. It keeps one GPU buffer while the route is visible.
Every 2 m of progress, only the crossed segments and the moving split
between grey and orange are updated. Terrain tile arrivals and evictions
refresh affected spans, including while paused. Leaving the map, cancelling
or replacing the route releases the buffer. This display sampling does not
change the path, the movement steps or the finer forecast samples.

In Contemplatif, left-clicking the terrain in either view sets or replaces the
GPS destination. A* compares estimated travel times by direction, grade and
technical difficulty. Access legs connect to the projected points on the
nearest ways. Short local moves up to 40 m can go off trail. If the network
is missing or disconnected, the runner heads directly to the chosen point.
Rivers, lakes and steep slopes are passable. The HUD estimates remaining distance, ascent and time. Steering or
Escape cancels navigation. Shift makes the runner sprint.

Contemplatif estimates time at normal effort, including swimming (0.85 m/s)
and the glacier slowdown. The GPS samples the terrain at most one metre
apart, including between bends. The forecast and the live ascent counter
use terrain heights instead of the visible camera mesh. Both confirm a climb
after a rise above 5 m, follow it to its peak and reset after water. Estimates
can still change in accuracy as finer terrain loads or when sprinting.
Aventure keeps its separate physiological forecast.

Returning to the menu (including browser Back), hiding the tab or leaving
the page suspends movement and the outing clock. In the same loaded viewer,
returning to Contemplatif keeps the position, speed setting and GPS route.
Resume with Space or the GPS control, or pick a new destination. Without a
destination, manual movement requires fresh input. Switching cameras or
opening the map keeps the trip running. Starting another outing clears the
old controls and route. Contemplatif does not save a trip across reloads.

The speed selector starts at ×1 for each new exploration. It accelerates
both manual movement and GPS navigation up to ×50. The timer shows simulated
time, while the GPS estimates how long the trip will take at the selected
rate. Camera controls stay in real time. Changing the view or choosing a new
destination preserves the rate. The setting is independent of solo race
preferences and unavailable in live competitions.

GPS movement splits each frame into intervals of at most 100 ms of
simulated time. When the runner reaches a bend, the next leg uses the
remaining time at its own pace. Duplicate points cost no time. A blocked
leg stops the trip immediately. In Contemplatif, the viewer receives the
reason (refuge wall or map edge) once, even if the remaining intervals
in the frame are spent at rest. The alert is also visible on narrow
screens where the old Trail dock is hidden. The outing clock still counts
the whole frame. On uniform terrain the arrival time is accurate to one
simulation interval, even on densely sampled paths.

In Course, terrain clicks never pin or change a destination, including
before starting. Closing the end-of-run report returns to the main menu.
Reopening a saved report does not change modes.

In Contemplatif, **I** or the dock switch toggles trail
guidance. It is enabled by default and remembered locally. Hiding Sentiers
with **L** suspends it.

Within 0.9 m of an OSM trail, movement follows its tangent when the requested
heading is within 35° of either direction. The runner keeps the lateral
offset and moves only by the distance covered at the current pace. Hold
forward to follow bends through shared vertices. Within 4 m of a fork,
tap left or right while holding forward to select that branch. Without
a choice, the gentlest turn wins with a 15° preference for the same way.
A nearby unconnected switchback cannot take over an active segment.

Crossing at a steeper angle leaves the controls free from the first frame.
Steering away releases guidance immediately and prevents reattachment for
2 s. The separate 8 m tolerance for routing to a pin still applies.

The dock shows « Sur sentier · T2 » (dot in the US-19 sac_scale colour),
« Hors sentier », « Accrochage désactivé » or « Sentiers masqués (L) ».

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
- **Auto-pauses.** Commandes help or search open: pause, resumed
  0.5 s after they close if it was playing. Hiding a desktop tab or minimising
  its window pauses playback until the player resumes. Mobile playback
  automatically continues on return if it was playing before the switch.
  The Traces panel (T) does not pause.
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
| Damping | 0.35 s position, 0.6 s heading | 0.30 s orbit, 0.18 s heading |
| Recentring | after 3 s without mouse, never in pause | after 2 s without dragging, while moving |

In manual mode, left-drag steers immediately, both at rest and in motion.
Right-drag looks around without steering. The horizontal arrows turn at
110°/s, except when choosing a branch while moving forward at a fork.
The lateral letter keys still strafe. The chase
camera looks up to 4 m into a bend and adapts to speed and grade.
Reduced motion disables these adjustments.

In Rejeu and autoplay, left-drag orbits around the runner. Pitch ranges
from −10° to 60°. The wheel, + and − set the distance from 3 to 15 m. No pointer lock. N (or
the compass) points north, then the recentring resumes. The chase camera
keeps at least 1.2 m above the same terrain mesh that supports the runner.
It refines the clearance angle between 2° samples so small changes in slope
do not make the view bounce. The orbit stops at 60° even if a ridge still
hides the torso. During a view change, the camera tracks successive bearings
so a bend across the opposite heading cannot reverse the transition.
`prefers-reduced-motion` doubles heading damping and shortens the transitions to
0.4 s. The position damping applies to the camera's offset from the runner,
so even at 64× the runner stays at the chosen distance.

## Runner model and animation

- **Asset:** `crates/pyren3d-viewer/assets/runner.glb` (427 KB), fetched at
  the first entry, parsed by `trail_mode::glb` (a small GLB reader, no glTF
  crate). The GPU uniform reserves 64 matrices (4 KiB). The asset still
  supplies 25 bones. Slots 25–31 move equipment, 32–55 articulate the hands
  and 56–60 control the eyes, brows, mouth and ponytail.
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
  straighter. In a route simulation or replay, the local runner also opens
  both arms with that transition when the hands are free. On steep hikes the free hands
  alternately approach the rising thigh with the climb weight. Reduced
  motion disables both gestures and pack bounce. Adventure keeps its own
  walking and climbing poses. Transitions 0.25 s. Clip rate `v / v_clip` within 0.6–1.8; in
  an accelerated replay the cadence is × min(multiplier, 2) and the feet
  slide beyond (accepted). Above 25 km/h recorded the animation stays a run.
- Walking, climbing and running share one stride phase. Opposite limbs are
  averaged half a cycle apart before terrain adaptation. Uneven ground can
  still place the feet at different heights.
- **Foot IK:** one DEM height read per foot, the pelvis lowered by the lower
  foot's offset, analytic two-bone IK (thigh, calf), the foot tilted onto the
  DEM normal within ±30°. Off from 4× and at rest seen from more than 10 m
  (faded over 0.25 s).
- **Shadow and light:** lit like the US-21 vegetation (sun, sky, bounce,
  haze) and receiving the terrain's cast shadow from the US-18 map. Its own
  shadow is the LOD1 mesh flattened along the sun onto the ground plane under
  it (DEM normal), 42 % dark, drawn after the runner with depth writes so
  overlapping triangles darken once; faded out when the sun is under 2–8°.

### Blender equipment

Free runs and replays use the [trail vest](refuges.md#la-renclusa-dans-blender)
on desktop and mobile outside swimming. The outfit adds flasks, glasses,
a watch attached to the forearm, cap details and shoes that flex at the
toes. Adventure selects equipment from the inventory. Stowed tools follow
the pack and held tools follow the hands. The new meshes reuse the existing
joint buffer and do not change item weights, capacity or ownership.

In a live Course run, [TrailActions](../crates/pyren3d-viewer/src/trail_actions.rs)
reads successful manual and automatic events, including station stops.
The queue keeps up to four pending actions during accelerated playback.
Restoring a session or watching a ghost skips past actions. A 3D race
broadcast can show the followed runner’s recorded actions during live
viewing or replay. It uses public refill events for other competitors.
Seeking skips past actions, and pausing freezes the active gesture. Food uses the recorded form when the log lacks an
exact product. The race vest uses its own flask and the station cup.

[Adventure](aventure-marche.md#boire-manger-et-se-servir-de-son-équipement)
uses the local pack before a transaction to retain the source pocket,
hand and last serving. Timed access uses the saved simulation clock.
The rig bends down before foot placement, then solves the wrist against
the final head and spine pose. The grip and prop share a single palm
anchor. The [hand rig](../crates/pyren3d-viewer/src/outfit/adventure/grip.rs)
assigns weights to the original vertices when the outfit changes. Twelve
controls per hand follow the wrist, closing around the handle and releasing
it as the action advances. Grip radii approximate each type of item. There
is no individual finger collision solver. Nearby walkers reconstruct the motion
from [public pose codes](aventure-reseau.md#voir-un-autre-marcheur-utiliser-son-sac)
and their own terrain. The movement stream contains no inventory or joint
matrices. Reduced motion suppresses the gesture on the viewing device.

The local [pack and soft flasks](../crates/pyren3d-viewer/src/outfit/adventure/load.rs)
reuse the Blender meshes at nine fill levels. The soft body folds below the
grip while the nozzle stays in place. Adventure measures internal contents.
Course estimates dry volume at 1.6 L/kg, adds stored water and uses a 5 L
fallback for a generic vest. The first two small containers occupy the front
sleeves. Previews and other runners keep their original silhouettes.

The local [effort pose](../crates/pyren3d-viewer/src/effort_pose.rs) follows
leg and cardio fatigue in Adventure and live Course. Up to 10% shorter
steps share their phase with sound, footprints and poles. Foot placement
takes priority at the walking cadence limit. In Adventure the runner can
brace against the rising knee or rest on planted poles. Timed access,
technical terrain and reduced motion take priority over these gestures.

The [sequence editor](../crates/pyren3d-viewer/adventure-sequence.js)
issues ordinary commands one at a time. At each successful handoff the
[animation clock](../crates/pyren3d-viewer/src/outfit/adventure/storage/sequence.rs)
holds the bag on the ground, with the same compartment open if possible.
After 550 ms without a follow-up it returns the pack to the shoulders.
The save and verified input log contain only the individual actions.

The [workshop](../tools/trail.py) builds 19 editable collections in Blender
4.3. Run from the repository root. The first command builds the scene and
exports the parts. After editing and saving the scene, run the second to
export those edits without rebuilding the scene.

```sh
blender -b --factory-startup --python-exit-code 1 -P tools/trail.py -- --save /tmp/Herisson-Trail.blend
blender -b /tmp/Herisson-Trail.blend --python-exit-code 1 -P tools/trail.py -- --bake
```

Author in millimetres with X across, Y forward and Z up. The exporter
converts to indexed Y-up meshes. Keep collection names and origins intact.
The material roles select fixed colour (0), fabric (1), trim (2) or lens
(3). The viewer embeds 18 parts from `src/blender`. The catalogue loads
ten shapes from `gear-parts.js`, including a GPS exclusive to the preview.
Nine shared shapes are checked byte for byte in `gear-models.test.mjs`.
Aid stations place their props when the site is built. At camp, the
lantern, stove and pan are instanced alongside the existing light and steam.

### Portrait and clothes

The [portrait scene](../tools/portrait.py) uses the same dimensions and
axes as the workshop. It adds 1,126 triangles in four editable collections.
The viewer embeds only these collections. The CC0 mannequin, cap, camera,
lights and the 96-frame demonstration stay in the Blender file. Edit at
frame 1 to preserve the bind pose. Roles 1–3 select skin, shaded skin and
brows from the avatar palette. Run both commands from the repository root.

```sh
blender -b --factory-startup --python-exit-code 1 -P tools/portrait.py -- --save /tmp/Herisson-Portrait.blend
blender -b /tmp/Herisson-Portrait.blend --python-exit-code 1 -P tools/portrait.py -- --bake
```

[Expression controls](../crates/pyren3d-viewer/src/outfit/portrait.rs) use
the final head transform. The local runner blinks, breathes harder with
intensity and fatigue, and swings a tied ponytail with the stride. Without
physiology the local expression uses speed. A sip or bite follows the same
clock as the hand and prop, including on detailed remote avatars. The
diorama scales both the face and the target of the gesture. Reduced motion
keeps the neutral expression. No extra pose or health data travels over the
network. Distant silhouettes retain their lightweight mesh.

[Garment parameters](../crates/pyren3d-viewer/src/outfit/garment.rs) describe
the skin, torso, sleeve length, lower garment and hem. The fragment shader
uses undeformed body coordinates to keep a clean boundary across triangles
when an elbow or knee bends. The original scalp also uses bind coordinates
to shape the hairline. A negative colour mask identifies those vertices
without touching the cap. Course and replay keep their dynamic jersey
colours. Gear attached to the body retains its own material.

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
  profile silhouette (played part at 80 %, rest at 30 %, grey stops), total duration, ‹ multiplier ›; distance, altitude, D+, pace,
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
  `sacScale`, `blocked` (`slope-up`, `slope-down`, `wall`, `edge`),
  `glacier`, `anim` (idle / walk / climb / run weights), `ik`,
  `cameraDistance`, `cameraYawOffset`, `fade`, `modelLoaded`, `joints`,
  `track` (`id`, `name`, `timed`, `t`, `duration`, `progress`, `distanceM`,
  `totalM`, `ascentM`, `stops`, `gaps`), `free` (`distanceM`, `ascentM`,
  `timeS`), `sunOverrideMs`, `pill`, `layout`, `physio` (Réaliste only,
  US-25: model readout — `speedMps`, `gait`, `vo2r`, `hr`, `zone`,
  `glycogenFrac`, `vo2maxRatio`, `mTech`, `grade`, `surface`, flags; US-26:
  `targetZone`, `askedZone`, `boost`, `paused`, `session`; never
  broadcast).
- `window.pyren3dTrailSubmode()` is read-only. In Aventure the
  `submode` field of the JSON returned by `window.pyren3dTrailInfo()`
  identifies the activity as `"aventure"`.
- `window.pyren3dTrailSet({...})`: any of `enter: true`, `exit: true`,
  `track: id`, `multiplier: 8` (Replay) or `multiplier: 5` (Contemplatif), `play: bool`,
  `seek: 0..1`, `snap: bool`, `distance: m`, `lon` / `lat` (+ `heading`) to
  place the free runner, and `keys: ["KeyW", "ShiftLeft"], seconds: 5` to hold
  keys for a while (a headless test can make the runner run on a trail).

### Local Contemplatif diagnostics

With the valley open, run these commands in the browser console. Starting
a capture resets the counters. Set the rate first and let one frame run
before measuring a single speed.

```js
const trailPerf = enabled => JSON.parse(window.pyren3dCourse(
  JSON.stringify({ action: "exploration-perf", enabled })
))
window.pyren3dTrailSet({ multiplier: 50 })
```

```js
trailPerf(true)
// Choose a GPS target, open Carte, pause and resume.
console.log(trailPerf())
trailPerf(false)
```

The counters are off by default. Reading leaves them intact. They live in
the current navigation session in memory, without route coordinates, player
identifiers, storage or network calls. Switching to another activity clears
the capture. Outside Contemplatif the command returns `{ enabled: false }`.

- `multiplier` is the current selection, also reported by `pyren3dTrailInfo()`.
  The Contemplatif test control accepts 1, 2, 5, 10, 20 and 50. Other values
  are ignored. Replay keeps its own rates.
- `clock.meanActiveMultiplier` divides simulated seconds by the sum of active
  frame deltas after the viewer's 100 ms cap. It is null before the first
  active frame. Standing still advances the outing clock. GPS pause, sitting
  and suspension each have a separate frame counter. A background tab may
  receive no frames at all.
- `movement` times the local walk. `gps.graph` times graph construction
  (zero builds if already cached), `gps.route` the path query before refuge
  detours, and `gps.profile` the forecast. `lastRoutePoints` and
  `lastProfileSamples` describe the latest route prepared during capture.
- `ribbon.map` measures map updates, including checks with no write.
  `ribbon.redrape` measures terrain updates. `builds`, `progress` and
  `relief` count nonempty writes, segments, largest write in segments and
  payload bytes requested for the GPS ribbon.
- Each timing reports count, last, mean, maximum and total milliseconds on
  the browser thread. Timer resolution may yield zeros. GPU execution and
  overall frame rate require a graphics profiler.

### Automated exploration workloads

The workspace tests run a synthetic flat 10 km route over ten linked ways
with vertices every 2 m. They bound the elevation queries for the graph,
forecast and movement, and the ribbon updates for 100 simulated seconds.
The scenarios compare ×1 at 60 fps with ×50 at 30, 60 and 120 fps, then
hold the GPS paused for 120 frames with stable terrain. The tests check
distance, clock and final geometry. Timing is informational to keep the
same checks reliable across CI machines.

For local timings run the following command twice on the same machine and
compare warm runs with the same build settings. This exercises the native
engine and ribbon calculations without a browser or GPU.

```sh
cargo test --release -p pyren3d-viewer --lib exploration_bench -- --nocapture --test-threads=1
```

## Simulation assumptions and validation

- [Minetti et al.](https://runscribe.com/wp-content/uploads/power/Minetti2002.pdf#page=2)
  report net locomotion cost per metre. Subtract resting oxygen consumption
  before computing speed and project distance onto the horizontal map.
  Keep total metabolic power for heat and fuel. Invert the net equation
  for the threshold pace in the athlete profile, including a synced pace.
- [Uphill gait transitions](https://pubmed.ncbi.nlm.nih.gov/33408254/)
  motivate a lower preferred transition speed uphill. The linear ramp to
  1.3 m/s at 30% grade is a gameplay assumption. The
  [pole walking experiment](https://nicolagiovanelli.com/wp-content/uploads/2022/01/52f25-giovanelli-et-al-ejap-2019.pdf)
  informs the small economy adjustment on steep ascents. Pole unloading,
  braking stress and the effect of arm fatigue need field validation.
- When terrain limits speed, invert the gait curve for that speed before
  computing HR, fuel and high-intensity reserve. Braking still loads the
  legs. Use the athlete's vertical skills from their profile, including
  estimates accepted from COROS or Strava. The
  [altitude study](https://pubmed.ncbi.nlm.nih.gov/16311764/) informs the
  VO₂max adjustment. Do not apply a time-to-exhaustion result as a second
  scaling of high-intensity reserve.
- [Carbohydrate ingestion during exercise](https://pubmed.ncbi.nlm.nih.gov/11641353/)
  does not establish gram-for-gram muscle glycogen sparing. The simulated
  post-absorption pool uses a 480 s time constant and a 70% limit on
  dietary contribution. Both are provisional. The model still combines
  muscle and liver stores, and does not model storage of excess intake.
- Regression tests check model consistency. To measure prediction error,
  freeze the athlete profile before the target run and reserve entire
  activities for evaluation. Report signed and absolute timing errors,
  altitude, surface, weather and initial load. A synthetic GPX round trip
  only validates alignment and arithmetic.

## Réaliste: mode jeu réaliste (US-26)

The pure part is `crates/pyren3d-terrain/src/physio/session.rs` (effort,
pause, session, bilan, breadcrumb), `physio/compare.rs` (matching and
comparison) and `physio/realiste_ui.rs` (texts and markup); the frame loop
is in `app_trail.rs`.

- **Intensity** is a persistent 0–100 command. J / K change it by one point
  in the immersive HUD. The first 20 points enforce walking, capped from
  1.2 to 2 m/s or less when equipment restricts speed. Below 30, the base
  VO₂ reserve fraction ramps from 0.18 to 0.30. Above that it follows the
  slider. Shift adds 0.10 while breath is available in manual mode.
- **Simulation assumptions**. A bounded terrain adjustment `s` combines the
  gradient, technical footing, altitude, carried load, fatigue and pole use.
  Demand is `f + 2 s f (1 − f)` for base fraction `f`. This leaves room to
  accelerate at high settings. Existing supply, water and breath limits
  still apply. The model calculates speed from the resulting power.
  These coefficients tune gameplay and have no clinical validation.
- **Effort** is the current heart rate reserve fraction, clamped to 0–100%.
  The runner's own thresholds determine the zone. Heat and drift can push
  effort up at unchanged intensity. The race planner and the paused strategy
  preview show average effort while moving. The arrival estimate uses a
  separate automatic simulation with the same load and weather.
  Older zone-based ghost exports and reference estimates keep their controller.
- **Fiche athlète** opens the athlete editor before the start. In the race
  use the button under heart rate, energy and water for a read-only snapshot
  with the current heart rate and zone. Each ability runs from 1 to 5.
  Existing profiles start at the neutral setting of 3. No ratings are
  inferred from an athlete’s personal details.
- **Trail abilities** influence the continuous-intensity simulation in
  `physio/performance.rs`. Uphill and downhill endurance modulate leg load
  separately. Downhill endurance also affects eccentric damage. Technique
  affects technical footing cost and mental load. Pole skill requires poles
  in hand. Digestion changes the discomfort threshold. Heat and altitude
  acclimatisation modulate their respective penalties. Long-run endurance
  ramps in between 15 minutes and 3 hours of movement. Recovery speeds
  the decay of the six loads, heart rate recovery and breath recharge.
  These tuning assumptions apply equally to the race and its preview.
  Movement interpolates power between walking and running near the gait
  transition to avoid a speed drop when the running cost is higher.
- **Speed calibration.** After the walk/run interpolation, skills change
  distance per stride at equal power. Grade, leg load, technical footing,
  use of poles and elapsed moving time weight the contributions.
  A heavy stomach, heat strain and depleted breath impose penalties that
  better skills can mitigate. The combined stride change saturates at ±24%.
  The limit applies to this term alone. The engine still models altered
  metabolic cost, VO₂max and fatigue. Braking on descents can reduce the
  terrain ceiling. Equipment limits and walking caps still apply last.
  The 12 km climb at 12% and 65% intensity targets a 12–20% time reduction
  between climbing scores 0 and 100, a game balance choice.
- **Effet des aptitudes sur la vitesse** compares the current step with a
  second calculation at score 50 for all nine skills. Both use the same
  starting fatigue, reserves, intensity, terrain, weather and equipment.
  This isolates instantaneous impact. The comparison never advances time
  and excludes cumulative differences from earlier in the run.
- **Profile storage** includes `aptitudes` in the local profile and the
  consented account row. Migration `20261215190000_aptitudes_trail.sql`
  adds the optional extension with neutral defaults.
  Apply `20261216190000_aptitudes_precision.sql` before publishing the
  0 to 100 sliders. Stored levels 1 to 5 map to scores 0, 25, 50, 75 and
  100. Intermediate scores use increments of 0.04 in storage. Each point
  changes the signed ability coefficient by 0.02. If the account table
  lacks that column, a per-account browser copy preserves the settings
  until the next successful save with the migration installed.
- **Effort réel** opens the breakdown of the latest simulated second. The
  cardiac contributions are signed reserve points. Their sum with the base
  matches the gauge before rounding, including supply limits, drift, heat,
  slope changes and cardiac lag. The movement costs are separate percentages.
  Speed limits can mask an efficiency change.
- **Fatigue** tracks cardiovascular, leg, arm, mental, digestive and thermal
  loads in `physio/performance.rs`. Each approaches a workload-dependent target
  with separate rise and recovery times. An actual stop allows recovery
  while digestion and thermal exposure continue. Pausing freezes all six.
  Lasting eccentric damage remains separate. Live runs, forecasts and ghosts
  in continuous mode update once per simulated second, irrespective of playback.
- **Sac** opens with B or a click. Actions apply to the live layer, tool,
  portion or flask selected. The thermal preview compares outfits at the
  current power and speed. Manual pause blocks actions. Selecting an item
  from the detailed fast-play list releases its automatic pause first.
- **Space = pause**: nothing advances (glycogen, drift and recovery clocks,
  Souffle, movement, session time). A card « Pause · Espace pour reprendre »
  offers « Terminer la sortie ».
- **Gauges** (MockJauges) replace the US-25 readout: FC (zone colour),
  intensity slider and effort gauge, Énergie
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
  elapsed time including simulated stops), at most 16 384 points (beyond, every other point is dropped
  and the step doubles).
- **Comparer à cette trace**: offered for every visible track whose
  polyline the run's first and last points are within 50 m of, with at
  least 80 % of the run's length within a 25 m corridor, and a common
  section of at least 50 m (either direction). Crumbs are projected on the
  track (continuity along it when it passes twice); the view shows altitude
  and pace profiles against distance, elapsed time on both sides, D+ and
  average pace. Time gaps require timestamps and the same direction.
- **Multiplayer**: unchanged by hand; the Réaliste broadcasts like the
  Course libre (paused: speed 0). No HR, zone, energy, effort or pause state
  is sent. US-32: beyond ×1 the autoplay sends one packet of mode
  « autoplay » and then no position.

**US-32** ([`sortie.md`](sortie.md)). A configured route advances in
one-second simulation steps at ×1 to ×50. A runner follows the route at
all times. Confirming an early exit or crossing the finish opens the report.
Closing it returns to the menu.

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
- **Entry sub-mode.** A saved profile or a visible track cannot override
  the activity chosen on the home screen.
- **Track menu** is a native `<select>` (keyboard accessible) rather than a
  custom « ▾ » menu, and the card's « ▶ Rejouer » sits on its own row above
  « Cadrer la trace », « Masquer » and « Supprimer ».
- **Performance** (Iris Xe budget) was not measured here: the checks ran in
  headless Chrome with SwiftShader (1–7 fps).
- **Saved view.** A view saved by the account (US-13) while in the Trail
  restores the Trail mode.

## US-37: destination by click and action panel

Terrain clicks set a GPS destination in Contemplatif and Aventure. During a solo race
or a competition, the action bar controls effort, food, drinks and equipment
while the runner follows the configured route.

## US-34: gear in the Réaliste

In the Réaliste only, each frame reads the class and θ of the runner's 2 m
cell (cached) and applies the gear matrix (malus, 0,6 / 1,2 m/s caps,
walking in crampons); a step into a point whose gear is missing is refused
after the US-22 checks (the 50° rule stays first), with the persistent
pill « Crampons requis · glacier 14° » and the HUD line « glacier · 31° ·
crampons aux pieds · piolet au sac » (θ and speed in accent). Contemplatif
and Rejeu skip these equipment checks.
See [`materiel.md`](materiel.md).
