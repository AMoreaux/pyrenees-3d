//! Markup of the US-37 HUD (pure strings, tested natively): the preview
//! card anchored to the pin, the destination line of the US-32 bar, the
//! « Manuel | Autoplay » toggle, the effort slider of the dock and the
//! rail of actions. Glass HUD style (`destination.css`), French
//! typography; every button carries an `aria-label` with its state.

use super::actions::{Button, Notch};
use crate::physio::realiste_ui::zone_color;
use crate::sortie::ui::esc;

/// What the preview card shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    /// « APERÇU DE DESTINATION », « DESTINATION », « ARRIVÉE ».
    pub kicker: String,
    pub title: String,
    /// « 2 640 m · hors sentier 60 m · pente max 31° ».
    pub sub: String,
    /// « 1 h 12 » (empty on a refusal).
    pub duration: String,
    /// « arrivée ≈ 12:14 (heure simulée) ».
    pub arrival: String,
    /// « 4,8 km · D+ 620 m · D− 80 m · effort Z2 ».
    pub facts: String,
    pub has_trail: bool,
    pub has_off: bool,
    /// « sentier T2 ».
    pub trail_label: String,
    pub warnings: Vec<String>,
    /// The grey refusal (no destination is created).
    pub refusal: Option<String>,
    /// « Estimation simulée depuis l'état actuel · gestion auto » or
    /// « Estimation immédiate (≈) · simulation en cours ».
    pub note: String,
    /// A destination is active: « Remplacer la destination ».
    pub active: bool,
    /// « Aller ici » disabled with this reason (gear).
    pub go_disabled: Option<String>,
    /// « Aller au plus près ».
    pub nearest: bool,
    /// « Ajouter une étape ».
    pub can_step: bool,
    /// The card of an active pin (« Annuler la destination », « Retirer
    /// cette étape »): the stop index, `None` for the preview.
    pub pin_menu: Option<(usize, bool)>,
    /// The arrival card: « Revenir au départ ».
    pub arrival_card: bool,
    /// « Revenir au départ » variants `(same, other)` with their texts.
    pub back: Option<(String, Option<String>)>,
    /// « ⋯ »: ghost available (Prête), the card's name, the coordinates.
    pub menu_open: bool,
    pub ghost_ready: bool,
    pub fiche: Option<String>,
    pub coords: String,
    /// US-33 (S-3a): « Arrivée de nuit · ~19 h 40, coucher du soleil
    /// 17 h 24 — prévoyez une frontale » (amber banner, non-blocking).
    pub night: Option<String>,
}

/// Paris civil « 19 h 40 » of a Unix time, seconds.
fn paris_clock(unix_s: f64) -> String {
    let c = crate::fantome::tz::paris_civil(unix_s.round() as i64);
    crate::sun::format_hour_minute(c.h, c.mi)
}

/// US-33 (S-3a): the night-arrival banner, or `None` in daylight.
///
/// `arrival_s`: simulated arrival (Unix seconds); `sun`: sunrise and sunset
/// (Unix seconds) of the solar day of the arrival, from the ephemeris
/// (`None`: polar day or night, no banner). After the sunset the banner
/// gives the sunset; before the sunrise, the sunrise. `approx`: the time is
/// an immediate estimate (« ~ »), else a simulated one.
pub fn night_arrival_text(arrival_s: f64, sun: Option<(f64, f64)>, approx: bool) -> Option<String> {
    let (rise, set) = sun?;
    if !arrival_s.is_finite() {
        return None;
    }
    let mark = if approx { "~" } else { "" };
    let at = paris_clock(arrival_s);
    if arrival_s > set {
        Some(format!(
            "Arrivée de nuit · {mark}{at}, coucher du soleil {} — prévoyez une frontale",
            paris_clock(set)
        ))
    } else if arrival_s < rise {
        Some(format!(
            "Arrivée de nuit · {mark}{at}, lever du soleil {} — prévoyez une frontale",
            paris_clock(rise)
        ))
    } else {
        None
    }
}

fn button(attr: &str, label: &str, class: &str, disabled: Option<&str>) -> String {
    match disabled {
        Some(reason) => format!(
            r#"<button type="button" class="dc-btn {class}" data-dest="{attr}" aria-disabled="true" disabled title="{r}" aria-label="{l} · {r}">{l}</button>"#,
            l = esc(label),
            r = esc(reason),
        ),
        None => format!(
            r#"<button type="button" class="dc-btn {class}" data-dest="{attr}">{}</button>"#,
            esc(label)
        ),
    }
}

