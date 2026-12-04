//! The record a personal photo is stored as (US-10), in the browser today and
//! in Supabase later.
//!
//! Metadata is a JSON string in the IndexedDB object store `photos`; the
//! thumbnail and the original file are Blobs in `photo_thumbs` and
//! `photo_files`, under the same id. Every photo is [`SyncStatus::Local`]
//! until US-13. [`SupabasePhotoRow`] is the row `public.photos` expects
//! (`supabase/migrations/20261201010000_photos.sql`); nothing sends it yet.

use serde::{Deserialize, Serialize};

use crate::exif::{ExifInfo, ImageKind};
use crate::ground::AreaBounds;
use crate::peaks::Peak;
use crate::projection::LocalProjection;
pub use crate::track_store::SyncStatus;

/// Version of the JSON stored in IndexedDB.
pub const STORED_PHOTO_VERSION: u32 = 1;
/// Largest photo accepted, bytes.
pub const MAX_PHOTO_BYTES: u64 = 25 * 1024 * 1024;
/// Most photos kept in this browser.
pub const MAX_PHOTOS: usize = 200;
/// A photo this close to a catalogue summit is listed in its card, metres.
pub const NEAR_SUMMIT_M: f64 = 500.0;

/// IndexedDB schema. `pyren3d` was version 1 with only `tracks`; version 2
/// adds the photo stores and leaves existing stores, and their records,
/// untouched.
pub const DB_VERSION: u32 = 2;
pub const STORE_TRACKS: &str = "tracks";
pub const STORE_PHOTOS: &str = "photos";
pub const STORE_PHOTO_THUMBS: &str = "photo_thumbs";
pub const STORE_PHOTO_FILES: &str = "photo_files";

/// Object stores an `upgradeneeded` handler must create, given the ones the
/// database already has. It never lists a store that exists, so upgrading
/// from version 1 keeps the tracks, and running it twice changes nothing.
pub fn stores_to_create(existing: &[String]) -> Vec<&'static str> {
    [
        STORE_TRACKS,
        STORE_PHOTOS,
        STORE_PHOTO_THUMBS,
        STORE_PHOTO_FILES,
    ]
    .into_iter()
    .filter(|name| !existing.iter().any(|have| have == name))
    .collect()
}

/// How the position of a photo was set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacementSource {
    /// GPS tags of the file.
    Exif,
    /// Clicked on the terrain.
    Manual,
    /// Reserved for US-14.
    GooglePhotos,
}

impl PlacementSource {
    pub fn as_str(self) -> &'static str {
        match self {
            PlacementSource::Exif => "exif",
            PlacementSource::Manual => "manual",
            PlacementSource::GooglePhotos => "google_photos",
        }
    }

    /// Card wording.
    pub fn label(self) -> &'static str {
        match self {
            PlacementSource::Exif => "GPS EXIF",
            PlacementSource::Manual => "Placée à la main",
            PlacementSource::GooglePhotos => "Google Photos",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhotoSource {
    #[default]
    Upload,
    GooglePhotos,
}

impl PhotoSource {
    pub fn as_str(self) -> &'static str {
        match self {
            PhotoSource::Upload => "upload",
            PhotoSource::GooglePhotos => "google_photos",
        }
    }
}

/// One photo as stored (without its image bytes).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredPhoto {
    pub version: u32,
    /// UUID v4, also the future Supabase primary key.
    pub id: String,
    /// Account that owns the row on the server. Missing on a local import
    /// that has never been pulled (`serde(default)` keeps old IndexedDB
    /// records readable without bumping [`STORED_PHOTO_VERSION`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
    /// Local time of the shot, `YYYY-MM-DDTHH:MM:SS`, from EXIF.
    pub taken_at: Option<String>,
    /// `+02:00` when the camera recorded it.
    pub taken_offset: Option<String>,
    pub lon: Option<f64>,
    pub lat: Option<f64>,
    /// GPS altitude from EXIF, or the heightmap under a hand-placed pin.
    pub alt_m: Option<f64>,
    pub placement_source: Option<PlacementSource>,
    /// OSM id of the catalogue summit within [`NEAR_SUMMIT_M`], if any.
    pub near_summit_osm_id: Option<u64>,
    pub source: PhotoSource,
    pub sync: SyncStatus,
    /// Milliseconds since the Unix epoch.
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
}

