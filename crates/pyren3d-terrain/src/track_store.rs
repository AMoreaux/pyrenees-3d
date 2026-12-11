//! The record a track is stored as, in the browser and later in Supabase.
//!
//! Every track is cached in IndexedDB. With an account (US-13) the Supabase
//! `tracks` table is the source of truth; [`SupabaseTrackRow`] is the row it
//! expects (`supabase/migrations/20261201000000_tracks.sql`, plus
//! `point_times` from `20261201020000_track_point_times.sql`).

use serde::{Deserialize, Serialize};

use crate::projection::LocalProjection;
use crate::tileindex::Wgs84Bounds;
use crate::track::{LocalPoint, TrackGeometry, TrackStats};

/// Version of the JSON stored in IndexedDB.
pub const STORED_TRACK_VERSION: u32 = 1;

/// Where a stored track stands with respect to Supabase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStatus {
    /// Imported without an account. Only in this browser. Badge « Local ».
    #[default]
    Local,
    /// Signed in, waiting for an upload (US-13).
    PendingSync,
    /// Row exists in Supabase; IndexedDB is a cache.
    Synced,
    /// The last upload failed; retried later.
    SyncError,
}

impl SyncStatus {
    /// Badge shown in the panel and the card.
    pub fn badge(self) -> &'static str {
        match self {
            SyncStatus::Local => "Local",
            SyncStatus::PendingSync => "À synchroniser",
            SyncStatus::Synced => "Synchronisée",
            SyncStatus::SyncError => "Échec de synchro",
        }
    }

    /// Modifier of the `tp-badge` / `tc-pill` class.
    pub fn css_class(self) -> &'static str {
        match self {
            SyncStatus::Local => "is-local",
            SyncStatus::PendingSync => "is-pending",
            SyncStatus::Synced => "is-synced",
            SyncStatus::SyncError => "is-error",
        }
    }

    /// Tooltip of the badge. « Sur cet ordinateur seulement » for a local import.
    pub fn title(self) -> &'static str {
        match self {
            SyncStatus::Local => "Sur cet ordinateur seulement",
            SyncStatus::PendingSync => "En cours d’envoi vers votre espace en ligne",
            SyncStatus::Synced => "Dans votre espace en ligne",
            SyncStatus::SyncError => "L’envoi a échoué : l’élément reste sur cet ordinateur",
        }
    }

    /// The row badge. A synced element has none (Designer).
    pub fn badge_markup(self) -> String {
        if self == SyncStatus::Synced {
            return String::new();
        }
        format!(
            r#"<span class="tp-badge {}" title="{}">{}</span>"#,
            self.css_class(),
            self.title(),
            self.badge()
        )
    }

    /// The pill of a card, empty for a synced element.
    pub fn pill_markup(self) -> String {
        if self == SyncStatus::Synced {
            return String::new();
        }
        format!(
            r#"<span class="tc-pill is-sync {}" title="{}">{}</span>"#,
            self.css_class(),
            self.title(),
            self.badge()
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackSource {
    #[default]
    Gpx,
    Strava,
}

impl TrackSource {
    pub fn as_str(self) -> &'static str {
        match self {
            TrackSource::Gpx => "gpx",
            TrackSource::Strava => "strava",
        }
    }
}

/// One track as stored. Geometry is the clipped, simplified polyline in
/// WGS 84 degrees (`[lon, lat]`, 6 decimals ≈ 0.1 m); the viewer re-drapes it
/// on the heightmap after every load. The original GPX text is not kept in
/// the browser.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredTrack {
    pub version: u32,
    /// UUID v4, also the future Supabase primary key.
    pub id: String,
    pub name: String,
    pub source: TrackSource,
    pub original_filename: String,
    pub color: String,
    pub visible: bool,
    pub sync: SyncStatus,
    /// Milliseconds since the Unix epoch.
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    /// Parts after clipping, `[lon, lat]`.
    pub parts: Vec<Vec<[f64; 2]>>,
    /// Time of each point of `parts`, same shape (one list per part, one
    /// value per point), in seconds since 1970-01-01 00:00 UTC; `None` where
    /// the GPX had no `<time>`. Empty for a record written before this field
    /// existed (`serde(default)`, no version bump) or pulled from a server
    /// without the `point_times` column. Read it through [`Self::point_time`].
    #[serde(default)]
    pub part_times: Vec<Vec<Option<f64>>>,
    pub stats: TrackStats,
    /// Always `"dem"` today: heights come from the Copernicus heightmap.
    pub elevation_source: String,
    pub clipped: bool,
    pub outside_m: f64,
    pub raw_point_count: u32,
    pub point_count: u32,
    pub segment_count: u32,
    pub has_gpx_elevation: bool,
    pub duration_s: Option<f64>,
    pub bbox: Wgs84Bounds,
    /// US-32: a re-imported ghost (« Fantôme »): local only, never synced,
    /// never compared nor used for a calibration.
    #[serde(default)]
    pub ghost: bool,
    /// US-32: fingerprint of the imported file (« Cette trace est déjà dans
    /// la liste »); `None` for records written before.
    #[serde(default)]
    pub fingerprint: Option<String>,
}

