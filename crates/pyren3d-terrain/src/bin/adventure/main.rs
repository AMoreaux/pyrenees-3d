//! Authoritative Aventure. Commands from the viewer are targets, never
//! coordinates to assign, metrics, rewards, a seed, or a proposed result.
//! Only the authenticated host supplies the saved state and wall clock.
mod step;
mod version;
mod world;
use pyren3d_terrain::{
    aventure::{self, pack::Pack, Checkpoint, Journey},
    aventure_atlas::{
        distance,
        records::{self, Reading},
        Atlas, Book,
    },
    physio::{
        materiel::{step_allowed, Ground, Winter},
        model::{Conditions, Modifiers, Surface},
        params::Params,
    },
    ravitaillement::saisons::Etat,
    sortie::sim::{ManualInput, Phase, SimWeather, Sortie},
    weather::{self, Source},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, BufRead};
use version::{Simulation, PROTOCOL};
use world::World;

type Point = [f64; 2];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    protocol: u16,
    trip: String,
    now: i64,
    weather: Option<String>,
    previous: Option<String>,
    // Both come only from the private, locked transfer and summit ledgers.
    inventory: Option<Pack>,
    award: Option<Value>,
    team: u8,
    roster: String,
    line: Option<String>,
    inputs: Vec<Input>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, untagged)]
enum Input {
    Walk { aim: Point, effort: u8, boost: bool },
    Rest { rest: f64 },
    Action { action: Value },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    #[serde(default, deserialize_with = "Simulation::present")]
    simulation: Option<Simulation>,
    trip: String,
    at: Point,
    book: Book,
    journey: Journey,
    pack: Pack,
    snapshot: Checkpoint,
    roster: String,
    // Any membership change invalidates existing legs, even a swap
    // between climbers that temporarily leaves the headcount unchanged.
    changed_at: i64,
    departure: i64,
    slope: pyren3d_terrain::trail_mode::speed::SlopeSmoother,
}

fn conditions(raw: Option<&str>, now: i64) -> SimWeather {
    raw.and_then(|s| weather::openmeteo::parse(s, 12).ok())
        .filter(|r| (r.now.time_s - now / 1000).abs() <= 7200)
        .map_or(SimWeather::None, |r| SimWeather::Fixed {
            values: r.now,
            source: Source::Live {
                fetched_at_ms: now as f64,
                age_s: 0.,
            },
        })
}

