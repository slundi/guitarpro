use super::*;
use crate::error::{GpResult, ToPrimitiveGp};
use crate::{
    io::primitive::*,
    model::legacy::{enums::*, song::*},
};

pub trait SongChordOps {
    fn read_chord(&self, data: &[u8], seek: &mut usize, string_count: u8) -> GpResult<Chord>;
    fn read_old_format_chord(
        &self,
        data: &[u8],
        seek: &mut usize,
        chord: &mut Chord,
    ) -> GpResult<()>;
    fn read_new_format_chord_v3(
        &self,
        data: &[u8],
        seek: &mut usize,
        chord: &mut Chord,
    ) -> GpResult<()>;
    fn read_new_format_chord_v4(
        &self,
        data: &[u8],
        seek: &mut usize,
        chord: &mut Chord,
    ) -> GpResult<()>;
    fn write_chord(&self, data: &mut Vec<u8>, beat: &crate::model::legacy::beat::Beat);
    fn write_new_format_chord(&self, data: &mut Vec<u8>, chord: &Chord);
    fn write_old_format_chord(&self, data: &mut Vec<u8>, chord: &Chord);
    fn write_chord_v4(&self, data: &mut Vec<u8>, beat: &crate::model::legacy::beat::Beat);
}

impl SongChordOps for Song {
    fn read_chord(&self, data: &[u8], seek: &mut usize, string_count: u8) -> GpResult<Chord> {
        let mut c = Chord {
            length: string_count,
            strings: Vec::new(),
            ..Default::default()
        };
        c.new_format = Some(read_bool(data, seek)?);
        if c.new_format == Some(true) {
            if self.version.number.0 == 3 {
                self.read_new_format_chord_v3(data, seek, &mut c)?;
            } else {
                self.read_new_format_chord_v4(data, seek, &mut c)?;
            }
        } else {
            self.read_old_format_chord(data, seek, &mut c)?;
        }
        Ok(c)
    }

    fn read_old_format_chord(
        &self,
        data: &[u8],
        seek: &mut usize,
        chord: &mut Chord,
    ) -> GpResult<()> {
        chord.name = read_int_byte_size_string(data, seek)?;
        let first_fret = read_int(data, seek)?;
        chord.first_fret = Some(first_fret as u8);
        // A chord without a diagram stops here.
        if first_fret != 0 {
            for _ in 0u8..6u8 {
                chord.strings.push(read_int(data, seek)? as i8);
            }
        }
        Ok(())
    }

    fn read_new_format_chord_v3(
        &self,
        data: &[u8],
        seek: &mut usize,
        chord: &mut Chord,
    ) -> GpResult<()> {
        // Every number is a 4-byte int here (GP4 uses bytes for most): 124
        // bytes with the marker, as Guitar Pro 3 writes them. Reading fewer
        // shifts every note after the chord. Some files hold junk in unused
        // ones: truncated rather than refused, it's only a diagram.
        chord.sharp = Some(read_bool(data, seek)?);
        *seek += 3;
        chord.root = Some(PitchClass::from(
            read_int(data, seek)? as i8,
            None,
            chord.sharp,
        ));
        chord.kind = Some(get_chord_type(read_int(data, seek)? as u8));
        chord.extension = Some(get_chord_extension(read_int(data, seek)? as u8));
        chord.bass = Some(PitchClass::from(
            read_int(data, seek)? as i8,
            None,
            chord.sharp,
        ));
        chord.tonality = Some(get_chord_alteration(read_int(data, seek)? as u8)?);
        chord.add = Some(read_bool(data, seek)?);
        chord.name = read_byte_size_string(data, seek, 22)?;
        chord.fifth = Some(get_chord_alteration(read_int(data, seek)? as u8)?);
        chord.ninth = Some(get_chord_alteration(read_int(data, seek)? as u8)?);
        chord.eleventh = Some(get_chord_alteration(read_int(data, seek)? as u8)?);
        chord.first_fret = Some(read_int(data, seek)? as u8);
        for _ in 0u8..6u8 {
            chord.strings.push(read_int(data, seek)? as i8);
        }
        let barre_count = read_int(data, seek)?.clamp(0, 2) as usize;
        let mut barres = [[0i8; 2]; 3];
        for values in &mut barres {
            for value in values {
                *value = read_int(data, seek)? as i8;
            }
        }
        let [frets, starts, ends] = barres;
        for index in 0..barre_count {
            chord.barres.push(Barre {
                fret: frets[index],
                start: starts[index],
                end: ends[index],
            });
        }
        for _ in 0u8..7u8 {
            chord.omissions.push(read_bool(data, seek)?);
        }
        *seek += 1;
        Ok(())
    }

