//! Actions are serialized by the game loop. Never acknowledge a purchase
//! until the inventory and the wallet share one successful browser write.
use super::*;
use aventure::pack::{HandContext, PackView};
use pyren3d_terrain::aventure_atlas::hospice;
use pyren3d_terrain::physio::materiel::Need;
use pyren3d_terrain::physio::points_eau::adventure_source;
use pyren3d_terrain::Difficulty;

const CLOSED: &str = "Aucune aventure en cours.";
const NOT_HERE: &str = "Rejoins un refuge gardé pour cette action.";
const UNKNOWN: &str = "Repère non identifié.";
const BUSY: &str = "Termine d’abord l’action en cours.";

// Both the itinerary and the pitch command need the level-four reference
// DEM, even if a finer display mesh or a coarse loading placeholder exists.
pub(super) fn camp_height<'a>(
    layout: &'a pyren3d_terrain::QuadtreeLayout,
    heights: &'a std::collections::HashMap<pyren3d_terrain::TileId, Vec<u16>>,
    bounds: &'a pyren3d_terrain::AreaBounds,
    incomplete: &'a std::cell::Cell<bool>,
) -> impl Fn([f64; 2]) -> Option<f64> + 'a {
    let mut reference = layout.clone();
    reference.max_level = 4;
    move |[x, y]| {
        if !bounds.contains(x, y) {
            return None;
        }
        let sample = pyren3d_terrain::ground_height_and_level(&reference, heights, x, y)
            .filter(|(_, level)| *level == 4)
            .map(|(z, _)| f64::from(z));
        if sample.is_none() {
            incomplete.set(true);
        }
        sample
    }
}

impl crate::app::app_trails::TrailState {
    pub(super) fn camp_index(
        &self,
        layout: &pyren3d_terrain::QuadtreeLayout,
    ) -> Option<&pyren3d_terrain::trail_mode::snap::SnapIndex> {
        self.loaded.then(|| {
            self.camp_paths.get_or_init(|| {
                aventure::pack::CampGround::path_index(&layout.projection, &self.trails)
            })
        })
    }
}

impl Adventure {
    pub(in crate::app) fn hand_context(&self, hut: bool) -> HandContext {
        if self.sight.is_some() {
            return HandContext::Optics;
        }
        if self.journey.on_climb() {
            return self.journey.hand_context();
        }
        if hut {
            return HandContext::Shelter;
        }
        if self.scramble.support(false) > 0.05
            || self.ledge.turn().abs() > 0.1
            || self.gestures.balance.recovering()
            || self.fall.is_some()
        {
            return HandContext::Support;
        }
        HandContext::Walking
    }

