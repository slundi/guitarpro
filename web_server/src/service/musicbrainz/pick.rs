//! Choosing among MusicBrainz's answers for a file (docs/Roadmap-musicbrainz.md,
//! "Matching a file"). Pure functions, tested on real answers.
//!
//! A song exists as many recordings (the album version, the single, live,
//! remasters, compilations: 18 official ones for Queen's "Innuendo"). The
//! song's year is the earliest first release among the matching
//! recordings; its album is the file's when it names one, else the earliest
//! studio album (no compilation, live…) among their releases.

use super::api::{ArtistHit, Recording, Release, ReleaseGroupHit, ReleaseGroupRef, year_of};
use crate::store::musicbrainz::keys::{artist_key, title_key};

/// The song chosen among the recordings found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongPick {
    pub recording_mbid: String,
    pub artist_mbid: String,
    pub title: String,
    pub length_ms: Option<i64>,
    /// The earliest first release of the matching recordings.
    pub year: Option<i64>,
    /// The file's album when one of the releases is it, else the song's
    /// first studio album (or first release).
    pub album: Option<ReleaseGroupRef>,
    /// The album is the one the file names.
    pub album_is_files: bool,
    /// How sure, before the album is weighed (see [`confidence`]).
    pub tier: i64,
}

/// How a file's album was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlbumOutcome {
    /// The file names none.
    NotGiven,
    Exact,
    /// A title containing it, or contained in it.
    Partial,
    NotFound,
}

/// Exact artist and title.
const TIER_EXACT: i64 = 90;
/// Exact artist, one title containing the other ("Innuendo (Live)").
const TIER_PARTIAL_TITLE: i64 = 70;
/// The title, credited under another name MusicBrainz still matched (an
/// alias it knows): unsure.
const TIER_OTHER_NAME: i64 = 55;

/// The file's match confidence (0–100): the song's tier when a song was
/// found, else the artist alone (an unknown song lowers it); the album
/// moves it.
pub fn confidence(song_tier: Option<i64>, title_given: bool, album: AlbumOutcome) -> i64 {
    let base = song_tier.unwrap_or(if title_given { 65 } else { 75 });
    let album_weight = match album {
        AlbumOutcome::NotGiven | AlbumOutcome::Partial => 0,
        AlbumOutcome::Exact => 10,
        AlbumOutcome::NotFound => -5,
    };
    (base + album_weight).clamp(0, 100)
}

fn contains_either(left: &str, right: &str) -> bool {
    left.len() >= 4 && right.len() >= 4 && (left.contains(right) || right.contains(left))
}

/// Whether one of the recording's credited artists is the file's.
fn credits_artist(recording: &Recording, wanted: &str) -> bool {
    recording.artist_credit.iter().any(|credit| {
        artist_key(&credit.name) == wanted
            || artist_key(&credit.artist.name) == wanted
            || artist_key(&credit.artist.sort_name) == wanted
            || credit
                .artist
                .aliases
                .iter()
                .any(|alias| artist_key(&alias.name) == wanted)
    })
}

/// How well a recording matches; `None` when it doesn't.
fn tier(recording: &Recording, wanted_artist: &str, wanted_title: &str) -> Option<i64> {
    let title = title_key(&recording.title);
    let exact_title = title == wanted_title;
    if credits_artist(recording, wanted_artist) {
        if exact_title {
            Some(TIER_EXACT)
        } else if contains_either(&title, wanted_title) {
            Some(TIER_PARTIAL_TITLE)
        } else {
            None
        }
    } else if exact_title && recording.score.is_some_and(|score| score >= 90) {
        Some(TIER_OTHER_NAME)
    } else {
        None
    }
}

/// A release's date for ordering: undated ones last.
fn date_order(release: &Release) -> (bool, String) {
    let date = release.date.clone().unwrap_or_default();
    (date.is_empty(), date)
}

fn is_official(release: &Release) -> bool {
    release.status.as_deref() == Some("Official")
}

