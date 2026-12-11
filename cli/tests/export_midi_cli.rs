//! `score_tool export-midi` on the repository's test files.

use std::path::PathBuf;
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../test")
        .join(name)
}

fn score_tool(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_score_tool"))
        .args(args)
        .output()
        .expect("score_tool runs")
}

/// The number of tracks in a MIDI file's header.
fn track_count(bytes: &[u8]) -> u16 {
    assert_eq!(&bytes[..4], b"MThd");
    u16::from_be_bytes([bytes[10], bytes[11]])
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn exports_a_score_with_its_lyrics_when_asked() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let input = fixture("test.gp");
    let plain = dir.path().join("plain.mid");
    let sung = dir.path().join("sung.mid");

    let output = score_tool(&[
        "export-midi",
        "-i",
        input.to_str().unwrap(),
        "-o",
        plain.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = score_tool(&[
        "export-midi",
        "-i",
        input.to_str().unwrap(),
        "-o",
        sung.to_str().unwrap(),
        "--lyrics",
        "--transpose=-2",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let plain = std::fs::read(plain).unwrap();
    let sung = std::fs::read(sung).unwrap();
    // A conductor track and the guitar.
    assert_eq!(track_count(&plain), 2);
    // A lyric meta event: FF 05, length 4, "bla ".
    let lyric = [0xff, 0x05, 4, b'b', b'l', b'a', b' '];
    assert!(!contains(&plain, &lyric));
    assert!(contains(&sung, &lyric));
}

#[test]
fn picks_tracks_by_index_and_name() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let input = fixture("Demo v5.gp5");
    let out = dir.path().join("picked.mid");
    let output = score_tool(&[
        "export-midi",
        "-i",
        input.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
        "--track-index",
        "1",
        "--tracks",
        "percussion",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(track_count(&std::fs::read(out).unwrap()), 3);

    let output = score_tool(&[
        "export-midi",
        "-i",
        input.to_str().unwrap(),
        "--track-index",
        "99",
    ]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("out of range"));
}
