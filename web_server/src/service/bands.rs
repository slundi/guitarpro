//! The user's bands (Roadmap-web Part 21): people (name, nickname), the
//! bands they're in, and per band who plays which track of a score with
//! which of the track's setups. A band's song is one file; its line-up
//! follows the file when it moves.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::blocking;
use super::favorites::{Candidate, find_candidates, info_from_song, path_text};
use super::moved_files::infos_of;
use super::names::clean_name;
use super::paths::RootedPath;
use super::score_file::{parse_song, read_score_file};
use super::tune_path;
use crate::service::error::ServiceError;
use crate::store::index::LibraryIndex;
use crate::store::index::search::SearchParams;
use crate::store::index::search::fold;
use crate::store::index::store::fingerprints_under;
use crate::store::musicbrainz::MusicBrainzDb;
use crate::store::musicbrainz::data::match_details;
use crate::store::userdata::bands::{self, Player, Saved, SongStatus};
use crate::store::userdata::favorites::FavoriteInfo;
use crate::store::userdata::gigs;
use crate::store::userdata::known_files::{BANDS, KnownFile};
use crate::store::userdata::tags::{self, COLORS};
use crate::store::userdata::{UserLibrary, unix_millis};

const UNAVAILABLE: &str = "Bands are unavailable (the user database couldn't be opened)";

/// People in a band, and people playing tracks of one song.
const MAX_MEMBERS: usize = 200;
const MAX_PLAYERS: usize = 1000;

/// Files given a status at once (the client's selections stop there too).
pub const MAX_FILES: usize = 2000;
/// The longest song length typed.
const MAX_LENGTH_S: u32 = 10 * 3600;
/// Tags turned into statuses at once.
const MAX_CONVERTED: usize = 100;

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct PersonView {
    pub id: i64,
    pub name: String,
    /// Shown instead of the name; empty for none.
    pub nickname: String,
    /// The user: one person at most.
    pub is_me: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MemberView {
    pub person: i64,
    /// The band's songs under the root they play in.
    pub songs: u64,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct BandView {
    pub id: i64,
    pub name: String,
    /// One of the tags' colors.
    pub color: String,
    /// By shown name.
    pub members: Vec<MemberView>,
    /// Its songs under the root.
    pub songs: u64,
    pub gigs: u64,
}

/// Everybody by shown name, and every band by name.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct BandCatalog {
    pub people: Vec<PersonView>,
    pub bands: Vec<BandView>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct PlayerView {
    pub person: i64,
    /// 0-based index, and the track's name when saved.
    pub track: u8,
    pub track_name: String,
    /// A track setup; `None` for the track's default.
    pub setup: Option<i64>,
}

/// A file a band plays.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct SongView {
    /// What a gig's set list names it by.
    pub id: i64,
    pub band: i64,
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub exists: bool,
    /// Find can look for it: it has a fingerprint and the server an index.
    pub can_find: bool,
    pub status: SongStatus,
    /// As the band plays it, typed; else the file's MusicBrainz song's
    /// (seconds).
    pub length_s: Option<u32>,
    pub mb_length_s: Option<u32>,
    pub players: Vec<PlayerView>,
}

/// A new person (no `id`) or all there's to know of one.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct PersonEdit {
    #[serde(default)]
    pub id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub is_me: bool,
}

/// A new band (no `id`) or one changed.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct BandEdit {
    #[serde(default)]
    pub id: Option<i64>,
    pub name: String,
    /// `None` keeps it (a new band: the next one).
    #[serde(default)]
    pub color: Option<String>,
    /// Who isn't here any more leaves the band's line-ups too.
    #[serde(default)]
    pub members: Vec<i64>,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PlayerEdit {
    pub person: i64,
    pub track: u8,
    #[serde(default)]
    pub setup: Option<i64>,
}

/// Who plays what in `band`'s song `path`, instead of who did; nobody
/// makes it a song without players.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct LineUp {
    pub band: i64,
    pub path: String,
    pub players: Vec<PlayerEdit>,
}

/// What [`StatusEdit`] makes of the files: songs with a status, or no song
/// of the band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusChoice {
    /// Out of the band's songs, with their line-ups.
    None,
    #[serde(untagged)]
    Song(SongStatus),
}

/// Where the files `paths` stand in `band`; those it doesn't play yet are
/// its songs from now on.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct StatusEdit {
    pub band: i64,
    pub paths: Vec<String>,
    pub status: StatusChoice,
}

/// What [`BandService::set_status`] did: files changed, and left alone (no
/// longer there; or no song of the band, for those taken out).
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusSet {
    pub changed: usize,
    pub skipped: usize,
}

/// A tag whose files get a status.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TagStatus {
    pub tag: i64,
    pub status: SongStatus,
}

/// Tags (a `band:` namespace's) turned into statuses in `band`.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct TagConversion {
    pub band: i64,
    pub tags: Vec<TagStatus>,
}

