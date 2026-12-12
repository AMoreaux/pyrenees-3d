//! US-36 « Ravitaillement aux refuges » in the run's step.
//!
//! **By hand.** Each step updates the proximity (30 m in, 40 m out) at the
//! runner; entering the radius of a guarded refuge that is closed records
//! « Refuge fermé », of an unverified one « Ouverture non vérifiée ». The
//! viewer reads [`Sortie::refuge_view`] for the card and calls
//! [`Sortie::refuge_water`], [`Sortie::refuge_supply`],
//! [`Sortie::refuge_ignore`] and [`Sortie::refuge_interrupt`] (a direction
//! key). Once used or ignored, the passage is handled until the runner
//! leaves beyond 40 m; a run started inside a radius (« Départ depuis un
//! refuge ») offers nothing until it leaves.
//!
//! **Autoplay and ghost (D36-7, D36-8).** The passages of the route profile
//! (D32-16) are played at their nearest metre (no detour), their state
//! evaluated at the simulated second of the step: open → a full refill if
//! the water left is under 75 % of the capacity, and the resupply when the
//! Sac plans « au refuge » articles for this refuge or « premier refuge
//! gardé ouvert » (« Me demander »: an alert instead); unverified → the
//! alert « Refuge : ouverture non vérifiée · se ravitailler ? » (the ghost:
//! default resolution, nothing taken, listed); closed with purchases
//! planned there → « Refuge fermé · achats prévus impossibles ». One stop per
//! passage. The ghost works on its own copy: the Sac is never consumed.

use super::{AlertKind, Event, EventKind, Gestion, Sortie, StepOut};
use crate::physio::sac::StockItem;
use crate::ravitaillement::arret::RefugeStop;
use crate::ravitaillement::au_refuge::{AuRefuge, Mode};
use crate::ravitaillement::proximite::{Change, Proximity, RefugeSite};
use crate::ravitaillement::saisons::Etat;
use crate::ravitaillement::{ERR_BUSY, ERR_CLOSED, ERR_FAR, ERR_FULL, ERR_NOTHING};

/// The refuges of a run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RefugeRun {
    /// The US-20 extract in local metres (set by the viewer and the ghost).
    pub sites: Vec<RefugeSite>,
    /// The Sac's « au refuge » articles (a snapshot) and those taken.
    pub articles: Vec<AuRefuge>,
    pub taken: Vec<bool>,
    /// By hand: the radius the runner is in.
    pub near: Proximity,
    /// Route passages already played.
    pub done: usize,
    /// Guarded refuges passed while usable, and those used (names).
    pub passed: Vec<String>,
    pub used: Vec<String>,
    /// Articles reserved by the stop in progress.
    reserved: Vec<usize>,
}

/// The refuge the runner is near, for the card.
#[derive(Clone, Debug, PartialEq)]
pub struct RefugeNear {
    pub site: usize,
    pub dist_m: f64,
    pub etat: Etat,
    /// The proposal was used or ignored in this passage (or it is the
    /// departure).
    pub handled: bool,
    pub departure: bool,
}