impl StoredTrack {
    #[allow(clippy::too_many_arguments)]
    pub fn from_geometry(
        id: String,
        name: String,
        original_filename: String,
        color: String,
        now_ms: f64,
        projection: &LocalProjection,
        geometry: &TrackGeometry,
        stats: TrackStats,
    ) -> Self {
        let parts: Vec<Vec<[f64; 2]>> = geometry
            .parts
            .iter()
            .map(|part| {
                part.iter()
                    .map(|p| {
                        let (lon, lat) = projection.to_wgs84(p.x, p.y);
                        [round6(lon), round6(lat)]
                    })
                    .collect()
            })
            .collect();
        let part_times: Vec<Vec<Option<f64>>> = geometry
            .parts
            .iter()
            .map(|part| part.iter().map(|p| p.time_s).collect())
            .collect();
        let bbox = bbox_of(&parts);
        Self {
            version: STORED_TRACK_VERSION,
            id,
            name,
            source: TrackSource::Gpx,
            original_filename,
            color,
            visible: true,
            sync: SyncStatus::Local,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            parts,
            part_times,
            stats,
            elevation_source: "dem".to_string(),
            clipped: geometry.clipped,
            outside_m: geometry.outside_m,
            raw_point_count: geometry.raw_points as u32,
            point_count: geometry.kept_points as u32,
            segment_count: geometry.segments as u32,
            has_gpx_elevation: geometry.has_gpx_elevation,
            duration_s: geometry.duration_s,
            bbox,
            ghost: false,
            fingerprint: None,
        }
    }

    /// Parts in the tileset frame, ready to drape.
    pub fn local_parts(&self, projection: &LocalProjection) -> Vec<Vec<(f64, f64)>> {
        self.parts
            .iter()
            .map(|part| {
                part.iter()
                    .map(|&[lon, lat]| projection.to_local(lon, lat))
                    .collect()
            })
            .collect()
    }

    /// Same parts as [`LocalPoint`]s.
    pub fn local_points(&self, projection: &LocalProjection) -> Vec<Vec<LocalPoint>> {
        self.local_parts(projection)
            .into_iter()
            .map(|part| {
                part.into_iter()
                    .map(|(x, y)| LocalPoint::xy(x, y))
                    .collect()
            })
            .collect()
    }

    /// Time of point `index` of part `part` (seconds since the epoch, UTC),
    /// `None` when unknown. Safe on any shape of `part_times`.
    pub fn point_time(&self, part: usize, index: usize) -> Option<f64> {
        self.part_times.get(part)?.get(index).copied().flatten()
    }

    /// True when at least one point has a time.
    pub fn has_point_times(&self) -> bool {
        self.part_times.iter().flatten().any(Option::is_some)
    }

    /// Like [`Self::local_points`], with the stored time of every point.
    pub fn local_points_with_time(&self, projection: &LocalProjection) -> Vec<Vec<LocalPoint>> {
        self.local_points(projection)
            .into_iter()
            .enumerate()
            .map(|(p, part)| {
                part.into_iter()
                    .enumerate()
                    .map(|(i, mut point)| {
                        point.time_s = self.point_time(p, i);
                        point
                    })
                    .collect()
            })
            .collect()
    }

