//! The « Découvrir » panel (MockDecouverte): left edge, frosted glass,
//! filters on top (built once, their values synced), the result list
//! below (repainted when the routes, the filters or the sort change).
//! French typography: « 2 h 15 », « 9,8 km », « 1 280 m » (narrow no-break
//! spaces), « – » between bounds.

use super::places::{Place, PlaceKind};
use super::routes::{Filters, Route, RouteKind, SortKey, TimeSource, DESTINATION_KINDS};
use crate::multiplayer::ui::esc;
use crate::peaks::format_metres;
use crate::track_ui::{format_duration, format_km};
use crate::trails::Difficulty;

/// Accent of the page (routes drawn on the map, active controls).
pub const ACCENT: &str = "#FF7A3D";
/// Duration slider: minutes, 0 … 8 h by 15 min; 8 h means « no maximum ».
pub const DURATION_MAX_MIN: u32 = 480;
pub const DURATION_STEP_MIN: u32 = 15;
/// D+ max slider, metres; the top means « no limit ».
pub const ASCENT_MIN_M: u32 = 100;
pub const ASCENT_TOP_M: u32 = 2_500;
pub const ASCENT_STEP_M: u32 = 50;
/// Altitude max slider, metres; the top means « no limit ».
pub const ALTITUDE_MIN_M: u32 = 1_000;
pub const ALTITUDE_TOP_M: u32 = 3_500;
pub const ALTITUDE_STEP_M: u32 = 50;
/// Rows painted at most; the rest is counted.
pub const MAX_ROWS: usize = 50;
/// The « position actuelle » start in the select.
pub const POSITION_START: &str = "position";

/// The grades of the technicity filter.
pub const GRADES: [Difficulty; 6] = [
    Difficulty::T1,
    Difficulty::T2,
    Difficulty::T3,
    Difficulty::T4,
    Difficulty::T5,
    Difficulty::T6,
];

/// « 2 h », « 2 h 30 », « 45 min » (slider bounds).
pub fn format_hours_min(minutes: u32) -> String {
    if minutes < 60 {
        format!("{minutes}\u{a0}min")
    } else if minutes.is_multiple_of(60) {
        format!("{}\u{a0}h", minutes / 60)
    } else {
        format!("{}\u{a0}h\u{a0}{:02}", minutes / 60, minutes % 60)
    }
}

/// Text of the duration range: « 2 h – 5 h », « jusqu’à 3 h », « dès 2 h »,
/// « toutes ».
pub fn duration_range_text(min_min: u32, max_min: u32) -> String {
    match (min_min > 0, max_min < DURATION_MAX_MIN) {
        (false, false) => "toutes".to_string(),
        (false, true) => format!("jusqu’à {}", format_hours_min(max_min)),
        (true, false) => format!("dès {}", format_hours_min(min_min)),
        (true, true) => format!(
            "{}\u{a0}– {}",
            format_hours_min(min_min),
            format_hours_min(max_min)
        ),
    }
}

/// « 1 400 m », or « sans limite » at the top of the slider.
pub fn limit_text(value: u32, top: u32) -> String {
    if value >= top {
        "sans limite".to_string()
    } else {
        format_metres(f64::from(value))
    }
}

/// The slider values of `filters` (minutes and metres).
pub fn slider_values(filters: &Filters) -> (u32, u32, u32, u32) {
    let dmin = filters
        .duration_min_s
        .map_or(0, |s| (s / 60.0).round() as u32)
        .min(DURATION_MAX_MIN);
    let dmax = filters
        .duration_max_s
        .map_or(DURATION_MAX_MIN, |s| (s / 60.0).round() as u32)
        .min(DURATION_MAX_MIN);
    let up = filters
        .ascent_max_m
        .map_or(ASCENT_TOP_M, |m| m.round() as u32)
        .clamp(ASCENT_MIN_M, ASCENT_TOP_M);
    let alt = filters
        .altitude_max_m
        .map_or(ALTITUDE_TOP_M, |m| m.round() as u32)
        .clamp(ALTITUDE_MIN_M, ALTITUDE_TOP_M);
    (dmin, dmax, up, alt)
}