impl StoredPhoto {
    pub fn is_placed(&self) -> bool {
        self.lon.is_some() && self.lat.is_some()
    }

    /// Sets a position and its source; keeps the nearest-summit link current.
    pub fn set_position(
        &mut self,
        lon: f64,
        lat: f64,
        alt_m: Option<f64>,
        source: PlacementSource,
        near: Option<u64>,
        now_ms: f64,
    ) {
        self.lon = Some(round6(lon));
        self.lat = Some(round6(lat));
        self.alt_m = alt_m;
        self.placement_source = Some(source);
        self.near_summit_osm_id = near;
        self.updated_at_ms = now_ms;
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// `None` for a record this build cannot read; the viewer skips it.
    pub fn from_json(text: &str) -> Option<Self> {
        let photo: StoredPhoto = serde_json::from_str(text).ok()?;
        (photo.version == STORED_PHOTO_VERSION && !photo.id.is_empty()).then_some(photo)
    }

    /// Row for `public.photos`. `owner`, `created_at` and `updated_at` are
    /// filled by the database. `owner` is the signed-in user's UUID, which
    /// the storage paths start with (the migration checks it).
    pub fn to_supabase_row(&self, owner: &str) -> SupabasePhotoRow {
        let ext = match self.mime_type.as_str() {
            "image/png" => "png",
            "image/webp" => "webp",
            _ => "jpg",
        };
        SupabasePhotoRow {
            id: self.id.clone(),
            storage_path: format!("{owner}/{}.{ext}", self.id),
            thumb_path: Some(format!("{owner}/{}_thumb.jpg", self.id)),
            file_name: self.file_name.clone(),
            mime_type: self.mime_type.clone(),
            size_bytes: self.size_bytes,
            width: self.width,
            height: self.height,
            taken_at: self.taken_at.as_ref().map(|local| {
                // `timestamptz` needs an instant; without a recorded offset
                // the camera's clock is read as UTC.
                format!("{local}{}", self.taken_offset.as_deref().unwrap_or("Z"))
            }),
            lon: self.lon,
            lat: self.lat,
            alt: self.alt_m,
            placement_source: self.placement_source.map(|s| s.as_str().to_string()),
            near_summit_osm_id: self.near_summit_osm_id,
            source: self.source.as_str().to_string(),
        }
    }
}

/// Columns of `public.photos` written by the client (see the migration).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SupabasePhotoRow {
    pub id: String,
    pub storage_path: String,
    pub thumb_path: Option<String>,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub taken_at: Option<String>,
    pub lon: Option<f64>,
    pub lat: Option<f64>,
    pub alt: Option<f64>,
    pub placement_source: Option<String>,
    pub near_summit_osm_id: Option<u64>,
    pub source: String,
}

fn round6(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}

/// Why a photo was refused, in French.
#[derive(Clone, Debug, PartialEq)]
pub enum PhotoError {
    TooLarge {
        bytes: u64,
    },
    /// HEIC / HEIF, recognised so the advice can be specific.
    Heic,
    /// Not JPEG, PNG or WebP.
    UnsupportedType,
    /// Looks like an image but the browser cannot decode it.
    Unreadable,
    /// 200 photos are already stored.
    LimitReached,
    /// Reading the file failed.
    ReadFailed,
}

impl PhotoError {
    pub fn short(&self) -> &'static str {
        match self {
            PhotoError::TooLarge { .. } => "plus de 25 Mo",
            PhotoError::Heic => "format HEIC non pris en charge",
            PhotoError::UnsupportedType => "format non pris en charge",
            PhotoError::Unreadable => "image illisible",
            PhotoError::LimitReached => "limite de 200 photos atteinte",
            PhotoError::ReadFailed => "lecture impossible",
        }
    }

    pub fn message(&self, file_name: &str) -> String {
        match self {
            PhotoError::TooLarge { bytes } => format!(
                "{file_name} pèse {} : au-delà de 25 Mo par photo, elle n’est pas importée.",
                crate::gpx::format_megabytes(*bytes)
            ),
            PhotoError::Heic => format!(
                "{file_name} est une photo HEIC, pas encore prise en charge. Exportez-la en JPEG (ou PNG, WebP) puis réimportez-la."
            ),
            PhotoError::UnsupportedType => format!(
                "{file_name} n’est pas une photo JPEG, PNG ou WebP, ni une trace .gpx : il n’est pas importé."
            ),
            PhotoError::Unreadable => format!(
                "{file_name} n’est pas une image lisible : le fichier est peut-être abîmé."
            ),
            PhotoError::LimitReached => format!(
                "{file_name} n’est pas importée : ce navigateur garde au plus {MAX_PHOTOS} photos. Supprimez-en pour en ajouter."
            ),
            PhotoError::ReadFailed => format!("{file_name} n’a pas pu être lu."),
        }
    }
}

