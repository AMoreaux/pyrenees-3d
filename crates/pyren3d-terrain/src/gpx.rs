//! GPX 1.0 / 1.1 reader for the track import (US-11).
//!
//! One [`GpxTrack`] per `<trk>`; its `<trkseg>` stay separate segments (no line
//! is drawn between them). When a file has no track point at all, each `<rte>`
//! becomes a track instead. `<wpt>` are ignored. Elements are matched on their
//! local name, so a namespaced or an unprefixed file read the same way.
//!
//! The limits are checked here so the viewer and the tests share them: the
//! file size before anything is read, and the point count while parsing.

use crate::fantome::detect::{self, Marks};

/// Largest GPX accepted, checked on `File.size` before the file is read.
pub const MAX_GPX_BYTES: u64 = 20 * 1024 * 1024;
/// Largest number of `<trkpt>` / `<rtept>` in one file.
pub const MAX_GPX_POINTS: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpxPoint {
    pub lon: f64,
    pub lat: f64,
    pub ele: Option<f64>,
    /// Seconds since 1970-01-01 UTC when `<time>` is a readable ISO 8601 date.
    pub time_s: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GpxTrack {
    /// `<trk><name>` (or `<rte><name>`), trimmed. `None` when absent or empty.
    pub name: Option<String>,
    /// `<trkseg>` in file order. Empty segments are dropped.
    pub segments: Vec<Vec<GpxPoint>>,
    /// True when the points came from a `<rte>`.
    pub from_route: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GpxFile {
    /// `<metadata><name>` (GPX 1.1) or the root `<name>` (GPX 1.0).
    pub name: Option<String>,
    pub tracks: Vec<GpxTrack>,
    /// Points whose `lat` / `lon` were missing, unreadable or out of range.
    /// They are skipped rather than failing the whole file.
    pub skipped_points: usize,
}

impl GpxFile {
    pub fn point_count(&self) -> usize {
        self.tracks
            .iter()
            .flat_map(|track| track.segments.iter())
            .map(Vec::len)
            .sum()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum GpxError {
    /// Larger than [`MAX_GPX_BYTES`]; the file was not read.
    TooLarge { bytes: u64 },
    /// Empty file, whitespace only.
    Empty,
    /// Not XML, or XML whose root is not `<gpx>`.
    NotGpx,
    /// A GPX with no usable track or route point.
    NoPoints,
    /// More than [`MAX_GPX_POINTS`] points.
    TooManyPoints { count: usize },
    /// Every point lies outside the Maladeta box.
    OutsideArea,
}

impl GpxError {
    /// The toast text, in French, naming the file.
    pub fn message(&self, file_name: &str) -> String {
        match self {
            GpxError::TooLarge { bytes } => format!(
                "{file_name} pèse {} : au-delà de 20 Mo par fichier, il n’est pas importé.",
                format_megabytes(*bytes)
            ),
            GpxError::Empty => format!("{file_name} est vide : aucun point de trace."),
            GpxError::NotGpx => format!("{file_name} n’est pas un fichier GPX lisible."),
            GpxError::NoPoints => format!("{file_name} ne contient aucun point de trace."),
            GpxError::TooManyPoints { .. } => {
                format!(
                    "{file_name} compte plus de 100\u{202f}000 points. Simplifiez la trace (par ex. avec GPSBabel ou votre appli) puis réimportez-la."
                )
            }
            GpxError::OutsideArea => {
                format!("{file_name} est hors de la zone Maladeta (0,50–0,73° E, 42,57–42,71° N).")
            }
        }
    }

    /// Short reason for the toast line under the file name.
    pub fn short(&self) -> &'static str {
        match self {
            GpxError::TooLarge { .. } => "plus de 20 Mo",
            GpxError::Empty => "fichier vide",
            GpxError::NotGpx => "pas un GPX lisible",
            GpxError::NoPoints => "aucun point de trace",
            GpxError::TooManyPoints { .. } => "plus de 100 000 points",
            GpxError::OutsideArea => "hors de la zone Maladeta",
        }
    }
}

/// Refuses a file before reading it.
pub fn check_size(bytes: u64) -> Result<(), GpxError> {
    if bytes > MAX_GPX_BYTES {
        Err(GpxError::TooLarge { bytes })
    } else {
        Ok(())
    }
}

/// `true` for a `.gpx` name, any case.
pub fn is_gpx_name(file_name: &str) -> bool {
    file_name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("gpx"))
}

/// File name without the directory and the `.gpx` extension, for a track
/// that has no `<name>`.
pub fn name_from_file(file_name: &str) -> String {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let stem = match base.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("gpx") && !stem.is_empty() => stem,
        _ => base,
    };
    let stem = stem.trim();
    if stem.is_empty() {
        "Trace sans nom".to_string()
    } else {
        stem.to_string()
    }
}

/// Parses a GPX document. See the module documentation for the rules.
pub fn parse_gpx(text: &str) -> Result<GpxFile, GpxError> {
    parse(text, false).map(|(file, _)| file)
}

/// [`parse_gpx`] plus the ghost markers (US-32) of each kept track, in the
/// order of [`GpxFile::tracks`]. See [`crate::fantome::detect`].
pub fn parse_gpx_with_marks(text: &str) -> Result<(GpxFile, Vec<Marks>), GpxError> {
    parse(text, true)
}

fn parse(text: &str, with_marks: bool) -> Result<(GpxFile, Vec<Marks>), GpxError> {
    let original = text;
    check_size(text.len() as u64)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.trim().is_empty() {
        return Err(GpxError::Empty);
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        ..roxmltree::ParsingOptions::default()
    };
    let doc =
        roxmltree::Document::parse_with_options(text, options).map_err(|_| GpxError::NotGpx)?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("gpx") {
        return Err(GpxError::NotGpx);
    }

    let name = children(root, "metadata")
        .next()
        .and_then(|meta| child_text(meta, "name"))
        .or_else(|| child_text(root, "name"));
    let file_marks = if with_marks {
        detect::file_marks(root.attribute("creator"), name.as_deref(), original)
    } else {
        Marks::default()
    };
    let marks_of = |node: roxmltree::Node<'_, '_>| {
        detect::track_marks(
            file_marks,
            child_text(node, "name").as_deref(),
            child_text(node, "type").as_deref(),
        )
    };

    let mut skipped = 0usize;
    let mut count = 0usize;
    let mut tracks = Vec::new();
    let mut marks = Vec::new();
    for trk in children(root, "trk") {
        let mut segments = Vec::new();
        for seg in children(trk, "trkseg") {
            let points = read_points(seg, "trkpt", &mut skipped, &mut count)?;
            if !points.is_empty() {
                segments.push(points);
            }
        }
        if !segments.is_empty() {
            tracks.push(GpxTrack {
                name: child_text(trk, "name"),
                segments,
                from_route: false,
            });
            if with_marks {
                marks.push(marks_of(trk));
            }
        }
    }
    if tracks.is_empty() {
        for rte in children(root, "rte") {
            let points = read_points(rte, "rtept", &mut skipped, &mut count)?;
            if !points.is_empty() {
                tracks.push(GpxTrack {
                    name: child_text(rte, "name"),
                    segments: vec![points],
                    from_route: true,
                });
                if with_marks {
                    marks.push(marks_of(rte));
                }
            }
        }
    }
    if tracks.is_empty() {
        return Err(GpxError::NoPoints);
    }
    Ok((
        GpxFile {
            name,
            tracks,
            skipped_points: skipped,
        },
        marks,
    ))
}

fn children<'a, 'input: 'a>(
    node: roxmltree::Node<'a, 'input>,
    local: &'static str,
) -> impl Iterator<Item = roxmltree::Node<'a, 'input>> + 'a {
    node.children()
        .filter(move |child| child.is_element() && child.tag_name().name() == local)
}

