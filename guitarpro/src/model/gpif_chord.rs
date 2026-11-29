//! Guitar Pro 6/7 (GPIF) chord diagrams, kept as Guitar Pro writes them so a
//! `.gpx` / `.gp` export reproduces them. Shared by the legacy model (on a
//! track's diagram collection) and the optimized model (carried through it
//! for the roundtrip).
//!
//! A GPIF track lists its chords once, in the `DiagramCollection` property:
//!
//! ```xml
//! <Item id="0" name="Em">
//!   <Diagram stringCount="6" fretCount="5" baseFret="0" barsStates="1 1 1 1 1">
//!     <Fret string="1" fret="2"/>            <!-- string 0 = lowest -->
//!     <Fingering><Position finger="Index" fret="2" string="1"/></Fingering>
//!     <Property name="ShowName" type="bool" value="true"/>
//!   </Diagram>
//!   <Chord>
//!     <KeyNote step="E" accidental="Natural"/>
//!     <BassNote step="E" accidental="Natural"/>
//!     <Degree interval="Third" alteration="Minor" omitted="false"/>
//!   </Chord>
//! </Item>
//! ```
//!
//! and beats point at an item by id (`<Chord>0</Chord>`). Fret numbers are
//! relative to `baseFret` (absolute fret = `baseFret + fret`), as alphaTab
//! reads them.

use serde::{Deserialize, Serialize};

/// The fret GPIF writes for a muted string in a fingering position.
pub const MUTED_FRET: u32 = u32::MAX;

/// One item of a track's `DiagramCollection`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GpifChordItem {
    /// The id beats reference it by.
    pub id: i32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagram: Option<GpifDiagram>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chord: Option<GpifChordSpelling>,
}

/// The fretboard grid of a chord.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GpifDiagram {
    pub string_count: u8,
    pub fret_count: u8,
    /// The fret above the grid's first row (0 = the nut).
    pub base_fret: u8,
    /// The `barsStates` attribute, verbatim (e.g. `"1 1 1 1 1"`).
    pub bars_states: String,
    /// Fretted strings, in document order.
    pub frets: Vec<GpifFret>,
    /// `None` = no `<Fingering>` element (an empty one is `Some(vec![])`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingering: Option<Vec<GpifFingerPosition>>,
    /// `<Property name type value/>` display flags (ShowName, ShowDiagram, …).
    pub properties: Vec<GpifDiagramProperty>,
}

/// `<Fret string fret/>`: `string` 0 is the lowest; `fret` is relative to
/// [`GpifDiagram::base_fret`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GpifFret {
    pub string: u8,
    pub fret: u8,
}

/// `<Position finger fret string/>`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GpifFingerPosition {
    /// `None`, `Thumb`, `Index`, `Middle`, `Ring` or `Pinky`, verbatim.
    pub finger: String,
    /// Relative to the base fret; [`MUTED_FRET`] for a muted string.
    pub fret: u32,
    pub string: u8,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GpifDiagramProperty {
    pub name: String,
    /// The `type` attribute (`bool`, …).
    pub kind: String,
    pub value: String,
}

/// The `<Chord>` spelling: root, bass and the degrees above the root.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GpifChordSpelling {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_note: Option<GpifChordNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bass_note: Option<GpifChordNote>,
    pub degrees: Vec<GpifChordDegree>,
}

/// `step` is a letter (`C`…`B`); `accidental` is GPIF's word for it
/// (`Natural`, `Sharp`, `Flat`, …), both verbatim.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GpifChordNote {
    pub step: String,
    pub accidental: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GpifChordDegree {
    /// `Third`, `Fifth`, …
    pub interval: String,
    /// `Major`, `Minor`, `Perfect`, …
    pub alteration: String,
    pub omitted: bool,
}

impl GpifChordNote {
    /// Its pitch class (0 = C … 11 = B), or `None` for a step or accidental
    /// GPIF doesn't use.
    pub fn pitch_class(&self) -> Option<i8> {
        let natural = match self.step.as_str() {
            "C" => 0,
            "D" => 2,
            "E" => 4,
            "F" => 5,
            "G" => 7,
            "A" => 9,
            "B" => 11,
            _ => return None,
        };
        let shift = match self.accidental.as_str() {
            "Natural" | "" => 0,
            "Sharp" => 1,
            "Flat" => -1,
            "DoubleSharp" => 2,
            "DoubleFlat" => -2,
            _ => return None,
        };
        Some((natural + shift + 12) % 12)
    }

