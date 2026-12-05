//! The dumps' lines (one entity each, the web service's JSON with every
//! relation included) and which of them a library needs. Pure functions,
//! tested on real lines (`fixtures/dump_*.jsonl`, 2026-12-02 dump).

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use crate::service::musicbrainz::api::{
    ArtistLookup, Credit, Genre, Relation, genre_names, links, year_of,
};
use crate::store::musicbrainz::data::{Album, Artist, Song};
use crate::store::musicbrainz::keys::{artist_key, pair_key, title_key};

/// A `release-group` line.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DumpReleaseGroup {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(rename = "primary-type")]
    pub primary_type: Option<String>,
    #[serde(rename = "first-release-date")]
    pub first_release_date: Option<String>,
    #[serde(default)]
    pub genres: Vec<Genre>,
    #[serde(default)]
    pub relations: Vec<Relation>,
    #[serde(rename = "artist-credit", default)]
    pub artist_credit: Vec<Credit>,
}

/// A `release` line: its group, cover flag and tracks.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DumpRelease {
    pub id: String,
    pub date: Option<String>,
    #[serde(rename = "release-group")]
    pub release_group: Option<DumpGroupRef>,
    #[serde(rename = "cover-art-archive")]
    pub cover_art_archive: Option<CoverArt>,
    #[serde(rename = "artist-credit", default)]
    pub artist_credit: Vec<Credit>,
    #[serde(default)]
    pub media: Vec<Medium>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DumpGroupRef {
    pub id: String,
    #[serde(rename = "first-release-date")]
    pub first_release_date: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CoverArt {
    #[serde(default)]
    pub front: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Medium {
    #[serde(default)]
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Track {
    pub recording: Option<DumpRecording>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DumpRecording {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub length: Option<i64>,
    #[serde(default)]
    pub genres: Vec<Genre>,
    #[serde(rename = "artist-credit", default)]
    pub artist_credit: Vec<Credit>,
}

/// What the library has: its artists' keys, and its songs as artist and
/// title keys ([`pair_key`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Library {
    pub artists: HashSet<String>,
    pub songs: HashSet<String>,
}

impl Library {
    /// From the files' artists and titles.
    pub fn from_files<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut library = Self::default();
        for (artist, title) in files {
            let artist = artist_key(artist);
            if artist.is_empty() {
                continue;
            }
            let title = title_key(title);
            if !title.is_empty() {
                library.songs.insert(pair_key(&artist, &title));
            }
            library.artists.insert(artist);
        }
        library
    }
}

/// The artists kept so far: their library keys (the names they matched).
pub type KeptArtists = HashMap<String, Vec<String>>;

/// The library keys an artist's names match (name, sort name, aliases).
pub fn matching_keys<'a>(
    names: impl IntoIterator<Item = &'a str>,
    library: &Library,
) -> Vec<String> {
    let mut keys: Vec<String> = names
        .into_iter()
        .map(artist_key)
        .filter(|key| library.artists.contains(key))
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// An artist of the library (by a name), and the keys it matched.
pub fn keep_artist(artist: ArtistLookup, library: &Library) -> Option<(Artist, Vec<String>)> {
    let names = std::iter::once(artist.name.as_str())
        .chain(std::iter::once(artist.sort_name.as_str()))
        .chain(artist.aliases.iter().map(|alias| alias.name.as_str()));
    let keys = matching_keys(names, library);
    if keys.is_empty() {
        return None;
    }
    let kept = Artist {
        genres: genre_names(&artist.genres),
        links: links(&artist.relations),
        area: artist
            .area
            .map(|area| area.name)
            .filter(|name| !name.is_empty()),
        aliases: artist.aliases.into_iter().map(|alias| alias.name).collect(),
        mbid: artist.id,
        name: artist.name,
        sort_name: artist.sort_name,
        artist_type: artist.artist_type,
        country: artist.country,
    };
    Some((kept, keys))
}

/// The first credited artist that's kept.
fn kept_credit<'a>(credits: &'a [Credit], kept: &KeptArtists) -> Option<&'a str> {
    credits
        .iter()
        .map(|credit| credit.artist.id.as_str())
        .find(|mbid| kept.contains_key(*mbid))
}

/// An album credited to a kept artist.
pub fn keep_album(group: DumpReleaseGroup, kept: &KeptArtists) -> Option<Album> {
    let artist_mbid = kept_credit(&group.artist_credit, kept)?.to_owned();
    Some(Album {
        year: year_of(group.first_release_date.as_deref()),
        genres: genre_names(&group.genres),
        links: links(&group.relations),
        mbid: group.id,
        artist_mbid,
        title: group.title,
        primary_type: group.primary_type,
    })
}

/// What a release brings: the library's songs on it (with the year and
/// album of this release), and its group's cover when it has a front one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseFinds {
    pub songs: Vec<Song>,
    /// (album, release with a front cover).
    pub cover: Option<(String, String)>,
}