fn child_text(node: roxmltree::Node<'_, '_>, local: &'static str) -> Option<String> {
    let child = children(node, local).next()?;
    let text: String = child
        .descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn read_points(
    parent: roxmltree::Node<'_, '_>,
    local: &'static str,
    skipped: &mut usize,
    count: &mut usize,
) -> Result<Vec<GpxPoint>, GpxError> {
    let mut points = Vec::new();
    for pt in children(parent, local) {
        *count += 1;
        if *count > MAX_GPX_POINTS {
            return Err(GpxError::TooManyPoints { count: *count });
        }
        let lat = pt.attribute("lat").and_then(parse_number);
        let lon = pt.attribute("lon").and_then(parse_number);
        let (Some(lat), Some(lon)) = (lat, lon) else {
            *skipped += 1;
            continue;
        };
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            *skipped += 1;
            continue;
        }
        let ele = child_text(pt, "ele")
            .as_deref()
            .and_then(parse_number)
            .filter(|ele| (-500.0..=9_000.0).contains(ele));
        let time_s = child_text(pt, "time").as_deref().and_then(parse_iso8601);
        points.push(GpxPoint {
            lon,
            lat,
            ele,
            time_s,
        });
    }
    Ok(points)
}

fn parse_number(text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    value.is_finite().then_some(value)
}

