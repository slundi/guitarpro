//! Pinned artists (Favorites › Artists): stored with the user's data, their
//! files counted and their names told apart in the library index (with the
//! MusicBrainz matches attached).

use std::path::Path;
use std::sync::Arc;

use serde::Serialize;

use super::{LibraryService, search_connection};
use crate::service::blocking;
use crate::service::error::ServiceError;
use crate::store::index::search::{artist_file_counts, resolve_text_keys};
use crate::store::userdata::artists::{self, ArtistId, ArtistRef, PinnedArtist};
use crate::store::userdata::{UserLibrary, unix_millis};

const UNAVAILABLE: &str =
    "Pinned artists are unavailable (the favorites database couldn't be opened)";
/// Longest name kept.
const MAX_NAME_CHARS: usize = 200;

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct PinnedArtistView {
    #[serde(flatten)]
    pub artist: ArtistRef,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
    /// Readable files of theirs under the root; `None` without an index.
    pub files: Option<u64>,
}

/// The artist to pin from what the client sends: a MusicBrainz artist
/// (an MBID and its name), else a name as files write it.
pub fn artist_to_pin(name: &str, mbid: Option<&str>) -> Result<ArtistRef, ServiceError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(ServiceError::invalid(
            "Invalid artist",
            format!("a name of 1 to {MAX_NAME_CHARS} characters is needed"),
        ));
    }
    match mbid.map(str::trim).filter(|mbid| !mbid.is_empty()) {
        Some(mbid) => {
            let valid = mbid.len() <= 64
                && mbid
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-');
            if !valid {
                return Err(ServiceError::invalid(
                    "Invalid artist",
                    format!("'{mbid}' isn't a MusicBrainz id"),
                ));
            }
            Ok(ArtistRef::musicbrainz(mbid, name))
        }
        None => ArtistRef::text(name).ok_or_else(|| {
            ServiceError::invalid("Invalid artist", "the name has no letter or digit")
        }),
    }
}

