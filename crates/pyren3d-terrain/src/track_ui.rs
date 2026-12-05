//! Markup of the Traces panel, the track card, its elevation profile and the
//! import notifications (US-11). The viewer only mirrors these strings into
//! the page and routes clicks by `data-action`.

use crate::account_ui::{foot_markup, retry_button, AccountPanel};
use crate::gpx::group_digits;
use crate::peaks::format_metres;
use crate::photo_ui::{tabs_markup, PanelTabs};
use crate::track::{ProfileSample, TrackStats};
use crate::track_store::{format_storage, SyncStatus};

/// Profile box inside the 356 px card (22 px padding each side).
pub const PROFILE_W: f64 = 312.0;
pub const PROFILE_H: f64 = 130.0;
const PLOT_LEFT: f64 = 34.0;
const PLOT_RIGHT: f64 = PROFILE_W - 4.0;
const PLOT_TOP: f64 = 10.0;
const PLOT_BOTTOM: f64 = PROFILE_H - 20.0;

/// One line of the Traces panel.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackRow {
    pub id: String,
    pub name: String,
    pub color: String,
    pub visible: bool,
    pub selected: bool,
    pub distance_m: f64,
    pub ascent_m: f64,
    pub clipped: bool,
    pub sync: SyncStatus,
}

/// Transient state of one row: its ⋯ menu, rename field or delete prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowMode {
    Menu,
    Rename,
    ConfirmDelete,
}

/// `8,9 km` (no-break space). Below 10 km one decimal, above none.
pub fn format_km(metres: f64) -> String {
    if metres >= 10_000.0 {
        return format!("{}\u{a0}km", group_digits((metres / 1000.0).round() as u64));
    }
    let tenths = (metres / 100.0).round().max(0.0) as u64;
    format!("{},{}\u{a0}km", tenths / 10, tenths % 10)
}

/// `3 h 05`, or `45 min` under an hour.
pub fn format_duration(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round().max(0.0) as u64;
    if minutes < 60 {
        format!("{minutes}\u{a0}min")
    } else {
        format!("{}\u{a0}h\u{a0}{:02}", minutes / 60, minutes % 60)
    }
}

/// `8,9 km · D+ 1 549 m`, the secondary line of a row.
pub fn row_summary(distance_m: f64, ascent_m: f64) -> String {
    format!(
        "{} · D+ {}",
        format_km(distance_m),
        format_metres(ascent_m.round())
    )
}