    pub(super) fn announce_unlocks(&mut self) {
        let badges = self.journey.achievements();
        if badges.len() == self.unlocked.len() {
            return;
        }
        let eligible = if let Some(session) = &self.orders {
            badges
                .intersection(&session.achievements)
                .cloned()
                .collect()
        } else {
            badges.clone()
        };
        let names = self
            .pack
            .newly_available(&self.unlocked, &eligible, self.orders.is_some());
        if let Some(first) = names.first() {
            let label = if names.len() == 1 {
                first.to_string()
            } else {
                format!("{first} et {} de plus", names.len() - 1)
            };
            feed("unlock", &label, 0);
        }
        self.unlocked.extend(eligible);
    }
    pub(in crate::app) fn starting_hut(&self) -> &'static str {
        if self.avatar.hospice {
            FIRST_HUT
        } else {
            pyren3d_terrain::aventure_atlas::RENCLUSE
        }
    }
    pub(super) fn camp_ground<'a>(
        &'a self,
        origin: [f64; 2],
        areas: Option<&'a pyren3d_terrain::OsmAreas>,
        height: &'a dyn Fn([f64; 2]) -> Option<f64>,
        paths: Option<&pyren3d_terrain::trail_mode::snap::SnapIndex>,
        incomplete: &std::cell::Cell<bool>,
    ) -> Option<aventure::pack::CampGround<'a>> {
        let land = aventure::pack::CampGround::new(origin, &self.atlas, areas?, height, paths?);
        // Even a neighbouring tile used only for a gradient or cliff
        // probe can change the set of obstacles. Wait for its DEM.
        (!incomplete.get()).then_some(land)
    }

    pub(in crate::app) fn nearby_door(&self, p: [f64; 2]) -> Option<&Site> {
        self.book
            .shelter_at(&self.atlas, p)
            .filter(|s| s.guarded() && !self.book.indoors)
    }
    pub(super) fn shelter(&self, p: [f64; 2]) -> Option<&Site> {
        self.book.shelter_access(&self.atlas, p)
    }
    // Map references do not grant discovery, a passport stamp or GPS access.
    fn map_reference(site: &Site, p: [f64; 2]) -> Value {
        let goal = site.target(p);
        json!({"id":site.id,"name":site.name,"kind":site.family,"xy":goal,
            "alt":site.altitude,"estimated":site.estimated,"legendary":site.iconic,
            "guarded":site.guarded(),"distance":distance(goal,p),"referenceOnly":true})
    }
    fn site_view(&self, site: &Site, p: [f64; 2]) -> Value {
        let goal = site.target(p);
        let direction = (goal[0] - p[0])
            .atan2(goal[1] - p[1])
            .to_degrees()
            .rem_euclid(360.);
        let at = climate::game_time(js_sys::Date::now() / 1000.);
        let times = site.hut.as_ref().map(|h| climate::service(h, at));
        json!({"id":site.id,"name":site.name,"kind":site.family,"xy":goal,
        "alt":site.altitude,"estimated":site.estimated,"legendary":site.iconic,"distance":distance(goal,p),"bearing":direction,
        "access":self.journey.summit_access(&self.physio.run,&site.id),
        "guarded":site.guarded(),"visited":self.journey.visited(&site.id),"known":self.book.knows(&site.id),
        "paidToday":self.journey.paid_today(&site.id,at),"repeatPrize":site.prize()/5,
        "trackedPrize":site.tracked_prize(), "prize":if self.journey.visited(&site.id){0}else{site.prize()},
        "meal":matches!(times,Some(Etat::Ouvert{..})),
        "hours":times.zip(site.hut.as_ref()).map(|(e,h)|e.pill(h.kind))})
    }
    pub(in crate::app) fn status(&self, p: [f64; 2], guidance: Option<(&str, [f64; 2])>) -> Value {
        let here = self.shelter(p);
        let door = self
            .nearby_door(p)
            .map(|s| json!({"id":s.id,"distance": distance(p, s.target(p)), "ready":s.at_door(p)}));
        let goal = if self.journey.destination().is_none() {
            self.atlas.get(self.starting_hut())
        } else {
            None
        };
        let quest = self.atlas.get(self.journey.objective());
        let objective = quest.or_else(|| self.nearby_door(p).filter(|site| !site.at_door(p)));
        // A resumed path keeps its endpoint. Check it as well as the name to
        // distinguish namesakes, including lakes with several possible arrivals.
        let matches_quest =
            |(name, end): (&str, [f64; 2])| quest.is_some_and(|site| site.matches_route(name, end));
        let suspended = self
            .suspended
            .as_ref()
            .and_then(|(path, name)| path.last().map(|&end| (name.as_str(), end)));
        let mut status = json!({"watch":self.pack.tracks_enabled(),"gps":self.pack.gps(),
            "lifetime":self.journey.lifetime_metres(),
            "planStep":self.book.plan.completed(),
            "mapped":self.book.current.points.len()>1 || !self.book.current.before_flights.is_empty() || !self.book.history.is_empty()
                || self.journey.destination().is_some() || self.pack.tracks_enabled() || self.pack.charts().next().is_some(),
            "position":p,"partners":self.people.partners(),
            "dream":self.dream.as_ref().map(|d|json!({"id":d.story.id(),"time":d.seconds(),"paused":d.paused,"remaining":self.dream_remaining()})),
            "evening":self.evening.map(|s|{
                let (kind,linger,end) = match s {
                    Evening::Pitch(s) => ("installation",s.linger,crate::bivouac::Installation::END),
                    Evening::Dinner(s) => ("dinner",s.served,crate::bivouac::Dinner::END),
                    Evening::Bedtime(s) => ("bedtime",s.time,crate::bivouac::Bedtime::END),
                };
                json!({"kind":kind,"paused":self.playback.paused(),"linger":linger,"end":end})
            }),
            "departure":self.departure.map(|d|json!({"remaining":crate::bivouac::Departure::DURATION-d.elapsed,"paused":self.playback.paused()})),
            "wake":self.wake.map(|w|json!({"progress":w.progress(),"outside":w.elapsed-crate::adventure_clock::CampWake::INSIDE,"paused":self.playback.paused(),
                "breakfastG":self.pack.breakfast_cost_g(),"coffee":self.pack.coffee_progress().is_some()})),
            "objective":objective.map(|s|self.site_view(s,p)),
            "cold":self.journey.cold_status(&self.physio.run, here.is_some()),"title":here.filter(|s|s.guarded()).map(|_|self.journey.status_title()),"guide":self.journey.sponsored(),"drops":self.journey.drops,"rest":self.journey.rest_info(),"restDuration":self.journey.rest_duration(),
            "rescueCause":self.journey.recovery_cause(),"distress":self.journey.distress(&self.physio.run),
            "door":door,"room":here.filter(|s|s.guarded()).map(|s|s.id.as_str()),"light":self.journey.ambient(),
            "at":here.map(|s|s.name.as_str()),"guarded":here.is_some_and(Site::guarded),
            "goal":goal.map(|s|self.site_view(s,p)),"notice":self.save_error.unwrap_or(&self.notice),
            "ghost":self.book.records.gap(),"sight":self.sight.map(|_|self.pack.zoom()),"size":self.party.size(),"waiting":self.party.paused(),
            "incident":self.journey.incident(),"effect":self.journey.effect(&self.physio.run),
            "campFire":self.fire,"campPreview":self.preview.is_some(), "camp":self.pack.camp_status(),"rev":self.revision,"busy":self.pack.busy_s(),"busyLabel":self.storage.sequence_label(self.pack.busy_s()).or_else(|| self.pack.busy_label(&self.physio.run)),"lamp":self.pack.light(),"lampPct":self.pack.lamp_charge()});
        if let Some(choices) = status["incident"]
            .get_mut("choices")
            .and_then(Value::as_array_mut)
        {
            for choice in choices {
                if let Some(id) = choice["item"].as_str() {
                    if let Err(message) = self
                        .pack
                        .hand_check(&json!({"op":"care","id":id}), self.journey.hand_context())
                    {
                        choice["handError"] = json!(message);
                    }
                }
            }
        }
        if self.book.plan.traverse.is_some() {
            if let Some(next) = self.book.plan.next_id().and_then(|id| self.atlas.get(id)) {
                status["traverse"] = json!({"total":self.book.plan.ids().len(),"next":next.name});
            }
        }
        if let Some(rock) = self.journey.rock_status(&self.physio.run) {
            status["rock"] = rock;
            if self.manual_pitch.is_some() {
                status["rock"]["manual"] = json!(true);
            }
            if self.party.size() > 1 {
                status["rock"]["relay"] =
                    json!(self.journey.belay_anchor(&self.physio.run, &self.pack));
                status["rock"]["belayedAscent"] = json!(self
                    .journey
                    .belayed_ascent(&self.physio.run, self.party.belay()));
                status["rock"]["belayed"] = json!(self.journey.is_belayed(self.party.belay()));
            }
        }
        if let Some(sacs) = self.journey.sacs_status(&self.physio.run) {
            status["sacs"] = sacs;
        }
        if status["rock"].is_object() || status["sacs"].is_object() {
            status["entryEquipped"] =
                json!(self.journey.entry_equipped(&self.physio.run, &self.pack));
        }
        if self.pack.count("parapente-montagne") > 0 {
            status["paraglider"] = json!(true);
        }
        status["packAccess"] = json!(self.pack.access_action().is_some());
        status["recording"] = self.journey.recording();
        if self.journey.climb_revision() != 0 {
            status["climbRev"] = json!(self.journey.climb_revision());
        }
        status["trip"] = json!(self.trip_id);
        status["quest"] = json!(self.journey.objective());
        status["guidedQuest"] = json!(guidance.is_some_and(matches_quest));
        status["suspendedQuest"] = json!(suspended.is_some_and(matches_quest));
        status["climbed"] = json!(self.physio.run.rt.session.ascent_m);
        status["following"] = json!(self.follow.as_ref().map(|f| &f.id));
        status
    }
    pub(in crate::app) fn visible(&self, id: &str) -> bool {
        self.book.knows(id) || self.journey.visited(id)
    }
    fn circuits(&self, p: [f64; 2]) -> impl Iterator<Item = (&'static str, &'static str)> {
        let local = self.shelter(p).is_some_and(|s| s.id == FIRST_HUT);
        let first = !self.journey.achievements().contains("1 km");
        hospice::LOOPS
            .into_iter()
            .filter(move |(id, _)| local && (first || *id != hospice::LOOP_ID))
    }

    pub(super) fn table(&self, p: [f64; 2]) -> Vec<Value> {
        let first_peak = !self.journey.achievements().contains("Premier sommet")
            && self
                .shelter(p)
                .is_some_and(|s| s.id == "refuge:way/1190012180");
        let mut offers: Vec<_> = [
            ("lac", false),
            ("refuge", false),
            ("sommet", false),
            ("col", false),
            ("sommet", true),
        ]
        .into_iter()
        .filter_map(|(kind, high)| {
            if first_peak && kind == "sommet" && !high {
                if let Some(peak) = self.atlas.get("sommet:node/1060153622") {
                    return Some(self.site_view(peak, p));
                }
            }
            let nearest = self
                .atlas
                .sites
                .iter()
                .filter(|s| {
                    s.family == kind
                        && !self.journey.visited(&s.id)
                        && (kind != "sommet" || s.altitude.is_some_and(|h| (h >= 3000.) == high))
                        && distance(p, s.xy) > 40.
                })
                .min_by(|a, b| distance(a.xy, p).total_cmp(&distance(b.xy, p)))?;
            Some(self.site_view(nearest, p))
        })
        .collect();
        // Keep new destinations first. Offer a limited number of repeats,
        // including the current objective and the nearest legendary summit.
        let mut nearby: std::collections::BTreeMap<&str, (&Site, f64)> = Default::default();
        for site in &self.atlas.sites {
            if !self.journey.visited(&site.id) {
                continue;
            }
            let d = distance(p, site.xy);
            if d <= 40. {
                continue;
            }
            let group = if site.id == self.journey.objective() {
                "active"
            } else if site.iconic {
                "legendary"
            } else {
                site.family
            };
            if nearby.get(group).is_none_or(|(_, old)| d < *old) {
                nearby.insert(group, (site, d));
            }
        }
        offers.extend(nearby.values().map(|(site, _)| self.site_view(site, p)));
        if let Some(active) = self
            .atlas
            .get(self.journey.objective())
            .filter(|active| !offers.iter().any(|offer| offer["id"] == active.id))
        {
            offers.push(self.site_view(active, p));
        }
        offers
    }
    fn info(&self, p: [f64; 2], view: &str, id: &str) -> Reply {
        let run = &self.physio.run;
        let here = self.shelter(p);
        let guarded = here.filter(|h| h.guarded());
        let local = here.map(|h| self.site_view(h, p));
        let hot = local.as_ref().is_some_and(|h| h["meal"] == true);
        let remote = if view == "shop" && !id.is_empty() && self.journey.visited(id) {
            Some(self.atlas.get(id).filter(|s| s.guarded()).ok_or(UNKNOWN)?)
        } else {
            None
        };
        let pack_view = match view {
            "shop" => PackView::Catalogue {
                journey: &self.journey,
                confirmed: self.orders.as_ref().map(|session| &session.achievements),
            },
            "reserve" => PackView::Chest {
                journey: &self.journey,
                confirmed: self.orders.as_ref().map(|session| &session.achievements),
            },
            "pack" => PackView::Inventory,
            "kitchen" => PackView::Kitchen,
            _ => PackView::Summary,
        };
        let mut state = json!({"avatar":self.avatar,"here":local,"journey":self.journey.ui(run),
            "status":self.status(p, None),
            "time":run.clock_s,"distance":run.rt.session.distance_m,"ascent":run.rt.session.ascent_m,
            "heart":run.last_readout.map(|x|x.hr),"trip":self.trip_id,"p":p,"fatigue":run.rt.visible_fatigue()});
        if view == "flights" {
            state["hikeAscent"] = json!(self.book.hike_ascent(run.rt.session.ascent_m));
        }
        if matches!(view, "book" | "athlete") {
            state["journey"]["disciplines"] = self.journey.discipline_rows();
        }
        if view == "athlete" {
            state["journey"]["conditioning"] = self.journey.conditioning_rows(run.scene_unix_s());
        }
        let seller = remote.or(guarded).map(|site| site.id.as_str());
        state["pack"] = self.pack.snapshot_for(
            run,
            seller,
            hot && remote.is_none(),
            pack_view,
            self.hand_context(guarded.is_some()),
        );
        if self.party.free_rescue() {
            state["journey"]["rescueCost"] = json!(0);
        }
        if matches!(view, "pack" | "autonomy") {
            state["autonomy"] = self.pack.autonomy(run);
        }
        if view == "summit" {
            state["summits"] = json!(self
                .atlas
                .sites
                .iter()
                .filter(|s| s.family == "sommet" && s.has_toponym)
                .map(|s| json!({"id":s.id,"name":s.name,"alt":s.altitude}))
                .collect::<Vec<_>>());
        }
        if let Some(target) = self
            .journey
            .ambition
            .as_deref()
            .and_then(|id| self.atlas.get(id))
        {
            state["ambition"] = json!({"id":target.id,"name":target.name,"alt":target.altitude,
                "done":self.journey.visited(&target.id),
                "access":self.journey.summit_access(run,&target.id)});
        }
        if view == "autonomy" {
            state["stages"] = self.stage_options(p);
        }
        if view == "pack" && !self.journey.resting() {
            state["night"] = self.pack.sleep_preview(run);
            if self.pack.pitched_shelter().is_some() {
                state["campRest"] = self.journey.camp_rest_options();
            }
        }
        if view == "records" {
            state["records"] = self.records_view();
        }
        if matches!(view, "board" | "advice" | "passages") {
            let mut passages = self
                .journey
                .passages(run, |id| self.atlas.get(id).map(|site| site.name.as_str()));
            if let Some(routes) = passages.as_array_mut() {
                routes.retain(|route| route["target"].as_str().is_some_and(|id| self.visible(id)));
            }
            state["passages"] = passages;
        }
        if view == "passport" || view == "map" {
            state["places"] = Value::Array(
                self.atlas
                    .sites
                    .iter()
                    .map(|s| {
                        if self.visible(&s.id) {
                            self.site_view(s, p)
                        } else if view == "map" && crate::adventure_labels::landmark(s) {
                            Self::map_reference(s, p)
                        } else {
                            let mut hidden=json!({"kind":s.family,"prize":s.prize()});
                            if s.family=="sommet" {
                                let access=self.journey.summit_access(run,&s.id);
                                // No id, location, named passage or route geometry on a silhouette.
                                hidden["access"]=json!({"level":access["level"],"minimum":access["minimum"],
                                    "surface":access["surface"],"closed":access["closed"],
                                    "light":access["light"],"crampons":access["crampons"],"axe":access["axe"]});
                            }
                            hidden
                        }
                    })
                    .collect(),
            );
        }
        if view == "passport" {
            state["climbs"] = self.journey.climb_history();
        }
        if view == "map" || view == "report" || view == "passport" {
            state["grid"] = json!({"width":self.atlas.cells_wide,"height":self.atlas.cells_high,"step":CELL_M,
                "origin":self.atlas.origin(),"sectors":self.book.sectors});
            state["tracks"] = json!(self.book.history);
            state["track"] = json!(self.book.current);
            state["recordings"] = self.journey.recordings();
            state["history"] = self.journey.history();
        }
        if let Some(remote) = remote {
            state["store"] = self.site_view(remote, p);
        }
        if matches!(view, "board" | "advice") && guarded.is_some() {
            if let Some(hut) = guarded.filter(|_| view == "board") {
                state["verified"] = json!(self.orders.is_some());
                state["traverseTeam"] = json!(self.party.partners().len() + 1);
                state["traverses"] = self.traverses(hut);
                state["savedPlan"] = json!(self.book.plan);
            }
            let mut offers = self.table(p);
            offers.splice(
                0..0,
                self.circuits(p)
                    .map(|(id, name)| json!({"id":id,"name":name,"kind":"loop","prize":0})),
            );
            state["offers"] = Value::Array(offers);
        } else if view == "board" {
            // On the trail the board only provides details for the active quest.
            let active = self.atlas.get(self.journey.objective());
            state["offers"] = Value::Array(
                active
                    .into_iter()
                    .map(|site| self.site_view(site, p))
                    .collect(),
            );
        }
        Ok(state)
    }
}

