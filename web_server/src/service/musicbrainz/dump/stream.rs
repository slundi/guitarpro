//! A `.tar.xz` from the network to JSON lines, nothing on disk and memory
//! bounded (about one 24 MiB xz block, two small queues and the longest
//! line):
//!
//! ```text
//! HTTP chunks ─► HttpReader (SHA-256 on the way) ─► lzma_rs::xz_decompress
//!            ─► ChunkWriter ─► queue of 1 MiB chunks            (decoder thread)
//!            ─► ChunkReader ─► tar ─► "mbdump/<entity>" ─► lines (caller's thread)
//! ```
//!
//! `lzma-rs` pushes into a `Write` while `tar` pulls from a `Read`: the
//! decoder runs on its own thread, the queue between them blocks when full
//! (which also slows the download to the decoding speed).

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use sha2::{Digest, Sha256};

/// Decoded data travels in chunks this big…
const CHUNK: usize = 1 << 20;
/// …this many at most waiting.
const QUEUED_CHUNKS: usize = 8;

/// How far a stream is, shared with the status.
#[derive(Debug, Default)]
pub struct Progress {
    /// Compressed bytes received.
    pub received: AtomicU64,
    /// Decompressed bytes read by tar.
    pub decoded: AtomicU64,
    /// Lines of the entity read.
    pub lines: AtomicU64,
}

#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    #[error("download: {0}")]
    Network(String),
    #[error("decompressing: {0}")]
    Xz(String),
    #[error("reading the archive: {0}")]
    Tar(std::io::Error),
    #[error("{0}")]
    Line(String),
    #[error("no \"mbdump/{0}\" in the archive")]
    NoEntity(String),
    #[error("background task failed: {0}")]
    Task(String),
}

/// Reads the HTTP chunks as they come, hashing them.
struct HttpReader {
    chunks: tokio::sync::mpsc::Receiver<Result<Bytes, String>>,
    current: Bytes,
    hasher: Sha256,
    progress: Arc<Progress>,
    /// The download's failure, whatever the decoder makes of it.
    failure: Arc<Mutex<Option<String>>>,
}

impl Read for HttpReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        while self.current.is_empty() {
            match self.chunks.blocking_recv() {
                Some(Ok(chunk)) => {
                    self.hasher.update(&chunk);
                    self.progress
                        .received
                        .fetch_add(chunk.len() as u64, Ordering::Relaxed);
                    self.current = chunk;
                }
                Some(Err(err)) => {
                    if let Ok(mut failure) = self.failure.lock() {
                        *failure = Some(err.clone());
                    }
                    return Err(std::io::Error::other(format!("network: {err}")));
                }
                None => return Ok(0),
            }
        }
        let count = buffer.len().min(self.current.len());
        buffer[..count].copy_from_slice(&self.current[..count]);
        let _ = self.current.split_to(count);
        Ok(count)
    }
}

/// Splits what the decoder writes (a whole 24 MiB block at once) into
/// chunks on a bounded queue.
struct ChunkWriter {
    queue: SyncSender<Vec<u8>>,
}

impl Write for ChunkWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        for piece in data.chunks(CHUNK) {
            self.queue
                .send(piece.to_vec())
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "reader gone"))?;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Reads the decoded chunks.
struct ChunkReader {
    queue: Receiver<Vec<u8>>,
    current: Vec<u8>,
    offset: usize,
    progress: Arc<Progress>,
}

impl Read for ChunkReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        while self.offset == self.current.len() {
            match self.queue.recv() {
                Ok(chunk) => {
                    self.current = chunk;
                    self.offset = 0;
                }
                Err(_) => return Ok(0),
            }
        }
        let count = buffer.len().min(self.current.len() - self.offset);
        buffer[..count].copy_from_slice(&self.current[self.offset..self.offset + count]);
        self.offset += count;
        self.progress
            .decoded
            .fetch_add(count as u64, Ordering::Relaxed);
        Ok(count)
    }
}