/// A studio album: primary type Album, no secondary type (compilation,
/// live, soundtrack…).
fn is_studio_album(group: &ReleaseGroupRef) -> bool {
    group.primary_type.as_deref() == Some("Album") && group.secondary_types.is_empty()
}

/// The release that names the song's album: the file's album if a release
/// is it, else the earliest official studio album, else the earliest
/// official release, else the earliest one.
fn choose_release<'a>(
    releases: &[&'a Release],
    wanted_album: Option<&str>,
) -> Option<(&'a Release, bool)> {
    let earliest = |filter: &dyn Fn(&Release) -> bool| {
        releases
            .iter()
            .copied()
            .filter(|release| release.release_group.is_some() && filter(release))
            .min_by_key(|release| date_order(release))
    };
    if let Some(wanted) = wanted_album {
        let files = earliest(&|release| {
            release
                .release_group
                .as_ref()
                .is_some_and(|group| title_key(&group.title) == wanted)
        });
        if let Some(release) = files {
            return Some((release, true));
        }
    }
    earliest(&|release| {
        is_official(release) && release.release_group.as_ref().is_some_and(is_studio_album)
    })
    .or_else(|| earliest(&is_official))
    .or_else(|| earliest(&|_| true))
    .map(|release| (release, false))
}

/// The song among `recordings` (a search answer) for a file by
/// `wanted_artist` called `wanted_title` (keys), on `wanted_album` (a key)
/// if it names one; `None` when no recording matches.
pub fn pick_song(
    recordings: &[Recording],
    wanted_artist: &str,
    wanted_title: &str,
    wanted_album: Option<&str>,
) -> Option<SongPick> {
    let tiers: Vec<(i64, &Recording)> = recordings
        .iter()
        .filter_map(|recording| Some((tier(recording, wanted_artist, wanted_title)?, recording)))
        .collect();
    let best = tiers.iter().map(|(tier, _)| *tier).max()?;
    let matching: Vec<&Recording> = tiers
        .iter()
        .filter(|(tier, _)| *tier == best)
        .map(|(_, recording)| *recording)
        .collect();
    pick_group(&matching, best, wanted_album)
}

/// A recording found by a search the user asked for that matches neither
/// the file's artist nor its title: offered, ranked last.
const TIER_SEARCHED: i64 = 30;

/// A song a search found, offered to correct a file's match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongCandidate {
    pub pick: SongPick,
    /// The first credited artist's name.
    pub artist_name: String,
    /// The albums its recordings are on, earliest first, with their year.
    pub albums: Vec<(ReleaseGroupRef, Option<i64>)>,
    /// As [`confidence`] would rate it for the file.
    pub confidence: i64,
}

/// Every song among `recordings` (recordings of one artist with one title
/// are one song), best for the file first: how sure (as [`pick_song`]
/// rates them, the ones matching neither artist nor title last), then the
/// earliest.
pub fn song_candidates(
    recordings: &[Recording],
    wanted_artist: &str,
    wanted_title: &str,
    wanted_album: Option<&str>,
) -> Vec<SongCandidate> {
    let mut groups: Vec<((String, String), Vec<&Recording>)> = Vec::new();
    for recording in recordings {
        let Some(credit) = recording.artist_credit.first() else {
            continue;
        };
        let key = (credit.artist.id.clone(), title_key(&recording.title));
        match groups.iter_mut().find(|(group, _)| *group == key) {
            Some((_, members)) => members.push(recording),
            None => groups.push((key, vec![recording])),
        }
    }
    let mut candidates: Vec<SongCandidate> = groups
        .into_iter()
        .filter_map(|(_, members)| {
            let best = members
                .iter()
                .map(|recording| {
                    tier(recording, wanted_artist, wanted_title).unwrap_or(TIER_SEARCHED)
                })
                .max()?;
            let pick = pick_group(&members, best, wanted_album)?;
            let artist_name = members
                .first()
                .and_then(|recording| recording.artist_credit.first())
                .map(|credit| credit.artist.name.clone())
                .unwrap_or_default();
            let outcome = match (wanted_album, pick.album_is_files) {
                (None, _) => AlbumOutcome::NotGiven,
                (Some(_), true) => AlbumOutcome::Exact,
                (Some(_), false) => AlbumOutcome::NotFound,
            };
            Some(SongCandidate {
                confidence: confidence(Some(best), !wanted_title.is_empty(), outcome),
                albums: albums_of(&members),
                artist_name,
                pick,
            })
        })
        .collect();
    candidates.sort_by(|left, right| {
        right.confidence.cmp(&left.confidence).then_with(|| {
            (left.pick.year.is_none(), left.pick.year)
                .cmp(&(right.pick.year.is_none(), right.pick.year))
        })
    });
    candidates
}

