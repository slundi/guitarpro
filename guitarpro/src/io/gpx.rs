use crate::error::GpResult;
use crate::io::gpif::Gpif;
use quick_xml::de::from_str;
use std::io::Cursor;
use zip::ZipArchive;

// ---------------------------------------------------------------------------
// GP6 (.gpx) BCFZ writer
// ---------------------------------------------------------------------------

/// Bit-level writer (MSB-first within each byte, matching `BitStream` read order).
struct BitWriter {
    data: Vec<u8>,
    current: u8,
    used: u8, // bits filled (0-7), bit 7 is written first
}

impl BitWriter {
    fn new() -> Self {
        BitWriter {
            data: Vec::new(),
            current: 0,
            used: 0,
        }
    }

    fn write_bit(&mut self, bit: u8) {
        let shift = 7 - self.used;
        self.current |= (bit & 1) << shift;
        self.used += 1;
        if self.used == 8 {
            self.data.push(self.current);
            self.current = 0;
            self.used = 0;
        }
    }

    /// Write `count` bits MSB-first (matches `read_bits`).
    fn write_bits_msb(&mut self, value: u32, count: usize) {
        for i in (0..count).rev() {
            self.write_bit(((value >> i) & 1) as u8);
        }
    }

    /// Write `count` bits LSB-first (matches `read_bits_reversed`).
    fn write_bits_lsb(&mut self, value: u32, count: usize) {
        for i in 0..count {
            self.write_bit(((value >> i) & 1) as u8);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.used > 0 {
            self.data.push(self.current);
        }
        self.data
    }
}

/// A back-reference stores its offset and length with one shared bit width,
/// given in a 4-bit field: at most 15 bits each.
const MAX_REFERENCE_BITS: u32 = 15;
/// Longest offset or length a back-reference can hold.
const MAX_REFERENCE: usize = (1 << MAX_REFERENCE_BITS) - 1;
/// Shortest repeat worth looking up (the hash covers this many bytes).
const MIN_MATCH: usize = 4;
const HASH_BITS: u32 = 16;
/// How many earlier positions with the same hash are tried per byte.
const MAX_CHAIN: usize = 48;
/// Marks "no earlier position" in the match finder's chains.
const NO_POSITION: usize = usize::MAX;

/// Hash chains over the input: for each position, the previous position
/// whose next [`MIN_MATCH`] bytes hash the same.
struct MatchFinder<'a> {
    data: &'a [u8],
    head: Vec<usize>,
    previous: Vec<usize>,
}

impl<'a> MatchFinder<'a> {
    fn new(data: &'a [u8]) -> Self {
        MatchFinder {
            data,
            head: vec![NO_POSITION; 1 << HASH_BITS],
            previous: vec![NO_POSITION; data.len()],
        }
    }

    fn hash(&self, position: usize) -> Option<usize> {
        let window = self.data.get(position..position + MIN_MATCH)?;
        let word = u32::from_le_bytes([window[0], window[1], window[2], window[3]]);
        Some((word.wrapping_mul(2_654_435_761) >> (32 - HASH_BITS)) as usize)
    }

    fn insert(&mut self, position: usize) {
        if let Some(key) = self.hash(position) {
            self.previous[position] = self.head[key];
            self.head[key] = position;
        }
    }