    /// The note for pitch class `value` (0–11), spelled with a sharp or a
    /// flat when it isn't natural.
    pub fn from_pitch_class(value: i8, sharp: bool) -> GpifChordNote {
        const SHARP: [(&str, &str); 12] = [
            ("C", "Natural"),
            ("C", "Sharp"),
            ("D", "Natural"),
            ("D", "Sharp"),
            ("E", "Natural"),
            ("F", "Natural"),
            ("F", "Sharp"),
            ("G", "Natural"),
            ("G", "Sharp"),
            ("A", "Natural"),
            ("A", "Sharp"),
            ("B", "Natural"),
        ];
        const FLAT: [(&str, &str); 12] = [
            ("C", "Natural"),
            ("D", "Flat"),
            ("D", "Natural"),
            ("E", "Flat"),
            ("E", "Natural"),
            ("F", "Natural"),
            ("G", "Flat"),
            ("G", "Natural"),
            ("A", "Flat"),
            ("A", "Natural"),
            ("B", "Flat"),
            ("B", "Natural"),
        ];
        let index = value.rem_euclid(12) as usize;
        let (step, accidental) = if sharp { SHARP[index] } else { FLAT[index] };
        GpifChordNote {
            step: step.to_string(),
            accidental: accidental.to_string(),
        }
    }
}

/// The triad qualities a GPIF degree list is known to spell. Guitar Pro's
/// files only show these; other qualities are left to the raw degrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriadQuality {
    Major,
    Minor,
}

impl TriadQuality {
    /// The degrees Guitar Pro writes for it.
    pub fn degrees(self) -> Vec<GpifChordDegree> {
        let third = match self {
            TriadQuality::Major => "Major",
            TriadQuality::Minor => "Minor",
        };
        vec![
            GpifChordDegree {
                interval: "Third".to_string(),
                alteration: third.to_string(),
                omitted: false,
            },
            GpifChordDegree {
                interval: "Fifth".to_string(),
                alteration: "Perfect".to_string(),
                omitted: false,
            },
        ]
    }

    /// The quality `degrees` spell exactly (a third and a perfect fifth,
    /// nothing else), if any.
    pub fn from_degrees(degrees: &[GpifChordDegree]) -> Option<TriadQuality> {
        [TriadQuality::Major, TriadQuality::Minor]
            .into_iter()
            .find(|quality| quality.degrees() == degrees)
    }
}

impl GpifDiagram {
    /// Absolute fret per string (index = GPIF string, 0 = lowest), `-1`
    /// for a string with no `<Fret>`.
    pub fn absolute_frets(&self) -> Vec<i8> {
        let mut frets = vec![-1i8; usize::from(self.string_count)];
        for fret in &self.frets {
            if let Some(slot) = frets.get_mut(usize::from(fret.string)) {
                *slot = i8::try_from(u16::from(self.base_fret) + u16::from(fret.fret))
                    .unwrap_or(i8::MAX);
            }
        }
        frets
    }

    /// The value of the `<Property name=…>` display flag, if present.
    pub fn property(&self, name: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|prop| prop.name == name)
            .map(|prop| prop.value.as_str())
    }

    /// Barres as alphaTab reads them: a finger (other than `None`) on
    /// several strings of the same fret. `(absolute fret, lowest string,
    /// highest string)`, by fret.
    pub fn barres(&self) -> Vec<(u8, u8, u8)> {
        let mut by_finger: Vec<(&str, u32, u8, u8, usize)> = Vec::new();
        for position in self.fingering.iter().flatten() {
            if position.finger == "None" || position.fret == MUTED_FRET {
                continue;
            }
            match by_finger
                .iter_mut()
                .find(|(finger, fret, ..)| *finger == position.finger && *fret == position.fret)
            {
                Some((_, _, low, high, count)) => {
                    *low = (*low).min(position.string);
                    *high = (*high).max(position.string);
                    *count += 1;
                }
                None => by_finger.push((
                    &position.finger,
                    position.fret,
                    position.string,
                    position.string,
                    1,
                )),
            }
        }
        let mut barres: Vec<(u8, u8, u8)> = by_finger
            .into_iter()
            .filter(|&(.., count)| count > 1)
            .map(|(_, fret, low, high, _)| {
                let absolute = u32::from(self.base_fret) + fret;
                (u8::try_from(absolute).unwrap_or(u8::MAX), low, high)
            })
            .collect();
        barres.sort_unstable();
        barres
    }
}

