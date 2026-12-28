//! A VBR mp3 as an MP4 (Roadmap-audio-sync phase 2). Browsers guess where a
//! time is in such a file, seconds off; an MP4 has a table of every frame.
//! Nothing is re-encoded or written: [`Wrapped`] is a header built in memory
//! followed by a byte range of the file.

use super::mp3::{self, Frame};

/// What an MPEG layer III decoder adds before the first sample.
const DECODER_DELAY: u64 = 529;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrapped {
    /// `ftyp`, `moov` and the header of `mdat`.
    pub header: Vec<u8>,
    /// Where in the mp3 the media data starts, and how long it is.
    pub start: u64,
    pub length: u64,
}

impl Wrapped {
    pub fn total(&self) -> u64 {
        self.header.len() as u64 + self.length
    }
}

/// The silence the encoder put before and after the sound, as a LAME (or
/// ffmpeg) tag of the header frame says.
fn gap(frame: &[u8]) -> Option<(u64, u64)> {
    let tag = frame
        .windows(4)
        .take(44)
        .position(|window| window == b"Xing" || window == b"Info")?;
    let flags = u32::from_be_bytes(frame.get(tag + 4..tag + 8)?.try_into().ok()?);
    let optional = [(1, 4), (2, 4), (4, 100), (8, 4)];
    let lame = tag
        + 8
        + optional
            .iter()
            .filter(|(flag, _)| flags & flag != 0)
            .map(|(_, size)| size)
            .sum::<usize>();
    let encoder = frame.get(lame..lame + 4)?;
    if ![b"LAME", b"Lavf", b"Lavc"]
        .iter()
        .any(|name| encoder == *name)
    {
        return None;
    }
    let packed = frame.get(lame + 21..lame + 24)?;
    let delay = (u64::from(packed[0]) << 4) | u64::from(packed[1] >> 4);
    let padding = (u64::from(packed[1] & 0x0F) << 8) | u64::from(packed[2]);
    Some((delay, padding))
}

/// A box: its size, its name, its content.
fn atom(name: &[u8; 4], content: &[&[u8]]) -> Vec<u8> {
    let size = 8 + content.iter().map(|part| part.len()).sum::<usize>();
    let mut bytes = Vec::with_capacity(size);
    bytes.extend(u32::try_from(size).unwrap_or(u32::MAX).to_be_bytes());
    bytes.extend(name);
    for part in content {
        bytes.extend_from_slice(part);
    }
    bytes
}

fn words(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_be_bytes())
        .collect()
}

/// The identity transformation of `mvhd` and `tkhd`.
const MATRIX: [u32; 9] = [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000];

struct Stream<'a> {
    frames: &'a [Frame],
    rate: u32,
    channels: u16,
    /// Samples of all frames, those skipped before the sound, and those
    /// played.
    samples: u32,
    skip: u32,
    played: u32,
}

/// The `esds` box: MP3 by its object type, MPEG-1 or MPEG-2.
fn esds(stream: &Stream<'_>) -> Vec<u8> {
    let object = if stream.rate >= 32_000 { 0x6B } else { 0x69 };
    let peak = stream
        .frames
        .iter()
        .map(|frame| u32::from(frame.bitrate))
        .max()
        .unwrap_or(0)
        * 1000;
    // ES descriptor { id, flags, decoder config { … }, SL config { 2 } }.
    let mut content = vec![
        0, 0, 0, 0, 0x03, 21, 0, 0, 0, 0x04, 13, object, 0x15, 0, 0, 0,
    ];
    content.extend(words(&[peak, peak]));
    content.extend([0x06, 1, 0x02]);
    atom(b"esds", &[&content])
}

