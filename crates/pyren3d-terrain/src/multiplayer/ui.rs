//! French texts of US-24 and the markup of the « En ligne » panel.

use super::packet::multiplier;
use super::roster::State;
use super::PlayMode;

/// Thin no-break space, before « : » would go, and in numbers.
pub const NNBSP: char = '\u{202F}';

pub const FIRST_RUN_TEXT: &str =
    "Position visible des autres joueurs · ouvrez la liste (P) pour rester invisible";
pub const REPLAY_NOTE: &str = "Le coureur rejoué est visible des autres joueurs";
pub const HOVER_TIP: &str = "Double-clic : rejoindre en vol";
pub const SUSPENDED_TEXT: &str = "Position suspendue (8 au maximum)";
pub const INVISIBLE_SUB: &str = "Ni présence ni position diffusées";

/// `localStorage`: « Rester invisible » (`"1"`), read before connecting.
pub const INVISIBLE_KEY: &str = "pyrenees3d.multijoueur.invisible";
/// `localStorage`: the first-run pill was shown.
pub const FIRST_RUN_KEY: &str = "pyrenees3d.multijoueur.info";
/// `sessionStorage`: this tab's visitor id, and whether it joined.
pub const VISITOR_ID_KEY: &str = "pyrenees3d.multijoueur.visiteur";
pub const VISITOR_JOINED_KEY: &str = "pyrenees3d.multijoueur.rejoint";

/// « 0,5 », « 4 », « 1,5 »: French decimal comma, no trailing zero.
pub fn number_fr(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}").replace('.', ",")
    }
}

/// « ×4 », « ×0,5 ».
pub fn multiplier_text(step: u8) -> String {
    format!("×{}", number_fr(multiplier(step)))
}

/// State shown for a mode: « Carte », « Vol », « Au sol », « Trail · Course
/// libre », « Trail · Rejeu ×4 », « Trail · Autoplay » (US-32).
pub fn mode_label(mode: PlayMode, replay_step: u8) -> String {
    match mode {
        PlayMode::Map => "Carte".into(),
        PlayMode::Flight => "Vol".into(),
        PlayMode::Ground => "Au sol".into(),
        PlayMode::TrailFree => "Trail · Course libre".into(),
        PlayMode::TrailReplay => format!("Trail · Rejeu {}", multiplier_text(replay_step)),
        PlayMode::TrailAutoplay => "Trail · Autoplay".into(),
    }
}

pub fn state_label(state: State) -> String {
    match state {
        State::Live(mode, step) => mode_label(mode, step),
        State::Paused => "En pause".into(),
        State::SignalLost => "Signal perdu".into(),
        State::Unavailable => "Position indisponible".into(),
        State::Suspended => "Position suspendue".into(),
        State::Leaving => "Départ".into(),
    }
}

/// « 620 m », « 3,2 km », « 12 km ».
pub fn distance_text(m: f64) -> String {
    if !m.is_finite() || m < 0.0 {
        return String::new();
    }
    if m < 995.0 {
        let rounded = if m < 100.0 {
            m.round()
        } else {
            (m / 10.0).round() * 10.0
        };
        format!("{rounded:.0}{NNBSP}m")
    } else if m < 9_950.0 {
        format!(
            "{}{NNBSP}km",
            format!("{:.1}", m / 1_000.0).replace('.', ",")
        )
    } else {
        format!("{:.0}{NNBSP}km", m / 1_000.0)
    }
}

/// « 5 par seconde », « 1,5 par seconde ».
pub fn rate_text(hz: f64) -> String {
    format!("{} par seconde", number_fr(hz))
}

/// « 1 joueur », « 4 joueurs ».
pub fn players_text(n: usize) -> String {
    if n <= 1 {
        format!("{n} joueur")
    } else {
        format!("{n} joueurs")
    }
}

/// The pill under « Traces · Photos ».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pill {
    Online(usize),
    Invisible(usize),
    Offline,
}

pub fn pill_text(pill: Pill) -> String {
    match pill {
        Pill::Online(n) => format!("En ligne · {n}"),
        Pill::Invisible(n) => format!("Invisible · {n}"),
        Pill::Offline => "Hors ligne".into(),
    }
}

