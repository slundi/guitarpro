//! An indexed audio file as it is sent to the browser.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;

use super::{AudioService, mp4};
use crate::service::{ServiceError, blocking};
use crate::store::index::audio;

/// MP4 headers kept, so that a seek doesn't read the whole file again.
const KEPT: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Version {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

#[derive(Debug, Default)]
pub(super) struct Headers(std::sync::Mutex<Vec<(Version, Bytes, u64, u64)>>);

/// The body to send: `header`, then `length` bytes of the file from `start`.
#[derive(Debug)]
pub struct Served {
    pub path: PathBuf,
    pub header: Bytes,
    pub start: u64,
    pub length: u64,
    pub content_type: &'static str,
}

impl Served {
    pub fn total(&self) -> u64 {
        self.header.len() as u64 + self.length
    }
}

fn content_type(extension: &str) -> &'static str {
    match extension {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

fn unreadable(path: PathBuf) -> impl FnOnce(std::io::Error) -> ServiceError {
    move |source| ServiceError::Read { path, source }
}

impl AudioService {
    /// The indexed file `id`, as long as it still is inside an audio folder.
    pub async fn file(&self, id: i64) -> Result<Served, ServiceError> {
        let index = self.index()?;
        let roots = self.roots.clone();
        let headers = Arc::clone(&self.headers);
        blocking(move || {
            let gone = || ServiceError::NotFound("No such audio file".to_owned());
            let (row, _) = audio::by_id(&index.connect()?, &roots, id)?.ok_or_else(gone)?;
            let path = PathBuf::from(&row.path)
                .canonicalize()
                .map_err(|_| gone())?;
            if !roots
                .iter()
                .filter_map(|root| root.canonicalize().ok())
                .any(|root| path.starts_with(root))
            {
                return Err(ServiceError::OutsideRoot);
            }
            let metadata = path.metadata().map_err(unreadable(path.clone()))?;
            let extension = path
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let plain = Served {
                header: Bytes::new(),
                start: 0,
                length: metadata.len(),
                content_type: content_type(&extension),
                path: path.clone(),
            };
            if !row.vbr {
                return Ok(plain);
            }
            let version = Version {
                path: path.clone(),
                size: metadata.len(),
                modified: metadata.modified().ok(),
            };
            let kept = headers.0.lock().ok().and_then(|kept| {
                kept.iter()
                    .find(|(of, ..)| *of == version)
                    .map(|(_, header, start, length)| (header.clone(), *start, *length))
            });
            let wrapped = match kept {
                Some(found) => Some(found),
                None => {
                    let bytes = std::fs::read(&path).map_err(unreadable(path.clone()))?;
                    mp4::wrap(&bytes).map(|wrapped| {
                        let header = Bytes::from(wrapped.header);
                        if let Ok(mut kept) = headers.0.lock() {
                            kept.truncate(KEPT - 1);
                            kept.insert(
                                0,
                                (version, header.clone(), wrapped.start, wrapped.length),
                            );
                        }
                        (header, wrapped.start, wrapped.length)
                    })
                }
            };
            Ok(match wrapped {
                Some((header, start, length)) => Served {
                    header,
                    start,
                    length,
                    content_type: "audio/mp4",
                    ..plain
                },
                None => plain,
            })
        })
        .await
    }
}