fn simulate(w: &World, b: Batch) -> Result<Value, String> {
    if b.protocol != PROTOCOL {
        return Err("Version du protocole Aventure incompatible.".into());
    }
    if b.inputs.len() > 96 || !(1..=4).contains(&b.team) || b.now <= 0 {
        return Err("Envoi invalide.".into());
    }
    let weather = conditions(b.weather.as_deref(), b.now);
    let at_s = b.now as f64 / 1000.;
    let (mut s, mut run) = if let Some(previous) = b.previous {
        let mut s: State = serde_json::from_str(&previous).map_err(|_| "Reprise impossible.")?;
        w.simulation.check(s.simulation.as_ref())?;
        s.simulation.get_or_insert_with(|| w.simulation.clone());
        let mut run = aventure::restore(s.snapshot.clone(), at_s, weather.clone())
            .ok_or("État vérifié expiré.")?;
        if let Some(inventory) = b.inventory {
            s.pack = inventory;
        }
        s.pack.attach(&mut run)?;
        // Also upgrade a question opened before verified episode IDs existed.
        s.journey.bind_incident(&s.trip, &s.pack);
        if let Some(award) = b.award {
            s.accept_party(w, &run, &award)?;
        }
        (s, run)
    } else {
        let at = match b.line.as_deref() {
            Some(records::PARKING) => w.parking,
            Some(records::TRAILHEAD) => records::TRAILHEAD_POS,
            _ => return Err("Rejoins un départ de La Besurta.".into()),
        };
        let run = aventure::start([at[0], at[1], w.z(at)?], at_s, weather.clone());
        (
            State {
                simulation: Some(w.simulation.clone()),
                trip: b.trip.clone(),
                at,
                book: Book::default(),
                journey: Journey::default(),
                pack: Pack::default(),
                snapshot: aventure::save(&run, &Default::default()),
                roster: b.roster.clone(),
                changed_at: 0,
                departure: 0,
                slope: Default::default(),
            },
            run,
        )
    };
    if s.roster != b.roster {
        s.changed_at = if run.rt.session.distance_m > 0. {
            b.now
        } else {
            0
        };
        s.roster = b.roster;
    }
    let mut time = b.now as f64;
    let cost = |c: &Input| match c {
        Input::Walk { .. } => 1000. / aventure::SPEED,
        Input::Rest { rest } => rest * 1000.,
        _ => 0.,
    };
    // Validate the entire time budget even when an incident defers a rest.
    if b.inputs.iter().any(|input| cost(input) < 0.) {
        return Err("Durée invalide.".into());
    }
    let duration = b.inputs.iter().map(cost).sum::<f64>();
    if !duration.is_finite() || !(0. ..=15000.).contains(&duration) {
        return Err("Durée invalide.".into());
    }
    time -= duration;
    let mut proofs = Vec::new();
    let mut positions = Vec::new();
    let mut consumed = 0;
    let mut orders = b.inputs.into_iter();
    for input in orders.by_ref() {
        // Never answer on behalf of the player. A newly opened question
        // must be committed before any answer or subsequent movement.
        if s.journey.waiting()
            && !matches!(&input, Input::Action { action } if action["op"] == "decide")
        {
            return Err("Choisis comment réagir à l’imprévu.".into());
        }
        consumed += 1;
        time += cost(&input);
        let now = time / 1000.;
        let ms = time.round() as i64;
        aventure::refresh(&mut run, now, weather.clone());
        s.journey
            .prepare(&mut run, s.pack.light(), usize::from(b.team));
        match input {
            Input::Walk { aim, effort, boost } => {
                s.walk(w, &mut run, aim, effort, boost)?;
                if s.departure == 0 && run.rt.session.distance_m > 0. {
                    s.departure = (time - 1000. / aventure::SPEED).round() as i64;
                }
                s.observe(w, &run, now, b.team);
            }
            Input::Rest { rest } => {
                if !rest.is_finite()
                    || !(0. ..=15.).contains(&rest)
                    || !s.journey.resting()
                    || rest
                        > s.journey.rest_info()["remaining"]
                            .as_f64()
                            .unwrap_or_default()
                            + 1e-5
                {
                    return Err("Repos invalide.".into());
                }
                let totals = (run.rt.session.distance_m, run.rt.session.ascent_m);
                let sleep = s.journey.rest_info()["kind"] == "sleep";
                let completed = s.journey.rest_frame(&mut run, rest);
                s.book.records.rest(s.journey.rest_ticks());
                for _ in 0..s.journey.rest_ticks() {
                    s.pack.tick(&mut run);
                }
                if completed && sleep {
                    s.book.close(
                        false,
                        now as u64,
                        s.book.shelter.clone(),
                        totals.0,
                        totals.1,
                    );
                    s.trip = b.trip.clone();
                    s.pack.attach(&mut run)?;
                    s.departure = 0;
                    s.changed_at = 0;
                    s.slope.reset();
                }
            }
            Input::Action { action } => s.action(w, &mut run, &action)?,
        }
        if run.phase == Phase::Ended {
            return Err("Secours nécessaire.".into());
        }
        if b.team > 1 {
            positions.push(json!([ms, s.at[0], s.at[1]]));
        }
        s.drain(w, ms, b.team, &mut proofs);
        if s.journey.waiting() {
            s.journey.bind_incident(&s.trip, &s.pack);
            break;
        }
    }
    let deferred_ms = orders.map(|input| cost(&input)).sum::<f64>();
    s.snapshot = aventure::save(&run, &Default::default());
    let saved = serde_json::to_string(&s).map_err(|_| "État illisible.")?;
    Ok(
        json!({"protocol":PROTOCOL,"saved":saved,"inventory":s.pack,"positions":positions,"proofs":proofs,"duration":duration,
        "deferredMs":deferred_ms,"display":{"consumed":consumed,"position":s.at,"seconds":run.clock_s,"distance":run.rt.session.distance_m,
            "team":b.team,"drops":s.journey.drops,"rest":s.journey.rest_info(),
            "at":s.book.shelter,"incident":s.journey.incident(),
            "equipment":{"harness":s.pack.harness_on(),
                "rope":u8::from(s.pack.has_rope())},"live":run.wx_now().is_some()}}),
    )
}

