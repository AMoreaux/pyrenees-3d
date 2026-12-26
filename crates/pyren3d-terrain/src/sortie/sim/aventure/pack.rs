//! Personal equipment for Aventure only. The inventory owns articles, their
//! positions, water and batteries. The simulator owns digestion, hydration,
//! effort and exposure. A loadout is a request, never a copy of the stock.
use super::Sortie;
use crate::physio::{materiel::Gesture, sac::CarbKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

mod camp;
pub use camp::CampView;
mod catalog;
mod climbing;
pub use climbing::{KitCheck, Technique};
mod consumables;
pub use consumables::{CampBudget, CampLight, CampMeals, CampOptions, CampUsage, Meal};
mod cooking;
mod lantern;
pub(super) mod night;
mod planning;
pub use planning::{CampPlan, CampSurvey};
mod proposal;
mod route;
pub use route::RouteGear;
mod scenery;
mod simulation;
pub use scenery::CampFootprint;
mod site;
pub use site::{shelter_size, CampGround, CAMP_DISTANCE};
mod hands;
pub use hands::HandContext;
mod storage;
pub use storage::{StorageAction, StorageGesture};
#[cfg(test)]
mod tests;
mod view;
mod volume;
pub use view::PackView;

use catalog::{product, shelter, Carrier, Product};

type Result<T> = std::result::Result<T, &'static str>;
const HUT: &str = "Rejoins un refuge gardé pour cette action.";
const UNKNOWN: &str = "Référence indisponible.";
const INVALID: &str = "Inventaire incompatible avec cette partie.";
const BUSY: &str = "Termine l’action en cours.";
const NOT_CARRIED: &str = "Cet article n’est pas emporté.";
const MISSING: &str = "Il manque des objets pour ce kit.";
const FULL: &str = "Sac trop plein. Dépose un article dans le coffre ou garde-le sur toi.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Slot {
    #[default]
    Reserve,
    Bag,
    Hand,
    Strap,
    Worn,
    Pocket,
    Hose,
    Jacket,
    FlaskRight,
    Waist,
    SideLeft,
    SideRight,
    Rear,
    CoatLeft,
    CoatRight,
    ShortLeft,
    ShortRight,
    ShortBack,
}