impl App {
    fn expedition_sketch(
        &self,
        line: &[[f64; 2]],
        profile: &[[f64; 4]],
        length: f64,
    ) -> Vec<[i32; 3]> {
        // Sample the same path as the forecast, before the GPS consumes it.
        // The profile stores remaining distance, in reverse vertex order.
        let mut sketch = Vec::with_capacity(129);
        if length > 0. {
            let mut segment = 0;
            let along = |i: usize| length - profile[line.len() - 1 - i][0];
            for step in 0..=128 {
                let d = length * f64::from(step) / 128.;
                while segment + 2 < line.len() && along(segment + 1) < d {
                    segment += 1;
                }
                let start = along(segment);
                let t =
                    ((d - start) / (along(segment + 1) - start).max(f64::EPSILON)).clamp(0., 1.);
                let [x, y] = line[segment];
                let [u, v] = line[segment + 1];
                let (x, y) = (x + (u - x) * t, y + (v - y) * t);
                let Some(height) = self.trail_surface(x, y) else {
                    return Vec::new();
                };
                sketch.push([
                    (x - line[0][0]).round() as i32,
                    (y - line[0][1]).round() as i32,
                    height.round() as i32,
                ]);
            }
        }
        sketch
    }

    fn adventure_new_save(&self, avatar: &Value) -> Reply {
        let now = js_sys::Date::now() / 1000.;
        let mut avatar = Avatar::parse(avatar)?;
        avatar.hospice = true;
        let scene = climate::game_time(now);
        let (run, runner) = self.adventure_start(scene, climate::simulation(scene), HOSPICE_POS);
        let s = LocalSave {
            format: 2,
            rules: 1,
            trip_id: crate::tracks::new_uuid(),
            saved_s: now,
            journey: Some(Journey::new_adventure()),
            pack: Pack::default(),
            book: Book::default(),
            avatar,
            simulation: aventure::save(&run, &Accumulator::default()),
            runner,
            stats: FreeStats::default(),
            pending_m: 0.,
            boost: false,
            gps: None,
            suspended: None,
            snap: true,
        };
        Ok(json!({"payload":serde_json::to_string(&s).map_err(|_|INVALID)?}))
    }

    fn adventure_validate(&self, payload: &str) -> Reply {
        let s = serde_json::from_str::<LocalSave>(payload).map_err(|_| INVALID)?;
        self.check_adventure(&s)?;
        Avatar::parse(&json!(s.avatar))?;
        let scene = climate::game_time(js_sys::Date::now() / 1000.);
        let mut run =
            aventure::restore(s.simulation, scene, climate::simulation(scene)).ok_or(INVALID)?;
        if s.journey.as_ref().is_some_and(|j| !j.valid(&run)) {
            return Err(INVALID);
        }
        s.pack.attach(&mut run)?;
        Ok(json!({"valid":true}))
    }

