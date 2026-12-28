//! Turns a tune's body tokens into bars of items, which are only made into
//! the model's beats at the end: ties, broken rhythm and lyrics all change
//! items already read.

use std::collections::HashMap;

use super::{
    AbcWarning, header,
    lexer::{BarToken, Length, NoteToken, Spanned, Token},
};
use crate::model::optimized::{
    beat::{
        Beat, Duration, Dynamic, GraceNote, LyricAnchor, Slur, SlurKind, StaffText, Tuplet,
        TupletMark, TupletMarkKind, TupletNumberShown,
    },
    global::{LyricLine, LyricLineId, LyricSyllable, MeasureIndex},
    metadata::{ChordSymbol, KeySignature, TimeSignature},
    note::{
        Articulation, Note, NoteValue, Ornament, Pitch, PitchStep, Technique, TechniqueKind,
        TechniqueParams, TieType,
    },
    timeline::{
        Barline, BarlineStyle, DEFAULT_QUARTER, JumpKind, Marker, MarkerKind, MeasureDef,
        NavigationEvent, set_ending,
    },
    track::Clef,
};

/// Ticks of a whole note.
pub(super) const WHOLE: u32 = DEFAULT_QUARTER * 4;
/// The shortest written value: a 128th.
const SHORTEST: u32 = WHOLE / 128;
/// Bars a tune may have: far past any real one, and `Z999999999` stays cheap.
const MAX_BARS: usize = 10_000;
/// Ticks a bar may miss its meter by through tuplet rounding.
const ROUNDING: u32 = 8;

#[derive(Clone)]
struct ItemNote {
    step: PitchStep,
    alter: i8,
    octave: i32,
    tied_from: bool,
    tied_to: bool,
    ornaments: Vec<Ornament>,
    articulations: Vec<Articulation>,
    techniques: Vec<TechniqueKind>,
}

/// A note, chord or rest as written.
#[derive(Default)]
struct Item {
    /// Written length in ticks (before its tuplet).
    ticks: u32,
    notes: Vec<ItemNote>,
    tuplet: Option<Tuplet>,
    tuplet_mark: Vec<TupletMark>,
    grace: Vec<(ItemNote, bool, NoteValue)>,
    chord: Option<ChordSymbol>,
    texts: Vec<StaffText>,
    dynamic: Option<Dynamic>,
    slur_start: bool,
    slur_end: bool,
    fermata: bool,
    lyrics: Vec<LyricAnchor>,
}

#[derive(Default)]
struct Bar {
    items: Vec<Item>,
    time: Option<TimeSignature>,
    key: Option<KeySignature>,
    tempo: Option<f32>,
    clef: Option<Clef>,
    marker: Option<String>,
    jumps: Vec<JumpKind>,
    repeat_open: bool,
    repeat_close: Option<u8>,
    style_left: Option<BarlineStyle>,
    style_right: Option<BarlineStyle>,
    volta: Vec<u8>,
    line: usize,
}

/// What came before the notes it applies to.
#[derive(Default)]
struct Pending {
    grace: Vec<(ItemNote, bool, NoteValue)>,
    chord: Option<ChordSymbol>,
    texts: Vec<StaffText>,
    decorations: Vec<String>,
    slur_start: bool,
}

struct TupletRun {
    tuplet: Tuplet,
    total: u8,
    left: u8,
}

/// The tune read so far.
pub(super) struct Body {
    bars: Vec<Bar>,
    bar: Bar,
    pending: Pending,
    /// The notes of a chord being read, its length (its first note's), and
    /// the notes to tie on from.
    chord_notes: Option<(Vec<ItemNote>, Option<u32>)>,
    grace_run: Option<(Vec<ItemNote>, bool)>,
    tuplet: Option<TupletRun>,
    broken: i8,
    /// Accidentals written in this bar, holding for their step in every
    /// octave (ABC 2.1's default).
    accidentals: HashMap<i32, i8>,
    /// Alterations of the last item's tied notes, by step and octave: a tied
    /// note keeps its pitch over a barline.
    tied: HashMap<(i32, i32), i8>,
    alters: [i8; 7],
    octave: i32,
    time: Option<TimeSignature>,
    unit: u32,
    /// `L:` was given, so a new meter leaves the unit alone.
    unit_given: bool,
    pub(super) chords: Vec<ChordSymbol>,
    pub(super) lyric_lines: Vec<LyricLine>,
    /// Items with notes (bar, item) of the music lines the next `w:` sings.
    sung: Vec<(usize, usize)>,
    sung_done: bool,
    /// The `w:` line's number under the current music lines.
    verse: usize,
    pub(super) warnings: Vec<AbcWarning>,
    line: usize,
    column: usize,
}

