//! Read-only measurements for the local runner. Packing rules still reserve
//! the full capacity of every container, even after the runner drinks.
use super::*;

fn soft_flask(p: &Product) -> bool {
    p.entry
        .and_then(|e| e.hydratation.as_ref())
        .is_some_and(|h| matches!(h.type_contenant.as_str(), "flasque" | "flasque_filtrante"))
}

impl Pack {
    /// Only deform carried soft flasks. A rigid bottle retains its shape.
    pub fn soft_flask_ml(&self, id: &str) -> Option<u32> {
        let h = self.stock.get(id)?;
        (h.carried > 0 && soft_flask(product(id)?)).then_some(h.water_ml)
    }

    /// Bulk inside the fabric, excluding external tools and front flasks.
    pub fn packed_volume_ml(&self) -> u32 {
        let mut volume = 0;
        for (p, h) in self.carried() {
            for (slot, qty) in h.portions() {
                if slot.owner() != Some("bag")
                    || matches!(slot, Slot::Strap | Slot::Pocket | Slot::FlaskRight)
                {
                    continue;
                }
                volume += if p.reservoir() || soft_flask(p) {
                    h.water_ml
                } else {
                    p.ml * qty
                };
            }
        }
        volume
    }
}