impl RefugeRun {
    /// Indices of the articles planned at `site` and not taken: those
    /// naming it, and the « premier refuge gardé ouvert » ones.
    pub fn planned_for(&self, site: &RefugeSite) -> Vec<usize> {
        self.articles
            .iter()
            .enumerate()
            .filter(|(i, a)| {
                !self.taken.get(*i).copied().unwrap_or(false)
                    && (a.for_refuge(&site.id) || a.premier())
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Articles planned at `site` by name (« achats prévus »).
    fn named_for(&self, site: &RefugeSite) -> bool {
        self.articles
            .iter()
            .enumerate()
            .any(|(i, a)| !self.taken.get(i).copied().unwrap_or(false) && a.for_refuge(&site.id))
    }

    fn note_passed(&mut self, name: &str) {
        if !self.passed.iter().any(|n| n == name) {
            self.passed.push(name.to_string());
        }
    }

    fn note_used(&mut self, name: &str) {
        if !self.used.iter().any(|n| n == name) {
            self.used.push(name.to_string());
        }
    }
}

impl Sortie {
    /// The refuges of the area and the Sac's « au refuge » articles (a
    /// copy: the run never changes the Sac).
    pub fn set_refuges(&mut self, sites: Vec<RefugeSite>, articles: Vec<AuRefuge>) {
        let n = articles.len();
        self.refuges.sites = sites;
        self.refuges.articles = articles;
        self.refuges.taken = vec![false; n];
        // Known only after the first step: the departure still counts.
        if let Some(o) = self.origin.filter(|_| self.clock_s <= 1) {
            self.refuge_start_at([o.x, o.y]);
        }
    }

    /// The Sac's articles changed before anything was taken.
    pub fn follow_au_refuge(&mut self, articles: Vec<AuRefuge>) {
        if !self.refuges.taken.iter().any(|t| *t) {
            self.refuges.taken = vec![false; articles.len()];
            self.refuges.articles = articles;
        }
    }

    /// Start of the run at `pos`: inside a radius, the departure.
    pub(super) fn refuge_start_at(&mut self, pos: [f64; 2]) {
        let p = &self.params.refuges;
        let sites = std::mem::take(&mut self.refuges.sites);
        self.refuges.near.start_at(p, &sites, pos);
        self.refuges.sites = sites;
    }

    /// Each step: the proximity at the runner. By hand, entering the
    /// radius of a guarded refuge records its closed or unverified state;
    /// under the autoplay the passage is the route's (handled).
    pub(super) fn refuge_proximity(&mut self, pos: [f64; 2], on_route: bool) {
        if self.refuges.sites.is_empty() {
            return;
        }
        let p = &self.params.refuges;
        let sites = std::mem::take(&mut self.refuges.sites);
        let change = self.refuges.near.update(p, &sites, pos);
        self.refuges.sites = sites;
        let Some(Change::Entered(i)) = change else {
            return;
        };
        if on_route {
            self.refuges.near.handled = true;
            return;
        }
        let site = self.refuges.sites[i].clone();
        if !site.guarded() {
            return;
        }
        match site.etat(self.scene_unix_s()) {
            Etat::Ferme { .. } | Etat::HorsHoraires { .. } => {
                let pill = site.etat(self.scene_unix_s()).pill(site.kind);
                self.push(EventKind::RefugeClosed {
                    refuge: site.name.clone(),
                    pill,
                });
            }
            Etat::NonVerifie => {
                self.refuges.note_passed(&site.name);
                self.push(EventKind::RefugeUnverified {
                    refuge: site.name.clone(),
                });
            }
            Etat::Ouvert { .. } => self.refuges.note_passed(&site.name),
            Etat::NonGarde => {}
        }
    }

    /// The refuge the runner is in the radius of (by hand), its state now.
    pub fn refuge_view(&self) -> Option<RefugeNear> {
        let near = &self.refuges.near;
        let i = near.current?;
        let site = self.refuges.sites.get(i)?;
        Some(RefugeNear {
            site: i,
            dist_m: near.dist_m,
            etat: site.etat(self.scene_unix_s()),
            handled: near.handled,
            departure: near.departure,
        })
    }

    /// The refuge in reach for a manual action: `(site, usable state)`.
    fn refuge_in_reach(&self) -> Result<usize, &'static str> {
        let v = self.refuge_view().ok_or(ERR_FAR)?;
        if v.handled {
            return Err(ERR_FAR);
        }
        let site = &self.refuges.sites[v.site];
        if !site.guarded() || !v.etat.usable() {
            return Err(ERR_CLOSED);
        }
        Ok(v.site)
    }

    /// « Remplir l'eau » (the card, by hand): 2 min + 20 s per container.
    pub fn refuge_water(&mut self) -> Result<f64, &'static str> {
        let site = self.refuge_in_reach()?;
        let units = self.units_to_fill();
        if units == 0 {
            return Err(ERR_FULL);
        }
        let s = self.refuge_stop(site, units, Vec::new(), false)?;
        self.refuges.near.handled = true;
        Ok(s)
    }

    /// « Eau et ravitaillement » (the card, by hand): + 8 min, the
    /// articles planned here taken at the end.
    pub fn refuge_supply(&mut self) -> Result<f64, &'static str> {
        let site = self.refuge_in_reach()?;
        let planned = self.refuges.planned_for(&self.refuges.sites[site]);
        if planned.is_empty() {
            return Err(ERR_NOTHING);
        }
        let units = self.units_to_fill();
        let s = self.refuge_stop(site, units, planned, false)?;
        self.refuges.near.handled = true;
        Ok(s)
    }

