//! `io::metadata_patch`: change metadata in place, the rest untouched.

use std::error::Error;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;

use crate::io::gpif_export::SongGpifExportOps;
use crate::io::gpx::{compress_bcfz, decompress_bcfz, read_gpx_files};
use crate::io::metadata_patch::{
    MetadataError, MetadataField, MetadataValues, PatchFormat, patch_metadata, read_metadata,
};
use crate::model::legacy::song::Song;

type TestResult = Result<(), Box<dyn Error>>;

fn fixtures(extension: &str) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut paths = Vec::new();
    for directory in ["../test", "samples/mscz"] {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|found| found == extension) {
                paths.push(path);
            }
        }
    }
    paths.sort();
    if paths.is_empty() {
        return Err(format!("no .{extension} fixture").into());
    }
    Ok(paths)
}

fn values(pairs: &[(MetadataField, &str)]) -> MetadataValues {
    pairs
        .iter()
        .map(|(field, value)| (*field, value.to_string()))
        .collect()
}

/// New values for every field `format` supports; non-ASCII Windows-1252
/// characters to check the encoding.
fn new_values(format: PatchFormat) -> MetadataValues {
    format
        .supported_fields()
        .iter()
        .map(|field| {
            let value = match field {
                MetadataField::Notice => "First line\nSecond line ½".to_string(),
                other => format!("New {other} é"),
            };
            (*field, value)
        })
        .collect()
}

fn parse_legacy(data: &[u8]) -> Result<Song, Box<dyn Error>> {
    let mut song = Song::default();
    match data.get(20..23) {
        Some(b"v3.") => song.read_gp3(data)?,
        Some(b"v4.") => song.read_gp4(data)?,
        _ => song.read_gp5(data)?,
    }
    Ok(song)
}

/// Set `song`'s metadata the way the readers fill it from `wanted`.
fn apply_to_song(song: &mut Song, wanted: &MetadataValues, single_author: bool) {
    let get = |field| wanted.get(&field).cloned().unwrap_or_default();
    song.name = get(MetadataField::Title);
    song.subtitle = get(MetadataField::Subtitle);
    song.artist = get(MetadataField::Artist);
    song.album = get(MetadataField::Album);
    if single_author {
        song.words = get(MetadataField::Music);
        song.author = get(MetadataField::Music);
    } else {
        song.words = get(MetadataField::Words);
        song.author = get(MetadataField::Music);
    }
    song.copyright = get(MetadataField::Copyright);
    song.writer = get(MetadataField::Tabber);
    song.instructions = get(MetadataField::Instructions);
    let notice = get(MetadataField::Notice);
    song.notice = notice.lines().map(str::to_string).collect();
}