    /// The longest earlier repeat of the bytes at `position`, as
    /// `(offset back, length)`. The repeat never runs past `position`
    /// (length ≤ offset): Guitar Pro and alphaTab copy at most `offset`
    /// bytes of a back-reference, so an overlapping one (a run of zeros at
    /// offset 1) would come out short there.
    fn longest(&self, position: usize) -> Option<(usize, usize)> {
        let key = self.hash(position)?;
        let limit = (self.data.len() - position).min(MAX_REFERENCE);
        let mut best: Option<(usize, usize)> = None;
        let mut best_length = MIN_MATCH - 1;
        let mut candidate = self.head[key];
        let mut steps = 0;
        while candidate != NO_POSITION && steps < MAX_CHAIN {
            let offset = position - candidate;
            if offset > MAX_REFERENCE {
                break; // the chain only gets older
            }
            let reach = limit.min(offset);
            if reach > best_length
                && self.data[candidate + best_length] == self.data[position + best_length]
            {
                let length = self.common_length(candidate, position, reach);
                if length > best_length {
                    best_length = length;
                    best = Some((offset, length));
                    if length == limit {
                        break;
                    }
                }
            }
            candidate = self.previous[candidate];
            steps += 1;
        }
        // A repeat cut short by its own offset is periodic (a run of zeros):
        // the chain only holds the nearest positions, so double the offset
        // while the run fills it, each try reaching twice as far.
        if let Some((offset, length)) = best {
            let mut period = offset;
            let mut filled = length == offset;
            while filled && best_length < limit {
                period *= 2;
                if period > position.min(MAX_REFERENCE) {
                    break;
                }
                let reach = limit.min(period);
                let length = self.common_length(position - period, position, reach);
                if length > best_length {
                    best_length = length;
                    best = Some((period, length));
                }
                filled = length == period;
            }
        }
        best
    }

    /// How many bytes from `candidate` and `position` agree, at most `reach`.
    fn common_length(&self, candidate: usize, position: usize, reach: usize) -> usize {
        (0..reach)
            .take_while(|&index| self.data[candidate + index] == self.data[position + index])
            .count()
    }
}

/// Bits needed to write `value` (at least 1).
fn bit_width(value: usize) -> u32 {
    (usize::BITS - value.leading_zeros()).max(1)
}

/// Literal blocks: flag 0, count 1–3 (2 bits LSB-first), then the bytes.
fn write_literals(bits: &mut BitWriter, literals: &[u8]) {
    for chunk in literals.chunks(3) {
        bits.write_bit(0);
        bits.write_bits_lsb(chunk.len() as u32, 2);
        for &byte in chunk {
            bits.write_bits_msb(u32::from(byte), 8);
        }
    }
}

/// Encode `data` as a BCFZ stream: LZ77 back-references where a repeat is
/// cheaper than its bytes, literal blocks elsewhere. The layout is the one
/// [`decompress_bcfz`] reads (and Guitar Pro 6 writes):
///
/// * literal: flag `0`, count (2 bits LSB-first), bytes (8 bits MSB-first)
/// * back-reference: flag `1`, bit width `w` (4 bits MSB-first), offset and
///   length (`w` bits LSB-first each)
pub fn compress_bcfz(data: &[u8]) -> Vec<u8> {
    let mut bits = BitWriter::new();
    let mut finder = MatchFinder::new(data);
    let mut literals_start = 0;
    let mut position = 0;
    while position < data.len() {
        // A literal byte costs 9 bits (27 per block of 3).
        let repeat = finder.longest(position).filter(|&(offset, length)| {
            1 + 4 + 2 * bit_width(offset.max(length)) < 9 * length as u32
        });
        match repeat {
            Some((offset, length)) => {
                write_literals(&mut bits, &data[literals_start..position]);
                let width = bit_width(offset.max(length));
                bits.write_bit(1);
                bits.write_bits_msb(width, 4);
                bits.write_bits_lsb(offset as u32, width as usize);
                bits.write_bits_lsb(length as u32, width as usize);
                for covered in position..position + length {
                    finder.insert(covered);
                }
                position += length;
                literals_start = position;
            }
            None => {
                finder.insert(position);
                position += 1;
            }
        }
    }
    write_literals(&mut bits, &data[literals_start..]);
    let compressed = bits.finish();

    let mut out = Vec::with_capacity(8 + compressed.len());
    out.extend_from_slice(BCFZ_MAGIC);
    out.extend_from_slice(&i32::try_from(data.len()).unwrap_or(i32::MAX).to_le_bytes());
    out.extend(compressed);
    out
}

