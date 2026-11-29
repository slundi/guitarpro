//! GPIF chord diagrams ↔ the legacy model.
//!
//! Reading keeps each `DiagramCollection` item verbatim
//! ([`GpifChordItem`], on the legacy track) and derives a legacy [`Chord`]
//! from it for the beats that show it (analysis, GP3–5 export). Writing
//! uses the kept item, or builds one from a GP3–5 chord.
//!
//! Strings: GPIF numbers them from the lowest (0); the legacy chord of a
//! GPIF track keeps that order (`strings[i]` = GPIF string `i`), like the
//! track's own tuning read from GPIF.

use crate::io::gpif::DiagramItem;
use crate::model::gpif_chord::{
    GpifChordDegree, GpifChordItem, GpifChordNote, GpifChordSpelling, GpifDiagram,
    GpifDiagramProperty, GpifFingerPosition, GpifFret, MUTED_FRET, TriadQuality,
};
use crate::model::legacy::chord::{Barre, Chord, PitchClass};
use crate::model::legacy::enums::{ChordType, Fingering};

/// A legacy chord's omission flags: tonic, third, fifth, seventh, ninth,
/// eleventh, thirteenth. GPIF names the degrees.
const OMISSION_INTERVALS: [&str; 7] = [
    "Tonic",
    "Third",
    "Fifth",
    "Seventh",
    "Ninth",
    "Eleventh",
    "Thirteenth",
];

/// GPIF's finger names, as the legacy fingering of a chord string.
fn fingering_from_name(name: &str) -> Fingering {
    match name {
        "None" => Fingering::Open,
        "Thumb" => Fingering::Thumb,
        "Index" => Fingering::Index,
        "Middle" => Fingering::Middle,
        "Ring" => Fingering::Annular,
        "Pinky" => Fingering::Little,
        _ => Fingering::Unknown(-2),
    }
}

/// Inverse of [`fingering_from_name`]; `None` for an unknown finger (the
/// string gets no position).
fn fingering_name(fingering: &Fingering) -> Option<&'static str> {
    match fingering {
        Fingering::Open => Some("None"),
        Fingering::Thumb => Some("Thumb"),
        Fingering::Index => Some("Index"),
        Fingering::Middle => Some("Middle"),
        Fingering::Annular => Some("Ring"),
        Fingering::Little => Some("Pinky"),
        Fingering::Unknown(_) => None,
    }
}

/// The XML item as the shared model keeps it.
pub(crate) fn item_from_xml(xml: &DiagramItem) -> GpifChordItem {
    GpifChordItem {
        id: xml.id,
        name: xml.name.clone(),
        diagram: xml.diagram.as_ref().map(|diagram| GpifDiagram {
            string_count: diagram.string_count,
            fret_count: diagram.fret_count,
            base_fret: diagram.base_fret,
            bars_states: diagram.bars_states.clone(),
            frets: diagram
                .frets
                .iter()
                .map(|fret| GpifFret {
                    string: fret.string,
                    fret: fret.fret,
                })
                .collect(),
            fingering: diagram.fingering.as_ref().map(|fingering| {
                fingering
                    .positions
                    .iter()
                    .map(|position| GpifFingerPosition {
                        finger: position.finger.clone(),
                        fret: position.fret,
                        string: position.string,
                    })
                    .collect()
            }),
            properties: diagram
                .properties
                .iter()
                .map(|prop| GpifDiagramProperty {
                    name: prop.name.clone(),
                    kind: prop.kind.clone(),
                    value: prop.value.clone(),
                })
                .collect(),
        }),
        chord: xml.chord.as_ref().map(|chord| GpifChordSpelling {
            key_note: chord.key_note.as_ref().map(|note| GpifChordNote {
                step: note.step.clone(),
                accidental: note.accidental.clone(),
            }),
            bass_note: chord.bass_note.as_ref().map(|note| GpifChordNote {
                step: note.step.clone(),
                accidental: note.accidental.clone(),
            }),
            degrees: chord
                .degrees
                .iter()
                .map(|degree| GpifChordDegree {
                    interval: degree.interval.clone(),
                    alteration: degree.alteration.clone(),
                    omitted: degree.omitted == "true",
                })
                .collect(),
        }),
    }
}

