//! Minimal EXIF reader for personal photos (US-10): GPS position, GPS
//! altitude and the date taken, from JPEG (APP1), PNG (`eXIf`) and WebP
//! (`EXIF`) files.
//!
//! Pure and allocation-light, with no dependency. Every read is bounds
//! checked: garbage or a truncated file yields an empty [`ExifInfo`], never a
//! panic. Only what the viewer needs is decoded, so this is not a general
//! EXIF library (no maker notes, no thumbnails, no orientation).

/// Largest number of IFD entries read from one directory.
const MAX_ENTRIES: usize = 512;

/// What the viewer takes from a photo's metadata.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExifInfo {
    /// Degrees, positive north.
    pub lat: Option<f64>,
    /// Degrees, positive east.
    pub lon: Option<f64>,
    /// GPS altitude in metres above sea level (negative below).
    pub alt_m: Option<f64>,
    /// `DateTimeOriginal`, else `DateTime`, as local `YYYY-MM-DDTHH:MM:SS`.
    pub taken: Option<String>,
    /// `OffsetTimeOriginal` (`+02:00`) when the camera wrote one.
    pub taken_offset: Option<String>,
}

impl ExifInfo {
    /// `(lon, lat)` when both coordinates are present.
    pub fn position(&self) -> Option<(f64, f64)> {
        Some((self.lon?, self.lat?))
    }
}

/// Image formats the viewer accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    Jpeg,
    Png,
    Webp,
}

impl ImageKind {
    pub fn mime(self) -> &'static str {
        match self {
            ImageKind::Jpeg => "image/jpeg",
            ImageKind::Png => "image/png",
            ImageKind::Webp => "image/webp",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ImageKind::Jpeg => "jpg",
            ImageKind::Png => "png",
            ImageKind::Webp => "webp",
        }
    }
}

/// Identifies a file by its first bytes, not by its name.
pub fn sniff_image(bytes: &[u8]) -> Option<ImageKind> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageKind::Jpeg)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(ImageKind::Png)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageKind::Webp)
    } else {
        None
    }
}

/// Reads the metadata of a JPEG, PNG or WebP file. Never fails: anything
/// unreadable gives an empty [`ExifInfo`].
pub fn read_exif(bytes: &[u8]) -> ExifInfo {
    let tiff = match sniff_image(bytes) {
        Some(ImageKind::Jpeg) => jpeg_tiff(bytes),
        Some(ImageKind::Png) => png_tiff(bytes),
        Some(ImageKind::Webp) => webp_tiff(bytes),
        None => None,
    };
    tiff.and_then(read_tiff).unwrap_or_default()
}

const EXIF_HEADER: &[u8] = b"Exif\0\0";

fn strip_exif_header(data: &[u8]) -> &[u8] {
    data.strip_prefix(EXIF_HEADER).unwrap_or(data)
}

fn jpeg_tiff(bytes: &[u8]) -> Option<&[u8]> {
    let mut pos = 2;
    // Bounded by the file length: each step moves forward by at least 2.
    while pos + 4 <= bytes.len() {
        if bytes[pos] != 0xFF {
            return None;
        }
        let marker = bytes[pos + 1];
        match marker {
            // Fill byte before a marker.
            0xFF => {
                pos += 1;
                continue;
            }
            // Standalone markers have no length.
            0x01 | 0xD0..=0xD7 => {
                pos += 2;
                continue;
            }
            // Start of scan, end of image: no metadata after this.
            0xDA | 0xD9 => return None,
            _ => {}
        }
        let len = usize::from(u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]));
        if len < 2 {
            return None;
        }
        let start = pos + 4;
        let end = pos + 2 + len;
        if marker == 0xE1 {
            // A truncated segment is still read as far as it goes.
            let data = &bytes[start..end.min(bytes.len())];
            if data.starts_with(EXIF_HEADER) {
                return Some(&data[EXIF_HEADER.len()..]);
            }
        }
        pos = end;
    }
    None
}

fn png_tiff(bytes: &[u8]) -> Option<&[u8]> {
    let mut pos = 8;
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().ok()?) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let start = pos + 8;
        if kind == b"eXIf" {
            let end = start.saturating_add(len).min(bytes.len());
            return Some(strip_exif_header(&bytes[start..end]));
        }
        // Data, then the four CRC bytes.
        pos = start.checked_add(len)?.checked_add(4)?;
    }
    None
}