pub fn panel_markup(
    tabs: &PanelTabs,
    rows: &[TrackRow],
    active: Option<(&str, RowMode)>,
    storage_bytes: usize,
    account: &AccountPanel,
) -> String {
    let mut html = String::new();
    let any_visible = rows.iter().any(|row| row.visible);
    let toggle = if rows.is_empty() {
        String::new()
    } else if any_visible {
        r#"<button type="button" class="tp-link" data-action="hide-all">Tout masquer</button>"#
            .to_string()
    } else {
        r#"<button type="button" class="tp-link" data-action="show-all">Tout afficher</button>"#
            .to_string()
    };
    html.push_str(&tabs_markup(tabs));
    html.push_str(&account.top_html);
    html.push_str(
        r#"<button type="button" class="tp-import" data-action="import">+ Importer un GPX</button>"#,
    );
    if !toggle.is_empty() {
        html.push_str(&format!(r#"<div class="tp-sub">{toggle}</div>"#));
    }
    if rows.is_empty() {
        html.push_str(r#"<p class="tp-empty">Aucune trace. Glissez un fichier .gpx sur la vue, ou importez-le avec le bouton ci-dessus.</p>"#);
    } else {
        html.push_str(r#"<ul class="tp-list">"#);
        for row in rows {
            let mode = active.and_then(|(id, mode)| (id == row.id).then_some(mode));
            html.push_str(&row_markup(row, mode));
        }
        html.push_str("</ul>");
    }
    let count = rows.len();
    let local = rows.iter().filter(|r| r.sync == SyncStatus::Local).count();
    let noun = if count == 1 { "trace" } else { "traces" };
    let foot = if local == count {
        let adj = if count == 1 { "locale" } else { "locales" };
        format!(
            "{count} {noun} {adj} · {} dans ce navigateur",
            format_storage(storage_bytes)
        )
    } else {
        format!(
            "{count} {noun} · {} en cache local",
            format_storage(storage_bytes)
        )
    };
    html.push_str(&format!(r#"<p class="tp-foot">{}</p>"#, esc(&foot)));
    html.push_str(&foot_markup(account));
    html
}

fn row_markup(row: &TrackRow, mode: Option<RowMode>) -> String {
    let id = esc(&row.id);
    let name = esc(&row.name);
    let mut class = String::from("tp-row");
    if row.selected {
        class.push_str(" is-selected");
    }
    if !row.visible {
        class.push_str(" is-hidden");
    }
    let eye_label = if row.visible {
        format!("Masquer « {name} »")
    } else {
        format!("Afficher « {name} »")
    };
    let eye_icon = if row.visible {
        r#"<svg viewBox="0 0 20 14" aria-hidden="true"><ellipse cx="10" cy="7" rx="8" ry="5" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="10" cy="7" r="2.2" fill="currentColor"/></svg>"#
    } else {
        r#"<svg viewBox="0 0 20 14" aria-hidden="true"><ellipse cx="10" cy="7" rx="8" ry="5" fill="none" stroke="currentColor" stroke-width="1.4"/><line x1="2" y1="13" x2="18" y2="1" stroke="currentColor" stroke-width="1.4"/></svg>"#
    };
    let meta = if row.visible {
        let mut text = row_summary(row.distance_m, row.ascent_m);
        if row.clipped {
            text.push_str(" · rognée");
        }
        text
    } else {
        "masquée".to_string()
    };
    let main = if mode == Some(RowMode::Rename) {
        format!(
            r#"<input type="text" class="tp-rename" data-track="{id}" value="{name}" maxlength="200" aria-label="Nouveau nom de la trace" spellcheck="false" autocomplete="off" />"#
        )
    } else {
        format!(
            r#"<button type="button" class="tp-main" data-action="open" title="{name}"><span class="tp-name">{name}</span><span class="tp-meta">{}</span></button>"#,
            esc(&meta)
        )
    };
    let expanded = if mode == Some(RowMode::Menu) {
        "true"
    } else {
        "false"
    };
    let mut html = format!(
        r#"<li class="{class}" data-track="{id}"><button type="button" class="tp-eye" data-action="eye" aria-pressed="{pressed}" aria-label="{eye_label}" title="{eye_label}">{eye_icon}</button><span class="tp-swatch" style="background:{color}"></span>{main}{retry}{badge}<button type="button" class="tp-replay" data-action="replay" aria-label="Rejouer « {name} » en mode Trail" title="Rejouer en mode Trail">▶</button><button type="button" class="tp-more" data-action="menu" aria-haspopup="menu" aria-expanded="{expanded}" aria-label="Actions pour « {name} »">⋯</button>"#,
        pressed = row.visible,
        color = esc(&row.color),
        badge = row.sync.badge_markup(),
        retry = if row.sync == SyncStatus::SyncError {
            retry_button()
        } else {
            ""
        },
    );
    match mode {
        Some(RowMode::Menu) => html.push_str(
            r#"<div class="tp-menu" role="menu"><button type="button" role="menuitem" data-action="frame">Cadrer</button><button type="button" role="menuitem" data-action="rename">Renommer</button><button type="button" role="menuitem" class="is-danger" data-action="delete">Supprimer</button></div>"#,
        ),
        Some(RowMode::ConfirmDelete) => html.push_str(&confirm_markup(&row.name, row.sync)),
        _ => {}
    }
    html.push_str("</li>");
    html
}

fn confirm_markup(name: &str, sync: SyncStatus) -> String {
    let scope = if sync == SyncStatus::Local {
        "Elle n’existe que dans ce navigateur."
    } else {
        "Elle sera aussi supprimée de votre espace en ligne."
    };
    format!(
        r#"<div class="tp-confirm" role="alertdialog" aria-label="Confirmer la suppression"><p>Supprimer définitivement « {} » ? {scope}</p><button type="button" class="tp-danger" data-action="delete-confirm">Supprimer</button><button type="button" class="tp-ghost" data-action="delete-cancel">Annuler</button></div>"#,
        esc(name)
    )
}

/// Everything the track card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackCardView<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub file_name: &'a str,
    pub color: &'a str,
    pub segments: u32,
    pub points: u32,
    pub raw_points: u32,
    pub stats: TrackStats,
    pub clipped: bool,
    pub outside_m: f64,
    pub sync: SyncStatus,
    pub duration_s: Option<f64>,
    pub has_gpx_elevation: bool,
    pub visible: bool,
    pub confirm_delete: bool,
    pub profile: &'a [ProfileSample],
}

/// Source line of the altitudes, shown under the figures.
pub const DEM_SOURCE: &str =
    "Altitudes : MNT Copernicus GLO-30 (30 m) sous la trace, un point tous les 20 m. D+ et D− après une médiane sur 5 points et un seuil de 5 m.";

pub fn track_card_markup(view: &TrackCardView<'_>) -> String {
    let mut html = String::new();
    html.push_str(&format!(
        r#"<div class="tc-head"><span class="tc-bar" style="background:{}"></span><h2 id="track-card-title" class="tc-title">{}</h2></div>"#,
        esc(view.color),
        esc(view.name)
    ));
    let segments = if view.segments == 1 {
        "1 segment".to_string()
    } else {
        format!("{} segments", view.segments)
    };
    html.push_str(&format!(
        r#"<p class="tc-file">{} · {segments}</p>"#,
        esc(view.file_name)
    ));
    html.push_str(r#"<div class="tc-pills">"#);
    html.push_str(&view.sync.pill_markup());
    html.push_str(r#"<span class="tc-pill">Altitudes : MNT</span>"#);
    if view.clipped {
        let outside = if view.outside_m >= 50.0 {
            format!(" · {} hors emprise", format_km(view.outside_m))
        } else {
            String::new()
        };
        html.push_str(&format!(
            r#"<span class="tc-pill is-warn" title="La trace sort de la zone Maladeta ; seule la partie dans la zone est affichée et mesurée.">Débordante, rognée{}</span>"#,
            esc(&outside)
        ));
    }
    html.push_str("</div>");

    let s = view.stats;
    let mut cells = vec![
        ("Distance", format_km(s.distance_m), None),
        ("D+", format_metres(s.ascent_m.round()), None),
        ("D−", format_metres(s.descent_m.round()), None),
        ("Alt. min", format_metres(s.min_ele_m.round()), None),
        ("Alt. max", format_metres(s.max_ele_m.round()), None),
        (
            "Points",
            group_digits(u64::from(view.points)),
            Some(format!(
                "{} dans le GPX, {} après simplification à 5 m",
                group_digits(u64::from(view.raw_points)),
                group_digits(u64::from(view.points))
            )),
        ),
    ];
    if let Some(duration) = view.duration_s {
        cells.push(("Durée", format_duration(duration), None));
    }
    html.push_str(r#"<dl class="tc-stats">"#);
    for (k, v, title) in cells {
        let title = title
            .map(|t| format!(r#" title="{}""#, esc(&t)))
            .unwrap_or_default();
        html.push_str(&format!(
            r#"<div class="tc-cell"{title}><dt>{k}</dt><dd>{}</dd></div>"#,
            esc(&v)
        ));
    }
    html.push_str("</dl>");
    let mut source = DEM_SOURCE.to_string();
    if view.has_gpx_elevation {
        source.push_str(" Les altitudes du GPX ne sont pas utilisées.");
    }
    html.push_str(&format!(r#"<p class="tc-source">{}</p>"#, esc(&source)));
    html.push_str(r#"<div class="tc-k">Profil altimétrique</div>"#);
    html.push_str(&profile_svg(view.profile, view.color));
    let hide = if view.visible { "Masquer" } else { "Afficher" };
    html.push_str(&format!(
        r#"<div class="tc-replay-row"><button type="button" class="tc-ghost tc-replay" data-action="replay" title="Rejouer en mode Trail">▶ Rejouer</button></div><div class="tc-actions"><button type="button" class="tc-primary" data-action="frame">Cadrer la trace</button><button type="button" class="tc-ghost" data-action="eye">{hide}</button><button type="button" class="tc-ghost" data-action="delete">Supprimer</button></div>"#
    ));
    if view.confirm_delete {
        html.push_str(&confirm_markup(view.name, view.sync));
    }
    html.push_str(r#"<p class="tc-hint">Survol du profil : repère blanc sur la trace 3D</p>"#);
    html
}

/// Linear mapping between the profile and its SVG box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileScale {
    pub d_max: f64,
    pub h_lo: f64,
    pub h_hi: f64,
}

impl ProfileScale {
    pub fn of(profile: &[ProfileSample]) -> Self {
        let d_max = profile.last().map(|s| s.d).unwrap_or(0.0).max(1.0);
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for s in profile {
            lo = lo.min(f64::from(s.h));
            hi = hi.max(f64::from(s.h));
        }
        if !lo.is_finite() {
            lo = 0.0;
            hi = 100.0;
        }
        let pad = ((hi - lo) * 0.08).max(20.0);
        Self {
            d_max,
            h_lo: lo - pad,
            h_hi: hi + pad,
        }
    }

    pub fn x(&self, d: f64) -> f64 {
        PLOT_LEFT + (d / self.d_max).clamp(0.0, 1.0) * (PLOT_RIGHT - PLOT_LEFT)
    }

    pub fn y(&self, h: f64) -> f64 {
        PLOT_BOTTOM - (h - self.h_lo) / (self.h_hi - self.h_lo) * (PLOT_BOTTOM - PLOT_TOP)
    }

    /// Distance under an SVG x coordinate.
    pub fn d_at(&self, x: f64) -> f64 {
        ((x - PLOT_LEFT) / (PLOT_RIGHT - PLOT_LEFT)).clamp(0.0, 1.0) * self.d_max
    }
}

fn nice_step(range: f64, max_ticks: f64, steps: &[f64]) -> f64 {
    steps
        .iter()
        .copied()
        .find(|step| range / step <= max_ticks)
        .unwrap_or(*steps.last().unwrap_or(&1.0))
}

/// Elevation profile: area at 22 %, 2 px line, altitude and km ticks, and a
/// hidden cursor the viewer moves on hover.
pub fn profile_svg(profile: &[ProfileSample], color: &str) -> String {
    let scale = ProfileScale::of(profile);
    let color = esc(color);
    let mut svg = format!(
        r#"<svg class="tc-profile" viewBox="0 0 {PROFILE_W} {PROFILE_H}" width="{PROFILE_W}" height="{PROFILE_H}" role="img" aria-label="Profil altimétrique">"#
    );
    let h_step = nice_step(
        scale.h_hi - scale.h_lo,
        4.0,
        &[25.0, 50.0, 100.0, 200.0, 250.0, 500.0, 1000.0],
    );
    let mut h = (scale.h_lo / h_step).ceil() * h_step;
    while h <= scale.h_hi {
        let y = scale.y(h);
        let label = if h_step >= 500.0 && h % 1000.0 != 0.0 || h_step < 500.0 {
            format_metres(h).replace("\u{202f}m", "")
        } else {
            format!("{}k", h / 1000.0)
        };
        svg.push_str(&format!(
            r#"<line class="tc-grid" x1="{PLOT_LEFT}" y1="{y:.1}" x2="{PLOT_RIGHT}" y2="{y:.1}"/><text class="tc-tick" x="{:.1}" y="{:.1}" text-anchor="end">{label}</text>"#,
            PLOT_LEFT - 4.0,
            y + 3.0
        ));
        h += h_step;
    }
    let km = scale.d_max / 1000.0;
    let d_step = nice_step(km, 5.0, &[0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0]);
    let mut k = 0.0;
    while k <= km + 1e-9 {
        let x = scale.x(k * 1000.0);
        let label = if d_step < 1.0 {
            format!("{:.1}", k).replace('.', ",")
        } else {
            format!("{k:.0}")
        };
        svg.push_str(&format!(
            r#"<text class="tc-tick" x="{x:.1}" y="{:.1}" text-anchor="middle">{label} km</text>"#,
            PROFILE_H - 4.0
        ));
        k += d_step;
    }
    if profile.len() >= 2 {
        let line: Vec<String> = profile
            .iter()
            .map(|s| format!("{:.1},{:.1}", scale.x(s.d), scale.y(f64::from(s.h))))
            .collect();
        let base = format!("{PLOT_BOTTOM:.1}");
        svg.push_str(&format!(
            r#"<polygon points="{:.1},{base} {} {:.1},{base}" fill="{color}" fill-opacity="0.22"/>"#,
            scale.x(0.0),
            line.join(" "),
            scale.x(scale.d_max),
        ));
        svg.push_str(&format!(
            r#"<polyline points="{}" fill="none" stroke="{color}" stroke-width="2" stroke-linejoin="round"/>"#,
            line.join(" ")
        ));
    }
    svg.push_str(&format!(
        r#"<g class="tc-cursor" visibility="hidden"><line class="tc-cursor-line" x1="0" y1="{PLOT_TOP}" x2="0" y2="{PLOT_BOTTOM}"/><circle class="tc-cursor-dot" cx="0" cy="0" r="4" stroke="{color}"/></g>"#
    ));
    svg.push_str(&format!(
        r#"<rect class="tc-hit" x="{PLOT_LEFT}" y="0" width="{}" height="{PROFILE_H}" fill="transparent"/>"#,
        PLOT_RIGHT - PLOT_LEFT
    ));
    svg.push_str("</svg>");
    format!(r#"<div class="tc-profile-box">{svg}<div class="tc-tip" hidden></div></div>"#)
}

/// `6,0 km · 3 050 m · pente 21 %`.
pub fn cursor_label(d: f64, h: f64, grade: Option<f64>) -> String {
    let mut text = format!("{} · {}", format_km(d), format_metres(h.round()));
    if let Some(grade) = grade {
        text.push_str(&format!(" · pente {}\u{a0}%", grade.round() as i64));
    }
    text
}

/// One import notification. Errors stay until closed.
pub fn toast_markup(ok: bool, file_name: &str, detail: &str, message: Option<&str>) -> String {
    let close = if ok {
        String::new()
    } else {
        r#"<button type="button" class="toast-close" data-action="close-toast" aria-label="Fermer la notification">×</button>"#
            .to_string()
    };
    let more = message
        .map(|m| format!(r#"<span class="toast-more">{}</span>"#, esc(m)))
        .unwrap_or_default();
    format!(
        r#"<span class="toast-dot" aria-hidden="true"></span><span class="toast-text"><span class="toast-line"><b>{}</b> · {}</span>{more}</span>{close}"#,
        esc(file_name),
        esc(detail)
    )
}

/// `1 trace · 8,9 km`.
pub fn import_summary(tracks: usize, distance_m: f64, clipped: bool) -> String {
    let noun = if tracks == 1 { "trace" } else { "traces" };
    let mut text = format!("{tracks} {noun} · {}", format_km(distance_m));
    if clipped {
        text.push_str(" · rognée à la zone");
    }
    text
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, visible: bool) -> TrackRow {
        TrackRow {
            id: id.into(),
            name: "Aneto <par> la Renclusa".into(),
            color: "#F0509B".into(),
            visible,
            selected: false,
            distance_m: 8_940.0,
            ascent_m: 1_549.4,
            clipped: false,
            sync: SyncStatus::Local,
        }
    }

    #[test]
    fn formats() {
        assert_eq!(format_km(8_940.0), "8,9\u{a0}km");
        assert_eq!(format_km(420.0), "0,4\u{a0}km");
        assert_eq!(format_km(11_800.0), "12\u{a0}km");
        assert_eq!(format_duration(45.0 * 60.0), "45\u{a0}min");
        assert_eq!(
            format_duration(3.0 * 3600.0 + 5.0 * 60.0),
            "3\u{a0}h\u{a0}05"
        );
        assert_eq!(
            row_summary(8_940.0, 1_549.4),
            "8,9\u{a0}km · D+ 1\u{202f}549\u{202f}m"
        );
        assert_eq!(
            cursor_label(6_000.0, 3_050.2, Some(21.3)),
            "6,0\u{a0}km · 3\u{202f}050\u{202f}m · pente 21\u{a0}%"
        );
    }

    fn tabs(tracks: usize) -> PanelTabs {
        use crate::photo_ui::PanelTab;
        PanelTabs {
            active: PanelTab::Tracks,
            tracks,
            photos: 0,
            unplaced: 0,
        }
    }

    #[test]
    fn panel_lists_tracks_with_badge_and_escapes_names() {
        let html = panel_markup(
            &tabs(2),
            &[row("a", true), row("b", false)],
            None,
            943_718,
            &AccountPanel::none(),
        );
        assert!(html.contains(r#"data-action="tab-tracks""#) && html.contains("(2)"));
        assert!(html.contains("Tout masquer"));
        assert!(html.contains("+ Importer un GPX"));
        assert!(html.contains("Aneto &lt;par&gt; la Renclusa"));
        assert!(!html.contains("<par>"));
        assert!(html.contains(
            r#"<span class="tp-badge is-local" title="Sur cet ordinateur seulement">Local</span>"#
        ));
        assert!(html.contains("masquée"));
        assert!(html.contains("2 traces locales · 0,9\u{a0}Mo dans ce navigateur"));
        let hidden = panel_markup(
            &tabs(1),
            &[row("b", false)],
            None,
            10,
            &AccountPanel::none(),
        );
        assert!(hidden.contains("Tout afficher"));
        let empty = panel_markup(&tabs(0), &[], None, 0, &AccountPanel::none());
        assert!(empty.contains("Aucune trace"));
        assert!(!empty.contains("Tout masquer"));
    }

    #[test]
    fn row_modes() {
        let rows = [row("a", true)];
        assert!(panel_markup(
            &tabs(1),
            &rows,
            Some(("a", RowMode::Menu)),
            0,
            &AccountPanel::none()
        )
        .contains(r#"data-action="rename""#));
        let rename = panel_markup(
            &tabs(1),
            &rows,
            Some(("a", RowMode::Rename)),
            0,
            &AccountPanel::none(),
        );
        assert!(rename.contains(r#"class="tp-rename""#));
        assert!(rename.contains(r#"value="Aneto &lt;par&gt; la Renclusa""#));
        let confirm = panel_markup(
            &tabs(1),
            &rows,
            Some(("a", RowMode::ConfirmDelete)),
            0,
            &AccountPanel::none(),
        );
        assert!(confirm.contains("Supprimer définitivement « Aneto &lt;par&gt; la Renclusa » ? Elle n’existe que dans ce navigateur."));
        assert!(!panel_markup(
            &tabs(1),
            &rows,
            Some(("other", RowMode::Menu)),
            0,
            &AccountPanel::none()
        )
        .contains("tp-menu"));
    }

    #[test]
    fn card_shows_stats_source_and_flags() {
        let profile = [
            ProfileSample {
                d: 0.0,
                h: 1890.0,
                x: 0.0,
                y: 0.0,
            },
            ProfileSample {
                d: 8_900.0,
                h: 3404.0,
                x: 1.0,
                y: 1.0,
            },
        ];
        let view = TrackCardView {
            id: "a",
            name: "Aneto",
            file_name: "aneto.gpx",
            color: "#F0509B",
            segments: 1,
            points: 412,
            raw_points: 3_120,
            stats: TrackStats {
                distance_m: 8_900.0,
                ascent_m: 1_549.0,
                descent_m: 35.0,
                min_ele_m: 1_890.0,
                max_ele_m: 3_404.0,
            },
            clipped: true,
            outside_m: 3_100.0,
            sync: SyncStatus::Local,
            duration_s: None,
            has_gpx_elevation: true,
            visible: true,
            confirm_delete: false,
            profile: &profile,
        };
        let html = track_card_markup(&view);
        for needle in [
            "aneto.gpx · 1 segment",
            ">Local<",
            "Altitudes : MNT",
            "Débordante, rognée · 3,1\u{a0}km hors emprise",
            "<dt>D+</dt><dd>1\u{202f}549\u{202f}m</dd>",
            "<dt>Alt. max</dt><dd>3\u{202f}404\u{202f}m</dd>",
            "<dt>Points</dt><dd>412</dd>",
            "MNT Copernicus GLO-30",
            "Les altitudes du GPX ne sont pas utilisées.",
            "Cadrer la trace",
            "<polyline",
        ] {
            assert!(html.contains(needle), "missing {needle}");
        }
        assert!(!html.contains("Durée"));
    }

    #[test]
    fn profile_scale_maps_both_ways() {
        let profile = [
            ProfileSample {
                d: 0.0,
                h: 2000.0,
                x: 0.0,
                y: 0.0,
            },
            ProfileSample {
                d: 5_000.0,
                h: 3000.0,
                x: 0.0,
                y: 0.0,
            },
        ];
        let scale = ProfileScale::of(&profile);
        assert_eq!(scale.x(0.0), PLOT_LEFT);
        assert_eq!(scale.x(5_000.0), PLOT_RIGHT);
        assert!((scale.d_at(scale.x(1_234.0)) - 1_234.0).abs() < 1e-6);
        assert!(scale.y(3000.0) < scale.y(2000.0));
        assert!(scale.y(3000.0) >= PLOT_TOP && scale.y(2000.0) <= PLOT_BOTTOM);
    }

    #[test]
    fn toasts() {
        let ok = toast_markup(true, "aneto.gpx", &import_summary(1, 8_900.0, false), None);
        assert!(ok.contains("<b>aneto.gpx</b> · 1 trace · 8,9\u{a0}km"));
        assert!(!ok.contains("toast-close"));
        let err = toast_markup(
            false,
            "luchon.gpx",
            "hors de la zone Maladeta",
            Some("détail"),
        );
        assert!(err.contains("toast-close"));
        assert!(err.contains("toast-more"));
    }
}
