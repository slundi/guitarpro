//! Tokens of one line of ABC music, each with the column it starts at.

use crate::model::optimized::{note::PitchStep, timeline::BarlineStyle};

/// A length multiplier of the default note length, as written (`3/2`, `//`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Length {
    pub(super) num: u32,
    pub(super) den: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct NoteToken {
    /// `None` = no accidental written: the key's or the bar's applies.
    pub(super) alter: Option<i8>,
    pub(super) step: PitchStep,
    /// Scientific octave: `C` is 4, `c` is 5.
    pub(super) octave: i32,
    pub(super) length: Length,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct BarToken {
    /// Passes of a repeat ending here (`:|` = 2); `None` = none ends.
    pub(super) close: Option<u8>,
    /// A repeat starts here.
    pub(super) open: bool,
    /// A double, final or dotted line.
    pub(super) style: Option<BarlineStyle>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Note(NoteToken),
    Rest(Length),
    /// `Z`: whole bars of rest.
    MultiRest(u32),
    ChordStart,
    ChordEnd(Length),
    GraceStart {
        slash: bool,
    },
    GraceEnd,
    /// Broken rhythm: `>` = 1, `>>` = 2, `<` = -1.
    Broken(i8),
    Tie,
    SlurStart,
    SlurEnd,
    /// `(p:q:r`; `q` and `r` as written.
    Tuplet {
        p: u8,
        q: Option<u8>,
        r: Option<u8>,
    },
    /// A decoration's name (`trill`, `f`), shorthands expanded.
    Decoration(String),
    /// The text between double quotes: a chord symbol or an annotation.
    Quoted(String),
    Bar(BarToken),
    /// Volta numbers (`[1`, the `2` of `:|2`).
    Volta(Vec<u8>),
    /// An inline field, `[K:D]`.
    Field(char, String),
    /// `&`: a voice overlay.
    Overlay,
    /// Something not understood, to warn about.
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Spanned {
    pub(super) token: Token,
    /// 1-based, in characters.
    pub(super) column: usize,
}

struct Cursor {
    chars: Vec<char>,
    at: usize,
}

impl Cursor {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn peek_at(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let next = self.peek();
        if next.is_some() {
            self.at += 1;
        }
        next
    }

    fn eat(&mut self, wanted: char) -> bool {
        let found = self.peek() == Some(wanted);
        if found {
            self.at += 1;
        }
        found
    }

    fn count(&mut self, wanted: char) -> u32 {
        let mut found = 0;
        while self.eat(wanted) {
            found += 1;
        }
        found
    }

    fn number(&mut self) -> Option<u32> {
        let mut value: Option<u32> = None;
        while let Some(digit) = self.peek().and_then(|c| c.to_digit(10)) {
            self.at += 1;
            value = Some(value.unwrap_or(0).saturating_mul(10).saturating_add(digit));
        }
        value
    }

    /// The text up to `end`, consuming it; `None` (nothing consumed) when
    /// the line has no `end`.
    fn until(&mut self, end: char) -> Option<String> {
        let length = self.chars.get(self.at..)?.iter().position(|&c| c == end)?;
        let text = self.chars[self.at..self.at + length].iter().collect();
        self.at += length + 1;
        Some(text)
    }

    fn rest_of_line(&mut self) -> String {
        let text = self
            .chars
            .get(self.at..)
            .unwrap_or_default()
            .iter()
            .collect();
        self.at = self.chars.len();
        text
    }

    fn length(&mut self) -> Length {
        let num = self.number().unwrap_or(1);
        let mut den: u32 = 1;
        while self.eat('/') {
            den = den.saturating_mul(self.number().unwrap_or(2));
        }
        Length { num, den }
    }

    /// `1`, `1,3`, `1-3`: the passes of a volta.
    fn volta(&mut self) -> Vec<u8> {
        let mut passes = Vec::new();
        while let Some(first) = self.number() {
            let mut last = first;
            if self.peek() == Some('-') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
                self.at += 1;
                last = self.number().unwrap_or(first);
            }
            // Passes past a GP file's eight make no sense.
            passes.extend(
                (first..=last.min(first.saturating_add(8)))
                    .filter_map(|pass| u8::try_from(pass).ok()),
            );
            if !(self.peek() == Some(',') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit())) {
                break;
            }
            self.at += 1;
        }
        passes
    }
}