fn webp_tiff(bytes: &[u8]) -> Option<&[u8]> {
    let mut pos = 12;
    while pos + 8 <= bytes.len() {
        let kind = &bytes[pos..pos + 4];
        let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
        let start = pos + 8;
        if kind == b"EXIF" {
            let end = start.saturating_add(len).min(bytes.len());
            return Some(strip_exif_header(&bytes[start..end]));
        }
        // Chunks are padded to an even length.
        pos = start.checked_add(len)?.checked_add(len & 1)?;
    }
    None
}

struct Tiff<'a> {
    data: &'a [u8],
    little: bool,
}

#[derive(Clone, Copy)]
struct Entry {
    tag: u16,
    kind: u16,
    count: usize,
    /// Offset of the value inside the TIFF block.
    value: usize,
}

impl<'a> Tiff<'a> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }

    fn entries(&self, ifd: usize) -> Vec<Entry> {
        let Some(count) = self.u16(ifd) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for index in 0..usize::from(count).min(MAX_ENTRIES) {
            let at = ifd + 2 + index * 12;
            let (Some(tag), Some(kind), Some(n)) =
                (self.u16(at), self.u16(at + 2), self.u32(at + 4))
            else {
                break;
            };
            let size = match kind {
                1 | 2 | 7 => 1,
                3 => 2,
                4 => 4,
                5 => 8,
                _ => 0,
            };
            let total = size * n as usize;
            let value = if total <= 4 {
                at + 8
            } else {
                match self.u32(at + 8) {
                    Some(offset) => offset as usize,
                    None => continue,
                }
            };
            out.push(Entry {
                tag,
                kind,
                count: n as usize,
                value,
            });
        }
        out
    }

    fn rational(&self, at: usize) -> Option<f64> {
        let num = self.u32(at)?;
        let den = self.u32(at.checked_add(4)?)?;
        (den != 0).then(|| f64::from(num) / f64::from(den))
    }

    fn ascii(&self, entry: Entry) -> Option<&'a str> {
        if entry.kind != 2 || entry.count == 0 || entry.count > 64 {
            return None;
        }
        let raw = self
            .data
            .get(entry.value..entry.value.checked_add(entry.count)?)?;
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        std::str::from_utf8(&raw[..end]).ok()
    }

    /// 1 to 3 rationals as degrees, minutes, seconds.
    fn dms(&self, entry: Entry) -> Option<f64> {
        if entry.kind != 5 || !(1..=3).contains(&entry.count) {
            return None;
        }
        let mut value = 0.0;
        let mut divisor = 1.0;
        for index in 0..entry.count {
            value += self.rational(entry.value.checked_add(index * 8)?)? / divisor;
            divisor *= 60.0;
        }
        value.is_finite().then_some(value)
    }

    /// The offset an IFD pointer tag holds (a single LONG).
    fn pointer(&self, entry: Entry) -> Option<usize> {
        match entry.kind {
            4 if entry.count == 1 => Some(self.u32(entry.value)? as usize),
            _ => None,
        }
    }
}

fn find(entries: &[Entry], tag: u16) -> Option<Entry> {
    entries.iter().copied().find(|e| e.tag == tag)
}