/// Independent walk of a GP3/4/5 info block: where it ends.
fn legacy_info_end(data: &[u8]) -> Result<usize, Box<dyn Error>> {
    let read_i32 = |seek: usize| -> Result<i32, Box<dyn Error>> {
        let bytes = data.get(seek..seek + 4).ok_or("cut short")?;
        Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    let major = data.get(21).copied().ok_or("cut short")?;
    let mut seek = 31;
    let strings = if major == b'5' { 9 } else { 8 };
    let skip_string = |seek: &mut usize| -> Result<(), Box<dyn Error>> {
        let size = read_i32(*seek)?;
        *seek += 4 + usize::try_from(size.max(0))?;
        Ok(())
    };
    for _ in 0..strings {
        skip_string(&mut seek)?;
    }
    let count = read_i32(seek)?.max(0);
    seek += 4;
    for _ in 0..count {
        skip_string(&mut seek)?;
    }
    Ok(seek)
}

#[test]
fn legacy_files_get_the_new_values_and_keep_the_rest() -> TestResult {
    let mut checked = 0;
    for extension in ["gp3", "gp4", "gp5"] {
        for path in fixtures(extension)? {
            let name = path.display().to_string();
            let data = fs::read(&path)?;
            let format = PatchFormat::from_extension(extension).ok_or("format")?;
            let before = read_metadata(format, &data)?;
            // The file's own version decides the fields (Words only in GP5).
            let wanted: MetadataValues = new_values(PatchFormat::Gp5)
                .into_iter()
                .filter(|(field, _)| before.contains_key(field))
                .collect();
            let patched = patch_metadata(format, &data, &wanted)?;

            assert_eq!(read_metadata(format, &patched)?, wanted, "{name}");

            // Everything the model carries is the same, metadata aside.
            let mut original = parse_legacy(&data)?;
            let single_author = !before.contains_key(&MetadataField::Words);
            apply_to_song(&mut original, &wanted, single_author);
            let edited = parse_legacy(&patched)?;
            assert_eq!(edited.name, wanted[&MetadataField::Title], "{name}");
            assert_eq!(edited.notice, ["First line", "Second line ½"], "{name}");
            let version = original.version.number;
            assert_eq!(
                edited.write(version, None)?,
                original.write(version, None)?,
                "{name}: only the metadata changed"
            );

            // Bytes outside the info block are identical.
            let info_end = legacy_info_end(&data)?;
            let tail = data.len() - info_end;
            assert_eq!(&patched[..31], &data[..31], "{name}: version string");
            assert_eq!(
                &patched[patched.len() - tail..],
                &data[info_end..],
                "{name}: after the info block"
            );
            checked += 1;
        }
    }
    assert!(checked > 90, "only {checked} legacy files");
    Ok(())
}

#[test]
fn unchanged_values_give_the_same_bytes() -> TestResult {
    for (extension, limit) in [("gp3", 3), ("gp5", 3), ("gp", 3), ("gpx", 3), ("mscz", 7)] {
        let format = PatchFormat::from_extension(extension).ok_or("format")?;
        for path in fixtures(extension)?.into_iter().take(limit) {
            let data = fs::read(&path)?;
            let current = read_metadata(format, &data)?;
            let same: MetadataValues = current
                .into_iter()
                .filter(|(field, _)| format.supports(*field))
                .collect();
            assert!(
                patch_metadata(format, &data, &same)? == data,
                "{}",
                path.display()
            );
            assert!(patch_metadata(format, &data, &MetadataValues::new())? == data);
        }
    }
    Ok(())
}

#[test]
fn legacy_refuses_what_it_cannot_store() -> TestResult {
    let data = fs::read("../test/001_Funky_Guy.gp5")?;
    let error = patch_metadata(
        PatchFormat::Gp5,
        &data,
        &values(&[(MetadataField::Artist, "Bőr")]),
    );
    assert!(matches!(
        error,
        Err(MetadataError::UnencodableCharacter {
            field: MetadataField::Artist,
            character: 'ő',
            ..
        })
    ));

    let long = "x".repeat(256);
    let error = patch_metadata(
        PatchFormat::Gp5,
        &data,
        &values(&[(MetadataField::Title, &long)]),
    );
    assert!(matches!(
        error,
        Err(MetadataError::TooLong { length: 256, .. })
    ));
    // 255 bytes fit.
    let fits = "x".repeat(255);
    let patched = patch_metadata(
        PatchFormat::Gp5,
        &data,
        &values(&[(MetadataField::Title, &fits)]),
    )?;
    assert_eq!(parse_legacy(&patched)?.name, fits);

    let gp3 = fs::read(fixtures("gp3")?.first().ok_or("gp3")?)?;
    let error = patch_metadata(
        PatchFormat::Gp3,
        &gp3,
        &values(&[(MetadataField::Words, "Someone")]),
    );
    assert!(matches!(
        error,
        Err(MetadataError::UnsupportedField {
            format: PatchFormat::Gp3,
            field: MetadataField::Words
        })
    ));
    let error = patch_metadata(
        PatchFormat::Mscz,
        &gp3,
        &values(&[(MetadataField::Tabber, "Someone")]),
    );
    assert!(matches!(error, Err(MetadataError::UnsupportedField { .. })));
    Ok(())
}

#[test]
fn an_empty_notice_has_no_line() -> TestResult {
    let data = fs::read("../test/001_Funky_Guy.gp5")?;
    let with_lines = patch_metadata(
        PatchFormat::Gp5,
        &data,
        &values(&[(MetadataField::Notice, "a\r\nb")]),
    )?;
    assert_eq!(parse_legacy(&with_lines)?.notice, ["a", "b"]);
    let cleared = patch_metadata(
        PatchFormat::Gp5,
        &with_lines,
        &values(&[(MetadataField::Notice, "")]),
    )?;
    assert!(parse_legacy(&cleared)?.notice.is_empty());
    assert_eq!(cleared, data, "back to the original notice-less file");
    Ok(())
}

#[test]
fn malformed_files_are_refused() {
    let junk = b"definitely not a score file".repeat(4);
    for format in [
        PatchFormat::Gp3,
        PatchFormat::Gp5,
        PatchFormat::Gp,
        PatchFormat::Gpx,
        PatchFormat::Mscz,
    ] {
        let changes = values(&[(MetadataField::Title, "x")]);
        assert!(
            matches!(
                patch_metadata(format, &junk, &changes),
                Err(MetadataError::Malformed { .. })
            ),
            "{format}"
        );
        assert!(read_metadata(format, &junk).is_err(), "{format}");
    }
}

// ---------------------------------------------------------------------------
// GPIF (.gp, .gpx)
// ---------------------------------------------------------------------------

/// A ZIP entry: name, raw (still compressed) bytes, content.
type ZipEntry = (String, Vec<u8>, Vec<u8>);

fn zip_entries(data: &[u8]) -> Result<Vec<ZipEntry>, Box<dyn Error>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data))?;
    let mut entries = Vec::new();
    for index in 0..archive.len() {
        let mut raw = Vec::new();
        archive.by_index_raw(index)?.read_to_end(&mut raw)?;
        let mut entry = archive.by_index(index)?;
        let mut content = Vec::new();
        entry.read_to_end(&mut content)?;
        entries.push((entry.name()?.into_owned(), raw, content));
    }
    Ok(entries)
}