    fn read_new_format_chord_v4(
        &self,
        data: &[u8],
        seek: &mut usize,
        chord: &mut Chord,
    ) -> GpResult<()> {
        chord.sharp = Some(read_bool(data, seek)?);
        *seek += 3;
        chord.root = Some(PitchClass::from(
            read_byte(data, seek)? as i8,
            None,
            chord.sharp,
        ));
        chord.kind = Some(get_chord_type(read_byte(data, seek)?));
        chord.extension = Some(get_chord_extension(read_byte(data, seek)?));
        let i = read_int(data, seek)?;
        chord.bass = Some(PitchClass::from(i as i8, None, chord.sharp));
        chord.tonality = Some(get_chord_alteration(read_int(data, seek)? as u8)?);
        chord.add = Some(read_bool(data, seek)?);
        chord.name = read_byte_size_string(data, seek, 22)?;
        chord.fifth = Some(get_chord_alteration(read_byte(data, seek)?)?);
        chord.ninth = Some(get_chord_alteration(read_byte(data, seek)?)?);
        chord.eleventh = Some(get_chord_alteration(read_byte(data, seek)?)?);
        chord.first_fret = Some(read_int(data, seek)? as u8);
        for _ in 0u8..7u8 {
            chord.strings.push(read_int(data, seek)? as i8);
        }
        let barre_count = read_byte(data, seek)?.to_usize_gp("chord barre count")?;
        let mut barre_frets: Vec<u8> = Vec::with_capacity(5);
        let mut barre_starts: Vec<u8> = Vec::with_capacity(5);
        let mut barre_ends: Vec<u8> = Vec::with_capacity(5);
        for _ in 0u8..5u8 {
            barre_frets.push(read_byte(data, seek)?);
        }
        for _ in 0u8..5u8 {
            barre_starts.push(read_byte(data, seek)?);
        }
        for _ in 0u8..5u8 {
            barre_ends.push(read_byte(data, seek)?);
        }
        for i in 0..barre_count.min(5) {
            chord.barres.push(Barre {
                fret: barre_frets[i] as i8,
                start: barre_starts[i] as i8,
                end: barre_ends[i] as i8,
            });
        }
        for _ in 0u8..7u8 {
            chord.omissions.push(read_bool(data, seek)?);
        }
        *seek += 1;
        for _ in 0u8..7u8 {
            chord
                .fingerings
                .push(get_fingering(read_signed_byte(data, seek)?));
        }
        chord.show = Some(read_bool(data, seek)?);
        Ok(())
    }

    fn write_chord(&self, data: &mut Vec<u8>, beat: &crate::model::legacy::beat::Beat) {
        if let Some(c) = &beat.effect.chord {
            write_bool(data, c.new_format == Some(true));
            if c.new_format == Some(true) {
                self.write_new_format_chord(data, c);
            } else {
                self.write_old_format_chord(data, c);
            }
        }
    }

    fn write_new_format_chord(&self, data: &mut Vec<u8>, chord: &Chord) {
        // Symmetric with `read_new_format_chord_v3`: 4-byte ints.
        let alteration = |value: &Option<ChordAlteration>| {
            value
                .as_ref()
                .map_or(0, |value| i32::from(from_chord_alteration(value)))
        };
        write_bool(data, chord.sharp == Some(true));
        write_placeholder_default(data, 3);
        write_i32(
            data,
            chord.root.as_ref().map_or(0, |root| i32::from(root.value)),
        );
        write_i32(
            data,
            chord
                .kind
                .as_ref()
                .map_or(0, |kind| i32::from(from_chord_type(kind))),
        );
        write_i32(
            data,
            chord
                .extension
                .as_ref()
                .map_or(0, |extension| i32::from(from_chord_extension(extension))),
        );
        if let Some(b) = &chord.bass {
            write_i32(data, b.value as i32);
        } else {
            write_i32(data, 0);
        }
        if let Some(t) = &chord.tonality {
            write_i32(data, from_chord_alteration(t) as i32);
        } else {
            write_i32(data, 0);
        }
        write_bool(data, chord.add == Some(true));
        write_fixed_byte_size_string(data, &chord.name, 22);
        write_i32(data, alteration(&chord.fifth));
        write_i32(data, alteration(&chord.ninth));
        write_i32(data, alteration(&chord.eleventh));
        let first_fret = chord.first_fret.unwrap_or(0);
        write_i32(data, i32::from(first_fret));
        if first_fret == 0 {
            return;
        }
        for i in 0..6 {
            if i < chord.strings.len() {
                write_i32(data, chord.strings[i] as i32);
            } else {
                write_i32(data, -1);
            }
        }
        let mut barres: Vec<Barre> = Vec::with_capacity(2);
        for i in 0..2usize {
            if i < chord.barres.len() {
                barres.push(chord.barres[i].clone());
            } else {
                break;
            }
        }
        write_i32(data, barres.len() as i32);
        while barres.len() < 2 {
            barres.push(Barre {
                fret: 0,
                start: 0,
                end: 0,
            });
        }
        for b in barres.iter().take(2) {
            write_i32(data, i32::from(b.fret));
        }
        for b in barres.iter().take(2) {
            write_i32(data, i32::from(b.start));
        }
        for b in barres.iter().take(2) {
            write_i32(data, i32::from(b.end));
        }
        for i in 0..7usize {
            if i < chord.omissions.len() {
                write_bool(data, chord.omissions[i]);
            } else {
                write_bool(data, true);
            }
        }
        write_placeholder_default(data, 1);
    }

