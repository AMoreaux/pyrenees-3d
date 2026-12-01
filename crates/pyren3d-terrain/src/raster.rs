//! In-memory elevation raster in geographic coordinates.
//!
//! Pixel `(0, 0)` is the north-west cell. `origin_lon` / `origin_lat` are the
//! outer corner of that cell (GDAL's pixel-is-area convention), not its centre.

#[derive(Clone, Debug)]
pub struct DemRaster {
    pub width: usize,
    pub height: usize,
    pub origin_lon: f64,
    pub origin_lat: f64,
    pub pixel_size_lon: f64,
    pub pixel_size_lat: f64,
    samples: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RasterError {
    Empty,
    Length { expected: usize, actual: usize },
    NonPositivePixel,
}

impl std::fmt::Display for RasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RasterError::Empty => write!(f, "elevation raster is empty"),
            RasterError::Length { expected, actual } => {
                write!(
                    f,
                    "elevation raster has {actual} samples, expected {expected}"
                )
            }
            RasterError::NonPositivePixel => write!(f, "pixel size must be positive"),
        }
    }
}

impl std::error::Error for RasterError {}

impl DemRaster {
    pub fn new(
        width: usize,
        height: usize,
        origin_lon: f64,
        origin_lat: f64,
        pixel_size_lon: f64,
        pixel_size_lat: f64,
        samples: Vec<f32>,
    ) -> Result<Self, RasterError> {
        if width == 0 || height == 0 {
            return Err(RasterError::Empty);
        }
        if pixel_size_lon <= 0.0 || pixel_size_lat <= 0.0 {
            return Err(RasterError::NonPositivePixel);
        }
        let expected = width * height;
        if samples.len() != expected {
            return Err(RasterError::Length {
                expected,
                actual: samples.len(),
            });
        }
        Ok(Self {
            width,
            height,
            origin_lon,
            origin_lat,
            pixel_size_lon,
            pixel_size_lat,
            samples,
        })
    }

    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Bilinear sample. `None` when the point is outside the raster or any
    /// contributing cell is non-finite (Copernicus nodata, NaN).
    pub fn sample_bilinear(&self, lon: f64, lat: f64) -> Option<f32> {
        let col = (lon - self.origin_lon) / self.pixel_size_lon;
        let row = (self.origin_lat - lat) / self.pixel_size_lat;
        if !(col >= 0.0 && row >= 0.0 && col <= self.width as f64 && row <= self.height as f64) {
            return None;
        }
        // Continuous index of pixel centres. The stored value sits at +0.5.
        let col_f = (col - 0.5).clamp(0.0, self.width as f64 - 1.0);
        let row_f = (row - 0.5).clamp(0.0, self.height as f64 - 1.0);
        let x0 = col_f.floor() as usize;
        let y0 = row_f.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = (col_f - x0 as f64) as f32;
        let ty = (row_f - y0 as f64) as f32;
        let h00 = self.finite_at(x0, y0);
        let h10 = self.finite_at(x1, y0);
        let h01 = self.finite_at(x0, y1);
        let h11 = self.finite_at(x1, y1);
        let top = blend(h00, h10, tx)?;
        let bottom = blend(h01, h11, tx)?;
        Some(top * (1.0 - ty) + bottom * ty)
    }

    fn finite_at(&self, x: usize, y: usize) -> Option<f32> {
        let value = self.samples[y * self.width + x];
        if value.is_finite() && (-500.0..=9_000.0).contains(&value) {
            Some(value)
        } else {
            None
        }
    }
}

fn blend(a: Option<f32>, b: Option<f32>, t: f32) -> Option<f32> {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    Some(a? * (1.0 - t) + b? * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp() -> DemRaster {
        // 2×2 cells covering lon 0..1, lat 0..1. Elevation equals 100 × longitude
        // of the pixel centre, which is linear, so bilinear sampling is exact.
        let pixel = 0.5;
        let mut samples = Vec::new();
        for _row in 0..2 {
            for col in 0..2 {
                let lon = (col as f64 + 0.5) * pixel;
                samples.push((100.0 * lon) as f32);
            }
        }
        DemRaster::new(2, 2, 0.0, 1.0, pixel, pixel, samples).unwrap()
    }

    #[test]
    fn bilinear_recovers_a_linear_field() {
        let dem = ramp();
        let mid = dem.sample_bilinear(0.5, 0.5).unwrap();
        assert!((mid - 50.0).abs() < 1e-4, "{mid}");
        let centre = dem.sample_bilinear(0.25, 0.75).unwrap();
        assert!((centre - 25.0).abs() < 1e-4, "{centre}");
    }

    #[test]
    fn outside_the_raster_is_empty() {
        let dem = ramp();
        assert!(dem.sample_bilinear(-0.01, 0.5).is_none());
        assert!(dem.sample_bilinear(0.5, 1.01).is_none());
    }
}
