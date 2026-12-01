//! Little-endian unsigned heights in decimetres.
//!
//! Copernicus GLO-30 stores float metres. A `u16` decimetre grid is lossless
//! relative to that product over the Pyrenees: vertical accuracy is a few
//! metres, and every summit in the range sits inside `0..=6553.4` m.
//! `u16::MAX` is reserved as nodata so a missing sample cannot be mistaken
//! for a real height. The value is absolute, not normalised per tile, so a
//! shared edge quantises to the same integer on both sides.

/// Sentinel stored in tile files where the DEM has no elevation.
pub const NODATA_U16: u16 = u16::MAX;

const DECIMETRES_PER_METRE: f32 = 10.0;
const MAX_ENCODED_METRES: f32 = (NODATA_U16 as f32 - 1.0) / DECIMETRES_PER_METRE;

/// Quantise metres to decimetres. Values outside `[0, 6553.4]` become nodata.
pub fn meters_to_u16(meters: f32) -> u16 {
    if !meters.is_finite() || meters < 0.0 || meters > MAX_ENCODED_METRES {
        return NODATA_U16;
    }
    let decimetres = (meters * DECIMETRES_PER_METRE).round();
    if decimetres >= NODATA_U16 as f32 {
        NODATA_U16
    } else {
        decimetres as u16
    }
}

/// Inverse of [`meters_to_u16`]. Nodata returns `None`.
pub fn u16_to_meters(encoded: u16) -> Option<f32> {
    if encoded == NODATA_U16 {
        None
    } else {
        Some(encoded as f32 / DECIMETRES_PER_METRE)
    }
}

pub fn encode_u16_le(samples: &[u16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

pub fn decode_u16_le(bytes: &[u8], expected_samples: usize) -> Result<Vec<u16>, DecodeError> {
    if bytes.len() != expected_samples * 2 {
        return Err(DecodeError::Length {
            expected_bytes: expected_samples * 2,
            actual_bytes: bytes.len(),
        });
    }
    let mut samples = Vec::with_capacity(expected_samples);
    for chunk in bytes.chunks_exact(2) {
        samples.push(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    Ok(samples)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    Length {
        expected_bytes: usize,
        actual_bytes: usize,
    },
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Length {
                expected_bytes,
                actual_bytes,
            } => write!(
                f,
                "height tile is {actual_bytes} bytes, expected {expected_bytes}"
            ),
        }
    }
}

impl std::error::Error for DecodeError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aneto_altitude_roundtrips_exactly() {
        let encoded = meters_to_u16(3404.0);
        assert_eq!(encoded, 34_040);
        assert_eq!(u16_to_meters(encoded), Some(3404.0));
    }

    #[test]
    fn nodata_covers_non_finite_negative_and_the_sentinel() {
        assert_eq!(meters_to_u16(f32::NAN), NODATA_U16);
        assert_eq!(meters_to_u16(-12.0), NODATA_U16);
        assert_eq!(meters_to_u16(7000.0), NODATA_U16);
        assert_eq!(u16_to_meters(NODATA_U16), None);
    }

    #[test]
    fn little_endian_bytes_roundtrip() {
        let samples = [0u16, 1, 34040, NODATA_U16];
        let bytes = encode_u16_le(&samples);
        assert_eq!(bytes, [0, 0, 1, 0, 0xF8, 0x84, 0xFF, 0xFF]);
        assert_eq!(decode_u16_le(&bytes, 4).unwrap(), samples);
        assert!(decode_u16_le(&bytes[..3], 2).is_err());
    }
}