impl Body {
    pub(super) fn new(time: Option<TimeSignature>, unit: Option<u32>) -> Self {
        Body {
            bars: Vec::new(),
            bar: Bar::default(),
            pending: Pending::default(),
            chord_notes: None,
            grace_run: None,
            tuplet: None,
            broken: 0,
            accidentals: HashMap::new(),
            tied: HashMap::new(),
            alters: [0; 7],
            octave: 0,
            time,
            unit: unit.unwrap_or_else(|| header::default_unit(time, WHOLE)),
            unit_given: unit.is_some(),
            chords: Vec::new(),
            lyric_lines: Vec::new(),
            sung: Vec::new(),
            sung_done: false,
            verse: 0,
            warnings: Vec::new(),
            line: 0,
            column: 0,
        }
    }

    pub(super) fn warn(&mut self, message: impl Into<String>) {
        self.warnings.push(AbcWarning {
            line: self.line,
            column: self.column,
            message: message.into(),
        });
    }

    pub(super) fn at(&mut self, line: usize, column: usize) {
        self.line = line;
        self.column = column;
    }

    pub(super) fn set_key(&mut self, value: &str) {
        let key = header::key(value);
        for word in &key.unknown {
            self.warn(format!("key: '{word}' not supported"));
        }
        if let Some(signature) = key.signature {
            self.alters = key.alters;
            self.bar.key = Some(signature);
        } else if key.clef.is_none() && key.octave == 0 {
            self.warn(format!("unknown key '{value}'"));
        }
        if key.clef.is_some() {
            self.bar.clef = key.clef;
        }
        self.octave = key.octave;
    }

    /// An information field in the body, on its own line or inline.
    pub(super) fn field(&mut self, letter: char, value: &str) {
        match letter {
            'K' => self.set_key(value),
            'M' => match header::meter(value) {
                Some(time) => {
                    self.time = time;
                    self.bar.time = time;
                    if !self.unit_given {
                        self.unit = header::default_unit(time, WHOLE);
                    }
                }
                None => self.warn(format!("bad meter '{value}'")),
            },
            'L' => match header::unit_length(value, WHOLE) {
                Some(unit) => {
                    self.unit = unit;
                    self.unit_given = true;
                }
                None => self.warn(format!("bad note length '{value}'")),
            },
            'Q' => match header::tempo(value, self.unit, WHOLE) {
                Some(tempo) => self.bar.tempo = tempo.or(self.bar.tempo),
                None => self.warn(format!("bad tempo '{value}'")),
            },
            'P' => self.bar.marker = Some(value.to_string()),
            'w' => self.sing(value),
            // Remarks and descriptions.
            'I' | 'N' | 'R' | 'r' | 'T' | 's' => {}
            _ => self.warn(format!("field '{letter}:' not supported")),
        }
    }

    /// The tokens of one music line.
    pub(super) fn music(&mut self, line: usize, tokens: Vec<Spanned>) {
        if self.sung_done {
            self.sung.clear();
            self.sung_done = false;
        }
        self.verse = 0;
        for Spanned { token, column } in tokens {
            self.at(line, column);
            match token {
                Token::Note(note) => self.note(note),
                Token::Rest(length) => {
                    let ticks = self.ticks(length);
                    self.push(Vec::new(), ticks);
                }
                Token::MultiRest(count) => self.multi_rest(count),
                Token::ChordStart => {
                    if self.chord_notes.is_some() {
                        self.warn("'[' inside a chord");
                    }
                    self.chord_notes = Some((Vec::new(), None));
                }
                Token::ChordEnd(length) => self.end_chord(length),
                Token::GraceStart { slash } => self.grace_run = Some((Vec::new(), slash)),
                Token::GraceEnd => self.end_grace(),
                Token::Broken(count) => self.broken_rhythm(count),
                Token::Tie => self.tie(),
                Token::SlurStart => self.pending.slur_start = true,
                Token::SlurEnd => match self.last_item() {
                    Some(item) => item.slur_end = true,
                    None => self.warn("')' without a note"),
                },
                Token::Tuplet { p, q, r } => self.start_tuplet(p, q, r),
                Token::Decoration(name) => self.decoration(&name),
                Token::Quoted(text) => self.quoted(&text),
                Token::Bar(bar) => self.barline(bar),
                Token::Volta(passes) => {
                    self.end_bar();
                    self.bar.volta = passes;
                }
                Token::Field(letter, value) => self.field(letter, &value),
                Token::Overlay => {
                    self.warn("voice overlay '&' not supported: rest of the line skipped");
                    break;
                }
                Token::Invalid(message) => self.warn(message),
            }
        }
        // A chord or grace group doesn't span lines.
        if self.chord_notes.take().is_some() {
            self.warn("unclosed chord");
        }
        if self.grace_run.take().is_some() {
            self.warn("unclosed grace notes");
        }
    }

    fn ticks(&mut self, length: Length) -> u32 {
        let ticks = (u64::from(self.unit) * u64::from(length.num))
            .checked_div(u64::from(length.den))
            .unwrap_or(0);
        if !(u64::from(SHORTEST)..=u64::from(WHOLE) * 8).contains(&ticks) {
            self.warn("note length out of range");
            return self.unit;
        }
        ticks as u32
    }

