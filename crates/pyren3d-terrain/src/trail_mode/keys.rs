//! Keys of the Trail (`KeyboardEvent.code`): R enters and leaves from every
//! mode, the Trail-only keys, the keys neutralised with « Indisponible en
//! mode Trail », and the keyboard layout for the help labels.

/// R: enter the Trail, or back to the previous mode. Not in a text field,
/// not with Ctrl, Alt or Meta, not on auto-repeat.
pub fn key_toggles_trail(
    code: &str,
    repeat: bool,
    ctrl: bool,
    meta: bool,
    alt: bool,
    in_text: bool,
) -> bool {
    code == "KeyR" && !repeat && !ctrl && !meta && !alt && !in_text
}

/// Sub-mode of the Trail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubMode {
    Replay,
    FreeRun,
    /// « Réaliste » (US-25): speed from the physiological model.
    Realistic,
}

impl SubMode {
    pub fn key(self) -> &'static str {
        match self {
            SubMode::Replay => "rejeu",
            SubMode::FreeRun => "libre",
            SubMode::Realistic => "realiste",
        }
    }

    /// B: Rejeu → Course libre → Réaliste → Rejeu. Without a track the
    /// Rejeu is skipped (Réaliste → Course libre).
    pub fn next(self, has_track: bool) -> Self {
        match self {
            SubMode::Replay => SubMode::FreeRun,
            SubMode::FreeRun => SubMode::Realistic,
            SubMode::Realistic if has_track => SubMode::Replay,
            SubMode::Realistic => SubMode::FreeRun,
        }
    }

    /// Driven with the keyboard (Course libre and Réaliste).
    pub fn keyboard(self) -> bool {
        self != SubMode::Replay
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "rejeu" => Some(SubMode::Replay),
            "libre" => Some(SubMode::FreeRun),
            "realiste" => Some(SubMode::Realistic),
            _ => None,
        }
    }
}

/// What a key does in the Trail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrailKey {
    /// B: Rejeu → Course libre → Réaliste.
    ToggleSubMode,
    /// Space (Rejeu).
    PlayPause,
    /// J / K (Rejeu).
    Slower,
    Faster,
    /// ← / → (Rejeu): 1 % of the duration.
    Back,
    Forward,
    /// Home (Rejeu).
    Start,
    /// I (Course libre).
    ToggleSnap,
    /// J / K (Réaliste, US-26): target HR zone one down / one up.
    ZoneDown,
    ZoneUp,
    /// Space (Réaliste): pause, physiological time frozen.
    Pause,
    /// U (Réaliste): hide or show the gauges and the dock.
    ToggleHud,
    /// Y (Réaliste, US-32): launch the autoplay, or take the hand back.
    Autoplay,
    /// X (Réaliste, US-32): end the run (confirmation; X twice ends).
    EndRun,
    /// + / − (both): camera distance.
    ZoomIn,
    ZoomOut,
    /// F, H, E, Q, C, brackets: pill « Indisponible en mode Trail ». The
    /// digits 1 to 4 choose a mode, like the mode bar (US-33, P1-2).
    Unavailable,
    /// Movement keys of the free run, read as held keys.
    Move,
}

/// Y and X (US-32) outside the Trail Réaliste: « Disponible en Trail
/// Réaliste ». Not in a text field, not with Ctrl, Alt or Meta.
pub fn key_needs_realistic(code: &str, ctrl: bool, meta: bool, alt: bool, in_text: bool) -> bool {
    matches!(code, "KeyY" | "KeyX") && !ctrl && !meta && !alt && !in_text
}

/// Pill of the neutralised keys.
pub const UNAVAILABLE_MESSAGE: &str = "Indisponible en mode Trail";

/// The Trail action of `code` in `sub` (plain key, outside text fields).
/// `None` leaves the key to its usual handler (T, L, V, U, N, ?, G, R,
/// Escape…).
pub fn trail_key(code: &str, sub: SubMode) -> Option<TrailKey> {
    let replay = sub == SubMode::Replay;
    let realistic = sub == SubMode::Realistic;
    Some(match code {
        "KeyB" => TrailKey::ToggleSubMode,
        "Equal" | "NumpadAdd" => TrailKey::ZoomIn,
        "Minus" | "NumpadSubtract" => TrailKey::ZoomOut,
        "Space" if replay => TrailKey::PlayPause,
        "KeyJ" if replay => TrailKey::Slower,
        "KeyK" if replay => TrailKey::Faster,
        "KeyJ" if realistic => TrailKey::ZoneDown,
        "KeyK" if realistic => TrailKey::ZoneUp,
        "Space" if realistic => TrailKey::Pause,
        "KeyU" if realistic => TrailKey::ToggleHud,
        "KeyY" if realistic => TrailKey::Autoplay,
        "KeyX" if realistic => TrailKey::EndRun,
        "ArrowLeft" if replay => TrailKey::Back,
        "ArrowRight" if replay => TrailKey::Forward,
        "Home" if replay => TrailKey::Start,
        "KeyI" if !replay => TrailKey::ToggleSnap,
        "KeyW" | "KeyA" | "KeyS" | "KeyD" | "ArrowUp" | "ArrowDown" | "ArrowLeft"
        | "ArrowRight" | "ShiftLeft" | "ShiftRight"
            if !replay =>
        {
            TrailKey::Move
        }
        // Space, E, Q and C have no effect in Course libre (no jump).
        "Space" => return None,
        "KeyF" | "KeyH" | "KeyE" | "KeyQ" | "KeyC" | "BracketLeft" | "BracketRight" => {
            TrailKey::Unavailable
        }
        _ => return None,
    })
}