impl Slot {
    fn name(self) -> &'static str {
        match self {
            Self::Reserve => "reserve",
            Self::Bag => "bag",
            Self::Hand => "hand",
            Self::Strap => "strap",
            Self::Worn => "worn",
            Self::Pocket => "pocket",
            Self::Hose => "hose",
            Self::Jacket => "jacket",
            Self::FlaskRight => "flaskright",
            Self::Waist => "waist",
            Self::SideLeft => "sideleft",
            Self::SideRight => "sideright",
            Self::Rear => "rear",
            Self::CoatLeft => "coatleft",
            Self::CoatRight => "coatright",
            Self::ShortLeft => "shortleft",
            Self::ShortRight => "shortright",
            Self::ShortBack => "shortback",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Holding {
    total: u32,
    carried: u32,
    slot: Slot,
    // carried includes every portion. The primary slot holds the remainder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extra: Vec<(Slot, u32)>,
    water_ml: u32,
    #[serde(default)]
    untreated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending_tablet: bool,
    // Integer seconds at the eco setting. The profile determines the drain per mode.
    charge: u32,
    // Gas grams, ignitions, or seconds of lantern use. Legacy lamps were
    // never usable, so an absent counter correctly means a full charge.
    #[serde(default, skip_serializing_if = "is_zero")]
    spent: u32,
}

// Game balance per untreated sip. Interpolate probabilities, not denominators.
fn water_causes_nausea(roll: u32, altitude_m: f64) -> bool {
    let fraction = ((altitude_m - 1000.) / 2000.).clamp(0., 1.);
    let risk = 0.05 - 0.03 * fraction;
    f64::from(roll) < risk * (f64::from(u32::MAX) + 1.)
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

// Preserve the two-element representation of unsplit kits and pending gestures.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
struct Placement(
    Slot,
    u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] Vec<(Slot, u32)>,
);
type Layout = BTreeMap<String, Placement>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Pack {
    stock: BTreeMap<String, Holding>,
    configs: BTreeMap<String, Layout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grip: Option<[String; 2]>,
    light: u8,
    busy: u32,
    target: Option<Layout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    access: Option<storage::Access>,
    dissolved_g: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mix_bottle: Option<String>,
    #[serde(default)]
    tablets: u32,
    #[serde(default)]
    exposures: u32,
    // These receipts are written by the party transaction. Keep them when
    // changing loadouts so a stale device cannot overwrite a completed gift.
    #[serde(default)]
    transfer_seq: u64,
    #[serde(default)]
    loan: Option<Loan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    camp: Option<camp::Camp>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Loan {
    Lent,
    Borrowed,
}

#[derive(Default)]
struct Load {
    carrier: Carrier,
    used: u32,
    pockets: u32,
    hands: u32,
    water: u32,
    grams: u32,
}

fn selected(cmd: &Value) -> Result<Slot> {
    serde_json::from_value(cmd["slot"].clone()).map_err(|_| "Choisis un emplacement.")
}

impl Pack {
    /// Cancel unfinished actions and discard drinks, including dissolved doses.
    /// The new simulation rebuilds its food stock from unconsumed portions.
    pub(super) fn after_death(&mut self, fresh: &mut Sortie) -> Result<()> {
        self.clear_camp();
        self.busy = 0;
        self.target = None;
        self.access = None;
        self.dissolved_g = 0;
        self.mix_bottle = None;
        for item in self.stock.values_mut() {
            item.water_ml = 0;
            item.untreated = false;
            item.pending_tablet = false;
        }
        self.attach(fresh)
    }

    /// Resolve a visible public article without exposing a private inventory.
    pub fn public_model(id: &str) -> Option<(&'static str, &'static str, u32)> {
        product(id).map(|p| (p.id, p.kind, p.capacity))
    }

    fn carried(&self) -> impl Iterator<Item = (&'static Product, &Holding)> {
        self.stock.iter().filter_map(|(id, h)| {
            if h.carried > 0 {
                Some((product(id)?, h))
            } else {
                None
            }
        })
    }

    pub(super) fn worn(&self, kind: &str) -> Option<&'static Product> {
        self.carried()
            .find(|(p, h)| p.kind == kind && h.slot == Slot::Worn)
            .map(|(p, _)| p)
    }

    /// The public appearance excludes the reserve, bag contents and battery levels.
    pub fn visible(&self) -> Vec<(&'static str, &'static str)> {
        self.carried()
            .filter(|(_, h)| {
                matches!(
                    h.slot,
                    Slot::Worn | Slot::Hand | Slot::Strap | Slot::Pocket | Slot::FlaskRight
                )
            })
            .map(|(p, h)| {
                (
                    p.id,
                    if h.slot == Slot::FlaskRight {
                        "pocket"
                    } else {
                        h.slot.name()
                    },
                )
            })
            .collect()
    }

    /// Real articles visible on the local runner, for rendering without
    /// building a shop preview or reading the player's private contents.
    pub fn appearance(
        &self,
    ) -> impl Iterator<Item = (&'static str, &'static str, &'static str, u32)> + '_ {
        self.carried()
            .filter(|(_, h)| {
                matches!(
                    h.slot,
                    Slot::Worn | Slot::Hand | Slot::Strap | Slot::Pocket | Slot::FlaskRight
                )
            })
            .map(|(p, h)| (p.id, p.kind, h.slot.name(), p.capacity))
    }

    pub fn transfer_seq(&self) -> u64 {
        self.transfer_seq
    }

    pub fn count(&self, id: &str) -> u32 {
        self.stock.get(id).map_or(0, |h| h.carried)
    }

    pub fn gps(&self) -> bool {
        self.worn("gps").is_some()
    }

    pub fn tracks_enabled(&self) -> bool {
        self.gps() || self.worn("watch").is_some()
    }

    pub fn charts(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.carried()
            .filter(|(p, _)| p.kind == "chart")
            .filter_map(|(p, _)| p.only())
    }

    pub fn harness_on(&self) -> bool {
        self.worn("harness").is_some()
    }

    pub fn has_rope(&self) -> bool {
        self.carried().any(|(p, _)| p.kind == "rope")
    }

    pub fn paraglider_ready(&self) -> Result<()> {
        if self.busy_s() != 0 {
            return Err(BUSY);
        }
        if self.count("parapente-montagne") == 0 {
            return Err(
                "Emporte le parapente de montagne du coffre après le succès « Premier sommet ».",
            );
        }
        if self.worn("helmet").is_none() {
            return Err("Porte le casque de montagne débloqué au premier col.");
        }
        if self.hands() != [None, None] {
            return Err("Libère tes deux mains pour gonfler la voile.");
        }
        Ok(())
    }

    pub fn zoom(&self) -> u8 {
        self.worn("binoculars").map_or(0, |p| p.zoom)
    }

    pub fn lamp_charge(&self) -> Option<u32> {
        let lamp = self.worn("lamp")?;
        let charge = self.stock.get(lamp.id)?.charge;
        Some((100 * charge).div_ceil(lamp.charge()))
    }

    pub fn light(&self) -> u8 {
        self.light
    }

    pub fn busy_s(&self) -> u32 {
        self.busy.max(self.cooking_s())
    }

    /// Derive the gesture from the pending layout, including after a reload.
    pub fn busy_label(&self, run: &Sortie) -> Option<&'static str> {
        if self.cooking_s() > 0 {
            return Some("Cuisson");
        }
        if self.busy == 0 {
            return None;
        }
        if let Some(access) = &self.access {
            if let Some(label) =
                access.label(self.busy, self.worn("bag").map_or(0, Product::handling))
            {
                return Some(label);
            }
        }
        let Some(target) = &self.target else {
            return Some(if run.rt.hydration.as_ref().is_some_and(|h| h.filtree) {
                "Filtrage et remplissage"
            } else {
                "Remplissage d’eau"
            });
        };
        for (id, h) in &self.stock {
            let from = h.slot;
            let to = target.get(id).map_or(Slot::Reserve, |entry| entry.0);
            if from == to {
                continue;
            }
            let Some(p) = product(id) else { continue };
            let label = match (p.kind, to) {
                ("poles", Slot::Hand) => "Sortir les bâtons",
                ("poles", _) => "Ranger les bâtons",
                ("axe", Slot::Hand) => "Sortir le piolet",
                ("axe", _) => "Ranger le piolet",
                ("crampons", Slot::Worn) => "Mettre les crampons",
                ("crampons", _) => "Retirer les crampons",
                ("jacket", Slot::Worn) => "Enfiler la veste",
                ("jacket", _) => "Retirer la veste",
                ("top", Slot::Worn) => "Enfiler le haut",
                ("top", _) => "Retirer le haut",
                ("middle", Slot::Worn) => "Enfiler la couche intermédiaire",
                ("middle", _) => "Retirer la couche intermédiaire",
                ("shorts", Slot::Worn) => "Enfiler le short",
                ("shorts", _) => "Retirer le short",
                _ => continue,
            };
            return Some(label);
        }
        Some("Changement de tenue")
    }

    pub fn mass_g(&self) -> u32 {
        self.load().grams
    }

    fn load(&self) -> Load {
        let mut load = Load {
            grams: self.dissolved_g,
            ..Load::default()
        };
        for (p, h) in self.carried() {
            load.grams += h.packed_g(p) + h.water_ml;
            load.water += h.water_ml;
            if !h.extra.is_empty() {
                for (slot, qty) in h.portions() {
                    if slot.owner() == Some("bag") {
                        load.used += p.ml * qty;
                    }
                }
                continue;
            }
            match h.slot {
                Slot::Worn if p.kind == "bag" => load.carrier = p.carrier(),
                Slot::Bag
                | Slot::Hose
                | Slot::Rear
                | Slot::SideLeft
                | Slot::SideRight
                | Slot::Waist => load.used += p.ml * h.carried,
                Slot::Hand => {
                    load.hands += if matches!(p.kind, "poles" | "rope") {
                        2
                    } else {
                        h.carried
                    }
                }
                Slot::Pocket | Slot::FlaskRight => load.pockets += 1,
                _ => {}
            }
        }
        load
    }

    fn check(&self, run: &Sortie) -> Result<()> {
        self.check_inventory(run, false)
    }

    fn check_inventory(&self, run: &Sortie, restoring: bool) -> Result<()> {
        if let Some(loan) = self.loan {
            let rope = self.stock.get("corde-30").ok_or(INVALID)?;
            if matches!(loan, Loan::Lent) != (rope.carried == 0) {
                return Err("Termine le portage collectif avant de déplacer la corde.");
            }
        }
        for (id, h) in &self.stock {
            let p = product(id).ok_or(UNKNOWN)?;
            h.validate_portions(p)?;
            if h.total == 0
                || h.carried > h.total
                || (!p.consumable() && h.total != 1)
                || (h.carried == 0) != (h.slot == Slot::Reserve)
                || h.water_ml > if p.kind == "bottle" { p.capacity } else { 0 }
                || (h.pending_tablet && (p.kind != "bottle" || h.water_ml != 0))
                || !h.valid_spent(p)
                || h.charge > p.charge()
                || h.carried > 50_000
                || !p.slots().contains(&h.slot)
            {
                return Err(INVALID);
            }
        }
        self.check_camp()?;
        if self.light > 3
            || (self.light > 0
                && !self
                    .worn("lamp")
                    .is_some_and(|p| self.stock[p.id].charge > 0))
            || self.dissolved_g > 1000
        {
            return Err(INVALID);
        }
        let load = self.load();
        // Old saves could pair a rope with another item. Let players resume
        // and stow either item, without permitting new overloaded layouts.
        if load.hands > 2 && !(restoring && self.legacy_rope_pair()) {
            return Err("Mains occupées. Range un objet ou accroche les bâtons.");
        }
        self.storage_check()?;
        if load.used > load.carrier.ml {
            return Err(FULL);
        }
        if load.pockets > load.carrier.pockets {
            return Err("Aucune poche à flasque disponible. Utilise une main ou le sac.");
        }
        for (id, &(i, l)) in &run.rt.fuel.drinks {
            if !l.is_finite()
                || l <= 0.
                || !run
                    .rt
                    .fuel
                    .stock
                    .get(i)
                    .is_some_and(|s| s.portion.dilution_l + 1e-9 >= l)
            {
                return Err(INVALID);
            }
            if !self.stock.get(id).is_some_and(|h| {
                h.carried > 0
                    && product(id).is_some_and(|p| {
                        p.kind == "bottle" && f64::from(p.capacity) + 1e-6 >= l * 1000.
                    })
            }) {
                return Err("Termine la boisson préparée avant de déposer ce contenant.");
            }
        }
        if run.rt.fuel.drinks.is_empty()
            && f64::from(load.water) + 1e-6 < run.rt.fuel.mix_left_l() * 1000.
        {
            return Err("Termine la boisson préparée avant de déposer ce contenant.");
        }
        let mut worn = BTreeSet::new();
        let mut straps = BTreeSet::new();
        let mut reservoir = false;
        for (p, h) in self.carried() {
            if h.slot == Slot::Worn && !worn.insert(p.kind) {
                return Err("Emplacement occupé. Range l’article déjà porté.");
            }
            if h.slot == Slot::Strap
                && (!load.carrier.straps.contains(&p.kind) || !straps.insert(p.kind))
            {
                return Err("Fixation incompatible ou occupée. Range cet outil dans le sac.");
            }
            if h.slot == Slot::Hose {
                if reservoir || !load.carrier.reservoir {
                    return Err("Aucun emplacement libre pour une poche à eau.");
                }
                reservoir = true;
            }
        }
        Ok(())
    }

    fn layout(&self) -> Layout {
        self.carried()
            .map(|(p, h)| (p.id.into(), Placement(h.slot, h.carried, h.extra.clone())))
            .collect()
    }

    fn set_layout(&mut self, layout: &Layout) -> Result<()> {
        for (id, entry) in layout {
            let (slot, n) = (entry.0, entry.1);
            if n == 0 || slot == Slot::Reserve || self.stock.get(id).is_none_or(|h| h.total < n) {
                return Err(MISSING);
            }
        }
        let old_lamp = self.worn("lamp").map(|p| p.id);
        for (id, h) in &mut self.stock {
            Placement(h.slot, h.carried, h.extra) = layout.get(id).cloned().unwrap_or_default();
        }
        self.split_legacy_flasks();
        if old_lamp != self.worn("lamp").map(|p| p.id) {
            self.light = 0;
        }
        Ok(())
    }

    fn relocate(&mut self, p: &Product, slot: Slot, hut: bool) -> Result<()> {
        if !p.slots().contains(&slot) {
            return Err("Emplacement incompatible avec cet article.");
        }
        if slot == Slot::Pocket
            && self
                .carried()
                .any(|(other, h)| other.id != p.id && h.slot == Slot::Pocket)
        {
            return Err("Porte-flasque gauche occupé.");
        }
        let h = self.stock.get_mut(p.id).ok_or("Article non possédé.")?;
        if slot == Slot::Reserve || slot == h.slot || h.carried == 0 {
            if !hut {
                return Err(HUT);
            }
            if slot == Slot::Reserve {
                h.take_portion()?;
            } else if h.carried == h.total {
                return Err("Cet article est déjà ici.");
            } else {
                h.carried += 1;
            }
        }
        if p.kind == "lamp" && h.slot == Slot::Worn && slot != Slot::Worn {
            self.light = 0;
        }
        if slot != Slot::Reserve && slot != h.slot {
            h.extra.clear();
        }
        if h.carried == 0 || slot != Slot::Reserve {
            h.slot = slot;
        }
        if matches!(p.kind, "shorts" | "jacket")
            && slot != Slot::Worn
            && self.worn(p.kind).is_none()
        {
            // The final load check rejects the entire move if the bag is full.
            let bag = self.worn("bag").map(Product::zones).unwrap_or_default();
            for held in self.stock.values_mut() {
                if held.extra.is_empty() {
                    if held.slot.owner() == Some(p.kind) {
                        held.slot = Slot::Bag;
                    }
                } else {
                    let slots: Vec<_> = held
                        .portions()
                        .filter(|(slot, _)| slot.owner() == Some(p.kind))
                        .collect();
                    for (from, qty) in slots {
                        held.transfer(from, Slot::Bag, qty, &bag)?;
                    }
                }
            }
        }
        // Swap packs at a hut in a single transaction, checking all existing
        // inside and outside slots against the new pack before committing.
        if p.kind == "bag" && slot == Slot::Worn && hut {
            for (id, h) in &mut self.stock {
                if id != p.id && product(id).is_some_and(|v| v.kind == "bag") {
                    h.slot = Slot::Reserve;
                    h.carried = 0;
                }
            }
        }
        Ok(())
    }

    fn acquire(&mut self, p: &Product) -> Result<()> {
        let h = self.stock.entry(p.id.into()).or_default();
        if !p.consumable() && h.total > 0 {
            return Err("Tu possèdes déjà cet article.");
        }
        h.total = h.total.checked_add(1).ok_or(INVALID)?;
        h.charge = p.charge();
        Ok(())
    }

    pub(super) fn starter_kit(&mut self, run: &mut Sortie) -> Result<bool> {
        let mut next = self.clone();
        let mut granted = false;
        // Equip the belt before stowing the flask and snack. Leave existing
        // choices intact, including equipment deliberately kept in the chest.
        for id in [
            "icebreaker-merino-200-oasis-ls-crew-homme-m",
            "kiprun-run-100-vent-h",
            "short-trail",
            "chaussures-sentier",
            "frontale-compacte",
            "ceinture-trail-2",
            "salomon-soft-flask-500-42",
            "clif-bar-chocolate-chip",
        ] {
            let item = product(id).ok_or(UNKNOWN)?;
            if self
                .stock
                .keys()
                .any(|key| product(key).is_some_and(|p| p.kind == item.kind))
            {
                continue;
            }
            let slot = next.delivery(item, run);
            next.acquire(item)?;
            if slot != Slot::Reserve {
                next.relocate(item, slot, true)?;
                if item.kind == "bottle" {
                    next.stock.get_mut(id).ok_or(INVALID)?.water_ml = item.capacity;
                }
            }
            granted = true;
        }
        if granted {
            next.check(run)?;
            next.install(run);
            *self = next;
        }
        Ok(granted)
    }

    fn delivery(&self, p: &Product, run: &Sortie) -> Slot {
        for &slot in p.slots() {
            if slot == Slot::Reserve {
                break;
            }
            if self.count(p.id) != 0 && self.stock[p.id].slot != slot {
                continue;
            }
            if p.kind == "bag" && self.worn("bag").is_some() {
                continue;
            }
            let mut candidate = self.clone();
            if candidate.acquire(p).is_err() {
                return Slot::Reserve;
            }
            if candidate.relocate(p, slot, true).is_ok() && candidate.check(run).is_ok() {
                return slot;
            }
        }
        Slot::Reserve
    }

    fn remove_one(&mut self, id: &str) {
        let h = self.stock.get_mut(id).expect("carried item");
        h.take_portion().expect("carried item");
        h.total -= 1;
        if h.total == 0 {
            self.stock.remove(id);
        } else if h.carried == 0 {
            h.slot = Slot::Reserve;
        }
    }

    fn lamp(&self) -> Result<&'static Product> {
        self.worn("lamp").ok_or("Équipe une frontale.")
    }

    fn battery(&mut self, id: &str) -> Result<()> {
        let lamp = self.lamp()?;
        let spare = lamp.spare.ok_or(UNKNOWN)?;
        if !id.is_empty() && id != lamp.id && id != spare {
            return Err("Rechange incompatible.");
        }
        if self.count(spare) == 0 {
            return Err("Emporte un rechange compatible.");
        }
        let h = self.stock.get_mut(lamp.id).ok_or(UNKNOWN)?;
        if h.charge == lamp.charge() {
            return Err("La frontale est déjà chargée.");
        }
        h.charge = lamp.charge();
        self.remove_one(spare);
        Ok(())
    }

    fn duration(&self, next: &Self, run: &Sortie) -> u32 {
        let changes = |before: &Self, after: &Self, on: bool| {
            before
                .carried()
                .filter_map(|(p, h)| {
                    if after
                        .stock
                        .get(p.id)
                        .is_some_and(|other| h.slot == other.slot)
                    {
                        return None;
                    }
                    use Gesture::*;
                    let seconds = match (p.kind, h.slot) {
                        ("crampons", Slot::Worn) => {
                            if on { Chausser } else { Dechausser }.duration_s()
                        }
                        ("poles", Slot::Hand) => {
                            if on { SortirBatons } else { RangerBatons }.duration_s()
                        }
                        ("axe", Slot::Hand) => if on {
                            SortirPiolet
                        } else {
                            RangerPiolet { batons: false }
                        }
                        .duration_s(),
                        ("top" | "middle" | "jacket" | "shorts", Slot::Worn) => {
                            run.rt.engine.params.vetements.changement_s
                        }
                        _ => return None,
                    };
                    Some(seconds.ceil() as u32)
                })
                .sum::<u32>()
        };
        changes(self, next, false) + changes(next, self, true) + self.move_access(next)
    }

    pub(super) fn serve_meal(run: &mut Sortie, carbs: u32) {
        run.rt.fuel.eat_grams(
            &run.rt.engine.params.alimentation,
            f64::from(carbs),
            CarbKind::GlucoseFructose,
        );
    }

    pub(super) fn serve_menu(run: &mut Sortie, id: &str) {
        Self::serve_meal(
            run,
            product(id).and_then(|p| p.carbs).expect("catalogue meal"),
        );
    }

    /// `refuge` must come from the viewer's live proximity check, never the
    /// command or the remotely consulted shop. The caller persists the new
    /// balance, pack and simulation checkpoint as one local transaction.
    pub fn perform(
        &mut self,
        run: &mut Sortie,
        journey: &mut super::Journey,
        confirmed: Option<&BTreeSet<String>>,
        refuge: Option<&str>,
        hot_meal: bool,
        cmd: &Value,
    ) -> Result<()> {
        if journey.on_climb() {
            self.hand_check(cmd, journey.hand_context())?;
        }
        if cmd["op"] == "school-kit" {
            shelter(refuge).ok_or(HUT)?;
            if self.busy_s() != 0
                || run.rt.sleep.sleeping()
                || run.rt.paused
                || journey.resting()
                || journey.on_climb()
                || journey.waiting()
            {
                return Err(BUSY);
            }
            journey.school_kit = cmd["reserve"].as_bool().ok_or(INVALID)?;
            return Ok(());
        }
        if cmd["op"] == "buy" && cmd["id"] != "pastille-eau" {
            let item = cmd["id"].as_str().and_then(product).ok_or(UNKNOWN)?;
            if !item.unlocked(journey, confirmed) {
                if confirmed.is_some() {
                    return Err("Attends la validation du succès indiqué dans la boutique par le suivi vérifié.");
                }
                return Err("Remporte le succès indiqué sur la fiche pour retirer cet objet.");
            }
            if journey.sponsored() {
                // Pay this order from the sponsor's budget through the normal checkout.
                let mut budget = item.price();
                return self.apply(run, &mut budget, refuge, hot_meal, cmd);
            }
        }
        self.apply(run, &mut journey.drops, refuge, hot_meal, cmd)
    }

    /// Low-level transaction for validated actions, isolated previews and fixtures.
    pub fn apply(
        &mut self,
        run: &mut Sortie,
        drops: &mut u64,
        refuge: Option<&str>,
        hot_meal: bool,
        cmd: &Value,
    ) -> Result<()> {
        if self.busy_s() != 0 || run.rt.sleep.sleeping() || run.rt.paused {
            return Err(BUSY);
        }
        self.hand_check(
            cmd,
            if shelter(refuge).is_some() {
                HandContext::Shelter
            } else {
                HandContext::Walking
            },
        )?;
        if shelter(refuge).is_none() && storage::valid_action(cmd) && self.needs_access(cmd) {
            // Validate against a scratch simulation. Stock and physiology change
            // together when the timed retrieval finishes.
            self.clone()
                .apply_now(&mut run.clone(), drops, refuge, hot_meal, cmd)?;
            self.busy = self.access_seconds();
            self.access = Some(storage::Access::new(self.busy, Some(cmd.clone())));
            return Ok(());
        }
        self.apply_now(run, drops, refuge, hot_meal, cmd)
    }

    fn apply_now(
        &mut self,
        run: &mut Sortie,
        drops: &mut u64,
        refuge: Option<&str>,
        hot_meal: bool,
        cmd: &Value,
    ) -> Result<()> {
        let hut = shelter(refuge);
        let id = cmd["id"].as_str().unwrap_or_default();
        let mut next = self.clone();
        let mut balance = *drops;
        match cmd["op"].as_str() {
            Some("buy") if id == "pastille-eau" => {
                hut.ok_or(HUT)?;
                *drops = drops.checked_sub(1).ok_or("Gouttes insuffisantes.")?;
                self.tablets += 1;
                return Ok(());
            }
            Some("buy") => {
                let hut = hut.ok_or(HUT)?;
                let p = product(id)
                    .filter(|p| p.only().is_none_or(|seller| seller == hut))
                    .ok_or(UNKNOWN)?;
                balance = balance
                    .checked_sub(p.price())
                    .ok_or("Gouttes insuffisantes.")?;
                if p.kind == "meal" {
                    if !p.served(hot_meal) {
                        return Err("Le service des repas chauds est fermé.");
                    }
                    Self::serve_meal(run, p.carbs.ok_or(INVALID)?);
                    *drops = balance;
                    return Ok(());
                }
                // An explicit switch is atomic. An ordinary purchase still
                // goes into storage if the equipment slot is occupied.
                let dest = if let Some(old_id) = cmd.get("replace").and_then(Value::as_str) {
                    let old = self
                        .worn(p.kind)
                        .filter(|old| old.id == old_id)
                        .ok_or("Équipement modifié. Recommence la comparaison.")?;
                    next.relocate(old, Slot::Reserve, true)?;
                    Slot::Worn
                } else if cmd.get("slot").is_some() {
                    selected(cmd)?
                } else {
                    self.delivery(p, run)
                };
                next.acquire(p)?;
                if dest != Slot::Reserve {
                    if self.count(id) > 0 && self.stock[id].slot != dest {
                        return Err("Range d’abord les exemplaires déjà emportés.");
                    }
                    next.relocate(p, dest, true)?;
                }
            }
            Some("move") if cmd.get("fromSlot").is_some() => {
                let from = serde_json::from_value(cmd["fromSlot"].clone()).map_err(|_| INVALID)?;
                next.move_portion(product(id).ok_or(UNKNOWN)?, from, selected(cmd)?)?;
            }
            Some("move") if cmd["slot"] == "hand" && cmd.get("side").is_some() => {
                next.take_in_hand(id, cmd["side"].as_str().ok_or(INVALID)?)?;
            }
            Some("move") => {
                let p = product(id).ok_or(UNKNOWN)?;
                let slot = selected(cmd)?;
                next.relocate(p, slot, hut.is_some())?;
                if p.kind == "lamp" && slot == Slot::Worn && cmd["switchOn"] == true {
                    if next.stock[id].charge == 0 {
                        return Err("Remplace la batterie.");
                    }
                    next.light = 2;
                }
            }
            Some("equip-plan") => {
                hut.ok_or(HUT)?;
                let layout: Layout =
                    serde_json::from_value(cmd["layout"].clone()).map_err(|_| INVALID)?;
                next.set_layout(&layout)?;
            }
            Some("save" | "load") => {
                hut.ok_or(HUT)?;
                let name = cmd["name"].as_str().unwrap_or("").trim();
                if name.is_empty()
                    || name.chars().count() > 40
                    || name.chars().any(char::is_control)
                {
                    return Err("Choisis un nom de 1 à 40 caractères.");
                }
                if cmd["op"] == "save" {
                    // Older saves and recorded actions captured the current outfit.
                    let layout = if let Some(value) = cmd.get("layout") {
                        let layout: Layout =
                            serde_json::from_value(value.clone()).map_err(|_| INVALID)?;
                        if layout.is_empty() {
                            return Err("Sélectionne au moins un objet.");
                        }
                        next.set_layout(&layout)?;
                        next.check(run)?;
                        layout
                    } else {
                        self.layout()
                    };
                    self.configs.insert(name.into(), layout);
                    return Ok(());
                }
                next.set_layout(self.configs.get(name).ok_or("Kit introuvable.")?)?;
            }
            Some("light") => {
                let lamp = self.lamp()?;
                let mode = cmd["mode"]
                    .as_u64()
                    .filter(|n| *n <= 3)
                    .ok_or("Puissance inconnue.")? as u8;
                if mode != 0 && self.stock[lamp.id].charge == 0 {
                    return Err("Remplace la batterie.");
                }
                self.light = mode;
                return Ok(());
            }
            Some("battery") => next.battery(id)?,
            Some(op @ ("lantern-on" | "lantern-off" | "lantern-charge")) => {
                return self.lantern_action(op, id, hut.is_some());
            }
            Some("cook") => return self.begin_cooking(id),
            Some("eat") => {
                let target = cmd
                    .get("bottle")
                    .map(|v| v.as_str().ok_or(INVALID))
                    .transpose()?;
                if id == "pastille-eau" {
                    let bottle = target.ok_or(INVALID)?;
                    let h = self
                        .stock
                        .get_mut(bottle)
                        .filter(|h| {
                            h.carried > 0
                                && !h.pending_tablet
                                && (h.water_ml == 0 || h.untreated)
                                && product(bottle).is_some_and(|p| p.kind == "bottle")
                        })
                        .ok_or("Choisis un contenant d’eau non traitée.")?;
                    self.tablets = self
                        .tablets
                        .checked_sub(1)
                        .ok_or("Aucune pastille de purification.")?;
                    h.pending_tablet = h.water_ml == 0;
                    h.untreated = false;
                    return Ok(());
                }

                return self.eat(run, id, target);
            }
            Some("cup") => {
                hut.ok_or(HUT)?;
                run.drink_at_station(run.rt.engine.params.hydratation.gorgee_ml / 1000.);
                return Ok(());
            }
            Some("drink") => {
                let id = if id.is_empty() {
                    self.mix_bottle.as_deref().unwrap_or(id)
                } else {
                    id
                };
                let bottle = self.carried().find(|(p, h)| {
                    p.kind == "bottle"
                        && if id.is_empty() {
                            h.water_ml > 0
                        } else {
                            p.id == id
                        }
                });
                // An untargeted sip delegates empty or missing containers to hydration.
                let untreated = bottle.is_some_and(|(_, h)| h.untreated);
                if id.is_empty() {
                    run.drink_sip()?;
                } else {
                    let i = self
                        .carried()
                        .filter(|(p, _)| p.kind == "bottle")
                        .position(|(p, _)| p.id == id)
                        .ok_or(NOT_CARRIED)?;
                    run.drink_unit_with_mix(i, Some(id))?;
                    if run.rt.fuel.drinks.contains_key(id) {
                        self.mix_bottle = Some(id.to_owned());
                    }
                }
                if untreated {
                    self.exposures = self.exposures.wrapping_add(1);
                    // Reproducible across saves, WASM and server replay.
                    let seed =
                        self.exposures.wrapping_mul(2654435761) ^ run.rt.state.elapsed_s as u32;
                    let altitude = run
                        .samples
                        .last()
                        .or(run.origin.as_ref())
                        .map_or(0., |p| p.h);
                    if water_causes_nausea(seed.wrapping_mul(2246822519), altitude) {
                        let gut = &mut run.rt.nutrition;
                        gut.gut_load = gut.gut_load.max(0.8);
                        gut.gut_state = crate::physio::nutrition::GutState::Nausea;
                    }
                }
                self.sync_consumables(run);
                return Ok(());
            }
            Some("fill") => {
                hut.ok_or(HUT)?;
                run.rt.refill()?;
                // Refill already transferred the water. Only outdoor sources require standing time.
                if let Some(h) = &mut run.rt.hydration {
                    h.refill_left_s = 0.;
                }
                self.sync_consumables(run);
                return Ok(());
            }
            _ => return Err("Action inconnue."),
        }
        next.check(run)?;
        let wait = if hut.is_some() {
            0
        } else {
            self.duration(&next, run)
        };
        if wait > 0 {
            let access = self.move_access(&next);
            if access != 0 {
                let mut phase = storage::Access::new(wait, None);
                phase.lamp_on = next.light == 2 && self.light == 0;
                next.access = Some(phase);
            }
            let target = next.layout();
            // The purchase is final now, but equipment effects only change
            // when the complete gesture finishes. Keep the lamp's live charge.
            next.set_layout(&self.layout())?;
            next.light = self.light;
            next.busy = wait;
            next.target = Some(target);
        }
        next.install(run);
        *self = next;
        *drops = balance;
        Ok(())
    }

    pub fn tablets(&self) -> u32 {
        self.tablets
    }

    pub fn next_sip_untreated(&self) -> bool {
        if let Some(id) = &self.mix_bottle {
            return self.stock.get(id).is_some_and(|h| h.untreated);
        }
        self.carried()
            .find(|(p, h)| p.kind == "bottle" && h.water_ml > 0)
            .is_some_and(|(_, h)| h.untreated)
    }

    /// The caller checks proximity. Only a successful refill spends a tablet.
    pub fn fill_at_source(&mut self, run: &mut Sortie, untrusted: bool) -> Result<()> {
        if self.busy_s() != 0 || run.rt.sleep.sleeping() || run.rt.paused {
            return Err(BUSY);
        }
        self.hand_check(&serde_json::json!({"op":"fill"}), HandContext::Walking)?;
        let filtered = untrusted && run.rt.has_filter();
        let seconds = if filtered {
            run.rt.refill_filtered()?
        } else {
            run.rt.refill()?
        };
        let tablet = untrusted
            && !filtered
            && self.tablets > 0
            && self
                .carried()
                .any(|(p, h)| p.kind == "bottle" && !h.pending_tablet && h.water_ml < p.capacity);
        if tablet {
            self.tablets -= 1;
        }
        for (id, h) in &mut self.stock {
            if h.carried > 0
                && product(id).is_some_and(|p| p.kind == "bottle" && h.water_ml < p.capacity)
            {
                if tablet {
                    h.untreated = false;
                } else if untrusted && !filtered {
                    h.untreated = true;
                }
            }
        }
        self.busy = seconds.ceil() as u32;
        self.sync_consumables(run);
        Ok(())
    }

    /// An isolated copy uses the same slot, capacity and payment rules as
    /// the shop. Resolve the gesture without ticking the real player's clock.
    pub fn trial(&self, run: &Sortie, hut: &str, cmd: &Value) -> Result<(Self, Sortie, u32)> {
        if cmd["op"] != "buy" {
            return Err(INVALID);
        }
        let mut pack = self.clone();
        let mut draft = run.clone();
        let mut credit = u64::MAX;
        pack.apply(&mut draft, &mut credit, Some(hut), true, cmd)?;
        Ok((pack, draft, 0))
    }

    /// Once per simulated second, including stationary play, never on pause.
    pub fn tick(&mut self, run: &mut Sortie) {
        self.tick_camp();
        self.tick_lantern();
        self.tick_cooking(run);
        if self.light != 0 {
            if let Some(lamp) = self.worn("lamp") {
                let h = self.stock.get_mut(lamp.id).expect("worn lamp");
                h.charge = h.charge.saturating_sub(lamp.mode_cost(self.light));
                if h.charge == 0 {
                    self.light = 0;
                }
            }
        }
        if self.busy > 0 {
            self.busy -= 1;
            if self.busy == 0 {
                let switch_on = self.access.as_ref().is_some_and(|a| a.lamp_on);
                if let Some(cmd) = self.access.take().and_then(|a| a.command) {
                    if storage::valid_action(&cmd) {
                        let _ = self.apply_now(run, &mut 0, None, false, &cmd);
                    }
                }
                if let Some(target) = self.target.take() {
                    // Moves were validated before this action started.
                    if self.set_layout(&target).is_ok() {
                        if switch_on && self.lamp().is_ok() {
                            self.light = 2;
                        }
                        self.install(run);
                    }
                }
            }
        }
    }
}
