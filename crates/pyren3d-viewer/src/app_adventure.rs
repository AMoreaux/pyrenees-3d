//! Local Aventure session. Keep the Course profile, pack, run and replay
//! independent. Movement still goes through the manual Sortie substeps.
use super::{
    now_s, ui, App, CameraMode, FreeRunner, FreeStats, ManualInput, Params, Physio, RunKeys,
};
use crate::adventure_playback::{BackgroundWalk, Playback};
use crate::bivouac::Evening;
use pyren3d_terrain::aventure::{self, pack::Pack, Checkpoint, Journey};
use pyren3d_terrain::aventure_atlas::{
    cartography::{visible, Viewpoint},
    distance,
    records::HOSPICE_POS,
    Atlas, Book, FirstApproach, Site, CELL_M, FIRST_HUT,
};
use pyren3d_terrain::ravitaillement::saisons::Etat;
use serde_json::{json, Value};

#[path = "app_adventure_actions.rs"]
mod actions;
#[path = "app_adventure_fall.rs"]
mod fall;
#[path = "app_adventure_itinerary.rs"]
mod itinerary;
#[path = "app_adventure_observe.rs"]
mod observe;
#[path = "app_paraglider.rs"]
mod paraglider;
#[path = "app_adventure_presence.rs"]
pub(in crate::app) mod presence;
#[path = "app_adventure_records.rs"]
mod records;

type Reply = Result<Value, &'static str>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::app) struct Avatar {
    pub id: String,
    pub name: String,
    pub female: bool,
    pub skin: u8,
    pub hair: u8,
    pub style: u8,
    pub beard: bool,
    pub shorts: u8,
    pub cap: bool,
    pub approach: bool,
    // Existing saves only distinguish trailhead from parking.
    #[serde(rename = "nearHut")]
    pub near_hut: bool,
    pub hospice: bool,
}

impl Avatar {
    fn parse(value: &Value) -> Result<Self, &'static str> {
        let mut a: Self = if value.is_null() {
            Self::default()
        } else {
            serde_json::from_value(value.clone()).map_err(|_| INVALID)?
        };
        if a.name.trim().is_empty() {
            a.name = "Aventurier".to_string();
        }
        if a.id.is_empty() {
            a.id = crate::tracks::new_uuid();
        }
        if a.id.len() > 80
            || a.name.chars().count() > 24
            || a.name.chars().any(|c| c.is_control())
            || a.skin > 5
            || a.hair > 5
            || a.style > 3
            || a.shorts > 5
        {
            return Err(INVALID);
        }
        Ok(a)
    }
}

// Publish confirmed actions only. Shop previews and restores never pass
// through this channel, even if they change the displayed balance.
fn feed(kind: &str, name: &str, amount: u64) {
    publish_feed(json!({"kind":kind,"name":name,"amount":amount}));
}

fn publish_feed(data: serde_json::Value) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let init = web_sys::CustomEventInit::new();
    init.set_detail(&wasm_bindgen::JsValue::from_str(&data.to_string()));
    if let Ok(event) = web_sys::CustomEvent::new_with_event_init_dict("adventure-feed", &init) {
        let _ = window.dispatch_event(&event);
    }
}

fn notify(name: &str) {
    if let (Some(w), Ok(e)) = (web_sys::window(), web_sys::Event::new(name)) {
        let _ = w.dispatch_event(&e);
    }
}
use pyren3d_terrain::sortie::clock::Accumulator;
use pyren3d_terrain::sortie::sim::SimWeather;
use pyren3d_terrain::{aventure::climate, weather::Choice};
use serde::{Deserialize, Serialize};

const STORAGE: &str = "pyren3d.aventure.v1";
const INVALID: &str = "Sauvegarde Aventure illisible. La copie locale est conservée.";
const UNAVAILABLE: &str =
    "Stockage local indisponible. Autorise le stockage pour jouer en Aventure.";
const SAVE_DELAY: f64 = 15.;

/// Session-only visual state. No inventory, replay, or checkpoint fields.
#[derive(Clone, Copy)]
pub(in crate::app) struct CampPreview {
    pub(in crate::app) kit: aventure::pack::CampView,
    pub(in crate::app) origin: [f64; 2],
    pub(in crate::app) allowed: bool,
    back: &'static str,
    camera: pyren3d_terrain::trail_mode::camera::ChaseCamera,
}

// Session-only. Never persist verified progress into the personal passport.
struct Verification {
    inputs: Vec<Value>,
    achievements: std::collections::BTreeSet<String>,
}

type SavedWalk = (Vec<[f64; 2]>, String);

pub(in crate::app) struct Adventure {
    wing: Option<paraglider::Pilot>,
    flight_result: Option<String>,
    flight_summary: bool,
    climb_order: Option<aventure::ClimbOrder>,
    // Local control only. Reloading always restores the ordinary pitch at
    // the simulated position, never a hand placement or a frozen interface.
    manual_pitch: Option<f64>,
    climbing_trial: Option<Box<aventure::climbing::Trial>>,
    pub(in crate::app) suspended: Option<SavedWalk>,
    under_canvas: bool,
    pub(in crate::app) dream: Option<crate::parenthese::Journey>,
    pub(in crate::app) wake: Option<crate::adventure_clock::CampWake>,
    pub(in crate::app) morning: Option<crate::adventure_clock::CampWake>,
    pub(in crate::app) evening: Option<Evening>,
    pub(in crate::app) departure: Option<crate::bivouac::Departure>,
    pub(in crate::app) fire: crate::bivouac::CampFire,
    pub(in crate::app) preview: Option<CampPreview>,
    pub(in crate::app) clock: crate::adventure_clock::AdventureClock,
    pub(in crate::app) physio: Physio,
    pub(in crate::app) playback: Playback,
    pub(in crate::app) background_walk: BackgroundWalk,
    pub(in crate::app) ridge: Option<crate::adventure_camera::Ridge>,
    pub(in crate::app) ground_follow: crate::adventure_camera::GroundFollow,
    pub(in crate::app) slope_framing: crate::adventure_camera::SlopeFraming,
    pub(in crate::app) panorama: crate::adventure_camera::Panorama,
    pub(in crate::app) gait: pyren3d_terrain::trail_mode::anim::AdventureGait,
    pub(in crate::app) walk_contacts: pyren3d_terrain::trail_mode::skeleton::WalkContacts,
    pub(in crate::app) footprints: crate::footprints::Footprints,
    pub(in crate::app) spindrift: crate::adventure_spindrift::Spindrift,
    pub(in crate::app) fall: Option<fall::Motion>,
    pub(in crate::app) wind_brace: f32,
    pub(in crate::app) ledge: crate::adventure_ledge::Ledge,
    pub(in crate::app) scramble: crate::adventure_scramble::Scramble,
    pub(in crate::app) scree: crate::adventure_scree::Scree,
    pub(in crate::app) powder: crate::adventure_powder::Powder,
    /// Skinned head transform shared by the headlamp and cold breath.
    pub(in crate::app) head: Option<glam::Mat4>,
    pub(in crate::app) breath: crate::adventure_breath::Breath,
    pub(in crate::app) wet_step: Option<usize>,
    pub(in crate::app) climbing_step: bool,
    pub(in crate::app) poles: crate::adventure_poles::Poles,
    pub(in crate::app) storage: crate::outfit::StorageClock,
    pub(in crate::app) gestures: crate::adventure_gestures::Gestures,
    pub(in crate::app) encounter: crate::adventure_encounter::Encounter,
    pub(in crate::app) journey: Journey,
    pub(in crate::app) pack: Pack,
    pub(in crate::app) book: Book,
    pub(in crate::app) avatar: Avatar,
    pub(in crate::app) atlas: Atlas,
    earned_ranks: [u8; 9],
    announced: std::collections::BTreeSet<String>,
    unlocked: std::collections::BTreeSet<String>,
    last_survey: Option<[f64; 2]>,
    pub(in crate::app) approach: Option<FirstApproach>,
    pub(in crate::app) sight: Option<&'static str>,
    // A meeting point is transient, never a resumable destination.
    pub(in crate::app) rendezvous: Option<String>,
    pub(in crate::app) follow: Option<crate::adventure_follow::Follow>,
    pub(in crate::app) people: presence::People,
    pub(in crate::app) party: aventure::Party,
    trip_id: String,
    // Ephemeral orders for an explicitly enabled, online attempt.
    orders: Option<Verification>,
    revision: u32,
    pub(super) notice: String,
    save_error: Option<&'static str>,
    acc: Accumulator,
    until_save: f64,
    key: String,
    previous: Option<String>,
    previous_weather: Choice,
    previous_snap: bool,
}