/// The XML before `<Score>` and after `</Score>`.
fn outside_score(xml: &str) -> Result<(&str, &str), Box<dyn Error>> {
    let start = xml.find("<Score>").ok_or("no <Score>")?;
    let end = xml.find("</Score>").ok_or("no </Score>")?;
    Ok((&xml[..start], &xml[end..]))
}

fn parse_gpif_song(format: PatchFormat, data: &[u8]) -> Result<Song, Box<dyn Error>> {
    let mut song = Song::default();
    match format {
        PatchFormat::Gp => song.read_gp(data)?,
        _ => song.read_gpx(data)?,
    }
    Ok(song)
}

fn check_gpif_song(format: PatchFormat, data: &[u8], patched: &[u8], name: &str) -> TestResult {
    let wanted = new_values(format);
    let mut original = parse_gpif_song(format, data)?;
    apply_to_song(&mut original, &wanted, false);
    // GPIF keeps tab by and instructions in other `Song` fields.
    original.transcriber = wanted[&MetadataField::Tabber].clone();
    original.comments = wanted[&MetadataField::Instructions].clone();
    let edited = parse_gpif_song(format, patched)?;
    assert_eq!(edited.name, wanted[&MetadataField::Title], "{name}");
    assert_eq!(edited.artist, wanted[&MetadataField::Artist], "{name}");
    assert_eq!(edited.notice, ["First line", "Second line ½"], "{name}");
    assert_eq!(
        edited.write_gpif_xml_gp7(),
        original.write_gpif_xml_gp7(),
        "{name}: only the metadata changed"
    );
    Ok(())
}