    /// « Ignorer » (Échap): nothing until the runner leaves the radius.
    pub fn refuge_ignore(&mut self) {
        if self.refuges.near.current.is_some() {
            self.refuges.near.handled = true;
        }
    }

    fn units_to_fill(&self) -> usize {
        self.rt.hydration.as_ref().map_or(0, |h| h.units_to_fill())
    }

    /// Water left under 75 % of the capacity (D36-7).
    fn water_low(&self) -> bool {
        let seuil = self.params.refuges.seuil_eau_autoplay;
        self.rt.hydration.as_ref().is_some_and(|h| {
            h.has_containers()
                && h.units_to_fill() > 0
                && h.water_left_l() < seuil * h.capacity_l() - 1e-9
        })
    }

    /// Starts a stop: `units` containers, the articles `planned` (indices).
    fn refuge_stop(
        &mut self,
        site: usize,
        units: usize,
        planned: Vec<usize>,
        auto: bool,
    ) -> Result<f64, &'static str> {
        if self.rt.paused {
            return Err(crate::physio::hydratation::ERR_PAUSED);
        }
        if self.rt.standing_still() {
            return Err(ERR_BUSY);
        }
        let articles: Vec<AuRefuge> = planned
            .iter()
            .filter_map(|i| self.refuges.articles.get(*i).cloned())
            .collect();
        for i in &planned {
            if let Some(t) = self.refuges.taken.get_mut(*i) {
                // Reserved now; released if the stop is interrupted.
                *t = true;
            }
        }
        let name = self.refuges.sites[site].name.clone();
        let stop = RefugeStop::new(
            self.params,
            (site, &name),
            self.clock_s,
            units as u32,
            articles,
            auto,
        );
        let total = stop.total_s();
        self.refuges.reserved = planned;
        self.rt.refuge = Some(stop);
        self.refuges.note_passed(&name);
        Ok(total)
    }

    /// A direction key: the stop ends now; the water poured is kept, the
    /// purchases are not made.
    pub fn refuge_interrupt(&mut self) -> bool {
        if self.rt.refuge.is_none() {
            return false;
        }
        self.refuge_finish(true, None);
        true
    }

    /// After the step's physiology: a stop whose time is over ends.
    pub(super) fn refuge_after_step(&mut self, out: &mut StepOut) {
        if self.rt.refuge.as_ref().is_some_and(RefugeStop::done) {
            self.refuge_finish(false, Some(out));
        }
    }

    fn refuge_finish(&mut self, interrupted: bool, out: Option<&mut StepOut>) {
        let Some(stop) = self.rt.refuge.take() else {
            return;
        };
        let reserved = std::mem::take(&mut self.refuges.reserved);
        let mut acts = Vec::new();
        if stop.filled > 0 {
            let stand = if interrupted {
                stop.elapsed_s.min(stop.water_part_s())
            } else {
                stop.water_part_s()
            };
            acts.push(EventKind::RefugeWater {
                refuge: stop.name.clone(),
                units: stop.filled,
                stand_s: stand,
                auto: stop.auto,
            });
        }
        if interrupted {
            for i in reserved {
                if let Some(t) = self.refuges.taken.get_mut(i) {
                    *t = false;
                }
            }
        } else if !stop.articles.is_empty() {
            let a = &self.params.alimentation;
            let mut g = 0.0;
            let mut carried_g = 0.0;
            for art in &stop.articles {
                g += art.carbs_g();
                self.rt.fuel.stock.push(StockItem {
                    nom: art.nom.clone(),
                    glucides_g: art.glucides_g_par_portion,
                    kind: art.kind,
                    masse_g: art.masse_g_par_portion,
                    packed: art.quantite,
                    left: art.quantite,
                });
                let k = self.rt.fuel.stock.len() - 1;
                match art.mode {
                    Mode::SurPlace => {
                        for _ in 0..art.quantite {
                            let _ = self.rt.fuel.eat(a, k);
                        }
                    }
                    Mode::Emporte => carried_g += art.mass_g(),
                }
            }
            acts.push(EventKind::RefugeSupply {
                refuge: stop.name.clone(),
                g,
                carried_g,
                articles: stop.articles.len() as u32,
                stand_s: stop.supply_s,
                auto: stop.auto,
            });
        }
        if !acts.is_empty() {
            self.refuges.note_used(&stop.name);
        }
        // Stamped at the start of the stop, in time order.
        for kind in acts.iter().rev() {
            let at = self
                .events
                .iter()
                .rposition(|e| e.t_s <= stop.start_t)
                .map_or(0, |k| k + 1);
            self.events.insert(
                at,
                Event {
                    t_s: stop.start_t,
                    kind: kind.clone(),
                },
            );
        }
        if let Some(out) = out {
            out.actions.extend(acts);
        }
    }

    /// The autoplay's passages reached this step (route only), before the
    /// arrival: a stop, an alert or nothing (module doc). A passage met
    /// while another stop is under way waits for it.
    pub(super) fn refuge_route(&mut self, out: &mut StepOut) {
        loop {
            let Some(route) = self.route.as_ref() else {
                return;
            };
            let Some(ps) = route.refuges.get(self.refuges.done).cloned() else {
                return;
            };
            if ps.d > self.cursor_d + 1e-9 {
                return;
            }
            if self.rt.standing_still() && !ps.departure {
                return;
            }
            let at = self.refuges.done;
            self.refuges.done += 1;
            let Some(site) = self
                .refuges
                .sites
                .iter()
                .position(|s| s.id == ps.id)
                .map(|i| (i, self.refuges.sites[i].clone()))
            else {
                continue;
            };
            let (i, site) = site;
            if ps.departure || !site.guarded() {
                continue;
            }
            let etat = site.etat(self.scene_unix_s());
            let planned = self.refuges.planned_for(&site);
            let water = self.water_low();
            match etat {
                Etat::Ouvert { .. } => {
                    self.refuges.note_passed(&site.name);
                    if !water && planned.is_empty() {
                        continue;
                    }
                    if self.setup.gestion == Gestion::Ask && !self.setup.ghost {
                        self.alert(AlertKind::AskRefuge { at }, out);
                    } else {
                        let units = self.units_to_fill();
                        let _ = self.refuge_stop(i, units, planned, true);
                    }
                }
                Etat::NonVerifie => {
                    self.refuges.note_passed(&site.name);
                    self.push(EventKind::RefugeUnverified {
                        refuge: site.name.clone(),
                    });
                    if water || !planned.is_empty() {
                        self.alert(AlertKind::RefugeUnverified { at }, out);
                    }
                }
                Etat::Ferme { .. } | Etat::HorsHoraires { .. } => {
                    self.push(EventKind::RefugeClosed {
                        refuge: site.name.clone(),
                        pill: etat.pill(site.kind),
                    });
                    if self.refuges.named_for(&site) {
                        self.alert(AlertKind::RefugeClosed { at }, out);
                    }
                }
                Etat::NonGarde => {}
            }
        }
    }

    /// The action of a refuge alert (« Se ravitailler » applied).
    pub(super) fn refuge_apply(&mut self, at: usize) {
        let Some(ps) = self.route.as_ref().and_then(|r| r.refuges.get(at)).cloned() else {
            return;
        };
        let Some(i) = self.refuges.sites.iter().position(|s| s.id == ps.id) else {
            return;
        };
        let planned = self.refuges.planned_for(&self.refuges.sites[i]);
        let units = self.units_to_fill();
        if units == 0 && planned.is_empty() {
            return;
        }
        let _ = self.refuge_stop(i, units, planned, false);
    }

    /// The name of the refuge of route passage `at`.
    pub fn refuge_name(&self, at: usize) -> String {
        self.route
            .as_ref()
            .and_then(|r| r.refuges.get(at))
            .map_or_else(|| "Refuge".to_string(), |p| p.name.clone())
    }

    /// Guarded refuges passed while usable and not used (« à proximité,
    /// non utilisés »).
    pub fn unused_refuges(&self) -> Vec<String> {
        self.refuges
            .passed
            .iter()
            .filter(|n| !self.refuges.used.contains(n))
            .cloned()
            .collect()
    }
}