fn sample_table(stream: &Stream<'_>, offsets: &[u32]) -> Vec<u8> {
    let count = u32::try_from(stream.frames.len()).unwrap_or(u32::MAX);
    let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1];
    entry.extend([0; 8]);
    entry.extend(stream.channels.to_be_bytes());
    entry.extend(16u16.to_be_bytes());
    entry.extend([0; 4]);
    entry.extend((stream.rate << 16).to_be_bytes());
    let mp4a = atom(b"mp4a", &[&entry, &esds(stream)]);
    let per_frame = stream.frames.first().map_or(0, |frame| frame.samples);
    let mut sizes = words(&[0, 0, count]);
    for frame in stream.frames {
        sizes.extend(u32::try_from(frame.length).unwrap_or(0).to_be_bytes());
    }
    let mut chunks = words(&[0, count]);
    chunks.extend(words(offsets));
    atom(
        b"stbl",
        &[
            &atom(b"stsd", &[&words(&[0, 1]), &mp4a]),
            &atom(b"stts", &[&words(&[0, 1, count, u32::from(per_frame)])]),
            // One sample a chunk: the file may have junk between frames.
            &atom(b"stsc", &[&words(&[0, 1, 1, 1, 1])]),
            &atom(b"stsz", &[&sizes]),
            &atom(b"stco", &[&chunks]),
        ],
    )
}

/// The `moov` box, its chunk offsets given. Times are counted in samples.
fn movie(stream: &Stream<'_>, offsets: &[u32]) -> Vec<u8> {
    let (rate, played) = (stream.rate, stream.played);
    let mut mvhd = words(&[0, 0, 0, rate, played, 0x1_0000]);
    mvhd.extend([0x01, 0x00]);
    mvhd.extend([0; 10]);
    mvhd.extend(words(&MATRIX));
    mvhd.extend(words(&[0, 0, 0, 0, 0, 0, 2]));
    // Flags: enabled, in the movie and in the preview.
    let mut tkhd = words(&[7, 0, 0, 1, 0, played, 0, 0, 0]);
    tkhd.extend([0x01, 0x00, 0, 0]);
    tkhd.extend(words(&MATRIX));
    tkhd.extend(words(&[0, 0]));
    let elst = atom(b"elst", &[&words(&[0, 1, played, stream.skip, 0x1_0000])]);
    let mut mdhd = words(&[0, 0, 0, rate, stream.samples]);
    // Language "und".
    mdhd.extend([0x55, 0xC4, 0, 0]);
    let mut hdlr = words(&[0, 0]);
    hdlr.extend(b"soun");
    hdlr.extend([0; 13]);
    let url = atom(b"url ", &[&words(&[1])]);
    let minf = atom(
        b"minf",
        &[
            &atom(b"smhd", &[&words(&[0, 0])]),
            &atom(b"dinf", &[&atom(b"dref", &[&words(&[0, 1]), &url])]),
            &sample_table(stream, offsets),
        ],
    );
    let trak = atom(
        b"trak",
        &[
            &atom(b"tkhd", &[&tkhd]),
            &atom(b"edts", &[&elst]),
            &atom(
                b"mdia",
                &[&atom(b"mdhd", &[&mdhd]), &atom(b"hdlr", &[&hdlr]), &minf],
            ),
        ],
    );
    atom(b"moov", &[&atom(b"mvhd", &[&mvhd]), &trak])
}

