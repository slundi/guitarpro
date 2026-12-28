//! `io::any`: a score read from its bytes, its format told by its content.

use crate::io::any::{ScoreFormat, detect_format, read_score_bytes};
use crate::tests::common::{TestResult, read_file};

#[test]
fn detects_each_format_by_content() {
    let cases = [
        ("Duration.gp3", ScoreFormat::Gp3),
        ("Key.gp4", ScoreFormat::Gp4),
        ("keysig.gp5", ScoreFormat::Gp5),
        ("keysig.gpx", ScoreFormat::Gpx),
        ("keysig.gp", ScoreFormat::Gp),
        // Named .gp3, written by Guitar Pro 5: the content wins.
        ("edge_cases/gp5_mislabelled_as_gp3.gp3", ScoreFormat::Gp5),
    ];
    for (name, format) in cases {
        assert_eq!(
            detect_format(&read_file(name.to_string())),
            Some(format),
            "{name}"
        );
    }
    let mscz = std::fs::read("samples/mscz/four_voices.mscz").unwrap_or_default();
    assert_eq!(detect_format(&mscz), Some(ScoreFormat::Mscz));
}

#[test]
fn rejects_what_is_not_a_score() {
    assert_eq!(detect_format(b""), None);
    assert_eq!(detect_format(b"hello, world"), None);
    // A ZIP magic on something that isn't an archive.
    assert_eq!(detect_format(b"PK\x03\x04 not a zip"), None);
    // A legacy header from a version this library doesn't read.
    let mut gp9 = vec![0x18];
    gp9.extend_from_slice(b"FICHIER GUITAR PRO v9.00");
    gp9.extend_from_slice(&[0; 8]);
    assert_eq!(detect_format(&gp9), None);
    assert!(read_score_bytes(b"hello, world").is_err());
}

#[test]
fn reads_each_format() -> TestResult {
    for name in [
        "Duration.gp3",
        "Key.gp4",
        "keysig.gp5",
        "keysig.gpx",
        "keysig.gp",
    ] {
        let (loaded, _) = read_score_bytes(&read_file(name.to_string()))?;
        assert!(!loaded.score.tracks.is_empty(), "{name}");
        assert!(!loaded.score.timeline.is_empty(), "{name}");
    }
    let mscz = std::fs::read("samples/mscz/four_voices.mscz")?;
    let (loaded, format) = read_score_bytes(&mscz)?;
    assert_eq!(format, ScoreFormat::Mscz);
    assert!(!loaded.score.tracks.is_empty());
    Ok(())
}

#[test]
fn abc_is_told_by_its_first_field() {
    let data = b"% a tune\nX:1\nT:Scale\nK:C\nCDEF|]\n";
    assert_eq!(detect_format(data), Some(ScoreFormat::Abc));
    let (score, format) = match read_score_bytes(data) {
        Ok(read) => read,
        Err(error) => panic!("{error}"),
    };
    assert_eq!(format, ScoreFormat::Abc);
    assert_eq!(score.score.metadata.title, "Scale");
}