impl LibraryService {
    fn artist_userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))
    }

    /// The pinned artists by name, with their files under the root. A
    /// pinned name that has since come to stand for a MusicBrainz artist
    /// (see [`resolve_text_keys`]) becomes that artist.
    pub async fn pinned_artists(&self) -> Result<Vec<PinnedArtistView>, ServiceError> {
        let userdata = self.artist_userdata()?;
        let index = self.index.clone();
        let musicbrainz = self.musicbrainz.clone();
        let root = self.root.clone();
        blocking(move || {
            let mut user_conn = userdata.connect()?;
            let Some(index) = index else {
                return Ok(artists::list(&user_conn)?
                    .into_iter()
                    .map(|pinned| view(pinned, None))
                    .collect());
            };
            let conn = search_connection(&index, musicbrainz.as_deref())?;
            let texts: Vec<(String, String)> = artists::list(&user_conn)?
                .into_iter()
                .filter_map(|pinned| match pinned.artist.id() {
                    Some(ArtistId::Text(key)) => Some((pinned.artist.key, key)),
                    _ => None,
                })
                .collect();
            let keys: Vec<String> = texts.iter().map(|(_, key)| key.clone()).collect();
            let resolved = resolve_text_keys(&conn, &root, &keys)?;
            for (pin_key, key) in &texts {
                if let Some(found) = resolved.get(key) {
                    artists::rekey(&mut user_conn, pin_key, found)?;
                }
            }
            let pinned = artists::list(&user_conn)?;
            let ids: Vec<ArtistId> = pinned
                .iter()
                .filter_map(|pinned| pinned.artist.id())
                .collect();
            let counts = artist_file_counts(&conn, &root, &ids)?;
            Ok(pinned
                .into_iter()
                .map(|pinned| {
                    let files = counts.get(&pinned.artist.key).copied().unwrap_or(0);
                    view(pinned, Some(files))
                })
                .collect())
        })
        .await
    }

    /// Pin an artist (`name`, with its MBID when MusicBrainz knows it); a
    /// name standing for a MusicBrainz artist pins that artist.
    pub async fn pin_artist(
        &self,
        name: String,
        mbid: Option<String>,
    ) -> Result<PinnedArtistView, ServiceError> {
        let userdata = self.artist_userdata()?;
        let artist = artist_to_pin(&name, mbid.as_deref())?;
        let index = self.index.clone();
        let musicbrainz = self.musicbrainz.clone();
        let root = self.root.clone();
        blocking(move || {
            let conn = match &index {
                Some(index) => Some(search_connection(index, musicbrainz.as_deref())?),
                None => None,
            };
            let artist = match &conn {
                Some(conn) => resolved(conn, &root, artist)?,
                None => artist,
            };
            let user_conn = userdata.connect()?;
            artists::pin(&user_conn, &artist, unix_millis())?;
            let pinned = artists::get(&user_conn, &artist.key)?
                .ok_or_else(|| ServiceError::Internal("artist not pinned".to_owned()))?;
            let files = match (&conn, artist.id()) {
                (Some(conn), Some(id)) => {
                    let counts = artist_file_counts(conn, &root, std::slice::from_ref(&id))?;
                    Some(counts.get(&artist.key).copied().unwrap_or(0))
                }
                _ => None,
            };
            Ok(view(pinned, files))
        })
        .await
    }

    /// Unpin the artist `key`; whether it was pinned.
    pub async fn unpin_artist(&self, key: String) -> Result<bool, ServiceError> {
        let userdata = self.artist_userdata()?;
        blocking(move || Ok(artists::unpin(&userdata.connect()?, &key)?)).await
    }

    /// `artist` as pinning would store it (a name standing for a
    /// MusicBrainz artist becomes that artist); as is without an index or
    /// when the index can't tell.
    pub async fn resolve_artist(&self, artist: ArtistRef) -> ArtistRef {
        let Some(index) = self.index.clone() else {
            return artist;
        };
        let musicbrainz = self.musicbrainz.clone();
        let root = self.root.clone();
        let fallback = artist.clone();
        blocking(move || {
            let conn = search_connection(&index, musicbrainz.as_deref())?;
            resolved(&conn, &root, artist)
        })
        .await
        .unwrap_or_else(|err| {
            tracing::warn!("telling a pinned artist's name apart failed: {err}");
            fallback
        })
    }
}

/// `artist`, a name standing for a MusicBrainz artist under `root` replaced
/// by that artist.
fn resolved(
    conn: &rusqlite::Connection,
    root: &Path,
    artist: ArtistRef,
) -> Result<ArtistRef, ServiceError> {
    let Some(ArtistId::Text(key)) = artist.id() else {
        return Ok(artist);
    };
    Ok(resolve_text_keys(conn, root, std::slice::from_ref(&key))?
        .remove(&key)
        .unwrap_or(artist))
}

fn view(pinned: PinnedArtist, files: Option<u64>) -> PinnedArtistView {
    PinnedArtistView {
        artist: pinned.artist,
        added_at: pinned.added_at,
        files,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_can_be_pinned() {
        let queen = artist_to_pin(" Queen ", Some("0383dadf-2a4e-4d10-a46a-e9e041da8eb3"))
            .expect("an artist");
        assert_eq!(queen.key, "mb:0383dadf-2a4e-4d10-a46a-e9e041da8eb3");
        assert_eq!(queen.name, "Queen");
        let named = artist_to_pin("The Beatles", Some("  ")).expect("a name");
        assert_eq!(named.key, "text:beatles");
        for (name, mbid) in [
            ("", None),
            ("  ", None),
            ("!!", None),
            ("Queen", Some("not an id!")),
        ] {
            assert!(artist_to_pin(name, mbid).is_err(), "{name:?} {mbid:?}");
        }
        assert!(artist_to_pin(&"x".repeat(MAX_NAME_CHARS + 1), None).is_err());
    }
}
