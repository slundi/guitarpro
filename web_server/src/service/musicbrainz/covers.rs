//! Album covers from the Cover Art Archive: 250 px thumbnails fetched on
//! first ask, shrunk to [`COVER_SIZE`] px JPEGs, kept in the covers folder
//! (`guitar-io/covers/` in the user cache folder), the ones fetched longest
//! ago dropped past the cap. "No
//! cover" is remembered (asked again after 90 days). Only albums the
//! database knows are fetched: the server is no open image proxy.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use rusqlite::Connection;

use super::client::{ApiError, Throttle, http_client};
use crate::app_dirs::{Kind, app_dir};
use crate::store::musicbrainz::data;
use crate::store::musicbrainz::{MusicBrainzDb, MusicBrainzError};
use crate::store::userdata::unix_millis;

pub const CAA_BASE: &str = "https://coverartarchive.org";
/// 1 GiB: tens of thousands of covers.
pub const DEFAULT_CAP_MB: u64 = 1024;
/// Side of a kept cover: the biggest box showing one is 96 CSS px (the
/// MusicBrainz popover), twice that for 2× screens.
pub const COVER_SIZE: u32 = 192;
const JPEG_QUALITY: u8 = 85;

#[derive(Debug, Clone)]
pub struct CoverConfig {
    /// Without the trailing slash.
    pub base: String,
    /// `None` without a cache folder: no covers.
    pub dir: Option<PathBuf>,
    pub cap_bytes: u64,
    /// Between two requests (it isn't the MusicBrainz API: no 1/s rule, but
    /// polite).
    pub interval: Duration,
    pub timeout: Duration,
}