    /// `point_times` for `public.tracks`: an array parallel to
    /// `geometry.coordinates`, or `None` (SQL `null`) when no point has a time.
    pub fn point_times_json(&self) -> Option<serde_json::Value> {
        if !self.has_point_times() {
            return None;
        }
        let lists: Vec<Vec<Option<f64>>> = self
            .parts
            .iter()
            .enumerate()
            .map(|(p, part)| (0..part.len()).map(|i| self.point_time(p, i)).collect())
            .collect();
        Some(serde_json::json!(lists))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// `None` for a record this build cannot read; the viewer skips it.
    pub fn from_json(text: &str) -> Option<Self> {
        let track: StoredTrack = serde_json::from_str(text).ok()?;
        (track.version == STORED_TRACK_VERSION && !track.parts.is_empty()).then_some(track)
    }

    /// Row for `public.tracks`. `owner`, `created_at` and `updated_at` are
    /// filled by the database defaults and trigger.
    pub fn to_supabase_row(&self) -> SupabaseTrackRow {
        SupabaseTrackRow {
            id: self.id.clone(),
            name: self.name.clone(),
            source: self.source.as_str().to_string(),
            original_filename: self.original_filename.clone(),
            geometry: serde_json::json!({
                "type": "MultiLineString",
                "coordinates": self.parts,
            }),
            color: self.color.clone(),
            visible: self.visible,
            distance_m: self.stats.distance_m,
            ascent_m: self.stats.ascent_m,
            descent_m: self.stats.descent_m,
            min_ele_m: self.stats.min_ele_m,
            max_ele_m: self.stats.max_ele_m,
            elevation_source: self.elevation_source.clone(),
            point_count: self.point_count,
            raw_point_count: self.raw_point_count,
            segment_count: self.segment_count,
            clipped: self.clipped,
            outside_m: self.outside_m,
            duration_s: self.duration_s,
            point_times: self.point_times_json(),
            bbox_west: self.bbox.west,
            bbox_south: self.bbox.south,
            bbox_east: self.bbox.east,
            bbox_north: self.bbox.north,
        }
    }
}

/// Columns of `public.tracks` written by the client (see the migration).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SupabaseTrackRow {
    pub id: String,
    pub name: String,
    pub source: String,
    pub original_filename: String,
    /// GeoJSON `MultiLineString`, WGS 84 `[lon, lat]`.
    pub geometry: serde_json::Value,
    pub color: String,
    pub visible: bool,
    pub distance_m: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    pub min_ele_m: f64,
    pub max_ele_m: f64,
    pub elevation_source: String,
    pub point_count: u32,
    pub raw_point_count: u32,
    pub segment_count: u32,
    pub clipped: bool,
    pub outside_m: f64,
    pub duration_s: Option<f64>,
    /// Per-point times, parallel to `geometry.coordinates` (seconds since
    /// the epoch, UTC, `null` for a point without `<time>`); `null` when the
    /// track has none. Column added by `20261201020000_track_point_times.sql`;
    /// see [`is_missing_point_times_column`] for a server without it. Left out
    /// of the JSON when the track has no times, so a track without times never
    /// mentions the column (works before and after the migration).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_times: Option<serde_json::Value>,
    pub bbox_west: f64,
    pub bbox_south: f64,
    pub bbox_east: f64,
    pub bbox_north: f64,
}

/// Name of the column added by `20261201020000_track_point_times.sql`.
pub const POINT_TIMES_COLUMN: &str = "point_times";

/// True when PostgREST refused a write because `public.tracks` has no
/// `point_times` column yet (the migration is not applied): error `PGRST204`
/// « Could not find the 'point_times' column of 'tracks' in the schema
/// cache ». The client then sends the same row again without that field.
pub fn is_missing_point_times_column(code: Option<&str>, message: &str) -> bool {
    code == Some("PGRST204") && message.contains(POINT_TIMES_COLUMN)
}