/// The library's songs on a release by a kept artist (a track's own credit
/// first, else the release's), and its cover.
pub fn keep_release(release: DumpRelease, kept: &KeptArtists, library: &Library) -> ReleaseFinds {
    let Some(group) = release.release_group else {
        return ReleaseFinds::default();
    };
    let release_artist = kept_credit(&release.artist_credit, kept);
    let year =
        year_of(group.first_release_date.as_deref()).or_else(|| year_of(release.date.as_deref()));
    let mut songs = Vec::new();
    for recording in release
        .media
        .into_iter()
        .flat_map(|medium| medium.tracks)
        .filter_map(|track| track.recording)
    {
        let Some(artist_mbid) = kept_credit(&recording.artist_credit, kept).or(release_artist)
        else {
            continue;
        };
        let title = title_key(&recording.title);
        let in_library = kept.get(artist_mbid).is_some_and(|keys| {
            keys.iter()
                .any(|key| library.songs.contains(&pair_key(key, &title)))
        });
        if !in_library {
            continue;
        }
        songs.push(Song {
            artist_mbid: artist_mbid.to_owned(),
            genres: Some(genre_names(&recording.genres)),
            mbid: recording.id,
            title: recording.title,
            length_ms: recording.length,
            year,
            album_mbid: Some(group.id.clone()),
        });
    }
    let has_front = release.cover_art_archive.is_some_and(|cover| cover.front);
    let cover = (has_front && release_artist.is_some()).then(|| (group.id.clone(), release.id));
    ReleaseFinds { songs, cover }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARTISTS: &str = include_str!("../fixtures/dump_artist.jsonl");
    const GROUPS: &str = include_str!("../fixtures/dump_release_group.jsonl");
    const RELEASES: &str = include_str!("../fixtures/dump_release.jsonl");

    fn parse<T: serde::de::DeserializeOwned>(lines: &str) -> Vec<T> {
        lines
            .lines()
            .map(|line| serde_json::from_str(line).expect("a real dump line"))
            .collect()
    }

    #[test]
    fn the_library_keys_its_artists_and_songs() {
        let library = Library::from_files([
            ("The Beatles", "Hey Jude (Remastered)"),
            (" ", "Nothing"),
            ("Queen", ""),
        ]);
        assert_eq!(
            library.artists,
            HashSet::from(["beatles".to_owned(), "queen".to_owned()])
        );
        assert_eq!(
            library.songs,
            HashSet::from([pair_key("beatles", "heyjude")])
        );
    }

    #[test]
    fn artists_are_kept_by_name_sort_name_or_alias() {
        let artists: Vec<ArtistLookup> = parse(ARTISTS);
        assert_eq!(artists.len(), 3);
        // "Bass-O-Matic" (an alias) and "Ivy Smith" (the name); not the third.
        let library = Library::from_files([("Bass O Matic", "x"), ("ivy smith", "y")]);
        let kept: Vec<(Artist, Vec<String>)> = artists
            .into_iter()
            .filter_map(|artist| keep_artist(artist, &library))
            .collect();
        assert_eq!(kept.len(), 2);
        let (bassomatic, keys) = &kept[0];
        assert_eq!(
            (
                bassomatic.name.as_str(),
                bassomatic.artist_type.as_deref(),
                bassomatic.country.as_deref()
            ),
            ("Bassomatic", Some("Group"), Some("GB"))
        );
        assert_eq!(keys, &["bassomatic"]);
        assert!(!bassomatic.genres.is_empty());
        assert!(!bassomatic.links.is_empty());
        assert!(
            bassomatic
                .aliases
                .iter()
                .any(|alias| alias == "Bass-O-Matic")
        );
        assert_eq!(kept[1].0.name, "Ivy Smith");
    }

    #[test]
    fn albums_of_kept_artists_are_kept() {
        let groups: Vec<DumpReleaseGroup> = parse(GROUPS);
        // Mel & George: credited to George Shearing and Mel Tormé.
        let kept = KeptArtists::from([(
            "4439c2fd-a754-4f6a-b3a6-791b47726156".to_owned(),
            vec!["meltorme".to_owned()],
        )]);
        let albums: Vec<Album> = groups
            .into_iter()
            .filter_map(|group| keep_album(group, &kept))
            .collect();
        assert_eq!(albums.len(), 1);
        let album = &albums[0];
        assert_eq!(
            (
                album.title.as_str(),
                album.year,
                album.primary_type.as_deref()
            ),
            (
                "Mel & George \"Do\" World War II",
                Some(1991),
                Some("Album")
            )
        );
        assert_eq!(album.artist_mbid, "4439c2fd-a754-4f6a-b3a6-791b47726156");
        assert!(!album.genres.is_empty() && !album.links.is_empty());
    }

    #[test]
    fn only_library_songs_of_a_release_are_kept_with_its_year_and_cover() {
        let releases: Vec<DumpRelease> = parse(RELEASES);
        let puppies = "86f78011-5087-48d2-8922-c381d2eb0c40";
        let kept = KeptArtists::from([(puppies.to_owned(), vec!["sickpuppies".to_owned()])]);
        let library =
            Library::from_files([("Sick Puppies", "Alone"), ("Sick Puppies", "Not On It")]);
        let finds = keep_release(releases[0].clone(), &kept, &library);
        let songs: Vec<(&str, Option<i64>, Option<i64>)> = finds
            .songs
            .iter()
            .map(|song| (song.title.as_str(), song.year, song.length_ms))
            .collect();
        assert_eq!(songs, [("Alone", Some(2003), Some(190_160))]);
        assert_eq!(
            finds.songs[0].album_mbid.as_deref(),
            Some("e7559e32-e13d-3c83-8cc2-53b46d54a924")
        );
        assert_eq!(
            finds.cover,
            Some((
                "e7559e32-e13d-3c83-8cc2-53b46d54a924".to_owned(),
                "572c5285-b274-4451-8971-f9aa3c844487".to_owned()
            ))
        );
        // No front cover, an artist not kept: nothing.
        assert_eq!(
            keep_release(releases[1].clone(), &kept, &library),
            ReleaseFinds::default()
        );
    }
}
