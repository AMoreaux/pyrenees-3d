//! Local east-north-up frame for the Maladeta bbox.
//!
//! Web Mercator stretches distances this far north, so the terrain, the camera
//! and the occlusion rays share a tangent plane centred on the massif.

use glam::DVec3;

#[derive(Clone, Copy, Debug)]
pub struct LocalFrame {
    pub origin_lon: f64,
    pub origin_lat: f64,
}

impl LocalFrame {
    /// Centre of the MVP bbox (0.50–0.73° E, 42.57–42.71° N).
    pub const MALADETA: Self = Self {
        origin_lon: 0.615,
        origin_lat: 42.64,
    };

    /// `(x east, y up, z north)` in metres.
    pub fn enu(&self, lon: f64, lat: f64, height_m: f64) -> DVec3 {
        let cos_lat = self.origin_lat.to_radians().cos();
        let x = (lon - self.origin_lon).to_radians() * 6_378_137.0 * cos_lat;
        let z = (lat - self.origin_lat).to_radians() * 6_378_137.0;
        DVec3::new(x, height_m, z)
    }

    pub fn lonlat(&self, east_m: f64, north_m: f64) -> (f64, f64) {
        let cos_lat = self.origin_lat.to_radians().cos();
        let lon = self.origin_lon + (east_m / (6_378_137.0 * cos_lat)).to_degrees();
        let lat = self.origin_lat + (north_m / 6_378_137.0).to_degrees();
        (lon, lat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enu_roundtrip_stays_within_a_metre() {
        let frame = LocalFrame::MALADETA;
        let (lon, lat, h) = (0.65665, 42.63115, 3368.0);
        let p = frame.enu(lon, lat, h);
        let (lon2, lat2) = frame.lonlat(p.x, p.z);
        assert!((lon - lon2).abs() < 1e-8, "{lon2}");
        assert!((lat - lat2).abs() < 1e-8, "{lat2}");
        assert!((p.y - h).abs() < 1e-6);
    }
}