#[test]
fn gp_files_change_only_the_score_element() -> TestResult {
    let format = PatchFormat::Gp;
    let mut checked = 0;
    for path in fixtures("gp")? {
        let name = path.display().to_string();
        let data = fs::read(&path)?;
        let wanted = new_values(format);
        let patched = patch_metadata(format, &data, &wanted)?;
        assert_eq!(read_metadata(format, &patched)?, wanted, "{name}");
        check_gpif_song(format, &data, &patched, &name)?;

        let before = zip_entries(&data)?;
        let after = zip_entries(&patched)?;
        assert_eq!(before.len(), after.len(), "{name}");
        for ((old_name, old_raw, old_content), (new_name, new_raw, new_content)) in
            before.iter().zip(&after)
        {
            assert_eq!(old_name, new_name, "{name}: entry order");
            if old_name == "Content/score.gpif" {
                let old_xml = std::str::from_utf8(old_content)?;
                let new_xml = std::str::from_utf8(new_content)?;
                assert_eq!(outside_score(old_xml)?, outside_score(new_xml)?, "{name}");
            } else {
                assert!(old_raw == new_raw, "{name}: {old_name} copied raw");
            }
        }
        checked += 1;
    }
    assert!(checked > 70, "only {checked} .gp files");
    Ok(())
}

#[test]
fn gpx_files_change_only_the_score_element() -> TestResult {
    let format = PatchFormat::Gpx;
    let mut checked = 0;
    let (mut original_total, mut patched_total) = (0usize, 0usize);
    for path in fixtures("gpx")? {
        let name = path.display().to_string();
        let data = fs::read(&path)?;
        let wanted = new_values(format);
        let patched = patch_metadata(format, &data, &wanted)?;
        assert_eq!(read_metadata(format, &patched)?, wanted, "{name}");
        check_gpif_song(format, &data, &patched, &name)?;

        let before = read_gpx_files(&data)?;
        let after = read_gpx_files(&patched)?;
        assert_eq!(before.len(), after.len(), "{name}: every file kept");
        for (old, new) in before.iter().zip(&after) {
            assert_eq!(old.name, new.name, "{name}");
            if old.name == "score.gpif" {
                let old_xml = std::str::from_utf8(&old.data)?;
                let new_xml = std::str::from_utf8(&new.data)?;
                assert_eq!(outside_score(old_xml)?, outside_score(new_xml)?, "{name}");
            } else {
                assert!(old.data == new.data, "{name}: {} unchanged", old.name);
            }
        }
        original_total += data.len();
        patched_total += patched.len();
        checked += 1;
    }
    assert!(checked > 70, "only {checked} .gpx files");
    // Real compression: edited files are no bigger than Guitar Pro's (about
    // half, measured on test/).
    assert!(
        patched_total < original_total,
        "edited .gpx files grew from {original_total} to {patched_total} bytes"
    );
    Ok(())
}

const GPIF_WITHOUT_ARTIST: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<GPIF>\n<Score>\n<Title><![CDATA[Song]]></Title>\n<Music><![CDATA[Joe]]></Music>\n<WordsAndMusic><![CDATA[Joe]]></WordsAndMusic>\n<Notices />\n<ScoreZoom>1</ScoreZoom>\n</Score>\n<Tracks><Track><Name><![CDATA[Title]]></Name></Track></Tracks>\n</GPIF>\n";

fn gp_archive(xml: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("VERSION", options)?;
    writer.write_all(b"7.0")?;
    writer.start_file("Content/score.gpif", options)?;
    writer.write_all(xml.as_bytes())?;
    Ok(writer.finish()?.into_inner())
}

fn gpif_of(data: &[u8]) -> Result<String, Box<dyn Error>> {
    let entries = zip_entries(data)?;
    let (_, _, content) = entries
        .into_iter()
        .find(|(name, _, _)| name == "Content/score.gpif")
        .ok_or("no score.gpif")?;
    Ok(String::from_utf8(content)?)
}