/// The albums of the recordings' releases, each once, earliest first.
fn albums_of(recordings: &[&Recording]) -> Vec<(ReleaseGroupRef, Option<i64>)> {
    let mut albums: Vec<(ReleaseGroupRef, Option<i64>)> = Vec::new();
    for release in recordings.iter().flat_map(|recording| &recording.releases) {
        let Some(group) = &release.release_group else {
            continue;
        };
        let year = year_of(release.date.as_deref());
        match albums.iter_mut().find(|(known, _)| known.id == group.id) {
            Some((_, known_year)) => {
                if year.is_some() && (known_year.is_none() || year < *known_year) {
                    *known_year = year;
                }
            }
            None => albums.push((group.clone(), year)),
        }
    }
    albums.sort_by_key(|(group, year)| (year.is_none(), *year, group.title.clone()));
    albums
}

/// The song made of `matching` (recordings of it, all at tier `best`):
/// its year, album and the recording on that album.
fn pick_group(matching: &[&Recording], best: i64, wanted_album: Option<&str>) -> Option<SongPick> {
    let year = matching
        .iter()
        .filter_map(|recording| year_of(recording.first_release_date.as_deref()))
        .min();
    let releases: Vec<&Release> = matching
        .iter()
        .flat_map(|recording| &recording.releases)
        .collect();
    let chosen = choose_release(&releases, wanted_album);
    // The recording on that release, else the earliest first released.
    let first_released = |recording: &&&Recording| {
        let date = recording.first_release_date.clone().unwrap_or_default();
        (date.is_empty(), date)
    };
    let recording = chosen
        .and_then(|(release, _)| {
            matching
                .iter()
                .filter(|recording| {
                    recording
                        .releases
                        .iter()
                        .any(|candidate| candidate.id == release.id)
                })
                .min_by_key(first_released)
        })
        .or_else(|| matching.iter().min_by_key(first_released))?;
    let credit = recording.artist_credit.first()?;
    Some(SongPick {
        recording_mbid: recording.id.clone(),
        artist_mbid: credit.artist.id.clone(),
        title: recording.title.clone(),
        length_ms: recording
            .length
            .or_else(|| matching.iter().find_map(|other| other.length)),
        year,
        album: chosen.and_then(|(release, _)| release.release_group.clone()),
        album_is_files: chosen.is_some_and(|(_, files)| files),
        tier: best,
    })
}

/// The artist among search hits whose name, sort name or an alias is
/// `wanted` (a key), the best scored; `None` when none is.
pub fn pick_artist(hits: &[ArtistHit], wanted: &str) -> Option<(String, Option<i64>)> {
    hits.iter()
        .filter(|hit| {
            artist_key(&hit.name) == wanted
                || artist_key(&hit.sort_name) == wanted
                || hit
                    .aliases
                    .iter()
                    .any(|alias| artist_key(&alias.name) == wanted)
        })
        .max_by_key(|hit| hit.score.unwrap_or(0))
        .map(|hit| (hit.id.clone(), hit.score))
}

