//! Only visual state lives here. Consumptions, pending commands and their
//! full costs belong to Pack, including when two gestures share an opening.
use super::*;
use std::collections::VecDeque;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
    #[default]
    Back,
    Closed,
    Open,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Transition {
    pub start: Edge,
    pub end: Edge,
}

// The HUD observes completion on its next refresh. Keep the bag still
// briefly, then put it back even if the next command never arrives.
const WAIT: f32 = 0.55;
const RETURN: f32 = 0.84;

#[derive(Default)]
pub(crate) struct StorageClock {
    pub(super) serial: u16,
    quick: Option<(StorageAction, f32)>,
    pending: VecDeque<StorageAction>,
    transition: Transition,
    access: Option<StorageAction>,
    holding: Option<(StorageAction, f32)>,
    fraction: f32,
    start_fraction: f32,
}

impl StorageClock {
    pub fn start(&mut self, action: Option<StorageAction>) {
        // Only compatible snacks and sips may wait. A wardrobe change,
        // safety action or timed access takes precedence immediately.
        if let (Some((before, _)), Some(after)) = (self.quick, action) {
            if before.consuming && after.consuming {
                if self.pending.len() == 2 {
                    self.pending.pop_back();
                }
                self.pending.push_back(after);
                return;
            }
        }
        self.serial = self.serial.wrapping_add(1);
        self.start_fraction = self.fraction;
        self.quick = action.map(|a| (a, 0.));
        self.pending.clear();
        self.access = None;
        self.holding = None;
        self.transition = Transition::default();
    }

    pub fn access(&mut self, action: StorageAction, previous: bool, next: Option<&str>) {
        let start = match self.holding {
            Some((prior, t)) if previous && t <= WAIT => {
                if prior.slot == action.slot {
                    self.transition.end
                } else {
                    Edge::Closed
                }
            }
            _ => Edge::Back,
        };
        self.start(None);
        let end = match next {
            Some(slot) if slot == action.slot => Edge::Open,
            Some(_) => Edge::Closed,
            None => Edge::Back,
        };
        self.transition = Transition { start, end };
        self.access = Some(action);
    }

    pub fn sequence_label(&self, remaining: u32) -> Option<&'static str> {
        let act = self.access?;
        if self.transition.start != Edge::Back && act.total.saturating_sub(remaining) < act.handling
        {
            Some("Chercher dans le sac")
        } else if self.transition.end != Edge::Back && remaining <= act.handling {
            Some("Ranger dans le sac")
        } else {
            None
        }
    }

    pub fn finish_access(&mut self) {
        if let Some(action) = self.access.take() {
            if self.transition.end != Edge::Back {
                self.holding = Some((action, 0.));
            }
        }
    }

    pub fn advance(&mut self, frame: FrameSteps) {
        self.fraction = frame.alpha as f32;
        if self.quick.is_none() && self.holding.is_none() {
            return;
        }
        let dt = (frame.manual_intervals().map(|(dt, _)| dt).sum::<f64>() / SPEED) as f32;
        if let Some((_, t)) = &mut self.holding {
            *t += dt;
            if *t >= WAIT + RETURN {
                self.holding = None;
                self.transition = Transition::default();
            }
        }
        if let Some((action, t)) = &mut self.quick {
            *t += dt;
            let excess = *t - duration(*action);
            if excess >= 0. {
                self.quick = self.pending.pop_front().map(|a| {
                    self.serial = self.serial.wrapping_add(1);
                    (a, excess)
                });
            }
        }
    }

    pub fn sample(&self, pack: &Pack) -> Option<Motion> {
        if let Some(action) = pack.access_action() {
            let time = action.total.saturating_sub(pack.busy_s()) as f32 + self.fraction;
            let handling = action.handling as f32;
            let time = if time < handling {
                (time - self.start_fraction).max(0.) * handling / (handling - self.start_fraction)
            } else {
                time
            };
            return Some(Motion {
                action,
                time,
                transition: self.transition,
            });
        }
        if let Some((action, elapsed)) = self.holding {
            return Some(Motion {
                action,
                time: action.total as f32 + (elapsed - WAIT).max(0.) * SPEED as f32,
                transition: self.transition,
            });
        }
        self.quick.map(|(action, time)| Motion {
            action,
            time,
            transition: Transition::default(),
        })
    }
}

impl Motion {
    pub(super) fn release(self) -> f32 {
        if self.transition.end == Edge::Back {
            return 0.;
        }
        ((self.time - self.action.total as f32) / (RETURN * SPEED as f32)).clamp(0., 1.)
    }
}

impl Transition {
    pub(super) fn code(self) -> u8 {
        self.start as u8 + 3 * self.end as u8
    }

    pub(super) fn decode(code: u16) -> Option<Self> {
        let edges = [Edge::Back, Edge::Closed, Edge::Open];
        Some(Self {
            start: edges[usize::from(code % 3)],
            end: *edges.get(usize::from(code / 3))?,
        })
    }
}