/// Read the lines of `mbdump/<entity>` in the `.tar.xz` arriving on
/// `chunks`, calling `on_line` for each (a non-UTF-8 line is skipped). The
/// rest of the archive and of the download are read too, for the SHA-256
/// returned. Blocking: run it off the async workers.
pub fn read_lines(
    chunks: tokio::sync::mpsc::Receiver<Result<Bytes, String>>,
    entity: &str,
    progress: Arc<Progress>,
    mut on_line: impl FnMut(&str) -> Result<(), String>,
) -> Result<[u8; 32], StreamError> {
    let (queue, decoded) = sync_channel::<Vec<u8>>(QUEUED_CHUNKS);
    let failure = Arc::new(Mutex::new(None));
    let network_failure = Arc::clone(&failure);
    let http = HttpReader {
        chunks,
        current: Bytes::new(),
        hasher: Sha256::new(),
        progress: Arc::clone(&progress),
        failure,
    };
    let decoder = std::thread::Builder::new()
        .name("musicbrainz-xz".to_owned())
        .spawn(move || -> Result<[u8; 32], StreamError> {
            let mut input = BufReader::with_capacity(CHUNK, http);
            let mut output = ChunkWriter { queue };
            lzma_rs::xz_decompress(&mut input, &mut output).map_err(|err| {
                let cut = network_failure
                    .lock()
                    .ok()
                    .and_then(|failure| failure.clone());
                match cut {
                    Some(network) => StreamError::Network(network),
                    None => StreamError::Xz(format!("{err:?}")),
                }
            })?;
            drop(output);
            // Anything after the xz stream still counts for the checksum.
            let mut http = input.into_inner();
            std::io::copy(&mut http, &mut std::io::sink())
                .map_err(|err| StreamError::Network(err.to_string()))?;
            Ok(http.hasher.finalize().into())
        })
        .map_err(|err| StreamError::Task(err.to_string()))?;

    let reader = ChunkReader {
        queue: decoded,
        current: Vec::new(),
        offset: 0,
        progress: Arc::clone(&progress),
    };
    let wanted = format!("mbdump/{entity}");
    let mut archive = tar::Archive::new(reader);
    let mut found = false;
    let read = (|| -> Result<(), StreamError> {
        for entry in archive.entries().map_err(StreamError::Tar)? {
            let entry = entry.map_err(StreamError::Tar)?;
            let is_wanted = entry
                .path()
                .is_ok_and(|path| path.to_str() == Some(wanted.as_str()));
            if !is_wanted {
                continue;
            }
            found = true;
            let mut lines = BufReader::with_capacity(CHUNK, entry);
            let mut line = Vec::new();
            loop {
                line.clear();
                if lines
                    .read_until(b'\n', &mut line)
                    .map_err(StreamError::Tar)?
                    == 0
                {
                    break;
                }
                progress.lines.fetch_add(1, Ordering::Relaxed);
                let Ok(text) = std::str::from_utf8(&line) else {
                    continue;
                };
                let text = text.trim_end_matches(['\n', '\r']);
                if !text.is_empty() {
                    on_line(text).map_err(StreamError::Line)?;
                }
            }
        }
        Ok(())
    })();
    // Unblock the decoder whatever happened, then hear from it.
    drop(archive);
    let decoded = decoder
        .join()
        .map_err(|_| StreamError::Task("the decoder panicked".to_owned()))?;
    // The decoder's error explains a reading error (a cut download).
    let digest = match (read, decoded) {
        (Err(StreamError::Line(err)), _) => return Err(StreamError::Line(err)),
        (_, Err(err)) => return Err(err),
        (Err(err), Ok(_)) => return Err(err),
        (Ok(()), Ok(digest)) => digest,
    };
    if !found {
        return Err(StreamError::NoEntity(entity.to_owned()));
    }
    Ok(digest)
}