/// Reads a `point_times` value back into the shape of `parts`: one list per
/// part, one entry per point. Missing, `null` or malformed input gives an
/// empty list (no times); a list too short is padded with `None`, one too
/// long is cut, a non-number is `None`. Never panics.
pub fn point_times_from_json(
    value: Option<&serde_json::Value>,
    parts: &[Vec<[f64; 2]>],
) -> Vec<Vec<Option<f64>>> {
    let Some(lines) = value.and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let times: Vec<Vec<Option<f64>>> = parts
        .iter()
        .enumerate()
        .map(|(p, part)| {
            let line = lines.get(p).and_then(serde_json::Value::as_array);
            (0..part.len())
                .map(|i| {
                    line.and_then(|l| l.get(i))
                        .and_then(serde_json::Value::as_f64)
                        .filter(|t| t.is_finite())
                })
                .collect()
        })
        .collect();
    if times.iter().flatten().any(Option::is_some) {
        times
    } else {
        Vec::new()
    }
}

fn round6(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}

pub(crate) fn bbox_of(parts: &[Vec<[f64; 2]>]) -> Wgs84Bounds {
    let mut b = Wgs84Bounds {
        west: f64::INFINITY,
        south: f64::INFINITY,
        east: f64::NEG_INFINITY,
        north: f64::NEG_INFINITY,
    };
    for &[lon, lat] in parts.iter().flatten() {
        b.west = b.west.min(lon);
        b.east = b.east.max(lon);
        b.south = b.south.min(lat);
        b.north = b.north.max(lat);
    }
    if !b.west.is_finite() {
        b = Wgs84Bounds {
            west: 0.0,
            south: 0.0,
            east: 0.0,
            north: 0.0,
        };
    }
    b
}