impl Adventure {
    fn waiting_for_move(&self) -> bool {
        self.manual_pitch.is_some_and(|limit| {
            self.journey
                .rock_ascent_fraction(&self.physio.run)
                .unwrap_or_default()
                >= limit
        })
    }

    pub(in crate::app) fn dream_remaining(&self) -> f64 {
        (self.journey.rest_remaining().unwrap_or_default() - 8.).max(0.)
    }

    // Signed seconds around the cut from the sleep clock to the wake clock.
    // Leaving the film explicitly keeps the ordinary camp camera until dawn.
    pub(in crate::app) fn tent_seconds(&self) -> Option<f64> {
        if let Some(wake) = self.wake {
            return (wake.elapsed < crate::adventure_clock::CampWake::INSIDE
                && self.pack.coffee_progress().is_none())
            .then_some(wake.elapsed);
        }
        if !(self.under_canvas || self.dream.is_some()) || self.journey.waiting() {
            return None;
        }
        self.journey.camp_sleep()?;
        let left = self.journey.rest_remaining()?;
        (self.under_canvas || self.dream_remaining() == 0.).then_some(-left)
    }

    pub(in crate::app) fn take_camp_dream(&mut self) -> Option<crate::parenthese::Journey> {
        let mut dream = self.dream.take()?;
        let (stage, elapsed) = self.journey.camp_sleep()?;
        if self.journey.waiting() || self.journey.distress_cause(&self.physio.run).is_some() {
            return None;
        }
        dream.seek(crate::parenthese::tales::camp_excerpt(stage, elapsed).1);
        dream.paused = self.playback.paused() || ui::page_hidden();
        Some(dream)
    }
}

#[derive(Serialize, Deserialize)]
struct LocalSave {
    #[serde(default)]
    format: u8,
    #[serde(default)]
    rules: u8,
    #[serde(default)]
    trip_id: String,
    #[serde(default)]
    saved_s: f64,
    #[serde(default)]
    journey: Option<Journey>,
    #[serde(default)]
    pack: Pack,
    #[serde(default)]
    book: Book,
    #[serde(default)]
    avatar: Avatar,
    simulation: Checkpoint,
    runner: FreeRunner,
    stats: FreeStats,
    pending_m: f64,
    boost: bool,
    gps: Option<SavedWalk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    suspended: Option<SavedWalk>,
    snap: bool,
}

fn storage() -> Result<web_sys::Storage, &'static str> {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .ok_or(UNAVAILABLE)
}

enum ReturnToHut {
    Call,
    Death,
}

impl Adventure {
    fn finish_suspended_route(&mut self) {
        self.suspended.take_if(|(path, name)| {
            path.last()
                .is_some_and(|&end| self.book.finished_route(&self.atlas, name, end))
        });
    }
}