fn read_tiff(data: &[u8]) -> Option<ExifInfo> {
    let little = match data.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let tiff = Tiff { data, little };
    if tiff.u16(2)? != 42 {
        return None;
    }
    let ifd0 = tiff.u32(4)? as usize;
    let root = tiff.entries(ifd0);
    let mut info = ExifInfo::default();

    let exif = find(&root, 0x8769)
        .and_then(|e| tiff.pointer(e))
        .map(|offset| tiff.entries(offset))
        .unwrap_or_default();
    let taken = find(&exif, 0x9003)
        .and_then(|e| tiff.ascii(e))
        .and_then(parse_exif_date)
        .or_else(|| {
            find(&root, 0x0132)
                .and_then(|e| tiff.ascii(e))
                .and_then(parse_exif_date)
        });
    if taken.is_some() {
        info.taken_offset = find(&exif, 0x9011)
            .and_then(|e| tiff.ascii(e))
            .and_then(parse_offset);
    }
    info.taken = taken;

    if let Some(gps) = find(&root, 0x8825)
        .and_then(|e| tiff.pointer(e))
        .map(|offset| tiff.entries(offset))
    {
        let hemisphere = |tag: u16| {
            find(&gps, tag)
                .and_then(|e| tiff.ascii(e))
                .and_then(|text| text.bytes().next())
                .map(|b| b.to_ascii_uppercase())
        };
        let lat = find(&gps, 0x0002).and_then(|e| tiff.dms(e));
        let lon = find(&gps, 0x0004).and_then(|e| tiff.dms(e));
        if let (Some(lat), Some(lon), Some(lat_ref), Some(lon_ref)) =
            (lat, lon, hemisphere(0x0001), hemisphere(0x0003))
        {
            let lat = match lat_ref {
                b'N' => Some(lat),
                b'S' => Some(-lat),
                _ => None,
            };
            let lon = match lon_ref {
                b'E' => Some(lon),
                b'W' => Some(-lon),
                _ => None,
            };
            if let (Some(lat), Some(lon)) = (lat, lon) {
                if lat.abs() <= 90.0 && lon.abs() <= 180.0 {
                    info.lat = Some(lat);
                    info.lon = Some(lon);
                }
            }
        }
        info.alt_m = find(&gps, 0x0006)
            .filter(|e| e.kind == 5 && e.count == 1)
            .and_then(|e| tiff.rational(e.value))
            .filter(|alt| alt.is_finite() && alt.abs() < 20_000.0)
            .map(|alt| {
                let below = find(&gps, 0x0005)
                    .filter(|e| e.kind == 1 && e.count == 1)
                    .and_then(|e| tiff.data.get(e.value).copied())
                    == Some(1);
                if below {
                    -alt
                } else {
                    alt
                }
            });
    }
    Some(info)
}

/// `2024:07:12 08:30:00` to `2024-07-12T08:30:00`.
pub fn parse_exif_date(text: &str) -> Option<String> {
    let b = text.trim().as_bytes();
    if b.len() < 19 {
        return None;
    }
    let digits = |from: usize, to: usize| -> Option<u32> {
        let slice = b.get(from..to)?;
        if slice.iter().all(u8::is_ascii_digit) {
            std::str::from_utf8(slice).ok()?.parse().ok()
        } else {
            None
        }
    };
    let (year, month, day) = (digits(0, 4)?, digits(5, 7)?, digits(8, 10)?);
    let (hour, minute, second) = (digits(11, 13)?, digits(14, 16)?, digits(17, 19)?);
    let separators_ok = b[4] == b':'
        && b[7] == b':'
        && matches!(b[10], b' ' | b'T')
        && b[13] == b':'
        && b[16] == b':';
    let valid = separators_ok
        && year >= 1
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second < 60;
    valid.then(|| format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}"))
}