/// Refuses a photo by size before it is read.
pub fn check_photo_size(bytes: u64) -> Result<(), PhotoError> {
    if bytes > MAX_PHOTO_BYTES {
        Err(PhotoError::TooLarge { bytes })
    } else {
        Ok(())
    }
}

/// What a dropped or picked file is, from its name and the MIME type the
/// browser reports. The bytes are checked again once read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRoute {
    Gpx,
    Photo,
    Heic,
    Other,
}

pub fn route_file(file_name: &str, mime: &str) -> FileRoute {
    let ext = file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let mime = mime.to_ascii_lowercase();
    if ext == "gpx" || mime == "application/gpx+xml" {
        FileRoute::Gpx
    } else if matches!(ext.as_str(), "heic" | "heif")
        || mime == "image/heic"
        || mime == "image/heif"
    {
        FileRoute::Heic
    } else if matches!(ext.as_str(), "jpg" | "jpeg" | "jpe" | "png" | "webp")
        || matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp")
    {
        FileRoute::Photo
    } else {
        FileRoute::Other
    }
}

/// The type a file's bytes say it is, as a [`PhotoError`] when refused.
pub fn check_image_kind(bytes: &[u8]) -> Result<ImageKind, PhotoError> {
    if let Some(kind) = crate::exif::sniff_image(bytes) {
        return Ok(kind);
    }
    // ISO base media with a HEIC/HEIF brand.
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if [
            &b"heic"[..],
            b"heix",
            b"hevc",
            b"mif1",
            b"msf1",
            b"heim",
            b"heis",
        ]
        .contains(&brand)
        {
            return Err(PhotoError::Heic);
        }
    }
    Err(PhotoError::UnsupportedType)
}

/// Where a photo lands when it is imported.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InitialPlacement {
    Placed {
        lon: f64,
        lat: f64,
        alt_m: Option<f64>,
    },
    /// GPS present but outside the Maladeta box.
    OutsideBox {
        lon: f64,
        lat: f64,
    },
    NoGps,
}

/// GPS inside the box places the photo there; outside or missing leaves it
/// for the « Non placées » list.
pub fn initial_placement(
    exif: &ExifInfo,
    projection: &LocalProjection,
    bounds: &AreaBounds,
) -> InitialPlacement {
    let Some((lon, lat)) = exif.position() else {
        return InitialPlacement::NoGps;
    };
    let (x, y) = projection.to_local(lon, lat);
    if bounds.contains(x, y) {
        InitialPlacement::Placed {
            lon,
            lat,
            alt_m: exif.alt_m,
        }
    } else {
        InitialPlacement::OutsideBox { lon, lat }
    }
}

