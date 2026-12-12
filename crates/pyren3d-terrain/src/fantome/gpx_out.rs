//! Dedicated GPX 1.1 writer of the ghost (US-32, « Marquage des métadonnées
//! GPX »). The `gpx` crate does not write `<extensions>`, hence this small
//! serializer.
//!
//! The layout is the spec sample, byte for byte: two-space indentation, `\n`
//! line endings, a trailing newline after `</gpx>`, UTF-8 without BOM. One
//! `<trkseg>`; one `<trkpt>` per simulated second, `lat` / `lon` to 10⁻⁶,
//! `<ele>` to 0,1 m, `<time>` in UTC with the `Z` suffix. The heart rate
//! (`gpxtpx:hr`, TrackPointExtension v1) is written only when the user asked
//! for it; without it the file carries neither the `gpxtpx` namespace, nor
//! its `schemaLocation` pair, nor any `<extensions>` in the points.
//!
//! Size: the indented sample layout costs about 247 bytes per point with the
//! heart rate, so a 24 h ghost (86 401 points) would exceed
//! [`crate::gpx::MAX_GPX_BYTES`] and could not be re-imported. When the
//! indented file could exceed that limit, each `<trkpt>` is written on a
//! single line instead (same elements, same order, no inner indentation).
//!
//! The description carries no physiological value (D32-23): the API takes
//! only the origin of the profile and its modification date.

use super::tz::{date_fr, iso_utc, paris_civil, push_iso_utc, time_fr};
use crate::gpx::MAX_GPX_BYTES;
use std::fmt::Write as _;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

pub const CREATOR: &str = "Pyrénées 3D — fantôme simulé";
pub const NAME_PREFIX: &str = "[Fantôme Pyrénées 3D]";
pub const NAMESPACE: &str = "urn:pyrenees3d:gpx:fantome:1";
pub const TRK_TYPE: &str = "virtual_trail";
pub const TRK_SRC: &str = "Simulation Pyrénées 3D — aucune mesure GPS";
pub const KEYWORDS: &str = "fantôme, simulation, Pyrénées 3D";
pub const MIME: &str = "application/gpx+xml";

const GPX_NS: &str = "http://www.topografix.com/GPX/1/1";
const GPX_XSD: &str = "http://www.topografix.com/GPX/1/1/gpx.xsd";
const TPX_NS: &str = "http://www.garmin.com/xmlschemas/TrackPointExtension/v1";
const TPX_XSD: &str = "http://www.garmin.com/xmlschemas/TrackPointExtensionv1.xsd";
const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";
const MODEL_FILE: &str = "modele-physio.v1.json";
const CREDIT: &str = "(Données météo\u{a0}: Open-Meteo.com, CC BY 4.0)";
const FILE_NAME_MAX: usize = 80;