    /// The written note's pitch, under the key and the bar's accidentals.
    fn pitch(&mut self, note: &NoteToken) -> ItemNote {
        let step = note.step.index();
        let octave = (note.octave + self.octave).clamp(0, 9);
        let alter = match note.alter {
            Some(alter) => {
                self.accidentals.insert(step, alter);
                alter
            }
            None => self
                .tied
                .get(&(step, octave))
                .or_else(|| self.accidentals.get(&step))
                .copied()
                .unwrap_or(self.alters[step as usize]),
        };
        ItemNote {
            step: note.step,
            alter,
            octave,
            tied_from: false,
            tied_to: false,
            ornaments: Vec::new(),
            articulations: Vec::new(),
            techniques: Vec::new(),
        }
    }

    fn note(&mut self, note: NoteToken) {
        let pitched = self.pitch(&note);
        if let Some((notes, _)) = &mut self.grace_run {
            notes.push(pitched);
            return;
        }
        let ticks = self.ticks(note.length);
        match &mut self.chord_notes {
            Some((notes, first)) => {
                first.get_or_insert(ticks);
                notes.push(pitched);
            }
            None => self.push(vec![pitched], ticks),
        }
    }

    fn end_chord(&mut self, length: Length) {
        let Some((notes, ticks)) = self.chord_notes.take() else {
            self.warn("']' without a chord");
            return;
        };
        let Some(ticks) = ticks else {
            self.warn("empty chord");
            return;
        };
        let ticks = (u64::from(ticks) * u64::from(length.num))
            .checked_div(u64::from(length.den))
            .and_then(|ticks| u32::try_from(ticks).ok())
            .filter(|ticks| (SHORTEST..=WHOLE * 8).contains(ticks));
        match ticks {
            Some(ticks) => self.push(notes, ticks),
            None => self.warn("chord length out of range"),
        }
    }

    fn end_grace(&mut self) {
        let Some((notes, slash)) = self.grace_run.take() else {
            self.warn("'}' without grace notes");
            return;
        };
        let value = if notes.len() > 1 {
            NoteValue::Sixteenth
        } else {
            NoteValue::Eighth
        };
        self.pending
            .grace
            .extend(notes.into_iter().map(|note| (note, slash, value)));
    }

    /// The last item read, in this bar or the one before.
    fn last_item(&mut self) -> Option<&mut Item> {
        if self.bar.items.is_empty() {
            self.bars.last_mut()?.items.last_mut()
        } else {
            self.bar.items.last_mut()
        }
    }

    fn tie(&mut self) {
        // Inside a chord: that note only.
        if let Some((notes, _)) = &mut self.chord_notes {
            if let Some(note) = notes.last_mut() {
                note.tied_to = true;
            }
            return;
        }
        match self.last_item().filter(|item| !item.notes.is_empty()) {
            Some(item) => {
                for note in &mut item.notes {
                    note.tied_to = true;
                }
                let tied: Vec<((i32, i32), i8)> = item
                    .notes
                    .iter()
                    .map(|note| ((note.step.index(), note.octave), note.alter))
                    .collect();
                self.tied.extend(tied);
            }
            None => self.warn("tie without a note"),
        }
    }

    fn broken_rhythm(&mut self, count: i8) {
        // `a>b`: `a` takes what `b` loses.
        let Some(ticks) = self.last_item().map(|item| item.ticks) else {
            self.warn("broken rhythm without a note before");
            return;
        };
        let ticks = self.dotted_by(ticks, count);
        if let Some(item) = self.last_item() {
            item.ticks = ticks;
        }
        self.broken = count;
    }

    /// `ticks` lengthened (`count` > 0) or shortened by broken rhythm, kept
    /// as they are when that leaves the range of note lengths.
    fn dotted_by(&mut self, ticks: u32, count: i8) -> u32 {
        let shift = u32::from(count.unsigned_abs());
        let found = match count.signum() {
            1 => ticks.saturating_mul(2) - (ticks >> shift),
            -1 => ticks >> shift,
            _ => ticks,
        };
        if (SHORTEST..=WHOLE * 8).contains(&found) {
            found
        } else {
            self.warn("broken rhythm out of range");
            ticks
        }
    }

    fn start_tuplet(&mut self, p: u8, q: Option<u8>, r: Option<u8>) {
        let compound = self
            .time
            .is_some_and(|time| matches!(time.numerator, 6 | 9 | 12));
        let q = q.unwrap_or(match p {
            2 | 4 | 8 => 3,
            3 | 6 => 2,
            _ if compound => 3,
            _ => 2,
        });
        let total = r.unwrap_or(p);
        self.tuplet = Some(TupletRun {
            tuplet: Tuplet {
                actual: p,
                normal: q,
            },
            total,
            left: total,
        });
    }