/// `YYYY-MM-DDTHH:MM:SS[.fff][Z|±HH:MM]` to seconds since the Unix epoch.
/// A missing offset is read as UTC, which is what GPX 1.1 requires.
pub fn parse_iso8601(text: &str) -> Option<f64> {
    let text = text.trim();
    let (date, rest) = text.split_once(['T', ' '])?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (clock, offset_s) = if let Some(clock) = rest.strip_suffix(['Z', 'z']) {
        (clock, 0.0)
    } else if let Some(pos) = rest.rfind(['+', '-']) {
        let (clock, zone) = rest.split_at(pos);
        let sign = if zone.starts_with('-') { -1.0 } else { 1.0 };
        let zone = &zone[1..];
        let (h, m) = zone.split_once(':').unwrap_or((zone, "0"));
        let h: f64 = h.parse().ok()?;
        let m: f64 = m.parse().ok()?;
        (clock, sign * (h * 3600.0 + m * 60.0))
    } else {
        (rest, 0.0)
    };
    let mut clock_parts = clock.split(':');
    let hour: f64 = clock_parts.next()?.parse().ok()?;
    let minute: f64 = clock_parts.next()?.parse().ok()?;
    let second: f64 = clock_parts.next().unwrap_or("0").parse().ok()?;
    if !(0.0..24.0).contains(&hour)
        || !(0.0..60.0).contains(&minute)
        || !(0.0..61.0).contains(&second)
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days as f64 * 86_400.0 + hour * 3600.0 + minute * 60.0 + second - offset_s)
}

/// Howard Hinnant's proleptic Gregorian day count.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `23,4 Mo` (mebibytes, one decimal, French comma).
pub fn format_megabytes(bytes: u64) -> String {
    let tenths = (bytes as f64 / (1024.0 * 1024.0) * 10.0).round() as u64;
    format!("{},{}\u{a0}Mo", tenths / 10, tenths % 10)
}

/// `100 000` with narrow no-break spaces.
pub fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRK: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="test" xmlns="http://www.topografix.com/GPX/1/1">
  <metadata><name>Sortie du dimanche</name></metadata>
  <wpt lat="42.6" lon="0.6"><name>ignored</name></wpt>
  <trk>
    <name> Aneto par la
      Renclusa </name>
    <trkseg>
      <trkpt lat="42.6950" lon="0.6420"><ele>1890.5</ele><time>2024-07-12T06:30:00Z</time></trkpt>
      <trkpt lat="42.6900" lon="0.6450"><ele>2010</ele><time>2024-07-12T07:00:00Z</time></trkpt>
    </trkseg>
    <trkseg/>
    <trkseg>
      <trkpt lat="42.6400" lon="0.6560"><ele>3350</ele></trkpt>
    </trkseg>
  </trk>