/// Offset of the block table in a directory entry.
const ENTRY_TABLE: usize = 0x94;
/// Most data sectors one directory entry can list: its block table runs to
/// the end of the entry's sector and ends with a zero.
const MAX_FILE_SECTORS: usize = (SECTOR_SIZE - ENTRY_TABLE) / 4 - 1;
/// Longest file name a directory entry holds (null-terminated in 128 bytes).
const MAX_NAME_BYTES: usize = 127;

/// Pack files into a BCFS virtual filesystem (the uncompressed content of a
/// BCFZ container).
///
/// Layout (after the 4-byte "BCFS" magic, all in 0x1000-byte sectors):
/// sector 0 blank (header), then per file its directory entry sector
/// followed by its data sectors. Refuses a name over 127 bytes or a file
/// larger than one entry's block table can list (~3.9 MB).
pub fn pack_bcfs_files(files: &[(&str, &[u8])]) -> GpResult<Vec<u8>> {
    let mut disk = vec![0u8; SECTOR_SIZE];
    for &(name, content) in files {
        let name_bytes = name.as_bytes();
        if name_bytes.len() > MAX_NAME_BYTES {
            return Err(crate::GpError::WriteError(format!(
                "BCFS file name too long: {name}"
            )));
        }
        let data_sectors = content.len().div_ceil(SECTOR_SIZE);
        if data_sectors > MAX_FILE_SECTORS {
            return Err(crate::GpError::WriteError(format!(
                "BCFS file {name} too large ({} bytes)",
                content.len()
            )));
        }
        let size = i32::try_from(content.len())
            .map_err(|_| crate::GpError::WriteError(format!("BCFS file {name} too large")))?;

        let entry = disk.len();
        let first_data_sector = entry / SECTOR_SIZE + 1;
        disk.resize(entry + (1 + data_sectors) * SECTOR_SIZE, 0);
        disk[entry..entry + 4].copy_from_slice(&2i32.to_le_bytes());
        disk[entry + 4..entry + 4 + name_bytes.len()].copy_from_slice(name_bytes);
        disk[entry + 0x8C..entry + 0x90].copy_from_slice(&size.to_le_bytes());
        for sector in 0..data_sectors {
            let slot = entry + ENTRY_TABLE + sector * 4;
            let index = i32::try_from(first_data_sector + sector)
                .map_err(|_| crate::GpError::WriteError("BCFS disk too large".to_string()))?;
            disk[slot..slot + 4].copy_from_slice(&index.to_le_bytes());
        }
        for (sector, chunk) in content.chunks(SECTOR_SIZE).enumerate() {
            let start = (first_data_sector + sector) * SECTOR_SIZE;
            disk[start..start + chunk.len()].copy_from_slice(chunk);
        }
    }

    let mut out = Vec::with_capacity(4 + disk.len());
    out.extend_from_slice(BCFS_MAGIC);
    out.extend(disk);
    Ok(out)
}

/// Pack a single file into a BCFS virtual filesystem. See
/// [`pack_bcfs_files`].
pub fn pack_bcfs(filename: &str, file_data: &[u8]) -> GpResult<Vec<u8>> {
    pack_bcfs_files(&[(filename, file_data)])
}

/// Serialize a `Song` to GP6 (.gpx) bytes.
pub fn write_gpx_bytes(song: &crate::model::legacy::song::Song) -> GpResult<Vec<u8>> {
    use crate::io::gpif_export::SongGpifExportOps;
    let xml = song.write_gpif_xml();
    let bcfs = pack_bcfs("score.gpif", xml.as_bytes())?;
    Ok(compress_bcfz(&bcfs))
}