    /// Adds a note, chord or rest, with what was waiting for it.
    fn push(&mut self, mut notes: Vec<ItemNote>, mut ticks: u32) {
        // The note after takes the opposite of the one before.
        let broken = std::mem::take(&mut self.broken);
        ticks = self.dotted_by(ticks, -broken);

        // Tie on from the item before.
        if let Some(previous) = self.last_item() {
            let mut unmatched = false;
            for held in previous.notes.iter_mut().filter(|held| held.tied_to) {
                let next = notes.iter_mut().find(|note| {
                    (note.step, note.octave, note.alter) == (held.step, held.octave, held.alter)
                });
                match next {
                    Some(next) => next.tied_from = true,
                    None => {
                        held.tied_to = false;
                        unmatched = true;
                    }
                }
            }
            if unmatched {
                self.warn("tie to a different note");
            }
        }
        self.tied.clear();

        let mut item = Item {
            ticks,
            chord: self.pending.chord.take(),
            texts: std::mem::take(&mut self.pending.texts),
            grace: std::mem::take(&mut self.pending.grace),
            slur_start: std::mem::take(&mut self.pending.slur_start),
            ..Item::default()
        };
        for name in std::mem::take(&mut self.pending.decorations) {
            decorate(&name, &mut item, &mut notes);
        }
        if let Some(run) = &mut self.tuplet {
            item.tuplet = Some(run.tuplet);
            let mark = |kind| TupletMark {
                level: 1,
                kind,
                actual: run.tuplet.actual,
                normal: run.tuplet.normal,
                bracket: None,
                number: TupletNumberShown::Actual,
            };
            if run.left == run.total {
                item.tuplet_mark.push(mark(TupletMarkKind::Start));
            }
            run.left -= 1;
            if run.left == 0 {
                item.tuplet_mark.push(mark(TupletMarkKind::Stop));
                self.tuplet = None;
            }
        }
        let sung = !notes.is_empty();
        item.notes = notes;
        if sung {
            self.sung.push((self.bars.len(), self.bar.items.len()));
        }
        if self.bar.items.is_empty() {
            self.bar.line = self.line;
        }
        self.bar.items.push(item);
    }

    fn multi_rest(&mut self, count: u32) {
        let Some(time) = self.time else {
            self.warn("'Z' without a meter");
            return;
        };
        let ticks = time
            .measure_ticks(u64::from(DEFAULT_QUARTER))
            .and_then(|ticks| u32::try_from(ticks).ok())
            .unwrap_or(WHOLE);
        let count = count as usize;
        if count > MAX_BARS.saturating_sub(self.bars.len()) {
            self.warn("multi-bar rest too long");
            return;
        }
        for index in 0..count {
            if index > 0 {
                self.end_bar();
            }
            self.push(Vec::new(), ticks);
        }
    }

    fn decoration(&mut self, name: &str) {
        let jump = match name {
            "segno" => Some(JumpKind::Segno),
            "coda" => Some(JumpKind::Coda),
            "fine" => Some(JumpKind::Fine),
            "D.C." | "dacapo" => Some(JumpKind::DaCapo),
            "D.S." => Some(JumpKind::DalSegno),
            "D.C.alcoda" => Some(JumpKind::DaCapoAlCoda),
            "D.C.alfine" => Some(JumpKind::DaCapoAlFine),
            "D.S.alcoda" => Some(JumpKind::DalSegnoAlCoda),
            "D.S.alfine" => Some(JumpKind::DalSegnoAlFine),
            _ => None,
        };
        if let Some(jump) = jump {
            self.bar.jumps.push(jump);
        } else if decorate(name, &mut Item::default(), &mut []) {
            self.pending.decorations.push(name.to_string());
        } else {
            self.warn(format!("decoration '{name}' not supported"));
        }
    }

    fn quoted(&mut self, text: &str) {
        if let Some(rest) = text.strip_prefix(['^', '_', '<', '>', '@']) {
            self.pending.texts.push(StaffText {
                text: rest.to_string(),
                below: text.starts_with('_'),
            });
        } else if let Some(chord) = chord_symbol(text) {
            // The score's list holds its own copy (`ChordSymbol` isn't `Clone`).
            self.chords.extend(chord_symbol(text));
            self.pending.chord = Some(chord);
        } else {
            self.pending.texts.push(StaffText {
                text: text.to_string(),
                below: false,
            });
        }
    }

    fn barline(&mut self, token: BarToken) {
        let ends = token.close.is_some() || token.style.is_some();
        if ends {
            // On the bar being ended, or the last one when the line starts
            // with the barline.
            let bar = if self.bar.items.is_empty() {
                self.bars.last_mut()
            } else {
                Some(&mut self.bar)
            };
            if let Some(bar) = bar {
                bar.repeat_close = token.close.or(bar.repeat_close);
                bar.style_right = token.style.or(bar.style_right);
            }
        }
        self.drop_empty_tuplet();
        self.end_bar();
        self.bar.repeat_open |= token.open;
        if token.style == Some(BarlineStyle::HeavyLight) {
            self.bar.style_left = token.style;
        }
    }

    /// A tuplet no note followed before the bar ended.
    fn drop_empty_tuplet(&mut self) {
        if self
            .tuplet
            .as_ref()
            .is_some_and(|run| run.left == run.total)
        {
            self.warn("tuplet without notes");
            self.tuplet = None;
        }
    }