/// XML-escape an attribute value.
fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

impl GpifChordItem {
    /// The `<Item>` element as GPIF writes it.
    pub fn to_gpif_xml(&self) -> String {
        let mut xml = format!(
            "<Item id=\"{}\" name=\"{}\">",
            self.id,
            escape_attr(&self.name)
        );
        if let Some(diagram) = &self.diagram {
            xml.push_str(&format!(
                "<Diagram stringCount=\"{}\" fretCount=\"{}\" baseFret=\"{}\" barsStates=\"{}\">",
                diagram.string_count,
                diagram.fret_count,
                diagram.base_fret,
                escape_attr(&diagram.bars_states)
            ));
            for fret in &diagram.frets {
                xml.push_str(&format!(
                    "<Fret string=\"{}\" fret=\"{}\"/>",
                    fret.string, fret.fret
                ));
            }
            if let Some(fingering) = &diagram.fingering {
                xml.push_str("<Fingering>");
                for position in fingering {
                    xml.push_str(&format!(
                        "<Position finger=\"{}\" fret=\"{}\" string=\"{}\"/>",
                        escape_attr(&position.finger),
                        position.fret,
                        position.string
                    ));
                }
                xml.push_str("</Fingering>");
            }
            for prop in &diagram.properties {
                xml.push_str(&format!(
                    "<Property name=\"{}\" type=\"{}\" value=\"{}\"/>",
                    escape_attr(&prop.name),
                    escape_attr(&prop.kind),
                    escape_attr(&prop.value)
                ));
            }
            xml.push_str("</Diagram>");
        }
        if let Some(chord) = &self.chord {
            xml.push_str("<Chord>");
            for (tag, note) in [("KeyNote", &chord.key_note), ("BassNote", &chord.bass_note)] {
                if let Some(note) = note {
                    xml.push_str(&format!(
                        "<{tag} step=\"{}\" accidental=\"{}\"/>",
                        escape_attr(&note.step),
                        escape_attr(&note.accidental)
                    ));
                }
            }
            for degree in &chord.degrees {
                xml.push_str(&format!(
                    "<Degree interval=\"{}\" alteration=\"{}\" omitted=\"{}\"/>",
                    escape_attr(&degree.interval),
                    escape_attr(&degree.alteration),
                    degree.omitted
                ));
            }
            xml.push_str("</Chord>");
        }
        xml.push_str("</Item>");
        xml
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(step: &str, accidental: &str) -> GpifChordNote {
        GpifChordNote {
            step: step.to_string(),
            accidental: accidental.to_string(),
        }
    }

    #[test]
    fn pitch_classes_of_notes() {
        assert_eq!(note("C", "Natural").pitch_class(), Some(0));
        assert_eq!(note("F", "Sharp").pitch_class(), Some(6));
        assert_eq!(note("B", "Flat").pitch_class(), Some(10));
        assert_eq!(note("C", "Flat").pitch_class(), Some(11));
        assert_eq!(note("B", "DoubleSharp").pitch_class(), Some(1));
        assert_eq!(note("H", "Natural").pitch_class(), None);
        assert_eq!(note("C", "Quarter").pitch_class(), None);
    }

    #[test]
    fn notes_from_pitch_classes_roundtrip() {
        for value in 0..12 {
            for sharp in [true, false] {
                let spelled = GpifChordNote::from_pitch_class(value, sharp);
                assert_eq!(spelled.pitch_class(), Some(value), "{spelled:?}");
            }
        }
        assert_eq!(GpifChordNote::from_pitch_class(6, false), note("G", "Flat"));
        assert_eq!(
            GpifChordNote::from_pitch_class(-1, true),
            note("B", "Natural")
        );
    }

    #[test]
    fn triad_qualities_from_degrees() {
        assert_eq!(
            TriadQuality::from_degrees(&TriadQuality::Minor.degrees()),
            Some(TriadQuality::Minor)
        );
        assert_eq!(
            TriadQuality::from_degrees(&TriadQuality::Major.degrees()),
            Some(TriadQuality::Major)
        );
        assert_eq!(TriadQuality::from_degrees(&[]), None);
        let mut seventh = TriadQuality::Major.degrees();
        seventh.push(GpifChordDegree {
            interval: "Seventh".to_string(),
            alteration: "Minor".to_string(),
            omitted: false,
        });
        assert_eq!(TriadQuality::from_degrees(&seventh), None);
    }

    fn diagram() -> GpifDiagram {
        GpifDiagram {
            string_count: 6,
            fret_count: 5,
            base_fret: 4,
            bars_states: "1 1 1 1 1".to_string(),
            frets: vec![
                GpifFret { string: 0, fret: 1 },
                GpifFret { string: 1, fret: 3 },
                GpifFret { string: 5, fret: 1 },
            ],
            fingering: Some(vec![
                GpifFingerPosition {
                    finger: "Index".to_string(),
                    fret: 1,
                    string: 0,
                },
                GpifFingerPosition {
                    finger: "Ring".to_string(),
                    fret: 3,
                    string: 1,
                },
                GpifFingerPosition {
                    finger: "Index".to_string(),
                    fret: 1,
                    string: 5,
                },
                GpifFingerPosition {
                    finger: "None".to_string(),
                    fret: MUTED_FRET,
                    string: 2,
                },
            ]),
            properties: vec![GpifDiagramProperty {
                name: "ShowName".to_string(),
                kind: "bool".to_string(),
                value: "false".to_string(),
            }],
        }
    }

    #[test]
    fn absolute_frets_add_the_base_fret() {
        assert_eq!(diagram().absolute_frets(), vec![5, 7, -1, -1, -1, 5]);
    }

    #[test]
    fn barres_are_one_finger_on_several_strings() {
        assert_eq!(diagram().barres(), vec![(5, 0, 5)]);
    }

    #[test]
    fn property_lookup() {
        assert_eq!(diagram().property("ShowName"), Some("false"));
        assert_eq!(diagram().property("ShowDiagram"), None);
    }

    #[test]
    fn item_xml_lists_every_part() {
        let item = GpifChordItem {
            id: 3,
            name: "A<b>\"".to_string(),
            diagram: Some(diagram()),
            chord: Some(GpifChordSpelling {
                key_note: Some(note("A", "Natural")),
                bass_note: None,
                degrees: TriadQuality::Minor.degrees(),
            }),
        };
        let xml = item.to_gpif_xml();
        assert!(xml.starts_with("<Item id=\"3\" name=\"A&lt;b&gt;&quot;\">"));
        assert!(xml.contains("baseFret=\"4\" barsStates=\"1 1 1 1 1\">"));
        assert!(xml.contains("<Fret string=\"5\" fret=\"1\"/>"));
        assert!(xml.contains("<Position finger=\"None\" fret=\"4294967295\" string=\"2\"/>"));
        assert!(xml.contains("<Property name=\"ShowName\" type=\"bool\" value=\"false\"/>"));
        assert!(xml.contains("<KeyNote step=\"A\" accidental=\"Natural\"/>"));
        assert!(!xml.contains("BassNote"));
        assert!(
            xml.contains("<Degree interval=\"Third\" alteration=\"Minor\" omitted=\"false\"/>")
        );
        assert!(xml.ends_with("</Chord></Item>"));
    }

    #[test]
    fn item_xml_without_diagram_or_fingering() {
        let mut bare = diagram();
        bare.fingering = None;
        let xml = GpifChordItem {
            id: 0,
            name: "G".to_string(),
            diagram: Some(bare),
            chord: None,
        }
        .to_gpif_xml();
        assert!(!xml.contains("Fingering"));
        assert!(!xml.contains("<Chord>"));
        let name_only = GpifChordItem {
            id: 1,
            name: "C".to_string(),
            ..Default::default()
        }
        .to_gpif_xml();
        assert_eq!(name_only, "<Item id=\"1\" name=\"C\"></Item>");
    }
}