impl App {
    fn check_adventure(&self, s: &LocalSave) -> Result<(), &'static str> {
        if s.format > 2
            || s.rules > 1
            || !s.book.plan.valid()
            || !self.bounds.contains(s.runner.x, s.runner.y)
            || s.pending_m < 0.
            || s.journey.as_ref().is_some_and(|j| !j.rest_matches(&s.pack))
            || (s.pack.camped() && s.book.indoors)
            || ((s.pack.camped() || s.book.indoors) && s.gps.is_some())
            || s.gps.is_some() != s.runner.target.is_some()
            || s.suspended.as_ref().is_some_and(|(path, _)| {
                path.len() < 2 || path.iter().any(|p| !self.bounds.contains(p[0], p[1]))
            })
            || s.gps.as_ref().is_some_and(|(path, _)| {
                path.len() < 2
                    || path.first() != Some(&[s.runner.x, s.runner.y])
                    || path.last() != s.runner.target.as_ref()
                    || path.iter().any(|p| !self.bounds.contains(p[0], p[1]))
            })
        {
            return Err(INVALID);
        }
        Ok(())
    }

    fn adventure_start(
        &self,
        now: f64,
        weather: SimWeather,
        [x, y]: [f64; 2],
    ) -> (super::Sortie, FreeRunner) {
        let runner = FreeRunner::new(x, y, 105.);
        (
            aventure::start([x, y, self.trail_ground(x, y)], now, weather),
            runner,
        )
    }

    pub(in crate::app) fn join_adventure(&mut self, creation: &Value) -> Result<(), &'static str> {
        if self.trail.adventure.is_some() {
            return Ok(());
        }
        let key = crate::store::account_key(STORAGE);
        let previous = storage()?.get_item(&key).map_err(|_| UNAVAILABLE)?;
        let saved = previous
            .as_deref()
            .map(serde_json::from_str::<LocalSave>)
            .transpose()
            .map_err(|_| INVALID)?;
        let now = climate::game_time(js_sys::Date::now() / 1000.);
        let weather = climate::simulation(now);
        let mut acc = Accumulator::default();
        let mut stats = FreeStats::default();
        let mut gps = None;
        let mut suspended = None;
        let mut pending_m = 0.;
        let mut boost = false;
        let mut snap = true;
        let mut avatar = Avatar::parse(creation)?;
        let mut trip_id = crate::tracks::new_uuid();
        let mut journey = Journey::new_adventure();
        let mut pack = Pack::default();
        let mut book = Book::default();
        let (run, runner) = if let Some(s) = saved {
            self.check_adventure(&s)?;
            acc = s.simulation.accumulator();
            stats = s.stats;
            pending_m = s.pending_m;
            boost = s.boost;
            gps = s.gps;
            suspended = s.suspended;
            snap = s.snap;
            if !s.trip_id.is_empty() {
                trip_id = s.trip_id;
            }
            if !s.avatar.id.is_empty() {
                avatar = Avatar::parse(&json!(s.avatar))?;
            }
            let mut run = aventure::restore(s.simulation, now, weather).ok_or(INVALID)?;
            journey = s.journey.unwrap_or_else(|| Journey::from_run(&run));
            if journey.on_climb()
                && (pending_m != 0.
                    || gps.is_some()
                    || s.book.indoors
                    || run
                        .samples
                        .last()
                        .is_none_or(|last| [last.x, last.y] != [s.runner.x, s.runner.y]))
            {
                return Err(INVALID);
            }
            if !journey.valid(&run) {
                return Err(INVALID);
            }
            journey.resume_progression();
            journey.resume_events();
            pack = s.pack;
            pack.resume_inventory(&mut run)?;
            book = s.book;
            let mut runner = s.runner;
            [runner.x, runner.y] = book.resume_position([runner.x, runner.y]);
            (run, runner)
        } else {
            avatar.hospice = true;
            self.adventure_start(now, weather, HOSPICE_POS)
        };
        if self.mode == CameraMode::Trail {
            self.set_mode(self.trail.previous);
        }
        self.clear_guide();
        self.keys.clear();
        let mut physio = Physio::from_run(0, run);
        physio.pending_m = pending_m;
        physio.boost = boost;
        let projection = &self.layout.projection;
        self.trail.adventure = Some(Adventure {
            wing: None,
            flight_result: None,
            flight_summary: false,
            climb_order: None,
            manual_pitch: None,
            climbing_trial: None,
            clock: crate::adventure_clock::AdventureClock::new(
                projection.center_lat_deg,
                projection.center_lon_deg,
            ),
            physio,
            acc,
            playback: Default::default(),
            background_walk: Default::default(),
            fire: Default::default(),
            suspended,
            under_canvas: false,
            dream: None,
            wake: None,
            morning: None,
            evening: None,
            departure: None,
            preview: None,
            ridge: None,
            ground_follow: Default::default(),
            slope_framing: Default::default(),
            panorama: Default::default(),
            gait: Default::default(),
            walk_contacts: Default::default(),
            footprints: Default::default(),
            spindrift: Default::default(),
            fall: None,
            wind_brace: 0.,
            ledge: Default::default(),
            scramble: Default::default(),
            scree: Default::default(),
            powder: Default::default(),
            head: None,
            breath: Default::default(),
            wet_step: None,
            climbing_step: false,
            poles: Default::default(),
            storage: Default::default(),
            gestures: Default::default(),
            encounter: Default::default(),
            earned_ranks: journey.earned_ranks().map(|(_, rank)| rank),
            announced: journey.achievements().clone(),
            unlocked: journey.achievements().clone(),
            journey,
            pack,
            party: presence::restore_party(&avatar.id),
            avatar,
            book,
            trip_id,
            orders: None,
            atlas: Atlas::default(),
            last_survey: None,
            approach: None,
            rendezvous: None,
            follow: None,
            people: presence::People::default(),
            sight: None,
            revision: 0,
            notice: String::new(),
            save_error: None,
            key,
            previous,
            until_save: SAVE_DELAY,
            previous_weather: self.weather.meteo.choice,
            previous_snap: self.trail.snapper.enabled,
        });
        self.trail.snapper.enabled = snap;
        self.weather.meteo.choice = Choice::Live;
        self.trail.autoplay = false;
        self.trail.enter_at = Some((runner.x, runner.y, runner.heading));
        self.trail.enter_valley = true;
        self.switch_mode(CameraMode::Trail);
        self.trail.free = runner;
        self.trail.stats = stats;
        self.trail_place_free();
        if let Some((line, name)) = gps {
            self.nav_start(self.refuge_state.walls.route(line), name);
        }
        self.start_adventure_camera();
        crate::discover::load();
        self.adventure_catalogue();
        if let Err(error) = self.write_adventure() {
            self.detach_adventure();
            self.switch_mode(self.trail.previous);
            return Err(error);
        }
        notify("adventure-checkpoint");
        Ok(())
    }

    pub(in crate::app) fn leave_adventure(&mut self, discard: bool) -> Result<(), &'static str> {
        if let Some(a) = self.trail.adventure.as_mut() {
            a.playback = Playback::Paused;
            if !discard {
                self.write_adventure()?;
                notify("adventure-checkpoint");
            }
            self.detach_adventure();
            self.switch_mode(self.trail.previous);
        }
        Ok(())
    }

    pub(super) fn detach_adventure(&mut self) {
        if let Some(a) = self.trail.adventure.take() {
            self.seat = None;
            self.weather.meteo.choice = a.previous_weather;
            self.weather.realiste = None;
            self.trail.snapper.enabled = a.previous_snap;
            self.trail.stats = FreeStats::default();
        }
    }

    // Keep only the first interrupted path. Subsequent clicks are detours,
    // not replacements for the remaining bends of a loop or recorded track.
    pub(in crate::app) fn remember_walk(&mut self) -> bool {
        let Some(a) = self.trail.adventure.as_mut() else {
            return false;
        };
        if a.rendezvous.is_some() || a.suspended.is_some() || self.nav.name == "À vue" {
            return false;
        }
        let Some(line) = self.trail.walk.resume_line(&self.trail.free) else {
            return false;
        };
        a.suspended = Some((line, self.nav.name.clone()));
        true
    }

    pub(in crate::app) fn interrupt_walk(&mut self) {
        let active = self.trail.free.target.is_some() && self.trail.adventure.is_some();
        if active {
            self.remember_walk();
        }
        self.stop_walk();
        if active {
            self.save_adventure();
        }
    }

    pub(in crate::app) fn resume_walk(&mut self) -> Result<(), &'static str> {
        let here = [self.trail.free.x, self.trail.free.y];
        let (remaining, name) = self
            .trail
            .adventure
            .as_ref()
            .and_then(|a| a.suspended.clone())
            .ok_or("Aucun itinéraire en attente.")?;
        let join = remaining[0];
        let mut path = if distance(here, join) <= 1. {
            vec![here]
        } else if distance(here, join) <= 80. {
            self.refuge_state.walls.route(vec![here, join])
        } else {
            self.discovery_path_from(here, join)?.0
        };
        path.extend(remaining.into_iter().skip(1));
        self.start_walk(self.refuge_state.walls.route(path), name)?;
        let a = self.trail.adventure.as_mut().unwrap();
        if a.playback.paused() {
            a.playback.toggle();
        }
        Ok(())
    }

    pub(in crate::app) fn cancel_suspended_walk(&mut self) -> Result<(), &'static str> {
        let old = self
            .trail
            .adventure
            .as_mut()
            .and_then(|a| a.suspended.take());
        if let Err(message) = self.write_adventure() {
            self.trail.adventure.as_mut().unwrap().suspended = old;
            return Err(message);
        }
        Ok(())
    }

    pub(in crate::app) fn save_adventure(&mut self) {
        if let Err(message) = self.write_adventure() {
            if let Some(a) = self.trail.adventure.as_mut() {
                a.playback = Playback::Paused;
            }
            ui::show_pill(message, 8., true, now_s());
        }
    }

    fn write_adventure(&mut self) -> Result<(), &'static str> {
        self.persist_adventure(None)
    }

    fn persist_adventure(
        &mut self,
        route: Option<(&[[f64; 2]], &str)>,
    ) -> Result<(), &'static str> {
        let result = self.store_adventure(route);
        if let Some(a) = self.trail.adventure.as_mut() {
            a.save_error = result.err();
            if result.is_err() {
                a.playback = Playback::Paused;
                notify("adventure-unsaved");
            }
        }
        result
    }

    fn store_adventure(&mut self, route: Option<(&[[f64; 2]], &str)>) -> Result<(), &'static str> {
        let trail = &mut self.trail;
        let Some(a) = trail.adventure.as_mut() else {
            return Ok(());
        };
        let store = storage()?;
        // Never overwrite a newer copy from a different tab.
        if store.get_item(&a.key).map_err(|_| UNAVAILABLE)? != a.previous {
            return Err("Partie modifiée dans un autre onglet. Rouvre Aventure pour reprendre.");
        }
        let mut runner = trail.free;
        let gps = if let Some((line, name)) = route {
            let mut walk = pyren3d_terrain::trail_mode::speed::WalkPath::default();
            walk.start(&mut runner, line.to_vec());
            walk.resume_line(&runner).map(|p| (p, name.to_owned()))
        } else if a.rendezvous.is_some() {
            runner.target = None;
            None
        } else {
            trail
                .walk
                .resume_line(&runner)
                .map(|p| (p, self.nav.name.clone()))
        };
        let snapshot = LocalSave {
            format: 2,
            rules: 1,
            saved_s: js_sys::Date::now() / 1000.,
            trip_id: a.trip_id.clone(),
            journey: Some(a.journey.clone()),
            pack: a.pack.clone(),
            book: a.book.clone(),
            avatar: a.avatar.clone(),
            simulation: aventure::save(&a.physio.run, &a.acc),
            runner,
            stats: trail.stats.clone(),
            pending_m: a.physio.pending_m,
            boost: a.physio.boost,
            gps,
            suspended: a.suspended.clone(),
            snap: trail.snapper.enabled,
        };
        let value = serde_json::to_string(&snapshot).map_err(|_| INVALID)?;
        store
            .set_item(&a.key, &value)
            .map_err(|_| "Échec de la sauvegarde. Vérifie l’espace disponible.")?;
        a.previous = Some(value);
        a.until_save = SAVE_DELAY;
        notify("adventure-saved");
        Ok(())
    }

    // Resolve every visit on the shared, always-loaded terrain. Fine
    // tiles, camera zoom and a telephone's rendering budget may all differ.
    fn adventure_catalogue(&mut self) {
        let Some(a) = self.trail.adventure.as_mut() else {
            return;
        };
        let places = self.discover.places.as_deref().unwrap_or_default();
        if !self.refuge_state.loaded
            || (!a.atlas.sites.is_empty()
                && (places.is_empty() || a.atlas.sites.iter().any(|s| s.family == "col")))
        {
            return;
        }
        let mut layout = self.layout.clone();
        layout.max_level = self.relief.base_max();
        a.atlas = Atlas::build(
            &layout.projection,
            &self.bounds,
            &self.peaks,
            &self.refuge_state.refuges,
            places,
            |[x, y]| pyren3d_terrain::ground_height(&layout, &self.heights, x, y).map(f64::from),
        );
        a.atlas.refresh_route_name(&mut self.nav.name);
        if let Some((_, name)) = &mut a.suspended {
            a.atlas.refresh_route_name(name);
        }
        a.finish_suspended_route();
        // Old saves may have visited publicly named summits without a known entry.
        a.book.known.extend(
            a.atlas
                .sites
                .iter()
                .filter(|s| a.journey.visited(&s.id))
                .map(|s| s.id.clone()),
        );
        a.last_survey = None;
        if a.book.indoors
            && a.book
                .shelter_access(&a.atlas, [self.trail.free.x, self.trail.free.y])
                .is_none()
        {
            a.book.indoors = false;
        }
        a.revision += 1;
    }

    fn adventure_checkpoint(&mut self) {
        if let Some(a) = self.trail.adventure.as_mut() {
            a.revision = a.revision.wrapping_add(1);
            a.announce_unlocks();
            for (previous, (name, rank)) in a.earned_ranks.iter_mut().zip(a.journey.earned_ranks())
            {
                if rank > *previous {
                    feed("rank", &format!("{name} · {rank}"), 0);
                }
                *previous = rank;
            }
            let badges = a.journey.achievements();
            if badges.len() != a.announced.len() {
                let mut count = a
                    .journey
                    .guide_progress()
                    .saturating_sub(badges.difference(&a.announced).count());
                for title in badges.difference(&a.announced) {
                    count += 1;
                    publish_feed(json!({"kind":"badge","name":title,"amount":0,
                        "count":count,"target":Journey::GUIDE_TARGET,"promotion":Journey::promotion(count)}));
                }
                a.announced.clone_from(badges);
            }
        }
        match self.write_adventure() {
            Ok(()) => notify("adventure-checkpoint"),
            Err(message) => ui::show_pill(message, 8., true, now_s()),
        }
    }

    fn adventure_visits(&mut self, receipt: bool) {
        let dark = self.sun_light().elevation_deg <= -5.;
        let Some(a) = self.trail.adventure.as_mut() else {
            return;
        };
        if a.atlas.sites.is_empty() {
            return;
        }
        let mut layout = self.layout.clone();
        layout.max_level = self.relief.base_max();
        let p = [self.trail.free.x, self.trail.free.y];
        let run = &a.physio.run;
        let height = |[x, y]: [f64; 2]| {
            pyren3d_terrain::ground_height(&layout, &self.heights, x, y).map(f64::from)
        };
        let previous = a.book.plan.completed();
        let (places, dirty) = if receipt {
            // The final receipt can arrive while standing on a summit.
            // Never infer another movement, discovery or visit on this path.
            let Some(id) = a.party.approved() else { return };
            let Some(idx) = a.atlas.sites.iter().position(|s| s.id == id) else {
                return;
            };
            let site = &a.atlas.sites[idx];
            if !site.reached(p, height) || !a.journey.approve_arrival(run, &a.party, id) {
                return;
            }
            if a.book.mark_arrival(site, run.clock_s) {
                (vec![idx], true)
            } else {
                // Already physically here, e.g. a delayed receipt on an
                // optional summit or a group reconnect at the same spot.
                let bonus = a.journey.collective(run, id, a.party.partners());
                if bonus > 0 {
                    a.notice = format!("{} · +{bonus} gouttes en cordée", site.name);
                    feed("party", &site.name, bonus);
                }
                (vec![], true)
            }
        } else {
            a.book.walk(&a.atlas, p, run.clock_s, height, |site| {
                if site.family == "sommet" && a.journey.strict_segment(run, p, p).is_err() {
                    return false;
                }
                if a.party.ready(&site.id) {
                    a.journey.approve_arrival(run, &a.party, &site.id)
                } else {
                    !a.party.required(&site.id)
                }
            })
        };
        let summit = places.iter().any(|&i| a.atlas.sites[i].family == "sommet");
        let mut discovered = 0;
        if summit || (!receipt && a.last_survey.is_none_or(|q| distance(p, q) >= 20.)) {
            a.last_survey = Some(p);
            let forest = self
                .trail_state
                .areas
                .as_ref()
                .is_some_and(|land| land.flags_at(p[0], p[1]).forest);
            let visibility = self
                .weather
                .at(self.trail.feet[1])
                .map_or(20_000., |w| w.visibility_m);
            let radius = Viewpoint::at(p, summit, forest, &height).survey_radius(
                dark,
                a.pack.light() > 0,
                visibility,
            );
            discovered = a.book.survey(&a.atlas, p, radius, height);
            for (&xy, site) in self.water.local.iter().zip(&self.water.points) {
                if distance(xy, p) <= radius.min(180.)
                    && visible(p, xy, &height)
                    && a.book.known.insert(format!("eau:{}", site.id))
                {
                    discovered += 1;
                }
            }
        }
        if a.book.plan.completed() > previous {
            a.book.finish_traverse(a.journey.walk_totals());
            a.book.plan.record_arrival(
                previous,
                a.journey.walk_totals(),
                pyren3d_terrain::aventure_atlas::StageForm::read(run),
            );
        }
        let plan = &a.book.plan;
        for idx in places {
            let site = &a.atlas.sites[idx];
            if let Some(ridge) = crate::adventure_camera::Ridge::arrive(
                site.family,
                site.xy,
                self.trail.heading as f32,
                height,
            ) {
                a.ridge = Some(ridge);
            }
            let reached = plan.completed() > previous && plan.ids()[previous] == site.id;
            let tracked = a.journey.objective() == site.id;
            let premium = if tracked {
                a.journey.expedition_bonus(&site.id, 0., 0., site.iconic).1
            } else {
                0
            };
            let first = !a.journey.visited(&site.id);
            let prize = a.journey.visit(
                run,
                &site.id,
                &site.name,
                site.family,
                site.altitude.unwrap_or(0.),
                site.iconic,
                site.guarded(),
            );
            // Book already filters repeated frames and party receipts. A new
            // arrival counts even when today's reward has already been paid.
            if site.family == "sommet" {
                publish_feed(json!({"kind":"summit","id":site.id}));
                if prize > 0 && !first {
                    feed("descent", &site.name, a.journey.pending_return());
                }
            }
            let bonus = a.journey.collective(run, &site.id, a.party.partners());
            let label = if reached {
                let label = if plan.next_id().is_none() {
                    format!("Plan terminé · {}", site.name)
                } else {
                    format!(
                        "Étape {}/{} · {}",
                        plan.completed(),
                        plan.ids().len(),
                        site.name
                    )
                };
                ui::show_pill(&label, 5., false, now_s());
                label
            } else {
                site.name.clone()
            };
            let paid_bonus = if prize > 0 { premium } else { 0 };
            if first && prize > 0 {
                publish_feed(json!({
                    "kind":"place", "name":site.name, "family":site.family,
                    "alt":site.altitude, "estimated":site.estimated, "amount":prize - paid_bonus,
                    "returnBonus":if site.family == "sommet" { a.journey.pending_return() } else { 0 }
                }));
            } else {
                feed(
                    if prize > 0 { "place" } else { "visit" },
                    &label,
                    prize - paid_bonus,
                );
            }
            if paid_bonus > 0 {
                feed(
                    "goal",
                    &format!("Expédition réussie · {}", site.name),
                    paid_bonus,
                );
            }
            if bonus > 0 {
                feed("party", &site.name, bonus);
            }
            let prize = prize + bonus;
            let extra = if prize > 0 {
                format!(" · +{prize} gouttes")
            } else {
                String::new()
            };
            a.notice = format!("{}{}", site.name, extra);
            if site.family == "sommet" && discovered > 0 {
                a.notice
                    .push_str(&format!(" · Panorama · {discovered} repère(s)"));
                feed("view", &format!("Panorama · {discovered} repère(s)"), 0);
            }
        }
        if dirty {
            a.finish_suspended_route();
        }
        if dirty || discovered > 0 {
            self.label_view = None;
            self.adventure_checkpoint();
        }
    }

    pub(in crate::app) fn adventure_observe(&mut self, species: usize) {
        let Some(a) = self.trail.adventure.as_mut() else {
            return;
        };
        let Some(&(id, name)) = [
            ("ours", "Ours brun"),
            ("marmotte", "Marmotte des Alpes"),
            ("isard", "Isard"),
            ("gypaete", "Gypaète barbu"),
            ("vautour", "Vautour fauve"),
            ("mouton", "Mouton"),
            ("vache", "Vache"),
        ]
        .get(species) else {
            return;
        };
        if a.playback.paused()
            || a.journey.resting()
            || a.journey.waiting()
            || a.journey.distress_cause(&a.physio.run).is_some()
            || ui::page_hidden()
        {
            return;
        }
        let prize = a.journey.observe(&a.physio.run, id, name);
        a.book
            .mark_sector(&a.atlas, id, [self.trail.free.x, self.trail.free.y]);
        a.notice = if prize > 0 {
            format!("{name} · +{prize} gouttes")
        } else {
            format!("{name} observé")
        };
        feed("animal", name, prize);
        self.adventure_checkpoint();
    }

    pub(in crate::app) fn advance_background_walk(&mut self, hidden: bool) {
        let Some(a) = self.trail.adventure.as_mut() else {
            return;
        };
        if !a.background_walk.pending() {
            return;
        }
        let batch =
            a.background_walk
                .batch(js_sys::Date::now(), hidden, Params::v1().sortie.image_max_s);
        for (dt, time) in batch {
            let Some(a) = self.trail.adventure.as_mut() else {
                break;
            };
            if self.mode != CameraMode::Trail
                || self.dawn.is_some()
                || self.trail.free.speed <= 0.
                || a.playback.paused()
                || a.journey.waiting()
                || a.journey.resting()
                || a.journey.distress_cause(&a.physio.run).is_some()
                || a.fall.is_some()
                || a.party.paused()
            {
                a.background_walk.stop();
                break;
            }
            // Only autonomous steering survives blur. Never replay a held key.
            self.adventure_step(dt, RunKeys::default(), time);
            if self.trail.free.speed <= 0. {
                if let Some(a) = self.trail.adventure.as_mut() {
                    a.background_walk.stop();
                }
                self.save_adventure();
                break;
            }
        }
    }

    pub(super) fn adventure_frame(&mut self, dt: f64, keys: RunKeys) {
        if self
            .trail
            .adventure
            .as_ref()
            .is_some_and(|a| a.background_walk.pending())
        {
            self.advance_background_walk(false);
        } else {
            self.adventure_step(dt, keys, js_sys::Date::now() / 1000.);
        }
    }

    fn adventure_step(&mut self, dt: f64, mut keys: RunKeys, now: f64) {
        if self.animate_fall(dt) {
            return;
        }
        self.adventure_catalogue();
        let a = self.trail.adventure.as_mut().expect("active adventure");
        if a.approach.is_none() && self.trail_state.loaded {
            if let Some(hut) = a.atlas.get(a.starting_hut()) {
                a.approach = Some(FirstApproach::new(
                    &self.layout.projection,
                    if a.avatar.hospice {
                        &[]
                    } else {
                        &self.trail_state.trails
                    },
                    hut.door().unwrap_or(hut.xy),
                ));
            }
        }
        let run = &mut a.physio.run;
        let hidden = ui::page_hidden();
        {
            let scene = climate::game_time(now);
            aventure::refresh(run, scene, climate::simulation(scene));
            a.journey.prepare_with_pack(run, &a.pack, a.party.size());
        }
        if a.journey.distress_cause(run).is_some() {
            a.follow = None;
            if a.rendezvous.take().is_some() {
                self.trail.free.target = None;
            }
            a.under_canvas = false;
            a.dream = None;
            a.wake = None;
            a.evening = None;
            a.departure = None;
            self.trail.free.speed = 0.;
            if hidden || a.playback.paused() {
                return;
            }
            a.until_save -= dt;
            if a.journey.advance_distress(run, dt) {
                if let Err(message) = self.adventure_return(ReturnToHut::Death) {
                    if let Some(a) = self.trail.adventure.as_mut() {
                        a.playback = Playback::Paused;
                        a.notice = message.to_string();
                    }
                    ui::show_pill(message, 8., true, now_s());
                }
            } else if a.until_save <= 0. {
                self.save_adventure();
            }
            return;
        }
        // Fold has already committed. The visual walk back from the door
        // cannot add effort, distance or orders to a verified adventure.
        if let Some(shot) = &mut a.departure {
            if a.journey.waiting()
                || a.pack.camped()
                || a.save_error.is_some()
                || (!hidden && !a.playback.paused() && shot.advance(dt))
            {
                a.departure = None;
                self.release_trail_input();
            }
            self.trail.free.speed = 0.;
            self.trail_place_free();
            return;
        }
        // Eating is a local view of the meal already consumed at the last
        // stove tick. Like the departure, it adds no time to verified play.
        if matches!(a.evening, Some(Evening::Dinner(_))) && a.pack.cooking_s() == 0 {
            self.trail.free.speed = 0.;
            self.trail_place_free();
            return;
        }
        // The sunrise alone costs no simulation time. Starting breakfast
        // resumes the ordinary cooking ticks, including saves and replay.
        if let Some(wake) = &mut a.wake {
            let coffee = a.pack.coffee_progress().is_some();
            if a.journey.waiting()
                || !a.pack.camped()
                || a.save_error.is_some()
                || (!hidden && !a.playback.paused() && wake.advance(dt) && !coffee)
            {
                a.wake = None;
            }
            if !coffee {
                self.trail.free.speed = 0.;
                self.trail_place_free();
                return;
            }
        }
        let suspended = a.journey.waiting()
            || a.waiting_for_move()
            || (a.party.paused() && (a.journey.on_climb() || a.climb_order.is_some()));
        let idle = a.playback.check_idle(
            self.last_time,
            // Steps accumulate between the one-second simulation ticks.
            self.backgrounded
                || suspended
                || a.physio.pending_m > 0.
                || a.journey.resting()
                || a.pack.busy_s() > 0,
        );
        if a.playback.paused() || suspended {
            if idle {
                self.keys.clear();
                self.save_adventure();
            }
            self.trail.free.speed = 0.;
            self.trail_place_free();
            return;
        }
        let run = &mut a.physio.run;
        a.until_save -= dt;
        if a.journey.resting() {
            let night = a.journey.camp_sleep().is_some();
            let rest = a.journey.rest_info();
            let before = run.clock_s;
            let totals = (run.rt.session.distance_m, run.rt.session.ascent_m);
            if let Some(Verification { inputs: orders, .. }) = a.orders.as_mut() {
                let elapsed = dt.min(rest["remaining"].as_f64().unwrap_or_default());
                if let Some(prev) = orders.last_mut().filter(|v| v["rest"].is_number()) {
                    prev["rest"] = json!(prev["rest"].as_f64().unwrap_or_default() + elapsed);
                } else {
                    orders.push(json!({"rest":elapsed}));
                }
            }
            let finished = a
                .journey
                .rest_frame_observed(run, dt, |s| a.physio.readings.record(s));
            a.book.records.rest(a.journey.rest_ticks());
            for _ in 0..a.journey.rest_ticks() {
                a.pack.tick(run);
            }
            if run.phase == pyren3d_terrain::sortie::sim::Phase::Ended {
                self.begin_distress();
                return;
            }
            if finished {
                a.under_canvas = false;
                a.dream = None;
                if run.clock_s < before || run.clock_s == 0 {
                    let shelter = a.book.shelter.clone();
                    if rest["kind"] == "sleep" {
                        a.book.close(false, now as u64, shelter, totals.0, totals.1);
                    }
                    a.trip_id = crate::tracks::new_uuid();
                    a.physio.pending_m = 0.;
                    a.physio.boost = false;
                    a.acc.reset();
                    a.physio.frame = None;
                    a.physio.readings = Default::default();
                    self.trail.stats = FreeStats::default();
                    a.notice = "Réveil · Bilan disponible dans le carnet".to_string();
                } else {
                    a.notice = "Sieste terminée".to_string();
                }
                if let Err(message) = a.pack.attach(run) {
                    a.playback = Playback::Paused;
                    a.notice = message.to_string();
                }
                ui::show_pill(&a.notice, 5., false, now_s());
                self.adventure_checkpoint();
                if night {
                    self.start_camp_wake(climate::game_time(now) * 1000.);
                }
            } else if a.until_save <= 0. {
                self.save_adventure();
            }
            self.trail.free.speed = 0.;
            self.trail_place_free();
            return;
        }
        run.real_played_s += dt;
        if a.book.indoors
            || a.party.paused()
            || a.pack.busy_s() > 0
            || a.pack.camped()
            || a.journey.stopped(run)
        {
            keys = RunKeys::default();
        }
        let frame = aventure::frame(&mut a.acc, dt);
        a.storage.advance(frame);
        for (elapsed, tick) in frame.manual_intervals() {
            let climb = self
                .trail
                .adventure
                .as_ref()
                .and_then(|a| a.climb_order.or(a.journey.climb_order()));
            if climb.is_none() {
                let count = (elapsed / Params::v1().sortie.image_max_s).ceil().max(1.) as u32;
                let interval = elapsed / f64::from(count);
                for _ in 0..count {
                    let step = self.trail_physio_substep(keys, interval);
                    self.record_trail_step(step, interval);
                }
            }
            if tick {
                let [mut x, h, mut y] = self.trail.feet;
                let a = self.trail.adventure.as_mut().expect("active adventure");
                let p = &mut a.physio;
                let mut moved_m = std::mem::take(&mut p.pending_m);
                // Commit any unfinished approach before the first climb order.
                let climb = climb.filter(|_| moved_m == 0.);
                if let Some(reason) = climb
                    .and_then(|order| a.journey.climb_blocked(&p.run, &a.pack, order, &a.party))
                {
                    self.trail.free.speed = 0.;
                    self.trail.speed = 0.;
                    if a.notice != reason {
                        ui::show_pill(&reason, 5., false, now_s());
                        a.notice = reason;
                    }
                    return;
                }
                let effort = p.run.rt.control.intensity.unwrap_or(65);
                let before = a.pack.light();
                let serving = a.pack.cooking_s() == 1;
                let milestones = a.journey.milestones();
                let balance = a.journey.drops;
                let ascent = a.journey.ascent_reward();
                p.readings.record(&p.run);
                let boost = p.boost;
                let out = if let Some(order) = climb {
                    a.climb_order = None;
                    let result = match a.journey.step_with_belay(
                        &mut p.run,
                        &mut a.pack,
                        order,
                        a.orders.is_some(),
                        a.party.belay(),
                    ) {
                        Ok(s) => s,
                        Err(reason) => {
                            a.manual_pitch = None;
                            a.notice = reason.into();
                            ui::show_pill(reason, 5., false, now_s());
                            if a.journey.on_climb() {
                                a.playback = Playback::Paused;
                            }
                            return;
                        }
                    };
                    let r = &mut self.trail.free;
                    let [nx, ny, _] = result.position;
                    let dx = nx - r.x;
                    let dy = ny - r.y;
                    moved_m = dx.hypot(dy);
                    if moved_m > 0. {
                        r.heading = dx.atan2(dy).to_degrees().rem_euclid(360.);
                        r.course_deg = r.heading;
                        r.look_deg = r.heading;
                    }
                    x = nx;
                    y = ny;
                    r.x = x;
                    r.y = y;
                    r.speed = moved_m;
                    r.slope.reset();
                    r.blocked = None;
                    self.trail.speed = moved_m;
                    p.boost = false;
                    result.step
                } else {
                    let step = a.journey.step_at_site(
                        &mut p.run,
                        ManualInput {
                            pos: [x, y, h],
                            moved_m,
                            slope: p.slope,
                            difficulty: p.difficulty,
                            surface: p.surface,
                            boost: std::mem::take(&mut p.boost),
                        },
                        a.orders.is_some(),
                        a.book.shelter_access(&a.atlas, [x, y]),
                    );

                    a.pack.tick(&mut p.run);
                    if a.pack.busy_s() == 0 {
                        a.storage.finish_access();
                    }
                    step
                };
                if let Some(Verification { inputs: orders, .. }) = a.orders.as_mut() {
                    if orders.len() < 96 {
                        orders.push(match climb {
                            Some(aventure::ClimbOrder::Rock(action)) => {
                                json!({"rock":action,"effort":effort})
                            }
                            Some(aventure::ClimbOrder::Sacs(forward)) => {
                                json!({"sacs":forward,"effort":effort})
                            }
                            None => json!({"aim":[x,y],"effort":effort,"boost":boost}),
                        });
                    } else {
                        a.orders = None;
                    }
                }
                let bonus = a.journey.ascent_reward() - ascent;
                let effort = a
                    .journey
                    .drops
                    .saturating_sub(balance)
                    .saturating_sub(bonus);
                if effort > 0 {
                    feed("effort", "Effort", effort);
                }
                if bonus > 0 {
                    feed("goal", "Défi · 1 500 m D+", bonus);
                }
                if serving {
                    a.wake = None;
                    ui::show_pill(
                        "Repas pris au bivouac. Digestion en cours.",
                        4.,
                        false,
                        now_s(),
                    );
                }
                if before != a.pack.light() {
                    a.journey
                        .prepare_with_pack(&mut p.run, &a.pack, a.party.size());
                }
                if let Some(kind) = a.journey.fall_at(p.run.clock_s) {
                    let side = if self.trail.phases[1] < 0.5 { 1. } else { -1. };
                    a.fall = Some(fall::Motion::new(kind, self.trail.speed, side));
                    self.release_trail_input();
                    self.stop_walk();
                    self.adventure_checkpoint();
                    return;
                }
                if a.journey.distress_cause(&p.run).is_some() {
                    self.begin_distress();
                    return;
                }
                if let Some(mut f) = out.frame {
                    f.readout.speed_mps = self.trail.speed;
                    p.frame = Some(f);
                }
                let pending = a.journey.waiting();
                if pending {
                    a.wake = None;
                }
                let reward = a.journey.milestones() != milestones;
                let revision = a.revision;
                a.record_tick([x, y], now, a.party.size() as u8);
                let relay = moved_m > 0.
                    && matches!(
                        a.journey.climb_order(),
                        Some(aventure::ClimbOrder::Rock(aventure::RockAction::Rest))
                    );
                if relay {
                    ui::show_pill("Relais · Repos en cours", 4., false, now_s());
                }
                let arrived = climb.is_some() && !a.journey.on_climb();
                if arrived {
                    a.manual_pitch = None;
                }
                if moved_m > 0. {
                    a.playback.activity();
                }
                if climb.is_some() {
                    self.trail_place_free();
                    self.record_trail_step(moved_m, 1.);
                    if arrived {
                        ui::show_pill("Fin de voie · Retour à la marche", 4., false, now_s());
                    }
                }
                if moved_m > 0. {
                    self.adventure_visits(false);
                }
                // A simultaneous arrival may already have saved the reward.
                if (reward || pending || serving || relay || arrived)
                    && self
                        .trail
                        .adventure
                        .as_ref()
                        .is_some_and(|a| a.revision == revision)
                {
                    self.adventure_checkpoint();
                }
                if pending
                    || self
                        .trail
                        .adventure
                        .as_ref()
                        .is_some_and(|a| a.playback.paused() || a.waiting_for_move())
                {
                    self.keys.clear();
                    return;
                }
            }
        }
        if self
            .trail
            .adventure
            .as_ref()
            .is_some_and(|a| a.until_save <= 0.)
        {
            self.save_adventure();
        }
    }

    // Rendering follows the ordinary simulation ticks, including saves,
    // weather changes and interruptions. No camera state enters the replay.
    pub(super) fn advance_evening(&mut self, dt: f64) {
        let calm = self.camp_fire_allowed();
        let Some(a) = self.trail.adventure.as_mut() else {
            return;
        };
        let Some(shot) = &mut a.evening else {
            return;
        };
        let bedtime = matches!(shot, Evening::Bedtime(_));
        let sleep = a.journey.camp_sleep();
        let invalid = a.journey.waiting()
            || a.journey.resting() != bedtime
            || (bedtime && sleep.is_none())
            || a.save_error.is_some()
            || self.trail.rig.is_none()
            || crate::app::app_map::reduced_motion();
        if invalid
            || self.fauna.shelter.is_none_or(|camp| {
                let dt = if ui::page_hidden() || a.playback.paused() {
                    0.
                } else {
                    dt as f32
                };
                match shot {
                    Evening::Pitch(s) => s.advance(camp, calm, dt),
                    Evening::Bedtime(s) => {
                        sleep.is_none_or(|(_, elapsed)| s.advance(camp, calm, elapsed))
                    }
                    Evening::Dinner(s) => s.advance(
                        camp,
                        a.pack.cooking_s(),
                        a.fire.update(Some(&camp), calm),
                        dt,
                    ),
                }
            })
        {
            a.evening = None;
            self.release_trail_input();
            if bedtime && !invalid {
                let _ = self.start_camp_dream();
            }
        }
    }

    fn start_camp_wake(&mut self, now_ms: f64) {
        let [x, y, z] = self.trail.feet;
        let (lon, lat) = self.layout.projection.to_wgs84(x, z);
        let Some(a) = self
            .trail
            .adventure
            .as_mut()
            .filter(|a| !a.playback.paused())
        else {
            return;
        };
        a.wake = crate::adventure_clock::CampWake::new(now_ms, lat, lon, |dx, dz| {
            self.layout
                .sample_elevation(&self.heights, x + dx, z + dz)
                .map(|h| f64::from(h) - y - 1.8)
        });
        a.morning = a.wake.map(|mut wake| {
            wake.elapsed = crate::adventure_clock::CampWake::DURATION;
            wake
        });
        if a.wake.is_some() {
            self.nav_select(self.camp_camera());
        }
    }

    fn begin_distress(&mut self) {
        self.keys.clear();
        self.stop_walk();
        self.trail.free.speed = 0.;
        self.adventure_checkpoint();
    }

    fn adventure_return(&mut self, outcome: ReturnToHut) -> Result<(), &'static str> {
        let death = matches!(outcome, ReturnToHut::Death);
        let a = self.trail.adventure.as_ref().ok_or(INVALID)?;
        let hut = a
            .atlas
            .get(a.journey.rescue_destination())
            .filter(|s| s.guarded())
            .ok_or("Refuge indisponible. Attends le chargement du massif.")?;
        let destination = hut.id.clone();
        let [x, y] = self
            .refuge_state
            .walls
            .outside(hut.target(hut.xy).into())
            .to_array();
        let pos = [x, y, self.trail_ground(x, y)];
        let a = self.trail.adventure.as_mut().ok_or(INVALID)?;
        let mut run = a.physio.run.clone();
        let mut journey = a.journey.clone();
        let (distance, ascent) = (run.rt.session.distance_m, run.rt.session.ascent_m);
        let fee = if a.party.free_rescue() {
            0
        } else {
            a.journey.rescue_cost(&a.physio.run)
        };
        let mut pack = a.pack.clone();
        match outcome {
            ReturnToHut::Death => journey.respawn(&mut run, pos, &mut pack)?,
            ReturnToHut::Call => {
                let transferred = if a.party.free_rescue() {
                    journey.rescue_free(&mut run, pos)
                } else {
                    journey.rescue(&mut run, pos, false)
                };
                if !transferred {
                    return Err("Secours indisponibles pendant le repos ou après le délai.");
                }
            }
        }
        let mut book = a.book.clone();
        book.current.died = death;
        book.close(
            true,
            (js_sys::Date::now() / 1000.) as u64,
            Some(destination),
            distance,
            ascent,
        );
        book.cross_door(&a.atlas, [x, y], true)?;
        Journey::balance_in_hut(&mut run);
        // Keep the entire old outing until the transfer has been written.
        let old = (
            std::mem::replace(&mut a.physio, Physio::from_run(0, run)),
            std::mem::replace(&mut a.journey, journey),
            std::mem::replace(&mut a.book, book),
            std::mem::replace(&mut a.trip_id, crate::tracks::new_uuid()),
            std::mem::take(&mut a.acc),
            self.trail.free,
            std::mem::take(&mut self.trail.stats),
        );
        pack.clear_camp();
        let old_pack = std::mem::replace(&mut a.pack, pack);
        self.trail.free = FreeRunner::new(x, y, old.5.heading);
        if let Err(message) = self.write_adventure() {
            let a = self.trail.adventure.as_mut().ok_or(INVALID)?;
            (
                a.physio,
                a.journey,
                a.book,
                a.trip_id,
                a.acc,
                self.trail.free,
                self.trail.stats,
            ) = old;
            a.pack = old_pack;
            a.playback = Playback::Paused;
            return Err(message);
        }
        let a = self.trail.adventure.as_mut().ok_or(INVALID)?;
        a.revision = a.revision.wrapping_add(1);
        a.playback = Playback::Active;
        a.evening = None;
        a.last_survey = None;
        a.sight = None;
        a.notice = if death {
            "Décès · retour au refuge · 0 goutte · contenants vides".into()
        } else {
            let reason = old
                .1
                .distress_cause(&old.0.run)
                .map(|cause| format!("{cause} · "))
                .unwrap_or_default();
            format!("Secours · {reason}{fee} gouttes · Retour au refuge")
        };
        ui::show_pill(&a.notice, 6., true, now_s());
        self.keys.clear();
        self.trail.reset_runner(x, y, self.trail.free.heading);
        self.trail_place_free();
        self.nav_reset();
        if let Some(a) = self.trail.adventure.as_mut() {
            a.orders = None;
        }
        notify("adventure-rescued");
        notify("adventure-checkpoint");
        Ok(())
    }
}