/// `params` with the files its band words stand for, next to its tags'.
pub fn with_band_songs(
    userdata: Option<&UserLibrary>,
    mut params: SearchParams,
) -> Result<SearchParams, ServiceError> {
    if !params.bands.is_set() {
        return Ok(params);
    }
    let conn = userdata
        .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))?
        .connect()?;
    let found = bands::paths_matching(&conn, &params.bands)?;
    let mut tagged = params.tagged.as_deref().cloned().unwrap_or_default();
    if let Some(only) = found.only {
        tagged.only = Some(match tagged.only {
            None => only,
            Some(before) => {
                let kept: HashSet<String> = only.into_iter().collect();
                before
                    .into_iter()
                    .filter(|path| kept.contains(path))
                    .collect()
            }
        });
    }
    tagged.without.extend(found.without);
    params.tagged = Some(Arc::new(tagged));
    Ok(params)
}

/// Where files asked for stand: those the band plays (as stored), the
/// others under the root to add, which of those asked are either, and why
/// the last one left out was.
#[derive(Default)]
struct Placed {
    songs: Vec<String>,
    added: Vec<String>,
    asked: Vec<String>,
    refused: Option<ServiceError>,
}

fn place(played: &HashSet<String>, root: &Path, paths: &[String]) -> Placed {
    let mut placed = Placed::default();
    for raw in paths {
        if played.contains(raw) {
            placed.songs.push(raw.clone());
            placed.asked.push(raw.clone());
            continue;
        }
        match RootedPath::score_file(root, raw).and_then(|path| Ok(path_text(&path)?.to_owned())) {
            Ok(path) if played.contains(&path) => placed.songs.push(path),
            Ok(path) => placed.added.push(path),
            Err(err) => {
                placed.refused = Some(err);
                continue;
            }
        }
        placed.asked.push(raw.clone());
    }
    placed
}

fn invalid(detail: impl Into<String>) -> ServiceError {
    ServiceError::invalid("Invalid band", detail)
}

fn no_such_person() -> ServiceError {
    ServiceError::NotFound("This person is gone".to_owned())
}

fn no_such_band() -> ServiceError {
    ServiceError::NotFound("This band is gone".to_owned())
}

fn check_band(conn: &Connection, id: i64) -> Result<(), ServiceError> {
    if bands::bands(conn)?.iter().any(|band| band.id == id) {
        Ok(())
    } else {
        Err(no_such_band())
    }
}

fn not_a_song() -> ServiceError {
    ServiceError::NotFound("No band plays this file".to_owned())
}

fn catalog_of(conn: &Connection, root: &Path) -> Result<BandCatalog, ServiceError> {
    let mut members = bands::members(conn)?;
    let songs = bands::song_counts(conn, root)?;
    let played = bands::played_counts(conn, root)?;
    let gigs = gigs::counts(conn)?;
    Ok(BandCatalog {
        people: bands::people(conn)?
            .into_iter()
            .map(|person| PersonView {
                id: person.id,
                name: person.name,
                nickname: person.nickname,
                is_me: person.is_me,
            })
            .collect(),
        bands: bands::bands(conn)?
            .into_iter()
            .map(|band| BandView {
                members: members
                    .remove(&band.id)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|person| MemberView {
                        person,
                        songs: played.get(&(band.id, person)).copied().unwrap_or(0),
                    })
                    .collect(),
                songs: songs.get(&band.id).copied().unwrap_or(0),
                gigs: gigs.get(&band.id).copied().unwrap_or(0),
                id: band.id,
                name: band.name,
                color: band.color,
            })
            .collect(),
    })
}

