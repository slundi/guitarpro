//! MPEG audio Layer III frames: an mp3's exact duration and whether its
//! bitrate varies. Headers alone lie (a VBR file without a Xing header gets
//! a duration guessed from its first frame), so every frame is counted.

/// One frame: where it is and what its header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub offset: usize,
    pub length: usize,
    /// kbit/s.
    pub bitrate: u16,
    pub sample_rate: u32,
    pub samples: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mp3Info {
    pub duration_ms: u32,
    pub vbr: bool,
}

/// A variable file has more frames than this off its usual bitrate (a CBR
/// one may start with an odd header frame or two).
const ODD_FRAMES_ALLOWED: usize = 4;

/// Bytes without a frame after which the search gives up.
const MAX_JUNK: usize = 1 << 20;

const BITRATES_V1: [u16; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];
const BITRATES_V2: [u16; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

/// The frame whose header starts at `offset`; free-format and other layers
/// aren't frames here.
fn frame_at(bytes: &[u8], offset: usize) -> Option<Frame> {
    let header = bytes.get(offset..offset.checked_add(4)?)?;
    if header[0] != 0xFF || header[1] & 0xE0 != 0xE0 {
        return None;
    }
    // 3: MPEG-1, 2: MPEG-2, 0: MPEG-2.5.
    let version = (header[1] >> 3) & 0x03;
    if version == 1 || (header[1] >> 1) & 0x03 != 1 {
        return None;
    }
    let bitrates = if version == 3 {
        BITRATES_V1
    } else {
        BITRATES_V2
    };
    let bitrate = *bitrates.get(usize::from(header[2] >> 4))?;
    let rate_index = usize::from((header[2] >> 2) & 0x03);
    let divider = match version {
        3 => 1,
        2 => 2,
        _ => 4,
    };
    let sample_rate = [44_100u32, 48_000, 32_000].get(rate_index)? / divider;
    if bitrate == 0 {
        return None;
    }
    let samples: u16 = if version == 3 { 1152 } else { 576 };
    let padding = usize::from((header[2] >> 1) & 0x01);
    let length = usize::from(samples / 8) * usize::from(bitrate) * 1000
        / usize::try_from(sample_rate).ok()?
        + padding;
    Some(Frame {
        offset,
        length,
        bitrate,
        sample_rate,
        samples,
    })
}

/// Where the audio starts: after the ID3v2 tags.
fn after_id3(bytes: &[u8]) -> usize {
    let mut offset = 0;
    while let Some(header) = bytes.get(offset..offset + 10)
        && header.starts_with(b"ID3")
    {
        let size = header[6..10]
            .iter()
            .fold(0usize, |size, byte| (size << 7) | usize::from(byte & 0x7F));
        let footer = if header[5] & 0x10 != 0 { 10 } else { 0 };
        offset += 10 + size + footer;
    }
    offset
}

/// Every frame in order, junk between them skipped. After junk, a header
/// only counts when another frame (or the end) follows it.
pub fn frames(bytes: &[u8]) -> impl Iterator<Item = Frame> + '_ {
    let mut offset = after_id3(bytes);
    let mut junk = 0;
    std::iter::from_fn(move || {
        while offset < bytes.len() && junk <= MAX_JUNK {
            if let Some(frame) = frame_at(bytes, offset) {
                let end = offset + frame.length;
                let confirmed = junk == 0 || end >= bytes.len() || frame_at(bytes, end).is_some();
                if confirmed && end <= bytes.len() {
                    offset = end;
                    junk = 0;
                    return Some(frame);
                }
            }
            offset += 1;
            junk += 1;
        }
        None
    })
}

/// Whether the frame only describes the file (Xing / Info / VBRI): no sound.
pub(super) fn is_header_frame(bytes: &[u8], frame: &Frame) -> bool {
    let data = &bytes[frame.offset..frame.offset + frame.length];
    // Xing and Info follow the side information (9 to 32 bytes), VBRI is
    // always 32 bytes after the header.
    let start = &data[..data.len().min(44)];
    start
        .windows(4)
        .any(|tag| tag == b"Xing" || tag == b"Info" || tag == b"VBRI")
}

/// The duration and bitrate kind of an mp3; `None` without a Layer III
/// frame.
pub fn inspect(bytes: &[u8]) -> Option<Mp3Info> {
    let mut seconds = 0.0;
    let mut bitrates = std::collections::HashMap::<u16, usize>::new();
    let mut count = 0usize;
    for (number, frame) in frames(bytes).enumerate() {
        if number == 0 && is_header_frame(bytes, &frame) {
            continue;
        }
        seconds += f64::from(frame.samples) / f64::from(frame.sample_rate);
        *bitrates.entry(frame.bitrate).or_default() += 1;
        count += 1;
    }
    let usual = bitrates.values().copied().max()?;
    Some(Mp3Info {
        duration_ms: (seconds * 1000.0).round() as u32,
        vbr: count - usual > ODD_FRAMES_ALLOWED,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A silent MPEG-1 frame at 44.1 kHz: index 9 is 128 kbit/s, 5 is 64.
    pub(crate) fn frame(bitrate_index: u8) -> Vec<u8> {
        let header = [0xFF, 0xFB, bitrate_index << 4, 0x00];
        let length = 144 * usize::from(BITRATES_V1[usize::from(bitrate_index)]) * 1000 / 44_100;
        let mut bytes = vec![0; length];
        bytes[..4].copy_from_slice(&header);
        bytes
    }

    fn stream(indexes: impl IntoIterator<Item = u8>) -> Vec<u8> {
        indexes.into_iter().flat_map(frame).collect()
    }

    #[test]
    fn a_constant_file_is_timed_by_its_frames() {
        let info = inspect(&stream([9; 1000]));
        assert_eq!(
            info,
            Some(Mp3Info {
                duration_ms: 26_122,
                vbr: false
            })
        );
    }

    #[test]
    fn a_varying_bitrate_is_seen_without_a_xing_header() {
        let info = inspect(&stream([5; 500].into_iter().chain([9; 500])));
        assert_eq!(
            info.map(|info| (info.duration_ms, info.vbr)),
            Some((26_122, true))
        );
    }

    #[test]
    fn a_few_odd_frames_stay_constant() {
        let info = inspect(&stream([5; 4].into_iter().chain([9; 100])));
        assert_eq!(info.map(|info| info.vbr), Some(false));
    }

    #[test]
    fn tags_junk_and_the_header_frame_are_not_counted() {
        let mut bytes = b"ID3\x04\x00\x00\x00\x00\x00\x05".to_vec();
        // Inside the tag: looks like a frame, isn't audio.
        bytes.extend([0xFF, 0xFB, 0x90, 0x00, 0x00]);
        let mut header = frame(5);
        header[36..40].copy_from_slice(b"Info");
        bytes.extend(header);
        bytes.extend(stream([9; 10]));
        bytes.extend([0xFF, 0x00, 0x12]);
        bytes.extend(stream([9; 10]));
        bytes.extend(b"TAG and the rest of an ID3v1 tag");
        assert_eq!(frames(&bytes).count(), 21);
        assert_eq!(inspect(&bytes).map(|info| info.duration_ms), Some(522));
    }

    #[test]
    fn not_an_mp3() {
        assert_eq!(inspect(b"RIFF....WAVE"), None);
        assert_eq!(inspect(&[]), None);
    }
}
