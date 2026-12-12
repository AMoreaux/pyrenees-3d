//! « Matériel technique » (US-34) on screen: the Sac's section under
//! Vêtements (three fixed rows, « Emporté », masses marked « hypothèse »,
//! state and gestures in a run, « Masse du sac … dont matériel … », the
//! followed itinerary's hint), the persistent blocking pill (top centre,
//! accent border), the approach, « Crampons sur le rocher » and freeze
//! pills, the bilan's « Matériel » rows, the Découvrir badge and the help
//! text. French typography: thin no-break spaces, decimal comma. Every
//! gesture is a button (mouse and Tab): no new key.

use super::materiel::{
    absent_text, block_title, duration_text, gestures_for, gestures_label, items_text, kg_text,
    GearRun, Gesture, Item, Label, MaterielSac, Missing, RouteNeed,
};
use super::sac_ui::format_mass;
use crate::sortie::text::{comma, hms, km};
use crate::sortie::ui::esc;

/// The badge text of the masses.
pub const HYPOTHESIS: &str = "masses : hypothèses";
/// One row of the section as the panel shows it.
fn row(item: Item, sac: &MaterielSac, run: Option<&GearRun>, paused: bool) -> String {
    let r = sac.get(item);
    let place = run.map_or("au sac", |g| g.place(item));
    let meta = if r.emporte {
        let usages = r
            .usages
            .map(|u| format!(" · {}", u.text()))
            .unwrap_or_default();
        format!(
            "{}\u{202f}kg · {}{usages}",
            comma(r.masse_kg, 2),
            if run.is_some() { place } else { "emporté" }
        )
    } else {
        format!("{}\u{202f}kg · non emporté", comma(r.masse_kg, 2))
    };
    // The gesture button in a run.
    let gesture = run.filter(|_| r.emporte).map(|g| {
        let (gs, label) = match item {
            Item::Crampons if g.equip.crampons => (Gesture::Dechausser, "Déchausser"),
            Item::Crampons => (Gesture::Chausser, "Chausser"),
            Item::Piolet if g.equip.piolet => (Gesture::RangerPiolet { batons: false }, "Ranger"),
            Item::Piolet => (Gesture::SortirPiolet, "Sortir"),
            Item::Batons if g.equip.batons => (Gesture::RangerBatons, "Ranger"),
            Item::Batons => (Gesture::SortirBatons, "Sortir"),
        };
        let off = paused || g.busy() || g.check(gs).is_err();
        let title = if paused {
            "En pause : reprenez (Espace)".to_string()
        } else if g.busy() {
            "Un geste est en cours".to_string()
        } else if item == Item::Batons && g.equip.piolet {
            "Le piolet est en main".to_string()
        } else {
            format!("{} d’arrêt", duration_text(gs.duration_s()))
        };
        format!(
            r#"<button type="button" class="sac-btn mat-go{primary}" data-sac="mat-gesture" data-v="{key}"{dis} title="{title}">{label} · {d}</button>"#,
            primary = if matches!(gs, Gesture::Chausser) { " sac-primary" } else { "" },
            key = gs.key(),
            dis = if off { " disabled" } else { "" },
            d = duration_text(gs.duration_s()),
        )
    });
    let mass = if run.is_some() {
        String::new()
    } else {
        format!(
            r#"<label class="mat-mass"><input id="sac-mat-{k}" class="sac-in mat-in" inputmode="decimal" value="{v}" aria-label="Masse {t} (kg, hypothèse)" /><span class="sac-dim">kg</span></label>"#,
            k = item.key(),
            v = comma(r.masse_kg, 2),
            t = esc(item.title()),
        )
    };
    format!(
        r#"<div class="sac-item mat-row{on}" data-item="{k}"><div class="sac-it"><p class="sac-name">{name}</p><!--cat:m:{k}--><p class="sac-meta" id="sac-mat-{k}-meta">{meta}</p></div>{mass}{gesture}<button type="button" class="sac-switch" role="switch" data-sac="mat-toggle" data-v="{k}" aria-checked="{c}" aria-label="Emporté : {t}" title="Emporté"{lock}><span class="sac-knob"></span></button></div>"#,
        on = if r.emporte { " is-on" } else { "" },
        k = item.key(),
        t = esc(item.title()),
        // US-38: the product of a catalogue copy.
        name = esc(&crate::catalogue::ui::item_title(item, sac)),
        gesture = gesture.unwrap_or_default(),
        c = r.emporte,
        // The run's gear is a snapshot: the switch waits for the next run.
        lock = if run.is_some() {
            r#" disabled title="Pour la prochaine sortie""#
        } else {
            ""
        },
    )
}