/// `0,9 Mo` for the panel footer (UTF-8 bytes of the stored JSON).
pub fn format_storage(bytes: usize) -> String {
    if bytes < 100 * 1024 {
        let ko = (bytes as f64 / 1024.0).ceil().max(1.0) as u64;
        format!("{ko}\u{a0}Ko")
    } else {
        crate::gpx::format_megabytes(bytes as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::LocalPoint;

    fn sample() -> StoredTrack {
        let projection = LocalProjection::local_equirectangular(0.615, 42.64);
        let (x0, y0) = projection.to_local(0.64, 42.69);
        let (x1, y1) = projection.to_local(0.656_65, 42.631_15);
        let geometry = TrackGeometry {
            parts: vec![vec![LocalPoint::xy(x0, y0), LocalPoint::xy(x1, y1)]],
            clipped: true,
            outside_m: 3_100.0,
            raw_points: 1_200,
            kept_points: 2,
            segments: 1,
            duration_s: Some(3_600.0),
            has_gpx_elevation: true,
        };
        StoredTrack::from_geometry(
            "6f1c2a7e-9b1d-4a51-8f43-1d2e3c4b5a69".into(),
            "Aneto par la Renclusa".into(),
            "aneto.gpx".into(),
            "#F0509B".into(),
            1_764_547_200_000.0,
            &projection,
            &geometry,
            TrackStats {
                distance_m: 8_900.0,
                ascent_m: 1_549.0,
                descent_m: 35.0,
                min_ele_m: 1_890.0,
                max_ele_m: 3_404.0,
            },
        )
    }

    #[test]
    fn new_tracks_are_local_and_visible() {
        let track = sample();
        assert_eq!(track.sync, SyncStatus::Local);
        assert_eq!(track.sync.badge(), "Local");
        assert!(track.visible);
        assert_eq!(track.parts[0][0], [0.64, 42.69]);
        assert_eq!(track.bbox.west, 0.64);
        assert_eq!(track.bbox.south, 42.631_15);
    }

    #[test]
    fn json_roundtrip_and_version_check() {
        let track = sample();
        let json = track.to_json();
        assert!(json.contains("\"sync\":\"local\""), "{json}");
        assert_eq!(StoredTrack::from_json(&json), Some(track.clone()));
        let future = json.replace("\"version\":1", "\"version\":99");
        assert_eq!(StoredTrack::from_json(&future), None);
        assert_eq!(StoredTrack::from_json("not json"), None);
        let pending = json.replace("\"sync\":\"local\"", "\"sync\":\"pending_sync\"");
        assert_eq!(
            StoredTrack::from_json(&pending).unwrap().sync,
            SyncStatus::PendingSync
        );
    }

    #[test]
    fn reloaded_geometry_lands_where_it_was() {
        let projection = LocalProjection::local_equirectangular(0.615, 42.64);
        let track = sample();
        let local = track.local_parts(&projection);
        let (x, y) = projection.to_local(0.64, 42.69);
        assert!((local[0][0].0 - x).abs() < 0.2 && (local[0][0].1 - y).abs() < 0.2);
    }

    #[test]
    fn supabase_row_matches_the_migration_columns() {
        let row = sample().to_supabase_row();
        let value = serde_json::to_value(&row).unwrap();
        let keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let migration = include_str!("../../../supabase/migrations/20261201000000_tracks.sql");
        let times =
            include_str!("../../../supabase/migrations/20261201020000_track_point_times.sql");
        for key in keys {
            assert!(
                migration.contains(&format!("  {key} "))
                    || times.contains(&format!("add column if not exists {key} jsonb")),
                "column {key} is missing from the migrations"
            );
        }
        assert!(
            times.contains("alter table public.tracks add column if not exists point_times jsonb;")
        );
        assert_eq!(value["source"], "gpx");
        assert_eq!(value["geometry"]["type"], "MultiLineString");
        assert_eq!(value["geometry"]["coordinates"][0][1][0], 0.656_65);
    }

    const TIMED_GPX: &str = r#"<?xml version="1.0"?>
<gpx version="1.1" creator="test" xmlns="http://www.topografix.com/GPX/1/1">
  <trk><name>Matin</name><trkseg>
    <trkpt lat="42.6300" lon="0.6400"><ele>2000</ele><time>2026-07-14T06:00:00Z</time></trkpt>
    <trkpt lat="42.6360" lon="0.6450"><ele>2050</ele></trkpt>
    <trkpt lat="42.6340" lon="0.6500"><ele>2100</ele><time>2026-07-14T06:20:00Z</time></trkpt>
    <trkpt lat="42.6400" lon="0.6400"><ele>2200</ele><time>2026-07-14T06:40:00+02:00</time></trkpt>
  </trkseg></trk>
</gpx>"#;

    fn timed_track() -> StoredTrack {
        let projection = LocalProjection::local_equirectangular(0.615, 42.64);
        let (x0, y0) = projection.to_local(0.50, 42.57);
        let (x1, y1) = projection.to_local(0.73, 42.71);
        let bounds = crate::AreaBounds {
            min_x: x0,
            max_x: x1,
            min_y: y0,
            max_y: y1,
        };
        let file = crate::gpx::parse_gpx(TIMED_GPX).unwrap();
        let geometry =
            crate::track::prepare_track(&projection, &bounds, &file.tracks[0].segments).unwrap();
        StoredTrack::from_geometry(
            "0b5f2b7e-1111-4a51-8f43-1d2e3c4b5a69".into(),
            "Matin".into(),
            "matin.gpx".into(),
            "#F0509B".into(),
            1_764_547_200_000.0,
            &projection,
            &geometry,
            TrackStats::default(),
        )
    }

    #[test]
    fn gpx_times_are_kept_per_point() {
        let track = timed_track();
        let six = crate::gpx::parse_iso8601("2026-07-14T06:00:00Z").unwrap();
        // Same shape as the parts.
        assert_eq!(track.part_times.len(), track.parts.len());
        for (times, part) in track.part_times.iter().zip(&track.parts) {
            assert_eq!(times.len(), part.len());
        }
        // Douglas–Peucker keeps original points: their own times.
        let first = &track.part_times[0];
        assert_eq!(first[0], Some(six));
        assert_eq!(*first.last().unwrap(), Some(six - 7_200.0 + 2_400.0));
        let untimed = track.parts[0]
            .iter()
            .position(|&[lon, _]| (lon - 0.645).abs() < 1e-9)
            .expect("the bend is kept by the simplification");
        assert_eq!(first[untimed], None, "the point without <time> stays None");
        assert_eq!(first.len(), 4);
        assert!(track.has_point_times());
        assert_eq!(track.point_time(0, 0), Some(six));
        assert_eq!(track.point_time(5, 0), None);
        let projection = LocalProjection::local_equirectangular(0.615, 42.64);
        let with_time = track.local_points_with_time(&projection);
        assert_eq!(with_time[0][0].time_s, Some(six));
        // `local_points` is unchanged: no times.
        assert!(track.local_points(&projection)[0]
            .iter()
            .all(|p| p.time_s.is_none()));
    }

    #[test]
    fn indexeddb_json_with_and_without_times() {
        let track = timed_track();
        let json = track.to_json();
        assert!(json.contains("\"part_times\""), "{json}");
        assert_eq!(StoredTrack::from_json(&json), Some(track.clone()));
        // A record written before the field existed still loads, same version.
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value.as_object_mut().unwrap().remove("part_times");
        let old = StoredTrack::from_json(&value.to_string()).unwrap();
        assert!(old.part_times.is_empty());
        assert_eq!(old.version, STORED_TRACK_VERSION);
        assert_eq!(old.point_time(0, 0), None);
        assert!(!old.has_point_times());
        assert_eq!(old.to_supabase_row().point_times, None);
        // A track with no time at all.
        let untimed = sample();
        assert!(untimed.part_times.iter().flatten().all(Option::is_none));
        assert_eq!(untimed.to_supabase_row().point_times, None);
    }

    #[test]
    fn supabase_row_round_trips_point_times() {
        let track = timed_track();
        let row = serde_json::to_value(track.to_supabase_row()).unwrap();
        let times = row["point_times"].as_array().unwrap();
        let coordinates = row["geometry"]["coordinates"].as_array().unwrap();
        assert_eq!(times.len(), coordinates.len());
        assert_eq!(
            times[0].as_array().unwrap().len(),
            coordinates[0].as_array().unwrap().len()
        );
        assert!(times[0].as_array().unwrap().iter().any(|t| t.is_null()));
        let mut server = row.clone();
        server["created_at"] = "2026-12-01T10:00:00+00:00".into();
        server["updated_at"] = "2026-12-01T10:00:00+00:00".into();
        let back = StoredTrack::from_server_row(&server).unwrap();
        assert_eq!(back.parts, track.parts);
        assert_eq!(back.part_times, track.part_times);
        // Missing, null or wrong shapes never panic and keep the lengths.
        for broken in [
            serde_json::Value::Null,
            serde_json::json!("x"),
            serde_json::json!([]),
            serde_json::json!([[null, null]]),
        ] {
            let mut row = server.clone();
            row["point_times"] = broken;
            assert!(StoredTrack::from_server_row(&row)
                .unwrap()
                .part_times
                .is_empty());
        }
        let mut row = server.clone();
        row.as_object_mut().unwrap().remove("point_times");
        assert!(StoredTrack::from_server_row(&row)
            .unwrap()
            .part_times
            .is_empty());
        let mut short = server.clone();
        short["point_times"] = serde_json::json!([[12.0, "x"], [1.0, 2.0]]);
        let padded = StoredTrack::from_server_row(&short).unwrap();
        assert_eq!(padded.part_times.len(), padded.parts.len());
        assert_eq!(padded.part_times[0].len(), padded.parts[0].len());
        assert_eq!(padded.part_times[0][0], Some(12.0));
        assert_eq!(padded.part_times[0][1], None);
        assert!(padded.part_times[0][2..].iter().all(Option::is_none));
    }

    #[test]
    fn missing_point_times_column_is_recognised() {
        let message = "Could not find the 'point_times' column of 'tracks' in the schema cache";
        assert!(is_missing_point_times_column(Some("PGRST204"), message));
        assert!(!is_missing_point_times_column(
            Some("PGRST204"),
            "Could not find the 'color' column of 'tracks' in the schema cache"
        ));
        assert!(!is_missing_point_times_column(Some("42501"), message));
        assert!(!is_missing_point_times_column(None, message));
    }

    #[test]
    fn storage_sizes() {
        assert_eq!(format_storage(10), "1\u{a0}Ko");
        assert_eq!(format_storage(50 * 1024), "50\u{a0}Ko");
        assert_eq!(format_storage(943_718), "0,9\u{a0}Mo");
    }
}