/// The glass preview card (250 × 170 on the mock-up).
pub fn preview_markup(v: &Preview) -> String {
    let mut body = String::new();
    body.push_str(&format!(
        r#"<div class="dc-head"><span class="dc-k">{}</span><button type="button" class="dc-x" data-dest="close" aria-label="Fermer l’aperçu (Échap)">×</button></div><p class="dc-t" id="dc-title">{}</p>"#,
        esc(&v.kicker),
        esc(&v.title)
    ));
    if !v.sub.is_empty() {
        body.push_str(&format!(r#"<p class="dc-sub">{}</p>"#, esc(&v.sub)));
    }
    if let Some(r) = &v.refusal {
        body.push_str(&format!(
            r#"<p class="dc-refusal" role="status" data-refusal="1">{}</p>"#,
            esc(r)
        ));
        return format!(
            r#"<div class="dc-card is-refused" role="dialog" aria-labelledby="dc-title">{body}</div>"#
        );
    }
    if !v.duration.is_empty() {
        body.push_str(&format!(
            r#"<p class="dc-eta"><span class="dc-dur" id="dc-dur">{}</span> <span class="dc-arr" id="dc-arr">{}</span></p>"#,
            esc(&v.duration),
            esc(&v.arrival)
        ));
    }
    if !v.facts.is_empty() {
        body.push_str(&format!(r#"<p class="dc-sub">{}</p>"#, esc(&v.facts)));
    }
    if v.has_trail || v.has_off {
        let mut legend = String::new();
        if v.has_trail {
            legend.push_str(&format!(
                r#"<span class="dc-lg"><i class="dc-solid"></i>{}</span>"#,
                esc(if v.trail_label.is_empty() {
                    "sentier"
                } else {
                    &v.trail_label
                })
            ));
        }
        if v.has_off {
            legend.push_str(
                r#"<span class="dc-lg"><i class="dc-dash"></i>hors sentier (ligne drapée)</span>"#,
            );
        }
        body.push_str(&format!(r#"<p class="dc-legend">{legend}</p>"#));
    }
    if let Some(n) = &v.night {
        body.push_str(&format!(
            r#"<p class="dc-night" role="status" data-night="1"><span class="dc-night-i" aria-hidden="true"></span>{}</p>"#,
            esc(n)
        ));
    }
    for w in &v.warnings {
        body.push_str(&format!(r#"<p class="dc-warn">{}</p>"#, esc(w)));
    }
    if !v.note.is_empty() {
        body.push_str(&format!(r#"<p class="dc-note">{}</p>"#, esc(&v.note)));
    }
    let mut buttons = String::new();
    if let Some((i, is_dest)) = v.pin_menu {
        if is_dest {
            buttons.push_str(&button(
                "cancel",
                "Annuler la destination",
                "dc-primary",
                None,
            ));
        } else {
            buttons.push_str(&format!(
                r#"<button type="button" class="dc-btn dc-primary" data-dest="remove-step" data-i="{i}">Retirer cette étape</button>"#
            ));
        }
    } else if !v.arrival_card {
        let go = if v.active {
            "Remplacer la destination"
        } else {
            "Aller ici"
        };
        buttons.push_str(&button("go", go, "dc-primary", v.go_disabled.as_deref()));
        if v.nearest {
            buttons.push_str(&button("nearest", "Aller au plus près", "", None));
        }
        if v.can_step {
            buttons.push_str(&button("step", "Ajouter une étape", "", None));
        }
    }
    if let Some((same, other)) = &v.back {
        buttons.push_str(&format!(
            r#"<button type="button" class="dc-btn" data-dest="back-same">Revenir au départ{}</button>"#,
            if other.is_some() {
                format!(" · même chemin {}", esc(same))
            } else {
                String::new()
            }
        ));
        if let Some(o) = other {
            buttons.push_str(&format!(
                r#"<button type="button" class="dc-btn" data-dest="back-other">Autre chemin {}</button>"#,
                esc(o)
            ));
        }
    }
    buttons.push_str(r#"<button type="button" class="dc-btn dc-more" data-dest="menu" aria-label="Plus d’actions" aria-haspopup="menu">⋯</button>"#);
    body.push_str(&format!(r#"<div class="dc-actions">{buttons}</div>"#));
    if v.arrival_card {
        body.push_str(r#"<p class="dc-note">Nouvelle destination : cliquez sur le terrain</p>"#);
    }
    if v.menu_open {
        let ghost = if v.ghost_ready {
            button("ghost", "Générer un fantôme (GPX)", "", None)
        } else {
            button(
                "ghost",
                "Générer un fantôme (GPX)",
                "",
                Some("Disponible avant le départ"),
            )
        };
        let fiche = v
            .fiche
            .as_ref()
            .map(|f| button("fiche", f, "", None))
            .unwrap_or_default();
        body.push_str(&format!(
            r#"<div class="dc-menu" role="menu">{ghost}{fiche}<button type="button" class="dc-btn" data-dest="coords" title="{c}">Copier les coordonnées</button></div>"#,
            c = esc(&v.coords)
        ));
    }
    format!(
        r#"<div class="dc-card{}" role="dialog" aria-labelledby="dc-title">{body}</div>"#,
        if v.active { " is-active" } else { "" }
    )
}

/// The destination line of the US-32 bar (§ 2.1, line 2): the pin icon,
/// the text (field `so-dest`), « Choisir sur la carte », × when active.
pub fn line_markup(active: bool, choosing: bool) -> String {
    let cancel = if active {
        r#"<button type="button" class="so-btn dl-x" data-dest="cancel" aria-label="Annuler la destination">×</button>"#
    } else {
        ""
    };
    format!(
        r#"<p class="so-dest" data-active="{active}"><span class="dl-pin" aria-hidden="true"></span><span class="dl-t" id="so-dest"></span><span class="dl-r" id="so-dest-r"></span><span class="dl-night" id="so-night" role="status"></span><button type="button" class="so-btn dl-choose" data-dest="choose" aria-pressed="{choosing}">{}</button>{cancel}</p>"#,
        if choosing {
            "Retour au coureur"
        } else {
            "Choisir sur la carte"
        }
    )
}

/// « Destination : aucune · cliquez sur le terrain », « Destination :
/// Lac de Cregüeña · 2,1 km · arrivée 12:14 », with the kept line.
pub fn line_text(name: Option<&str>, left: &str, arrival: &str, kept: bool) -> String {
    match name {
        None => "Destination : aucune · cliquez sur le terrain".to_string(),
        Some(n) if kept => format!("Destination : {n} · {}", super::guide::KEPT_LINE),
        Some(n) => {
            let mut parts = vec![format!("Destination : {n}")];
            if !left.is_empty() {
                parts.push(left.to_string());
            }
            if !arrival.is_empty() {
                parts.push(arrival.to_string());
            }
            parts.join(" · ")
        }
    }
}

/// The « Manuel | Autoplay » toggle replacing the US-32 badge; in the
/// autoplay the Autoplay segment reads « AUTOPLAY ×20 » on the accent.
pub fn toggle_markup(auto: bool, mult_text: &str) -> String {
    format!(
        r#"<span class="so-toggle" role="group" aria-label="Pilotage"><button type="button" class="so-seg{m}" data-so="manuel" aria-pressed="{pm}" title="Reprendre la main · Y ou direction">Manuel</button><button type="button" class="so-seg{a}" data-so="autoplay" aria-pressed="{auto}" title="Autoplay · Y" id="so-auto">{t}</button></span>"#,
        m = if auto { "" } else { " is-on" },
        pm = !auto,
        a = if auto { " is-on is-auto" } else { "" },
        t = if auto {
            format!("AUTOPLAY {}", esc(mult_text))
        } else {
            "Autoplay".to_string()
        },
    )
}

/// The effort block of the dock (§ 2.2): label, − / six notches / +, the
/// J / K keys next to it by hand, the triangle on the actual zone.
pub struct SliderView<'a> {
    pub target: u8,
    pub relance: bool,
    pub actual: u8,
    /// Bounds of each zone in bpm (« 128–141 »).
    pub bpm: [String; 5],
    /// Relance greyed (« Souffle en recharge (18 %) »: the text goes to
    /// the field `ef-rr`, the structure stays stable).
    pub relance_reason: Option<&'a str>,
    /// J / K drawn here (by hand).
    pub jk_here: bool,
    /// « Souffle vidé deux fois » : − highlighted.
    pub minus_hint: bool,
}

pub fn slider_markup(v: &SliderView<'_>) -> String {
    let mut notches = String::new();
    for z in 1..=5u8 {
        let n = Notch::Zone(z);
        let on = !v.relance && v.target == z;
        notches.push_str(&format!(
            r#"<button type="button" class="ef-n{on}{act}" id="rg-z{z}" data-ta="effort" data-v="{k}" style="--zc:{c}" aria-pressed="{on_b}" aria-label="Zone Z{z} · {bpm} bpm" title="Z{z} · {bpm} bpm"><span class="ef-l">Z{z}</span></button>"#,
            on = if on { " is-target" } else { "" },
            act = if v.actual == z { " is-actual" } else { "" },
            k = n.key(),
            c = zone_color(z),
            on_b = on,
            bpm = esc(&v.bpm[usize::from(z) - 1]),
        ));
    }
    let (rdis, rlabel) = match v.relance_reason {
        Some(r) => (
            r#" aria-disabled="true""#.to_string(),
            format!("Relance · {}", esc(r)),
        ),
        None => (
            r#" title="Relance jusqu’au Souffle vide""#.to_string(),
            "Relance".to_string(),
        ),
    };
    notches.push_str(&format!(
        r#"<button type="button" class="ef-n ef-relance{on}{dis}" id="ef-relance" data-ta="effort" data-v="relance" aria-pressed="{p}" aria-label="{rlabel}"{rdis}><span class="ef-l">Relance</span></button>"#,
        on = if v.relance { " is-target" } else { "" },
        dis = if v.relance_reason.is_some() {
            " is-off"
        } else {
            ""
        },
        p = v.relance,
    ));
    let jk = if v.jk_here {
        r#"<span class="ef-keys" id="ef-keys" aria-hidden="true"><kbd>J</kbd><kbd>K</kbd></span>"#
    } else {
        ""
    };
    format!(
        r#"<div class="rg-cell rg-zone ef" id="ef-block"><span class="td-k ef-head"><span id="rg-zhead"></span>{jk}<span class="ef-rr" id="ef-rr"></span></span><div class="ef-row"><button type="button" class="ef-pm{hint}" data-ta="effort-down" aria-label="Effort − un cran">−</button><div class="ef-notches" role="group" aria-label="Effort">{notches}</div><button type="button" class="ef-pm" data-ta="effort-up" aria-label="Effort + un cran">+</button></div><span class="rg-sub" id="rg-zsub"></span></div>"#,
        hint = if v.minus_hint { " is-hint" } else { "" },
    )
}

/// « Effort · cible Z2 », « Effort · Relance (Z3 + 1) ».
pub fn slider_head(target: u8, relance: bool) -> String {
    if relance {
        format!("Effort · Relance (Z{target} + 1)")
    } else {
        format!("Effort · cible Z{target}")
    }
}

/// The rail (132 × 256 on the mock-up): « ACTIONS · clic · 1 à la fois »
/// and the seven two-line buttons, with the ▾ list when open.
/// A ▾ list item: name, detail, available.
pub type ListItem = (String, String, bool);

pub fn rail_markup(buttons: &[Button], list: Option<(&str, &[ListItem])>) -> String {
    let mut out = String::from(
        r#"<div class="ar-head"><span class="ar-k">ACTIONS</span><span class="ar-r">clic · 1 à la fois</span></div>"#,
    );
    for b in buttons {
        let fill = b
            .progress
            .map(|f| {
                format!(
                    r#"<span class="ar-fill" style="width:{:.1}%"></span>"#,
                    f * 100.0
                )
            })
            .unwrap_or_default();
        let caret = if b.list {
            format!(
                r#"<button type="button" class="ar-caret" data-act="list" data-v="{}" aria-label="Liste {}"{}>▾</button>"#,
                b.key.key(),
                esc(&b.label),
                if b.enabled { "" } else { " disabled" }
            )
        } else {
            String::new()
        };
        let disabled = !b.enabled && !b.pins_water;
        out.push_str(&format!(
            r#"<div class="ar-item{busy}"><button type="button" class="ar-btn{dis}{amber}" data-act="{k}" id="ar-{k}" aria-label="{l} · {s}"{dattr}>{fill}<span class="ar-l">{l}</span><span class="ar-s">{s}</span></button>{caret}</div>"#,
            busy = if b.progress.is_some() { " is-busy" } else { "" },
            dis = if b.enabled { "" } else { " is-off" },
            amber = if b.amber { " is-amber" } else { "" },
            k = b.key.key(),
            l = esc(&b.label),
            s = esc(&b.state),
            dattr = if disabled {
                r#" aria-disabled="true""#
            } else {
                ""
            },
        ));
        if let Some((key, items)) = list {
            if key == b.key.key() {
                out.push_str(r#"<div class="ar-list" role="menu">"#);
                for (i, (name, sub, ok)) in items.iter().enumerate() {
                    out.push_str(&format!(
                        r#"<button type="button" class="ar-li" role="menuitem" data-act="item" data-k="{key}" data-i="{i}"{}><span>{}</span><span class="ar-s">{}</span></button>"#,
                        if *ok { "" } else { " disabled" },
                        esc(name),
                        esc(sub)
                    ));
                }
                out.push_str("</div>");
            }
        }
    }
    out
}

/// The confirmation of « Annuler » on a stop in progress.
pub fn cancel_markup(label: &str) -> String {
    format!(
        r#"<div class="ar-confirm" role="alertdialog"><span>{}</span><button type="button" class="dc-btn dc-primary" data-act="cancel-stop">Annuler</button><button type="button" class="dc-btn" data-act="keep-stop">Continuer</button></div>"#,
        esc(label)
    )
}