    fn write_old_format_chord(&self, data: &mut Vec<u8>, chord: &Chord) {
        write_int_byte_size_string(data, &chord.name);
        // A first fret of 0 means "no diagram": nothing follows it.
        let has_diagram = !chord.strings.is_empty();
        let first_fret = match chord.first_fret {
            Some(fret) if fret > 0 => i32::from(fret),
            _ if has_diagram => 1,
            _ => 0,
        };
        write_i32(data, first_fret);
        if first_fret == 0 {
            return;
        }
        for index in 0..6 {
            write_i32(
                data,
                chord.strings.get(index).map_or(-1, |&fret| i32::from(fret)),
            );
        }
    }

    fn write_chord_v4(&self, data: &mut Vec<u8>, beat: &crate::model::legacy::beat::Beat) {
        if let Some(c) = &beat.effect.chord {
            write_signed_byte(data, 1);
            write_bool(data, c.sharp == Some(true));
            write_placeholder_default(data, 3);
            if let Some(r) = &c.root {
                write_byte(data, r.value as u8);
            } else {
                write_byte(data, 0);
            }
            if let Some(t) = &c.kind {
                write_byte(data, from_chord_type(t));
            } else {
                write_byte(data, 0);
            }
            if let Some(e) = &c.extension {
                write_byte(data, from_chord_extension(e));
            } else {
                write_byte(data, 0);
            }
            if let Some(b) = &c.bass {
                write_i32(data, b.value as i32);
            } else {
                write_i32(data, 0);
            }
            if let Some(t) = &c.tonality {
                write_i32(data, from_chord_alteration(t) as i32);
            } else {
                write_i32(data, 0);
            }
            write_bool(data, c.add == Some(true));
            write_fixed_byte_size_string(data, &c.name, 22);
            if let Some(f) = &c.fifth {
                write_byte(data, from_chord_alteration(f));
            } else {
                write_byte(data, 0);
            }
            if let Some(n) = &c.ninth {
                write_byte(data, from_chord_alteration(n));
            } else {
                write_byte(data, 0);
            }
            if let Some(e) = &c.eleventh {
                write_byte(data, from_chord_alteration(e));
            } else {
                write_byte(data, 0);
            }
            if let Some(ff) = c.first_fret {
                write_i32(data, ff as i32);
            } else {
                write_i32(data, 0);
            }
            for i in 0..7 {
                if i < c.strings.len() {
                    write_i32(data, c.strings[i] as i32);
                } else {
                    write_i32(data, -1);
                }
            }
            let barre_count = c.barres.len().min(5);
            write_byte(data, barre_count as u8);
            let mut barres = c.barres.clone();
            while barres.len() < 5 {
                barres.push(Barre {
                    fret: 0,
                    start: 0,
                    end: 0,
                });
            }
            for b in barres.iter().take(5) {
                write_byte(data, b.fret as u8);
            }
            for b in barres.iter().take(5) {
                write_byte(data, b.start as u8);
            }
            for b in barres.iter().take(5) {
                write_byte(data, b.end as u8);
            }
            for i in 0..7usize {
                if i < c.omissions.len() {
                    write_bool(data, c.omissions[i]);
                } else {
                    write_bool(data, true);
                }
            }
            write_placeholder_default(data, 1);
            for i in 0..7 {
                if i < c.fingerings.len() {
                    write_signed_byte(data, from_fingering(&c.fingerings[i]));
                } else {
                    write_signed_byte(data, -2);
                }
            }
            write_bool(data, c.show == Some(true));
        }
    }
}
