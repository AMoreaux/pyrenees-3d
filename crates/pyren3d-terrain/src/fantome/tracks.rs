//! A re-imported ghost among the tracks (D32-24): its badge in the Traces
//! list and card (« Fantôme », « Durée simulée »), the duplicate rule by
//! class, the file fingerprint, and the exclusions (sync, comparison).
//!
//! The panel and card markup of US-11 are post-processed here rather than
//! changed, so their views and tests stay as they are.

use crate::sync_plan::LocalEntry;
use crate::track_store::StoredTrack;

/// The badge (neutral pill with a dashed border).
pub const BADGE: &str = "Fantôme";
/// Start within 2 min, distance within 5 % (same class only).
pub const DUPLICATE_START_S: f64 = 120.0;
pub const DUPLICATE_DISTANCE: f64 = 0.05;
pub const SAME_FILE: &str = "Cette trace est déjà dans la liste";

/// FNV-1a 64 of the file text, hexadecimal.
pub fn fingerprint(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Why an import is a duplicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Duplicate {
    /// The very same file: refused (« Cette trace est déjà dans la liste »).
    SameFile(String),
    /// Probably the same outing (start within 2 min, distance within 5 %),
    /// in the same class only (real with real, ghost with ghost).
    Probable(String),
}

fn first_time(t: &StoredTrack) -> Option<f64> {
    t.part_times.iter().flatten().flatten().copied().next()
}

/// The duplicate `new` would make among `existing`, if any.
pub fn duplicate_of(new: &StoredTrack, existing: &[StoredTrack]) -> Option<Duplicate> {
    if let Some(f) = &new.fingerprint {
        if let Some(t) = existing.iter().find(|t| t.fingerprint.as_ref() == Some(f)) {
            return Some(Duplicate::SameFile(t.name.clone()));
        }
    }
    let start = first_time(new)?;
    existing
        .iter()
        .filter(|t| t.ghost == new.ghost)
        .find(|t| {
            first_time(t).is_some_and(|s| (s - start).abs() <= DUPLICATE_START_S)
                && (t.stats.distance_m - new.stats.distance_m).abs()
                    <= DUPLICATE_DISTANCE * t.stats.distance_m.max(new.stats.distance_m)
        })
        .map(|t| Duplicate::Probable(t.name.clone()))
}

/// A track « Comparer à cette trace » (US-26) and any calibration may use:
/// never a ghost (D32-24).
pub fn comparable(t: &StoredTrack) -> bool {
    !t.ghost
}

/// The tracks the sync may see: ghosts are never inserted in `tracks` nor
/// offered for upload (6.6).
pub fn sync_entries(tracks: &[StoredTrack]) -> Vec<LocalEntry> {
    tracks
        .iter()
        .filter(|t| !t.ghost)
        .map(|t| LocalEntry {
            id: t.id.clone(),
            updated_at_ms: t.updated_at_ms,
            sync: t.sync,
        })
        .collect()
}

/// « Fantôme · Boucle du Forau d'Aiguallut · 7,4 km · D+ 390 m ».
pub fn tooltip(name: &str, distance_m: f64, ascent_m: f64) -> String {
    format!(
        "{BADGE} · {name} · {} · D+ {:.0}\u{202f}m",
        crate::sortie::text::km(distance_m),
        ascent_m
    )
}

fn badge(title: &str) -> String {
    format!(
        r#"<span class="tp-badge is-ghost" title="{}">{BADGE}</span>"#,
        crate::sortie::ui::esc(title)
    )
}

/// The Traces panel with the « Fantôme » badge after the name of each
/// ghost row: `(id, tooltip)`.
pub fn mark_rows(html: &str, ghosts: &[(String, String)]) -> String {
    let mut out = html.to_string();
    for (id, title) in ghosts {
        let row = format!(r#"data-track="{id}"><button"#);
        let Some(at) = out.find(&row) else {
            continue;
        };
        let Some(name) = out[at..].find(r#"<span class="tp-name">"#) else {
            continue;
        };
        let Some(close) = out[at + name..].find("</span>") else {
            continue;
        };
        let pos = at + name + close + "</span>".len();
        out.insert_str(pos, &badge(title));
    }
    out
}

/// The track card of a ghost: the badge replaces the altitude-source pill,
/// the duration reads « Durée simulée ».
pub fn mark_card(html: &str, title: &str) -> String {
    html.replacen(
        r#"<span class="tc-pill">Altitudes : MNT</span>"#,
        &format!(
            r#"<span class="tc-pill is-ghost" title="{}">{BADGE}</span>"#,
            crate::sortie::ui::esc(title)
        ),
        1,
    )
    .replacen("<dt>Durée</dt>", "<dt>Durée simulée</dt>", 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track_store::SyncStatus;
    use crate::track_ui::{panel_markup, track_card_markup, TrackCardView, TrackRow};
    use crate::TrackStats;

    fn track(id: &str, ghost: bool, t0: f64, d: f64) -> StoredTrack {
        let mut t: StoredTrack = serde_json::from_value(serde_json::json!({
            "version": 1, "id": id, "name": id, "source": "gpx",
            "original_filename": "x.gpx", "color": "#F0509B", "visible": true,
            "sync": "local", "created_at_ms": 0.0, "updated_at_ms": 0.0,
            "parts": [[[0.6, 42.6], [0.61, 42.61]]],
            "part_times": [[t0, t0 + 3600.0]],
            "stats": {"distance_m": d, "ascent_m": 0.0, "descent_m": 0.0, "min_ele_m": 0.0, "max_ele_m": 0.0},
            "elevation_source": "dem", "clipped": false, "outside_m": 0.0,
            "raw_point_count": 2, "point_count": 2, "segment_count": 1,
            "has_gpx_elevation": false, "duration_s": 3600.0,
            "bbox": {"west": 0.6, "east": 0.61, "south": 42.6, "north": 42.61}
        }))
        .unwrap();
        t.ghost = ghost;
        t
    }

    #[test]
    fn old_records_read_as_real_tracks() {
        let t = track("a", false, 0.0, 1.0);
        assert!(!t.ghost && t.fingerprint.is_none());
        let back = StoredTrack::from_json(&t.to_json()).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn duplicates_only_within_a_class_same_file_always() {
        let real = track("real", false, 1_000.0, 7_400.0);
        let ghost = track("ghost", true, 1_030.0, 7_450.0);
        // A ghost of the same start and distance is not a probable
        // duplicate of a real track, nor the reverse.
        assert_eq!(duplicate_of(&ghost, std::slice::from_ref(&real)), None);
        assert_eq!(duplicate_of(&real, std::slice::from_ref(&ghost)), None);
        let ghost2 = track("ghost2", true, 1_100.0, 7_500.0);
        assert_eq!(
            duplicate_of(&ghost2, std::slice::from_ref(&ghost)),
            Some(Duplicate::Probable("ghost".into()))
        );
        let far = track("far", true, 1_000.0 + 200.0, 7_450.0);
        assert_eq!(duplicate_of(&far, std::slice::from_ref(&ghost)), None);
        // The same file: refused whatever the class.
        let mut a = ghost.clone();
        a.fingerprint = Some(fingerprint("<gpx/>"));
        let mut b = track("again", true, 99_999.0, 1.0);
        b.fingerprint = Some(fingerprint("<gpx/>"));
        assert_eq!(
            duplicate_of(&b, &[a]),
            Some(Duplicate::SameFile("ghost".into()))
        );
        assert_ne!(fingerprint("a"), fingerprint("b"));
    }

    #[test]
    fn ghosts_are_never_compared() {
        assert!(comparable(&track("real", false, 0.0, 1.0)));
        assert!(!comparable(&track("ghost", true, 0.0, 1.0)));
    }

    #[test]
    fn ghosts_never_reach_the_sync_plan() {
        let real = track("real", false, 0.0, 1.0);
        let ghost = track("ghost", true, 0.0, 1.0);
        let entries = sync_entries(&[real, ghost]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "real");
        let plan = crate::sync_plan::plan_pull(&entries, &[]);
        assert_eq!(plan.offer, 1, "only the real local import is offered");
        assert_eq!(
            crate::sync_plan::plan_upload(&entries, false),
            vec!["real".to_string()]
        );
    }

    #[test]
    fn badge_in_the_list_and_the_card() {
        let rows = vec![
            TrackRow {
                id: "g1".into(),
                name: "Boucle".into(),
                color: "#fff".into(),
                visible: true,
                selected: false,
                distance_m: 7_400.0,
                ascent_m: 390.0,
                clipped: false,
                sync: SyncStatus::Local,
            },
            TrackRow {
                id: "r1".into(),
                name: "Vraie".into(),
                color: "#000".into(),
                visible: true,
                selected: false,
                distance_m: 1.0,
                ascent_m: 0.0,
                clipped: false,
                sync: SyncStatus::Local,
            },
        ];
        let tabs = crate::photo_ui::PanelTabs {
            active: crate::photo_ui::PanelTab::Tracks,
            tracks: 2,
            photos: 0,
            unplaced: 0,
        };
        let html = panel_markup(
            &tabs,
            &rows,
            None,
            0,
            &crate::account_ui::AccountPanel::none(),
        );
        let tip = tooltip("Boucle", 7_400.0, 390.0);
        assert_eq!(tip, "Fantôme · Boucle · 7,4\u{202f}km · D+ 390\u{202f}m");
        let marked = mark_rows(&html, &[("g1".into(), tip.clone())]);
        assert_eq!(marked.matches("is-ghost").count(), 1);
        let g = marked.find(r#"data-track="g1""#).unwrap();
        let r = marked.find(r#"data-track="r1""#).unwrap();
        let b = marked.find("is-ghost").unwrap();
        assert!(g < b && b < r);
        let card = track_card_markup(&TrackCardView {
            id: "g1",
            name: "Boucle",
            file_name: "fantome.gpx",
            color: "#fff",
            segments: 1,
            points: 10,
            raw_points: 10,
            stats: TrackStats::default(),
            clipped: false,
            outside_m: 0.0,
            sync: SyncStatus::Local,
            duration_s: Some(3_600.0),
            has_gpx_elevation: true,
            visible: true,
            confirm_delete: false,
            profile: &[],
        });
        let card = mark_card(&card, &tip);
        assert!(card.contains(">Fantôme</span>") && !card.contains("Altitudes : MNT</span>"));
        assert!(card.contains("Durée simulée"));
    }
}
