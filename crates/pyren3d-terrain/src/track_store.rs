//! The record a track is stored as, in the browser and later in Supabase.
//!
//! Today every track lives in IndexedDB only and is [`SyncStatus::Local`].
//! US-13 (account) will add the Supabase `tracks` table as the source of
//! truth; [`SupabaseTrackRow`] is the row that table expects
//! (`supabase/migrations/20261201000000_tracks.sql`). Nothing sends it yet.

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
    pub bbox_west: f64,
    pub bbox_south: f64,
    pub bbox_east: f64,
    pub bbox_north: f64,
}

fn round6(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}

fn bbox_of(parts: &[Vec<[f64; 2]>]) -> Wgs84Bounds {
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
        for key in keys {
            assert!(
                migration.contains(&format!("  {key} ")),
                "column {key} is missing from the migration"
            );
        }
        assert_eq!(value["source"], "gpx");
        assert_eq!(value["geometry"]["type"], "MultiLineString");
        assert_eq!(value["geometry"]["coordinates"][0][1][0], 0.656_65);
    }

    #[test]
    fn storage_sizes() {
        assert_eq!(format_storage(10), "1\u{a0}Ko");
        assert_eq!(format_storage(50 * 1024), "50\u{a0}Ko");
        assert_eq!(format_storage(943_718), "0,9\u{a0}Mo");
    }
}