</gpx>"#;

    #[test]
    fn reads_tracks_segments_elevation_and_time() {
        let file = parse_gpx(TRK).unwrap();
        assert_eq!(file.name.as_deref(), Some("Sortie du dimanche"));
        assert_eq!(file.tracks.len(), 1);
        let track = &file.tracks[0];
        assert_eq!(track.name.as_deref(), Some("Aneto par la Renclusa"));
        assert!(!track.from_route);
        assert_eq!(track.segments.len(), 2, "the empty trkseg is dropped");
        assert_eq!(track.segments[0].len(), 2);
        let first = track.segments[0][0];
        assert_eq!(
            (first.lat, first.lon, first.ele),
            (42.695, 0.642, Some(1890.5))
        );
        let duration = track.segments[0][1].time_s.unwrap() - first.time_s.unwrap();
        assert_eq!(duration, 1800.0);
        assert_eq!(track.segments[1][0].time_s, None);
        assert_eq!(file.point_count(), 3);
        assert_eq!(file.skipped_points, 0);
    }

    #[test]
    fn one_track_per_trk() {
        let text = r#"<gpx><trk><name>A</name><trkseg><trkpt lat="42.6" lon="0.6"/></trkseg></trk>
            <trk><trkseg><trkpt lat="42.61" lon="0.61"/></trkseg></trk></gpx>"#;
        let file = parse_gpx(text).unwrap();
        assert_eq!(file.tracks.len(), 2);
        assert_eq!(file.tracks[1].name, None);
    }

    #[test]
    fn routes_are_a_fallback_when_there_is_no_track_point() {
        let text = r#"<gpx version="1.1"><rte><name>Itinéraire</name>
            <rtept lat="42.65" lon="0.62"/><rtept lat="42.66" lon="0.63"><ele>2100</ele></rtept>
            </rte></gpx>"#;
        let file = parse_gpx(text).unwrap();
        assert_eq!(file.tracks.len(), 1);
        assert!(file.tracks[0].from_route);
        assert_eq!(file.tracks[0].name.as_deref(), Some("Itinéraire"));
        assert_eq!(file.tracks[0].segments[0].len(), 2);

        let both = r#"<gpx><trk><trkseg><trkpt lat="42.6" lon="0.6"/></trkseg></trk>
            <rte><rtept lat="42.65" lon="0.62"/></rte></gpx>"#;
        let file = parse_gpx(both).unwrap();
        assert_eq!(file.tracks.len(), 1);
        assert!(!file.tracks[0].from_route, "tracks win over routes");
    }

    #[test]
    fn missing_elevation_is_none() {
        let text = r#"<gpx><trk><trkseg><trkpt lat="42.6" lon="0.6"/>
            <trkpt lat="42.61" lon="0.61"><ele>not a number</ele></trkpt></trkseg></trk></gpx>"#;
        let file = parse_gpx(text).unwrap();
        assert!(file.tracks[0].segments[0].iter().all(|p| p.ele.is_none()));
    }

    #[test]
    fn malformed_xml_is_not_a_gpx() {
        assert_eq!(parse_gpx("<gpx><trk>"), Err(GpxError::NotGpx));
        assert_eq!(parse_gpx("hello world"), Err(GpxError::NotGpx));
        assert_eq!(
            parse_gpx("{\"type\":\"FeatureCollection\"}"),
            Err(GpxError::NotGpx)
        );
        assert_eq!(
            parse_gpx("<kml><Placemark/></kml>"),
            Err(GpxError::NotGpx),
            "well-formed XML with another root"
        );
    }

    #[test]
    fn a_dtd_is_refused() {
        let bomb = r#"<?xml version="1.0"?><!DOCTYPE gpx [<!ENTITY a "aaaa">]><gpx>&a;</gpx>"#;
        assert_eq!(parse_gpx(bomb), Err(GpxError::NotGpx));
    }

    #[test]
    fn empty_and_pointless_files() {
        assert_eq!(parse_gpx(""), Err(GpxError::Empty));
        assert_eq!(parse_gpx(" \n\t"), Err(GpxError::Empty));
        assert_eq!(parse_gpx("\u{feff}"), Err(GpxError::Empty));
        assert_eq!(parse_gpx("<gpx/>"), Err(GpxError::NoPoints));
        assert_eq!(
            parse_gpx(r#"<gpx><wpt lat="42.6" lon="0.6"/><trk><trkseg/></trk></gpx>"#),
            Err(GpxError::NoPoints)
        );
    }

    #[test]
    fn bad_coordinates_are_skipped_and_counted() {
        let text = r#"<gpx><trk><trkseg>
            <trkpt lat="42.6" lon="0.6"/>
            <trkpt lat="abc" lon="0.6"/>
            <trkpt lon="0.6"/>
            <trkpt lat="95" lon="0.6"/>
            <trkpt lat="42.6" lon="NaN"/>
            <trkpt lat=" 42.61 " lon="0.61"/>
            </trkseg></trk></gpx>"#;
        let file = parse_gpx(text).unwrap();
        assert_eq!(file.point_count(), 2);
        assert_eq!(file.skipped_points, 4);

        let all_bad = r#"<gpx><trk><trkseg><trkpt lat="x" lon="y"/></trkseg></trk></gpx>"#;
        assert_eq!(parse_gpx(all_bad), Err(GpxError::NoPoints));
    }

    #[test]
    fn size_limit_is_20_mebibytes() {
        assert_eq!(check_size(MAX_GPX_BYTES), Ok(()));
        assert_eq!(
            check_size(MAX_GPX_BYTES + 1),
            Err(GpxError::TooLarge {
                bytes: MAX_GPX_BYTES + 1
            })
        );
        let message = GpxError::TooLarge { bytes: 24_536_678 }.message("gros.gpx");
        assert!(
            message.starts_with("gros.gpx pèse 23,4\u{a0}Mo"),
            "{message}"
        );
    }

    #[test]
    fn point_limit_is_100_000() {
        let mut text = String::from("<gpx><trk><trkseg>");
        for _ in 0..MAX_GPX_POINTS {
            text.push_str(r#"<trkpt lat="42.6" lon="0.6"/>"#);
        }
        let at_limit = format!("{text}</trkseg></trk></gpx>");
        assert_eq!(parse_gpx(&at_limit).unwrap().point_count(), MAX_GPX_POINTS);
        let over = format!(r#"{text}<trkpt lat="42.6" lon="0.6"/></trkseg></trk></gpx>"#);
        assert_eq!(
            parse_gpx(&over),
            Err(GpxError::TooManyPoints {
                count: MAX_GPX_POINTS + 1
            })
        );
    }

    #[test]
    fn file_names() {
        assert!(is_gpx_name("a.GPX"));
        assert!(is_gpx_name("dir/a.b.gpx"));
        assert!(!is_gpx_name("photo.jpg"));
        assert!(!is_gpx_name("gpx"));
        assert_eq!(name_from_file("aneto-normale.gpx"), "aneto-normale");
        assert_eq!(name_from_file("C:\\traces\\tour.GPX"), "tour");
        assert_eq!(name_from_file(".gpx"), ".gpx");
        assert_eq!(name_from_file("  "), "Trace sans nom");
    }

    #[test]
    fn error_messages_are_french_and_name_the_file() {
        assert_eq!(
            GpxError::NotGpx.message("x.gpx"),
            "x.gpx n’est pas un fichier GPX lisible."
        );
        assert_eq!(
            GpxError::NoPoints.message("x.gpx"),
            "x.gpx ne contient aucun point de trace."
        );
        assert_eq!(
            GpxError::OutsideArea.message("luchon.gpx"),
            "luchon.gpx est hors de la zone Maladeta (0,50–0,73° E, 42,57–42,71° N)."
        );
        assert_eq!(
            GpxError::TooManyPoints { count: 100_001 }.message("x.gpx"),
            "x.gpx compte plus de 100\u{202f}000 points. Simplifiez la trace (par ex. avec GPSBabel ou votre appli) puis réimportez-la."
        );
        assert_eq!(group_digits(1_234_567), "1\u{202f}234\u{202f}567");
    }

    #[test]
    fn iso_dates() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(parse_iso8601("2000-03-01T00:00:00Z"), Some(951_868_800.0));
        assert_eq!(
            parse_iso8601("2024-07-12T08:30:00+02:00"),
            parse_iso8601("2024-07-12T06:30:00Z")
        );
        assert_eq!(
            parse_iso8601("2024-07-12T06:30:00.500Z"),
            Some(1_720_765_800.5)
        );
        assert_eq!(parse_iso8601("yesterday"), None);
        assert_eq!(parse_iso8601("2024-13-01T00:00:00Z"), None);
    }
}
