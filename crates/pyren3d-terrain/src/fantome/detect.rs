//! Ghost detection at re-import (US-32, « Réimport : détection et
//! étiquetage »). A track is a ghost when at least one marker is present:
//!
//! * M1: the root `creator` starts with « Pyrénées 3D » and contains « fantôme »;
//! * M2: `<trk><type>` is `virtual_trail`;
//! * M3: `<metadata><name>` or `<trk><name>` starts with « [Fantôme Pyrénées 3D] »;
//! * M4: the text contains the namespace `urn:pyrenees3d:gpx:fantome:1`.
//!
//! M1, M4 and M3 on `<metadata>` hold for every track of the file; M2 and M3
//! on `<trk>` only for their own track. Text comparisons go through
//! [`normalise`] (NFC, then case- and accent-insensitive), since some tools
//! strip accents. For a `<rte>` read as a track (no track point in the file),
//! M2 and M3 read `<rte><type>` and `<rte><name>`.
//!
//! The marks are computed in the same pass as [`crate::gpx::parse_gpx`]
//! ([`crate::gpx::parse_gpx_with_marks`]), so they align with its tracks.

use super::gpx_out::{NAMESPACE, TRK_TYPE};
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Which markers a track carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub m1: bool,
    pub m2: bool,
    pub m3: bool,
    pub m4: bool,
}

impl Marks {
    /// One marker is enough.
    pub fn any(self) -> bool {
        self.m1 || self.m2 || self.m3 || self.m4
    }
}

