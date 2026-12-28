//! `score_tool convert` to and from ABC.

use std::path::PathBuf;
use std::process::Command;

fn repository(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(name)
}

fn convert(input: &std::path::Path, output: &std::path::Path, more: &[&str]) -> (bool, String) {
    let result = Command::new(env!("CARGO_BIN_EXE_score_tool"))
        .arg("convert")
        .arg("-i")
        .arg(input)
        .arg("-o")
        .arg(output)
        .args(more)
        .output()
        .expect("score_tool runs");
    (
        result.status.success(),
        String::from_utf8_lossy(&result.stderr).into_owned(),
    )
}

#[test]
fn writes_abc_from_guitar_pro_and_abc() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let demo = repository("test/Demo v5.gp5");
    let written = dir.path().join("demo.abc");
    let (done, warnings) = convert(&demo, &written, &[]);
    assert!(done, "{warnings}");
    assert!(warnings.contains("not written to ABC: bend"), "{warnings}");
    let text = std::fs::read_to_string(&written).expect("written");
    assert!(
        text.starts_with("X:1\n") && text.contains("\nV:4"),
        "{text}"
    );

    // One track; then ABC to ABC, which keeps the text.
    let (done, warnings) = convert(&demo, &written, &["--track", "1"]);
    assert!(done, "{warnings}");
    let text = std::fs::read_to_string(&written).expect("written");
    assert!(!text.contains("\nV:"), "{text}");
    let waltz = repository("guitarpro/tests/fixtures/abc/waltz.abc");
    let once = dir.path().join("once.abc");
    let twice = dir.path().join("twice.abc");
    assert!(convert(&waltz, &once, &[]).0);
    assert!(convert(&once, &twice, &[]).0);
    assert_eq!(
        std::fs::read_to_string(&once).expect("written"),
        std::fs::read_to_string(&twice).expect("written")
    );
}

#[test]
fn refuses_tracks_it_cannot_write() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let written = dir.path().join("out.abc");
    for (input, more, message) in [
        ("test/Demo v5.gp5", &["--track", "9"][..], "no track 9"),
        ("test/Demo v5.gp5", &["--track", "0"][..], "no track 0"),
        ("test/all-percussion.gp5", &[][..], "no pitched track"),
    ] {
        let (done, errors) = convert(&repository(input), &written, more);
        assert!(!done && errors.contains(message), "{input}: {errors}");
    }
    let (done, errors) = convert(
        &repository("test/Demo v5.gp5"),
        &dir.path().join("out.gpx"),
        &["--track", "1"],
    );
    assert!(!done && errors.contains("ABC output"), "{errors}");
}