fn parse_offset(text: &str) -> Option<String> {
    let b = text.trim().as_bytes();
    let ok = b.len() == 6
        && matches!(b[0], b'+' | b'-')
        && b[1..3].iter().all(u8::is_ascii_digit)
        && b[3] == b':'
        && b[4..6].iter().all(u8::is_ascii_digit);
    ok.then(|| text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    enum Value {
        Long(u32),
        Byte(u8),
        Ascii(&'static str),
        Rationals(Vec<(u32, u32)>),
    }

    struct Writer {
        little: bool,
    }

    impl Writer {
        fn u16(&self, v: u16) -> [u8; 2] {
            if self.little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        }

        fn u32(&self, v: u32) -> [u8; 4] {
            if self.little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        }

        /// IFD at `base`; out-of-line values go to `data`, which starts at
        /// `data_base` in the block.
        fn ifd(&self, entries: &[(u16, Value)], data: &mut Vec<u8>, data_base: usize) -> Vec<u8> {
            let mut out = Vec::new();
            out.extend(self.u16(entries.len() as u16));
            for (tag, value) in entries {
                out.extend(self.u16(*tag));
                let (kind, count, bytes): (u16, u32, Vec<u8>) = match value {
                    Value::Long(v) => (4, 1, self.u32(*v).to_vec()),
                    Value::Byte(v) => (1, 1, vec![*v]),
                    Value::Ascii(s) => {
                        let mut b = s.as_bytes().to_vec();
                        b.push(0);
                        (2, b.len() as u32, b)
                    }
                    Value::Rationals(list) => {
                        let mut b = Vec::new();
                        for (n, d) in list {
                            b.extend(self.u32(*n));
                            b.extend(self.u32(*d));
                        }
                        (5, list.len() as u32, b)
                    }
                };
                out.extend(self.u16(kind));
                out.extend(self.u32(count));
                if bytes.len() <= 4 {
                    let mut inline = bytes;
                    inline.resize(4, 0);
                    out.extend(inline);
                } else {
                    out.extend(self.u32((data_base + data.len()) as u32));
                    data.extend(bytes);
                }
            }
            out.extend(self.u32(0));
            out
        }
    }

    struct Sample {
        gps: Option<(&'static str, f64, &'static str, f64)>,
        alt: Option<(u32, u32, u8)>,
        original: Option<&'static str>,
        date_time: Option<&'static str>,
        offset: Option<&'static str>,
    }

    fn dms(value: f64) -> Value {
        let degrees = value.floor();
        let minutes = ((value - degrees) * 60.0).floor();
        let seconds = ((value - degrees) * 60.0 - minutes) * 60.0;
        Value::Rationals(vec![
            (degrees as u32, 1),
            (minutes as u32, 1),
            ((seconds * 1000.0).round() as u32, 1000),
        ])
    }

    /// A TIFF block with IFD0, an Exif IFD and a GPS IFD.
    fn tiff(little: bool, sample: &Sample) -> Vec<u8> {
        let w = Writer { little };
        let mut root: Vec<(u16, Value)> = Vec::new();
        if let Some(text) = sample.date_time {
            root.push((0x0132, Value::Ascii(text)));
        }
        let mut exif: Vec<(u16, Value)> = Vec::new();
        if let Some(text) = sample.original {
            exif.push((0x9003, Value::Ascii(text)));
        }
        if let Some(text) = sample.offset {
            exif.push((0x9011, Value::Ascii(text)));
        }
        let mut gps: Vec<(u16, Value)> = Vec::new();
        if let Some((lat_ref, lat, lon_ref, lon)) = sample.gps {
            gps.push((0x0001, Value::Ascii(lat_ref)));
            gps.push((0x0002, dms(lat)));
            gps.push((0x0003, Value::Ascii(lon_ref)));
            gps.push((0x0004, dms(lon)));
        }
        if let Some((n, d, below)) = sample.alt {
            gps.push((0x0005, Value::Byte(below)));
            gps.push((0x0006, Value::Rationals(vec![(n, d)])));
        }
        // Pointers first, so the directories have their final sizes.
        let has_exif = !exif.is_empty();
        let has_gps = !gps.is_empty();
        let size = |n: usize| 2 + 12 * n + 4;
        let n_root = root.len() + usize::from(has_exif) + usize::from(has_gps);
        let exif_at = 8 + size(n_root);
        let gps_at = exif_at + if has_exif { size(exif.len()) } else { 0 };
        let data_at = gps_at + if has_gps { size(gps.len()) } else { 0 };
        if has_exif {
            root.push((0x8769, Value::Long(exif_at as u32)));
        }
        if has_gps {
            root.push((0x8825, Value::Long(gps_at as u32)));
        }
        root.sort_by_key(|(tag, _)| *tag);

        // Out-of-line data of all three directories shares one area.
        let mut data = Vec::new();
        let root_ifd = w.ifd(&root, &mut data, data_at);
        let exif_ifd = if has_exif {
            w.ifd(&exif, &mut data, data_at)
        } else {
            Vec::new()
        };
        let gps_ifd = if has_gps {
            w.ifd(&gps, &mut data, data_at)
        } else {
            Vec::new()
        };
        let mut out = Vec::new();
        out.extend(if little { *b"II" } else { *b"MM" });
        out.extend(w.u16(42));
        out.extend(w.u32(8));
        out.extend(root_ifd);
        out.extend(exif_ifd);
        out.extend(gps_ifd);
        out.extend(data);
        out
    }

    fn jpeg(tiff: &[u8]) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        // A JFIF segment first: the reader has to skip it.
        let jfif = b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0";
        out.extend([0xFF, 0xE0]);
        out.extend((jfif.len() as u16 + 2).to_be_bytes());
        out.extend(jfif);
        out.extend([0xFF, 0xE1]);
        out.extend((tiff.len() as u16 + 8).to_be_bytes());
        out.extend(b"Exif\0\0");
        out.extend(tiff);
        out.extend([0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]);
        out
    }

    fn aneto() -> Sample {
        Sample {
            gps: Some(("N", 42.6325, "E", 0.6575)),
            alt: Some((3402, 1, 0)),
            original: Some("2025:07:12 09:14:05"),
            date_time: Some("2025:07:13 10:00:00"),
            offset: Some("+02:00"),
        }
    }

    fn assert_aneto(info: &ExifInfo) {
        let lat = info.lat.expect("latitude");
        let lon = info.lon.expect("longitude");
        assert!((lat - 42.6325).abs() < 1e-6, "{lat}");
        assert!((lon - 0.6575).abs() < 1e-6, "{lon}");
        assert_eq!(info.alt_m, Some(3402.0));
        assert_eq!(info.taken.as_deref(), Some("2025-07-12T09:14:05"));
        assert_eq!(info.taken_offset.as_deref(), Some("+02:00"));
    }

    #[test]
    fn reads_little_endian_jpeg() {
        assert_aneto(&read_exif(&jpeg(&tiff(true, &aneto()))));
    }

    #[test]
    fn reads_big_endian_jpeg() {
        assert_aneto(&read_exif(&jpeg(&tiff(false, &aneto()))));
    }

    #[test]
    fn southern_and_western_references_flip_the_sign() {
        let sample = Sample {
            gps: Some(("S", 33.5, "W", 70.25)),
            alt: Some((12, 1, 1)),
            original: None,
            date_time: None,
            offset: None,
        };
        let info = read_exif(&jpeg(&tiff(true, &sample)));
        assert!((info.lat.unwrap() + 33.5).abs() < 1e-9);
        assert!((info.lon.unwrap() + 70.25).abs() < 1e-9);
        assert_eq!(info.alt_m, Some(-12.0));
    }

    #[test]
    fn date_time_is_the_fallback_when_there_is_no_original() {
        let sample = Sample {
            gps: None,
            alt: None,
            original: None,
            date_time: Some("2024:01:02 03:04:05"),
            offset: None,
        };
        let info = read_exif(&jpeg(&tiff(false, &sample)));
        assert_eq!(info.taken.as_deref(), Some("2024-01-02T03:04:05"));
        assert_eq!(info.taken_offset, None);
    }

    #[test]
    fn a_photo_without_gps_has_a_date_and_no_position() {
        let sample = Sample {
            gps: None,
            alt: None,
            original: Some("2025:07:12 09:14:05"),
            date_time: None,
            offset: None,
        };
        let info = read_exif(&jpeg(&tiff(true, &sample)));
        assert_eq!(info.position(), None);
        assert_eq!(info.alt_m, None);
        assert_eq!(info.taken.as_deref(), Some("2025-07-12T09:14:05"));
    }

    #[test]
    fn a_missing_hemisphere_reference_discards_the_position() {
        // Latitude without its N/S letter is not trusted.
        let w = Writer { little: true };
        let mut data = Vec::new();
        let gps = [(0x0002u16, dms(42.5))];
        let gps_ifd = w.ifd(&gps, &mut data, 8 + 18 + 18);
        let root = [(0x8825u16, Value::Long(8 + 18))];
        let mut data_root = Vec::new();
        let root_ifd = w.ifd(&root, &mut data_root, 0);
        let mut block = Vec::new();
        block.extend(*b"II");
        block.extend(w.u16(42));
        block.extend(w.u32(8));
        block.extend(root_ifd);
        block.extend(gps_ifd);
        block.extend(data);
        assert_eq!(read_exif(&jpeg(&block)).position(), None);
    }

    #[test]
    fn coordinates_out_of_range_are_dropped() {
        let sample = Sample {
            gps: Some(("N", 95.0, "E", 10.0)),
            alt: None,
            original: None,
            date_time: None,
            offset: None,
        };
        assert_eq!(read_exif(&jpeg(&tiff(true, &sample))).position(), None);
    }

    #[test]
    fn a_zero_denominator_is_not_a_coordinate() {
        let w = Writer { little: true };
        let mut data = Vec::new();
        let gps = [
            (0x0001u16, Value::Ascii("N")),
            (0x0002, Value::Rationals(vec![(42, 0), (0, 1), (0, 1)])),
            (0x0003, Value::Ascii("E")),
            (0x0004, Value::Rationals(vec![(0, 1), (30, 1), (0, 1)])),
        ];
        let gps_ifd = w.ifd(&gps, &mut data, 8 + 18 + 54);
        let root = [(0x8825u16, Value::Long(8 + 18))];
        let mut unused = Vec::new();
        let root_ifd = w.ifd(&root, &mut unused, 0);
        let mut block = Vec::new();
        block.extend(*b"II");
        block.extend(w.u16(42));
        block.extend(w.u32(8));
        block.extend(root_ifd);
        block.extend(gps_ifd);
        block.extend(data);
        assert_eq!(read_exif(&jpeg(&block)).position(), None);
    }

    #[test]
    fn garbage_never_panics() {
        assert_eq!(read_exif(&[]), ExifInfo::default());
        assert_eq!(read_exif(b"not an image at all"), ExifInfo::default());
        assert_eq!(read_exif(&[0xFF, 0xD8]), ExifInfo::default());
        assert_eq!(
            read_exif(&[0xFF, 0xD8, 0xFF, 0xE1, 0xFF]),
            ExifInfo::default()
        );
        // A valid header whose IFD pointer points far outside the block.
        let mut bad = jpeg(&tiff(true, &aneto()));
        let at = bad.windows(2).position(|w| w == b"II").unwrap();
        bad[at + 4..at + 8].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
        assert_eq!(read_exif(&bad), ExifInfo::default());
        // Pseudo-random bytes behind a JPEG start.
        let mut noise = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x40];
        noise.extend(b"Exif\0\0MM\0*\0\0\0\x08");
        noise.extend((0..200u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8));
        let _ = read_exif(&noise);
    }

    #[test]
    fn every_truncation_of_a_valid_file_is_safe() {
        let file = jpeg(&tiff(true, &aneto()));
        for len in 0..file.len() {
            let _ = read_exif(&file[..len]);
        }
        // Cut inside the GPS data: no position, and no panic.
        let cut = file.len() - 40;
        assert_eq!(read_exif(&file[..cut]).position(), None);
    }

    #[test]
    fn the_jpeg_walker_stops_at_the_scan() {
        // Exif after SOS is not metadata.
        let mut file = vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02];
        let block = tiff(true, &aneto());
        file.extend([0xFF, 0xE1]);
        file.extend((block.len() as u16 + 8).to_be_bytes());
        file.extend(b"Exif\0\0");
        file.extend(block);
        assert_eq!(read_exif(&file), ExifInfo::default());
    }

    #[test]
    fn reads_png_exif_chunks() {
        let block = tiff(false, &aneto());
        let mut file = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        // IHDR (13 bytes of data), then eXIf.
        file.extend(13u32.to_be_bytes());
        file.extend(b"IHDR");
        file.extend([0u8; 13]);
        file.extend([0u8; 4]);
        file.extend((block.len() as u32).to_be_bytes());
        file.extend(b"eXIf");
        file.extend(&block);
        file.extend([0u8; 4]);
        assert_eq!(sniff_image(&file), Some(ImageKind::Png));
        assert_aneto(&read_exif(&file));
    }

    #[test]
    fn reads_webp_exif_chunks_with_or_without_the_header() {
        let block = tiff(true, &aneto());
        for prefix in [&b""[..], &b"Exif\0\0"[..]] {
            let mut payload = prefix.to_vec();
            payload.extend(&block);
            let mut file = b"RIFF\0\0\0\0WEBP".to_vec();
            file.extend(b"VP8X");
            file.extend(10u32.to_le_bytes());
            file.extend([0u8; 10]);
            file.extend(b"EXIF");
            file.extend((payload.len() as u32).to_le_bytes());
            file.extend(&payload);
            assert_eq!(sniff_image(&file), Some(ImageKind::Webp));
            assert_aneto(&read_exif(&file));
        }
    }

    #[test]
    fn sniffing_ignores_the_file_name() {
        assert_eq!(
            sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(ImageKind::Jpeg)
        );
        assert_eq!(sniff_image(b"GIF89a"), None);
        // HEIC is an ISO base media file: refused.
        assert_eq!(sniff_image(b"\0\0\0\x18ftypheic"), None);
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(ImageKind::Jpeg.mime(), "image/jpeg");
        assert_eq!(ImageKind::Webp.extension(), "webp");
    }

    #[test]
    fn dates_are_validated() {
        assert_eq!(
            parse_exif_date("2025:07:12 09:14:05").as_deref(),
            Some("2025-07-12T09:14:05")
        );
        assert_eq!(parse_exif_date("0000:00:00 00:00:00"), None);
        assert_eq!(parse_exif_date("2025:13:12 09:14:05"), None);
        assert_eq!(parse_exif_date("2025:07:12 25:14:05"), None);
        assert_eq!(parse_exif_date("2025-07-12 09:14:05"), None);
        assert_eq!(parse_exif_date("hier"), None);
    }
}