/// Serialize a `Song` to GP7+ (.gp) bytes (ZIP archive with `Content/score.gpif`).
pub fn write_gp_bytes(song: &crate::model::legacy::song::Song) -> GpResult<Vec<u8>> {
    use crate::io::gpif_export::SongGpifExportOps;
    use std::io::Write as IoWrite;
    use zip::write::SimpleFileOptions;

    let xml = song.write_gpif_xml_gp7();
    let buf = Vec::new();
    let cursor = std::io::Cursor::new(buf);
    let mut zip = zip::ZipWriter::new(cursor);

    // Pin the archive timestamp to the DOS epoch instead of "now" so writing
    // the same `Song` twice yields identical bytes. Without this the ZIP
    // header carries the wall clock, which makes the output irreproducible
    // and the write→read→write round-trip test fail whenever the two writes
    // straddle a timestamp tick.
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    zip.start_file("Content/score.gpif", options)
        .map_err(|e| format!("Zip write error: {}", e))?;
    zip.write_all(xml.as_bytes())
        .map_err(|e| format!("Zip data write error: {}", e))?;

    let cursor = zip
        .finish()
        .map_err(|e| format!("Zip finish error: {}", e))?;
    Ok(cursor.into_inner())
}

/// Reads a .gp (GP7+) file which is a ZIP archive containing 'Content/score.gpif'.
pub fn read_gp(data: &[u8]) -> GpResult<Gpif> {
    Ok(read_gp_with_audio(data)?.0)
}

/// Reads a .gp (GP7+) file, returning the parsed GPIF plus any embedded
/// backing-track audio found under `Content/Assets/` (e.g. `*.mp3`).
///
/// GP8 files (declared via `<GPVersion>8.x</GPVersion>` in the GPIF; the ZIP
/// `VERSION` marker stays `7.0`) may bundle the original recording so the
/// score can be synchronized against it via `SyncPoint` automations. The audio
/// bytes are surfaced so the web server can serve them directly
/// (`/api/score/:id/audio`) and the CLI can extract them.
pub fn read_gp_with_audio(data: &[u8]) -> GpResult<(Gpif, Option<Vec<u8>>)> {
    use std::io::Read as _;

    let cursor = Cursor::new(data);
    let mut zip = ZipArchive::new(cursor).map_err(|e| format!("Zip error: {}", e))?;

    // Standard path for GP7 files
    let mut file = zip
        .by_name("Content/score.gpif")
        .map_err(|e| format!("Could not find score.gpif: {}", e))?;

    let mut contents = String::new();
    file.read_to_string(&mut contents)
        .map_err(|e| format!("Read error: {}", e))?;

    let gpif: Gpif = from_str(&contents).map_err(|e| format!("XML Parse error: {}", e))?;

    // Embedded backing track: first audio asset under Content/Assets/.
    // (zip entries can only be read once, so re-open the archive.)
    let mut audio: Option<Vec<u8>> = None;
    if let Ok(mut zip) = ZipArchive::new(Cursor::new(data)) {
        for i in 0..zip.len() {
            let Ok(mut entry) = zip.by_index(i) else {
                continue;
            };
            let Ok(name) = entry.name().map(|name| name.into_owned()) else {
                continue;
            };
            if name.starts_with("Content/Assets/") && name.ends_with(".mp3") {
                let mut buf = Vec::new();
                if entry.read_to_end(&mut buf).is_ok() {
                    audio = Some(buf);
                }
                break;
            }
        }
    }

    Ok((gpif, audio))
}

// ---------------------------------------------------------------------------
// GP6 (.gpx) BCFZ/BCFS container support
// ---------------------------------------------------------------------------

const BCFZ_MAGIC: &[u8; 4] = b"BCFZ";
const BCFS_MAGIC: &[u8; 4] = b"BCFS";
const SECTOR_SIZE: usize = 0x1000;

/// Bit-level reader for BCFZ decompression.
/// Reads bits MSB-first within each byte.
struct BitStream<'a> {
    data: &'a [u8],
    bit_position: usize,
}