/// Lower-case hex.
pub fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A `.tar.xz` with `files` (path, content), as the dumps are.
    pub(crate) fn tar_xz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tarball = tar::Builder::new(Vec::new());
        for (path, content) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tarball
                .append_data(&mut header, path, *content)
                .expect("append");
        }
        let tar_bytes = tarball.into_inner().expect("tar");
        let mut xz = Vec::new();
        lzma_rs::xz_compress(&mut std::io::Cursor::new(tar_bytes), &mut xz).expect("compress");
        xz
    }

    /// Feed `bytes` in `size`-byte chunks, then `ending` (an error) if any.
    fn chunks(
        bytes: Vec<u8>,
        size: usize,
        ending: Option<&str>,
    ) -> tokio::sync::mpsc::Receiver<Result<Bytes, String>> {
        let (sender, receiver) = tokio::sync::mpsc::channel(4);
        let ending = ending.map(str::to_owned);
        std::thread::spawn(move || {
            for piece in bytes.chunks(size) {
                if sender
                    .blocking_send(Ok(Bytes::copy_from_slice(piece)))
                    .is_err()
                {
                    return;
                }
            }
            if let Some(err) = ending {
                let _ = sender.blocking_send(Err(err));
            }
        });
        receiver
    }

    fn sha256(bytes: &[u8]) -> [u8; 32] {
        Sha256::digest(bytes).into()
    }

    #[test]
    fn the_entity_lines_come_out_and_the_checksum_covers_the_download() -> Result<(), StreamError> {
        let lines = b"{\"id\": \"a\"}\n{\"id\": \"b\"}\r\n\n{\"id\": \"c\"}";
        let archive = tar_xz(&[
            ("TIMESTAMP", b"2026"),
            ("mbdump/artist", lines),
            ("JSON_DUMPS_SCHEMA_NUMBER", b"1"),
        ]);
        let progress = Arc::new(Progress::default());
        let mut seen = Vec::new();
        let digest = read_lines(
            chunks(archive.clone(), 7, None),
            "artist",
            Arc::clone(&progress),
            |line| {
                seen.push(line.to_owned());
                Ok(())
            },
        )?;
        assert_eq!(seen, [r#"{"id": "a"}"#, r#"{"id": "b"}"#, r#"{"id": "c"}"#]);
        assert_eq!(digest, sha256(&archive));
        assert_eq!(
            progress.received.load(Ordering::Relaxed),
            archive.len() as u64
        );
        assert_eq!(
            progress.lines.load(Ordering::Relaxed),
            4,
            "the empty line counts as read"
        );
        assert!(progress.decoded.load(Ordering::Relaxed) > lines.len() as u64);
        Ok(())
    }

    #[test]
    fn a_big_entity_streams_through_the_small_queue() -> Result<(), StreamError> {
        // 3 MiB of lines: more than the queue holds.
        let line = format!("{{\"id\": \"{}\"}}\n", "x".repeat(1000));
        let lines = line.repeat(3 * 1024);
        let archive = tar_xz(&[("mbdump/release", lines.as_bytes())]);
        let mut count = 0;
        read_lines(
            chunks(archive, 64 * 1024, None),
            "release",
            Arc::default(),
            |_| {
                count += 1;
                Ok(())
            },
        )?;
        assert_eq!(count, 3 * 1024);
        Ok(())
    }

    #[test]
    fn a_cut_download_a_missing_entity_or_a_refusing_reader_fail() {
        let archive = tar_xz(&[("mbdump/artist", b"{}\n{}\n")]);
        let cut = read_lines(
            chunks(
                archive[..archive.len() / 2].to_vec(),
                5,
                Some("connection reset"),
            ),
            "artist",
            Arc::default(),
            |_| Ok(()),
        );
        assert!(matches!(cut, Err(StreamError::Network(_))), "{cut:?}");
        let missing = read_lines(
            chunks(archive.clone(), 5, None),
            "release",
            Arc::default(),
            |_| Ok(()),
        );
        assert!(
            matches!(missing, Err(StreamError::NoEntity(_))),
            "{missing:?}"
        );
        let refused = read_lines(chunks(archive, 5, None), "artist", Arc::default(), |_| {
            Err("stop".to_owned())
        });
        assert!(
            matches!(refused, Err(StreamError::Line(ref err)) if err == "stop"),
            "{refused:?}"
        );
        let garbage = read_lines(
            chunks(b"not xz at all".to_vec(), 5, None),
            "artist",
            Arc::default(),
            |_| Ok(()),
        );
        assert!(matches!(garbage, Err(StreamError::Xz(_))), "{garbage:?}");
    }

    #[test]
    fn hex_is_lower_case() {
        assert_eq!(hex(&[0x0a, 0xff]), "0aff");
    }
}