    fn end_bar(&mut self) {
        self.accidentals.clear();
        if self.bar.items.is_empty() {
            return;
        }
        if self.bars.len() < MAX_BARS {
            self.bars.push(std::mem::take(&mut self.bar));
        } else {
            self.warn("too many bars");
            self.bar = Bar::default();
        }
    }

    /// A `w:` line: syllables for the notes of the music lines before it.
    fn sing(&mut self, text: &str) {
        let verse = self.verse;
        self.verse += 1;
        self.sung_done = true;
        let Ok(line_id) = u8::try_from(verse) else {
            self.warn("too many verses");
            return;
        };
        while self.lyric_lines.len() <= verse {
            let number = u8::try_from(self.lyric_lines.len()).ok();
            self.lyric_lines.push(LyricLine {
                label: None,
                language: None,
                syllables: Vec::new(),
                number,
                raw_text: None,
                start: None,
            });
        }
        let mut at = 0;
        let mut syllable = String::new();
        let mut chars = text.chars().peekable();
        while let Some(next) = chars.next() {
            match next {
                '\\' if chars.peek() == Some(&'-') => {
                    chars.next();
                    syllable.push('-');
                }
                '~' => syllable.push(' '),
                ' ' | '\t' => self.syllable(line_id, &mut at, &mut syllable, false),
                '-' if !syllable.is_empty() => {
                    self.syllable(line_id, &mut at, &mut syllable, true);
                }
                // A further hyphen holds the syllable one more note.
                '-' | '*' => {
                    self.syllable(line_id, &mut at, &mut syllable, false);
                    at += 1;
                }
                '_' => {
                    self.syllable(line_id, &mut at, &mut syllable, false);
                    if let Some(last) = self.lyric_lines[verse].syllables.last_mut() {
                        last.extend = true;
                    }
                    at += 1;
                }
                // On to the next bar's first note.
                '|' => {
                    self.syllable(line_id, &mut at, &mut syllable, false);
                    let bar = at
                        .checked_sub(1)
                        .and_then(|i| self.sung.get(i))
                        .map(|s| s.0);
                    while self.sung.get(at).is_some_and(|s| Some(s.0) == bar) {
                        at += 1;
                    }
                }
                _ => syllable.push(next),
            }
        }
        self.syllable(line_id, &mut at, &mut syllable, false);
        if at > self.sung.len() {
            self.warn("more syllables than notes");
        }
    }

    /// Puts `text` (if any) on the `at`th sung item.
    fn syllable(&mut self, line: u8, at: &mut usize, text: &mut String, hyphen: bool) {
        if text.is_empty() {
            return;
        }
        let text = std::mem::take(text);
        let target = self.sung.get(*at).copied();
        *at += 1;
        let Some((bar, item)) = target else {
            return;
        };
        let syllables = &mut self.lyric_lines[usize::from(line)].syllables;
        let Ok(syllable_index) = u16::try_from(syllables.len()) else {
            return;
        };
        let bar = if bar < self.bars.len() {
            &mut self.bars[bar]
        } else {
            &mut self.bar
        };
        if let Some(item) = bar.items.get_mut(item) {
            syllables.push(LyricSyllable {
                text,
                hyphen,
                ..LyricSyllable::default()
            });
            item.lyrics.push(LyricAnchor {
                lyric_line_id: LyricLineId(line),
                syllable_index,
            });
        }
    }

