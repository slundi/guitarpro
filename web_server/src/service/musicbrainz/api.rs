//! The MusicBrainz web service's JSON (`/ws/2`, `fmt=json`): only the
//! fields the crawler reads, every one optional or defaulted (MusicBrainz
//! leaves out what it doesn't know). The tests parse real answers saved in
//! `fixtures/` (Queen, "Innuendo", 2026-12-05).

use serde::Deserialize;

use crate::store::musicbrainz::data::Link;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct RecordingSearch {
    #[serde(default)]
    pub recordings: Vec<Recording>,
}

/// A recording, from a search or a lookup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Recording {
    pub id: String,
    #[serde(default)]
    pub title: String,
    /// Milliseconds.
    pub length: Option<i64>,
    /// Search only: 0–100.
    pub score: Option<i64>,
    #[serde(rename = "first-release-date")]
    pub first_release_date: Option<String>,
    #[serde(rename = "artist-credit", default)]
    pub artist_credit: Vec<Credit>,
    #[serde(default)]
    pub releases: Vec<Release>,
    #[serde(default)]
    pub genres: Vec<Genre>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Credit {
    /// As credited ("Queen", "Freddie Mercury & Montserrat Caballé"…).
    #[serde(default)]
    pub name: String,
    pub artist: CreditArtist,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct CreditArtist {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "sort-name", default)]
    pub sort_name: String,
    #[serde(default)]
    pub aliases: Vec<Alias>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Alias {
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub id: String,
    #[serde(default)]
    pub title: String,
    /// Official, Promotion, Bootleg, Pseudo-Release…
    pub status: Option<String>,
    /// "1991", "1991-01", "1991-01-14", or "".
    pub date: Option<String>,
    #[serde(rename = "release-group")]
    pub release_group: Option<ReleaseGroupRef>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ReleaseGroupRef {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(rename = "primary-type")]
    pub primary_type: Option<String>,
    /// Compilation, Live, Remix, Soundtrack…
    #[serde(rename = "secondary-types", default)]
    pub secondary_types: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Genre {
    pub name: String,
    #[serde(default)]
    pub count: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ArtistSearch {
    #[serde(default)]
    pub artists: Vec<ArtistHit>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ArtistHit {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "sort-name", default)]
    pub sort_name: String,
    pub score: Option<i64>,
    #[serde(default)]
    pub aliases: Vec<Alias>,
}

/// `/artist/<mbid>?inc=url-rels+genres+aliases`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ArtistLookup {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "sort-name", default)]
    pub sort_name: String,
    #[serde(rename = "type")]
    pub artist_type: Option<String>,
    pub country: Option<String>,
    pub area: Option<Area>,
    #[serde(default)]
    pub genres: Vec<Genre>,
    #[serde(default)]
    pub aliases: Vec<Alias>,
    #[serde(default)]
    pub relations: Vec<Relation>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Area {
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Relation {
    /// "discogs", "wikidata", "official homepage", "allmusic"…
    #[serde(rename = "type", default)]
    pub relation_type: String,
    pub url: Option<Url>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Url {
    #[serde(default)]
    pub resource: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ReleaseGroupSearch {
    #[serde(rename = "release-groups", default)]
    pub release_groups: Vec<ReleaseGroupHit>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ReleaseGroupHit {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub score: Option<i64>,
    #[serde(rename = "primary-type")]
    pub primary_type: Option<String>,
    #[serde(rename = "secondary-types", default)]
    pub secondary_types: Vec<String>,
    #[serde(rename = "first-release-date")]
    pub first_release_date: Option<String>,
}

/// `/release-group/<mbid>?inc=genres+url-rels`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ReleaseGroupLookup {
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
}

/// Genre names, most voted first (ties by name, for a stable order).
pub fn genre_names(genres: &[Genre]) -> Vec<String> {
    let mut sorted: Vec<&Genre> = genres.iter().collect();
    sorted.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.name.cmp(&right.name))
    });
    sorted.into_iter().map(|genre| genre.name.clone()).collect()
}

/// The URL relations as links.
pub fn links(relations: &[Relation]) -> Vec<Link> {
    relations
        .iter()
        .filter_map(|relation| {
            let url = relation.url.as_ref()?;
            (!url.resource.is_empty()).then(|| Link {
                link_type: relation.relation_type.clone(),
                url: url.resource.clone(),
            })
        })
        .collect()
}

/// The year of a MusicBrainz date ("1991-01-14" → 1991); `None` for "" or
/// a date without one.
pub fn year_of(date: Option<&str>) -> Option<i64> {
    let date = date?;
    let year = date.get(..4)?;
    year.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| year.parse().ok())
        .flatten()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const RECORDING_SEARCH: &str = include_str!("fixtures/recording_search.json");
    pub(crate) const RECORDING: &str = include_str!("fixtures/recording.json");
    pub(crate) const ARTIST: &str = include_str!("fixtures/artist.json");
    pub(crate) const ARTIST_SEARCH: &str = include_str!("fixtures/artist_search.json");
    pub(crate) const RELEASE_GROUP: &str = include_str!("fixtures/release_group.json");
    pub(crate) const RELEASE_GROUP_SEARCH: &str =
        include_str!("fixtures/release_group_search.json");

    #[test]
    fn a_real_recording_search_parses() -> Result<(), serde_json::Error> {
        let search: RecordingSearch = serde_json::from_str(RECORDING_SEARCH)?;
        assert_eq!(search.recordings.len(), 8);
        let album_version = search
            .recordings
            .iter()
            .find(|recording| recording.id.starts_with("d51f5429"))
            .expect("the album version");
        assert_eq!(album_version.title, "Innuendo");
        assert_eq!(album_version.length, Some(392_000));
        assert_eq!(
            album_version.first_release_date.as_deref(),
            Some("1991-01-14")
        );
        assert_eq!(album_version.artist_credit[0].artist.name, "Queen");
        let groups: Vec<&str> = album_version
            .releases
            .iter()
            .filter_map(|release| release.release_group.as_ref())
            .filter_map(|group| group.primary_type.as_deref())
            .collect();
        assert_eq!(groups, ["Album", "Single"]);
        Ok(())
    }

    #[test]
    fn real_lookups_parse() -> Result<(), serde_json::Error> {
        let artist: ArtistLookup = serde_json::from_str(ARTIST)?;
        assert_eq!(
            (
                artist.name.as_str(),
                artist.artist_type.as_deref(),
                artist.country.as_deref()
            ),
            ("Queen", Some("Group"), Some("GB"))
        );
        assert_eq!(
            artist.area.map(|area| area.name).as_deref(),
            Some("United Kingdom")
        );
        assert!(!links(&artist.relations).is_empty());
        assert!(!genre_names(&artist.genres).is_empty());

        let group: ReleaseGroupLookup = serde_json::from_str(RELEASE_GROUP)?;
        assert_eq!(group.primary_type.as_deref(), Some("Album"));
        assert_eq!(year_of(group.first_release_date.as_deref()), Some(1991));
        let genres = genre_names(&group.genres);
        assert!(genres.iter().any(|genre| genre == "art rock"), "{genres:?}");
        let discogs = links(&group.relations)
            .into_iter()
            .find(|link| link.link_type == "discogs");
        assert_eq!(
            discogs.map(|link| link.url).as_deref(),
            Some("https://www.discogs.com/master/19705")
        );

        let recording: Recording = serde_json::from_str(RECORDING)?;
        assert!(recording.genres.is_empty(), "recordings rarely have genres");
        let artists: ArtistSearch = serde_json::from_str(ARTIST_SEARCH)?;
        assert_eq!(artists.artists[0].name, "Guns N’ Roses");
        let groups: ReleaseGroupSearch = serde_json::from_str(RELEASE_GROUP_SEARCH)?;
        assert_eq!(groups.release_groups.len(), 4);
        Ok(())
    }

    #[test]
    fn genres_sort_by_votes_then_name() {
        let genres = [
            Genre {
                name: "rock".to_owned(),
                count: 2,
            },
            Genre {
                name: "art rock".to_owned(),
                count: 16,
            },
            Genre {
                name: "blues".to_owned(),
                count: 2,
            },
        ];
        assert_eq!(genre_names(&genres), ["art rock", "blues", "rock"]);
    }

    #[test]
    fn years_come_from_any_date_precision() {
        assert_eq!(year_of(Some("1991-01-14")), Some(1991));
        assert_eq!(year_of(Some("1991-01")), Some(1991));
        assert_eq!(year_of(Some("1991")), Some(1991));
        assert_eq!(year_of(Some("")), None);
        assert_eq!(year_of(Some("19")), None);
        assert_eq!(year_of(Some("abcd")), None);
        assert_eq!(year_of(None), None);
    }
}