/// The legacy chord a beat showing `item` gets. Fields GPIF has no
/// equivalent for are left `None`; the item itself stays the source of
/// truth for a GPIF export (through [`Chord::gpif_id`]).
pub(crate) fn chord_from_item(item: &GpifChordItem) -> Chord {
    let diagram = item.diagram.as_ref();
    let spelling = item.chord.as_ref();
    let key_note = spelling.and_then(|spelling| spelling.key_note.as_ref());
    let sharp = key_note.map(|note| note.accidental == "Sharp");
    let pitch = |note: &GpifChordNote| {
        note.pitch_class()
            .map(|value| PitchClass::from(value, None, sharp))
    };

    let mut omissions = vec![false; OMISSION_INTERVALS.len()];
    for degree in spelling.iter().flat_map(|spelling| &spelling.degrees) {
        if let Some(index) = OMISSION_INTERVALS
            .iter()
            .position(|interval| *interval == degree.interval)
        {
            omissions[index] = degree.omitted;
        }
    }

    let fingerings = diagram
        .and_then(|diagram| {
            let positions = diagram.fingering.as_ref()?;
            let mut fingerings = vec![Fingering::Unknown(-2); usize::from(diagram.string_count)];
            for position in positions {
                if let Some(slot) = fingerings.get_mut(usize::from(position.string)) {
                    *slot = fingering_from_name(&position.finger);
                }
            }
            Some(fingerings)
        })
        .unwrap_or_default();

    Chord {
        length: diagram.map(|diagram| diagram.string_count).unwrap_or(0),
        sharp,
        root: key_note.and_then(pitch),
        kind: spelling
            .and_then(|spelling| TriadQuality::from_degrees(&spelling.degrees))
            .map(|quality| match quality {
                TriadQuality::Major => ChordType::Major,
                TriadQuality::Minor => ChordType::Minor,
            }),
        bass: spelling
            .and_then(|spelling| spelling.bass_note.as_ref())
            .and_then(pitch),
        name: item.name.clone(),
        first_fret: diagram.map(|diagram| diagram.base_fret.saturating_add(1)),
        strings: diagram.map(GpifDiagram::absolute_frets).unwrap_or_default(),
        barres: diagram
            .map(|diagram| {
                diagram
                    .barres()
                    .into_iter()
                    .map(|(fret, low, high)| Barre {
                        fret: i8::try_from(fret).unwrap_or(i8::MAX),
                        // 1-based string numbers, like the track's strings.
                        start: i8::try_from(low.saturating_add(1)).unwrap_or(i8::MAX),
                        end: i8::try_from(high.saturating_add(1)).unwrap_or(i8::MAX),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        omissions,
        fingerings,
        show: diagram
            .and_then(|diagram| diagram.property("ShowFingering"))
            .map(|value| value == "true"),
        new_format: Some(true),
        gpif_id: Some(item.id),
        ..Default::default()
    }
}

/// The diagram flags Guitar Pro writes on every item.
fn display_properties(show_fingering: bool) -> Vec<GpifDiagramProperty> {
    [
        ("ShowName", true),
        ("ShowDiagram", true),
        ("ShowFingering", show_fingering),
    ]
    .into_iter()
    .map(|(name, value)| GpifDiagramProperty {
        name: name.to_string(),
        kind: "bool".to_string(),
        value: value.to_string(),
    })
    .collect()
}

/// A GPIF item for a chord with no GPIF original (a GP3–5 chord), as item
/// `id`. Degrees are written only for the qualities GPIF is known to spell
/// (major and minor triads).
pub(crate) fn item_from_chord(chord: &Chord, id: i32) -> GpifChordItem {
    let string_count = u8::try_from(chord.strings.len()).unwrap_or(u8::MAX);
    let first_fret = chord.first_fret.unwrap_or(1).max(1);
    let base_fret = first_fret - 1;
    let diagram = (!chord.strings.is_empty()).then(|| {
        let relative = |fret: i8| {
            u8::try_from(fret)
                .ok()
                .map(|fret| fret.saturating_sub(base_fret))
        };
        let frets = chord
            .strings
            .iter()
            .enumerate()
            .filter_map(|(string, &fret)| {
                Some(GpifFret {
                    string: u8::try_from(string).ok()?,
                    fret: relative(fret)?,
                })
            })
            .collect();
        let fingering = (!chord.fingerings.is_empty()).then(|| {
            chord
                .fingerings
                .iter()
                .enumerate()
                .filter_map(|(string, fingering)| {
                    let finger = fingering_name(fingering)?;
                    let fret = chord.strings.get(string).copied().and_then(relative);
                    Some(GpifFingerPosition {
                        finger: finger.to_string(),
                        fret: fret.map(u32::from).unwrap_or(MUTED_FRET),
                        string: u8::try_from(string).ok()?,
                    })
                })
                .collect()
        });
        GpifDiagram {
            string_count,
            fret_count: 5,
            base_fret,
            bars_states: "1 1 1 1 1".to_string(),
            frets,
            fingering,
            properties: display_properties(chord.show == Some(true)),
        }
    });
    let sharp = chord.sharp.unwrap_or(true);
    let note = |pitch: &PitchClass| GpifChordNote::from_pitch_class(pitch.value, sharp);
    let quality = match chord.kind {
        Some(ChordType::Major) => Some(TriadQuality::Major),
        Some(ChordType::Minor) => Some(TriadQuality::Minor),
        _ => None,
    };
    let spelling = (chord.root.is_some() || chord.bass.is_some()).then(|| GpifChordSpelling {
        key_note: chord.root.as_ref().map(note),
        bass_note: chord.bass.as_ref().map(note),
        degrees: quality.map(TriadQuality::degrees).unwrap_or_default(),
    });
    GpifChordItem {
        id,
        name: chord.name.clone(),
        diagram,
        chord: spelling,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn em_item() -> GpifChordItem {
        GpifChordItem {
            id: 4,
            name: "Em".to_string(),
            diagram: Some(GpifDiagram {
                string_count: 6,
                fret_count: 5,
                base_fret: 0,
                bars_states: "1 1 1 1 1".to_string(),
                frets: vec![
                    GpifFret { string: 0, fret: 0 },
                    GpifFret { string: 1, fret: 2 },
                    GpifFret { string: 2, fret: 2 },
                ],
                fingering: Some(vec![
                    GpifFingerPosition {
                        finger: "Index".to_string(),
                        fret: 2,
                        string: 1,
                    },
                    GpifFingerPosition {
                        finger: "Ring".to_string(),
                        fret: 2,
                        string: 2,
                    },
                    GpifFingerPosition {
                        finger: "None".to_string(),
                        fret: MUTED_FRET,
                        string: 5,
                    },
                ]),
                properties: display_properties(false),
            }),
            chord: Some(GpifChordSpelling {
                key_note: Some(GpifChordNote::from_pitch_class(4, true)),
                bass_note: Some(GpifChordNote::from_pitch_class(4, true)),
                degrees: TriadQuality::Minor.degrees(),
            }),
        }
    }

    #[test]
    fn chord_from_item_derives_legacy_fields() {
        let chord = chord_from_item(&em_item());
        assert_eq!(chord.name, "Em");
        assert_eq!(chord.gpif_id, Some(4));
        assert_eq!(chord.length, 6);
        assert_eq!(chord.first_fret, Some(1));
        assert_eq!(chord.strings, vec![0, 2, 2, -1, -1, -1]);
        assert_eq!(chord.root.as_ref().map(|root| root.value), Some(4));
        assert_eq!(chord.bass.as_ref().map(|bass| bass.value), Some(4));
        assert_eq!(chord.kind, Some(ChordType::Minor));
        assert_eq!(chord.show, Some(false));
        assert_eq!(chord.new_format, Some(true));
        assert_eq!(chord.omissions, vec![false; 7]);
        assert_eq!(
            chord.fingerings,
            vec![
                Fingering::Unknown(-2),
                Fingering::Index,
                Fingering::Annular,
                Fingering::Unknown(-2),
                Fingering::Unknown(-2),
                Fingering::Open,
            ]
        );
        assert!(chord.barres.is_empty(), "different fingers: no barre");
    }

    #[test]
    fn chord_from_item_without_diagram_or_spelling() {
        let chord = chord_from_item(&GpifChordItem {
            id: 0,
            name: "N.C.".to_string(),
            ..Default::default()
        });
        assert_eq!(chord.name, "N.C.");
        assert!(chord.strings.is_empty());
        assert_eq!(chord.first_fret, None);
        assert_eq!(chord.root, None);
        assert_eq!(chord.kind, None);
        assert!(chord.fingerings.is_empty());
    }

    #[test]
    fn omitted_degrees_set_omission_flags() {
        let mut item = em_item();
        if let Some(spelling) = item.chord.as_mut() {
            spelling.degrees[1].omitted = true; // the fifth
        }
        let chord = chord_from_item(&item);
        assert!(chord.omissions[2]);
        assert_eq!(chord.kind, None, "an omitted fifth is no plain triad");
    }

    #[test]
    fn barres_become_one_based_strings() {
        let mut item = em_item();
        if let Some(diagram) = item.diagram.as_mut() {
            diagram.base_fret = 4;
            diagram.fingering = Some(
                (0u8..6)
                    .map(|string| GpifFingerPosition {
                        finger: "Index".to_string(),
                        fret: 1,
                        string,
                    })
                    .collect(),
            );
        }
        let chord = chord_from_item(&item);
        assert_eq!(chord.first_fret, Some(5));
        assert_eq!(
            chord.barres,
            vec![Barre {
                fret: 5,
                start: 1,
                end: 6
            }]
        );
    }

    #[test]
    fn synthesized_item_reads_back_as_the_same_chord() {
        let original = chord_from_item(&em_item());
        let item = item_from_chord(&original, 9);
        assert_eq!(item.id, 9);
        let back = chord_from_item(&item);
        assert_eq!(back.name, original.name);
        assert_eq!(back.strings, original.strings);
        assert_eq!(back.first_fret, original.first_fret);
        assert_eq!(back.kind, original.kind);
        assert_eq!(back.root, original.root);
        assert_eq!(back.bass, original.bass);
        assert_eq!(back.fingerings, original.fingerings);
        assert_eq!(back.gpif_id, Some(9));
    }

    #[test]
    fn synthesized_item_from_a_gp5_style_chord() {
        // A GP5 barre chord at the 5th fret, frets absolute.
        let chord = Chord {
            name: "A".to_string(),
            first_fret: Some(5),
            strings: vec![5, 7, 7, 6, 5, 5],
            root: Some(PitchClass::from(9, None, Some(true))),
            kind: Some(ChordType::Major),
            show: Some(true),
            ..Default::default()
        };
        let item = item_from_chord(&chord, 0);
        let diagram = item.diagram.as_ref().expect("diagram");
        assert_eq!(diagram.base_fret, 4);
        assert_eq!(diagram.frets[0], GpifFret { string: 0, fret: 1 });
        assert_eq!(diagram.frets[1], GpifFret { string: 1, fret: 3 });
        assert_eq!(diagram.fingering, None, "no fingerings → no element");
        assert_eq!(diagram.property("ShowFingering"), Some("true"));
        let spelling = item.chord.as_ref().expect("spelling");
        assert_eq!(
            spelling.key_note,
            Some(GpifChordNote::from_pitch_class(9, true))
        );
        assert_eq!(spelling.bass_note, None);
        assert_eq!(spelling.degrees, TriadQuality::Major.degrees());
        assert_eq!(chord_from_item(&item).strings, chord.strings);
    }

    #[test]
    fn synthesized_item_skips_unknown_qualities_and_muted_frets() {
        let chord = Chord {
            name: "C7".to_string(),
            first_fret: Some(1),
            strings: vec![-1, 3, 2, 3, 1, 0],
            fingerings: vec![
                Fingering::Unknown(-2),
                Fingering::Annular,
                Fingering::Middle,
                Fingering::Little,
                Fingering::Index,
                Fingering::Open,
            ],
            kind: Some(ChordType::Seventh),
            root: Some(PitchClass::from(0, None, Some(true))),
            ..Default::default()
        };
        let item = item_from_chord(&chord, 1);
        let diagram = item.diagram.as_ref().expect("diagram");
        assert_eq!(diagram.frets.len(), 5, "the muted string has no fret");
        let fingering = diagram.fingering.as_ref().expect("fingering");
        assert_eq!(fingering.len(), 5, "an unknown finger has no position");
        assert_eq!(fingering[0].finger, "Ring");
        assert!(
            item.chord
                .as_ref()
                .is_some_and(|spelling| spelling.degrees.is_empty())
        );
    }

    #[test]
    fn synthesized_item_without_strings_has_no_diagram() {
        let item = item_from_chord(
            &Chord {
                name: "Dm".to_string(),
                ..Default::default()
            },
            2,
        );
        assert!(item.diagram.is_none());
        assert!(item.chord.is_none());
    }
}