    /// The global timeline and, per bar, its beats and clef change.
    pub(super) fn finish(
        mut self,
        tempo: f32,
        time: Option<TimeSignature>,
        key: KeySignature,
    ) -> Finished {
        if self.tuplet.take().is_some() {
            self.warn("unfinished tuplet");
        }
        self.end_bar();
        let bars = std::mem::take(&mut self.bars);
        let mut timeline = Vec::with_capacity(bars.len());
        let mut content = Vec::with_capacity(bars.len());
        let mut time_now = time;
        let mut key_now = key;
        let mut tempo_now = tempo;
        let mut slurs = Slurs::default();
        let count = bars.len();
        let edges: Vec<bool> = (0..count)
            .map(|index| {
                let bar = &bars[index];
                let next = bars.get(index + 1);
                let before = index.checked_sub(1).map(|i| &bars[i]);
                index == 0
                    || index + 1 == count
                    || bar.repeat_open
                    || bar.repeat_close.is_some()
                    || bar.style_right.is_some()
                    || next.is_some_and(|next| next.repeat_open || !next.volta.is_empty())
                    || !bar.volta.is_empty()
                    || before.is_some_and(|b| b.repeat_close.is_some() || b.style_right.is_some())
            })
            .collect();
        let voltas = endings(&bars);

        for (position, (bar, edge)) in bars.into_iter().zip(edges).enumerate() {
            let index = MeasureIndex(position as u16);
            let first = position == 0;
            let new_time = bar.time.filter(|&new| Some(new) != time_now);
            time_now = bar.time.or(time_now);
            let new_key = bar.key.filter(|&new| new != key_now);
            key_now = bar.key.unwrap_or(key_now);
            let new_tempo = bar.tempo.filter(|&new| new != tempo_now);
            tempo_now = bar.tempo.unwrap_or(tempo_now);

            let beats: Vec<Beat> = beats(bar.items, &mut slurs);
            let length = beats.last().map_or(0, |beat| {
                beat.tick_offset + beat.duration.ticks(DEFAULT_QUARTER)
            });
            let nominal = time_now
                .and_then(|time| time.measure_ticks(u64::from(DEFAULT_QUARTER)))
                .and_then(|ticks| u32::try_from(ticks).ok());
            // A short bar is meant at the tune's ends and at repeats and
            // double bars (pickups, and the bars completing them).
            let duration_ticks = match nominal {
                Some(nominal) if length.abs_diff(nominal) <= ROUNDING => nominal,
                Some(nominal) if length < nominal && !edge => {
                    self.at(bar.line, 1);
                    self.warn(format!("bar {} is shorter than the meter", position + 1));
                    nominal
                }
                Some(nominal) if length > nominal => {
                    self.at(bar.line, 1);
                    self.warn(format!("bar {} is longer than the meter", position + 1));
                    length
                }
                _ => length,
            };

            let mut navigation = Vec::new();
            let mut jump = |kind, repeat_count| {
                navigation.push(NavigationEvent {
                    measure_index: index,
                    kind,
                    repeat_count,
                });
            };
            if bar.repeat_open {
                jump(JumpKind::RepeatOpen, None);
            }
            if let Some(passes) = bar.repeat_close {
                jump(JumpKind::RepeatClose, Some(passes));
            }
            for kind in bar.jumps {
                jump(kind, None);
            }
            let barline = |style: Option<BarlineStyle>| {
                style.map(|style| Barline {
                    style,
                    ending: None,
                })
            };
            timeline.push(MeasureDef {
                index,
                tempo: if first { Some(tempo_now) } else { new_tempo },
                time_signature: if first { time_now } else { new_time },
                key_signature: if first { Some(key_now) } else { new_key },
                marker: bar.marker.map(|label| Marker {
                    label,
                    kind: MarkerKind::Custom,
                    gp_color: None,
                }),
                navigation,
                tick_resolution: DEFAULT_QUARTER as u16,
                duration_ticks,
                barline_left: barline(bar.style_left),
                barline_right: barline(bar.style_right),
                gp_beams: None,
                gp_fermatas: Vec::new(),
                gp_free_time: false,
            });
            content.push((beats, bar.clef.filter(|_| !first)));
        }
        for (first, last, numbers, closed) in voltas {
            set_ending(&mut timeline, first, last, &numbers, None, closed);
        }
        Finished {
            timeline,
            content,
            chords: self.chords,
            lyric_lines: self.lyric_lines,
            warnings: self.warnings,
        }
    }
}

pub(super) struct Finished {
    pub(super) timeline: Vec<MeasureDef>,
    pub(super) content: Vec<(Vec<Beat>, Option<Clef>)>,
    pub(super) chords: Vec<ChordSymbol>,
    pub(super) lyric_lines: Vec<LyricLine>,
    pub(super) warnings: Vec<AbcWarning>,
}

/// The volta brackets as (first, last, passes, closed): each runs to the next
/// repeat end or double bar, or covers its first bar when none comes before
/// the next volta.
fn endings(bars: &[Bar]) -> Vec<(usize, usize, Vec<u8>, bool)> {
    let mut found = Vec::new();
    for (first, bar) in bars.iter().enumerate() {
        if bar.volta.is_empty() {
            continue;
        }
        let last = bars
            .iter()
            .enumerate()
            .skip(first)
            .take_while(|(index, bar)| *index == first || bar.volta.is_empty())
            .find(|(_, bar)| bar.repeat_close.is_some() || bar.style_right.is_some())
            .map_or(first, |(index, _)| index);
        let closed = bars[last].repeat_close.is_some();
        found.push((first, last, bar.volta.clone(), closed));
    }
    found
}

/// The model's one slur a beat: nested ones are merged into the outer.
#[derive(Default)]
struct Slurs {
    open: Option<u8>,
    depth: u32,
    next: u8,
}

impl Slurs {
    fn mark(&mut self, start: bool, end: bool) -> Option<Slur> {
        let mut ended = None;
        let mut started = None;
        if start {
            self.depth += 1;
        }
        if end && self.depth > 0 {
            self.depth -= 1;
            if self.depth == 0 || (start && self.depth == 1) {
                ended = self.open.take();
            }
            if start && ended.is_some() {
                self.depth = 1;
            }
        }
        if start && self.open.is_none() && self.depth > 0 {
            let id = ended.unwrap_or_else(|| {
                self.next = self.next.wrapping_add(1);
                self.next
            });
            self.open = Some(id);
            started = Some(id);
        }
        let (slur_id, kind) = match (started, ended) {
            (Some(id), Some(_)) => (id, SlurKind::EndStart),
            (Some(id), None) => (id, SlurKind::Start),
            (None, Some(id)) => (id, SlurKind::End),
            (None, None) => return None,
        };
        Some(Slur { slur_id, kind })
    }
}