/// The followed itinerary in the Sac: `(name, badge, hint lines)`.
pub type RouteHint = (String, Option<&'static str>, Vec<String>);

/// What the section shows.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterielPanel<'a> {
    pub sac: &'a MaterielSac,
    /// The run's gear (gesture buttons, « aux pieds / en main »).
    pub run: Option<&'a GearRun>,
    pub paused: bool,
    /// The followed itinerary: `(name, badge, hint lines)`.
    pub route: Option<(&'a str, Option<&'static str>, Vec<String>)>,
    pub error: Option<&'a str>,
}

/// The « Matériel technique » section (goes under the Vêtements column).
pub fn section_markup(v: &MaterielPanel<'_>) -> String {
    let rows: String = Item::ALL
        .iter()
        .map(|&i| row(i, v.sac, v.run, v.paused))
        .collect();
    let route = match &v.route {
        Some((name, badge, lines)) => {
            let badge = badge
                .map(|b| format!(r#" <span class="mat-badge">{}</span>"#, esc(b)))
                .unwrap_or_default();
            let lines: String = lines
                .iter()
                .map(|l| format!(r#"<p class="sac-note">{}</p>"#, esc(l)))
                .collect();
            format!(
                r#"<div class="mat-route"><p class="sac-k">Itinéraire suivi</p><p class="mat-rname">{}{badge}</p>{lines}<p class="sac-dim mat-foot">Pente du terrain lissée sur 25&#8239;m · seuils : hypothèses designer</p></div>"#,
                esc(name)
            )
        }
        None => String::new(),
    };
    let error = v
        .error
        .map(|e| format!(r#"<p class="sac-err" role="alert">{}</p>"#, esc(e)))
        .unwrap_or_default();
    format!(
        r#"<section class="sac-mat" aria-label="Matériel technique"><div class="mat-head"><h3 class="sac-h">Matériel technique</h3><span class="mat-hyp" title="Masses proposées : hypothèses designer, à saisir">{HYPOTHESIS}</span></div>{rows}{error}{route}</section>"#
    )
}

/// Inserts the section at the end of the Vêtements column of the Sac
/// panel (the US-31 markup is not changed).
pub fn add_to_panel(panel: &str, section: &str) -> String {
    let marker = r#"<section class="sac-col sac-vet" aria-label="Vêtements">"#;
    let Some(start) = panel.find(marker) else {
        return panel.to_string();
    };
    match panel[start..].find("</section>") {
        Some(end) => {
            let at = start + end;
            format!("{}{}{}", &panel[..at], section, &panel[at..])
        }
        None => panel.to_string(),
    }
}

/// « 3,9 kg dont matériel 1,8 kg » (the Sac's mass line), or the Sac
/// alone when nothing is carried.
pub fn mass_line(sac_g: f64, gear_g: f64) -> String {
    if gear_g > 0.0 {
        format!(
            "{} dont matériel {}",
            format_mass(sac_g + gear_g),
            kg_text(gear_g)
        )
    } else {
        format_mass(sac_g)
    }
}

/// The persistent blocking pill (top centre, accent border, `role=alert`).
pub fn block_pill_markup(
    missing: Missing,
    class: super::materiel::Class,
    label: Label,
    theta_deg: f64,
    gear: &GearRun,
) -> String {
    let title = block_title(missing, class, label, theta_deg);
    let absent = gear.absent(missing);
    let (line, buttons) = if absent.is_empty() {
        let gs = gestures_for(missing, gear.equip);
        (
            "Pas refusé · demi-tour possible · le matériel est dans le Sac".to_string(),
            format!(
                r#"<button type="button" class="mat-btn mat-primary" data-mat="gesture" data-v="{}">{}</button><button type="button" class="mat-btn" data-mat="sac">Ouvrir le Sac</button>"#,
                gs.iter().map(|g| g.key()).collect::<Vec<_>>().join(","),
                esc(&gestures_label(&gs))
            ),
        )
    } else {
        (
            absent_text(&absent),
            r#"<button type="button" class="mat-btn" data-mat="sac">Ouvrir le Sac</button>"#
                .to_string(),
        )
    };
    format!(
        r#"<div class="mat-pill is-block" role="alert"><p class="mat-t"><span class="mat-warn" aria-hidden="true">▲</span>{}</p><p class="mat-l">{}</p><div class="mat-b">{}<span class="mat-persist">persistant</span></div></div>"#,
        esc(&title),
        esc(&line),
        buttons
    )
}

/// A pill with one gesture button (approach, « Crampons sur le rocher »,
/// freeze): `gs` empty → no button.
pub fn gesture_pill_markup(title: &str, line: Option<&str>, gs: &[Gesture]) -> String {
    let button = if gs.is_empty() {
        String::new()
    } else {
        format!(
            r#"<button type="button" class="mat-btn mat-primary" data-mat="gesture" data-v="{}">{}</button>"#,
            gs.iter().map(|g| g.key()).collect::<Vec<_>>().join(","),
            esc(&gestures_label(gs))
        )
    };
    let line = line
        .map(|l| format!(r#"<p class="mat-l">{}</p>"#, esc(l)))
        .unwrap_or_default();
    format!(
        r#"<div class="mat-pill" role="status"><p class="mat-t">{}</p>{line}<div class="mat-b">{button}<button type="button" class="mat-btn" data-mat="sac">Ouvrir le Sac</button></div></div>"#,
        esc(title)
    )
}

/// « Crampons sur le rocher ».
pub const ROCK_TITLE: &str = "Crampons sur le rocher";
/// The freeze pill (by hand).
pub const FREEZE_TITLE: &str = "Le sol gèle · progression précaire";

/// The bilan's « Matériel » grandeur.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MaterielBilan {
    /// Carried items (names) and their mass, g.
    pub items: Vec<String>,
    pub mass_g: f64,
    pub crampons_s: f64,
    /// `(t s, label, duration s)`.
    pub gestures: Vec<(u32, String, f64)>,
    pub precarious_s: f64,
    /// `(t s, place, cause)`.
    pub blocks: Vec<(u32, String, String)>,
}

/// Rows of the bilan section `(label, value)`.
pub fn bilan_rows(b: &MaterielBilan) -> Vec<(&'static str, String)> {
    let gestures = if b.gestures.is_empty() {
        "aucun".to_string()
    } else {
        b.gestures
            .iter()
            .map(|(t, l, d)| format!("{} {} ({})", hms(*t), l, duration_text(*d)))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let blocks = if b.blocks.is_empty() {
        "aucun".to_string()
    } else {
        b.blocks
            .iter()
            .map(|(t, place, cause)| format!("{} · {} · {}", hms(*t), place, cause))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    vec![
        (
            "Matériel emporté",
            if b.items.is_empty() {
                "aucun".to_string()
            } else {
                format!("{} ({})", b.items.join(", "), kg_text(b.mass_g))
            },
        ),
        ("Temps en crampons", hms(b.crampons_s.round() as u32)),
        ("Gestes", gestures),
        (
            "Progression précaire",
            if b.precarious_s > 0.0 {
                hms(b.precarious_s.round() as u32)
            } else {
                "jamais".to_string()
            },
        ),
        ("Blocages", blocks),
    ]
}

/// The bilan section (after Thermique).
pub fn bilan_markup(b: &MaterielBilan) -> String {
    let rows: String = bilan_rows(b)
        .iter()
        .map(|(k, v)| format!("<dt>{}</dt><dd>{}</dd>", esc(k), esc(v)))
        .collect();
    format!(r#"<section class="so-sec so-mat"><h3>Matériel (US-34)</h3><dl>{rows}</dl></section>"#)
}

/// « à 6,1 km · 3 120 m ».
pub fn place_text(d_m: f64, h_m: f64) -> String {
    format!("à {} · {:.0}\u{202f}m", km(d_m), h_m)
}

/// The badge and the amber line of a Découvrir row.
pub fn discover_badge_markup(need: RouteNeed, sac: &MaterielSac) -> String {
    let Some(badge) = need.badge() else {
        return String::new();
    };
    let missing = need.missing_items(sac);
    let line = if missing.is_empty() {
        String::new()
    } else {
        format!(
            r#"<span class="dc-mat-miss" title="Ajouter au Sac : {}">Matériel manquant dans le Sac</span>"#,
            esc(&items_text(&missing))
        )
    };
    format!(
        r#"<span class="dc-mat"><span class="dc-mat-badge" data-need="{}">{}</span>{line}</span>"#,
        need.max().key(),
        esc(badge)
    )
}

/// Inserts each row's badge into the Découvrir result list: at the start
/// of the third line of the row `data-route="<rank>"` (`badges[k] = (rank,
/// markup)`).
pub fn add_discover_badges(list: &str, badges: &[(usize, String)]) -> String {
    let mut out = list.to_string();
    for (rank, html) in badges.iter().filter(|(_, h)| !h.is_empty()) {
        let needle = r#"<li class="dc-route"#;
        let mut from = 0;
        let mut at = None;
        while let Some(k) = out[from..].find(needle) {
            let li = from + k;
            let end = out[li..].find('>').map_or(out.len(), |e| li + e);
            if out[li..end].contains(&format!(r#"data-route="{rank}""#)) {
                at = Some(end);
                break;
            }
            from = end;
        }
        let Some(li_end) = at else { continue };
        let marker = r#"<div class="dc-r3">"#;
        if let Some(k) = out[li_end..].find(marker) {
            let pos = li_end + k + marker.len();
            out.insert_str(pos, html);
        }
    }
    out
}

/// The Découvrir filter « Matériel technique : aucun / crampons / crampons
/// et piolet » (chips, strict, decision 6.7), inserted after the water
/// filter.
pub fn add_gear_filter(filters: &str, current: super::materiel::GearFilter) -> String {
    use super::materiel::GearFilter;
    let chips: String = GearFilter::ALL
        .iter()
        .map(|f| {
            format!(
                r#"<button type="button" class="dc-chip" data-gear="{}" aria-pressed="{}">{}</button>"#,
                f.key(),
                *f == current,
                f.label()
            )
        })
        .collect();
    let block = format!(
        r#"<span class="dc-label" id="dc-gear-label">Matériel technique</span><div class="dc-chips dc-gear" role="group" aria-labelledby="dc-gear-label">{chips}</div>"#
    );
    // US-33: in the « Eau et matériel » section when there is one.
    if let Some(at) = filters.find("<!--dc-gear-->") {
        return format!("{}{}{}", &filters[..at], block, &filters[at..]);
    }
    match filters.find(r#"</div><div id="dc-results""#) {
        Some(at) => format!("{}{}{}", &filters[..at], block, &filters[at..]),
        None => filters.to_string(),
    }
}

/// The ghost's mini-summary: « Ajouter au Sac : crampons, piolet » (opens
/// the Sac) instead of a new threshold.
pub fn ghost_add_markup(items: &[Item]) -> String {
    if items.is_empty() {
        return String::new();
    }
    format!(
        r#"<p class="fg-mat"><button type="button" class="so-btn" data-mat="sac">Ajouter au Sac : {}</button></p>"#,
        esc(&items_text(items))
    )
}

#[cfg(test)]
mod tests {
    use super::super::materiel::{Class, Equip};
    use super::*;

    fn gear(items: &[Item]) -> GearRun {
        let mut sac = MaterielSac::default();
        for &i in items {
            sac.get_mut(i).emporte = true;
        }
        GearRun::new(sac)
    }

    #[test]
    fn section_rows_hypothesis_and_switches() {
        let mut sac = MaterielSac::default();
        sac.crampons.emporte = true;
        let html = section_markup(&MaterielPanel {
            sac: &sac,
            run: None,
            paused: false,
            route: None,
            error: None,
        });
        for t in [
            "Matériel technique",
            "Crampons (paire)",
            "Piolet",
            "Bâtons (paire)",
            "masses : hypothèses",
            r#"data-sac="mat-toggle" data-v="crampons" aria-checked="true""#,
            r#"data-sac="mat-toggle" data-v="piolet" aria-checked="false""#,
            "0,90\u{202f}kg · emporté",
            "0,50\u{202f}kg · non emporté",
            r#"id="sac-mat-batons""#,
        ] {
            assert!(html.contains(t), "{t}");
        }
        // In a run: state and gesture buttons, no mass field.
        let mut g = gear(&[Item::Crampons, Item::Piolet, Item::Batons]);
        g.equip.batons = true;
        let html = section_markup(&MaterielPanel {
            sac: &g.sac.clone(),
            run: Some(&g),
            paused: false,
            route: Some((
                "Pic d'Aneto par le Portillón",
                Some("Crampons + piolet"),
                vec!["Glacier : crampons au-delà de 10°".into()],
            )),
            error: None,
        });
        assert!(html.contains("Chausser · 2\u{a0}min"));
        assert!(html.contains("Sortir · 15\u{a0}s"));
        assert!(html.contains("Ranger · 15\u{a0}s"));
        assert!(html.contains("0,40\u{202f}kg · en main"));
        assert!(html.contains("Itinéraire suivi"));
        assert!(html.contains("Crampons + piolet"));
        assert!(!html.contains(r#"id="sac-mat-crampons""#));
        let panel = r#"<div class="sac-cols"><section class="sac-col sac-vet" aria-label="Vêtements"><h3 class="sac-h">Vêtements</h3>X</section><section class="sac-col sac-alim" aria-label="Alimentation"></section></div>"#;
        let merged = add_to_panel(panel, "<section class=\"sac-mat\"></section>");
        assert!(merged.contains(
            "X<section class=\"sac-mat\"></section></section><section class=\"sac-col sac-alim\""
        ));
    }

    #[test]
    fn mass_line_of_the_sac() {
        assert_eq!(
            mass_line(2_100.0, 1_800.0),
            "3,9\u{202f}kg dont matériel 1,8\u{202f}kg"
        );
        assert_eq!(mass_line(2_100.0, 0.0), "2,1\u{202f}kg");
    }

    #[test]
    fn blocking_pill_titles_and_line_two() {
        let g = gear(&[Item::Crampons, Item::Piolet]);
        let html = block_pill_markup(Missing::Both, Class::Glacier, Label::Glacier, 31.2, &g);
        assert!(html.contains("Crampons et piolet requis · glacier 31°"));
        assert!(html.contains("Chausser et sortir le piolet · 2\u{a0}min\u{a0}15"));
        assert!(html.contains("Ouvrir le Sac"));
        assert!(html.contains("demi-tour possible"));
        let none = gear(&[]);
        let html = block_pill_markup(
            Missing::Crampons,
            Class::Glacier,
            Label::Glacier,
            14.0,
            &none,
        );
        assert!(html.contains("Crampons requis · glacier 14°"));
        assert!(html.contains("Pas de crampons dans le Sac · faites demi-tour"));
        assert!(!html.contains("data-mat=\"gesture\""));
        let mut on = gear(&[Item::Crampons]);
        on.equip = Equip {
            crampons: true,
            ..Equip::default()
        };
        let html = block_pill_markup(Missing::Piolet, Class::Snow, Label::Neve, 34.0, &on);
        assert!(html.contains("Piolet requis · neige 34°"));
        assert!(html.contains("Pas de piolet dans le Sac"));
    }

    #[test]
    fn discover_badges_filter_chips_and_ghost_button() {
        use super::super::materiel::{GearFilter, Need, RouteNeed};
        let list = r#"<ul><li class="dc-route" data-route="0" tabindex="0"><div class="dc-r3"><span>T2</span></div></li><li class="dc-route is-active" data-route="1" tabindex="0"><div class="dc-r3"><span>T4</span></div></li></ul>"#;
        let need = RouteNeed {
            always: Need::Piolet,
            weather: Need::Piolet,
        };
        let badge = discover_badge_markup(need, &MaterielSac::default());
        let html = add_discover_badges(list, &[(1, badge)]);
        let row1 = &html[html.find(r#"data-route="1""#).unwrap()..];
        assert!(row1.contains("Crampons + piolet"));
        assert!(row1.contains("Matériel manquant dans le Sac"));
        assert!(!html[..html.find(r#"data-route="1""#).unwrap()].contains("Crampons"));
        let filters = r#"<div class="dc-filters"><span>x</span></div><div id="dc-results" class="dc-results"></div>"#;
        let html = add_gear_filter(filters, GearFilter::Aucun);
        assert!(html.contains("Matériel technique"));
        assert!(html.contains(r#"data-gear="aucun" aria-pressed="true""#));
        assert!(html.contains(r#"data-gear="crampons-piolet" aria-pressed="false""#));
        assert!(html.contains("Crampons et piolet"));
        let add = ghost_add_markup(&[Item::Crampons, Item::Piolet]);
        assert!(
            add.contains("Ajouter au Sac : crampons, piolet") && add.contains(r#"data-mat="sac""#)
        );
        assert!(ghost_add_markup(&[]).is_empty());
    }

    #[test]
    fn gear_alert_dialog_and_no_new_key() {
        use crate::sortie::sim::AlertKind;
        use crate::sortie::ui::alert_markup;
        let absent = AlertKind::GearMissing {
            missing: Missing::Crampons,
            class: Class::Glacier,
            label: Label::Glacier,
            deg: 14,
            at_m: 6_100,
            in_sac: false,
        };
        let html = alert_markup(absent, 9_660);
        assert!(html.contains("Reprendre la main"));
        assert!(html.contains("Terminer la sortie"));
        assert!(!html.contains("alert-continue"));
        let html = alert_markup(
            AlertKind::GearMissing {
                missing: Missing::Crampons,
                class: Class::Glacier,
                label: Label::Glacier,
                deg: 14,
                at_m: 6_100,
                in_sac: true,
            },
            9_660,
        );
        assert!(html.contains("Chausser (2 min)") && html.contains("alert-continue"));
        // Every gesture is a button: pills and Sac rows carry no shortcut.
        let g = gear(&[Item::Crampons, Item::Piolet]);
        for h in [
            block_pill_markup(Missing::Both, Class::Glacier, Label::Glacier, 31.0, &g),
            gesture_pill_markup(ROCK_TITLE, None, &[Gesture::Dechausser]),
        ] {
            assert!(h.contains("<button type=\"button\""));
            assert!(!h.contains("<kbd>") && !h.contains("accesskey"));
        }
    }

    #[test]
    fn bilan_rows_of_the_gear() {
        let b = MaterielBilan {
            items: vec!["crampons".into(), "piolet".into(), "bâtons".into()],
            mass_g: 1_800.0,
            crampons_s: 3_600.0,
            gestures: vec![(5_400, "Chausser".into(), 120.0)],
            precarious_s: 0.0,
            blocks: vec![(
                9_660,
                "à 6,1\u{202f}km · 3 120\u{202f}m".into(),
                "crampons requis (glacier 14°)".into(),
            )],
        };
        let html = bilan_markup(&b);
        assert!(html.contains("Matériel (US-34)"));
        assert!(html.contains("crampons, piolet, bâtons (1,8\u{202f}kg)"));
        assert!(html.contains("1:00:00"));
        assert!(html.contains("1:30:00 Chausser (2\u{a0}min)"));
        assert!(html.contains("crampons requis (glacier 14°)"));
        assert!(html.contains("jamais"));
    }
}