#[test]
fn gpif_adds_missing_elements_and_follows_words_and_music() -> TestResult {
    let data = gp_archive(GPIF_WITHOUT_ARTIST)?;
    let changes = values(&[
        (MetadataField::Artist, "The Band"),
        (MetadataField::Music, "Jane"),
        (MetadataField::Notice, "one\ntwo"),
        (MetadataField::Title, "a]]>b & <c>"),
    ]);
    let patched = patch_metadata(PatchFormat::Gp, &data, &changes)?;
    let xml = gpif_of(&patched)?;
    assert!(
        xml.contains("<WordsAndMusic><![CDATA[Jane]]></WordsAndMusic>\n<Notices><![CDATA[one\ntwo]]></Notices>\n<Artist><![CDATA[The Band]]></Artist>\n<ScoreZoom>"),
        "{xml}"
    );
    // The track named "Title" outside <Score> is untouched.
    assert!(xml.contains("<Name><![CDATA[Title]]></Name>"));
    let read = read_metadata(PatchFormat::Gp, &patched)?;
    for (field, value) in &changes {
        assert_eq!(&read[field], value);
    }

    // WordsAndMusic that differs from the music isn't touched.
    let other = GPIF_WITHOUT_ARTIST.replace(
        "<WordsAndMusic><![CDATA[Joe]]>",
        "<WordsAndMusic><![CDATA[Joe & Ann]]>",
    );
    let patched = patch_metadata(
        PatchFormat::Gp,
        &gp_archive(&other)?,
        &values(&[(MetadataField::Music, "Jane")]),
    )?;
    assert!(gpif_of(&patched)?.contains("<WordsAndMusic><![CDATA[Joe & Ann]]>"));
    Ok(())
}