/// The written values making up `ticks`, longest first: one for a plain or
/// dotted length, more (tied) for one like five eighths.
fn values(mut ticks: u32) -> Vec<(NoteValue, u8)> {
    const VALUES: [NoteValue; 8] = [
        NoteValue::Whole,
        NoteValue::Half,
        NoteValue::Quarter,
        NoteValue::Eighth,
        NoteValue::Sixteenth,
        NoteValue::ThirtySecond,
        NoteValue::SixtyFourth,
        NoteValue::HundredTwentyEighth,
    ];
    let mut found = Vec::new();
    while ticks >= SHORTEST {
        let best = VALUES
            .into_iter()
            .flat_map(|value| (0..=2u8).map(move |dots| (value, dots)))
            .map(|(value, dots)| {
                let base = value.ticks(DEFAULT_QUARTER);
                (Duration::dotted_ticks(base, dots), value, dots)
            })
            // A dot must be a whole value of its own.
            .filter(|&(length, value, dots)| {
                length <= ticks && value.ticks(DEFAULT_QUARTER) >> dots >= SHORTEST
            })
            .max_by_key(|&(length, _, dots)| (length, std::cmp::Reverse(dots)));
        let Some((length, value, dots)) = best else {
            break;
        };
        found.push((value, dots));
        ticks -= length;
    }
    found
}

fn model_note(note: &ItemNote, tied_from: bool, tied_to: bool) -> Note {
    Note {
        pitch: Some(Pitch {
            step: note.step,
            alter: note.alter,
            octave: note.octave as u8,
        }),
        string: None,
        fret: None,
        tie: TieType::from_ends(tied_from, tied_to),
        techniques: note
            .techniques
            .iter()
            .map(|&kind| Technique {
                kind,
                params: TechniqueParams::None,
            })
            .collect(),
        ornaments: note.ornaments.clone(),
        articulations: note.articulations.clone(),
        left_finger: None,
        right_finger: None,
        fingerings: Vec::new(),
        notehead: None,
        stem: None,
        accidental: None,
        arpeggiate: None,
        display_pitch: None,
        gp_harmonic: None,
        gp_grace: None,
        gp_bend: None,
        gp_trill: None,
        gp_ghost: false,
        gp_duration_percent: 1.0,
        gp_swap_accidentals: false,
        gp_velocity: None,
        gp_note_type_raw: None,
        gp_is_rest: false,
        gp_note_duration: None,
        gp_note_tuplet: None,
        gp_ornament: None,
    }
}

fn beats(items: Vec<Item>, slurs: &mut Slurs) -> Vec<Beat> {
    let mut beats = Vec::with_capacity(items.len());
    let mut offset = 0;
    for mut item in items {
        let pieces = values(item.ticks);
        let last = pieces.len().saturating_sub(1);
        for (piece, (base, dots)) in pieces.into_iter().enumerate() {
            let duration = Duration {
                base,
                dots,
                tuplet: item.tuplet,
            };
            let rest = item.notes.is_empty();
            let notes = item
                .notes
                .iter()
                .map(|note| {
                    model_note(
                        note,
                        piece > 0 || note.tied_from,
                        piece < last || note.tied_to,
                    )
                })
                .collect();
            let grace_notes = std::mem::take(&mut item.grace)
                .into_iter()
                .map(|(note, slash, value)| GraceNote {
                    note: model_note(&note, false, false),
                    slash,
                    steal_time: None,
                    duration: Some(Duration {
                        base: value,
                        dots: 0,
                        tuplet: None,
                    }),
                    with_previous: false,
                    after: false,
                })
                .collect();
            beats.push(Beat {
                tick_offset: offset,
                duration,
                notes,
                events: Vec::new(),
                dynamic: item.dynamic.take(),
                slur: slurs.mark(
                    piece == 0 && item.slur_start,
                    piece == last && item.slur_end,
                ),
                lyrics: std::mem::take(&mut item.lyrics),
                beam_group: None,
                tuplet: item.tuplet,
                beams: Vec::new(),
                grace_notes,
                cue: false,
                chord: item.chord.take(),
                fermata: rest && item.fermata,
                gp_empty: false,
                gp_rest: rest,
                gp_vibrato: false,
                gp_fade_in: false,
                gp_stroke: None,
                gp_pick_stroke: None,
                gp_beat_flags2: None,
                gp_break_secondary: None,
                gp_slap_effect: None,
                gp_rasgueado: false,
                gp_text: String::new(),
                gp_mix_table: None,
                gp_tremolo_bar: None,
                gp_chord: None,
                staff_texts: std::mem::take(&mut item.texts),
                tuplet_marks: item
                    .tuplet_mark
                    .iter()
                    .copied()
                    .filter(|mark| match mark.kind {
                        TupletMarkKind::Start => piece == 0,
                        TupletMarkKind::Stop => piece == last,
                    })
                    .collect(),
            });
            offset += duration.ticks(DEFAULT_QUARTER);
        }
    }
    beats
}