impl<'a> BitStream<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitStream {
            data,
            bit_position: 0,
        }
    }

    fn byte_offset(&self) -> usize {
        self.bit_position / 8
    }

    fn is_eof(&self) -> bool {
        self.byte_offset() >= self.data.len()
    }

    /// Read a single bit (MSB-first within the current byte).
    fn read_bit(&mut self) -> u8 {
        let byte_index = self.bit_position / 8;
        let bit_index = 7 - (self.bit_position % 8);
        if byte_index >= self.data.len() {
            return 0;
        }
        self.bit_position += 1;
        (self.data[byte_index] >> bit_index) & 1
    }

    /// Read `count` bits, accumulated big-endian (MSB first).
    fn read_bits(&mut self, count: usize) -> u32 {
        let mut result: u32 = 0;
        for _ in 0..count {
            result = (result << 1) | self.read_bit() as u32;
        }
        result
    }

    /// Read `count` bits, accumulated little-endian (LSB first / "reversed").
    fn read_bits_reversed(&mut self, count: usize) -> u32 {
        let mut result: u32 = 0;
        for i in 0..count {
            result |= (self.read_bit() as u32) << i;
        }
        result
    }
}

/// Decompress a BCFZ-compressed buffer into raw BCFS data.
pub(crate) fn decompress_bcfz(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 8 {
        return Err("BCFZ data too short".to_string());
    }
    if &data[0..4] != BCFZ_MAGIC {
        return Err(format!("Expected BCFZ magic, got {:?}", &data[0..4]));
    }

    let raw_len = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    if raw_len < 0 {
        return Err(format!("BCFZ: negative expected length {}", raw_len));
    }
    let expected_len = raw_len as usize;
    let mut output = Vec::with_capacity(expected_len);
    let mut bits = BitStream::new(&data[8..]);

    while output.len() < expected_len && !bits.is_eof() {
        let flag = bits.read_bit();
        if flag == 1 {
            // Back-reference (LZ77-style)
            let word_size = bits.read_bits(4) as usize;
            let offset = bits.read_bits_reversed(word_size) as usize;
            let size = bits.read_bits_reversed(word_size) as usize;
            if offset == 0 || offset > output.len() {
                return Err(format!(
                    "BCFZ: invalid back-reference offset {} (output len {})",
                    offset,
                    output.len()
                ));
            }
            let source_start = output.len() - offset;
            // LZ77 overlapping copy: when size > offset the source overlaps
            // the destination, so we must copy byte-by-byte with modular indexing.
            for i in 0..size {
                let byte = output[source_start + (i % offset)];
                output.push(byte);
            }
        } else {
            // Literal bytes
            let size = bits.read_bits_reversed(2) as usize;
            for _ in 0..size {
                let byte = bits.read_bits(8) as u8;
                output.push(byte);
            }
        }
    }

    output.truncate(expected_len);
    Ok(output)
}

/// A file extracted from a BCFS virtual filesystem.
pub(crate) struct BcfsFile {
    pub(crate) name: String,
    pub(crate) data: Vec<u8>,
}

/// Every file of a .gpx (BCFZ) container, in directory order.
pub(crate) fn read_gpx_files(data: &[u8]) -> GpResult<Vec<BcfsFile>> {
    let decompressed = decompress_bcfz(data)?;
    Ok(parse_bcfs(&decompressed)?)
}

/// A .gpx (BCFZ) container holding `files`, in that order.
pub(crate) fn write_gpx_files(files: &[BcfsFile]) -> GpResult<Vec<u8>> {
    let entries: Vec<(&str, &[u8])> = files
        .iter()
        .map(|file| (file.name.as_str(), file.data.as_slice()))
        .collect();
    Ok(compress_bcfz(&pack_bcfs_files(&entries)?))
}