#[test]
fn bcfz_compression_round_trips_and_shrinks() -> TestResult {
    let mut samples: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![7],
        vec![0; 100_000],
        b"abcabcabcabcabcabcabd".repeat(50),
        // Pseudo-random bytes: nothing to compress.
        (0u32..5000)
            .map(|index| (index.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect(),
    ];
    // A real container's raw content.
    let gpx = fs::read("../test/accent.gpx")?;
    let files = read_gpx_files(&gpx)?;
    let entries: Vec<(&str, &[u8])> = files
        .iter()
        .map(|file| (file.name.as_str(), file.data.as_slice()))
        .collect();
    let raw = crate::io::gpx::pack_bcfs_files(&entries)?;
    samples.push(raw.clone());

    for sample in &samples {
        // Read back through the .gpx reader's decompressor.
        let decoded = decompress_bcfz(&compress_bcfz(sample))?;
        assert!(decoded == *sample, "{} bytes", sample.len());
    }
    let compressed = compress_bcfz(&raw);
    assert!(
        compressed.len() * 4 < raw.len(),
        "{} → {}",
        raw.len(),
        compressed.len()
    );
    assert!(compress_bcfz(&vec![0; 100_000]).len() < 200);
    Ok(())
}

// ---------------------------------------------------------------------------
// MSCZ
// ---------------------------------------------------------------------------

#[test]
fn mscz_samples_get_the_new_values() -> TestResult {
    let format = PatchFormat::Mscz;
    for path in fixtures("mscz")? {
        let name = path.display().to_string();
        let data = fs::read(&path)?;
        let wanted = new_values(format);
        let patched = patch_metadata(format, &data, &wanted)?;
        assert_eq!(read_metadata(format, &patched)?, wanted, "{name}");

        let file = crate::io::mscz::read_mscz_bytes(&patched)?;
        let metadata = crate::convert::mscz::mscx_to_loaded_score(&file.mscx)
            .score
            .score
            .metadata;
        assert_eq!(metadata.title, wanted[&MetadataField::Title], "{name}");
        assert_eq!(metadata.artist.as_deref(), Some("New artist é"), "{name}");
        assert_eq!(metadata.album.as_deref(), Some("New album é"), "{name}");
        assert_eq!(metadata.composer.as_deref(), Some("New music é"), "{name}");
        assert_eq!(metadata.lyricist.as_deref(), Some("New words é"), "{name}");

        let before = zip_entries(&data)?;
        let after = zip_entries(&patched)?;
        assert_eq!(before.len(), after.len(), "{name}");
        for ((old_name, old_raw, _), (new_name, new_raw, _)) in before.iter().zip(&after) {
            assert_eq!(old_name, new_name, "{name}");
            if !old_name.ends_with(".mscx") {
                assert!(old_raw == new_raw, "{name}: {old_name} copied raw");
            }
        }
    }
    Ok(())
}

const MAIN_MSCX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.40">
  <Score>
    <metaTag name="composer">Old Composer</metaTag>
    <metaTag name="workTitle">Old &amp; Title</metaTag>
    <Staff id="1">
      <VBox>
        <Text>
          <style>title</style>
          <text>Old &amp; Title</text>
          </Text>
        <Text>
          <style>subtitle</style>
          <text><b>Old &amp; Title</b></text>
          </Text>
        <Text>
          <style>composer</style>
          <text>Old Composer</text>
          </Text>
        </VBox>
      <Measure>
        <voice>
          <Lyrics><text>Old &amp; Title</text></Lyrics>
          </voice>
        </Measure>
      </Staff>
    </Score>
  </museScore>
"#;

const PART_MSCX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.40">
  <Score>
    <metaTag name="workTitle">Old &amp; Title</metaTag>
    <Staff id="1">
      <VBox>
        <Text>
          <style>Title</style>
          <text>Old &amp; Title</text>
          </Text>
        </VBox>
      </Staff>
    </Score>
  </museScore>
"#;

fn mscz_archive() -> Result<Vec<u8>, Box<dyn Error>> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("META-INF/container.xml", options)?;
    writer.write_all(
        br#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="song.mscx"/></rootfiles></container>"#,
    )?;
    writer.start_file("Excerpts/Guitar/Guitar.mscx", options)?;
    writer.write_all(PART_MSCX.as_bytes())?;
    writer.start_file("song.mscx", options)?;
    writer.write_all(MAIN_MSCX.as_bytes())?;
    Ok(writer.finish()?.into_inner())
}

fn mscz_entry(data: &[u8], wanted: &str) -> Result<String, Box<dyn Error>> {
    let entries = zip_entries(data)?;
    let (_, _, content) = entries
        .into_iter()
        .find(|(name, _, _)| name == wanted)
        .ok_or("missing entry")?;
    Ok(String::from_utf8(content)?)
}