/// Applies a decoration to the item and its notes; `false` for an unknown one.
fn decorate(name: &str, item: &mut Item, notes: &mut [ItemNote]) -> bool {
    let dynamic = Dynamic::from_name(name);
    if !matches!(dynamic, Dynamic::Other(_)) {
        item.dynamic = Some(dynamic);
        return true;
    }
    let mut ornament = None;
    let mut articulation = None;
    let mut technique = None;
    match name {
        // The Irish roll has no mark of its own.
        "roll" | "turn" => ornament = Some(Ornament::Turn),
        "trill" => ornament = Some(Ornament::Trill),
        "lowermordent" | "mordent" => ornament = Some(Ornament::Mordent),
        "uppermordent" | "pralltriller" => {
            ornament = Some(Ornament::InvertedMordent { long: false });
        }
        "invertedturn" => ornament = Some(Ornament::InvertedTurn),
        "staccato" => articulation = Some(Articulation::Staccato),
        "accent" | ">" | "emphasis" => articulation = Some(Articulation::Accent),
        "tenuto" => articulation = Some(Articulation::Tenuto),
        "breath" => articulation = Some(Articulation::BreathMark),
        "fermata" => {
            articulation = Some(Articulation::Fermata);
            item.fermata = true;
        }
        "upbow" => technique = Some(TechniqueKind::UpBow),
        "downbow" => technique = Some(TechniqueKind::DownBow),
        _ => return false,
    }
    for note in notes {
        note.ornaments.extend(ornament.clone());
        note.articulations.extend(articulation.clone());
        note.techniques.extend(technique);
    }
    true
}

/// `Am`, `G7`, `Bb/D`; `None` for other text.
fn chord_symbol(text: &str) -> Option<ChordSymbol> {
    fn root(text: &str) -> Option<(Pitch, &str)> {
        let mut chars = text.chars();
        let letter = chars.next()?;
        let step = *PitchStep::ALL.get("CDEFGAB".find(letter)?)?;
        let rest = chars.as_str();
        let (alter, rest) = if let Some(rest) = rest.strip_prefix(['#', '♯']) {
            (1, rest)
        } else if let Some(rest) = rest.strip_prefix(['b', '♭']) {
            (-1, rest)
        } else {
            (0, rest)
        };
        let pitch = Pitch {
            step,
            alter,
            octave: 4,
        };
        Some((pitch, rest))
    }
    let (pitch, rest) = root(text.trim())?;
    let (kind, bass) = match rest.rsplit_once('/') {
        Some((kind, bass)) => match root(bass) {
            Some((bass, "")) => (kind, Some(bass)),
            _ => (rest, None),
        },
        None => (rest, None),
    };
    // Words starting with a note letter ("Coda", "Fine") aren't chords.
    let known = [
        "", "m", "min", "maj", "dim", "aug", "sus", "add", "+", "°", "ø", "-", "(",
    ];
    let suffix = kind.trim_start_matches(|c: char| !c.is_ascii_alphabetic());
    let prefix_known = kind.is_empty()
        || kind.starts_with(|c: char| c.is_ascii_digit())
        || known[1..].iter().any(|k| kind.starts_with(k));
    if !prefix_known || suffix.len() > 10 || kind.contains(' ') {
        return None;
    }
    Some(ChordSymbol {
        root: Some(pitch),
        kind: kind.to_string(),
        bass,
        inversion: None,
        degrees: Vec::new(),
        frame: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_split_into_written_values() {
        assert_eq!(values(1440), [(NoteValue::Quarter, 1)]);
        assert_eq!(values(1680), [(NoteValue::Quarter, 2)]);
        assert_eq!(values(2400), [(NoteValue::Half, 0), (NoteValue::Eighth, 0)]);
        assert_eq!(values(30), [(NoteValue::HundredTwentyEighth, 0)]);
    }

    #[test]
    fn chords_and_other_text() {
        let name = |text| chord_symbol(text).map(|chord| chord.name());
        for (text, expected) in [
            ("Am", "Am"),
            ("G7", "G7"),
            ("Bb/D", "B♭/D"),
            ("F#dim", "F♯dim"),
            ("Csus4", "Csus4"),
        ] {
            assert_eq!(name(text).as_deref(), Some(expected));
        }
        assert_eq!(name("Coda"), None);
        assert_eq!(name("Fine"), None);
        assert_eq!(name("slowly"), None);
    }

    #[test]
    fn slurs_nest_into_one() {
        let mut slurs = Slurs::default();
        let kind = |slur: Option<Slur>| slur.map(|slur| slur.kind);
        assert_eq!(kind(slurs.mark(true, false)), Some(SlurKind::Start));
        assert_eq!(kind(slurs.mark(true, false)), None);
        assert_eq!(kind(slurs.mark(false, true)), None);
        assert_eq!(kind(slurs.mark(true, true)), Some(SlurKind::EndStart));
        assert_eq!(kind(slurs.mark(false, true)), Some(SlurKind::End));
        assert_eq!(kind(slurs.mark(false, true)), None);
    }
}
