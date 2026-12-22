//! `.msorlayout` files: user display hints, Postcard with a header.

use crate::model::optimized::display::{
    DisplayHint, DisplayHintKind, LAYOUT_MAGIC, LAYOUT_VERSION, LayoutFile, LayoutFileError,
    layout_checksum,
};
use crate::model::optimized::global::{MeasureIndex, TrackId};

#[test]
fn layout_file_round_trips() -> Result<(), LayoutFileError> {
    let mut layout = LayoutFile::new(layout_checksum(b"song"), Vec::new());
    layout.add_break(4, DisplayHintKind::SystemBreak);
    layout.add_break(12, DisplayHintKind::PageBreak);
    layout.hints.push(DisplayHint {
        measure_index: MeasureIndex(2),
        track_id: Some(TrackId(1)),
        kind: DisplayHintKind::StaffSpacing(2.5),
    });
    let bytes = layout.to_bytes()?;
    let read = LayoutFile::from_bytes(&bytes)?;
    assert_eq!(read, layout);
    assert_eq!(read.header.magic, LAYOUT_MAGIC);
    assert_eq!(read.header.version, LAYOUT_VERSION);
    assert_eq!(read.hints[0].measure_index, MeasureIndex(4));
    assert_eq!(read.hints[1].kind, DisplayHintKind::PageBreak);
    assert!(read.matches_song(b"song"));
    assert!(!read.matches_song(b"another song"));
    Ok(())
}

#[test]
fn layout_file_refuses_other_files() -> Result<(), LayoutFileError> {
    let mut layout = LayoutFile::new(0, Vec::new());
    assert!(layout.matches_song(b"anything"));
    layout.header.magic = *b"MSOR";
    let bytes = layout.to_bytes()?;
    assert!(matches!(
        LayoutFile::from_bytes(&bytes),
        Err(LayoutFileError::Magic(magic)) if magic == *b"MSOR"
    ));
    let mut newer = LayoutFile::new(0, Vec::new());
    newer.header.version = LAYOUT_VERSION + 1;
    let bytes = newer.to_bytes()?;
    let error = LayoutFile::from_bytes(&bytes).err();
    assert!(matches!(error, Some(LayoutFileError::Version(_))));
    assert!(error.is_some_and(|error| error.to_string().contains("version 2")));
    assert!(matches!(
        LayoutFile::from_bytes(&[]),
        Err(LayoutFileError::Decode(_))
    ));
    Ok(())
}

#[test]
fn layout_checksum_is_never_zero() {
    assert_ne!(layout_checksum(b""), 0);
    assert_eq!(layout_checksum(b"abc"), layout_checksum(b"abc"));
    assert_ne!(layout_checksum(b"abc"), layout_checksum(b"abx"));
}

/// MusicXML's page size (in tenths) reaches the model: it used to be read
/// as a flattened optional struct, which quick-xml left empty.
#[test]
fn musicxml_page_size_is_imported() -> crate::tests::common::TestResult {
    use crate::convert::optimized::score_partwise_to_loaded_score;
    let loaded =
        score_partwise_to_loaded_score(&crate::tests::common::read_musicxml("Telemann.xml")?);
    let defaults = loaded.score.defaults.ok_or("no defaults")?;
    let page = defaults.page_layout.ok_or("no page layout")?;
    assert_eq!((page.width_mm, page.height_mm), (1688.0, 2185.0));
    assert_eq!((page.margin_left, page.margin_top), (117.0, 99.0));
    Ok(())
}
