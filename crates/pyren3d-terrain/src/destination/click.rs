//! Click, drag and the priority of a click (§ 1.1, D37-1, D37-2).

use crate::physio::params::Destination as DParams;

/// The pointer between the press and the release.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Release {
    /// `PointerEvent.button` of the press (0 left, 2 right).
    pub button: i16,
    /// Largest distance from the press, CSS px.
    pub moved_px: f64,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
    /// Another button was held during the press.
    pub other_buttons: bool,
    /// The press stopped the camera's inertia (thrown less than 1 s ago).
    pub stopped_inertia: bool,
    /// The HUD is hidden (U).
    pub hud_hidden: bool,
}

/// What a release is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// A click: it may pose a pin (priority order below).
    Click,
    /// More than the threshold: the camera moved, never a pin.
    Drag,
    /// Nothing at all (right button, Ctrl / Alt / Méta, a second button,
    /// the inertia stopped, the HUD hidden).
    Nothing,
}

/// Click or drag (D37-1): the left button alone, at most `seuil_clic_px`
/// between press and release; Maj may be held.
pub fn classify(p: &DParams, r: &Release) -> Gesture {
    if r.moved_px > p.seuil_clic_px {
        return Gesture::Drag;
    }
    if r.button != 0 || r.ctrl || r.alt || r.meta || r.other_buttons {
        return Gesture::Nothing;
    }
    if r.stopped_inertia || r.hud_hidden {
        return Gesture::Nothing;
    }
    Gesture::Click
}

/// What lies under the pointer (zones of the main page).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Under {
    pub hud: bool,
    /// A card, the preview card or a panel is open (and the click is not on
    /// it).
    pub panel_open: bool,
    pub player: bool,
    pub summit: bool,
    pub refuge: bool,
    pub photo: bool,
    /// A US-29 water point within 500 m of the runner.
    pub water: bool,
    /// An active destination or waypoint pin.
    pub pin: bool,
    /// A visible track within 8 px.
    pub track: bool,
    /// A US-19 trail within 8 px.
    pub trail: bool,
    /// The DEM is hit.
    pub terrain: bool,
}

/// The effect of a click in Trail · Réaliste, by priority (table § 1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// 1: the HUD element's own action.
    Hud,
    /// 2: closes the card or panel, no pin.
    ClosePanel,
    /// 3: selects the player (never a destination).
    SelectPlayer,
    /// 4 – 6: the card, with « Aller ici ».
    SummitCard,
    RefugeCard,
    PhotoCard,
    /// 7: provisional pin on the water point.
    PinWater,
    /// 8: the destination card (cancel, remove the waypoint).
    PinMenu,
    /// 9 – 11: provisional pin on the track, the trail, the terrain.
    PinTrack,
    PinTrail,
    PinTerrain,
    /// 12: nothing, pill « Hors de la zone couverte ».
    OutOfDem,
}

impl Effect {
    /// A provisional pin is posed.
    pub fn pins(self) -> bool {
        matches!(
            self,
            Effect::PinWater | Effect::PinTrack | Effect::PinTrail | Effect::PinTerrain
        )
    }
}

/// The first target from the highest priority to the lowest.
pub fn resolve(u: &Under) -> Effect {
    if u.hud {
        Effect::Hud
    } else if u.panel_open {
        Effect::ClosePanel
    } else if u.player {
        Effect::SelectPlayer
    } else if u.summit {
        Effect::SummitCard
    } else if u.refuge {
        Effect::RefugeCard
    } else if u.photo {
        Effect::PhotoCard
    } else if u.water {
        Effect::PinWater
    } else if u.pin {
        Effect::PinMenu
    } else if u.track {
        Effect::PinTrack
    } else if u.trail {
        Effect::PinTrail
    } else if u.terrain {
        Effect::PinTerrain
    } else {
        Effect::OutOfDem
    }
}

/// The cursor in Trail · Réaliste: `grabbing` once a drag passed the
/// threshold, `pointer` on what opens or selects, `crosshair` on the
/// terrain, `not-allowed` on the sky.
pub fn cursor(u: &Under, dragging: bool) -> &'static str {
    if dragging {
        return "grabbing";
    }
    if u.hud {
        return "";
    }
    if u.player || u.summit || u.refuge || u.photo || u.water || u.pin || u.trail || u.track {
        return "pointer";
    }
    if u.terrain {
        "crosshair"
    } else {
        "not-allowed"
    }
}

pub const OUT_OF_DEM: &str = "Hors de la zone couverte";