pub(super) fn lex(line: &str) -> Vec<Spanned> {
    let mut cursor = Cursor {
        chars: line.chars().collect(),
        at: 0,
    };
    let mut tokens = Vec::new();
    while let Some(next) = cursor.peek() {
        let column = cursor.at + 1;
        if next == '%' {
            break;
        }
        if let Some(token) = next_token(&mut cursor, next) {
            tokens.push(Spanned { token, column });
        }
    }
    tokens
}

/// The token starting with `next`; `None` for what only separates (spaces,
/// line continuations).
fn next_token(cursor: &mut Cursor, next: char) -> Option<Token> {
    let bar_start =
        matches!(next, '|' | ':') || (matches!(next, '[' | '.') && cursor.peek_at(1) == Some('|'));
    if bar_start {
        return Some(barline(cursor));
    }
    if matches!(next, '^' | '_' | '=') || pitch_step(next).is_some() {
        return Some(note(cursor));
    }
    cursor.bump();
    Some(match next {
        ' ' | '\t' | '\\' | '`' | '$' => return None,
        // A spacer, with its optional width.
        'y' => {
            cursor.length();
            return None;
        }
        'z' | 'x' => Token::Rest(cursor.length()),
        'Z' | 'X' => Token::MultiRest(cursor.number().unwrap_or(1)),
        '[' => bracket(cursor),
        ']' => Token::ChordEnd(cursor.length()),
        '{' => Token::GraceStart {
            slash: cursor.eat('/'),
        },
        '}' => Token::GraceEnd,
        '>' => Token::Broken(broken_count(cursor, '>')),
        '<' => Token::Broken(-broken_count(cursor, '<')),
        '-' => Token::Tie,
        '(' if cursor.peek().is_some_and(|c| c.is_ascii_digit()) => tuplet(cursor),
        '(' => Token::SlurStart,
        ')' => Token::SlurEnd,
        '&' => Token::Overlay,
        '"' => match cursor.until('"') {
            Some(text) => Token::Quoted(text),
            None => Token::Invalid(format!("unclosed quote: \"{}", cursor.rest_of_line())),
        },
        '!' | '+' => match cursor.until(next) {
            Some(name) => Token::Decoration(name),
            None => Token::Invalid(format!("unclosed decoration '{next}'")),
        },
        _ => match shorthand(next) {
            Some(name) => Token::Decoration(name.to_string()),
            None => Token::Invalid(format!("unexpected '{next}'")),
        },
    })
}

fn shorthand(symbol: char) -> Option<&'static str> {
    Some(match symbol {
        '.' => "staccato",
        '~' => "roll",
        'T' => "trill",
        'H' => "fermata",
        'L' => "accent",
        'M' => "lowermordent",
        'P' => "uppermordent",
        'S' => "segno",
        'O' => "coda",
        'u' => "upbow",
        'v' => "downbow",
        _ => return None,
    })
}

fn pitch_step(letter: char) -> Option<PitchStep> {
    Some(match letter.to_ascii_uppercase() {
        'C' => PitchStep::C,
        'D' => PitchStep::D,
        'E' => PitchStep::E,
        'F' => PitchStep::F,
        'G' => PitchStep::G,
        'A' => PitchStep::A,
        'B' => PitchStep::B,
        _ => return None,
    })
}