#[test]
fn mscz_page_texts_and_parts_follow_exact_old_values() -> TestResult {
    let data = mscz_archive()?;
    let changes = values(&[
        (MetadataField::Title, "New <Title>"),
        (MetadataField::Music, "New Composer"),
        (MetadataField::Artist, "The Band"),
    ]);
    let patched = patch_metadata(PatchFormat::Mscz, &data, &changes)?;

    let main = mscz_entry(&patched, "song.mscx")?;
    assert!(main.contains(r#"<metaTag name="workTitle">New &lt;Title&gt;</metaTag>"#));
    assert!(main.contains(r#"<metaTag name="composer">New Composer</metaTag>"#));
    // The missing tag is added after the last one, same indentation.
    assert!(main.contains(
        "<metaTag name=\"workTitle\">New &lt;Title&gt;</metaTag>\n    <metaTag name=\"artist\">The Band</metaTag>\n"
    ));
    assert!(main.contains("<style>title</style>\n          <text>New &lt;Title&gt;</text>"));
    assert!(main.contains("<text>New Composer</text>"));
    // Formatted text and lyrics are left alone.
    assert!(main.contains("<text><b>Old &amp; Title</b></text>"));
    assert!(main.contains("<Lyrics><text>Old &amp; Title</text></Lyrics>"));

    let part = mscz_entry(&patched, "Excerpts/Guitar/Guitar.mscx")?;
    assert!(part.contains(r#"<metaTag name="workTitle">New &lt;Title&gt;</metaTag>"#));
    assert!(part.contains("<text>New &lt;Title&gt;</text>"), "{part}");
    // A part only gets the tags it has.
    assert!(!part.contains("artist"));

    let read = read_metadata(PatchFormat::Mscz, &patched)?;
    assert_eq!(read[&MetadataField::Title], "New <Title>");
    assert_eq!(read[&MetadataField::Artist], "The Band");
    assert_eq!(read[&MetadataField::Words], "");
    Ok(())
}

#[test]
fn mscz_title_falls_back_to_the_movement_title() -> TestResult {
    let main = MAIN_MSCX
        .replace(
            r#"<metaTag name="workTitle">Old &amp; Title</metaTag>"#,
            r#"<metaTag name="workTitle"/><metaTag name="movementTitle">Old &amp; Title</metaTag>"#,
        )
        .replace("<museScore", "<!-- only the main score -->\n<museScore");
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("song.mscx", zip::write::SimpleFileOptions::default())?;
    writer.write_all(main.as_bytes())?;
    let data = writer.finish()?.into_inner();

    assert_eq!(
        read_metadata(PatchFormat::Mscz, &data)?[&MetadataField::Title],
        "Old & Title"
    );
    let patched = patch_metadata(
        PatchFormat::Mscz,
        &data,
        &values(&[(MetadataField::Title, "Renamed")]),
    )?;
    let xml = mscz_entry(&patched, "song.mscx")?;
    assert!(xml.contains(r#"<metaTag name="workTitle">Renamed</metaTag>"#));
    assert!(xml.contains("<style>title</style>\n          <text>Renamed</text>"));
    Ok(())
}

#[test]
fn formats_fields_and_messages() {
    for (extension, label) in [
        ("gp3", "GP3"),
        ("GP4", "GP4"),
        ("gp5", "GP5"),
        ("gpx", "GPX"),
        ("gp", "GP"),
        ("Mscz", "MSCZ"),
    ] {
        let format = PatchFormat::from_extension(extension);
        assert_eq!(format.map(PatchFormat::label), Some(label), "{extension}");
    }
    assert_eq!(PatchFormat::from_extension("xml"), None);

    let names: Vec<String> = MetadataField::ALL.iter().map(ToString::to_string).collect();
    assert_eq!(
        names,
        [
            "title",
            "subtitle",
            "artist",
            "album",
            "music",
            "words",
            "copyright",
            "tabber",
            "instructions",
            "notice"
        ]
    );
    assert!(!PatchFormat::Gp4.supports(MetadataField::Words));
    assert!(PatchFormat::Gp5.supports(MetadataField::Words));
    assert!(!PatchFormat::Mscz.supports(MetadataField::Notice));
    assert_eq!(PatchFormat::Gpx.supported_fields().len(), 10);

    let message = MetadataError::UnencodableCharacter {
        format: PatchFormat::Gp5,
        field: MetadataField::Artist,
        character: 'ő',
    }
    .to_string();
    assert_eq!(message, "GP5 files can't store the character 'ő' (artist)");
    let message = MetadataError::TooLong {
        format: PatchFormat::Gp3,
        field: MetadataField::Title,
        length: 300,
        max: 255,
    }
    .to_string();
    assert_eq!(
        message,
        "the title is too long for GP3 files (300 bytes, at most 255)"
    );
    let message = MetadataError::UnsupportedField {
        format: PatchFormat::Mscz,
        field: MetadataField::Tabber,
    }
    .to_string();
    assert_eq!(message, "MSCZ files have no tabber field");
}