/// Physical layout, guessed from the keys typed (`code` vs `key`) or the
/// browser language, for the help labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Azerty,
    Qwerty,
}

impl Layout {
    /// From a key event: KeyW typing « z » or KeyA typing « q » is AZERTY.
    pub fn from_key(code: &str, key: &str) -> Option<Self> {
        let key = key.to_lowercase();
        match (code, key.as_str()) {
            ("KeyW", "z") | ("KeyA", "q") | ("KeyQ", "a") | ("KeyZ", "w") => Some(Layout::Azerty),
            ("KeyW", "w") | ("KeyA", "a") | ("KeyQ", "q") | ("KeyZ", "z") => Some(Layout::Qwerty),
            _ => None,
        }
    }

    /// Before any key: French browsers are taken as AZERTY.
    pub fn from_language(language: &str) -> Self {
        if language.to_ascii_lowercase().starts_with("fr") {
            Layout::Azerty
        } else {
            Layout::Qwerty
        }
    }

    /// The four movement keys as printed: the detected layout first, the
    /// other one in parentheses (US-33 : ZQSD d’abord, WASD mentionné).
    pub fn movement(self) -> &'static str {
        match self {
            Layout::Azerty => "ZQSD (WASD)",
            Layout::Qwerty => "WASD (ZQSD)",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Layout::Azerty => "azerty",
            Layout::Qwerty => "qwerty",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r_toggles_only_plain_and_outside_inputs() {
        assert!(key_toggles_trail("KeyR", false, false, false, false, false));
        assert!(!key_toggles_trail("KeyR", true, false, false, false, false));
        assert!(!key_toggles_trail("KeyR", false, true, false, false, false));
        assert!(!key_toggles_trail("KeyR", false, false, true, false, false));
        assert!(!key_toggles_trail("KeyR", false, false, false, true, false));
        assert!(!key_toggles_trail("KeyR", false, false, false, false, true));
        assert!(!key_toggles_trail(
            "KeyT", false, false, false, false, false
        ));
    }

    #[test]
    fn trail_keys_by_sub_mode() {
        use SubMode::*;
        assert_eq!(trail_key("KeyB", Replay), Some(TrailKey::ToggleSubMode));
        assert_eq!(trail_key("KeyB", FreeRun), Some(TrailKey::ToggleSubMode));
        assert_eq!(trail_key("Space", Replay), Some(TrailKey::PlayPause));
        assert_eq!(trail_key("Space", FreeRun), None);
        assert_eq!(trail_key("KeyJ", Replay), Some(TrailKey::Slower));
        assert_eq!(trail_key("KeyK", Replay), Some(TrailKey::Faster));
        assert_eq!(trail_key("Home", Replay), Some(TrailKey::Start));
        assert_eq!(trail_key("ArrowLeft", Replay), Some(TrailKey::Back));
        assert_eq!(trail_key("ArrowLeft", FreeRun), Some(TrailKey::Move));
        assert_eq!(trail_key("KeyW", FreeRun), Some(TrailKey::Move));
        assert_eq!(trail_key("ShiftLeft", FreeRun), Some(TrailKey::Move));
        assert_eq!(trail_key("KeyI", FreeRun), Some(TrailKey::ToggleSnap));
        assert_eq!(trail_key("KeyI", Replay), None);
        assert_eq!(trail_key("Equal", Replay), Some(TrailKey::ZoomIn));
        assert_eq!(trail_key("Minus", FreeRun), Some(TrailKey::ZoomOut));
        for code in ["KeyF", "KeyH", "KeyE", "KeyQ", "KeyC", "BracketLeft"] {
            assert_eq!(
                trail_key(code, FreeRun),
                Some(TrailKey::Unavailable),
                "{code}"
            );
        }
        // Unchanged keys stay with their handlers.
        for code in [
            "KeyT", "KeyL", "KeyV", "KeyU", "KeyN", "Slash", "Escape", "KeyG", "KeyR", "Digit1",
            "Digit2", "Digit3", "Digit4", "Numpad1",
        ] {
            assert_eq!(trail_key(code, Replay), None, "{code}");
            assert_eq!(trail_key(code, FreeRun), None, "{code}");
        }
        assert_eq!(
            SubMode::parse(SubMode::FreeRun.key()),
            Some(SubMode::FreeRun)
        );
        // Réaliste has the keys of the Course libre, plus J / K, Space and
        // U (US-26).
        for code in [
            "KeyB",
            "KeyW",
            "ArrowLeft",
            "ShiftLeft",
            "KeyI",
            "KeyF",
            "KeyT",
            "Home",
        ] {
            assert_eq!(
                trail_key(code, Realistic),
                trail_key(code, FreeRun),
                "{code}"
            );
        }
    }

    #[test]
    fn realistic_keys_us26() {
        use SubMode::*;
        assert_eq!(trail_key("KeyJ", Realistic), Some(TrailKey::ZoneDown));
        assert_eq!(trail_key("KeyK", Realistic), Some(TrailKey::ZoneUp));
        assert_eq!(trail_key("Space", Realistic), Some(TrailKey::Pause));
        assert_eq!(trail_key("KeyU", Realistic), Some(TrailKey::ToggleHud));
        assert_eq!(trail_key("ShiftRight", Realistic), Some(TrailKey::Move));
        // Rejeu and Course libre unchanged.
        assert_eq!(trail_key("KeyJ", Replay), Some(TrailKey::Slower));
        assert_eq!(trail_key("KeyK", Replay), Some(TrailKey::Faster));
        assert_eq!(trail_key("Space", Replay), Some(TrailKey::PlayPause));
        for code in ["KeyJ", "KeyK", "Space", "KeyU"] {
            assert_eq!(trail_key(code, FreeRun), None, "{code}");
        }
        assert_eq!(trail_key("KeyU", Replay), None);
    }

    #[test]
    fn b_cycles_three_sub_modes() {
        use SubMode::*;
        assert_eq!(Replay.next(true), FreeRun);
        assert_eq!(FreeRun.next(true), Realistic);
        assert_eq!(Realistic.next(true), Replay);
        assert_eq!(FreeRun.next(false), Realistic);
        assert_eq!(Realistic.next(false), FreeRun);
        assert_eq!(SubMode::parse("realiste"), Some(Realistic));
        assert_eq!(Realistic.key(), "realiste");
        assert!(Realistic.keyboard() && FreeRun.keyboard() && !Replay.keyboard());
    }

    #[test]
    fn layout_detection() {
        assert_eq!(Layout::from_key("KeyW", "z"), Some(Layout::Azerty));
        assert_eq!(Layout::from_key("KeyW", "W"), Some(Layout::Qwerty));
        assert_eq!(Layout::from_key("KeyB", "b"), None);
        assert_eq!(Layout::from_language("fr-FR"), Layout::Azerty);
        assert_eq!(Layout::from_language("en-GB"), Layout::Qwerty);
        assert_eq!(Layout::Azerty.movement(), "ZQSD (WASD)");
        assert_eq!(Layout::Qwerty.movement(), "WASD (ZQSD)");
    }

    /// US-32: Y and X only in the Réaliste; the other bindings unchanged.
    #[test]
    fn y_and_x_in_the_realistic_only() {
        use SubMode::*;
        assert_eq!(trail_key("KeyY", Realistic), Some(TrailKey::Autoplay));
        assert_eq!(trail_key("KeyX", Realistic), Some(TrailKey::EndRun));
        for sub in [Replay, FreeRun] {
            assert_eq!(trail_key("KeyY", sub), None);
            assert_eq!(trail_key("KeyX", sub), None);
        }
        assert!(key_needs_realistic("KeyY", false, false, false, false));
        assert!(key_needs_realistic("KeyX", false, false, false, false));
        assert!(!key_needs_realistic("KeyX", true, false, false, false));
        assert!(!key_needs_realistic("KeyY", false, true, false, false));
        assert!(!key_needs_realistic("KeyY", false, false, true, false));
        assert!(!key_needs_realistic("KeyY", false, false, false, true));
        assert!(!key_needs_realistic("KeyZ", false, false, false, false));
        // Space, J, K unchanged in the Réaliste (US-26).
        assert_eq!(trail_key("Space", Realistic), Some(TrailKey::Pause));
        assert_eq!(trail_key("KeyJ", Realistic), Some(TrailKey::ZoneDown));
        assert_eq!(trail_key("KeyK", Realistic), Some(TrailKey::ZoneUp));
    }
}