fn note(cursor: &mut Cursor) -> Token {
    let alter = match cursor.peek() {
        Some('^') => Some(cursor.count('^').min(2) as i8),
        Some('_') => Some(-(cursor.count('_').min(2) as i8)),
        Some('=') => {
            cursor.count('=');
            Some(0)
        }
        _ => None,
    };
    let letter = cursor.peek();
    let Some((letter, step)) = letter.and_then(|c| Some((c, pitch_step(c)?))) else {
        return Token::Invalid("accidental without a note".to_string());
    };
    cursor.bump();
    let mut octave: i32 = if letter.is_ascii_lowercase() { 5 } else { 4 };
    loop {
        if cursor.eat('\'') {
            octave = octave.saturating_add(1);
        } else if cursor.eat(',') {
            octave = octave.saturating_sub(1);
        } else {
            break;
        }
    }
    Token::Note(NoteToken {
        alter,
        step,
        octave,
        length: cursor.length(),
    })
}

fn broken_count(cursor: &mut Cursor, symbol: char) -> i8 {
    (1 + cursor.count(symbol)).min(3) as i8
}

fn tuplet(cursor: &mut Cursor) -> Token {
    let small = |value: Option<u32>| value.and_then(|v| u8::try_from(v).ok());
    let written = cursor.number();
    // Past the standard's 9, only with its `q` written.
    let largest = if cursor.peek() == Some(':') { 64 } else { 9 };
    let Some(p) = small(written).filter(|&p| (2..=largest).contains(&p)) else {
        return Token::Invalid("tuplet out of range".to_string());
    };
    let mut q = None;
    let mut r = None;
    if cursor.eat(':') {
        q = small(cursor.number()).filter(|&q| (1..=32).contains(&q));
        if cursor.eat(':') {
            r = small(cursor.number()).filter(|&r| r > 0);
        }
    }
    Token::Tuplet { p, q, r }
}

/// What a `[` (not of a barline) opens: a volta, an inline field or a chord.
fn bracket(cursor: &mut Cursor) -> Token {
    if cursor.peek().is_some_and(|c| c.is_ascii_digit()) {
        return Token::Volta(cursor.volta());
    }
    if let Some(letter) = cursor.peek().filter(char::is_ascii_alphabetic)
        && cursor.peek_at(1) == Some(':')
    {
        cursor.at += 2;
        return match cursor.until(']') {
            Some(value) => Token::Field(letter, value.trim().to_string()),
            None => Token::Invalid(format!(
                "unclosed field: [{letter}:{}",
                cursor.rest_of_line()
            )),
        };
    }
    Token::ChordStart
}