impl Default for CoverConfig {
    fn default() -> Self {
        Self {
            base: CAA_BASE.to_owned(),
            dir: app_dir(Kind::Cache).map(|dir| dir.join("covers")),
            cap_bytes: DEFAULT_CAP_MB * 1024 * 1024,
            interval: Duration::from_millis(250),
            timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverImage {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

#[derive(Debug, thiserror::Error)]
pub enum CoverError {
    /// Not an album the database knows, or one without a cover.
    #[error("no cover")]
    NotFound,
    #[error("covers are off: no cache folder")]
    NoFolder,
    #[error("Cover Art Archive: {0}")]
    Fetch(#[from] ApiError),
    #[error(transparent)]
    Db(#[from] MusicBrainzError),
    #[error("covers folder: {0}")]
    Io(#[from] std::io::Error),
    #[error("background task failed: {0}")]
    Task(String),
}

/// A MusicBrainz identifier: 36 characters, hex digits and four dashes.
pub fn is_mbid(text: &str) -> bool {
    text.len() == 36
        && text
            .char_indices()
            .all(|(position, character)| match position {
                8 | 13 | 18 | 23 => character == '-',
                _ => character.is_ascii_hexdigit(),
            })
}

/// The file extension for an image type (JPEG unless said otherwise).
fn extension(content_type: &str) -> &'static str {
    match content_type.split(';').next().map(str::trim) {
        Some("image/png") => "png",
        Some("image/gif") => "gif",
        Some("image/webp") => "webp",
        _ => "jpg",
    }
}

/// A cover shrunk to a `COVER_SIZE` square (center-cropped, as the UI's
/// `object-fit: cover` shows it; smaller ones aren't enlarged), as a JPEG.
/// `None` when it can't be decoded or encoded: kept as it came.
fn shrink(bytes: &[u8]) -> Option<Vec<u8>> {
    let decoded = match image::load_from_memory(bytes) {
        Ok(decoded) => decoded,
        Err(err) => {
            tracing::warn!("cover kept as it came, not decoded: {err}");
            return None;
        }
    };
    let side = decoded.width().min(decoded.height());
    let fitted = if side > COVER_SIZE {
        decoded.resize_to_fill(COVER_SIZE, COVER_SIZE, FilterType::Lanczos3)
    } else {
        decoded
    };
    let mut jpeg = Vec::new();
    match JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY).encode_image(&fitted.to_rgb8()) {
        Ok(()) => Some(jpeg),
        Err(err) => {
            tracing::warn!("cover kept as it came, not encoded: {err}");
            None
        }
    }
}

/// The image type of a cover file.
fn content_type(file: &str) -> &'static str {
    match Path::new(file).extension().and_then(|ext| ext.to_str()) {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "image/jpeg",
    }
}

pub struct Covers {
    db: Arc<MusicBrainzDb>,
    config: CoverConfig,
    http: reqwest::Client,
    throttle: Throttle,
    /// One fetch per album at a time (rows ask for the same cover at once).
    fetching: tokio::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Covers {
    pub fn new(db: Arc<MusicBrainzDb>, config: CoverConfig) -> Result<Self, ApiError> {
        Ok(Self {
            http: http_client(config.timeout)?,
            throttle: Throttle::new(config.interval),
            db,
            config,
            fetching: tokio::sync::Mutex::new(HashMap::new()),
        })
    }

    async fn db<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> Result<T, MusicBrainzError> + Send + 'static,
    ) -> Result<T, CoverError> {
        let db = Arc::clone(&self.db);
        tokio::task::spawn_blocking(move || work(&mut db.connect()?))
            .await
            .map_err(|err| CoverError::Task(err.to_string()))?
            .map_err(CoverError::from)
    }

    /// The cover of the album `album_mbid` (a release group): from the
    /// folder, else fetched.
    pub async fn get(&self, album_mbid: &str) -> Result<CoverImage, CoverError> {
        if !is_mbid(album_mbid) {
            return Err(CoverError::NotFound);
        }
        let dir = self.config.dir.clone().ok_or(CoverError::NoFolder)?;
        if let Some(image) = self.cached(&dir, album_mbid).await? {
            return Ok(image);
        }
        let lock = {
            let mut fetching = self.fetching.lock().await;
            Arc::clone(fetching.entry(album_mbid.to_owned()).or_default())
        };
        let fetched = {
            let _turn = lock.lock().await;
            // Fetched by whoever had the lock before?
            match self.cached(&dir, album_mbid).await? {
                Some(image) => Ok(image),
                None => self.fetch_and_keep(&dir, album_mbid).await,
            }
        };
        self.fetching.lock().await.remove(album_mbid);
        fetched
    }

    /// The cover from the folder; `Ok(None)` when it must be fetched (never
    /// asked, a stale "no cover", or its file gone).
    async fn cached(&self, dir: &Path, album_mbid: &str) -> Result<Option<CoverImage>, CoverError> {
        let id = album_mbid.to_owned();
        let known = self.db(move |conn| data::cover(conn, &id)).await?;
        match known {
            Some(cover) => match cover.file {
                Some(file) => match tokio::fs::read(dir.join(&file)).await {
                    Ok(bytes) => Ok(Some(CoverImage {
                        bytes,
                        content_type: content_type(&file),
                    })),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(err) => Err(err.into()),
                },
                None if !cover.is_stale(unix_millis()) => Err(CoverError::NotFound),
                None => Ok(None),
            },
            None => Ok(None),
        }
    }

    async fn fetch_and_keep(&self, dir: &Path, album_mbid: &str) -> Result<CoverImage, CoverError> {
        let id = album_mbid.to_owned();
        let Some((_, cover_release)) = self.db(move |conn| data::album(conn, &id)).await? else {
            return Err(CoverError::NotFound);
        };
        let mut found = self
            .fetch(&format!("release-group/{album_mbid}/front-250"))
            .await?;
        if found.is_none()
            && let Some(release) = cover_release.filter(|release| is_mbid(release))
        {
            found = self.fetch(&format!("release/{release}/front-250")).await?;
        }
        let now = unix_millis();
        let id = album_mbid.to_owned();
        let Some((bytes, image_type)) = found else {
            self.db(move |conn| data::put_cover(conn, &id, None, 0, now))
                .await?;
            return Err(CoverError::NotFound);
        };
        let (bytes, image_type) = tokio::task::spawn_blocking(move || match shrink(&bytes) {
            Some(jpeg) => (jpeg, "image/jpeg".to_owned()),
            None => (bytes, image_type),
        })
        .await
        .map_err(|err| CoverError::Task(err.to_string()))?;
        let file = format!("{album_mbid}.{}", extension(&image_type));
        tokio::fs::create_dir_all(dir).await?;
        // Written whole, then renamed: never a half cover.
        let partial = dir.join(format!("{file}.part"));
        tokio::fs::write(&partial, &bytes).await?;
        tokio::fs::rename(&partial, dir.join(&file)).await?;
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let cap = self.config.cap_bytes;
        let kept = file.clone();
        let dropped = self
            .db(move |conn| {
                data::put_cover(conn, &id, Some(&kept), size, now)?;
                data::evict_covers(conn, cap, &id)
            })
            .await?;
        for (_, old) in dropped {
            if let Err(err) = tokio::fs::remove_file(dir.join(&old)).await
                && err.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(file = %old, "dropping a cover failed: {err}");
            }
        }
        Ok(CoverImage {
            bytes,
            content_type: content_type(&file),
        })
    }

    /// An image from the archive; `Ok(None)` when it has none (404).
    async fn fetch(&self, path: &str) -> Result<Option<(Vec<u8>, String)>, CoverError> {
        self.throttle.wait_turn().await;
        let url = format!("{}/{path}", self.config.base);
        let response = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|err| ApiError::Network(err.to_string()))?;
        let status = response.status().as_u16();
        if status == 404 {
            return Ok(None);
        }
        let image_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_owned();
        let body = response
            .bytes()
            .await
            .map_err(|err| ApiError::Network(err.to_string()))?;
        if status != 200 || !image_type.starts_with("image/") {
            let detail = format!("{image_type}, {} bytes", body.len());
            return Err(ApiError::Status { status, detail }.into());
        }
        Ok(Some((body.to_vec(), image_type)))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::extract::{Path as UrlPath, State};
    use axum::http::StatusCode;
    use axum::response::{IntoResponse, Redirect, Response};
    use axum::routing::get;

    use super::*;
    use crate::store::musicbrainz::data::{Album, Source};

    const WITH_COVER: &str = "daf57856-a734-3441-b0fd-26aa5f28ca64";
    const RELEASE_ONLY: &str = "41903fd2-2d7c-4c8f-a72c-951b84df3937";
    const COVER_RELEASE: &str = "9103d088-d102-47d4-98a4-d644b65db6e6";
    const WITHOUT: &str = "2474cceb-3c22-3a31-94d4-4367b4ca6199";
    /// A real (decodable) 250 × 240 PNG cover.
    const REAL: &str = "5a5e3e7c-0f43-4c9e-9a59-8c5c3d6d9b21";
    const PNG: &[u8] = b"\x89PNG fake";

    type Hits = Arc<AtomicUsize>;

    /// An image of `width` × `height` encoded as `format`.
    fn picture(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
        let pixels = image::RgbImage::from_fn(width, height, |column, row| {
            image::Rgb([(column % 256) as u8, (row % 256) as u8, 128])
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(pixels)
            .write_to(&mut bytes, format)
            .expect("encode");
        bytes.into_inner()
    }

    /// The archive: a redirect to the image (like archive.org), 404 for
    /// the rest; release covers as PNG.
    async fn front(
        State(hits): State<Hits>,
        UrlPath((kind, id)): UrlPath<(String, String)>,
    ) -> Response {
        hits.fetch_add(1, Ordering::SeqCst);
        match (kind.as_str(), id.as_str()) {
            ("release-group", WITH_COVER) => {
                Redirect::temporary("/images/thumb250.jpg").into_response()
            }
            ("release-group", REAL) => (
                [("content-type", "image/png")],
                picture(250, 240, image::ImageFormat::Png),
            )
                .into_response(),
            ("release", COVER_RELEASE) => ([("content-type", "image/png")], PNG).into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }

    async fn image() -> Response {
        ([("content-type", "image/jpeg")], vec![0xFF_u8; 600]).into_response()
    }

    struct Setup {
        covers: Arc<Covers>,
        hits: Hits,
        dir: tempfile::TempDir,
    }

    async fn setup(cap_bytes: u64) -> Setup {
        let hits = Hits::default();
        let app = Router::new()
            .route("/{kind}/{id}/front-250", get(front))
            .route("/images/thumb250.jpg", get(image))
            .with_state(Arc::clone(&hits));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        let dir = tempfile::tempdir().expect("temp dir");
        let db = MusicBrainzDb::open(&dir.path().join("musicbrainz.db")).expect("database");
        {
            let conn = db.connect().expect("connection");
            for album in [WITH_COVER, RELEASE_ONLY, WITHOUT, REAL] {
                let row = Album {
                    mbid: album.to_owned(),
                    artist_mbid: "a".to_owned(),
                    title: album.to_owned(),
                    ..Album::default()
                };
                data::put_album(&conn, &row, Source::Dump, 1).expect("album");
            }
            conn.execute(
                "UPDATE mb_album SET cover_release_mbid = ?1 WHERE mbid = ?2",
                [COVER_RELEASE, RELEASE_ONLY],
            )
            .expect("cover release");
        }
        let covers = Covers::new(
            Arc::new(db),
            CoverConfig {
                base: format!("http://{address}"),
                dir: Some(dir.path().join("covers")),
                cap_bytes,
                interval: Duration::ZERO,
                timeout: Duration::from_secs(5),
            },
        )
        .expect("covers");
        Setup {
            covers: Arc::new(covers),
            hits,
            dir,
        }
    }

    #[tokio::test]
    async fn a_cover_is_fetched_once_then_read_from_the_folder() -> Result<(), CoverError> {
        let setup = setup(DEFAULT_CAP_MB * 1024 * 1024).await;
        let first = setup.covers.get(WITH_COVER).await?;
        assert_eq!((first.content_type, first.bytes.len()), ("image/jpeg", 600));
        assert!(
            setup
                .dir
                .path()
                .join(format!("covers/{WITH_COVER}.jpg"))
                .is_file()
        );
        assert_eq!(setup.hits.load(Ordering::SeqCst), 1);
        assert_eq!(setup.covers.get(WITH_COVER).await?, first);
        assert_eq!(setup.hits.load(Ordering::SeqCst), 1, "from the folder");
        // Its file deleted (the cache cleared): fetched again.
        std::fs::remove_file(setup.dir.path().join(format!("covers/{WITH_COVER}.jpg")))?;
        setup.covers.get(WITH_COVER).await?;
        assert_eq!(setup.hits.load(Ordering::SeqCst), 2);
        Ok(())
    }

    #[tokio::test]
    async fn the_release_cover_is_the_fallback_and_absences_are_remembered()
    -> Result<(), CoverError> {
        let setup = setup(DEFAULT_CAP_MB * 1024 * 1024).await;
        let release = setup.covers.get(RELEASE_ONLY).await?;
        assert_eq!(
            (release.content_type, release.bytes.as_slice()),
            ("image/png", PNG)
        );
        assert_eq!(
            setup.hits.load(Ordering::SeqCst),
            2,
            "the group, then the release"
        );

        assert!(matches!(
            setup.covers.get(WITHOUT).await,
            Err(CoverError::NotFound)
        ));
        let asked = setup.hits.load(Ordering::SeqCst);
        assert!(matches!(
            setup.covers.get(WITHOUT).await,
            Err(CoverError::NotFound)
        ));
        assert_eq!(
            setup.hits.load(Ordering::SeqCst),
            asked,
            "no cover is remembered"
        );
        Ok(())
    }

    #[tokio::test]
    async fn unknown_albums_and_odd_ids_are_not_fetched() {
        let setup = setup(DEFAULT_CAP_MB * 1024 * 1024).await;
        let unknown = "00000000-0000-0000-0000-000000000000";
        assert!(matches!(
            setup.covers.get(unknown).await,
            Err(CoverError::NotFound)
        ));
        assert!(matches!(
            setup.covers.get("../../etc/passwd").await,
            Err(CoverError::NotFound)
        ));
        assert_eq!(setup.hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn the_cache_stays_under_its_cap() -> Result<(), CoverError> {
        // Room for the 600-byte JPEG, not with the 9-byte PNG as well.
        let setup = setup(605).await;
        setup.covers.get(WITH_COVER).await?;
        setup.covers.get(RELEASE_ONLY).await?;
        let covers = setup.dir.path().join("covers");
        assert!(
            !covers.join(format!("{WITH_COVER}.jpg")).exists(),
            "the oldest went"
        );
        assert!(covers.join(format!("{RELEASE_ONLY}.png")).is_file());
        Ok(())
    }

    #[tokio::test]
    async fn asking_at_once_fetches_once() -> Result<(), CoverError> {
        let setup = setup(DEFAULT_CAP_MB * 1024 * 1024).await;
        let asks: Vec<_> = (0..5)
            .map(|_| {
                let covers = Arc::clone(&setup.covers);
                tokio::spawn(async move { covers.get(WITH_COVER).await })
            })
            .collect();
        for ask in asks {
            ask.await
                .map_err(|err| CoverError::Task(err.to_string()))??;
        }
        assert_eq!(setup.hits.load(Ordering::SeqCst), 1);
        Ok(())
    }

    #[tokio::test]
    async fn covers_are_kept_as_small_jpegs() -> Result<(), CoverError> {
        let setup = setup(DEFAULT_CAP_MB * 1024 * 1024).await;
        let served = setup.covers.get(REAL).await?;
        assert_eq!(served.content_type, "image/jpeg");
        let kept = setup.dir.path().join(format!("covers/{REAL}.jpg"));
        assert_eq!(std::fs::read(&kept)?, served.bytes);
        let decoded = image::load_from_memory(&served.bytes).expect("a JPEG");
        assert_eq!(
            (decoded.width(), decoded.height()),
            (COVER_SIZE, COVER_SIZE)
        );
        // Read back from the folder as the same JPEG.
        assert_eq!(setup.covers.get(REAL).await?, served);
        Ok(())
    }

    #[test]
    fn shrink_crops_big_covers_and_never_enlarges_small_ones() {
        let size = |bytes: &[u8]| {
            let decoded = image::load_from_memory(bytes).expect("decodable");
            (decoded.width(), decoded.height())
        };
        let jpeg = |bytes: &[u8]| image::guess_format(bytes).expect("a format");

        let big = shrink(&picture(250, 250, image::ImageFormat::Jpeg)).expect("shrunk");
        assert_eq!(size(&big), (COVER_SIZE, COVER_SIZE));
        assert_eq!(jpeg(&big), image::ImageFormat::Jpeg);

        let wide = shrink(&picture(500, 250, image::ImageFormat::Png)).expect("shrunk");
        assert_eq!(size(&wide), (COVER_SIZE, COVER_SIZE), "center-cropped");

        // The short side already fits: as it is, only made a JPEG.
        let small = shrink(&picture(300, 150, image::ImageFormat::Png)).expect("re-encoded");
        assert_eq!(size(&small), (300, 150));
        assert_eq!(jpeg(&small), image::ImageFormat::Jpeg);

        assert_eq!(shrink(PNG), None, "not an image: kept as it came");
    }

    #[test]
    fn mbids_and_image_types() {
        assert!(is_mbid(WITH_COVER));
        assert!(!is_mbid("daf57856-a734-3441-b0fd-26aa5f28ca6"));
        assert!(!is_mbid("daf57856xa734-3441-b0fd-26aa5f28ca64"));
        assert!(!is_mbid("../../../../../../../../../etc/passwd"));
        assert_eq!(extension("image/png; charset=binary"), "png");
        assert_eq!(extension("image/jpeg"), "jpg");
        assert_eq!(extension("application/octet-stream"), "jpg");
        assert_eq!(content_type("a.webp"), "image/webp");
        assert_eq!(content_type("a.jpg"), "image/jpeg");
    }
}