/// NFC, then accents stripped (NFD without combining marks), lowercase,
/// whitespace runs collapsed to one space and trimmed.
pub fn normalise(text: &str) -> String {
    let nfc: String = text.nfc().collect();
    let bare: String = nfc
        .nfd()
        .filter(|&c| !is_combining_mark(c))
        .flat_map(char::to_lowercase)
        .collect();
    bare.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Per track of [`crate::gpx::parse_gpx`]`(text).tracks`, same order and
/// length. Empty when the file is not a readable GPX.
pub fn ghost_marks(text: &str) -> Vec<Marks> {
    crate::gpx::parse_gpx_with_marks(text)
        .map(|(_, marks)| marks)
        .unwrap_or_default()
}

const CREATOR_START: &str = "pyrenees 3d";
const CREATOR_WORD: &str = "fantome";
const NAME_START: &str = "[fantome pyrenees 3d]";

fn name_marked(name: Option<&str>) -> bool {
    name.is_some_and(|name| normalise(name).starts_with(NAME_START))
}

fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

/// Markers valid for every track of the file: M1, M4, M3 on `<metadata>`.
pub(crate) fn file_marks(creator: Option<&str>, metadata_name: Option<&str>, text: &str) -> Marks {
    let m1 = creator.is_some_and(|creator| {
        let creator = normalise(creator);
        creator.starts_with(CREATOR_START) && creator.contains(CREATOR_WORD)
    });
    Marks {
        m1,
        m2: false,
        m3: name_marked(metadata_name),
        m4: contains_ignore_ascii_case(text, NAMESPACE),
    }
}

/// Adds the markers of one `<trk>` (or `<rte>`): M2, M3 on its name.
pub(crate) fn track_marks(file: Marks, name: Option<&str>, kind: Option<&str>) -> Marks {
    Marks {
        m2: file.m2 || kind.is_some_and(|kind| normalise(kind) == TRK_TYPE),
        m3: file.m3 || name_marked(name),
        ..file
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fantome::gpx_out::{
        write_gpx, GhostMeta, GhostMode, GhostPoint, GhostWeather, ProfileOrigin,
    };
    use crate::gpx::parse_gpx;

    const PT: &str = r#"<trkseg><trkpt lat="42.65" lon="0.64"><ele>2000</ele><time>2026-12-11T08:30:00Z</time></trkpt></trkseg>"#;

    fn file(creator: &str, head: &str, trks: &[&str]) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"{creator}\" xmlns=\"http://www.topografix.com/GPX/1/1\">{head}{}</gpx>",
            trks.concat()
        )
    }

    fn trk(inner: &str) -> String {
        format!("<trk>{inner}{PT}</trk>")
    }

    fn one(text: &str) -> Marks {
        let marks = ghost_marks(text);
        assert_eq!(marks.len(), parse_gpx(text).unwrap().tracks.len());
        assert_eq!(marks.len(), 1, "{text}");
        marks[0]
    }

    #[test]
    fn normalisation() {
        assert_eq!(
            normalise("  Pyrénées 3D — FANTÔME  simulé "),
            "pyrenees 3d — fantome simule"
        );
        // NFD input (e + combining acute) reads like the NFC one.
        assert_eq!(normalise("Pyre\u{301}ne\u{301}es"), "pyrenees");
        assert_eq!(
            normalise("[Fantôme Pyrénées 3D] X"),
            "[fantome pyrenees 3d] x"
        );
    }

    #[test]
    fn each_marker_alone_is_detected() {
        let plain = trk("<name>Aneto</name>");
        let only_m1 = file("Pyrénées 3D — fantôme simulé", "", &[&plain]);
        assert_eq!(
            one(&only_m1),
            Marks {
                m1: true,
                ..Marks::default()
            }
        );

        let only_m2 = file(
            "Garmin Connect",
            "",
            &[&trk("<name>Aneto</name><type>virtual_trail</type>")],
        );
        assert_eq!(
            one(&only_m2),
            Marks {
                m2: true,
                ..Marks::default()
            }
        );

        let only_m3_meta = file(
            "Garmin Connect",
            "<metadata><name>[Fantôme Pyrénées 3D] Aneto</name></metadata>",
            &[&plain],
        );
        assert_eq!(
            one(&only_m3_meta),
            Marks {
                m3: true,
                ..Marks::default()
            }
        );

        let only_m3_trk = file(
            "Garmin Connect",
            "",
            &[&trk("<name>[Fantôme Pyrénées 3D] Aneto</name>")],
        );
        assert_eq!(
            one(&only_m3_trk),
            Marks {
                m3: true,
                ..Marks::default()
            }
        );

        let only_m4 = file(
            "Garmin Connect",
            "<metadata><extensions><x:f xmlns:x=\"URN:pyrenees3d:gpx:fantome:1\"/></extensions></metadata>",
            &[&plain],
        );
        assert_eq!(
            one(&only_m4),
            Marks {
                m4: true,
                ..Marks::default()
            }
        );

        for text in [only_m1, only_m2, only_m3_meta, only_m3_trk, only_m4] {
            assert!(one(&text).any());
        }
    }

    #[test]
    fn accents_and_case_stripped_by_other_tools() {
        let text = file(
            "PYRENEES 3D - FANTOME",
            "",
            &[&trk(
                "<name>[fantome pyrenees 3d] x</name><type> VIRTUAL_TRAIL </type>",
            )],
        );
        assert_eq!(
            one(&text),
            Marks {
                m1: true,
                m2: true,
                m3: true,
                m4: false
            }
        );
    }

    #[test]
    fn real_tracks_are_not_ghosts() {
        let text = file(
            "Garmin Connect",
            "<metadata><name>Sortie fantôme du dimanche</name></metadata>",
            &[&trk("<name>Pyrénées 3D fantôme</name><type>hiking</type>")],
        );
        assert!(!one(&text).any());
        // Creator must *start* with « Pyrénées 3D ».
        let text = file("Strava — Pyrénées 3D fantôme", "", &[&trk("")]);
        assert!(!one(&text).any());
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/samples");
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "gpx") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    let marks = ghost_marks(&text);
                    if let Ok(parsed) = parse_gpx(&text) {
                        assert_eq!(marks.len(), parsed.tracks.len());
                    }
                    assert!(marks.iter().all(|m| !m.any()), "{}", path.display());
                }
            }
        }
    }

    #[test]
    fn track_markers_stay_on_their_track() {
        let text = file(
            "Garmin Connect",
            "",
            &[
                &trk("<name>A</name>"),
                &trk("<name>B</name><type>virtual_trail</type>"),
            ],
        );
        let marks = ghost_marks(&text);
        assert_eq!(
            marks.iter().map(|m| m.any()).collect::<Vec<_>>(),
            [false, true]
        );
        // File-wide markers reach every track.
        let text = file(
            "Pyrénées 3D — fantôme simulé",
            "",
            &[&trk("<name>A</name>"), &trk("<name>B</name>")],
        );
        assert!(ghost_marks(&text).iter().all(|m| m.m1));
    }

    #[test]
    fn dropped_empty_track_keeps_alignment() {
        let text = file(
            "Garmin Connect",
            "",
            &[
                "<trk><name>[Fantôme Pyrénées 3D] vide</name><type>virtual_trail</type><trkseg/></trk>",
                &trk("<name>Réelle</name>"),
                &trk("<name>[Fantôme Pyrénées 3D] B</name>"),
            ],
        );
        let parsed = parse_gpx(&text).unwrap();
        assert_eq!(parsed.tracks.len(), 2);
        assert_eq!(
            ghost_marks(&text),
            [
                Marks::default(),
                Marks {
                    m3: true,
                    ..Marks::default()
                }
            ]
        );
    }

    #[test]
    fn routes_read_their_own_type_and_name() {
        let text = file(
            "Garmin Connect",
            "",
            &[
                "<rte><name>R1</name><rtept lat=\"42.65\" lon=\"0.64\"/></rte>",
                "<rte><name>R2</name><type>virtual_trail</type><rtept lat=\"42.65\" lon=\"0.64\"/></rte>",
            ],
        );
        assert_eq!(parse_gpx(&text).unwrap().tracks.len(), 2);
        assert_eq!(
            ghost_marks(&text),
            [
                Marks::default(),
                Marks {
                    m2: true,
                    ..Marks::default()
                }
            ]
        );
    }

    #[test]
    fn unreadable_files_have_no_marks() {
        assert!(ghost_marks("").is_empty());
        assert!(ghost_marks("<gpx creator=\"Pyrénées 3D fantôme\"></gpx>").is_empty());
        assert!(ghost_marks("not xml").is_empty());
    }

    #[test]
    fn the_writer_output_carries_all_four_markers() {
        for include_hr in [false, true] {
            let meta = GhostMeta {
                route_name: Some("Boucle du Forau d'Aiguallut".into()),
                partial: false,
                mode: GhostMode::Instantane,
                start_unix_s: 1_797_064_200,
                played_start_unix_s: None,
                profile: ProfileOrigin::Local {
                    modified_unix_s: None,
                },
                weather: GhostWeather::DuJour,
                zone: 2,
                alerts: Vec::new(),
                model_rev: "7f3c2a1".into(),
                include_hr,
                generated_unix_s: 1_797_101_527,
            };
            let points = [GhostPoint {
                lat: 42.6485,
                lon: 0.6441,
                ele: 2021.4,
                hr: 96.0,
            }; 3];
            let text = write_gpx(&meta, &points);
            assert_eq!(
                ghost_marks(&text),
                [Marks {
                    m1: true,
                    m2: true,
                    m3: true,
                    m4: true
                }]
            );
        }
    }
}