impl State {
    fn drain(&mut self, w: &World, ms: i64, team: u8, proofs: &mut Vec<Value>) {
        let rows = self.book.records.take_results();
        for r in rows.as_array().into_iter().flatten() {
            let c = &r["conditions"];
            let Some(mut first) = r["at"].as_i64().map(|t| t * 1000) else {
                continue;
            };
            if (first - self.departure).abs() < 1000 {
                first = self.departure;
            }
            if c["changed"] != false
                || c["team"] != team
                || first < self.changed_at
                || (team > 1 && r["kind"] != "summit")
            {
                continue;
            }
            let mut checks = vec![r["from"].clone()];
            checks.extend(r["via"].as_array().into_iter().flatten().cloned());
            checks.push(r["to"].clone());
            let visited = w
                .atlas
                .sites
                .iter()
                .filter(|p| self.journey.visited(&p.id))
                .count();
            proofs.push(
                json!({"rules":w.simulation.rules,"terrain":w.simulation.terrain,"start":"replayed-v1",
                "catalogue":w.simulation.catalogue,
                "members":team,"weather":if c["partial"]==true {"partial"} else {"massif"},
                "checks":checks,"ticks":r["seconds"],"visited":visited,"result":r,
                "firstDepartureMs":first,"lastArrivalMs":ms}),
            );
        }
    }

    fn accept_party(&mut self, w: &World, run: &Sortie, award: &Value) -> Result<(), String> {
        let mut party = aventure::Party::default();
        party.update(award);
        let id = party.approved().ok_or("Reçu de cordée incomplet.")?;
        let site = w.atlas.get(id).ok_or("Sommet non reconnu.")?;
        if self.journey.approve_arrival(run, &party, id) {
            if party.required(id) {
                self.journey.visit(
                    run,
                    id,
                    &site.name,
                    site.family,
                    site.altitude.unwrap_or(0.),
                    site.iconic,
                    false,
                );
            }
            self.journey.collective(run, id, party.partners());
        }
        Ok(())
    }

    fn action(&mut self, w: &World, run: &mut Sortie, a: &Value) -> Result<(), String> {
        let op = a["op"].as_str().ok_or("Action invalide.")?;
        let hut = self
            .book
            .shelter
            .as_ref()
            .and_then(|id| w.atlas.get(id))
            .filter(|h| {
                h.guarded() && distance(h.xy, self.at) <= Params::v1().refuges.hysteresis_m
            });
        let hot = hut
            .and_then(|s| s.hut.as_ref())
            .is_some_and(|h| matches!(h.etat(run.scene_unix_s()), Etat::Ouvert { .. }));
        if self.journey.resting()
            || (op != "decide" && (self.journey.waiting() || self.pack.busy_s() > 0))
        {
            return Err("Action en cours.".into());
        }
        match op {
            "pin" => {
                let id = a["id"].as_str().ok_or("Objectif manquant.")?;
                if !matches!(id, "" | "isard" | "dplus1500") && w.atlas.get(id).is_none() {
                    return Err("Objectif inconnu.".into());
                }
                self.journey.pin(id);
            }
            "decide" => self.journey.decide(
                run,
                &mut self.pack,
                a["choice"].as_str().ok_or("Choix manquant.")?,
            )?,
            "sleep" | "nap" => self.journey.begin_rest(op, hut.is_some())?,
            "fill" if hut.is_none() => {
                let source = w.water(self.at).ok_or("Rejoins un point d’eau.")?;
                self.pack.fill_at_source(run, !source.potable)?;
            }
            "buy" | "move" | "save" | "load" | "light" | "battery" | "eat" | "drink" | "fill" => {
                self.pack.apply(
                    run,
                    &mut self.journey.drops,
                    hut.map(|h| h.id.as_str()),
                    hot,
                    a,
                )?
            }
            _ => return Err("Commande non reconnue.".into()),
        }
        Ok(())
    }
}

fn main() -> Result<(), String> {
    let w = World::load(std::path::Path::new("data/tiles/maladeta"))?;
    // Only the worker transport is framed. Count every line, including
    // invalid orders, so a delayed reply cannot satisfy a later request.
    let worker = std::env::args().nth(1).as_deref() == Some("--worker");
    for (index, line) in io::stdin().lock().lines().map_while(Result::ok).enumerate() {
        let response = serde_json::from_str(&line)
            .map_err(|_| "Commande illisible.".to_owned())
            .and_then(|batch| simulate(&w, batch))
            .unwrap_or_else(|e| json!({"protocol":PROTOCOL,"error":e}));
        if worker {
            println!(r#"{{"sequence":{},"reply":{response}}}"#, index + 1);
        } else {
            println!("{response}");
        }
    }
    Ok(())
}