/// Upper bounds of one point, used to pre-size the output and to choose the
/// layout (lat / lon / ele of any sign and magnitude the model produces).
const POINT_BOUND: usize = 160;
const POINT_BOUND_HR: usize = 280;
const HEADER_BOUND: usize = 4_096;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GhostPoint {
    pub lat: f64,
    pub lon: f64,
    pub ele: f64,
    /// Model heart rate, bpm. Written only with [`GhostMeta::include_hr`].
    pub hr: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GhostMode {
    /// Instant simulation (no rendering, from the Découvrir card or the Sac).
    Instantane,
    /// Played run exported from the summary: speed labels in order, e.g.
    /// `["manuel", "×10", "×20"]`.
    Sortie(Vec<String>),
}

/// Where the profile comes from, with its last modification. Never its values.
#[derive(Clone, Debug, PartialEq)]
pub enum ProfileOrigin {
    Account { modified_unix_s: Option<i64> },
    Local { modified_unix_s: Option<i64> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum GhostWeather {
    /// Live Open-Meteo forecast.
    DuJour,
    /// A scenario, by its label (« Beau froid »).
    Scenario(String),
    Aucune,
    /// US-35: the forecast of the day replayed hour by hour; its issue
    /// instant (Unix s, the cache entry) and the horizon passed, if any.
    DuJourEvolutive {
        issued_unix_s: i64,
        beyond_from_s: Option<i64>,
    },
    /// US-35: a scenario replayed hour by hour: key, label, source day
    /// (« 23 oct. 2025 »), horizon passed.
    ScenarioEvolutive {
        key: String,
        label: String,
        day_fr: String,
        beyond_from_s: Option<i64>,
    },
}

/// « 8 h », « 9 h 30 » (Europe/Paris).
fn hour_text(unix_s: i64) -> String {
    let c = paris_civil(unix_s);
    if c.mi == 0 {
        format!("{} h", c.h)
    } else {
        format!("{} h {:02}", c.h, c.mi)
    }
}

/// US-35: « Météo : du jour, prévision Open-Meteo émise le 11 déc. 2026 à
/// 8 h, évolution horaire » / « Météo : scénario Pluie puis regel (journée
/// du 23 oct. 2025), évolution horaire », the credit, and « Au-delà de la
/// prévision dès 21 h : conditions maintenues. » when the run went past
/// the series.
pub fn meteo_sentence(weather: &GhostWeather) -> Option<String> {
    let (head, beyond) = match weather {
        GhostWeather::DuJourEvolutive {
            issued_unix_s,
            beyond_from_s,
        } => {
            let hour = issued_unix_s - issued_unix_s.rem_euclid(3_600);
            (
                format!(
                    "Météo\u{a0}: du jour, prévision Open-Meteo émise le {} à {}, évolution horaire",
                    date_fr(hour),
                    hour_text(hour)
                ),
                *beyond_from_s,
            )
        }
        GhostWeather::ScenarioEvolutive {
            label,
            day_fr,
            beyond_from_s,
            ..
        } => (
            format!(
                "Météo\u{a0}: scénario {} (journée du {}), évolution horaire",
                label.trim(),
                day_fr.trim()
            ),
            *beyond_from_s,
        ),
        _ => return None,
    };
    let mut out = format!("{head} {CREDIT}.");
    if let Some(h) = beyond {
        let _ = write!(
            out,
            " Au-delà de la prévision dès {}\u{a0}: conditions maintenues.",
            hour_text(h)
        );
    }
    Some(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct GhostMeta {
    /// `None` → « Sortie libre · <date of the start> ».
    pub route_name: Option<String>,
    /// Adds « (partiel) » to both names.
    pub partial: bool,
    pub mode: GhostMode,
    /// Instant of the first `<trkpt>`.
    pub start_unix_s: i64,
    /// Sortie only: the played start when the user shifted the timestamps
    /// (adds « horodatage décalé ; simulation jouée avec un départ à 9 h 30 »).
    pub played_start_unix_s: Option<i64>,
    pub profile: ProfileOrigin,
    pub weather: GhostWeather,
    /// Target effort zone, 1..=5.
    pub zone: u8,
    /// Unresolved alerts, short labels in order.
    pub alerts: Vec<String>,
    /// Revision of `modele-physio.v1.json` (e.g. `7f3c2a1`).
    pub model_rev: String,
    /// Writes `gpxtpx:hr` in every point (off by default in the UI).
    pub include_hr: bool,
    /// Instant the file is generated (`<metadata><time>`).
    pub generated_unix_s: i64,
}

/// `[Fantôme Pyrénées 3D] Boucle du Forau d'Aiguallut`,
/// `[Fantôme Pyrénées 3D] Sortie libre · 11 déc. 2026`, plus « (partiel) ».
pub fn ghost_name(meta: &GhostMeta) -> String {
    let route = meta
        .route_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("Sortie libre · {}", date_fr(meta.start_unix_s)));
    let mut name = format!("{NAME_PREFIX} {route}");
    if meta.partial {
        name.push_str(" (partiel)");
    }
    name
}

fn zone_label(zone: u8) -> String {
    format!("Z{}", zone.clamp(1, 5))
}

/// US-34: the gear of the ghost, for `<desc>` and `<p3d:materiel>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GhostGear {
    /// Carried items, French names in the fixed order (« crampons, piolet,
    /// bâtons »).
    pub names: Vec<String>,
    /// The extension value: `crampons,piolet,batons` (empty if none).
    pub keys: String,
    /// Their mass, g.
    pub mass_g: f64,
    /// The ghost stopped on missing gear: `(cause, distance m)`, e.g.
    /// `("crampons requis (glacier 14°)", 6_100.0)`.
    pub blocked: Option<(String, f64)>,
}

/// « Matériel : crampons, piolet, bâtons (1,8 kg). » or « Matériel :
/// aucun. », then « Bloqué : crampons requis (glacier 14°) à 6,1 km. »
pub fn gear_sentence(g: &GhostGear) -> String {
    let mut out = if g.names.is_empty() {
        "Matériel\u{a0}: aucun.".to_string()
    } else {
        format!(
            "Matériel\u{a0}: {} ({}\u{a0}kg).",
            g.names.join(", "),
            crate::sortie::text::comma(g.mass_g / 1_000.0, 1)
        )
    };
    if let Some((cause, at_m)) = &g.blocked {
        let _ = write!(
            out,
            " Bloqué\u{a0}: {cause} à {}.",
            crate::sortie::text::km(*at_m).replace('\u{202f}', "\u{a0}")
        );
    }
    out
}

/// `<metadata><desc>`: the fixed sentences of the spec, in order.
pub fn description(meta: &GhostMeta) -> String {
    description_with(meta, None)
}

/// [`description`] with the US-34 gear sentence after « Zone d'effort
/// cible » (the app always passes it; still no profile value).
pub fn description_with(meta: &GhostMeta, gear: Option<&GhostGear>) -> String {
    let mut out = String::with_capacity(640);
    out.push_str("Trace simulée par Pyrénées 3D, pas une sortie réelle. ");
    match &meta.mode {
        GhostMode::Instantane => out.push_str("Mode\u{a0}: simulation instantanée (sans rendu). "),
        GhostMode::Sortie(speeds) => {
            out.push_str("Mode\u{a0}: sortie jouée");
            if !speeds.is_empty() {
                let _ = write!(out, " ({})", speeds.join(", "));
            }
            out.push_str(". ");
        }
    }
    let start = meta.start_unix_s;
    let _ = write!(
        out,
        "Départ\u{a0}: {}, {} (Europe/Paris)",
        date_fr(start),
        time_fr(start)
    );
    if let (GhostMode::Sortie(_), Some(played)) = (&meta.mode, meta.played_start_unix_s) {
        if played != start {
            out.push_str(", horodatage décalé\u{a0}; simulation jouée avec un départ ");
            if date_fr(played) != date_fr(start) {
                let _ = write!(out, "le {} ", date_fr(played));
            }
            let _ = write!(out, "à {}", time_fr(played));
        }
    }
    out.push_str(". ");
    let (origin, modified) = match meta.profile {
        ProfileOrigin::Account { modified_unix_s } => ("profil du compte", modified_unix_s),
        ProfileOrigin::Local { modified_unix_s } => ("profil local", modified_unix_s),
    };
    let _ = write!(out, "Profil\u{a0}: {origin}");
    if let Some(modified) = modified {
        let _ = write!(out, " (modifié le {})", date_fr(modified));
    }
    out.push_str(", valeurs non incluses. ");
    match &meta.weather {
        GhostWeather::DuJour => {
            let _ = write!(out, "Météo\u{a0}: du jour, prévision Open-Meteo {CREDIT}. ");
        }
        GhostWeather::Scenario(label) => {
            let _ = write!(out, "Météo\u{a0}: scénario {} {CREDIT}. ", label.trim());
        }
        GhostWeather::Aucune => out.push_str("Météo\u{a0}: aucune. "),
        w => {
            if let Some(sentence) = meteo_sentence(w) {
                out.push_str(&sentence);
                out.push(' ');
            }
        }
    }
    let _ = write!(
        out,
        "Zone d'effort cible\u{a0}: {} (FC). ",
        zone_label(meta.zone)
    );
    if let Some(g) = gear {
        out.push_str(&gear_sentence(g));
        out.push(' ');
    }
    out.push_str("Gestion\u{a0}: automatique\u{a0}; ");
    match meta.alerts.len() {
        0 => out.push_str("aucune alerte. "),
        1 => {
            let _ = write!(out, "1 alerte non résolue ({}). ", meta.alerts[0]);
        }
        n => {
            let _ = write!(
                out,
                "{n} alertes non résolues ({}). ",
                meta.alerts.join("\u{a0}; ")
            );
        }
    }
    let _ = write!(out, "Modèle\u{a0}: {MODEL_FILE}, rév. {}.", meta.model_rev);
    if meta.include_hr {
        out.push_str(" FC\u{a0}: FC du modèle incluse (gpxtpx:hr), estimation, pas une mesure.");
    }
    out
}

/// `<trk><desc>`: « Trace simulée par Pyrénées 3D, pas une sortie réelle.
/// Zone cible Z2, météo du jour, modèle physio v1 (rév. 7f3c2a1). »
pub fn short_description(meta: &GhostMeta) -> String {
    let weather = match &meta.weather {
        GhostWeather::DuJour => "météo du jour".to_string(),
        GhostWeather::Scenario(label) => format!("météo scénario {}", label.trim()),
        GhostWeather::Aucune => "sans météo".to_string(),
        GhostWeather::DuJourEvolutive { .. } => "météo du jour (évolution horaire)".to_string(),
        GhostWeather::ScenarioEvolutive { label, .. } => {
            format!("météo scénario {} (évolution horaire)", label.trim())
        }
    };
    format!(
        "Trace simulée par Pyrénées 3D, pas une sortie réelle. Zone cible {}, {weather}, modèle physio v1 (rév. {}).",
        zone_label(meta.zone),
        meta.model_rev
    )
}

/// `<p3d:meteo>`: `du_jour`, `scenario:beau-froid`, `aucune` (US-35: the
/// scenario's identifier, `scenario:pluie-regel`).
fn meteo_key(weather: &GhostWeather) -> String {
    match weather {
        GhostWeather::DuJour | GhostWeather::DuJourEvolutive { .. } => "du_jour".to_string(),
        GhostWeather::Scenario(label) => format!("scenario:{}", slug(label)),
        GhostWeather::ScenarioEvolutive { key, .. } => format!("scenario:{}", slug(key)),
        GhostWeather::Aucune => "aucune".to_string(),
    }
}

/// XML 1.0 forbids most C0 controls and U+FFFE / U+FFFF even as references.
fn xml_char(c: char) -> bool {
    !matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
}

/// Escapes `&`, `<`, `>`, `"` and `'` (attribute-safe) and drops the
/// characters XML 1.0 cannot carry.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().filter(|&c| xml_char(c)) {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// Character data: `&`, `<` and `>` are escaped; quotes stay literal, which
/// XML allows outside attributes and which the spec sample shows
/// (« Boucle du Forau d'Aiguallut », « Zone d'effort cible »).
fn push_text(out: &mut String, text: &str) {
    for c in text.chars().filter(|&c| xml_char(c)) {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

fn push_element(out: &mut String, indent: &str, tag: &str, text: &str) {
    out.push_str(indent);
    out.push('<');
    out.push_str(tag);
    out.push('>');
    push_text(out, text);
    out.push_str("</");
    out.push_str(tag);
    out.push_str(">\n");
}

/// `0.0` for −0.0 and non-finite values, so the output never reads `-0.0`,
/// `NaN` or `inf` (invalid `xsd:decimal`).
fn finite(x: f64) -> f64 {
    if x.is_finite() && x != 0.0 {
        x
    } else {
        0.0
    }
}

/// Rounded model heart rate as `unsignedByte` ≥ 1 (TrackPointExtension v1).
pub fn hr_byte(hr: f64) -> u8 {
    if hr.is_nan() {
        return 1;
    }
    hr.round().clamp(1.0, 255.0) as u8
}

/// The whole GPX document.
pub fn write_gpx(meta: &GhostMeta, points: &[GhostPoint]) -> String {
    write_gpx_with(meta, None, points)
}

/// [`write_gpx`] with the US-34 gear: the « Matériel » sentence of the
/// description and `<p3d:materiel>` in `<p3d:fantome>` (ignored by the M4
/// detection, which reads only the namespace).
pub fn write_gpx_with(meta: &GhostMeta, gear: Option<&GhostGear>, points: &[GhostPoint]) -> String {
    let hr = meta.include_hr;
    let bound = if hr { POINT_BOUND_HR } else { POINT_BOUND };
    let budget = HEADER_BOUND + 3 * meta.route_name.as_deref().map_or(0, str::len) + 1_024;
    let estimate = budget + points.len() * bound;
    // The indented layout costs ~40 bytes more per point than the one-line one.
    let one_line = estimate as u64 > MAX_GPX_BYTES;
    let mut out = String::with_capacity(estimate);

    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<gpx version=\"1.1\" creator=\"");
    out.push_str(&escape(CREATOR));
    out.push_str("\"\n");
    let _ = writeln!(out, "  xmlns=\"{GPX_NS}\"");
    let _ = writeln!(out, "  xmlns:xsi=\"{XSI_NS}\"");
    if hr {
        let _ = writeln!(out, "  xmlns:gpxtpx=\"{TPX_NS}\"");
    }
    let _ = writeln!(out, "  xmlns:p3d=\"{NAMESPACE}\"");
    if hr {
        let _ = writeln!(
            out,
            "  xsi:schemaLocation=\"{GPX_NS} {GPX_XSD} {TPX_NS} {TPX_XSD}\">"
        );
    } else {
        let _ = writeln!(out, "  xsi:schemaLocation=\"{GPX_NS} {GPX_XSD}\">");
    }

    let name = ghost_name(meta);
    out.push_str("  <metadata>\n");
    push_element(&mut out, "    ", "name", &name);
    push_element(&mut out, "    ", "desc", &description_with(meta, gear));
    push_element(&mut out, "    ", "time", &iso_utc(meta.generated_unix_s));
    push_element(&mut out, "    ", "keywords", KEYWORDS);
    out.push_str("    <extensions>\n      <p3d:fantome>\n");
    let mode = match meta.mode {
        GhostMode::Instantane => "instantane",
        GhostMode::Sortie(_) => "sortie",
    };
    push_element(&mut out, "        ", "p3d:mode", mode);
    push_element(
        &mut out,
        "        ",
        "p3d:modele",
        &format!("physio-v1 {}", meta.model_rev),
    );
    push_element(&mut out, "        ", "p3d:zone", &zone_label(meta.zone));
    push_element(&mut out, "        ", "p3d:meteo", &meteo_key(&meta.weather));
    // US-35: the issue instant of the forecast (UTC), the determinism input.
    if let GhostWeather::DuJourEvolutive { issued_unix_s, .. } = meta.weather {
        push_element(
            &mut out,
            "        ",
            "p3d:prevision",
            &iso_utc(issued_unix_s),
        );
    }
    if let Some(g) = gear {
        push_element(&mut out, "        ", "p3d:materiel", &g.keys);
    }
    out.push_str("      </p3d:fantome>\n    </extensions>\n  </metadata>\n");

    out.push_str("  <trk>\n");
    push_element(&mut out, "    ", "name", &name);
    push_element(&mut out, "    ", "desc", &short_description(meta));
    push_element(&mut out, "    ", "src", TRK_SRC);
    push_element(&mut out, "    ", "type", TRK_TYPE);
    out.push_str("    <trkseg>\n");
    let (open_end, inner, close) = if one_line {
        ("", "", "</trkpt>\n")
    } else {
        ("\n", "        ", "      </trkpt>\n")
    };
    let line_end = if one_line { "" } else { "\n" };
    for (i, p) in points.iter().enumerate() {
        let _ = write!(
            out,
            "      <trkpt lat=\"{:.6}\" lon=\"{:.6}\">{open_end}{inner}<ele>{:.1}</ele>{line_end}{inner}<time>",
            finite(p.lat),
            finite(p.lon),
            finite(p.ele)
        );
        push_iso_utc(&mut out, meta.start_unix_s + i as i64);
        let _ = write!(out, "</time>{line_end}");
        if hr {
            let _ = write!(
                out,
                "{inner}<extensions><gpxtpx:TrackPointExtension><gpxtpx:hr>{}</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions>{line_end}",
                hr_byte(p.hr)
            );
        }
        out.push_str(close);
    }
    out.push_str("    </trkseg>\n  </trk>\n</gpx>\n");
    out
}

/// Lowercase ASCII slug: NFD without combining marks, apostrophes removed,
/// other runs of non-alphanumerics turned into one `-`, trimmed.
fn slug(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut dash = false;
    for c in text.nfd().filter(|&c| !is_combining_mark(c)) {
        if c == '\'' || c == '\u{2019}' {
            continue;
        }
        if c.is_ascii_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c.to_ascii_lowercase());
        } else {
            dash = true;
        }
    }
    out
}

/// ASCII `fantome-<slug>-<AAAA-MM-JJ>-<HHMM>.gpx` (Paris date and time of the
/// start), at most 80 characters; `sortie-libre` without a route.
pub fn file_name(route_name: Option<&str>, start_unix_s: i64) -> String {
    let c = paris_civil(start_unix_s);
    let tail = format!(
        "-{:04}-{:02}-{:02}-{:02}{:02}.gpx",
        c.y, c.mo, c.d, c.h, c.mi
    );
    let max_slug = FILE_NAME_MAX - "fantome-".len() - tail.len();
    let mut slug = route_name.map(slug).unwrap_or_default();
    if slug.is_empty() {
        slug = "sortie-libre".to_string();
    }
    if slug.len() > max_slug {
        slug.truncate(max_slug);
        while slug.ends_with('-') {
            slug.pop();
        }
    }
    format!("fantome-{slug}{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fantome::tz::paris_to_utc;
    use crate::gpx::{parse_gpx, parse_iso8601, MAX_GPX_BYTES, MAX_GPX_POINTS};

    fn sample_meta() -> GhostMeta {
        GhostMeta {
            route_name: Some("Boucle du Forau d'Aiguallut".to_string()),
            partial: false,
            mode: GhostMode::Instantane,
            start_unix_s: paris_to_utc(2026, 12, 11, 9, 30),
            played_start_unix_s: None,
            profile: ProfileOrigin::Account {
                modified_unix_s: Some(paris_to_utc(2026, 12, 9, 20, 15)),
            },
            weather: GhostWeather::DuJour,
            zone: 2,
            alerts: vec!["source sans tag de potabilité, non utilisée".to_string()],
            model_rev: "7f3c2a1".to_string(),
            include_hr: true,
            generated_unix_s: parse_iso8601("2026-12-11T18:52:07Z").unwrap() as i64,
        }
    }

    fn sample_points() -> Vec<GhostPoint> {
        vec![
            GhostPoint {
                lat: 42.6485,
                lon: 0.6441,
                ele: 2021.4,
                hr: 96.0,
            },
            GhostPoint {
                lat: 42.648507,
                lon: 0.644105,
                ele: 2021.5,
                hr: 98.0,
            },
            GhostPoint {
                lat: 42.648514,
                lon: 0.644110,
                ele: 2021.6,
                hr: 100.0,
            },
        ]
    }

    fn many_points(n: usize) -> Vec<GhostPoint> {
        (0..n)
            .map(|i| {
                let f = i as f64;
                GhostPoint {
                    lat: 42.62 + f * 1e-6,
                    lon: 0.61 + f * 1e-6,
                    ele: 1_800.0 + (f * 0.01) % 1_500.0,
                    hr: 120.0 + (f * 0.001) % 60.0,
                }
            })
            .collect()
    }

    const SAMPLE: [&str; 45] = [
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<gpx version=\"1.1\" creator=\"Pyrénées 3D — fantôme simulé\"",
        "  xmlns=\"http://www.topografix.com/GPX/1/1\"",
        "  xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"",
        "  xmlns:gpxtpx=\"http://www.garmin.com/xmlschemas/TrackPointExtension/v1\"",
        "  xmlns:p3d=\"urn:pyrenees3d:gpx:fantome:1\"",
        "  xsi:schemaLocation=\"http://www.topografix.com/GPX/1/1 http://www.topografix.com/GPX/1/1/gpx.xsd http://www.garmin.com/xmlschemas/TrackPointExtension/v1 http://www.garmin.com/xmlschemas/TrackPointExtensionv1.xsd\">",
        "  <metadata>",
        "    <name>[Fantôme Pyrénées 3D] Boucle du Forau d'Aiguallut</name>",
        "    <desc>Trace simulée par Pyrénées 3D, pas une sortie réelle. Mode\u{a0}: simulation instantanée (sans rendu). Départ\u{a0}: 11 déc. 2026, 9 h 30 (Europe/Paris). Profil\u{a0}: profil du compte (modifié le 9 déc. 2026), valeurs non incluses. Météo\u{a0}: du jour, prévision Open-Meteo (Données météo\u{a0}: Open-Meteo.com, CC BY 4.0). Zone d'effort cible\u{a0}: Z2 (FC). Gestion\u{a0}: automatique\u{a0}; 1 alerte non résolue (source sans tag de potabilité, non utilisée). Modèle\u{a0}: modele-physio.v1.json, rév. 7f3c2a1. FC\u{a0}: FC du modèle incluse (gpxtpx:hr), estimation, pas une mesure.</desc>",
        "    <time>2026-12-11T18:52:07Z</time>",
        "    <keywords>fantôme, simulation, Pyrénées 3D</keywords>",
        "    <extensions>",
        "      <p3d:fantome>",
        "        <p3d:mode>instantane</p3d:mode>",
        "        <p3d:modele>physio-v1 7f3c2a1</p3d:modele>",
        "        <p3d:zone>Z2</p3d:zone>",
        "        <p3d:meteo>du_jour</p3d:meteo>",
        "      </p3d:fantome>",
        "    </extensions>",
        "  </metadata>",
        "  <trk>",
        "    <name>[Fantôme Pyrénées 3D] Boucle du Forau d'Aiguallut</name>",
        "    <desc>Trace simulée par Pyrénées 3D, pas une sortie réelle. Zone cible Z2, météo du jour, modèle physio v1 (rév. 7f3c2a1).</desc>",
        "    <src>Simulation Pyrénées 3D — aucune mesure GPS</src>",
        "    <type>virtual_trail</type>",
        "    <trkseg>",
        "      <trkpt lat=\"42.648500\" lon=\"0.644100\">",
        "        <ele>2021.4</ele>",
        "        <time>2026-12-11T08:30:00Z</time>",
        "        <extensions><gpxtpx:TrackPointExtension><gpxtpx:hr>96</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions>",
        "      </trkpt>",
        "      <trkpt lat=\"42.648507\" lon=\"0.644105\">",
        "        <ele>2021.5</ele>",
        "        <time>2026-12-11T08:30:01Z</time>",
        "        <extensions><gpxtpx:TrackPointExtension><gpxtpx:hr>98</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions>",
        "      </trkpt>",
        "      <trkpt lat=\"42.648514\" lon=\"0.644110\">",
        "        <ele>2021.6</ele>",
        "        <time>2026-12-11T08:30:02Z</time>",
        "        <extensions><gpxtpx:TrackPointExtension><gpxtpx:hr>100</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions>",
        "      </trkpt>",
        "    </trkseg>",
        "  </trk>",
        "</gpx>",
    ];

    fn doc(text: &str) -> roxmltree::Document<'_> {
        roxmltree::Document::parse(text).expect("well-formed XML")
    }

    fn element_names<'a>(node: roxmltree::Node<'a, '_>) -> Vec<&'a str> {
        node.children()
            .filter(|n| n.is_element())
            .map(|n| n.tag_name().name())
            .collect()
    }

    fn child<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &str) -> roxmltree::Node<'a, 'i> {
        node.children()
            .find(|n| n.is_element() && n.tag_name().name() == name)
            .unwrap_or_else(|| panic!("<{name}> missing"))
    }

    #[test]
    fn spec_sample_is_reproduced_byte_for_byte() {
        let out = write_gpx(&sample_meta(), &sample_points());
        let expected = SAMPLE.join("\n") + "\n";
        assert_eq!(out, expected);
        assert!(!out.starts_with('\u{feff}'));
        assert!(!out.contains('\r'));
    }

    #[test]
    fn exact_marking_values() {
        assert_eq!(CREATOR, "Pyrénées 3D — fantôme simulé");
        assert_eq!(NAME_PREFIX, "[Fantôme Pyrénées 3D]");
        assert_eq!(TRK_TYPE, "virtual_trail");
        assert_eq!(TRK_SRC, "Simulation Pyrénées 3D — aucune mesure GPS");
        assert_eq!(KEYWORDS, "fantôme, simulation, Pyrénées 3D");
        assert_eq!(MIME, "application/gpx+xml");
        let out = write_gpx(&sample_meta(), &sample_points());
        let d = doc(&out);
        let root = d.root_element();
        assert_eq!(root.attribute("creator"), Some(CREATOR));
        let meta = child(root, "metadata");
        let trk = child(root, "trk");
        let name = "[Fantôme Pyrénées 3D] Boucle du Forau d'Aiguallut";
        assert_eq!(child(meta, "name").text(), Some(name));
        assert_eq!(child(trk, "name").text(), Some(name));
        assert_eq!(child(trk, "src").text(), Some(TRK_SRC));
        assert_eq!(child(trk, "type").text(), Some(TRK_TYPE));
        assert_eq!(child(meta, "keywords").text(), Some(KEYWORDS));
        let fantome = child(child(meta, "extensions"), "fantome");
        assert_eq!(fantome.tag_name().namespace(), Some(NAMESPACE));
        assert_eq!(child(fantome, "mode").text(), Some("instantane"));
        assert_eq!(child(fantome, "modele").text(), Some("physio-v1 7f3c2a1"));
        assert_eq!(child(fantome, "zone").text(), Some("Z2"));
        assert_eq!(child(fantome, "meteo").text(), Some("du_jour"));

        let mut m = sample_meta();
        m.mode = GhostMode::Sortie(vec!["manuel".into(), "×10".into(), "×20".into()]);
        m.weather = GhostWeather::Scenario("Beau froid".into());
        let out = write_gpx(&m, &sample_points());
        assert!(out.contains("<p3d:mode>sortie</p3d:mode>"));
        assert!(out.contains("<p3d:meteo>scenario:beau-froid</p3d:meteo>"));
        m.weather = GhostWeather::Aucune;
        assert!(write_gpx(&m, &sample_points()).contains("<p3d:meteo>aucune</p3d:meteo>"));
    }

    #[test]
    fn description_variants() {
        let mut m = sample_meta();
        m.include_hr = false;
        m.alerts.clear();
        m.mode = GhostMode::Sortie(vec!["manuel".into(), "×10".into(), "×20".into()]);
        m.profile = ProfileOrigin::Local {
            modified_unix_s: None,
        };
        m.weather = GhostWeather::Scenario("Beau froid".into());
        m.played_start_unix_s = Some(paris_to_utc(2026, 12, 11, 9, 30));
        m.start_unix_s = paris_to_utc(2026, 12, 11, 10, 0);
        let d = description(&m);
        assert!(d.contains("Mode\u{a0}: sortie jouée (manuel, ×10, ×20). "));
        assert!(d.contains(
            "Départ\u{a0}: 11 déc. 2026, 10 h 00 (Europe/Paris), horodatage décalé\u{a0}; simulation jouée avec un départ à 9 h 30. "
        ));
        assert!(d.contains("Profil\u{a0}: profil local, valeurs non incluses. "));
        assert!(d.contains(
            "Météo\u{a0}: scénario Beau froid (Données météo\u{a0}: Open-Meteo.com, CC BY 4.0). "
        ));
        assert!(d.contains("Gestion\u{a0}: automatique\u{a0}; aucune alerte. "));
        assert!(d.ends_with("Modèle\u{a0}: modele-physio.v1.json, rév. 7f3c2a1."));
        assert!(!d.contains("FC\u{a0}: FC du modèle"));
        m.alerts = vec!["a".into(), "b".into()];
        m.weather = GhostWeather::Aucune;
        let d = description(&m);
        assert!(
            d.contains("Gestion\u{a0}: automatique\u{a0}; 2 alertes non résolues (a\u{a0}; b). ")
        );
        assert!(d.contains("Météo\u{a0}: aucune. "));
        assert_eq!(
            short_description(&sample_meta()),
            "Trace simulée par Pyrénées 3D, pas une sortie réelle. Zone cible Z2, météo du jour, modèle physio v1 (rév. 7f3c2a1)."
        );
        let mut m = sample_meta();
        m.weather = GhostWeather::Scenario("Beau froid".into());
        assert!(short_description(&m).contains(", météo scénario Beau froid, "));
    }

    #[test]
    fn names_partial_and_free_run() {
        let mut m = sample_meta();
        m.partial = true;
        assert_eq!(
            ghost_name(&m),
            "[Fantôme Pyrénées 3D] Boucle du Forau d'Aiguallut (partiel)"
        );
        let out = write_gpx(&m, &sample_points());
        assert_eq!(out.matches("Aiguallut (partiel)</name>").count(), 2);
        m.partial = false;
        m.route_name = None;
        assert_eq!(
            ghost_name(&m),
            "[Fantôme Pyrénées 3D] Sortie libre · 11 déc. 2026"
        );
        m.route_name = Some("   ".into());
        assert_eq!(
            ghost_name(&m),
            "[Fantôme Pyrénées 3D] Sortie libre · 11 déc. 2026"
        );
    }

    #[test]
    fn route_names_are_escaped_and_round_trip() {
        assert_eq!(escape(r#"a&b<c>d"e'f"#), "a&amp;b&lt;c&gt;d&quot;e&apos;f");
        let mut m = sample_meta();
        let route = r#"Tom & Jerry <"l'Aneto"> ]]> fin"#;
        m.route_name = Some(route.into());
        let out = write_gpx(&m, &sample_points());
        assert!(out.contains("Tom &amp; Jerry &lt;\"l'Aneto\"&gt; ]]&gt; fin"));
        let d = doc(&out);
        let expected = format!("{NAME_PREFIX} {route}");
        let meta = child(d.root_element(), "metadata");
        assert_eq!(child(meta, "name").text(), Some(expected.as_str()));
        let trk = child(d.root_element(), "trk");
        assert_eq!(child(trk, "name").text(), Some(expected.as_str()));
        // Characters XML cannot carry are dropped rather than breaking the file.
        m.route_name = Some("bad\u{1}name".into());
        let out = write_gpx(&m, &sample_points());
        doc(&out);
        assert!(out.contains("badname"));
    }

    #[test]
    fn heart_rate_off_leaves_no_gpxtpx() {
        let mut m = sample_meta();
        m.include_hr = false;
        let out = write_gpx(&m, &sample_points());
        assert!(!out.contains("gpxtpx"));
        assert!(!out.contains("garmin"));
        let d = doc(&out);
        for pt in d.descendants().filter(|n| n.has_tag_name("trkpt")) {
            assert_eq!(element_names(pt), ["ele", "time"]);
        }
    }

    #[test]
    fn heart_rate_on_is_an_unsigned_byte_of_at_least_one() {
        assert_eq!(hr_byte(0.0), 1);
        assert_eq!(hr_byte(300.0), 255);
        assert_eq!(hr_byte(f64::NAN), 1);
        assert_eq!(hr_byte(-5.0), 1);
        assert_eq!(hr_byte(f64::INFINITY), 255);
        assert_eq!(hr_byte(141.5), 142);
        let mut points = sample_points();
        points[0].hr = 0.0;
        points[2].hr = 300.0;
        let out = write_gpx(&sample_meta(), &points);
        let d = doc(&out);
        let hrs: Vec<u32> = d
            .descendants()
            .filter(|n| n.has_tag_name("trkpt"))
            .map(|pt| {
                let hr = pt.descendants().find(|n| n.has_tag_name("hr")).expect("hr");
                assert_eq!(
                    hr.tag_name().namespace(),
                    Some("http://www.garmin.com/xmlschemas/TrackPointExtension/v1")
                );
                hr.text().unwrap().parse().unwrap()
            })
            .collect();
        assert_eq!(hrs, [1, 98, 255]);
    }

    #[test]
    fn well_formed_gpx_1_1_in_xsd_order() {
        for hr in [false, true] {
            let mut m = sample_meta();
            m.include_hr = hr;
            let points = many_points(10);
            let out = write_gpx(&m, &points);
            let d = doc(&out);
            let root = d.root_element();
            assert_eq!(root.tag_name().name(), "gpx");
            assert_eq!(root.tag_name().namespace(), Some(GPX_NS));
            assert_eq!(root.attribute("version"), Some("1.1"));
            assert_eq!(element_names(root), ["metadata", "trk"]);
            assert_eq!(
                element_names(child(root, "metadata")),
                ["name", "desc", "time", "keywords", "extensions"]
            );
            let trk = child(root, "trk");
            assert_eq!(
                element_names(trk),
                ["name", "desc", "src", "type", "trkseg"]
            );
            let pts: Vec<_> = child(trk, "trkseg")
                .children()
                .filter(|n| n.is_element())
                .collect();
            assert_eq!(pts.len(), points.len());
            let mut last = None;
            for pt in pts {
                assert_eq!(pt.tag_name().name(), "trkpt");
                let expected: &[&str] = if hr {
                    &["ele", "time", "extensions"]
                } else {
                    &["ele", "time"]
                };
                assert_eq!(element_names(pt), expected);
                let t = parse_iso8601(child(pt, "time").text().unwrap()).unwrap() as i64;
                if let Some(prev) = last {
                    assert_eq!(t, prev + 1);
                }
                last = Some(t);
            }
            assert_eq!(out.matches("<trkpt").count(), points.len());
        }
    }

    #[test]
    fn reparses_with_the_track_import() {
        let points = many_points(600);
        let out = write_gpx(&sample_meta(), &points);
        let file = parse_gpx(&out).unwrap();
        assert_eq!(file.tracks.len(), 1);
        assert_eq!(file.tracks[0].segments.len(), 1);
        let seg = &file.tracks[0].segments[0];
        assert_eq!(seg.len(), points.len());
        let start = sample_meta().start_unix_s as f64;
        for (i, (got, want)) in seg.iter().zip(&points).enumerate() {
            assert_eq!(got.time_s, Some(start + i as f64));
            assert!((got.lat - want.lat).abs() < 1e-6);
            assert!((got.lon - want.lon).abs() < 1e-6);
            assert!((got.ele.unwrap() - want.ele).abs() <= 0.05 + 1e-9);
        }
    }

    #[test]
    fn the_file_carries_no_profile_value() {
        // Test profile: 71,3 kg, VO2max 57,9, FC max 193, FC repos 47. The API
        // has no field for them; the file must not contain them either.
        for hr in [false, true] {
            let mut m = sample_meta();
            m.include_hr = hr;
            let out = write_gpx(&m, &sample_points());
            for value in ["71,3", "71.3", "57,9", "57.9", "193", "47"] {
                assert!(!out.contains(value), "{value} found");
            }
        }
    }

    #[test]
    fn sizes_of_long_ghosts() {
        let mut m = sample_meta();
        let four_h = many_points(4 * 3_600 + 1);
        let with_hr = write_gpx(&m, &four_h);
        assert_eq!(with_hr.matches("<trkpt").count(), 14_401);
        m.include_hr = false;
        let without_hr = write_gpx(&m, &four_h);
        eprintln!(
            "4 h ghost: {} bytes with FC, {} bytes without",
            with_hr.len(),
            without_hr.len()
        );
        // The spec estimates « de l'ordre de 1,5 Mo »; the sample layout costs
        // ~247 bytes per point with FC, ~128 without.
        assert!(without_hr.len() < 2_000_000);
        assert!(with_hr.len() < 4_000_000);

        m.include_hr = true;
        let day = many_points(24 * 3_600 + 1);
        let out = write_gpx(&m, &day);
        eprintln!("24 h ghost: {} bytes with FC", out.len());
        assert!(day.len() < MAX_GPX_POINTS);
        assert!((out.len() as u64) < MAX_GPX_BYTES);
        let file = parse_gpx(&out).unwrap();
        assert_eq!(file.point_count(), day.len());
        let d = doc(&out);
        let first = d.descendants().find(|n| n.has_tag_name("trkpt")).unwrap();
        assert_eq!(element_names(first), ["ele", "time", "extensions"]);
    }

    #[test]
    fn byte_identical_generations() {
        let points = many_points(120);
        assert_eq!(
            write_gpx(&sample_meta(), &points),
            write_gpx(&sample_meta(), &points)
        );
    }

    #[test]
    fn file_names() {
        let start = paris_to_utc(2026, 12, 11, 9, 30);
        assert_eq!(
            file_name(Some("Boucle du Forau d'Aiguallut"), start),
            "fantome-boucle-du-forau-daiguallut-2026-12-11-0930.gpx"
        );
        assert_eq!(
            file_name(Some("L’Aneto / Pic de la Renclusa — été"), start),
            "fantome-laneto-pic-de-la-renclusa-ete-2026-12-11-0930.gpx"
        );
        assert_eq!(
            file_name(None, start),
            "fantome-sortie-libre-2026-12-11-0930.gpx"
        );
        assert_eq!(
            file_name(Some("«  »"), start),
            "fantome-sortie-libre-2026-12-11-0930.gpx"
        );
        assert_eq!(
            file_name(Some("Été"), paris_to_utc(2027, 7, 1, 14, 5)),
            "fantome-ete-2027-07-01-1405.gpx"
        );
        let long = "Très long itinéraire ".repeat(10);
        assert!(long.chars().count() >= 200);
        let name = file_name(Some(&long), start);
        assert!(name.len() <= 80, "{name}");
        assert!(name.is_ascii());
        assert!(!name.contains("--"));
        assert!(name.ends_with("-2026-12-11-0930.gpx"));
        assert!(!name.trim_end_matches("-2026-12-11-0930.gpx").ends_with('-'));
        for c in name.chars() {
            assert!(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.');
        }
    }
}
