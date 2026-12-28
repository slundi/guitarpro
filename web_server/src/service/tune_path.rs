//! A tune of an ABC file that holds several (Roadmap-abc phase 5) is named
//! like a file of its own: `book.abc#3` for the tune numbered `X:3`, or
//! `book.abc#@2` for the second tune when its number can't tell it apart.
//! Everything kept by path (the index, favorites, tags, licks, …) keeps
//! tunes so; a file with one tune goes by its plain path.
//!
//! [`split`] gives the file behind such a name: use it before touching the
//! file system.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use guitarpro::convert::abc::{AbcHead, abc_tunes};

use super::score_file::MAX_FILE_SIZE;

/// Which tune of its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TuneId {
    /// Its `X:` number.
    Number(u32),
    /// Its place in the file, from 1.
    Position(usize),
}

impl fmt::Display for TuneId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => write!(formatter, "{number}"),
            Self::Position(position) => write!(formatter, "@{position}"),
        }
    }
}

/// The file `path` stands for, and the tune it names in it, if it does.
pub fn split(path: &Path) -> (Cow<'_, Path>, Option<TuneId>) {
    let found = path.to_str().and_then(|text| {
        let (file, id) = text.rsplit_once('#')?;
        let abc = file
            .len()
            .checked_sub(4)
            .and_then(|start| file.get(start..))
            .is_some_and(|end| end.eq_ignore_ascii_case(".abc"));
        let id = match id.strip_prefix('@') {
            Some(position) => TuneId::Position(position.parse().ok()?),
            None => TuneId::Number(id.parse().ok()?),
        };
        abc.then_some((file, id))
    });
    match found {
        Some((file, id)) => (Cow::Borrowed(Path::new(file)), Some(id)),
        None => (Cow::Borrowed(path), None),
    }
}

/// The name of the tune `id` of `file`.
pub fn join(file: &Path, id: TuneId) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(format!("#{id}"));
    PathBuf::from(name)
}

/// Each tune's id: its number when it has one no other tune has.
pub fn ids(heads: &[AbcHead]) -> Vec<TuneId> {
    let numbers: Vec<Option<u32>> = heads.iter().map(|head| head.number.parse().ok()).collect();
    let mut uses: HashMap<u32, usize> = HashMap::new();
    for number in numbers.iter().flatten() {
        *uses.entry(*number).or_default() += 1;
    }
    numbers
        .into_iter()
        .enumerate()
        .map(|(position, number)| match number {
            Some(number) if uses.get(&number) == Some(&1) => TuneId::Number(number),
            _ => TuneId::Position(position + 1),
        })
        .collect()
}

/// The tune `id` among `heads`. A file with one tune has it under any
/// number (it may just have lost its others).
pub fn find(heads: &[AbcHead], id: TuneId) -> Option<&AbcHead> {
    let position = match id {
        TuneId::Position(position) => position.checked_sub(1),
        TuneId::Number(_) => ids(heads).iter().position(|&found| found == id),
    };
    position
        .and_then(|position| heads.get(position))
        .or_else(|| heads.first().filter(|_| heads.len() == 1))
}

/// The tunes of the ABC file at `path`; `None` when it isn't a readable
/// ABC file within the size cap.
pub fn heads_of(path: &Path) -> Option<Vec<AbcHead>> {
    let is_abc = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("abc"));
    if !is_abc || !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let cap = u64::try_from(MAX_FILE_SIZE).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_FILE_SIZE).then(|| abc_tunes(&bytes))
}

/// Whether what `path` names is there: the file, and the tune in it.
pub fn exists(path: impl AsRef<Path>) -> bool {
    match split(path.as_ref()) {
        (file, None) => file.is_file(),
        (file, Some(id)) => heads_of(&file).is_some_and(|heads| find(&heads, id).is_some()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(numbers: &[&str]) -> Vec<AbcHead> {
        let text: String = numbers
            .iter()
            .map(|number| format!("X:{number}\nK:C\nC|\n\n"))
            .collect();
        abc_tunes(text.as_bytes())
    }

    #[test]
    fn names_split_and_join() {
        for (name, file, id) in [
            ("/m/a.abc#3", "/m/a.abc", Some(TuneId::Number(3))),
            ("/m/a.ABC#@2", "/m/a.ABC", Some(TuneId::Position(2))),
            ("/m/a.abc", "/m/a.abc", None),
            ("/m/C# minor.gp5", "/m/C# minor.gp5", None),
            ("/m/a.gp5#3", "/m/a.gp5#3", None),
            ("/m/a.abc#x", "/m/a.abc#x", None),
        ] {
            let (found, tune) = split(Path::new(name));
            assert_eq!((found.as_ref(), tune), (Path::new(file), id), "{name}");
            if let Some(id) = id {
                assert_eq!(join(&found, id), Path::new(name));
            }
        }
    }

    #[test]
    fn numbers_tell_tunes_apart_or_their_place_does() {
        let heads = book(&["7", "2", "2", ""]);
        assert_eq!(
            ids(&heads),
            [
                TuneId::Number(7),
                TuneId::Position(2),
                TuneId::Position(3),
                TuneId::Position(4)
            ]
        );
        assert_eq!(find(&heads, TuneId::Number(7)), heads.first());
        assert_eq!(find(&heads, TuneId::Position(3)), heads.get(2));
        assert_eq!(find(&heads, TuneId::Number(2)), None);
        assert_eq!(find(&heads, TuneId::Position(0)), None);
        // The only tune left answers to its old number.
        let one = book(&["1"]);
        assert_eq!(find(&one, TuneId::Number(9)), one.first());
    }

    #[test]
    fn a_tune_exists_with_its_file() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("book.abc");
        std::fs::write(&file, "X:1\nK:C\nC|\n\nX:2\nK:C\nD|\n")?;
        assert!(exists(&file));
        assert!(exists(join(&file, TuneId::Number(2))));
        assert!(!exists(join(&file, TuneId::Number(3))));
        assert!(!exists(dir.path().join("gone.abc#1")));
        Ok(())
    }
}
