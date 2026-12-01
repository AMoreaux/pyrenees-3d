//! Local equirectangular projection centred on a geographic point.
//!
//! Web Mercator stretches distances in the high mountains. UTM zone 31N would
//! be a good later choice for the Maladeta, but a single-scale tangent-plane
//! approximation is enough for a 20 km box and keeps the viewer free of a
//! projection library. Scale is true along the central parallel and the
//! central meridian. Across the Maladeta bounds the parallel radius changes
//! by about 0.2 percent, which is below the GLO-30 posting.

/// WGS 84 geographic coordinates, degrees, longitude positive east.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalProjection {
    pub center_lon_deg: f64,
    pub center_lat_deg: f64,
    pub meters_per_deg_lon: f64,
    pub meters_per_deg_lat: f64,
}

impl LocalProjection {
    /// Equirectangular frame whose origin is `(center_lon_deg, center_lat_deg)`.
    ///
    /// X increases east, Y increases north, both in metres. The scale factors
    /// are the WGS 84 meridional and parallel radii of curvature at the centre.
    pub fn local_equirectangular(center_lon_deg: f64, center_lat_deg: f64) -> Self {
        const A: f64 = 6_378_137.0;
        const F: f64 = 1.0 / 298.257223563;
        const E2: f64 = F * (2.0 - F);
        let phi = center_lat_deg.to_radians();
        let sin_phi = phi.sin();
        let denom = (1.0 - E2 * sin_phi * sin_phi).sqrt();
        let meridional = A * (1.0 - E2) / (denom * denom * denom);
        let parallel = A * phi.cos() / denom;
        let deg = std::f64::consts::PI / 180.0;
        Self {
            center_lon_deg,
            center_lat_deg,
            meters_per_deg_lon: parallel * deg,
            meters_per_deg_lat: meridional * deg,
        }
    }

    pub fn to_local(&self, lon_deg: f64, lat_deg: f64) -> (f64, f64) {
        (
            (lon_deg - self.center_lon_deg) * self.meters_per_deg_lon,
            (lat_deg - self.center_lat_deg) * self.meters_per_deg_lat,
        )
    }

    pub fn to_wgs84(&self, x_m: f64, y_m: f64) -> (f64, f64) {
        (
            self.center_lon_deg + x_m / self.meters_per_deg_lon,
            self.center_lat_deg + y_m / self.meters_per_deg_lat,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_is_exact_at_maladeta_latitudes() {
        let projection = LocalProjection::local_equirectangular(0.615, 42.64);
        for (lon, lat) in [(0.50, 42.57), (0.73, 42.71), (0.65665, 42.63115)] {
            let (x, y) = projection.to_local(lon, lat);
            let (lon2, lat2) = projection.to_wgs84(x, y);
            assert!((lon2 - lon).abs() < 1e-12, "{lon2} vs {lon}");
            assert!((lat2 - lat).abs() < 1e-12, "{lat2} vs {lat}");
        }
    }

    #[test]
    fn scale_matches_the_metre_length_of_a_degree() {
        let projection = LocalProjection::local_equirectangular(0.615, 42.64);
        assert!(
            (110_500.0..111_500.0).contains(&projection.meters_per_deg_lat),
            "{}",
            projection.meters_per_deg_lat
        );
        assert!(
            (80_000.0..84_000.0).contains(&projection.meters_per_deg_lon),
            "{}",
            projection.meters_per_deg_lon
        );
        let (east, north) = projection.to_local(0.615 + 1.0 / 3600.0, 42.64);
        // One arc-second of longitude is the GLO-30 posting, about 23 m here.
        assert!((20.0..26.0).contains(&east), "{east}");
        assert!(north.abs() < 1e-9);
    }
}
