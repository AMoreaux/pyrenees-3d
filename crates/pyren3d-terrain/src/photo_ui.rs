//! Markup and wording of the photo UI (US-10): the panel tabs, the Photos
//! tab, the photo card, the thumbnails of the summit card, and the pin
//! clusters. Like `track_ui`, the viewer only mirrors these strings into the
//! page and routes clicks by `data-action`.

use crate::account_ui::{foot_markup, retry_button, AccountPanel};
use crate::gpx::{format_megabytes, group_digits};
use crate::peaks::format_metres;
use crate::photo_store::{PlacementSource, SyncStatus};
use crate::track_ui::RowMode;

/// Photo cards are a little wider than the summit card (Designer: 384 px).
pub const PHOTO_CARD_WIDTH_PX: f32 = 384.0;

/// The two tabs of the left panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelTab {
    #[default]
    Tracks,
    Photos,
}

/// What the tab strip shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelTabs {
    pub active: PanelTab,
    pub tracks: usize,
    pub photos: usize,
    /// Photos waiting for a position: the cyan pastille on the Photos tab.
    pub unplaced: usize,
}

/// `Traces · Photos` panel header: two tabs and the close button.
pub fn tabs_markup(tabs: &PanelTabs) -> String {
    let tab = |tab: PanelTab, action: &str, label: &str, count: usize, badge: usize| {
        let on = tabs.active == tab;
        let badge = if badge > 0 {
            format!(r#"<span class="tp-pastille" title="{badge} non placée(s)">{badge}</span>"#)
        } else {
            String::new()
        };
        format!(
            r#"<button type="button" role="tab" class="tp-tab{}" data-action="{action}" aria-selected="{on}">{label} <span class="tp-tab-n">({count})</span>{badge}</button>"#,
            if on { " is-active" } else { "" },
        )
    };
    format!(
        r#"<div class="tp-head tp-tabs" role="tablist" aria-label="Traces et photos">{}{}<button type="button" class="tp-close" data-action="close-panel" aria-label="Fermer le panneau (T)">×</button></div>"#,
        tab(PanelTab::Tracks, "tab-tracks", "Traces", tabs.tracks, 0),
        tab(
            PanelTab::Photos,
            "tab-photos",
            "Photos",
            tabs.photos,
            tabs.unplaced
        ),
    )
}

/// One photo line of the panel.
#[derive(Clone, Debug, PartialEq)]
pub struct PhotoRow {
    pub id: String,
    pub name: String,
    /// Secondary line: source, altitude, nearest summit.
    pub meta: String,
    pub thumb_url: Option<String>,
    pub placed: bool,
    pub selected: bool,
    pub sync: SyncStatus,
    /// Place, move and delete. False for a family photo the visitor does not own.
    pub editable: bool,
}

pub fn photos_panel_markup(
    tabs: &PanelTabs,
    rows: &[PhotoRow],
    active: Option<(&str, RowMode)>,
    storage_bytes: usize,
    account: &AccountPanel,
) -> String {
    let mut html = tabs_markup(tabs);
    html.push_str(&account.top_html);
    html.push_str(
        r#"<button type="button" class="tp-import" data-action="ph-add">+ Ajouter des photos</button>"#,
    );
    if rows.is_empty() {
        html.push_str(r#"<p class="tp-empty">Aucune photo. Glissez des photos JPEG, PNG ou WebP sur la vue, ou ajoutez-les avec le bouton ci-dessus. Celles dont le GPS est dans la zone sont posées sur le relief.</p>"#);
    }
    let section = |title: &str, rows: Vec<&PhotoRow>, html: &mut String| {
        if rows.is_empty() {
            return;
        }
        html.push_str(&format!(
            r#"<h3 class="tp-section">{title} ({})</h3><ul class="tp-list">"#,
            rows.len()
        ));
        for row in rows {
            let mode = active.and_then(|(id, mode)| (id == row.id).then_some(mode));
            html.push_str(&photo_row_markup(row, mode));
        }
        html.push_str("</ul>");
    };
    section(
        "Non placées",
        rows.iter().filter(|r| !r.placed).collect(),
        &mut html,
    );
    section(
        "Placées",
        rows.iter().filter(|r| r.placed).collect(),
        &mut html,
    );
    let count = rows.len();
    let local = rows.iter().filter(|r| r.sync == SyncStatus::Local).count();
    let noun = if count == 1 { "photo" } else { "photos" };
    let foot = if count == 0 {
        String::new()
    } else if local == count {
        let adj = if count == 1 { "locale" } else { "locales" };
        format!(
            "{count} {noun} {adj} · {} dans ce navigateur",
            crate::track_store::format_storage(storage_bytes)
        )
    } else {
        format!(
            "{count} {noun} · {} en cache local",
            crate::track_store::format_storage(storage_bytes)
        )
    };
    if tabs.unplaced > 0 {
        html.push_str(
            r#"<p class="tp-foot">Les photos non placées n’apparaissent pas sur le relief.</p>"#,
        );
    }
    if !foot.is_empty() {
        html.push_str(&format!(r#"<p class="tp-foot">{}</p>"#, esc(&foot)));
    }
    html.push_str(&foot_markup(account));
    html
}

fn photo_row_markup(row: &PhotoRow, mode: Option<RowMode>) -> String {
    let id = esc(&row.id);
    let name = esc(&row.name);
    let mut class = String::from("tp-row tp-photo");
    if row.selected {
        class.push_str(" is-selected");
    }
    if !row.placed {
        class.push_str(" is-unplaced");
    }
    let thumb = match &row.thumb_url {
        Some(url) => format!(
            r#"<img class="tp-thumb" src="{}" alt="" width="36" height="26" decoding="async" />"#,
            esc(url)
        ),
        None => r#"<span class="tp-thumb is-empty"></span>"#.to_string(),
    };
    let place_label = if row.placed { "Déplacer" } else { "Placer" };
    let place_button = if row.editable && !row.placed {
        r#"<button type="button" class="tp-place" data-action="ph-place">Placer</button>"#
            .to_string()
    } else {
        String::new()
    };
    let expanded = if row.editable && mode == Some(RowMode::Menu) {
        "true"
    } else {
        "false"
    };
    let menu_button = if row.editable {
        format!(
            r#"<button type="button" class="tp-more" data-action="ph-menu" aria-haspopup="menu" aria-expanded="{expanded}" aria-label="Actions pour « {name} »">⋯</button>"#
        )
    } else {
        String::new()
    };
    let mut html = format!(
        r#"<li class="{class}" data-photo="{id}">{thumb}<button type="button" class="tp-main" data-action="ph-open" title="{name}"><span class="tp-name">{name}</span><span class="tp-meta">{meta}</span></button>{place_button}{retry}{badge}{menu_button}"#,
        meta = esc(&row.meta),
        badge = row.sync.badge_markup(),
        retry = if row.sync == SyncStatus::SyncError {
            retry_button()
        } else {
            ""
        },
    );
    if row.editable {
        match mode {
            Some(RowMode::Menu) => html.push_str(&format!(
                r#"<div class="tp-menu" role="menu"><button type="button" role="menuitem" data-action="ph-place">{place_label}</button><button type="button" role="menuitem" class="is-danger" data-action="ph-delete">Supprimer</button></div>"#
            )),
            Some(RowMode::ConfirmDelete) => {
                html.push_str(&photo_confirm_markup(&row.name, "ph-", row.sync))
            }
            _ => {}
        }
    }
    html.push_str("</li>");
    html
}

fn photo_confirm_markup(name: &str, prefix: &str, sync: SyncStatus) -> String {
    let scope = if sync == SyncStatus::Local {
        "Elle n’existe que dans ce navigateur."
    } else {
        "Elle sera aussi supprimée de votre espace en ligne."
    };
    format!(
        r#"<div class="tp-confirm" role="alertdialog" aria-label="Confirmer la suppression"><p>Supprimer définitivement « {} » ? {scope}</p><button type="button" class="tp-danger" data-action="{prefix}delete-confirm">Supprimer</button><button type="button" class="tp-ghost" data-action="{prefix}delete-cancel">Annuler</button></div>"#,
        esc(name)
    )
}

/// The nearest catalogue summit shown on a photo card.
#[derive(Clone, Debug, PartialEq)]
pub struct NearSummit {
    pub id: u64,
    pub name: String,
    pub distance_m: f64,
}

/// Everything the photo card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct PhotoCardView<'a> {
    pub id: &'a str,
    pub file_name: &'a str,
    /// Object URL of the original, else of the thumbnail.
    pub image_url: Option<&'a str>,
    /// 1-based rank among the placed photos, and how many there are.
    pub rank: Option<(usize, usize)>,
    pub placed: bool,
    pub source: Option<PlacementSource>,
    pub lon: Option<f64>,
    pub lat: Option<f64>,
    /// `2 380 m` and whether it comes from EXIF (else the heightmap).
    pub altitude_m: Option<(f64, bool)>,
    pub taken_at: Option<&'a str>,
    pub near: Option<NearSummit>,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    pub sync: SyncStatus,
    pub confirm_delete: bool,
    /// Move and delete. False for a family photo the visitor does not own.
    pub editable: bool,
}

pub fn photo_card_markup(view: &PhotoCardView<'_>) -> String {
    let mut html = String::new();
    let counter = view
        .rank
        .filter(|(_, total)| *total > 1)
        .map(|(rank, total)| format!(r#"<span class="pc-count">{rank} / {total}</span>"#))
        .unwrap_or_default();
    let arrows = if view.rank.is_some_and(|(_, total)| total > 1) {
        r#"<button type="button" class="pc-nav is-prev" data-action="prev" aria-label="Photo précédente (←)">‹</button><button type="button" class="pc-nav is-next" data-action="next" aria-label="Photo suivante (→)">›</button>"#
    } else {
        ""
    };
    let img = match view.image_url {
        Some(url) => format!(
            r#"<img class="pc-img" src="{}" alt="{}" decoding="async" />"#,
            esc(url),
            esc(view.file_name)
        ),
        None => r#"<div class="pc-img is-empty"></div>"#.to_string(),
    };
    html.push_str(&format!(
        r#"<div class="pc-media">{img}{arrows}{counter}</div>"#
    ));
    html.push_str(&format!(
        r#"<h2 id="photo-card-title" class="pc-title">{}</h2>"#,
        esc(view.file_name)
    ));
    html.push_str(r#"<div class="tc-pills">"#);
    html.push_str(&view.sync.pill_markup());
    if !view.placed {
        html.push_str(r#"<span class="tc-pill is-unplaced">Non placée</span>"#);
    }
    html.push_str("</div>");

    html.push_str(r#"<dl class="pc-rows">"#);
    let row = |k: &str, v: String| format!(r#"<div class="pc-row"><dt>{k}</dt><dd>{v}</dd></div>"#);
    let position = match (view.placed, view.source, view.lon, view.lat) {
        (true, Some(source), Some(lon), Some(lat)) => {
            format!("{} · {}", source.label(), format_coordinates(lon, lat))
        }
        (true, None, Some(lon), Some(lat)) => format_coordinates(lon, lat),
        _ => "Non placée : elle n’apparaît pas sur le relief".to_string(),
    };
    html.push_str(&row("Position", esc(&position)));
    if view.placed {
        if let Some((metres, exif)) = view.altitude_m {
            let source = if exif { "EXIF" } else { "MNT" };
            html.push_str(&row(
                "Altitude",
                esc(&format!("{} ({source})", format_metres(metres.round()))),
            ));
        }
    }
    let taken = view
        .taken_at
        .and_then(format_taken)
        .unwrap_or_else(|| "date inconnue".to_string());
    html.push_str(&row("Prise le", esc(&taken)));
    if let Some(near) = &view.near {
        html.push_str(&row(
            "Proche de",
            format!(
                r#"<button type="button" class="pc-summit" data-action="summit" data-peak="{}">{}</button> <span class="pc-dist">à {}</span>"#,
                near.id,
                esc(&near.name),
                esc(&format_metres(near.distance_m.round()))
            ),
        ));
    }
    let size = format_megabytes(view.size_bytes);
    html.push_str(&row(
        "Fichier",
        esc(&format!("{} × {} · {size}", view.width, view.height)),
    ));
    html.push_str("</dl>");

    if view.editable {
        let place = if view.placed { "Déplacer" } else { "Placer" };
        html.push_str(&format!(
            r#"<div class="tc-actions"><button type="button" class="pc-primary" data-action="move">{place}</button><button type="button" class="tc-ghost" data-action="delete">Supprimer</button></div>"#
        ));
        if view.confirm_delete {
            html.push_str(&photo_confirm_markup(view.file_name, "", view.sync));
        }
    }
    html.push_str(r#"<p class="tc-hint">← → : photo précédente / suivante · Échap : fermer</p>"#);
    html
}

/// `Photos à moins de 500 m (n)` with thumbnails, for the summit card. Empty
/// when there is none.
pub fn summit_photos_markup(items: &[(String, String, Option<String>)]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut html = format!(
        r#"<div class="fiche-photos-k">Photos à moins de 500 m ({})</div><div class="fiche-photos-row">"#,
        items.len()
    );
    for (id, name, url) in items {
        let label = format!("Ouvrir la photo {name}");
        match url {
            Some(url) => html.push_str(&format!(
                r#"<button type="button" class="fiche-photo" data-photo="{}" aria-label="{}" title="{}"><img src="{}" alt="" width="64" height="48" decoding="async" /></button>"#,
                esc(id),
                esc(&label),
                esc(name),
                esc(url)
            )),
            None => html.push_str(&format!(
                r#"<button type="button" class="fiche-photo is-empty" data-photo="{}" aria-label="{}" title="{}"></button>"#,
                esc(id),
                esc(&label),
                esc(name)
            )),
        }
    }
    html.push_str("</div>");
    html
}

/// Secondary line of a panel row: source, altitude, nearest summit.
pub fn photo_meta(
    source: Option<PlacementSource>,
    altitude_m: Option<f64>,
    near_name: Option<&str>,
) -> String {
    let Some(source) = source else {
        return "Non placée".to_string();
    };
    let mut parts = vec![source.label().to_string()];
    if let Some(metres) = altitude_m {
        parts.push(format_metres(metres.round()));
    }
    if let Some(name) = near_name {
        parts.push(format!("près du {name}"));
    }
    parts.join(" · ")
}

/// `42,6620° N 0,6550° E`.
pub fn format_coordinates(lon: f64, lat: f64) -> String {
    let part = |value: f64, plus: char, minus: char| {
        let letter = if value >= 0.0 { plus } else { minus };
        let text = format!("{:.4}", value.abs()).replace('.', ",");
        format!("{text}° {letter}")
    };
    format!("{} {}", part(lat, 'N', 'S'), part(lon, 'E', 'W'))
}

const MONTHS: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];

/// `2025-07-12T09:14:05` to `12 juil. 2025 · 09:14`.
pub fn format_taken(iso: &str) -> Option<String> {
    let year: u32 = iso.get(0..4)?.parse().ok()?;
    let month: usize = iso.get(5..7)?.parse().ok()?;
    let day: u32 = iso.get(8..10)?.parse().ok()?;
    let time = iso.get(11..16)?;
    let month = MONTHS.get(month.checked_sub(1)?)?;
    let day = if day == 1 {
        "1er".to_string()
    } else {
        day.to_string()
    };
    Some(format!("{day} {month} {year} · {time}"))
}

/// Photos within a pin of each other collapse to one pin with a count.
#[derive(Clone, Debug, PartialEq)]
pub struct PinInput {
    pub id: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PinCluster {
    /// First is the one that is opened by a click (the nearest to the camera
    /// when the input is sorted that way).
    pub ids: Vec<String>,
    pub x: f32,
    pub y: f32,
}

/// Distance at which pins merge, CSS pixels (Designer).
pub const CLUSTER_RADIUS_PX: f32 = 24.0;

/// Greedy clustering in input order: a pin joins the first cluster whose
/// anchor is within `radius`, else starts its own.
pub fn cluster_pins(pins: &[PinInput], radius: f32) -> Vec<PinCluster> {
    let mut clusters: Vec<PinCluster> = Vec::new();
    for pin in pins {
        match clusters
            .iter_mut()
            .find(|c| (c.x - pin.x).hypot(c.y - pin.y) < radius)
        {
            Some(cluster) => cluster.ids.push(pin.id.clone()),
            None => clusters.push(PinCluster {
                ids: vec![pin.id.clone()],
                x: pin.x,
                y: pin.y,
            }),
        }
    }
    clusters
}

/// Camera pictogram in a rounded square, 22 px (Designer: « carré arrondi,
/// pictogramme d'appareil »). Square, never round like a summit.
pub const PIN_ICON: &str = r##"<svg viewBox="0 0 22 22" aria-hidden="true"><rect class="pp-body" x="0.75" y="0.75" width="20.5" height="20.5" rx="6"/><rect class="pp-lens-body" x="5" y="7" width="12" height="9" rx="2"/><circle class="pp-lens" cx="11" cy="11.5" r="2.6"/></svg>"##;

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `1 234` with narrow no-break spaces, for counts.
pub fn count_text(n: usize) -> String {
    group_digits(n as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(active: PanelTab) -> PanelTabs {
        PanelTabs {
            active,
            tracks: 2,
            photos: 5,
            unplaced: 3,
        }
    }

    fn row(id: &str, placed: bool) -> PhotoRow {
        PhotoRow {
            id: id.into(),
            name: format!("IMG_{id}.jpg"),
            meta: if placed {
                "GPS EXIF · 2\u{202f}380\u{202f}m".into()
            } else {
                "Non placée".into()
            },
            thumb_url: Some(format!("blob:test/{id}")),
            placed,
            selected: false,
            sync: SyncStatus::Local,
            editable: true,
        }
    }

    #[test]
    fn tabs_show_counts_and_the_unplaced_pastille() {
        let html = tabs_markup(&tabs(PanelTab::Photos));
        assert!(html.contains(r#"data-action="tab-tracks""#));
        assert!(html.contains(r#"aria-selected="true">Photos"#), "{html}");
        assert!(html.contains(r#"<span class="tp-pastille""#));
        assert!(html.contains(">3</span>"));
        let tracks_active = tabs_markup(&tabs(PanelTab::Tracks));
        assert!(tracks_active.contains(r#"tp-tab is-active" data-action="tab-tracks""#));
    }

    #[test]
    fn the_photos_tab_lists_unplaced_first_and_offers_placing() {
        let rows = [row("a", true), row("b", false)];
        let html = photos_panel_markup(
            &tabs(PanelTab::Photos),
            &rows,
            None,
            4_000_000,
            &AccountPanel::none(),
        );
        assert!(html.contains("+ Ajouter des photos"));
        let unplaced_at = html.find("Non placées (1)").expect("unplaced section");
        let placed_at = html.find("Placées (1)").expect("placed section");
        assert!(unplaced_at < placed_at);
        assert!(html.contains(r#"class="tp-place" data-action="ph-place""#));
        assert!(
            html.contains("2 photos locales · 3,8\u{a0}Mo dans ce navigateur"),
            "{html}"
        );
        assert!(html.contains("n’apparaissent pas sur le relief"));
        assert!(html.contains(
            r#"<span class="tp-badge is-local" title="Sur cet ordinateur seulement">Local</span>"#
        ));
    }

    #[test]
    fn an_empty_photos_tab_explains_how_to_add() {
        let empty = PanelTabs {
            unplaced: 0,
            photos: 0,
            ..tabs(PanelTab::Photos)
        };
        let html = photos_panel_markup(&empty, &[], None, 0, &AccountPanel::none());
        assert!(html.contains("Aucune photo."));
        assert!(!html.contains("tp-list"));
    }

    #[test]
    fn row_menu_and_delete_confirmation() {
        let rows = [row("a", true)];
        let menu = photos_panel_markup(
            &tabs(PanelTab::Photos),
            &rows,
            Some(("a", RowMode::Menu)),
            0,
            &AccountPanel::none(),
        );
        assert!(menu.contains(">Déplacer</button>"));
        assert!(menu.contains(r#"data-action="ph-delete""#));
        let confirm = photos_panel_markup(
            &tabs(PanelTab::Photos),
            &rows,
            Some(("a", RowMode::ConfirmDelete)),
            0,
            &AccountPanel::none(),
        );
        assert!(confirm.contains("Supprimer définitivement « IMG_a.jpg » ?"));
        assert!(confirm.contains(r#"data-action="ph-delete-confirm""#));
    }

    #[test]
    fn a_read_only_family_photo_has_no_edit_actions() {
        let mut row = row("a", true);
        row.editable = false;
        row.sync = SyncStatus::Synced;
        let html = photo_row_markup(&row, Some(RowMode::Menu));
        assert!(!html.contains("ph-menu"), "{html}");
        assert!(!html.contains("ph-place"), "{html}");
        assert!(!html.contains("ph-delete"), "{html}");
        assert!(html.contains(r#"data-action="ph-open""#), "{html}");
        let mut view = card();
        view.editable = false;
        view.sync = SyncStatus::Synced;
        view.confirm_delete = true;
        let html = photo_card_markup(&view);
        assert!(!html.contains(r#"data-action="move""#), "{html}");
        assert!(!html.contains(r#"data-action="delete""#), "{html}");
        assert!(!html.contains("alertdialog"), "{html}");
    }

    #[test]
    fn names_are_escaped() {
        let mut r = row("x", true);
        r.name = "<b>\"a\"</b>.jpg".into();
        let html = photos_panel_markup(
            &tabs(PanelTab::Photos),
            &[r],
            None,
            0,
            &AccountPanel::none(),
        );
        assert!(!html.contains("<b>"));
        assert!(html.contains("&lt;b&gt;&quot;a&quot;"));
    }

    fn card<'a>() -> PhotoCardView<'a> {
        PhotoCardView {
            id: "p1",
            file_name: "IMG_2034.jpg",
            image_url: Some("blob:test/p1"),
            rank: Some((2, 3)),
            placed: true,
            source: Some(PlacementSource::Exif),
            lon: Some(0.6575),
            lat: Some(42.6325),
            altitude_m: Some((3_402.0, true)),
            taken_at: Some("2025-07-12T09:14:05"),
            near: Some(NearSummit {
                id: 4_252_339_778,
                name: "Pico Aneto".into(),
                distance_m: 92.4,
            }),
            width: 4000,
            height: 3000,
            size_bytes: 4_200_000,
            sync: SyncStatus::Local,
            confirm_delete: false,
            editable: true,
        }
    }

    #[test]
    fn the_photo_card_shows_source_altitude_date_summit_and_badge() {
        let html = photo_card_markup(&card());
        assert!(html.contains(r#"<span class="tc-pill is-sync is-local""#));
        assert!(html.contains(">Local</span>"));
        assert!(html.contains("GPS EXIF · 42,6325° N 0,6575° E"), "{html}");
        assert!(html.contains("3\u{202f}402\u{202f}m (EXIF)"), "{html}");
        assert!(html.contains("12 juil. 2025 · 09:14"));
        assert!(html.contains(r#"data-action="summit" data-peak="4252339778">Pico Aneto</button>"#));
        assert!(html.contains("à 92\u{202f}m"), "{html}");
        assert!(html.contains("2 / 3"));
        assert!(html.contains(r#"data-action="prev""#) && html.contains(r#"data-action="next""#));
        assert!(html.contains(">Déplacer</button>"));
        assert!(html.contains("4000 × 3000"));
        assert!(!html.contains("alertdialog"));
    }

    #[test]
    fn a_hand_placed_photo_cites_the_heightmap_and_has_no_arrows_alone() {
        let mut view = card();
        view.source = Some(PlacementSource::Manual);
        view.altitude_m = Some((2_410.0, false));
        view.rank = Some((1, 1));
        view.near = None;
        view.confirm_delete = true;
        let html = photo_card_markup(&view);
        assert!(html.contains("Placée à la main · 42,6325° N 0,6575° E"));
        assert!(html.contains("2\u{202f}410\u{202f}m (MNT)"));
        assert!(!html.contains(r#"data-action="prev""#));
        assert!(!html.contains("Proche de"));
        assert!(html.contains("alertdialog"));
        assert!(html.contains("Elle n’existe que dans ce navigateur"));
    }

    #[test]
    fn an_unplaced_photo_card_offers_placer_and_says_it_is_off_the_relief() {
        let mut view = card();
        view.placed = false;
        view.source = None;
        view.lon = None;
        view.lat = None;
        view.near = None;
        view.taken_at = None;
        let html = photo_card_markup(&view);
        assert!(html.contains(">Placer</button>"));
        assert!(html.contains("Non placée : elle n’apparaît pas sur le relief"));
        assert!(html.contains(r#"<span class="tc-pill is-unplaced">Non placée</span>"#));
        assert!(html.contains("date inconnue"));
        assert!(!html.contains("Altitude"));
    }

    #[test]
    fn summit_card_thumbnails_row() {
        assert_eq!(summit_photos_markup(&[]), "");
        let html = summit_photos_markup(&[
            ("a".into(), "IMG_1.jpg".into(), Some("blob:a".into())),
            ("b".into(), "IMG_2.jpg".into(), None),
        ]);
        assert!(html.contains("Photos à moins de 500 m (2)"));
        assert!(html.contains(r#"data-photo="a""#) && html.contains(r#"src="blob:a""#));
        assert!(html.contains("fiche-photo is-empty"));
    }

    #[test]
    fn coordinates_and_dates_in_french() {
        assert_eq!(format_coordinates(0.6575, 42.6325), "42,6325° N 0,6575° E");
        assert_eq!(format_coordinates(-70.25, -33.5), "33,5000° S 70,2500° W");
        assert_eq!(
            format_taken("2025-07-12T09:14:05").as_deref(),
            Some("12 juil. 2025 · 09:14")
        );
        assert_eq!(
            format_taken("2024-12-01T23:59:59").as_deref(),
            Some("1er déc. 2024 · 23:59")
        );
        assert_eq!(format_taken("nope"), None);
        assert_eq!(format_taken("2025-13-01T00:00:00"), None);
    }

    #[test]
    fn meta_lines() {
        assert_eq!(photo_meta(None, None, None), "Non placée");
        assert_eq!(
            photo_meta(
                Some(PlacementSource::Exif),
                Some(2_380.0),
                Some("Pico Aneto")
            ),
            "GPS EXIF · 2\u{202f}380\u{202f}m · près du Pico Aneto"
        );
        assert_eq!(
            photo_meta(Some(PlacementSource::Manual), None, None),
            "Placée à la main"
        );
    }

    #[test]
    fn pins_within_24_px_merge_with_a_count() {
        let pins = [
            PinInput {
                id: "a".into(),
                x: 100.0,
                y: 100.0,
            },
            PinInput {
                id: "b".into(),
                x: 110.0,
                y: 108.0,
            },
            PinInput {
                id: "c".into(),
                x: 300.0,
                y: 100.0,
            },
            PinInput {
                id: "d".into(),
                x: 100.0,
                y: 124.5,
            },
        ];
        let clusters = cluster_pins(&pins, CLUSTER_RADIUS_PX);
        assert_eq!(clusters.len(), 3);
        assert_eq!(clusters[0].ids, ["a", "b"]);
        assert_eq!((clusters[0].x, clusters[0].y), (100.0, 100.0));
        assert_eq!(clusters[1].ids, ["c"]);
        // 24.5 px away: its own pin.
        assert_eq!(clusters[2].ids, ["d"]);
        assert!(cluster_pins(&[], 24.0).is_empty());
    }
}