/// A run of barline characters: `|`, `||`, `|]`, `[|`, `|:`, `:|`, `::`,
/// and a volta number right after it.
fn barline(cursor: &mut Cursor) -> Token {
    let dotted = cursor.eat('.');
    let heavy_start = cursor.eat('[');
    let leading = cursor.count(':');
    let mut lines = 0;
    let mut heavy_end = false;
    let mut trailing = 0;
    loop {
        if cursor.eat('|') {
            lines += 1;
            trailing = 0;
        } else if cursor.eat(']') {
            heavy_end = true;
        } else if cursor.eat(':') {
            trailing += 1;
        } else {
            break;
        }
    }
    let passes = |colons: u32| u8::try_from(colons.saturating_add(1)).unwrap_or(u8::MAX);
    let mut bar = BarToken::default();
    if lines == 0 && leading >= 2 {
        // `::` ends a repeat and starts the next.
        bar.close = Some(2);
        bar.open = true;
    } else {
        bar.close = (leading > 0).then(|| passes(leading));
        bar.open = trailing > 0;
    }
    bar.style = if dotted {
        Some(BarlineStyle::Dotted)
    } else if bar.close.is_some() || bar.open {
        None
    } else if heavy_start {
        Some(BarlineStyle::HeavyLight)
    } else if heavy_end {
        Some(BarlineStyle::LightHeavy)
    } else if lines > 1 {
        Some(BarlineStyle::LightLight)
    } else {
        None
    };
    // `|1`: left for the next token, as `[1` is.
    if cursor.peek().is_some_and(|c| c.is_ascii_digit()) {
        cursor.at -= 1;
        cursor.chars[cursor.at] = '[';
    }
    Token::Bar(bar)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(line: &str) -> Vec<Token> {
        lex(line).into_iter().map(|spanned| spanned.token).collect()
    }

    fn pitch(alter: Option<i8>, step: PitchStep, octave: i32, num: u32, den: u32) -> Token {
        Token::Note(NoteToken {
            alter,
            step,
            octave,
            length: Length { num, den },
        })
    }

    fn bar(close: Option<u8>, open: bool, style: Option<BarlineStyle>) -> Token {
        Token::Bar(BarToken { close, open, style })
    }

    #[test]
    fn notes_accidentals_octaves_and_lengths() {
        assert_eq!(
            tokens("C, ^c'2 __B3/2 =e// ^^F/4"),
            [
                pitch(None, PitchStep::C, 3, 1, 1),
                pitch(Some(1), PitchStep::C, 6, 2, 1),
                pitch(Some(-2), PitchStep::B, 4, 3, 2),
                pitch(Some(0), PitchStep::E, 5, 1, 4),
                pitch(Some(2), PitchStep::F, 4, 1, 4),
            ]
        );
    }

    #[test]
    fn rests_broken_rhythm_ties_slurs_and_tuplets() {
        assert_eq!(
            tokens("z2 x Z4 > << - ( ) (3 (3:2:4"),
            [
                Token::Rest(Length { num: 2, den: 1 }),
                Token::Rest(Length { num: 1, den: 1 }),
                Token::MultiRest(4),
                Token::Broken(1),
                Token::Broken(-2),
                Token::Tie,
                Token::SlurStart,
                Token::SlurEnd,
                Token::Tuplet {
                    p: 3,
                    q: None,
                    r: None
                },
                Token::Tuplet {
                    p: 3,
                    q: Some(2),
                    r: Some(4)
                },
            ]
        );
    }

    #[test]
    fn brackets_braces_quotes_and_decorations() {
        assert_eq!(
            tokens("[]2 [K:D] [1,3 {/}\"Am\" !f! +trill+ . ~ & y2 % rest"),
            [
                Token::ChordStart,
                Token::ChordEnd(Length { num: 2, den: 1 }),
                Token::Field('K', "D".to_string()),
                Token::Volta(vec![1, 3]),
                Token::GraceStart { slash: true },
                Token::GraceEnd,
                Token::Quoted("Am".to_string()),
                Token::Decoration("f".to_string()),
                Token::Decoration("trill".to_string()),
                Token::Decoration("staccato".to_string()),
                Token::Decoration("roll".to_string()),
                Token::Overlay,
            ]
        );
    }

    #[test]
    fn barlines() {
        for (text, expected) in [
            ("|", bar(None, false, None)),
            ("||", bar(None, false, Some(BarlineStyle::LightLight))),
            ("|]", bar(None, false, Some(BarlineStyle::LightHeavy))),
            ("[|", bar(None, false, Some(BarlineStyle::HeavyLight))),
            (".|", bar(None, false, Some(BarlineStyle::Dotted))),
            ("|:", bar(None, true, None)),
            (":|", bar(Some(2), false, None)),
            ("::|", bar(Some(3), false, None)),
            ("::", bar(Some(2), true, None)),
            (":|:", bar(Some(2), true, None)),
        ] {
            assert_eq!(tokens(text), [expected], "{text}");
        }
        assert_eq!(
            tokens(":|2"),
            [bar(Some(2), false, None), Token::Volta(vec![2])]
        );
        assert_eq!(
            tokens("|1-3"),
            [bar(None, false, None), Token::Volta(vec![1, 2, 3])]
        );
    }

    #[test]
    fn invalid_input_keeps_its_column() {
        let found = lex("ab # \"open");
        assert_eq!(found[2].column, 4);
        assert!(matches!(found[2].token, Token::Invalid(_)));
        assert!(matches!(found[3].token, Token::Invalid(_)));
        for text in ["^", "(1", "!x", "[K:D"] {
            assert!(matches!(tokens(text)[0], Token::Invalid(_)), "{text}");
        }
    }
}
