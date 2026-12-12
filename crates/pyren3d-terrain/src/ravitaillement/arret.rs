//! The stop at a refuge (D36-5): access to the water 2 min, plus 20 s per
//! container to fill (the US-32 value), plus 8 min for the resupply.
//! Immobile: the runner stands ([`crate::physio::session::Realiste::standing_still`]),
//! counted in the total time, not in the moving time. Space pauses it (the
//! run's pause), a direction key interrupts it: the water already poured
//! is kept (one container is full at the end of each of its 20 s after the
//! 2 min), the purchases are not made (they are taken at the very end of
//! the 8 min).

use crate::physio::hydratation::Hydration;
use crate::physio::params::Params;

use super::au_refuge::AuRefuge;

/// A stop in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct RefugeStop {
    /// Index of the site and its name.
    pub site: usize,
    pub name: String,
    /// Simulated second of its start.
    pub start_t: u32,
    pub elapsed_s: f64,
    pub access_s: f64,
    pub per_unit_s: f64,
    /// Containers to fill, and filled so far.
    pub units: u32,
    pub filled: u32,
    /// 0, or the 8 min of the resupply.
    pub supply_s: f64,
    /// Taken at the end of the resupply.
    pub articles: Vec<AuRefuge>,
    pub auto: bool,
}

/// Standing time of « Remplir l'eau » for `units` containers, s.
pub fn water_s(p: &Params, units: u32) -> f64 {
    p.refuges.acces_eau_s + p.hydratation.remplissage_s_par_contenant * f64::from(units)
}

/// Standing time of « Eau et ravitaillement », s.
pub fn supply_s(p: &Params, units: u32) -> f64 {
    water_s(p, units) + p.refuges.ravitaillement_s
}

impl RefugeStop {
    /// A stop for `units` containers; with `articles` (the resupply) it
    /// lasts 8 min more.
    pub fn new(
        p: &Params,
        (site, name): (usize, &str),
        start_t: u32,
        units: u32,
        articles: Vec<AuRefuge>,
        auto: bool,
    ) -> Self {
        let supply = !articles.is_empty();
        Self {
            site,
            name: name.to_string(),
            start_t,
            elapsed_s: 0.0,
            access_s: p.refuges.acces_eau_s,
            per_unit_s: p.hydratation.remplissage_s_par_contenant,
            units,
            filled: 0,
            supply_s: if supply {
                p.refuges.ravitaillement_s
            } else {
                0.0
            },
            articles,
            auto,
        }
    }

    pub fn water_part_s(&self) -> f64 {
        self.access_s + self.per_unit_s * f64::from(self.units)
    }

    pub fn total_s(&self) -> f64 {
        self.water_part_s() + self.supply_s
    }

    pub fn left_s(&self) -> f64 {
        (self.total_s() - self.elapsed_s).max(0.0)
    }

    pub fn done(&self) -> bool {
        self.elapsed_s + 1e-9 >= self.total_s()
    }

    pub fn supplying(&self) -> bool {
        self.supply_s > 0.0
    }

    /// Share done, 0 … 1.
    pub fn progress(&self) -> f64 {
        let t = self.total_s();
        if t > 0.0 {
            (self.elapsed_s / t).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// One unpaused tick: the containers whose 20 s ended are filled in
    /// `h` (the first fill of the stop counts one refill, US-29).
    pub fn tick(&mut self, h: Option<&mut Hydration>, dt: f64) {
        if !(dt > 0.0 && dt.is_finite()) {
            return;
        }
        self.elapsed_s = (self.elapsed_s + dt).min(self.total_s());
        let due = if self.elapsed_s + 1e-9 >= self.access_s {
            (((self.elapsed_s - self.access_s + 1e-9) / self.per_unit_s.max(1e-9)).floor() as u32)
                .min(self.units)
        } else {
            0
        };
        if let Some(h) = h {
            while self.filled < due {
                if !fill_one(h) {
                    self.filled = due;
                    break;
                }
                if self.filled == 0 {
                    h.refills += 1;
                }
                self.filled += 1;
            }
        } else {
            self.filled = due;
        }
    }
}

/// Fills the first container that is not full; `false` when all are.
fn fill_one(h: &mut Hydration) -> bool {
    for s in &mut h.stock {
        let cap = s.contenance_l;
        if let Some(u) = s.units.iter_mut().find(|u| **u < cap - 1e-9) {
            *u = cap;
            return true;
        }
    }
    false
}

/// « 2 min 40 », « 10 min 40 », « 8 min ».
pub fn duration_text(s: f64) -> String {
    let s = s.max(0.0).round() as u64;
    let (m, r) = (s / 60, s % 60);
    match (m, r) {
        (0, r) => format!("{r}\u{202f}s"),
        (m, 0) => format!("{m}\u{202f}min"),
        (m, r) => format!("{m}\u{202f}min\u{202f}{r:02}"),
    }
}