/// `songs` with what's known of their files, by title.
fn views(songs: Vec<bands::Song>, files: Vec<KnownFile>, has_index: bool) -> Vec<SongView> {
    struct Known {
        title: String,
        artist: Option<String>,
        exists: bool,
        can_find: bool,
    }
    let known: HashMap<String, Known> = files
        .into_iter()
        .map(|file| {
            let of_file = Known {
                exists: tune_path::exists(&file.path),
                can_find: has_index && file.fingerprint.is_some(),
                title: file.title,
                artist: file.artist,
            };
            (file.path, of_file)
        })
        .collect();
    let mut views: Vec<SongView> = songs
        .into_iter()
        .map(|song| {
            let file = known.get(&song.path);
            let name = || {
                Path::new(&song.path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            };
            SongView {
                id: song.id,
                band: song.band,
                length_s: song.length_s,
                mb_length_s: None,
                title: file
                    .map(|file| file.title.clone())
                    .filter(|title| !title.is_empty())
                    .or_else(name)
                    .unwrap_or_default(),
                artist: file.and_then(|file| file.artist.clone()),
                exists: file.is_some_and(|file| file.exists),
                can_find: file.is_some_and(|file| file.can_find),
                status: song.status,
                players: song
                    .players
                    .into_iter()
                    .map(|player| PlayerView {
                        person: player.person,
                        track: player.track,
                        track_name: player.track_name,
                        setup: player.setup,
                    })
                    .collect(),
                path: song.path,
            }
        })
        .collect();
    views.sort_by_cached_key(|song| (fold(&song.title), song.path.clone(), song.band));
    views
}

/// The players as stored: members of the band, on tracks of the score
/// (`tracks`: their names); a person once a track.
fn checked_players(
    conn: &Connection,
    line_up: &LineUp,
    tracks: &[String],
) -> Result<Vec<Player>, ServiceError> {
    let members: HashSet<i64> = bands::members(conn)?
        .remove(&line_up.band)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let mut seen = HashSet::new();
    let mut players = Vec::with_capacity(line_up.players.len());
    for player in &line_up.players {
        if !members.contains(&player.person) {
            return Err(invalid("A player isn't in the band (any more)"));
        }
        let name = tracks.get(usize::from(player.track)).ok_or_else(|| {
            invalid(format!(
                "Track {} of {}",
                usize::from(player.track) + 1,
                tracks.len()
            ))
        })?;
        // One deleted meanwhile: the track's default.
        let setup = match player.setup {
            Some(id) if bands::setup_exists(conn, id)? => Some(id),
            _ => None,
        };
        if seen.insert((player.person, player.track)) {
            players.push(Player {
                person: player.person,
                track: player.track,
                track_name: name.clone(),
                setup,
            });
        }
    }
    Ok(players)
}

/// `views` with the length of their files' sure MusicBrainz matches.
fn with_mb_lengths(mut views: Vec<SongView>, db: Option<&MusicBrainzDb>) -> Vec<SongView> {
    let Some(db) = db else {
        return views;
    };
    let paths: Vec<&str> = views.iter().map(|song| song.path.as_str()).collect();
    let found = db
        .connect()
        .map_err(|err| err.to_string())
        .and_then(|conn| match_details(&conn, "main", &paths).map_err(|err| err.to_string()));
    match found {
        Ok(details) => {
            for song in &mut views {
                song.mb_length_s = details
                    .get(&song.path)
                    .and_then(|found| found.length_ms)
                    .and_then(|ms| u32::try_from((ms + 500) / 1000).ok());
            }
        }
        // Only the lengths are lost.
        Err(err) => tracing::warn!("reading MusicBrainz lengths of band songs failed: {err}"),
    }
    views
}

pub struct BandService {
    userdata: Option<Arc<UserLibrary>>,
    index: Option<Arc<LibraryIndex>>,
    musicbrainz: Option<Arc<MusicBrainzDb>>,
    root: PathBuf,
}

impl BandService {
    pub fn new(
        userdata: Option<Arc<UserLibrary>>,
        index: Option<Arc<LibraryIndex>>,
        root: PathBuf,
    ) -> Self {
        Self {
            userdata,
            index,
            musicbrainz: None,
            root,
        }
    }

    /// With MusicBrainz's lengths of the songs' files.
    #[must_use]
    pub fn with_musicbrainz(mut self, db: Option<Arc<MusicBrainzDb>>) -> Self {
        self.musicbrainz = db;
        self
    }

    fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))
    }

    /// Run `work` on the user database, and answer the catalog after it.
    async fn then_catalog(
        &self,
        work: impl FnOnce(&mut Connection) -> Result<(), ServiceError> + Send + 'static,
    ) -> Result<BandCatalog, ServiceError> {
        let userdata = self.userdata()?;
        let root = self.root.clone();
        blocking(move || {
            let mut conn = userdata.connect()?;
            work(&mut conn)?;
            catalog_of(&conn, &root)
        })
        .await
    }

    pub async fn catalog(&self) -> Result<BandCatalog, ServiceError> {
        self.then_catalog(|_| Ok(())).await
    }

    pub async fn save_person(&self, edit: PersonEdit) -> Result<BandCatalog, ServiceError> {
        let name = clean_name(&edit.name, "A person").map_err(invalid)?;
        let nickname = if edit.nickname.trim().is_empty() {
            String::new()
        } else {
            clean_name(&edit.nickname, "A nickname").map_err(invalid)?
        };
        self.then_catalog(move |conn| {
            let now = unix_millis();
            match bands::save_person(conn, edit.id, &name, &nickname, edit.is_me, now)? {
                Saved::Done(_) => Ok(()),
                Saved::NotFound => Err(no_such_person()),
                Saved::NameTaken => Err(ServiceError::Conflict(format!(
                    "Somebody is already shown as \"{}\": give one of them a nickname",
                    bands::shown_name(&name, &nickname)
                ))),
            }
        })
        .await
    }

    /// Delete a person, out of every band and line-up.
    pub async fn remove_person(&self, id: i64) -> Result<BandCatalog, ServiceError> {
        self.then_catalog(move |conn| {
            if bands::remove_person(conn, id)? {
                Ok(())
            } else {
                Err(no_such_person())
            }
        })
        .await
    }

    pub async fn save_band(&self, edit: BandEdit) -> Result<BandCatalog, ServiceError> {
        let name = clean_name(&edit.name, "A band").map_err(invalid)?;
        if let Some(color) = &edit.color
            && !COLORS.contains(&color.as_str())
        {
            return Err(invalid(format!("'{color}' isn't a band color")));
        }
        if edit.members.len() > MAX_MEMBERS {
            return Err(invalid(format!("At most {MAX_MEMBERS} members")));
        }
        self.then_catalog(move |conn| {
            let saved = bands::save_band(
                conn,
                edit.id,
                &name,
                edit.color.as_deref(),
                &edit.members,
                unix_millis(),
            )?;
            match saved {
                Saved::Done(_) => Ok(()),
                Saved::NotFound => Err(no_such_band()),
                Saved::NameTaken => Err(ServiceError::Conflict(format!(
                    "Another band is called \"{name}\""
                ))),
            }
        })
        .await
    }

    /// Delete a band, with its songs and line-ups.
    pub async fn remove_band(&self, id: i64) -> Result<BandCatalog, ServiceError> {
        self.then_catalog(move |conn| {
            if bands::remove_band(conn, id)? {
                Ok(())
            } else {
                Err(no_such_band())
            }
        })
        .await
    }

    /// The bands' songs under the root, by title.
    pub async fn songs(&self) -> Result<Vec<SongView>, ServiceError> {
        let userdata = self.userdata()?;
        let has_index = self.index.is_some();
        let root = self.root.clone();
        let musicbrainz = self.musicbrainz.clone();
        blocking(move || {
            let conn = userdata.connect()?;
            let files = BANDS.under(&conn, &root)?;
            let views = views(bands::songs_under(&conn, &root)?, files, has_index);
            Ok(with_mb_lengths(views, musicbrainz.as_deref()))
        })
        .await
    }

    /// The song the file `path` (under the root) is in each band playing it.
    pub async fn songs_of(&self, path: String) -> Result<Vec<SongView>, ServiceError> {
        let userdata = self.userdata()?;
        let has_index = self.index.is_some();
        let root = self.root.clone();
        let musicbrainz = self.musicbrainz.clone();
        blocking(move || {
            if !Path::new(&path).starts_with(&root) {
                return Err(ServiceError::OutsideRoot);
            }
            let conn = userdata.connect()?;
            let files = BANDS.get(&conn, &path)?.into_iter().collect();
            let views = views(bands::songs_of(&conn, &path)?, files, has_index);
            Ok(with_mb_lengths(views, musicbrainz.as_deref()))
        })
        .await
    }

    /// Save who plays what; the file's songs now.
    pub async fn set_players(&self, line_up: LineUp) -> Result<Vec<SongView>, ServiceError> {
        let userdata = self.userdata()?;
        if line_up.players.len() > MAX_PLAYERS {
            return Err(invalid(format!("At most {MAX_PLAYERS} players")));
        }
        let path = RootedPath::score_file(&self.root, &line_up.path)?.into_path_buf();
        let text = path_text(&path)?.to_owned();
        let of_file = text.clone();
        blocking(move || {
            let mut conn = userdata.connect()?;
            check_band(&conn, line_up.band)?;
            let (ext, bytes) = read_score_file(&path)?;
            let song = parse_song(&ext, &bytes)?;
            let tracks: Vec<String> = song
                .tracks
                .iter()
                .map(|track| track.name.trim().to_owned())
                .collect();
            let players = checked_players(&conn, &line_up, &tracks)?;
            let info = info_from_song(&path, &song);
            let now = unix_millis();
            Ok(bands::set_players(
                &mut conn,
                line_up.band,
                &text,
                &info,
                &players,
                now,
            )?)
        })
        .await?;
        self.songs_of(of_file).await
    }

    /// Give the files their place in a band. A song whose file is gone keeps
    /// one; other files no longer there are skipped, unless none is left.
    pub async fn set_status(&self, edit: StatusEdit) -> Result<StatusSet, ServiceError> {
        let userdata = self.userdata()?;
        if edit.paths.len() > MAX_FILES {
            return Err(ServiceError::invalid(
                "Too many files",
                format!(
                    "At most {MAX_FILES} files at once, got {}",
                    edit.paths.len()
                ),
            ));
        }
        let index = self.index.clone();
        let root = self.root.clone();
        blocking(move || {
            let mut conn = userdata.connect()?;
            check_band(&conn, edit.band)?;
            let status = match edit.status {
                StatusChoice::Song(status) => status,
                StatusChoice::None => {
                    let changed = bands::remove_songs(&mut conn, edit.band, &edit.paths)?;
                    return Ok(StatusSet {
                        changed,
                        skipped: edit.paths.len() - changed,
                    });
                }
            };
            let played = bands::song_paths(&conn, edit.band)?;
            let placed = place(&played, &root, &edit.paths);
            let changed = placed.asked.len();
            if let (0, Some(err)) = (changed, placed.refused) {
                return Err(err);
            }
            let added = infos_of(index.as_deref(), placed.added);
            let now = unix_millis();
            bands::set_status(&mut conn, edit.band, &placed.songs, &added, status, now)?;
            Ok(StatusSet {
                changed,
                skipped: edit.paths.len() - changed,
            })
        })
        .await
    }

    /// Give the files of each tag its status in the band (the later one in
    /// the statuses' order, for a file with two), then take the tag off
    /// them; a tag left on no file is deleted. Files no longer there keep
    /// their tag.
    pub async fn convert_tags(&self, edit: TagConversion) -> Result<StatusSet, ServiceError> {
        let userdata = self.userdata()?;
        if edit.tags.len() > MAX_CONVERTED {
            return Err(invalid(format!("At most {MAX_CONVERTED} tags at once")));
        }
        let index = self.index.clone();
        let root = self.root.clone();
        blocking(move || {
            let mut conn = userdata.connect()?;
            check_band(&conn, edit.band)?;
            let mut order = edit.tags;
            order.sort_by_key(|tag| {
                SongStatus::ALL
                    .iter()
                    .position(|status| *status == tag.status)
            });
            let mut changed = HashSet::new();
            let mut skipped = HashSet::new();
            let nothing = FavoriteInfo {
                title: String::new(),
                artist: None,
                fingerprint: None,
            };
            for TagStatus { tag, status } in order {
                let paths = tags::paths_with(&conn, &[tag])?;
                let played = bands::song_paths(&conn, edit.band)?;
                let placed = place(&played, &root, &paths);
                let added = infos_of(index.as_deref(), placed.added);
                let now = unix_millis();
                bands::set_status(&mut conn, edit.band, &placed.songs, &added, status, now)?;
                let converted: Vec<(String, FavoriteInfo)> = placed
                    .asked
                    .iter()
                    .map(|path| (path.clone(), nothing.clone()))
                    .collect();
                tags::apply(&mut conn, &converted, &[], &[tag], now)?;
                if tags::paths_with(&conn, &[tag])?.is_empty() {
                    tags::remove(&mut conn, tag)?;
                }
                let asked: HashSet<&String> = placed.asked.iter().collect();
                skipped.extend(paths.iter().filter(|path| !asked.contains(path)).cloned());
                changed.extend(placed.asked);
            }
            Ok(StatusSet {
                changed: changed.len(),
                skipped: skipped.difference(&changed).count(),
            })
        })
        .await
    }

    /// The length the band plays its song of the file `path` in (seconds;
    /// `None`: MusicBrainz's, else unknown).
    pub async fn set_length(
        &self,
        band: i64,
        path: String,
        length_s: Option<u32>,
    ) -> Result<(), ServiceError> {
        let userdata = self.userdata()?;
        if length_s.is_some_and(|length| length == 0 || length > MAX_LENGTH_S) {
            return Err(invalid("A song's length is between a second and 10 hours"));
        }
        blocking(move || {
            if bands::set_length(&userdata.connect()?, band, &path, length_s)? {
                Ok(())
            } else {
                Err(not_a_song())
            }
        })
        .await
    }

    /// Take the file out of the band's songs, with its line-up.
    pub async fn remove_song(&self, band: i64, path: String) -> Result<(), ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            if bands::remove_song(&userdata.connect()?, band, &path)? {
                Ok(())
            } else {
                Err(not_a_song())
            }
        })
        .await
    }

    /// Where the moved file `path` may be now, among the indexed files
    /// under the root.
    pub async fn find(&self, path: String) -> Result<Vec<Candidate>, ServiceError> {
        let userdata = self.userdata()?;
        let index = self.index.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "Find needs the library index, which is disabled (--no-index)".to_owned(),
            )
        })?;
        let root = self.root.clone();
        blocking(move || {
            let file = BANDS
                .get(&userdata.connect()?, &path)?
                .ok_or_else(not_a_song)?;
            let target = file.fingerprint.ok_or_else(|| {
                ServiceError::invalid(
                    "Can't find this file",
                    "It couldn't be read when its players were saved",
                )
            })?;
            let indexed = fingerprints_under(&index.connect()?, &root)?;
            Ok(find_candidates(&target, &file.path, indexed))
        })
        .await
    }

    /// Make the songs of the file once at `from` follow it to `raw_to`
    /// (under the root, no band's song yet); how many.
    pub async fn relocate(&self, from: String, raw_to: &str) -> Result<usize, ServiceError> {
        let userdata = self.userdata()?;
        let to = RootedPath::score_file(&self.root, raw_to)?.into_path_buf();
        let index = self.index.clone();
        blocking(move || {
            let mut conn = userdata.connect()?;
            BANDS.get(&conn, &from)?.ok_or_else(not_a_song)?;
            let text = path_text(&to)?.to_owned();
            if text != from && BANDS.get(&conn, &text)?.is_some() {
                return Err(ServiceError::Conflict(
                    "A band already plays that file".to_owned(),
                ));
            }
            let mut moved = 0;
            for (path, info) in infos_of(index.as_deref(), vec![text]) {
                moved = bands::relocate(&mut conn, &from, &path, &info)?;
            }
            Ok(moved)
        })
        .await
    }

    /// Take the file once at `path` out of every band; how many.
    pub async fn forget(&self, path: String) -> Result<usize, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || Ok(bands::forget_file(&userdata.connect()?, &path)?)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::index::run::run_index;
    use crate::service::moved_files::follow_moved_files;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    struct Library {
        _dir: tempfile::TempDir,
        root: PathBuf,
        userdata: Arc<UserLibrary>,
        index: Arc<LibraryIndex>,
        bands: BandService,
    }

    impl Library {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let dir = tempfile::tempdir()?;
            let base = dir.path().canonicalize()?;
            let root = base.join("scores");
            std::fs::create_dir_all(&root)?;
            let userdata = Arc::new(UserLibrary::open(&base.join("library.db"))?);
            let index = Arc::new(LibraryIndex::open(&base.join("index.db"))?);
            Ok(Self {
                _dir: dir,
                bands: BandService::new(
                    Some(Arc::clone(&userdata)),
                    Some(Arc::clone(&index)),
                    root.clone(),
                ),
                root,
                userdata,
                index,
            })
        }

        fn copy(&self, fixture: &str, to: &str) -> Result<String, Box<dyn std::error::Error>> {
            let from = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../test")
                .join(fixture);
            let path = self.root.join(to);
            std::fs::copy(from, &path)?;
            Ok(path.to_string_lossy().into_owned())
        }

        fn run(&self) -> TestResult {
            run_index(&mut self.index.connect()?, &self.root, false, |_, _, _| {})?;
            follow_moved_files(Some(&self.userdata), &self.index, &self.root);
            Ok(())
        }

        /// A band with Ann in it: (band, Ann).
        async fn duo(&self) -> Result<(i64, i64), ServiceError> {
            let person = PersonEdit {
                name: "Ann".to_owned(),
                ..PersonEdit::default()
            };
            let ann = self.bands.save_person(person).await?.people[0].id;
            let band = BandEdit {
                name: "Duo".to_owned(),
                members: vec![ann],
                ..BandEdit::default()
            };
            Ok((self.bands.save_band(band).await?.bands[0].id, ann))
        }
    }

    fn line_up(band: i64, path: &str, players: &[(i64, u8, Option<i64>)]) -> LineUp {
        LineUp {
            band,
            path: path.to_owned(),
            players: players
                .iter()
                .map(|&(person, track, setup)| PlayerEdit {
                    person,
                    track,
                    setup,
                })
                .collect(),
        }
    }

    #[tokio::test]
    async fn a_line_up_is_checked_against_the_score_and_the_band() -> TestResult {
        let library = Library::new()?;
        let path = library.copy("Demo v5.gp5", "demo.gp5")?;
        let (band, ann) = library.duo().await?;
        let songs = library
            .bands
            .set_players(line_up(
                band,
                &path,
                &[(ann, 0, None), (ann, 0, None), (ann, 1, Some(7))],
            ))
            .await?;
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].title, "Demo for Guitar Pro 5");
        assert_eq!(songs[0].players.len(), 2, "once a track");
        assert!(!songs[0].players[0].track_name.is_empty());
        assert_eq!(songs[0].players[1].setup, None, "no such setup");

        for refused in [
            line_up(band, &path, &[(ann + 1, 0, None)]),
            line_up(band, &path, &[(ann, 99, None)]),
        ] {
            assert!(matches!(
                library.bands.set_players(refused).await,
                Err(ServiceError::Invalid { .. })
            ));
        }
        assert!(matches!(
            library.bands.set_players(line_up(99, &path, &[])).await,
            Err(ServiceError::NotFound(_))
        ));
        let catalog = library.bands.catalog().await?;
        assert_eq!(catalog.bands[0].songs, 1);
        assert_eq!(catalog.bands[0].members[0].songs, 1);
        Ok(())
    }

    fn status(band: i64, paths: &[&String], status: StatusChoice) -> StatusEdit {
        StatusEdit {
            band,
            paths: paths.iter().map(|path| (*path).clone()).collect(),
            status,
        }
    }

    #[tokio::test]
    async fn a_status_makes_files_songs_of_the_band() -> TestResult {
        let library = Library::new()?;
        let demo = library.copy("Demo v5.gp5", "demo.gp5")?;
        let ring = library.copy("let-ring.gp", "ring.gp")?;
        let gone = library.root.join("gone.gp5").to_string_lossy().into_owned();
        let (band, ann) = library.duo().await?;
        library
            .bands
            .set_players(line_up(band, &demo, &[(ann, 0, None)]))
            .await?;
        assert_eq!(
            library.bands.songs().await?[0].status,
            SongStatus::Proposal,
            "what a song starts as"
        );

        let testing = StatusChoice::Song(SongStatus::Testing);
        let set = library
            .bands
            .set_status(status(band, &[&demo, &ring, &gone], testing))
            .await?;
        assert_eq!((set.changed, set.skipped), (2, 1));
        let songs = library.bands.songs().await?;
        assert_eq!(songs.len(), 2);
        assert!(songs.iter().all(|song| song.status == SongStatus::Testing));
        assert!(songs.iter().all(|song| song.can_find), "what's known of it");
        assert!(songs.iter().any(|song| song.players.len() == 1));

        // A song whose file is gone can be dropped all the same.
        std::fs::remove_file(&demo)?;
        let dropped = StatusChoice::Song(SongStatus::Dropped);
        let set = library
            .bands
            .set_status(status(band, &[&demo], dropped))
            .await?;
        assert_eq!((set.changed, set.skipped), (1, 0));
        let songs = library.bands.songs_of(demo.clone()).await?;
        assert_eq!(songs[0].status, SongStatus::Dropped);

        let set = library
            .bands
            .set_status(status(band, &[&demo, &ring, &gone], StatusChoice::None))
            .await?;
        assert_eq!((set.changed, set.skipped), (2, 1));
        assert!(library.bands.songs().await?.is_empty());
        Ok(())
    }

    /// The paths a search with `query` finds.
    fn searched(
        library: &Library,
        query: bands::BandQuery,
    ) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let params = SearchParams {
            bands: query,
            limit: 100,
            ..SearchParams::default()
        };
        let params = with_band_songs(Some(&library.userdata), params)?;
        let conn = library.index.connect()?;
        let found =
            crate::store::index::search::search(&conn, &library.root, &params, &HashSet::new())?;
        let mut paths: Vec<String> = found.results.into_iter().map(|hit| hit.path).collect();
        paths.sort();
        Ok(paths)
    }

    #[tokio::test]
    async fn a_search_keeps_the_files_its_band_words_stand_for() -> TestResult {
        let library = Library::new()?;
        let demo = library.copy("Demo v5.gp5", "demo.gp5")?;
        let ring = library.copy("let-ring.gp", "ring.gp")?;
        let (band, ann) = library.duo().await?;
        library
            .bands
            .set_players(line_up(band, &demo, &[(ann, 0, None)]))
            .await?;
        let dropped = StatusChoice::Song(SongStatus::Dropped);
        library
            .bands
            .set_status(status(band, &[&ring], dropped))
            .await?;
        library.run()?;

        assert_eq!(
            searched(&library, bands::BandQuery::default())?,
            [demo.clone(), ring.clone()]
        );
        let playing = bands::BandQuery {
            song: true,
            players: vec![ann],
            ..bands::BandQuery::default()
        };
        assert_eq!(searched(&library, playing)?, std::slice::from_ref(&demo));
        let not_its = bands::BandQuery {
            without_bands: vec![band],
            ..bands::BandQuery::default()
        };
        assert!(searched(&library, not_its)?.is_empty());

        // Next to tags: both hold.
        let conn = &mut library.userdata.connect()?;
        let calm = tags::TagName {
            namespace: None,
            name: "calm".to_owned(),
        };
        let nothing = FavoriteInfo {
            title: String::new(),
            artist: None,
            fingerprint: None,
        };
        tags::apply(
            conn,
            &[(demo.clone(), nothing.clone()), (ring.clone(), nothing)],
            &[calm],
            &[],
            1,
        )?;
        let calm_id = tags::all(conn)?[0].id;
        let params = SearchParams {
            tags: vec![vec![calm_id]],
            bands: bands::BandQuery {
                song: true,
                statuses: vec![SongStatus::Dropped],
                ..bands::BandQuery::default()
            },
            ..SearchParams::default()
        };
        let params = crate::service::tags::with_tagged(Some(&library.userdata), params)?;
        let params = with_band_songs(Some(&library.userdata), params)?;
        assert_eq!(
            params.tagged.and_then(|tagged| tagged.only.clone()),
            Some(vec![ring])
        );
        assert!(with_band_songs(None, SearchParams::default()).is_ok());
        let asked = SearchParams {
            bands: bands::BandQuery {
                song: true,
                ..bands::BandQuery::default()
            },
            ..SearchParams::default()
        };
        assert!(with_band_songs(None, asked).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn band_tags_become_statuses() -> TestResult {
        let library = Library::new()?;
        let demo = library.copy("Demo v5.gp5", "demo.gp5")?;
        let ring = library.copy("let-ring.gp", "ring.gp")?;
        let gone = library.root.join("gone.gp5").to_string_lossy().into_owned();
        let (band, _) = library.duo().await?;
        let conn = &mut library.userdata.connect()?;
        let tag = |name: &str| tags::TagName {
            namespace: Some("band".to_owned()),
            name: name.to_owned(),
        };
        let nothing = FavoriteInfo {
            title: String::new(),
            artist: None,
            fingerprint: None,
        };
        let on = |paths: &[&String]| -> Vec<(String, FavoriteInfo)> {
            paths
                .iter()
                .map(|path| ((*path).clone(), nothing.clone()))
                .collect()
        };
        tags::apply(conn, &on(&[&demo, &gone]), &[tag("testing")], &[], 1)?;
        tags::apply(conn, &on(&[&demo, &ring]), &[tag("approved")], &[], 1)?;
        tags::apply(conn, &on(&[&ring]), &[tag("live")], &[], 1)?;
        let id = |name: &str| -> Result<i64, Box<dyn std::error::Error>> {
            Ok(tags::all(conn)?
                .into_iter()
                .find(|tag| tag.name == name)
                .ok_or("no tag")?
                .id)
        };
        let (testing, approved) = (id("testing")?, id("approved")?);
        let conversion = |band: i64| TagConversion {
            band,
            tags: vec![
                TagStatus {
                    tag: approved,
                    status: SongStatus::Approved,
                },
                TagStatus {
                    tag: testing,
                    status: SongStatus::Testing,
                },
            ],
        };
        assert!(
            library
                .bands
                .convert_tags(conversion(band + 1))
                .await
                .is_err()
        );
        let done = library.bands.convert_tags(conversion(band)).await?;
        assert_eq!((done.changed, done.skipped), (2, 1));
        let songs = library.bands.songs().await?;
        assert_eq!(songs.len(), 2);
        assert!(
            songs.iter().all(|song| song.status == SongStatus::Approved),
            "the later one"
        );
        let left: Vec<String> = tags::all(conn)?.into_iter().map(|tag| tag.name).collect();
        assert_eq!(left, ["live", "testing"], "approved on no file: gone");
        assert_eq!(
            tags::paths_with(conn, &[testing])?,
            [gone],
            "a file no longer there keeps it"
        );
        let too_many = TagConversion {
            band,
            tags: vec![
                TagStatus {
                    tag: testing,
                    status: SongStatus::Testing,
                };
                MAX_CONVERTED + 1
            ],
        };
        assert!(library.bands.convert_tags(too_many).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn without_one_typed_a_song_has_musicbrainz_length() -> TestResult {
        use crate::store::musicbrainz::data::{
            Artist, Match, Song, Source, put_artist, put_auto_match, put_song,
        };
        let library = Library::new()?;
        let demo = library.copy("Demo v5.gp5", "demo.gp5")?;
        let (band, _) = library.duo().await?;
        let testing = StatusChoice::Song(SongStatus::Testing);
        library
            .bands
            .set_status(status(band, &[&demo], testing))
            .await?;

        let db = MusicBrainzDb::open(&library.root.join("../musicbrainz.db"))?;
        {
            let mut conn = db.connect()?;
            let artist = Artist {
                mbid: "a1".to_owned(),
                name: "Franck".to_owned(),
                sort_name: "Franck".to_owned(),
                ..Artist::default()
            };
            put_artist(&mut conn, &artist, Source::Api, 1)?;
            let song = Song {
                mbid: "s1".to_owned(),
                artist_mbid: "a1".to_owned(),
                title: "Demo".to_owned(),
                length_ms: Some(339_600),
                ..Song::default()
            };
            put_song(&conn, &song, Source::Api, 1)?;
            let found = Match {
                artist_mbid: Some("a1".to_owned()),
                album_mbid: None,
                song_mbid: Some("s1".to_owned()),
                confidence: 100,
            };
            put_auto_match(&conn, &demo, &found, 1)?;
        }
        let bands = BandService::new(
            Some(Arc::clone(&library.userdata)),
            None,
            library.root.clone(),
        )
        .with_musicbrainz(Some(Arc::new(db)));
        let songs = bands.songs().await?;
        assert_eq!(
            (songs[0].length_s, songs[0].mb_length_s),
            (None, Some(340)),
            "rounded"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_song_has_the_length_typed() -> TestResult {
        let library = Library::new()?;
        let demo = library.copy("Demo v5.gp5", "demo.gp5")?;
        let (band, _) = library.duo().await?;
        let testing = StatusChoice::Song(SongStatus::Testing);
        library
            .bands
            .set_status(status(band, &[&demo], testing))
            .await?;
        library
            .bands
            .set_length(band, demo.clone(), Some(340))
            .await?;
        let songs = library.bands.songs_of(demo.clone()).await?;
        assert_eq!((songs[0].length_s, songs[0].mb_length_s), (Some(340), None));
        assert!(songs[0].id > 0);
        for (band, length) in [
            (band, Some(0)),
            (band, Some(MAX_LENGTH_S + 1)),
            (band + 1, Some(60)),
        ] {
            assert!(
                library
                    .bands
                    .set_length(band, demo.clone(), length)
                    .await
                    .is_err()
            );
        }
        library.bands.set_length(band, demo.clone(), None).await?;
        assert_eq!(library.bands.songs().await?[0].length_s, None);
        Ok(())
    }

    #[tokio::test]
    async fn a_status_of_nothing_there_is_refused() -> TestResult {
        let library = Library::new()?;
        let demo = library.copy("Demo v5.gp5", "demo.gp5")?;
        let gone = library.root.join("gone.gp5").to_string_lossy().into_owned();
        let (band, _) = library.duo().await?;
        let testing = StatusChoice::Song(SongStatus::Testing);
        for (edit, what) in [
            (status(band, &[&gone], testing), "no file"),
            (status(band + 1, &[&demo], testing), "no band"),
            (status(band + 1, &[&demo], StatusChoice::None), "no band"),
            (
                status(band, &vec![&demo; MAX_FILES + 1], testing),
                "too many",
            ),
        ] {
            assert!(library.bands.set_status(edit).await.is_err(), "{what}");
        }
        assert!(library.bands.songs().await?.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn a_line_up_follows_a_file_moved_outside_the_app() -> TestResult {
        let library = Library::new()?;
        let old = library.copy("Demo v5.gp5", "demo.gp5")?;
        library.copy("let-ring.gp", "other.gp")?;
        let (band, ann) = library.duo().await?;
        library
            .bands
            .set_players(line_up(band, &old, &[(ann, 0, None)]))
            .await?;
        library.run()?;

        let new = library.root.join("renamed.gp5");
        std::fs::rename(&old, &new)?;
        library.run()?;
        let songs = library.bands.songs().await?;
        assert_eq!(songs.len(), 1);
        assert_eq!(Path::new(&songs[0].path), new);
        assert_eq!((songs[0].exists, songs[0].players.len()), (true, 1));
        Ok(())
    }

    /// The only file with its notes is a song of its own: the two line-ups
    /// aren't mixed, the user is asked.
    #[tokio::test]
    async fn a_moved_song_leaves_another_one_alone() -> TestResult {
        let library = Library::new()?;
        let old = library.copy("Demo v5.gp5", "demo.gp5")?;
        let twin = library.copy("Demo v5.gp5", "twin.gp5")?;
        let (band, ann) = library.duo().await?;
        for path in [&old, &twin] {
            library
                .bands
                .set_players(line_up(band, path, &[(ann, 0, None)]))
                .await?;
        }
        library.run()?;
        std::fs::remove_file(&old)?;
        library.run()?;
        let songs = library.bands.songs().await?;
        assert_eq!(songs.iter().filter(|song| song.exists).count(), 1);
        assert_eq!(songs.iter().filter(|song| song.can_find).count(), 2);
        assert_eq!(library.bands.find(old.clone()).await?.len(), 1);
        assert!(matches!(
            library.bands.relocate(old.clone(), &twin).await,
            Err(ServiceError::Conflict(_))
        ));
        let third = library.copy("let-ring.gp", "third.gp")?;
        assert_eq!(library.bands.relocate(old, &third).await?, 1);
        assert_eq!(library.bands.forget(third).await?, 1);
        library.bands.remove_song(band, twin.clone()).await?;
        assert!(library.bands.remove_song(band, twin).await.is_err());
        assert!(library.bands.songs().await?.is_empty());
        Ok(())
    }
}