/// Catalogue summit within `radius_m` of the point, nearest first.
/// Returns its index in `peaks` and the distance in metres.
pub fn nearest_summit(
    lon: f64,
    lat: f64,
    peaks: &[Peak],
    projection: &LocalProjection,
    radius_m: f64,
) -> Option<(usize, f64)> {
    let (x, y) = projection.to_local(lon, lat);
    peaks
        .iter()
        .enumerate()
        // An OSM peak without a name cannot be shown as "Proche de".
        .filter(|(_, peak)| !peak.name_es.trim().is_empty())
        .map(|(index, peak)| {
            let (px, py) = projection.to_local(peak.lon, peak.lat);
            (index, (px - x).hypot(py - y))
        })
        .filter(|(_, distance)| *distance <= radius_m)
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Photos within `radius_m` of a summit, nearest first.
pub fn photos_near<'a>(
    peak: &Peak,
    photos: impl IntoIterator<Item = &'a StoredPhoto>,
    projection: &LocalProjection,
    radius_m: f64,
) -> Vec<(&'a StoredPhoto, f64)> {
    let (px, py) = projection.to_local(peak.lon, peak.lat);
    let mut found: Vec<(&StoredPhoto, f64)> = photos
        .into_iter()
        .filter_map(|photo| {
            let (x, y) = projection.to_local(photo.lon?, photo.lat?);
            let distance = (px - x).hypot(py - y);
            (distance <= radius_m).then_some((photo, distance))
        })
        .collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.id.cmp(&b.0.id)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peaks::Tier;

    pub(crate) fn sample() -> StoredPhoto {
        StoredPhoto {
            version: STORED_PHOTO_VERSION,
            id: "0b9d6f0a-6c5e-4c1d-9d2b-3b6a1f7a2c11".into(),
            owner: None,
            file_name: "IMG_2034.jpg".into(),
            mime_type: "image/jpeg".into(),
            size_bytes: 4_200_000,
            width: 4000,
            height: 3000,
            taken_at: Some("2025-07-12T09:14:05".into()),
            taken_offset: Some("+02:00".into()),
            lon: Some(0.6575),
            lat: Some(42.6325),
            alt_m: Some(3_402.0),
            placement_source: Some(PlacementSource::Exif),
            near_summit_osm_id: Some(4_252_339_778),
            source: PhotoSource::Upload,
            sync: SyncStatus::Local,
            created_at_ms: 1_764_547_200_000.0,
            updated_at_ms: 1_764_547_200_000.0,
        }
    }

    fn peak(id: u64, lon: f64, lat: f64) -> Peak {
        Peak {
            id,
            lon,
            lat,
            name_es: "Pico Aneto".into(),
            name_local: None,
            ele_osm: Some(3404.0),
            ele_uiaa: Some(3404.0),
            tier: Tier::A,
            catalog: true,
        }
    }

    fn projection() -> LocalProjection {
        LocalProjection::local_equirectangular(0.615, 42.64)
    }

    fn bounds() -> AreaBounds {
        let p = projection();
        let (x0, y0) = p.to_local(0.50, 42.57);
        let (x1, y1) = p.to_local(0.73, 42.71);
        AreaBounds {
            min_x: x0,
            max_x: x1,
            min_y: y0,
            max_y: y1,
        }
    }

    #[test]
    fn json_roundtrip_and_version_check() {
        let photo = sample();
        let json = photo.to_json();
        assert!(json.contains("\"sync\":\"local\""), "{json}");
        assert!(json.contains("\"placement_source\":\"exif\""), "{json}");
        assert_eq!(StoredPhoto::from_json(&json), Some(photo.clone()));
        let future = json.replace("\"version\":1", "\"version\":9");
        assert_eq!(StoredPhoto::from_json(&future), None);
        assert_eq!(StoredPhoto::from_json("not json"), None);
    }

    #[test]
    fn setting_a_position_rounds_and_records_the_source() {
        let mut photo = sample();
        photo.lon = None;
        photo.lat = None;
        photo.placement_source = None;
        assert!(!photo.is_placed());
        photo.set_position(
            0.123_456_789,
            42.5,
            Some(2_100.0),
            PlacementSource::Manual,
            None,
            5.0,
        );
        assert!(photo.is_placed());
        assert_eq!(photo.lon, Some(0.123_457));
        assert_eq!(photo.placement_source, Some(PlacementSource::Manual));
        assert_eq!(photo.near_summit_osm_id, None);
        assert_eq!(photo.updated_at_ms, 5.0);
    }

    #[test]
    fn supabase_row_matches_the_migration_columns() {
        let owner = "7c1a9a46-2d6f-4a52-8e84-3d0c5d7a1b90";
        let row = sample().to_supabase_row(owner);
        let value = serde_json::to_value(&row).unwrap();
        let migration = include_str!("../../../supabase/migrations/20261201010000_photos.sql");
        for key in value.as_object().unwrap().keys() {
            assert!(
                migration.contains(&format!("  {key} ")),
                "column {key} is missing from the migration"
            );
        }
        // The path rule the policies and the check constraint enforce.
        assert!(row.storage_path.starts_with(&format!("{owner}/")));
        assert!(row
            .thumb_path
            .as_deref()
            .unwrap()
            .starts_with(&format!("{owner}/")));
        assert_eq!(value["placement_source"], "exif");
        assert_eq!(value["source"], "upload");
        assert_eq!(value["taken_at"], "2025-07-12T09:14:05+02:00");
        assert_eq!(value["near_summit_osm_id"], 4_252_339_778u64);
        // Constraints the migration states must hold for a row we send.
        assert!(migration.contains("placement_source in ('exif', 'manual', 'google_photos')"));
        assert!(migration.contains("source in ('upload', 'google_photos')"));
        assert!(migration.contains("storage_path like owner::text || '/%'"));
        let public_read =
            include_str!("../../../supabase/migrations/20261204162000_photos_public_read.sql");
        assert!(public_read.contains("photos_select_all"));
        assert!(public_read.contains("to anon, authenticated"));
        assert!(public_read.contains("photos_objects_select_public"));
        assert!(public_read.contains("set public = true"));
    }

    #[test]
    fn an_unplaced_local_photo_has_nulls_for_the_position() {
        let mut photo = sample();
        photo.lon = None;
        photo.lat = None;
        photo.alt_m = None;
        photo.placement_source = None;
        photo.taken_offset = None;
        let row = serde_json::to_value(photo.to_supabase_row("u")).unwrap();
        assert!(row["lon"].is_null() && row["placement_source"].is_null());
        assert_eq!(row["taken_at"], "2025-07-12T09:14:05Z");
    }

    #[test]
    fn upgrading_from_version_1_keeps_tracks_and_adds_the_photo_stores() {
        assert_eq!(DB_VERSION, 2);
        // A version 1 database has `tracks` only.
        let v1 = vec!["tracks".to_string()];
        let created = stores_to_create(&v1);
        assert!(!created.contains(&"tracks"));
        assert_eq!(created, vec!["photos", "photo_thumbs", "photo_files"]);
        // A brand new database gets everything.
        assert_eq!(
            stores_to_create(&[]),
            vec!["tracks", "photos", "photo_thumbs", "photo_files"]
        );
        // Running the upgrade again creates nothing.
        let v2: Vec<String> = stores_to_create(&[])
            .into_iter()
            .map(String::from)
            .collect();
        assert!(stores_to_create(&v2).is_empty());
    }

    #[test]
    fn files_are_routed_by_type() {
        assert_eq!(route_file("trace.GPX", ""), FileRoute::Gpx);
        assert_eq!(route_file("x", "application/gpx+xml"), FileRoute::Gpx);
        assert_eq!(route_file("IMG_1.JPG", ""), FileRoute::Photo);
        assert_eq!(route_file("a.jpeg", "image/jpeg"), FileRoute::Photo);
        assert_eq!(route_file("a.png", ""), FileRoute::Photo);
        assert_eq!(route_file("a.webp", ""), FileRoute::Photo);
        assert_eq!(route_file("blob", "image/png"), FileRoute::Photo);
        assert_eq!(route_file("IMG_1.HEIC", ""), FileRoute::Heic);
        assert_eq!(route_file("a.heif", "image/heif"), FileRoute::Heic);
        assert_eq!(route_file("notes.pdf", "application/pdf"), FileRoute::Other);
        assert_eq!(route_file("film.mp4", "video/mp4"), FileRoute::Other);
        assert_eq!(route_file("anim.gif", "image/gif"), FileRoute::Other);
    }

    #[test]
    fn bytes_decide_the_final_type() {
        assert_eq!(
            check_image_kind(&[0xFF, 0xD8, 0xFF, 0xE0, 0]),
            Ok(ImageKind::Jpeg)
        );
        assert_eq!(
            check_image_kind(b"\0\0\0\x18ftypheic\0\0"),
            Err(PhotoError::Heic)
        );
        assert_eq!(
            check_image_kind(b"\0\0\0\x18ftypmp42\0\0"),
            Err(PhotoError::UnsupportedType)
        );
        assert_eq!(
            check_image_kind(b"GIF89a......"),
            Err(PhotoError::UnsupportedType)
        );
    }

    #[test]
    fn limits_and_french_messages() {
        assert_eq!(check_photo_size(MAX_PHOTO_BYTES), Ok(()));
        assert_eq!(
            check_photo_size(MAX_PHOTO_BYTES + 1),
            Err(PhotoError::TooLarge {
                bytes: MAX_PHOTO_BYTES + 1
            })
        );
        assert_eq!(MAX_PHOTOS, 200);
        let big = PhotoError::TooLarge { bytes: 30_000_000 }.message("grosse.jpg");
        assert!(
            big.starts_with("grosse.jpg pèse 28,6\u{a0}Mo : au-delà de 25 Mo"),
            "{big}"
        );
        assert!(PhotoError::Heic
            .message("a.heic")
            .contains("Exportez-la en JPEG"));
        assert!(PhotoError::UnsupportedType
            .message("a.gif")
            .contains("JPEG, PNG ou WebP"));
        assert!(PhotoError::LimitReached
            .message("a.jpg")
            .contains("200 photos"));
        assert_eq!(
            PhotoError::LimitReached.short(),
            "limite de 200 photos atteinte"
        );
        assert!(PhotoError::Unreadable
            .message("a.jpg")
            .contains("image lisible"));
    }

    #[test]
    fn gps_inside_the_box_places_the_photo_and_outside_does_not() {
        let p = projection();
        let b = bounds();
        let inside = ExifInfo {
            lat: Some(42.6325),
            lon: Some(0.6575),
            alt_m: Some(3_400.0),
            ..ExifInfo::default()
        };
        assert_eq!(
            initial_placement(&inside, &p, &b),
            InitialPlacement::Placed {
                lon: 0.6575,
                lat: 42.6325,
                alt_m: Some(3_400.0)
            }
        );
        // Luchon: in the Pyrenees, outside the Maladeta box.
        let outside = ExifInfo {
            lat: Some(42.79),
            lon: Some(0.59),
            ..ExifInfo::default()
        };
        assert!(matches!(
            initial_placement(&outside, &p, &b),
            InitialPlacement::OutsideBox { .. }
        ));
        assert_eq!(
            initial_placement(&ExifInfo::default(), &p, &b),
            InitialPlacement::NoGps
        );
    }

    #[test]
    fn nearest_summit_within_500_m() {
        let p = projection();
        let peaks = vec![peak(1, 0.6566, 42.6312), peak(2, 0.70, 42.60)];
        // About 90 m from the first summit.
        let (index, distance) = nearest_summit(0.6575, 42.6317, &peaks, &p, NEAR_SUMMIT_M).unwrap();
        assert_eq!(index, 0);
        assert!(distance > 50.0 && distance < 150.0, "{distance}");
        // 2 km away: none.
        assert!(nearest_summit(0.6575, 42.65, &peaks, &p, NEAR_SUMMIT_M).is_none());
    }

    #[test]
    fn nearest_summit_skips_unnamed_peaks() {
        let p = projection();
        let mut unnamed = peak(1, 0.6575, 42.6317);
        unnamed.name_es = String::new();
        let peaks = vec![unnamed, peak(2, 0.6566, 42.6312)];
        let (index, _) = nearest_summit(0.6575, 42.6317, &peaks, &p, NEAR_SUMMIT_M).unwrap();
        assert_eq!(index, 1);
    }

    #[test]
    fn photos_near_a_summit_are_listed_nearest_first_and_skip_unplaced() {
        let p = projection();
        let summit = peak(1, 0.6566, 42.6312);
        let mut near = sample();
        near.id = "b".into();
        near.lon = Some(0.6570);
        near.lat = Some(42.6312);
        let mut nearer = sample();
        nearer.id = "a".into();
        nearer.lon = Some(0.6567);
        nearer.lat = Some(42.6312);
        let mut far = sample();
        far.id = "c".into();
        far.lon = Some(0.70);
        let mut unplaced = sample();
        unplaced.id = "d".into();
        unplaced.lon = None;
        unplaced.lat = None;
        let all = [near, nearer, far, unplaced];
        let found = photos_near(&summit, all.iter(), &p, NEAR_SUMMIT_M);
        let ids: Vec<&str> = found.iter().map(|(photo, _)| photo.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
    }
}