/// `bytes`, an mp3, as an MP4; `None` without a Layer III frame or past
/// what 32 bits can point to.
pub fn wrap(bytes: &[u8]) -> Option<Wrapped> {
    let mut all: Vec<Frame> = mp3::frames(bytes).collect();
    let mut silence = None;
    if let Some(first) = all.first().copied()
        && mp3::is_header_frame(bytes, &first)
    {
        silence = gap(&bytes[first.offset..first.offset + first.length]);
        all.remove(0);
    }
    let first = *all.first()?;
    // One stream has one rate: a stray frame of another is left out.
    all.retain(|frame| frame.sample_rate == first.sample_rate && frame.samples == first.samples);
    let last = all.last()?;
    let start = first.offset;
    let length = last.offset + last.length - start;
    let samples = u32::try_from(all.len() * usize::from(first.samples)).ok()?;
    let (skip, trim) = silence.map_or((0, 0), |(delay, padding)| {
        (delay + DECODER_DELAY, padding.saturating_sub(DECODER_DELAY))
    });
    let skip = u32::try_from(skip).ok()?;
    let played = samples
        .saturating_sub(skip)
        .saturating_sub(u32::try_from(trim).ok()?);
    let mono = bytes.get(first.offset + 3)? >> 6 == 3;
    let stream = Stream {
        frames: &all,
        rate: first.sample_rate,
        channels: if mono { 1 } else { 2 },
        samples,
        skip,
        played,
    };
    let mut brands = b"isom".to_vec();
    brands.extend(words(&[0x200]));
    brands.extend(b"isommp41");
    let ftyp = atom(b"ftyp", &[&brands]);

    // The offsets depend on the header's size, which they don't change.
    let zeros = vec![0; all.len()];
    let before = ftyp.len() + movie(&stream, &zeros).len() + 8;
    let offsets = all
        .iter()
        .map(|frame| u32::try_from(before + frame.offset - start).ok())
        .collect::<Option<Vec<_>>>()?;
    let mut header = ftyp;
    header.extend(movie(&stream, &offsets));
    header.extend(u32::try_from(length.checked_add(8)?).ok()?.to_be_bytes());
    header.extend(b"mdat");
    Some(Wrapped {
        header,
        start: start as u64,
        length: length as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::audio::mp3::tests::frame;

    /// The content of the first box found by `path`.
    fn find<'a>(mut bytes: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
        for name in path {
            loop {
                let size = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
                if &bytes.get(4..8)? == name {
                    bytes = bytes.get(8..size.min(bytes.len()))?;
                    break;
                }
                bytes = bytes.get(size.max(8)..)?;
            }
        }
        Some(bytes)
    }

    fn word(bytes: &[u8], index: usize) -> u32 {
        let start = index * 4;
        u32::from_be_bytes(bytes[start..start + 4].try_into().unwrap_or_default())
    }

    const STBL: [&[u8; 4]; 5] = [b"moov", b"trak", b"mdia", b"minf", b"stbl"];

    #[test]
    fn every_frame_is_listed_where_it_is() {
        // Junk between the frames, an ID3v1 tag after.
        let mut file = frame(5);
        file.extend([1, 2, 3]);
        file.extend(frame(9));
        file.extend(frame(5));
        file.extend(b"TAG.....");
        let wrapped = wrap(&file).unwrap_or_else(|| panic!("not wrapped"));
        assert_eq!(wrapped.start, 0);
        assert_eq!(
            wrapped.length,
            (frame(5).len() * 2 + frame(9).len() + 3) as u64
        );
        assert_eq!(
            wrapped.total(),
            wrapped.header.len() as u64 + wrapped.length
        );

        let whole: Vec<u8> = [
            wrapped.header.clone(),
            file[..wrapped.length as usize].to_vec(),
        ]
        .concat();
        let table = find(&whole, &STBL).unwrap_or_default();
        let sizes = find(table, &[b"stsz"]).unwrap_or_default();
        let offsets = find(table, &[b"stco"]).unwrap_or_default();
        assert_eq!((word(sizes, 2), word(offsets, 1)), (3, 3));
        for (index, original) in [frame(5), frame(9), frame(5)].iter().enumerate() {
            let at = word(offsets, 2 + index) as usize;
            let size = word(sizes, 3 + index) as usize;
            assert_eq!(&whole[at..at + size], original.as_slice(), "frame {index}");
        }
        // No LAME tag: nothing skipped.
        let elst = find(&whole, &[b"moov", b"trak", b"edts", b"elst"]).unwrap_or_default();
        assert_eq!((word(elst, 2), word(elst, 3)), (3 * 1152, 0));
    }

    #[test]
    fn the_encoder_delay_is_skipped() {
        let mut header = frame(9);
        header[36..40].copy_from_slice(b"Info");
        // No optional field, then the encoder; delay 576, padding 1000.
        header[44..48].copy_from_slice(b"LAME");
        header[65..68].copy_from_slice(&[0x24, 0x03, 0xE8]);
        let mut file = header.clone();
        for _ in 0..10 {
            file.extend(frame(9));
        }
        let wrapped = wrap(&file).unwrap_or_else(|| panic!("not wrapped"));
        assert_eq!(wrapped.start, header.len() as u64);
        let elst = find(&wrapped.header, &[b"moov", b"trak", b"edts", b"elst"]).unwrap_or_default();
        assert_eq!(word(elst, 3), 576 + 529);
        assert_eq!(word(elst, 2), 10 * 1152 - (576 + 529) - (1000 - 529));
    }

    #[test]
    fn not_an_mp3_is_not_wrapped() {
        assert_eq!(wrap(b"fLaC and more"), None);
    }
}