/// The release group among search hits called `wanted` (a key): a studio
/// album first, then the earliest; else one containing it (or contained).
pub fn pick_album(hits: &[ReleaseGroupHit], wanted: &str) -> Option<(String, AlbumOutcome)> {
    let order = |hit: &&ReleaseGroupHit| {
        let studio = hit.primary_type.as_deref() == Some("Album") && hit.secondary_types.is_empty();
        let date = hit.first_release_date.clone().unwrap_or_default();
        (!studio, date.is_empty(), date)
    };
    let exact = hits
        .iter()
        .filter(|hit| title_key(&hit.title) == wanted)
        .min_by_key(order);
    if let Some(hit) = exact {
        return Some((hit.id.clone(), AlbumOutcome::Exact));
    }
    hits.iter()
        .filter(|hit| contains_either(&title_key(&hit.title), wanted))
        .min_by_key(order)
        .map(|hit| (hit.id.clone(), AlbumOutcome::Partial))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::musicbrainz::api::tests::{
        ARTIST_SEARCH, RECORDING_SEARCH, RELEASE_GROUP_SEARCH,
    };
    use crate::service::musicbrainz::api::{ArtistSearch, RecordingSearch, ReleaseGroupSearch};

    fn recordings() -> Vec<Recording> {
        serde_json::from_str::<RecordingSearch>(RECORDING_SEARCH)
            .expect("fixture")
            .recordings
    }

    #[test]
    fn the_song_is_the_album_version_with_its_first_release_year() {
        let pick = pick_song(&recordings(), "queen", "innuendo", None).expect("a song");
        // The single came out on 1991-01-14: the song's year, and the
        // recording on the studio album "Innuendo" (not the compilations).
        assert_eq!(pick.year, Some(1991));
        assert!(pick.recording_mbid.starts_with("d51f5429"), "{pick:?}");
        let album = pick.album.as_ref().expect("an album");
        assert_eq!(
            (album.title.as_str(), album.primary_type.as_deref()),
            ("Innuendo", Some("Album"))
        );
        assert!(album.secondary_types.is_empty());
        assert!(!pick.album_is_files);
        assert_eq!(pick.artist_mbid, "0383dadf-2a4e-4d10-a46a-e9e041da8eb3");
        assert_eq!(pick.length_ms, Some(392_000));
        assert_eq!(pick.tier, TIER_EXACT);
    }

    #[test]
    fn the_files_album_wins_when_a_release_is_it() {
        let wanted = title_key("The Greatest 3");
        let pick = pick_song(&recordings(), "queen", "innuendo", Some(&wanted)).expect("a song");
        assert!(pick.album_is_files);
        assert_eq!(
            pick.album.map(|album| album.title).as_deref(),
            Some("The Greatest 3")
        );
        // Its recording, and still the song's first year.
        assert!(
            pick.recording_mbid.starts_with("9f83e61e"),
            "{}",
            pick.recording_mbid
        );
        assert_eq!(pick.year, Some(1991));
        // An album no release is: the default one, and it doesn't count.
        let unknown =
            pick_song(&recordings(), "queen", "innuendo", Some("nosuchalbum")).expect("a song");
        assert!(!unknown.album_is_files);
    }

    #[test]
    fn a_search_offers_each_song_once_best_first_with_its_albums() {
        let mut found = recordings();
        // The same title by another artist: another song.
        let mut cover = found[0].clone();
        cover.id = "cover".to_owned();
        cover.artist_credit[0].artist.id = "other".to_owned();
        cover.artist_credit[0].artist.name = "Cover Band".to_owned();
        cover.artist_credit[0].artist.sort_name = "Cover Band".to_owned();
        cover.artist_credit[0].name = "Cover Band".to_owned();
        cover.artist_credit[0].artist.aliases.clear();
        cover.score = Some(40);
        found.push(cover);

        let candidates = song_candidates(&found, "queen", "innuendo", None);
        let names: Vec<(&str, i64)> = candidates
            .iter()
            .map(|candidate| (candidate.artist_name.as_str(), candidate.confidence))
            .collect();
        // Queen's 8 recordings are one song; the cover matches neither the
        // artist nor (by MusicBrainz's score) well enough: last.
        assert_eq!(names, [("Queen", 90), ("Cover Band", TIER_SEARCHED)]);
        let queen = &candidates[0];
        assert!(queen.pick.recording_mbid.starts_with("d51f5429"));
        let albums: Vec<&str> = queen
            .albums
            .iter()
            .map(|(group, _)| group.title.as_str())
            .collect();
        assert!(
            albums.contains(&"Innuendo") && albums.contains(&"The Greatest 3"),
            "{albums:?}"
        );
        assert!(
            queen
                .albums
                .windows(2)
                .all(|pair| (pair[0].1.is_none(), pair[0].1) <= (pair[1].1.is_none(), pair[1].1)),
            "earliest first"
        );

        // The file's album found: surer.
        let greatest = title_key("The Greatest 3");
        let with_album = song_candidates(&found, "queen", "innuendo", Some(&greatest));
        assert_eq!(with_album[0].confidence, 100);
        let missing = song_candidates(&found, "queen", "innuendo", Some("nosuchalbum"));
        assert_eq!(missing[0].confidence, 85);
        assert!(song_candidates(&[], "queen", "innuendo", None).is_empty());
    }

    #[test]
    fn other_artists_and_titles_dont_match() {
        assert_eq!(
            pick_song(&recordings(), "beatles", "innuendo", None).map(|pick| pick.tier),
            Some(TIER_OTHER_NAME)
        );
        assert_eq!(pick_song(&recordings(), "beatles", "heyjude", None), None);
        assert_eq!(pick_song(&recordings(), "queen", "headlong", None), None);
        assert_eq!(pick_song(&[], "queen", "innuendo", None), None);
        let partial = pick_song(&recordings(), "queen", "innuendolive", None).expect("contained");
        assert_eq!(partial.tier, TIER_PARTIAL_TITLE);
    }

    #[test]
    fn artists_match_by_name_sort_name_or_alias() {
        let hits = serde_json::from_str::<ArtistSearch>(ARTIST_SEARCH)
            .expect("fixture")
            .artists;
        let gnr = "eeb1195b-f213-4ce1-b28c-8565211f8e43";
        for name in ["Guns N' Roses", "Guns N Roses", "Guns and Roses"] {
            assert_eq!(
                pick_artist(&hits, &artist_key(name))
                    .map(|(mbid, _)| mbid)
                    .as_deref(),
                Some(gnr),
                "{name}"
            );
        }
        assert_eq!(pick_artist(&hits, &artist_key("Guns")), None, "no guess");
    }

    #[test]
    fn albums_prefer_the_studio_album_then_contained_titles() {
        let hits = serde_json::from_str::<ReleaseGroupSearch>(RELEASE_GROUP_SEARCH)
            .expect("fixture")
            .release_groups;
        // "Innuendo" is a single and an album: the album.
        assert_eq!(
            pick_album(&hits, "innuendo"),
            Some((
                "daf57856-a734-3441-b0fd-26aa5f28ca64".to_owned(),
                AlbumOutcome::Exact
            ))
        );
        assert_eq!(
            pick_album(&hits, "fivelive").map(|(_, outcome)| outcome),
            Some(AlbumOutcome::Partial)
        );
        assert_eq!(pick_album(&hits, "jazz"), None);
    }

    #[test]
    fn confidence_weighs_the_song_then_the_album() {
        assert_eq!(confidence(Some(TIER_EXACT), true, AlbumOutcome::Exact), 100);
        assert_eq!(
            confidence(Some(TIER_EXACT), true, AlbumOutcome::NotGiven),
            90
        );
        assert_eq!(
            confidence(Some(TIER_EXACT), true, AlbumOutcome::NotFound),
            85
        );
        assert_eq!(
            confidence(Some(TIER_OTHER_NAME), true, AlbumOutcome::Partial),
            55
        );
        // The artist alone: sure of it, less when the song wasn't found.
        assert_eq!(confidence(None, false, AlbumOutcome::NotGiven), 75);
        assert_eq!(confidence(None, true, AlbumOutcome::NotGiven), 65);
        assert_eq!(confidence(None, false, AlbumOutcome::Exact), 85);
    }
}