/// Text colour on a grade pill: dark on the light grades.
fn pill_ink(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Unrated | Difficulty::T1 => "#0B1018",
        _ => "#F3F5F7",
    }
}

/// The grade pill, US-19 colours; « non coté » when nothing is graded.
pub fn grade_pill(d: Difficulty) -> String {
    format!(
        r#"<span class="dc-grade" style="--c:{};--ink:{}">{}</span>"#,
        d.color(),
        pill_ink(d),
        d.grade().unwrap_or("non coté")
    )
}

/// A start of the select.
#[derive(Clone, Debug, PartialEq)]
pub struct StartOption {
    pub id: String,
    pub kind: PlaceKind,
    pub name: String,
}

impl StartOption {
    pub fn of(place: &Place) -> Self {
        Self {
            id: place.id.clone(),
            kind: place.kind,
            name: place.name.clone(),
        }
    }
}

/// The filters part, built once per list of starts; the values are synced
/// by the page afterwards (ids `dc-*`).
pub fn filters_markup(starts: &[StartOption]) -> String {
    let mut options = format!(r#"<option value="{POSITION_START}">Position actuelle</option>"#);
    for (kind, label) in [
        (PlaceKind::Refuge, "Refuges"),
        (PlaceKind::Parking, "Parkings"),
    ] {
        let mut group = String::new();
        for s in starts.iter().filter(|s| s.kind == kind) {
            group.push_str(&format!(
                r#"<option value="{}">{}</option>"#,
                esc(&s.id),
                esc(&s.name)
            ));
        }
        if !group.is_empty() {
            options.push_str(&format!(r#"<optgroup label="{label}">{group}</optgroup>"#));
        }
    }
    let mut grades = String::new();
    for d in GRADES {
        let g = d.grade().unwrap_or_default();
        grades.push_str(&format!(
            concat!(
                r#"<button type="button" class="dc-chip dc-tech" data-tech="{g}" aria-pressed="false" "#,
                r#"title="{label} et plus facile"><span class="dc-dot" style="--c:{color}"></span>{g}</button>"#
            ),
            g = g,
            label = esc(&d.label()),
            color = d.color(),
        ));
    }
    let kinds: String = RouteKind::ALL
        .iter()
        .map(|k| {
            format!(
                r#"<button type="button" class="dc-chip" data-kind="{}" aria-pressed="true">{}</button>"#,
                k.key(),
                k.label()
            )
        })
        .collect();
    let dests: String = DESTINATION_KINDS
        .iter()
        .map(|k| {
            format!(
                r#"<button type="button" class="dc-chip" data-dest="{}" aria-pressed="true">{}</button>"#,
                k.key(),
                k.label()
            )
        })
        .collect();
    format!(
        concat!(
            r#"<div class="dc-head"><h2 class="dc-title" id="dc-title">Découvrir</h2>"#,
            r#"<button type="button" class="dc-close" data-action="close" aria-label="Fermer Découvrir">×</button></div>"#,
            r#"<div class="dc-filters">"#,
            r#"<label class="dc-label" for="dc-start">Départ</label>"#,
            r#"<select id="dc-start" class="dc-select" data-control="start">{options}</select>"#,
            r#"<p id="dc-start-note" class="dc-note" hidden></p>"#,
            r#"<div class="dc-line"><span class="dc-label" id="dc-dur-label">Durée estimée</span><output id="dc-dur-value" class="dc-value"></output></div>"#,
            r#"<div class="dc-dual"><div class="dc-track"></div><div id="dc-dur-fill" class="dc-fill"></div>"#,
            r#"<input id="dc-dur-min" type="range" min="0" max="{dmax}" step="{dstep}" value="0" data-control="dur-min" aria-label="Durée minimale" />"#,
            r#"<input id="dc-dur-max" type="range" min="0" max="{dmax}" step="{dstep}" value="{dmax}" data-control="dur-max" aria-label="Durée maximale" /></div>"#,
            r#"<div class="dc-line"><label class="dc-label" for="dc-up">D+ max</label><output id="dc-up-value" class="dc-value" for="dc-up"></output></div>"#,
            r#"<input id="dc-up" class="dc-range" type="range" min="{umin}" max="{utop}" step="{ustep}" value="{utop}" data-control="up" />"#,
            r#"<span class="dc-label">Technicité max</span><div class="dc-chips" role="group" aria-label="Technicité max">{grades}</div>"#,
            r#"<div class="dc-line"><label class="dc-label" for="dc-alt">Altitude max</label><output id="dc-alt-value" class="dc-value" for="dc-alt"></output></div>"#,
            r#"<input id="dc-alt" class="dc-range" type="range" min="{amin}" max="{atop}" step="{astep}" value="{atop}" data-control="alt" />"#,
            r#"<span class="dc-label">Type</span><div class="dc-chips" role="group" aria-label="Type">{kinds}</div>"#,
            r#"<span class="dc-label">Destination</span><div class="dc-chips" role="group" aria-label="Destination">{dests}</div>"#,
            // US-29: « Point d'eau sur le parcours » (a source or a tap
            // within 15 m of the route, any potability).
            r#"<div class="dc-line dc-water"><span class="dc-label" id="dc-water-label">Point d’eau sur le parcours</span>"#,
            r#"<button type="button" id="dc-water" class="dc-switch" role="switch" data-water="1" aria-checked="false" aria-labelledby="dc-water-label" title="Source ou point d’eau à 15 m au plus de l’itinéraire"><span class="dc-knob"></span></button></div>"#,
            r#"</div><div id="dc-results" class="dc-results"></div>"#
        ),
        options = options,
        dmax = DURATION_MAX_MIN,
        dstep = DURATION_STEP_MIN,
        umin = ASCENT_MIN_M,
        utop = ASCENT_TOP_M,
        ustep = ASCENT_STEP_M,
        amin = ALTITUDE_MIN_M,
        atop = ALTITUDE_TOP_M,
        astep = ALTITUDE_STEP_M,
        grades = grades,
        kinds = kinds,
        dests = dests,
    )
}

/// Label of the duration filter for the time source.
pub fn duration_label(source: TimeSource) -> &'static str {
    match source {
        TimeSource::Profile => "Durée estimée (selon votre profil)",
        TimeSource::Tobler => "Durée estimée (générique, Tobler)",
    }
}

/// What the result list shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListState {
    /// The trails or the places are still loading.
    Loading,
    /// The start is not on the trail graph.
    NoStart,
    Ready,
}

/// Second line of a row: « 9,8 km · D+ 1 280 m · 2 950 m max · Aller-retour ».
pub fn row_detail(route: &Route) -> String {
    format!(
        "{} · D+ {} · {} max · {}",
        format_km(route.distance_m),
        format_metres(route.ascent_m.round()),
        format_metres(route.max_altitude_m.round()),
        route.kind.label()
    )
}

/// The result list.
pub fn results_markup(
    state: ListState,
    routes: &[Route],
    shown: &[usize],
    sort: SortKey,
    source: TimeSource,
    active: Option<usize>,
) -> String {
    results_markup_with_water(state, routes, &[], shown, sort, source, active)
}

/// The result list with the water points of each route (US-29, « 2 points
/// d'eau · dont 1 potabilité non garantie » on the row; `water[i]` for
/// `routes[i]`, empty: no water line).
pub fn results_markup_with_water(
    state: ListState,
    routes: &[Route],
    water: &[crate::physio::points_eau::RouteWater],
    shown: &[usize],
    sort: SortKey,
    source: TimeSource,
    active: Option<usize>,
) -> String {
    let mut html = String::new();
    match state {
        ListState::Loading => {
            return r#"<p class="dc-empty">Chargement des sentiers…</p>"#.to_string();
        }
        ListState::NoStart => {
            return r#"<p class="dc-empty">Aucun sentier à moins de 500 m de ce départ.</p>"#
                .to_string();
        }
        ListState::Ready => {}
    }
    if source == TimeSource::Tobler {
        html.push_str(concat!(
            r#"<div class="dc-tobler" role="note"><p><strong>Estimation générique (Tobler)</strong> — "#,
            r#"créez votre profil pour un temps personnalisé.</p>"#,
            r#"<button type="button" class="dc-btn" data-action="profil">Créer mon profil</button></div>"#
        ));
    }
    let count = match shown.len() {
        0 => "Aucun itinéraire".to_string(),
        1 => "1 itinéraire".to_string(),
        n => format!("{n} itinéraires"),
    };
    let sorts: String = SortKey::ALL
        .iter()
        .map(|k| {
            format!(
                r#"<option value="{}"{}>{}</option>"#,
                k.key(),
                if *k == sort { " selected" } else { "" },
                k.label()
            )
        })
        .collect();
    html.push_str(&format!(
        concat!(
            r#"<div class="dc-list-head"><span id="dc-count">{count}</span><span aria-hidden="true">·</span>"#,
            r#"<label for="dc-sort">tri :</label><select id="dc-sort" class="dc-sort" data-control="sort">{sorts}</select></div>"#
        ),
        count = count,
        sorts = sorts,
    ));
    if shown.is_empty() {
        html.push_str(concat!(
            r#"<p class="dc-empty">Aucun itinéraire ne passe tous les filtres. "#,
            r#"Élargissez la durée, le D+ ou l’altitude.</p>"#
        ));
        return html;
    }
    let basis = match source {
        TimeSource::Profile => "selon votre profil · zone 2 · temps de mouvement",
        TimeSource::Tobler => "estimation générique (Tobler) · temps de mouvement",
    };
    html.push_str(r#"<ul class="dc-list" role="list">"#);
    for (rank, &i) in shown.iter().take(MAX_ROWS).enumerate() {
        let r = &routes[i];
        let refuel = if r.time.refuel_needed {
            r#"<span class="dc-refuel">Ravitaillement nécessaire</span>"#
        } else {
            ""
        };
        let water_line = water
            .get(i)
            .map(|w| crate::physio::hydratation_ui::route_row_water(*w))
            .filter(|t| !t.is_empty())
            .map(|t| format!(r#"<span class="dc-water-n">{}</span>"#, esc(&t)))
            .unwrap_or_default();
        let partly = if r.partly_unrated {
            r#"<span class="dc-partly" title="Une partie du parcours n’est pas cotée">+ non coté</span>"#
        } else {
            ""
        };
        html.push_str(&format!(
            concat!(
                r#"<li class="dc-route{active}" data-route="{rank}" tabindex="0">"#,
                r#"<div class="dc-r1"><span class="dc-name">{name}</span><span class="dc-time">{time}</span></div>"#,
                r#"<div class="dc-r2"><span class="dc-detail">{detail}</span></div>"#,
                r#"<div class="dc-r3">{pill}{partly}{refuel}{water_line}</div>"#,
                r#"<div class="dc-r4"><span class="dc-basis">{basis}</span>"#,
                r#"<span class="dc-actions"><button type="button" class="dc-btn is-ghost" data-action="voir" data-route="{rank}">Voir</button>"#,
                r#"<button type="button" class="dc-btn" data-action="realiste" data-route="{rank}">Partir en Réaliste</button></span></div></li>"#
            ),
            active = if active == Some(rank) { " is-active" } else { "" },
            rank = rank,
            name = esc(&r.name),
            time = format_duration(r.time.seconds),
            detail = esc(&row_detail(r)),
            pill = grade_pill(r.difficulty),
            partly = partly,
            refuel = refuel,
            water_line = water_line,
            basis = basis,
        ));
    }
    html.push_str("</ul>");
    if shown.len() > MAX_ROWS {
        html.push_str(&format!(
            r#"<p class="dc-more">… et {} autres : affinez les filtres.</p>"#,
            shown.len() - MAX_ROWS
        ));
    }
    html.push_str(concat!(
        r#"<p class="dc-credit">Sentiers, cols, lacs et parkings : "#,
        r#"<a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener">© les contributeurs OpenStreetMap</a></p>"#
    ));
    html
}

/// Label of the destination on the map: « Pic d'Aneto · 3 404 m ».
pub fn destination_label(name: &str, altitude_m: Option<f64>) -> String {
    match altitude_m {
        Some(a) => format!("{name} · {}", format_metres(a.round())),
        None => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::routes::RouteTime;
    use super::*;

    fn route(source: TimeSource, refuel: bool) -> Route {
        Route {
            id: 0,
            kind: RouteKind::OutAndBack,
            dest: 0,
            dest_kind: PlaceKind::Peak,
            dest_name: "Pico <Aneto>".into(),
            name: "Pico <Aneto>".into(),
            legs: Vec::new(),
            out_legs: 0,
            distance_m: 9_800.0,
            ascent_m: 1_280.0,
            descent_m: 1_280.0,
            max_altitude_m: 3_404.0,
            difficulty: Difficulty::T4,
            partly_unrated: true,
            time: RouteTime {
                seconds: 4.0 * 3600.0 + 40.0 * 60.0,
                source,
                refuel_needed: refuel,
                ..RouteTime::default()
            },
        }
    }

    #[test]
    fn french_formats() {
        assert_eq!(format_hours_min(120), "2\u{a0}h");
        assert_eq!(format_hours_min(150), "2\u{a0}h\u{a0}30");
        assert_eq!(format_hours_min(45), "45\u{a0}min");
        assert_eq!(duration_range_text(120, 300), "2\u{a0}h\u{a0}– 5\u{a0}h");
        assert_eq!(duration_range_text(0, 180), "jusqu’à 3\u{a0}h");
        assert_eq!(duration_range_text(120, 480), "dès 2\u{a0}h");
        assert_eq!(duration_range_text(0, 480), "toutes");
        assert_eq!(limit_text(1_400, ASCENT_TOP_M), "1\u{202f}400\u{202f}m");
        assert_eq!(limit_text(2_500, ASCENT_TOP_M), "sans limite");
        let r = route(TimeSource::Profile, false);
        assert_eq!(
            row_detail(&r),
            "9,8\u{a0}km · D+ 1\u{202f}280\u{202f}m · 3\u{202f}404\u{202f}m max · Aller-retour"
        );
        assert_eq!(
            destination_label("Pic d'Aneto", Some(3_404.0)),
            "Pic d'Aneto · 3\u{202f}404\u{202f}m"
        );
    }

    #[test]
    fn slider_values_follow_the_filters() {
        assert_eq!(
            slider_values(&Filters::default()),
            (0, DURATION_MAX_MIN, ASCENT_TOP_M, ALTITUDE_TOP_M)
        );
        let f = Filters {
            duration_min_s: Some(7_200.0),
            duration_max_s: Some(18_000.0),
            ascent_max_m: Some(1_400.0),
            altitude_max_m: Some(2_800.0),
            ..Filters::default()
        };
        assert_eq!(slider_values(&f), (120, 300, 1_400, 2_800));
    }

    #[test]
    fn grade_pills_use_the_us19_colours() {
        assert!(grade_pill(Difficulty::T2).contains("--c:#2F7FBF"));
        assert!(grade_pill(Difficulty::T3).contains("--c:#D6453D"));
        assert!(grade_pill(Difficulty::T4).contains("--c:#6B3FA0"));
        assert!(grade_pill(Difficulty::T1).contains("--ink:#0B1018"));
        assert!(grade_pill(Difficulty::Unrated).contains(">non coté<"));
        let html = filters_markup(&[]);
        for d in GRADES {
            assert!(html.contains(&format!("--c:{}", d.color())));
        }
    }

    #[test]
    fn filters_list_the_starts_by_kind() {
        let starts = vec![
            StartOption {
                id: "refuge:way/1".into(),
                kind: PlaceKind::Refuge,
                name: "Refugio de la Renclusa".into(),
            },
            StartOption {
                id: "parking:way/2".into(),
                kind: PlaceKind::Parking,
                name: "Parking <Llanos>".into(),
            },
        ];
        let html = filters_markup(&starts);
        assert!(html.contains(r#"<option value="position">Position actuelle</option>"#));
        assert!(html.contains(r#"<optgroup label="Refuges"><option value="refuge:way/1">Refugio de la Renclusa</option></optgroup>"#));
        assert!(html.contains("Parking &lt;Llanos&gt;"));
        // US-29: the « point d'eau » filter, off by default.
        assert!(html.contains("Point d’eau sur le parcours"));
        assert!(html.contains(r#"data-water="1" aria-checked="false""#));
    }

    #[test]
    fn rows_say_where_the_time_comes_from() {
        let routes = vec![route(TimeSource::Profile, true)];
        let html = results_markup(
            ListState::Ready,
            &routes,
            &[0],
            SortKey::Time,
            TimeSource::Profile,
            Some(0),
        );
        assert!(html.contains("1 itinéraire"));
        assert!(html.contains("Pico &lt;Aneto&gt;"));
        assert!(html.contains("4\u{a0}h\u{a0}40"));
        assert!(html.contains("Ravitaillement nécessaire"));
        assert!(html.contains("selon votre profil · zone 2 · temps de mouvement"));
        assert!(html.contains("dc-route is-active"));
        assert!(html.contains(r#"data-action="voir""#));
        assert!(html.contains("Partir en Réaliste"));
        assert!(!html.contains("Tobler"));
        let routes = vec![route(TimeSource::Tobler, false)];
        let html = results_markup(
            ListState::Ready,
            &routes,
            &[0],
            SortKey::Distance,
            TimeSource::Tobler,
            None,
        );
        assert!(html.contains("Estimation générique (Tobler)"));
        assert!(html.contains(r#"data-action="profil""#));
        assert!(html.contains(r#"<option value="distance" selected>"#));
        assert!(!html.contains("Ravitaillement"));
        let none = results_markup(
            ListState::Ready,
            &routes,
            &[],
            SortKey::Time,
            TimeSource::Tobler,
            None,
        );
        assert!(none.contains("Aucun itinéraire ne passe tous les filtres"));
        assert!(results_markup(
            ListState::Loading,
            &[],
            &[],
            SortKey::Time,
            TimeSource::Profile,
            None
        )
        .contains("Chargement"));
    }

    #[test]
    fn rows_show_the_water_points() {
        use crate::physio::points_eau::RouteWater;
        let routes = vec![route(TimeSource::Profile, false)];
        let w = [RouteWater {
            points: 2,
            non_guaranteed: 1,
        }];
        let html = results_markup_with_water(
            ListState::Ready,
            &routes,
            &w,
            &[0],
            SortKey::Time,
            TimeSource::Profile,
            None,
        );
        assert!(html.contains("2 points d’eau · dont 1 potabilité non garantie"));
        let plain = results_markup(
            ListState::Ready,
            &routes,
            &[0],
            SortKey::Time,
            TimeSource::Profile,
            None,
        );
        assert!(!plain.contains("point"));
        assert_eq!(
            plain,
            results_markup_with_water(
                ListState::Ready,
                &routes,
                &[RouteWater::default()],
                &[0],
                SortKey::Time,
                TimeSource::Profile,
                None
            )
        );
    }
}