/// The network line at the bottom of the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NetLine {
    /// A visitor who has not pressed « Rejoindre ».
    NotJoined,
    Connecting,
    Offline,
    /// The channel refused this tab (policies, public access).
    Refused,
    Invisible,
    /// Waiting for the Presence budget: « Réapparition dans 6 s ».
    Reappearing(u32),
    Suspended,
    Live(f64),
}

pub fn net_text(line: NetLine) -> String {
    match line {
        NetLine::NotJoined => "Non connecté".into(),
        NetLine::Connecting => "Connexion…".into(),
        NetLine::Offline => "Hors ligne · reconnexion automatique".into(),
        NetLine::Refused => "Canal indisponible".into(),
        NetLine::Invisible => "Réception seule · rien n’est diffusé".into(),
        NetLine::Reappearing(s) => format!("Réapparition dans {s}{NNBSP}s"),
        NetLine::Suspended => SUSPENDED_TEXT.into(),
        NetLine::Live(hz) => format!("Positions en direct · {}", rate_text(hz)),
    }
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct RowView {
    pub id: String,
    pub colour: &'static str,
    pub label: String,
    pub state: String,
    pub distance: String,
    pub me: bool,
    pub selected: bool,
    /// « Signal perdu » and the like: drawn at 55 %.
    pub dim: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelView {
    /// Rows, this tab first.
    pub rows: Vec<RowView>,
    /// A visitor who has not joined: the explanation and « Rejoindre ».
    pub join_offer: bool,
    pub invisible: bool,
    pub net: NetLine,
    /// A local replay is broadcast.
    pub replay_note: bool,
}

pub fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Colours drawn dark get a light outline (1.5 px #F3F5F7 at 70 %).
pub fn dark_colour(hex: &str) -> bool {
    let h = hex.trim_start_matches('#');
    let c = |i: usize| u32::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    let (r, g, b) = (c(0), c(2), c(4));
    (299 * r + 587 * g + 114 * b) / 1000 < 110
}

pub fn panel_markup(view: &PanelView) -> String {
    let mut html = String::new();
    html.push_str("<div class=\"mp-head\"><span class=\"mp-title\">En ligne</span>");
    html.push_str(&format!(
        "<span class=\"mp-count\">{}</span>",
        players_text(view.rows.len())
    ));
    html.push_str("<kbd class=\"mp-key\" aria-hidden=\"true\">P</kbd>");
    html.push_str("<button type=\"button\" class=\"mp-close\" data-mp=\"close\" aria-label=\"Fermer la liste des joueurs\">×</button></div>");
    if view.join_offer {
        html.push_str("<div class=\"mp-join\"><p>Voyez les autres joueurs en direct et apparaissez « Visiteur » sur leur carte. Rien n’est enregistré.</p>");
        html.push_str("<button type=\"button\" class=\"mp-join-btn\" data-mp=\"join\">Rejoindre</button></div>");
    }
    html.push_str("<ul class=\"mp-rows\" role=\"listbox\" aria-label=\"Joueurs\">");
    for row in &view.rows {
        let mut class = String::from("mp-row");
        if row.me {
            class.push_str(" is-me");
        }
        if row.selected {
            class.push_str(" is-selected");
        }
        if row.dim {
            class.push_str(" is-dim");
        }
        let dot_class = if dark_colour(row.colour) {
            "mp-dot is-dark"
        } else {
            "mp-dot"
        };
        let tip = if row.me {
            String::new()
        } else {
            format!(" title=\"{}\"", esc(HOVER_TIP))
        };
        html.push_str(&format!(
            "<li class=\"{class}\" role=\"option\" tabindex=\"0\" aria-selected=\"{}\" data-mp-row=\"{}\"{tip}><span class=\"{dot_class}\" style=\"background:{}\"></span><span class=\"mp-text\"><span class=\"mp-name\">{}</span><span class=\"mp-state\">{}</span></span><span class=\"mp-dist\">{}</span></li>",
            row.selected,
            esc(&row.id),
            row.colour,
            esc(&row.label),
            esc(&row.state),
            esc(&row.distance),
        ));
    }
    html.push_str("</ul><div class=\"mp-foot\">");
    html.push_str(&format!(
        "<div class=\"mp-inv\"><div class=\"mp-inv-text\"><span id=\"mp-inv-title\" class=\"mp-inv-title\">Rester invisible</span><span class=\"mp-inv-sub\">{INVISIBLE_SUB}</span></div><button type=\"button\" class=\"mp-switch\" role=\"switch\" aria-checked=\"{}\" aria-labelledby=\"mp-inv-title\" data-mp=\"invisible\"><span class=\"mp-knob\"></span></button></div>",
        view.invisible
    ));
    if view.replay_note {
        html.push_str(&format!("<p class=\"mp-note\">{REPLAY_NOTE}</p>"));
    }
    html.push_str(&format!(
        "<p class=\"mp-net\" role=\"status\">{}</p></div>",
        esc(&net_text(view.net))
    ));
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_and_state_labels() {
        assert_eq!(mode_label(PlayMode::TrailReplay, 3), "Trail · Rejeu ×4");
        assert_eq!(mode_label(PlayMode::TrailReplay, 0), "Trail · Rejeu ×0,5");
        assert_eq!(mode_label(PlayMode::TrailFree, 0), "Trail · Course libre");
        assert_eq!(mode_label(PlayMode::Ground, 0), "Au sol");
        assert_eq!(state_label(State::SignalLost), "Signal perdu");
        assert_eq!(state_label(State::Paused), "En pause");
        assert_eq!(state_label(State::Unavailable), "Position indisponible");
    }

    #[test]
    fn distances_and_rates_in_french() {
        assert_eq!(distance_text(620.4), "620\u{202F}m");
        assert_eq!(distance_text(42.4), "42\u{202F}m");
        assert_eq!(distance_text(3_180.0), "3,2\u{202F}km");
        assert_eq!(distance_text(1_100.0), "1,1\u{202F}km");
        assert_eq!(distance_text(12_400.0), "12\u{202F}km");
        assert_eq!(rate_text(5.0), "5 par seconde");
        assert_eq!(rate_text(1.5), "1,5 par seconde");
        assert_eq!(
            net_text(NetLine::Live(5.0)),
            "Positions en direct · 5 par seconde"
        );
        assert_eq!(
            net_text(NetLine::Reappearing(6)),
            "Réapparition dans 6\u{202F}s"
        );
    }

    #[test]
    fn pill_states() {
        assert_eq!(pill_text(Pill::Online(3)), "En ligne · 3");
        assert_eq!(pill_text(Pill::Online(0)), "En ligne · 0");
        assert_eq!(pill_text(Pill::Invisible(2)), "Invisible · 2");
        assert_eq!(pill_text(Pill::Offline), "Hors ligne");
        assert_eq!(players_text(1), "1 joueur");
        assert_eq!(players_text(4), "4 joueurs");
    }

    #[test]
    fn panel_escapes_names_and_shows_the_footer() {
        let view = PanelView {
            rows: vec![
                RowView {
                    id: "me".into(),
                    colour: "#1E74D6",
                    label: "Antoine (moi)".into(),
                    state: "Trail · Rejeu ×4".into(),
                    distance: String::new(),
                    me: true,
                    selected: false,
                    dim: false,
                },
                RowView {
                    id: "x".into(),
                    colour: "#2F3339",
                    label: "<b>Julien</b>".into(),
                    state: "Au sol".into(),
                    distance: "620 m".into(),
                    me: false,
                    selected: true,
                    dim: false,
                },
            ],
            join_offer: false,
            invisible: true,
            net: NetLine::Live(5.0),
            replay_note: true,
        };
        let html = panel_markup(&view);
        assert!(html.contains("2 joueurs"));
        assert!(html.contains("&lt;b&gt;Julien&lt;/b&gt;"));
        assert!(!html.contains("<b>"));
        assert!(html.contains("aria-checked=\"true\""));
        assert!(html.contains(REPLAY_NOTE));
        assert!(html.contains("mp-dot is-dark"));
        assert!(html.contains("Double-clic : rejoindre en vol"));
        assert!(html.contains("Positions en direct · 5 par seconde"));
        assert!(!html.contains("Rejoindre</button>"));
        let offer = panel_markup(&PanelView {
            join_offer: true,
            ..view
        });
        assert!(offer.contains("data-mp=\"join\""));
    }

    #[test]
    fn dark_colours_get_an_outline() {
        assert!(dark_colour("#2F3339"));
        assert!(dark_colour("#5B2470"));
        assert!(!dark_colour("#F2F1EA"));
        assert!(!dark_colour("#2EB872"));
    }
}