/// Read the integer at the given offset (little-endian i32).
fn read_le_i32(data: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

/// Parse the BCFS virtual filesystem and extract all files.
///
/// The BCFS format starts with a 4-byte magic ("BCFS"), followed by sector-based data.
/// The Java reference implementation (TuxGuitar) strips the 4-byte magic and then treats
/// the remaining data as a virtual disk with 0x1000-byte sectors.
fn parse_bcfs(data: &[u8]) -> Result<Vec<BcfsFile>, String> {
    if data.len() < 4 {
        return Err("BCFS data too short".to_string());
    }
    if &data[0..4] != BCFS_MAGIC {
        return Err(format!("Expected BCFS magic, got {:?}", &data[0..4]));
    }

    // Strip the 4-byte magic — all sector offsets are relative to this base.
    let disk = &data[4..];
    let mut files = Vec::new();
    let mut sector_offset = SECTOR_SIZE; // Skip sector 0 (header area)

    while sector_offset + 3 < disk.len() {
        let entry_type = read_le_i32(disk, sector_offset);

        if entry_type == 2 {
            // File directory entry — requires at least 0x98 bytes from sector_offset
            if sector_offset + 0x98 > disk.len() {
                sector_offset += SECTOR_SIZE;
                continue;
            }

            let name_start = sector_offset + 4;
            let name_end = (name_start + 127).min(disk.len());
            let name_bytes = &disk[name_start..name_end];
            let name_len = name_bytes
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(name_bytes.len());
            let name = String::from_utf8_lossy(&name_bytes[..name_len]).to_string();

            let file_size = read_le_i32(disk, sector_offset + 0x8C) as usize;

            // Block index table at +0x94, array of i32, terminated by 0
            let mut file_data = Vec::with_capacity(file_size);
            let mut idx_offset = sector_offset + 0x94;
            loop {
                if idx_offset + 4 > sector_offset + SECTOR_SIZE {
                    break;
                }
                let block_idx = read_le_i32(disk, idx_offset);
                if block_idx == 0 {
                    break;
                }
                let block_start = block_idx as usize * SECTOR_SIZE;
                let block_end = (block_start + SECTOR_SIZE).min(disk.len());
                if block_start < disk.len() {
                    file_data.extend_from_slice(&disk[block_start..block_end]);
                }
                idx_offset += 4;
            }

            file_data.truncate(file_size);
            if !name.is_empty() {
                files.push(BcfsFile {
                    name,
                    data: file_data,
                });
            }
        }

        sector_offset += SECTOR_SIZE;
    }

    Ok(files)
}

/// Reads a .gpx (GP6) file which is a BCFZ/BCFS container holding 'score.gpif'.
pub fn read_gpx(data: &[u8]) -> GpResult<Gpif> {
    let decompressed = decompress_bcfz(data)?;
    let files = parse_bcfs(&decompressed)?;

    let score_file = files
        .iter()
        .find(|f| f.name == "score.gpif")
        .ok_or_else(|| {
            let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
            format!(
                "score.gpif not found in GPX archive. Files found: {:?}",
                names
            )
        })?;

    let xml_str = std::str::from_utf8(&score_file.data)
        .map_err(|e| format!("UTF-8 error in score.gpif: {}", e))?;

    let gpif: Gpif =
        from_str(xml_str).map_err(|e| format!("XML parse error in score.gpif: {}", e))?;

    Ok(gpif)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BCFZ decoded as Guitar Pro 6 and alphaTab do: a back-reference copies
    /// at most `offset` bytes (never the bytes it is writing).
    fn decode_like_guitar_pro(data: &[u8]) -> Vec<u8> {
        let expected = i32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        let mut output = Vec::with_capacity(expected);
        let mut bits = BitStream::new(&data[8..]);
        while output.len() < expected && !bits.is_eof() {
            if bits.read_bit() == 1 {
                let width = bits.read_bits(4) as usize;
                let offset = bits.read_bits_reversed(width) as usize;
                let size = bits.read_bits_reversed(width) as usize;
                let start = output.len() - offset;
                for index in 0..size.min(offset) {
                    output.push(output[start + index]);
                }
            } else {
                for _ in 0..bits.read_bits_reversed(2) {
                    output.push(bits.read_bits(8) as u8);
                }
            }
        }
        output
    }

    #[test]
    fn guitar_pro_reads_what_we_compress() {
        let mut runs = vec![0u8; 10_000];
        runs.extend(b"abcabcabcabcabcabcabd".repeat(50));
        runs.extend(vec![7u8; 5_000]);
        for sample in [vec![0u8; 100_000], runs] {
            let compressed = compress_bcfz(&sample);
            assert!(decode_like_guitar_pro(&compressed) == sample);
            assert_eq!(decompress_bcfz(&compressed).ok(), Some(sample));
        }
    }
}