    pub(in crate::app) fn walk_to_point(
        &mut self,
        line: Vec<[f64; 2]>,
        name: String,
    ) -> Result<(), &'static str> {
        let remembered = self.remember_walk();
        let result = self.begin_walk(line, name, true, None);
        if remembered && result.is_err() {
            self.trail.adventure.as_mut().unwrap().suspended = None;
        }
        result
    }

    /// Apply identical guards to map clicks, touches and notebook routes.
    /// Keep the old GPS and snap state until the new route has been saved.
    pub(in crate::app) fn start_walk(
        &mut self,
        line: Vec<[f64; 2]>,
        name: String,
    ) -> Result<(), &'static str> {
        self.begin_walk(line, name, false, None)
    }

    fn begin_walk(
        &mut self,
        line: Vec<[f64; 2]>,
        name: String,
        detour: bool,
        record: Option<&str>,
    ) -> Result<(), &'static str> {
        if let Some(a) = &mut self.trail.adventure {
            if a.journey.on_climb()
                || a.climb_order.is_some()
                || a.journey.resting()
                || a.journey.waiting()
                || a.journey.distress_cause(&a.physio.run).is_some()
            {
                return Err(BUSY);
            }
            if a.pack.camped() {
                return Err("Replie ton abri avant de repartir.");
            }
            let inside = a.book.indoors;
            if inside && a.pack.busy_s() > 0 {
                return Err(BUSY);
            }
            // Save the recording and the route together, before the first step.
            let previous_journey = if let Some(action) = record {
                let previous = a.journey.clone();
                if !matches!(action, "start" | "resume")
                    || !a.journey.record(action, a.physio.run.scene_unix_s())
                {
                    return Err("La sortie a changé.");
                }
                Some(previous)
            } else {
                None
            };
            a.book.indoors = false;
            let previous = if detour { None } else { a.suspended.take() };
            if let Err(e) = self.persist_adventure(Some((&line, &name))) {
                let a = self.trail.adventure.as_mut().unwrap();
                a.book.indoors = inside;
                if let Some(journey) = previous_journey {
                    a.journey = journey;
                }
                if !detour {
                    a.suspended = previous;
                }
                return Err(e);
            }
            if inside {
                if let Some(orders) = &mut self.trail.adventure.as_mut().unwrap().orders {
                    orders.inputs.push(json!({"action":{"op":"exit"}}));
                }
            }
        }
        self.trail.snapper.release();
        self.nav_start_walk(line, name, detour);
        Ok(())
    }

    pub(in crate::app) fn camp_camera(&self) -> &'static str {
        "drone"
    }

    pub(super) fn start_camp_dream(&mut self) -> Result<(), &'static str> {
        let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
        let (completed, elapsed) = a.journey.camp_sleep().ok_or("Aucune nuit au bivouac.")?;
        if a.journey.waiting() || a.journey.distress_cause(&a.physio.run).is_some() {
            return Err(BUSY);
        }
        let (story, seconds) = crate::parenthese::tales::camp_excerpt(completed, elapsed);
        let mut dream = crate::parenthese::Journey::from_trails(
            story,
            &self.trail_state.trails,
            self.layout.projection,
        )
        .ok_or("Rêve indisponible.")?;
        dream.seek(seconds);
        dream.paused = a.playback.paused();
        a.evening = None;
        a.under_canvas = false;
        a.dream = Some(dream);
        let site = a.pack.camp_view().and_then(|v| v.site);
        self.frame_camp(site);
        Ok(())
    }

    fn frame_camp(&mut self, site: Option<u8>) {
        let bearing = site.map_or(self.trail.free.heading, |n| f64::from(n) * 45. - 17.);
        self.nav_select(self.camp_camera());
        self.trail.camera.heading = bearing;
        self.trail.camera.yaw_offset = 0.;
    }

    pub(in crate::app) fn cancel_camp_preview(&mut self) {
        if let Some(old) = self.trail.adventure.as_mut().and_then(|a| a.preview.take()) {
            if self.nav_camera() == self.camp_camera() {
                self.nav_select(old.back);
                self.trail.camera = old.camera;
            }
        }
    }

    pub(in crate::app) fn adventure_command(&mut self, v: &Value) -> Reply {
        if v["op"] == "presence" {
            return self.adventure_presence(v);
        }
        match v["action"].as_str() {
            Some("new-adventure") => return self.adventure_new_save(&v["avatar"]),
            Some("validate-adventure") => {
                return self.adventure_validate(v["payload"].as_str().ok_or(INVALID)?)
            }
            Some("save-adventure") => {
                self.write_adventure()?;
                return Ok(json!({"ok":true}));
            }
            _ => {}
        }
        // The next command is neither authorised nor persisted here. The
        // UI only indicates how to leave the current compartment on screen.
        let previous = v["chainPrev"] == true;
        let next = (v["chainNext"] == true).then(|| v["chainSlot"].as_str().unwrap_or(""));
        let mut command;
        let v = if v.get("chainPrev").is_some()
            || v.get("chainNext").is_some()
            || v.get("chainSlot").is_some()
        {
            command = v.clone();
            if let Some(obj) = command.as_object_mut() {
                for key in ["chainPrev", "chainNext", "chainSlot"] {
                    obj.remove(key);
                }
            }
            &command
        } else {
            v
        };
        self.adventure_catalogue();
        let id = v["id"].as_str().unwrap_or("");
        let op = v["op"].as_str().unwrap_or("");
        let p = [self.trail.free.x, self.trail.free.y];
        let a = self.trail.adventure.as_ref().ok_or(CLOSED)?;
        if op == "paraglider" {
            return self.paraglider_command(v);
        }
        if a.wing.is_some()
            && !matches!(op, "info" | "party-now" | "radar" | "visited" | "sacs-map")
        {
            return Err("Termine ton vol avant cette action.");
        }
        if op == "hand-plan" {
            let guarded = a.shelter(p).is_some_and(|s| s.guarded());
            let plan = if a.journey.on_climb() {
                None
            } else {
                a.pack
                    .hand_plan(&a.physio.run, &v["gesture"], a.hand_context(guarded))
            };
            return Ok(json!({"moves":plan}));
        }
        if op == "wall-plan" {
            return a
                .journey
                .wall_plan(&a.physio.run, &a.pack, id)
                .ok_or(UNKNOWN);
        }
        if op == "sacs-map" {
            return Ok(
                json!({"xy":Journey::SACS_START,"name":Journey::SACS_NAME,"routes":Journey::rock_routes()}),
            );
        }
        if op == "manual-pitch" {
            let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
            let limit = a.manual_pitch.as_mut().ok_or(INVALID)?;
            if let Some(fraction) = v["fraction"].as_f64().filter(|x| (0. ..=1.).contains(x)) {
                // A move only allows more ordinary one-second ticks. Keep
                // the last stretch for the finish with both hands on top.
                *limit = limit.max(0.95 * fraction);
                return Ok(json!({"ok":true}));
            }
            let exit = v["exit"].as_str().ok_or(INVALID)?;
            if !matches!(exit, "won" | "fell" | "playing" | "interrupt") {
                return Err(INVALID);
            }
            a.manual_pitch = None;
            if exit != "won" {
                if !a.journey.on_climb() {
                    a.climb_order = None;
                } else if exit == "fell" {
                    let retreat = aventure::ClimbOrder::Rock(aventure::RockAction::Downclimb);
                    if !a.playback.paused()
                        && !a.party.paused()
                        && a.save_error.is_none()
                        && a.journey
                            .check_climb(&a.physio.run, &a.pack, retreat)
                            .is_ok()
                    {
                        a.climb_order = Some(retreat);
                    } else {
                        a.playback = Playback::Paused;
                    }
                } else if exit == "playing" {
                    a.playback = Playback::Paused;
                }
            }
            return Ok(json!({"ok":true}));
        }
        if matches!(op, "sacs" | "rock") {
            let order = if op == "sacs" {
                aventure::ClimbOrder::Sacs(v["forward"].as_bool().ok_or(INVALID)?)
            } else {
                aventure::ClimbOrder::Rock(
                    serde_json::from_value(v["rock"].clone()).map_err(|_| INVALID)?,
                )
            };
            if a.playback.paused() || a.party.paused() || a.book.indoors || a.save_error.is_some() {
                return Err(BUSY);
            }
            if a.sight.is_some() {
                return Err("Range les jumelles.");
            }
            let manual = v["manual"] == true;
            if manual
                && (a.party.size() != 1
                    || a.climb_order.is_some()
                    || a.journey.on_climb()
                    || !matches!(
                        order,
                        aventure::ClimbOrder::Rock(aventure::RockAction::Climb)
                    )
                    || !a
                        .journey
                        .rock_status(&a.physio.run)
                        .is_some_and(|r| r["id"] == "prairie" && r["section"] == 0))
            {
                return Err(BUSY);
            }
            a.journey.check_climb(&a.physio.run, &a.pack, order)?;
            self.stop_walk();
            self.release_trail_input();
            let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
            a.suspended = None;
            a.climb_order = Some(order);
            a.manual_pitch = manual.then_some(0.);
            return Ok(json!({"ok":true}));
        }
        if a.journey.on_climb()
            && matches!(
                op,
                "gps" | "door" | "camp-preview" | "camp-confirm" | "plan-guide"
            )
        {
            return Err("Termine le passage technique.");
        }
        if op == "climb-trial" {
            use aventure::{climbing::Trial, pack::Technique};
            let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
            if id == "close" {
                a.climbing_trial = None;
                return Ok(json!({"left":true}));
            }
            if id == "choose" {
                let clock = v["clock"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or(INVALID)?;
                let choice = serde_json::from_value(v["choice"].clone()).map_err(|_| INVALID)?;
                let result = a
                    .climbing_trial
                    .as_mut()
                    .ok_or(CLOSED)?
                    .play(clock, choice)?;
                if result["left"] == true {
                    a.climbing_trial = None;
                }
                return Ok(result);
            }
            let technique = match id {
                "equippedRock" => Technique::EquippedRock,
                "viaFerrata" => Technique::ViaFerrata,
                "steepIce" => Technique::SteepIce,
                _ => return Err(INVALID),
            };
            let trial = Box::new(Trial::new(&a.physio.run, &a.pack, &a.journey, technique)?);
            let result = trial.view()?;
            a.climbing_trial = Some(trial);
            return Ok(result);
        }
        // The 3D overview projects pins itself. Avoid computing the notebook's
        // terrain, tracks, summit access and inventory for a list of labels.
        if op == "map-layers" && self.nav.overview() {
            self.set_map_layers(&v["layers"]);
            if let Ok(bounds) = serde_json::from_value::<[f64; 4]>(v["bounds"].clone()) {
                self.focus_expedition(bounds);
            }
            return Ok(json!({"ok":true}));
        }
        if op == "visited" {
            if !id.is_empty() {
                let place = a.atlas.get(id).and_then(|site| {
                    if a.journey.visited(&site.id) {
                        Some(a.site_view(site, p))
                    } else if crate::adventure_labels::landmark(site) {
                        Some(Adventure::map_reference(site, p))
                    } else {
                        None
                    }
                });
                return Ok(json!({"place": place}));
            }
            let places: Vec<_> = a
                .atlas
                .sites
                .iter()
                .filter(|site| {
                    crate::adventure_labels::landmark(site) || a.journey.visited(&site.id)
                })
                .map(|site| {
                    json!({"id":site.id,"name":site.name,"kind":site.family,
                    "legendary":site.iconic,"visited":a.journey.visited(&site.id)})
                })
                .collect();
            let mut result = json!({});
            result["places"] = Value::Array(places);
            return Ok(result);
        }
        if op == "camp-departure-skip" {
            self.trail.adventure.as_mut().ok_or(CLOSED)?.departure = None;
            self.release_trail_input();
            return Ok(json!({"ok":true}));
        }
        if matches!(op, "map-in" | "map-out" | "map-north") && self.nav.overview() {
            self.adventure_map_control(op);
            return Ok(json!({"ok":true}));
        }
        if op == "explore-view" {
            if a.book.indoors || a.preview.is_some() || a.atlas.cells_wide == 0 {
                return Err(BUSY);
            }
            self.nav_select(if self.nav.overview() { "trail" } else { "map" });
            return Ok(json!({"ok":true}));
        }
        // Pure camera action, also available while asleep. No order or save.
        if op == "camp-dream" {
            self.start_camp_dream()?;
            return Ok(json!({"ok":true}));
        }
        if op == "camp-inside" {
            if a.journey.camp_sleep().is_none()
                || a.journey.waiting()
                || a.journey.distress_cause(&a.physio.run).is_some()
            {
                return Err("Aucune nuit au bivouac.");
            }
            let site = self.adventure_shelter().ok_or("Abri indisponible.")?.site();
            let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
            a.dream = None;
            a.evening = None;
            a.under_canvas = true;
            self.frame_camp(site);
            return Ok(json!({"ok":true}));
        }
        if op == "camp-view" {
            if !a.pack.camped() {
                return Err("Aucun bivouac en cours.");
            }
            let site = a.pack.camp_view().and_then(|v| v.site);
            let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
            a.under_canvas = false;
            a.dream = None;
            a.wake = None;
            a.evening = None;
            self.frame_camp(site);
            return Ok(json!({"ok":true}));
        }
        if op == "camp-preview-close" {
            self.cancel_camp_preview();
            return Ok(json!({"ok":true}));
        }
        if op == "camp-confirm" {
            let preview = a.preview.ok_or("Choisis un emplacement.")?;
            if !preview.allowed
                || distance(preview.origin, p) > 0.5
                || self.trail.free.target.is_some()
            {
                return Err("Emplacement indisponible. Choisis à nouveau.");
            }
            // Only a standard pitch reaches persistence and server replay.
            // Revalidate the inventory, terrain and all ordinary action gates.
            return self.adventure_command(&json!({"action":"adventure","op":"pitch",
                "id":preview.kit.shelter,"site":preview.kit.site}));
        }
        if op == "verification" {
            let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
            let line = (distance(p, HOSPICE_POS) <= 5.1)
                .then_some(pyren3d_terrain::aventure_atlas::records::HOSPICE);
            let mut out =
                json!({"avatar":a.avatar.id,"position":p,"line":line,"active":a.orders.is_some()});
            if v["avatar"] == a.avatar.id {
                match v["command"].as_str() {
                    Some("begin") => {
                        if a.journey.waiting() && v["incident"].is_null() {
                            return Err("Réponds d’abord à l’imprévu en cours.");
                        }
                        a.orders = Some(Verification {
                            inputs: Vec::new(),
                            achievements: serde_json::from_value(v["achievements"].clone())
                                .map_err(|_| INVALID)?,
                        });
                    }
                    Some("progress") => {
                        let session = a.orders.as_mut().ok_or("Suivi interrompu.")?;
                        session.achievements = serde_json::from_value(v["achievements"].clone())
                            .map_err(|_| INVALID)?;
                        a.announce_unlocks();
                    }
                    Some("incident") => {
                        if a.orders.is_none() {
                            return Err("Suivi interrompu.");
                        }
                        out["answer"] =
                            json!(a.journey.follow_incident(&a.physio.run, &v["incident"])?);
                        self.keys.clear();
                        self.adventure_checkpoint();
                    }
                    Some("end") => a.orders = None,
                    Some("pull") => {
                        if let Some(orders) = a.orders.as_mut() {
                            out["inputs"] = Value::Array(std::mem::take(&mut orders.inputs));
                        }
                    }
                    _ => {}
                }
            }
            return Ok(out);
        }
        if a.journey.distress_cause(&a.physio.run).is_some()
            && !matches!(op, "info" | "party" | "party-now" | "radar" | "rescue")
        {
            return Err("Appelle les secours.");
        }
        if matches!(
            op,
            "plan-save" | "plan-clear" | "plan-guide" | "traverse-start"
        ) {
            if v["trip"].as_str() != Some(&a.trip_id) || v["expected"] != json!(a.book.plan) {
                return Err("Le plan a changé. Rouvre le carnet.");
            }
            if op == "traverse-start" {
                let hut = a
                    .shelter(p)
                    .filter(|s| s.guarded() && v["from"] == s.id)
                    .ok_or(NOT_HERE)?;
                if a.journey.waiting() || a.journey.resting() || a.pack.busy_s() > 0 {
                    return Err(BUSY);
                }
                return self.save_itinerary(p, Some(&v["stages"]), Some(hut.id.clone()));
            }
            if op != "plan-guide" {
                return self.save_itinerary(p, (op == "plan-save").then_some(&v["stages"]), None);
            }
            if a.book.plan.next_id() != Some(id) {
                return Err("Cette étape n’est plus la prochaine arrivée.");
            }
        }
        let op = if op == "plan-guide" { "gps" } else { op };
        if op == "itinerary" {
            return self.adventure_itinerary(p, &v["stages"]);
        }
        if op == "camp-fire" {
            let shelter = self.fauna.shelter.as_ref().filter(|s| s.preview.is_none());
            if a.pack.pitched_shelter().is_none()
                || (shelter.is_none() && !self.nav.overview())
                || a.journey.resting()
                || a.journey.waiting()
                || a.book.indoors
            {
                return Err("Feu indisponible.");
            }
            let fire = a.fire.update(shelter, self.camp_fire_allowed()).toggle()?;
            let site = a.pack.camp_view().and_then(|v| v.site);
            self.trail.adventure.as_mut().ok_or(CLOSED)?.fire = fire;
            self.frame_camp(site);
            return Ok(json!({"ok":true}));
        }
        let source = self.adventure_water(p);
        let water_or_glacier =
            self.trail_state
                .areas
                .as_ref()
                .map_or(self.trail.free.swimming, |areas| {
                    let flags = areas.flags_at(p[0], p[1]);
                    flags.water || flags.glacier
                });
        let shelter = a.shelter(p);
        let at_hut = a.book.shelter_at(&a.atlas, p).is_some();
        let incomplete = std::cell::Cell::new(false);
        let height = || camp_height(&self.layout, &self.heights, &self.bounds, &incomplete);
        let trails = &self.trail_state;
        let areas = trails.areas.as_deref().filter(|_| self.refuge_state.loaded);
        let paths = || trails.camp_index(&self.layout);
        let here = shelter.filter(|s| s.guarded());
        let overnight = shelter.map(|s| s.guarded());
        let guarded = here.map(|s| s.id.clone());
        let hot = here.and_then(|s| s.hut.as_ref()).is_some_and(|h| {
            matches!(
                climate::service(h, climate::game_time(js_sys::Date::now() / 1000.)),
                Etat::Ouvert { .. }
            )
        });
        let board = || here.is_some() && a.table(p).iter().any(|s| s["id"] == id);
        match op {
            "camp-preview" => {
                if self.seat.is_some() {
                    return Err("Relève-toi avant de choisir un emplacement.");
                }
                if self.trail.free.target.is_some() || self.trail.speed > 0.01 {
                    return Err("Arrête-toi avant de choisir un emplacement.");
                }
                if a.journey.waiting()
                    || a.journey.resting()
                    || a.pack.busy_s() > 0
                    || a.sight.is_some()
                {
                    return Err(BUSY);
                }
                if at_hut || water_or_glacier {
                    return Err("Éloigne-toi du refuge et rejoins la terre ferme.");
                }
                let site = v["site"]
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or(INVALID)?;
                let (kit, row) = {
                    let height = height();
                    let land = a
                        .camp_ground(p, areas, &height, paths(), &incomplete)
                        .ok_or("Terrain indisponible. Actualise les emplacements.")?;
                    a.pack.preview_site(&a.physio.run, &land, id, site)?
                };
                let placement = CampPreview {
                    kit,
                    origin: p,
                    allowed: row.get("error").is_none(),
                    back: a.preview.map_or_else(|| self.nav_camera(), |old| old.back),
                    camera: a.preview.map_or(self.trail.camera, |old| old.camera),
                };
                self.trail.adventure.as_mut().ok_or(CLOSED)?.preview = Some(placement);
                self.frame_camp(kit.site);
                // A blocked site is still a successful preview. Only
                // command failures may put an error at the top level.
                return Ok(json!({"candidate":row}));
            }
            "compare" => {
                let hut = match v["hut"].as_str().filter(|id| !id.is_empty()) {
                    Some(id) => a
                        .atlas
                        .get(id)
                        .filter(|s| s.guarded() && a.journey.visited(id)),
                    None => here,
                }
                .ok_or(NOT_HERE)?;
                let cmd = json!({"op":"buy","id":id,"replace":v["replace"]});
                let (pack, mut trial, wait) = a.pack.trial(&a.physio.run, &hut.id, &cmd)?;
                let mut out = json!({"before":a.pack.comparison_stats(&a.physio.run),
                    "after":pack.comparison_stats(&trial),"wait":wait});
                if let Some(target) = v["target"].as_str().filter(|s| !s.is_empty()) {
                    let dest = a
                        .atlas
                        .get(target)
                        .filter(|_| {
                            a.visible(target)
                                || (here.is_some() && a.table(p).iter().any(|o| o["id"] == target))
                        })
                        .ok_or(UNKNOWN)?
                        .target(p);
                    let (line, _) = self.discovery_path(dest)?;
                    let a = self.trail.adventure.as_ref().ok_or(CLOSED)?;
                    let mut journey = a.journey.clone();
                    journey.prepare_with_pack(&mut trial, &pack, a.party.size());
                    let (before, current) = self.nav_profile_for(&line, &a.physio.run);
                    let (after, supplies) = self.nav_profile_for(&line, &trial);
                    let [metres, up, secs, _] = *before.last().ok_or(UNKNOWN)?;
                    out["route"] = json!({"metres":metres,"up":up,
                        "before":secs/aventure::SPEED,"after":after.last().ok_or(UNKNOWN)?[2]/aventure::SPEED,
                        "supplies":supplies.view(&trial),"daylightS":a.clock.daylight_s(self.scene_unix_ms()),
                        "current":a.journey.route_plan(&a.physio.run,&line,&a.pack,current.gear),
                        "planned":journey.route_plan(&trial,&line,&pack,supplies.gear)});
                }
                return Ok(out);
            }
            "sight" => {
                let previous = self.nav_camera();
                let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
                if let Some(view) = a.sight.take() {
                    self.nav_select(view);
                } else {
                    if a.pack.zoom() == 0 {
                        return Err("Porte les jumelles pour observer.");
                    }
                    if a.pack.busy_s() != 0 || a.journey.waiting() {
                        return Err(BUSY);
                    }
                    a.pack.hand_check(v, a.hand_context(false))?;
                    a.sight = Some(previous);
                    a.storage.start(a.pack.quick_action(v));
                    self.nav_select("eyes");
                }
                return Ok(json!({"ok":true}));
            }
            "party-now" => {
                let mut layout = self.layout.clone();
                layout.max_level = self.relief.base_max();
                let summit = a
                    .atlas
                    .sites
                    .iter()
                    .filter(|s| {
                        s.family == "sommet"
                            && s.reached(p, |[x, y]| {
                                pyren3d_terrain::ground_height(&layout, &self.heights, x, y)
                                    .map(f64::from)
                            })
                    })
                    .min_by(|s, t| distance(s.xy, p).total_cmp(&distance(t.xy, p)));
                return Ok(
                    json!({"x":p[0],"y":p[1],"id":a.avatar.id,"summit":summit.map(|s|&s.id),"seq":a.pack.transfer_seq(),"retreat":a.journey.retreat(),"stuck":a.physio.run.gear_block.is_some(),
                "flying":a.wing.is_some(),"verified":a.orders.is_some(),"relay":a.journey.belay_anchor(&a.physio.run,&a.pack),
                "room":guarded,"quest":a.journey.objective(),"success":a.journey.last_success(),
                "gate":a.journey.party_gate(&a.physio.run,p),
                "harness":a.pack.harness_on(),
                "rope":u8::from(a.pack.has_rope()),"speed":self.trail.free.speed}),
                );
            }
            "party" => {
                let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
                let replay = a.party.update(&v["state"]);
                let changed = a.party.size() >= 2 && a.journey.social("rope");
                if replay {
                    self.adventure_visits(true);
                }
                if changed {
                    self.adventure_checkpoint();
                }
                return Ok(json!({"ok":true}));
            }
            "info" => {
                let mut info = a.info(p, v["view"].as_str().unwrap_or(""), id)?;
                if v["view"] == "flights" {
                    info["flightLog"] = json!(a.book.flights);
                    // Project only when viewing the log. Saved fixes stay compact.
                    for (i, report) in a.book.flights.recent.iter().enumerate() {
                        info["flightLog"]["recent"][i]["gps"] = json!(report
                            .track
                            .iter()
                            .map(|&[x, y, _, _]| self
                                .layout
                                .projection
                                .to_wgs84(x.into(), y.into()))
                            .collect::<Vec<_>>());
                    }
                }
                info["weather"] = json!(self
                    .weather
                    .resolved
                    .map(|r| pyren3d_terrain::weather::ui::source_line(r.source)));
                info["sun"] = json!(self.sun_light().elevation_deg);
                if matches!(v["view"].as_str(), Some("advice" | "board")) {
                    info["daylightS"] = json!(a.clock.daylight_s(self.scene_unix_ms()));
                }
                if matches!(v["view"].as_str(), Some("advice" | "passages")) {
                    info["terrain"] = json!(aventure::terrain_at(
                        self,
                        &a.physio.run,
                        p,
                        self.trail.free.heading
                    ));
                }
                info["waterOrGlacier"] = json!(water_or_glacier);
                if v["view"] == "pack" && a.pack.can_survey_camp() && !water_or_glacier && !at_hut {
                    if let Some(land) = a.camp_ground(p, areas, &height(), paths(), &incomplete) {
                        info["campSites"] = a.pack.camp_sites(&a.physio.run, &land);
                    }
                }
                info["atHut"] = json!(at_hut);
                info["water"] = json!(source.as_ref().map(|s| &s.0));
                info["filteredSource"] = json!(source.as_ref().is_some_and(|s| s.1));
                info["hasFilter"] = json!(a.physio.run.rt.has_filter());
                if v["view"] == "map" {
                    if self.gpu.is_none() && a.avatar.hospice && a.journey.destination().is_none() {
                        info["approachLine"] =
                            json!(pyren3d_terrain::aventure_atlas::records::hospice_line(p));
                    }
                    info["sources"] = self.adventure_points(a);
                    info["terrain"] = self.adventure_terrain(a, None);
                    info["route"] = json!(self.trail.walk.resume_line(&self.trail.free));
                }
                return Ok(info);
            }
            "radar" if a.pack.tracks_enabled() => {
                let places: Vec<_> = a
                    .atlas
                    .sites
                    .iter()
                    .filter(|s| distance(s.xy, p) < 800. && a.visible(&s.id))
                    .map(|s| json!({"xy":s.xy,"kind":s.family,"visited":a.journey.visited(&s.id)}))
                    .collect();
                let points = &a.book.current.points;
                return Ok(
                    json!({"terrain":self.adventure_terrain(a,Some(p)), "places":places,
                    "sources":self.adventure_points(a),"points":&points[points.len().saturating_sub(100)..],
                    "route":self.trail.walk.resume_line(&self.trail.free)}),
                );
            }
            "radar" => {
                return Err("Porte une montre GPS ou un GPS de randonnée pour voir la mini-carte.")
            }
            "map-walk" if self.gpu.is_none() => {
                if a.book.indoors
                    || a.journey.waiting()
                    || a.journey.on_climb()
                    || a.playback.paused()
                    || a.party.paused()
                    || a.save_error.is_some()
                {
                    return Err(BUSY);
                }
                let [x, y]: [f64; 2] =
                    serde_json::from_value(v["xy"].clone()).map_err(|_| INVALID)?;
                if !x.is_finite() || !y.is_finite() || !self.bounds.contains(x, y) {
                    return Err(INVALID);
                }
                self.trail_walk_to([x, y]);
                return Ok(json!({"ok":true}));
            }
            "approach" if a.journey.destination().is_some() => {
                return Err("Première approche déjà terminée.")
            }
            "door" | "approach" | "follow" => {
                let (line, name) =
                    match op {
                        "door" => {
                            let site = a.nearby_door(p).ok_or(NOT_HERE)?;
                            (vec![p, site.target(p)], "Porte du refuge")
                        }
                        // The initial marked approach remains available without equipment.
                        "approach" => {
                            let name = if a.avatar.hospice {
                                "Hospice de France"
                            } else {
                                "La Rencluse"
                            };
                            let goal = a.atlas.get(a.starting_hut()).ok_or(UNKNOWN)?.target(p);
                            (
                                if distance(p, goal) < 12. {
                                    vec![p, goal]
                                } else if let Some(line) =
                                    pyren3d_terrain::aventure_atlas::records::hospice_line(p)
                                        .filter(|_| a.avatar.hospice)
                                {
                                    line
                                } else {
                                    self.discovery_line(p, goal)
                                        .ok_or("Rejoins le sentier balisé.")?
                                },
                                name,
                            )
                        }
                        "follow" if a.pack.tracks_enabled() => {
                            let track = if id == "live" {
                                &a.book.current
                            } else {
                                a.book
                                    .history
                                    .get(id.parse::<usize>().map_err(|_| UNKNOWN)?)
                                    .ok_or(UNKNOWN)?
                            };
                            (
                                track
                                    .follow(p)
                                    .ok_or("Rejoins une extrémité de la trace à moins de 35 m.")?,
                                "Ma trace",
                            )
                        }
                        _ => return Err(
                            "Porte une montre GPS ou un GPS de randonnée pour suivre une trace.",
                        ),
                    };
                let line = self.refuge_state.walls.route(line);
                if op == "door" {
                    self.walk_to_point(line, name.into())?;
                } else {
                    self.start_walk(line, name.into())?;
                }
                return Ok(json!({"ok":true}));
            }
            "preview" | "gps" => {
                let outing = op == "preview" && v["outing"] == true && here.is_some();
                let (mut line, name, kind) = if let Some(mode) = v["wall"].as_str() {
                    if !a.pack.gps() {
                        return Err("Porte un GPS de randonnée.");
                    }
                    a.pack
                        .hand_check(&json!({"op":"gps"}), a.hand_context(false))?;
                    let bypass = match mode {
                        "approach" => false,
                        "bypass" => true,
                        _ => return Err(UNKNOWN),
                    };
                    let dest = Journey::wall_target(id, bypass).ok_or(UNKNOWN)?;
                    let line = self.wall_path(p, dest, id, bypass)?;
                    (
                        line,
                        if bypass {
                            "Contournement de la voie"
                        } else {
                            "Approche de la voie"
                        }
                        .to_owned(),
                        "wall",
                    )
                } else if let Some((_, name)) = a.circuits(p).find(|(key, _)| *key == id) {
                    (
                        self.refuge_state
                            .walls
                            .route(hospice::circuit(id, p).ok_or(UNKNOWN)?),
                        name.to_owned(),
                        "loop",
                    )
                } else {
                    // A keeper can describe only the outings offered at this hut.
                    let offered = board();
                    let guided = op == "gps" && (a.journey.visited(id) || offered);
                    if !guided && !a.pack.gps() && (op == "gps" || here.is_none()) {
                        return Err("Porte un GPS de randonnée pour calculer un trajet.");
                    }
                    if !guided && (op == "gps" || here.is_none()) {
                        a.pack
                            .hand_check(&json!({"op":"gps"}), a.hand_context(false))?;
                    }
                    let target = a
                        .atlas
                        .get(id)
                        .filter(|_| a.visible(id) || offered)
                        .ok_or(UNKNOWN)?;
                    let dest = target.target(p);
                    let name = target.name.clone();
                    let kind = target.family;
                    let (line, _) = self.discovery_path(dest)?;
                    (line, name, kind)
                };
                // The board forecasts the whole outing. GPS still stops at the destination.
                let round = outing && matches!(kind, "lac" | "col" | "sommet");
                if round {
                    let back: Vec<_> = line.iter().rev().skip(1).copied().collect();
                    line.extend(back);
                }
                let length = line.windows(2).map(|w| distance(w[0], w[1])).sum::<f64>();
                let a = self.trail.adventure.as_ref().ok_or(CLOSED)?;
                // Like the multi-stage planner, use the carried provisions on a
                // private runner. Do not assume a refill or a stop along the way.
                let mut runner = a.physio.run.clone();
                let mut budget =
                    outing.then(|| aventure::Itinerary::new(&runner, &a.pack, &a.journey));
                let daylight = a.clock.daylight_s(self.scene_unix_ms());
                let (coords, points) = if outing {
                    self.known_water(a)
                } else {
                    Default::default()
                };
                let mut springs = Vec::new();
                let mut last_source = None;
                let mut night_at = None;
                let mut grade = Difficulty::Unrated;
                // One entry per profile interval, retaining short technical sections.
                let mut terrain = [0_u8; 128];
                let mut outbound = None;
                let mut previous_m = 0.;
                let (profile, supplies) =
                    self.nav_profile_along(&line, &mut runner, |xy, swimming, trial, forecast| {
                        if let Some(budget) = &mut budget {
                            let at = trial.rt.session.distance_m - a.physio.run.rt.session.distance_m;
                            // The mirrored route includes the exact turn as a GPS vertex.
                            // Use the same initial stock and digestion as the whole trip.
                            if round && outbound.is_none() && at >= length * 0.5 - 1e-5 {
                                outbound = Some(forecast.view(&a.physio.run));
                            }
                            let elapsed = (trial.rt.state.elapsed_s - a.physio.run.rt.state.elapsed_s) / aventure::SPEED;
                            if night_at.is_none() && daylight.is_some_and(|d| elapsed >= d) {
                                night_at = Some(at.round());
                            }
                            let local = forecast.sample_grade.unwrap_or(Difficulty::Unrated);
                            grade = grade.max(local);
                            let section = match forecast.sample_need {
                                Need::Piolet => 3,
                                Need::Crampons => 2,
                                _ if local >= Difficulty::T3 => 1,
                                _ => 0,
                            };
                            if section > 0 && length > 0. {
                                let bin = |m: f64| (m / length * 128.).clamp(0., 128.);
                                let first = (bin(previous_m).floor() as usize).min(127);
                                let end = (bin(at).ceil() as usize).max(first + 1);
                                for cell in &mut terrain[first..end] {
                                    *cell = (*cell).max(section);
                                }
                            }
                            previous_m = at;
                            let source = adventure_source(&coords, &points, xy, swimming);
                            if let Some(w) = source {
                                if last_source != Some(&w.id) {
                                    springs.push(json!({"atM":at.round(),"name":w.title(),"potable":w.potable}));
                                }
                            }
                            last_source = source.map(|w| &w.id);
                            // A marker is not a refill. Budget only what the player carries.
                            budget.sample(trial, forecast, None);
                        }
                    });
                let mut provisions = supplies.view(&a.physio.run);
                if let Some(turn) = outbound {
                    provisions["outbound"] = json!({"needMl":turn["needMl"],"needG":turn["needG"]});
                }
                let access = a
                    .journey
                    .route_plan(&a.physio.run, &line, &a.pack, supplies.gear);
                let (up, secs) = profile
                    .last()
                    .map_or((0., 0.), |v| (v[1], v[2] / aventure::SPEED));
                let forecast = if outing {
                    let dark = daylight.is_some_and(|d| secs > d);
                    let plan = a.pack.proposal(
                        &a.physio.run,
                        &access,
                        &provisions,
                        supplies.cold,
                        supplies.hot,
                        dark,
                    );
                    let mut badges = a.journey.forecast_badges(length, up);
                    if let Some(site) = a.atlas.get(id) {
                        let mut trial = a.journey.clone();
                        trial.visit(
                            &runner,
                            id,
                            &site.name,
                            kind,
                            site.altitude.unwrap_or_default(),
                            site.iconic,
                            site.guarded(),
                        );
                        badges.extend(
                            trial
                                .achievements()
                                .difference(a.journey.achievements())
                                .cloned(),
                        );
                    }
                    // The profile stores remaining distance and climb in reverse order.
                    // Subtract the return leg at the turn-around point.
                    let expedition = a.atlas.get(id).filter(|site| site.prize() > 0).map(|site| {
                        let back = if round {
                            profile[profile.len() / 2]
                        } else {
                            [0.; 4]
                        };
                        let (level, bonus) = a.journey.expedition_bonus(
                            id,
                            length - back[0],
                            up - back[1],
                            site.iconic,
                        );
                        json!({"level":level,"bonus":bonus})
                    });
                    let sketch = self.expedition_sketch(&line, &profile, length);
                    json!({"sketch":sketch, "terrain":terrain.as_slice(), "grade":grade.grade(), "springs":springs, "nightAtM":night_at,
                        "expedition":expedition,"round":round,"arrivalMs":self.scene_unix_ms()+secs*climate::RATE*1000.,
                        "fatigue":runner.rt.visible_fatigue(),"hot":supplies.hot,"cold":supplies.cold,"badges":badges,"plan":plan})
                } else {
                    Value::Null
                };
                if op == "gps" {
                    let record = if kind == "loop" {
                        v["record"].as_str()
                    } else {
                        None
                    };
                    self.begin_walk(line, name.clone(), false, record)?;
                    if let Some(a) = &mut self.trail.adventure {
                        if let Some(action) = a.pack.quick_action(v) {
                            a.storage.start(Some(action));
                        }
                    }
                    if self.nav.overview() {
                        self.nav_select("trail");
                    }
                }
                return Ok(
                    json!({"name":name,"forecast":forecast,"metres":length,"seconds":secs,"up":up,"access":access,"supplies":provisions,"daylightS":daylight}),
                );
            }
            _ => {}
        }
        if op != "rescue" && !a.journey.climb_allows(op) {
            return Err("Termine le passage technique.");
        }
        let hide_ghost = op == "ghost" && id.is_empty();
        if a.journey.resting() && !hide_ghost {
            return Err(BUSY);
        }
        if op == "rescue" {
            if v["fee"].as_u64()
                != Some(if a.party.free_rescue() {
                    0
                } else {
                    a.journey.rescue_cost(&a.physio.run)
                })
                || v["trip"].as_str().is_some_and(|id| id != a.trip_id)
                || v["destination"].as_str() != Some(a.journey.rescue_destination())
            {
                return Err("Le coût ou la destination a changé. Vérifie le nouvel appel.");
            }
            self.adventure_return(ReturnToHut::Call)?;
            return Ok(json!({"ok":true}));
        }
        if a.journey.waiting() && op != "decide" && !hide_ghost {
            return Err("Choisis comment réagir à l’imprévu.");
        }
        if a.pack.busy_s() > 0 && op != "decide" && !hide_ghost {
            return Err(BUSY);
        }
        let sight = if op == "observe" {
            Some(self.adventure_sight()?)
        } else {
            None
        };
        if op == "identify" && !board() {
            return Err(UNKNOWN);
        }
        if op == "pin" && !matches!(id, "" | "isard" | "dplus1500") && !a.visible(id) && !board() {
            return Err(UNKNOWN);
        }
        a.pack.hand_check(v, a.hand_context(guarded.is_some()))?;
        let departure = if op == "fold"
            && !crate::app::app_map::reduced_motion()
            && self.trail.rig.is_some()
            && !a.playback.paused()
        {
            self.adventure_shelter()
                .and_then(crate::bivouac::Departure::new)
        } else {
            None
        };
        let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
        // Mutate a draft so a failed equipment or quota check cannot remove
        // water, a worn item or any part of the payment.
        let mut journey = a.journey.clone();
        let mut pack = a.pack.clone();
        let mut run = a.physio.run.clone();
        let mut avatar = a.avatar.clone();
        let mut book = a.book.clone();
        let mut starter = false;
        match op {
            "enter" | "exit" => {
                if pack.camped() {
                    return Err(BUSY);
                }
                book.cross_door(&a.atlas, p, op == "enter")?;
                if book.indoors {
                    let site = book.shelter_access(&a.atlas, p).ok_or(NOT_HERE)?;
                    starter = journey.enter_hut(&mut run, &mut pack, &site.id)?;
                }
            }
            "observe" => {
                book.known.insert(
                    sight
                        .as_ref()
                        .and_then(|v| v["id"].as_str())
                        .ok_or(UNKNOWN)?
                        .to_owned(),
                );
            }
            "fill" if guarded.is_none() => {
                let (_, filtered) = source.ok_or("Rejoins un point d’eau.")?;
                pack.fill_at_source(&mut run, filtered)?;
            }
            "ghost" => book.records.select(v)?,
            "decide" => {
                journey.decide(&mut run, &mut pack, v["choice"].as_str().ok_or(INVALID)?)?
            }
            "pitch" => pack.camp_action(
                &run,
                v,
                at_hut,
                a.camp_ground(p, areas, &height(), paths(), &incomplete)
                    .as_ref(),
            )?,
            "fold" => pack.camp_action(&run, v, at_hut, None)?,
            "blanket" => journey.use_blanket(&mut run, &mut pack)?,
            "camp-sleep" => journey.begin_camp_sleep(&pack, id)?,
            "camp-nap" => journey.begin_camp_nap(&pack, id)?,
            "sleep" | "nap" | "half-board" | "solidarity" => journey.hut_service(
                &mut run,
                op,
                overnight.filter(|_| !pack.camped()),
                hot,
                &v["hours"],
            )?,
            "ambition" => {
                if !id.is_empty() && !a.atlas.get(id).is_some_and(|s| s.family == "sommet") {
                    return Err(UNKNOWN);
                }
                journey.ambition = (!id.is_empty()).then(|| id.to_owned());
            }
            "record" => {
                if !journey.record(id, run.scene_unix_s()) {
                    return Err("La sortie a changé.");
                }
            }
            "pin" => {
                journey.set_expedition(id, guarded.is_some())?;
                if a.atlas.get(id).is_some() {
                    book.known.insert(id.to_owned());
                }
            }
            "identify" => {
                book.known.insert(id.to_owned());
            }
            "avatar" => {
                if guarded.is_none() {
                    return Err(NOT_HERE);
                }
                avatar = Avatar::parse(&v["avatar"])?;
                avatar.id = a.avatar.id.clone();
                avatar.approach = a.avatar.approach;
                avatar.near_hut = a.avatar.near_hut;
                avatar.hospice = a.avatar.hospice;
                if avatar.cap && journey.ui(&run)["cap"] != true {
                    return Err("Accessoire encore verrouillé.");
                }
            }
            _ => pack.perform(
                &mut run,
                &mut journey,
                a.orders.as_ref().map(|session| &session.achievements),
                guarded.as_deref(),
                hot,
                v,
            )?,
        }
        if op == "buy" && Pack::public_model(id).is_some_and(|(_, kind, _)| kind == "chart") {
            let hut = guarded
                .as_deref()
                .and_then(|id| a.atlas.get(id))
                .ok_or(NOT_HERE)?;
            book.learn_sheet(&a.atlas, hut.xy);
        }
        let resting = journey.resting() && !hide_ghost;
        std::mem::swap(&mut a.journey, &mut journey);
        std::mem::swap(&mut a.pack, &mut pack);
        std::mem::swap(&mut a.physio.run, &mut run);
        std::mem::swap(&mut a.avatar, &mut avatar);
        std::mem::swap(&mut a.book, &mut book);
        let target = self.trail.free.target;
        let interrupted = resting || matches!(op, "pitch" | "enter");
        let remembered = interrupted && self.remember_walk();
        if interrupted {
            self.trail.free.target = None;
        }
        if let Err(message) = self.write_adventure() {
            let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
            a.journey = journey;
            a.pack = pack;
            a.physio.run = run;
            a.avatar = avatar;
            a.book = book;
            self.trail.free.target = target;
            if remembered {
                a.suspended = None;
            }
            a.playback = crate::adventure_playback::Playback::Paused;
            return Err(message);
        }
        // The transaction has been saved. The swapped-out pack still knows
        // which pocket held the last serving.
        let mut show_access = false;
        let mut show_gesture = false;
        if let Some(a) = self.trail.adventure.as_mut() {
            let access = a.pack.access_action();
            if let Some(action) = access.filter(|_| pack.access_action().is_none()) {
                show_access = !a.book.indoors && !a.pack.camped() && guarded.is_none();
                if show_access && matches!(op, "eat" | "drink" | "battery") {
                    a.storage.access(action, previous, next);
                } else {
                    a.storage.start(None);
                }
            } else if access.is_none() {
                let quick = if op == "decide" {
                    pack.care_action(&a.pack)
                } else {
                    pack.quick_action(v)
                };
                if let Some(mut action) = quick {
                    pack.resolve_mix(&mut action, &run);
                    show_gesture = !self.weather.reduced
                        && !a.book.indoors
                        && (action.consuming
                            || matches!(
                                op,
                                "eat" | "fill" | "battery" | "care" | "cook" | "blanket"
                            ));
                    a.storage.start(Some(action));
                }
            }
        }
        if op == "enter" && journey.pending_return() > 0 {
            feed("homecoming", "Retour autonome", journey.pending_return());
        }
        if matches!(op, "pitch" | "enter") || departure.is_some() {
            if let Some(a) = self.trail.adventure.as_mut() {
                a.preview = None;
                a.departure = departure;
                if op == "pitch" {
                    a.morning = None;
                }
            }
            self.stop_walk();
            self.keys.clear();
        }
        if let Some(a) = self.trail.adventure.as_mut() {
            a.revision = a.revision.wrapping_add(1);
            if matches!(
                op,
                "decide"
                    | "enter"
                    | "exit"
                    | "pin"
                    | "half-board"
                    | "solidarity"
                    | "sleep"
                    | "camp-sleep"
                    | "camp-nap"
                    | "nap"
                    | "pitch"
                    | "fold"
                    | "school-kit"
                    | "buy"
                    | "move"
                    | "equip-plan"
                    | "save"
                    | "load"
                    | "light"
                    | "blanket"
                    | "battery"
                    | "lantern-on"
                    | "lantern-off"
                    | "lantern-charge"
                    | "cook"
                    | "eat"
                    | "cup"
                    | "drink"
                    | "fill"
            ) {
                if let Some(orders) = a.orders.as_mut() {
                    let mut input = json!({"action":v});
                    if op == "enter" {
                        // Local scheduling only. The server checks its own door.
                        let door = a.book.shelter_at(&a.atlas, p).and_then(|site| site.door());
                        input["door"] = json!(door);
                    }
                    orders.inputs.push(input);
                }
            }
            if resting {
                a.playback = crate::adventure_playback::Playback::Active;
            }
        }
        if op == "fold" {
            self.trail.adventure.as_mut().ok_or(CLOSED)?.evening = None;
        }
        if (matches!(op, "pitch" | "camp-sleep")
            || (op == "cook" && matches!(id, "ration-soupe" | "ration-risotto")))
            && !crate::app::app_map::reduced_motion()
            && self.trail.rig.is_some()
            && self
                .trail
                .adventure
                .as_ref()
                .is_some_and(|a| !a.playback.paused())
        {
            let (lon, lat) = self.layout.projection.to_wgs84(p[0], p[1]);
            let times =
                pyren3d_terrain::trail_mode::daylight::sun_times(self.scene_unix_ms(), lat, lon);
            if let (Some(camp), Some((_, sunset))) = (self.adventure_shelter(), times) {
                let a = self.trail.adventure.as_mut().ok_or(CLOSED)?;
                a.evening = if op == "camp-sleep" {
                    crate::bivouac::Bedtime::new(camp, sunset, a.fire).map(Evening::Bedtime)
                } else if op == "pitch" {
                    Some(Evening::Pitch(crate::bivouac::Installation::new(
                        camp, sunset,
                    )))
                } else {
                    crate::bivouac::Dinner::new(camp, sunset, id, a.pack.cooking_s())
                        .map(Evening::Dinner)
                };
                self.nav_select(self.camp_camera());
                self.release_trail_input();
            }
        }
        // A missing shot must never invalidate a successfully recorded night.
        if op == "camp-sleep"
            && !crate::app::app_map::reduced_motion()
            && self
                .trail
                .adventure
                .as_ref()
                .is_some_and(|a| a.evening.is_none())
        {
            let _ = self.start_camp_dream();
        }
        self.label_view = None;
        self.refresh_adventure_eta();
        notify("adventure-checkpoint");
        if departure.is_some() {
            if self.nav.overview() || self.trail.eye_pitch.is_some() {
                self.nav_select(self.camp_camera());
            }
            self.release_trail_input();
            return Ok(json!({"ok":true,"departure":true}));
        }
        if show_access {
            return Ok(json!({"ok":true,"access":true}));
        }
        if show_gesture {
            return Ok(json!({"ok":true,"gesture":true}));
        }
        if starter {
            return Ok(json!({"ok":true,"starter":true}));
        }
        Ok(sight.unwrap_or_else(|| json!({"ok":true})))
    }
}
