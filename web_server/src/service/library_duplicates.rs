//! The library-wide duplicate view: every indexed file with the same
//! notation (`guitarpro::analysis::notation`) as another, wherever it is
//! and whatever its title, and how the notations of one song relate.
//!
//! - A **cluster** is the files of one notation: the same timeline and the
//!   same written tracks, whatever their order, format, metadata, mixer.
//! - Two clusters of one **song** (the Search's songs: artist and title
//!   keys; or a sure MusicBrainz match to the same recording) relate when
//!   one **contains** the other (its tracks and timeline, plus more
//!   tracks), they **share** tracks, or (sharing none) their notes are
//!   **similar** enough (the folder scan's similarity).
//! - A **group** is a song: its clusters with copies or a relation (a
//!   copy retitled joins its songs into one).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::Connection;
use serde::Serialize;

use crate::service::fingerprint::similarity;
use crate::store::fingerprint::Fingerprint;
use crate::store::index::IndexError;
use crate::store::index::duplicates::{
    NotationFile, duplicates_signature, fingerprints_of, not_hashed_count, notation_files,
    track_names_of,
};
use crate::store::index::search::fold;

/// Groups a page holds when the request doesn't say.
pub const DEFAULT_LIMIT: usize = 50;
/// The most groups a page holds.
pub const MAX_LIMIT: usize = 500;
/// Notations of one song compared by their notes at most: past it, a
/// "song" is more likely a catch-all title ("Untitled") than one song.
const MAX_FUZZY_CLUSTERS: usize = 200;

/// What to list.
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateQuery {
    /// Text the group's titles, artists or paths contain (case and accents
    /// ignored).
    pub text: Option<String>,
    /// How alike the notes of two notations sharing no track must be to
    /// show (0–1); 1 or more: not compared.
    pub threshold: f64,
    pub offset: usize,
    pub limit: usize,
}

/// A page of groups.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LibraryDuplicates {
    /// Groups matching the text, all pages.
    pub total: usize,
    /// Readable files without a current notation fingerprint: not compared
    /// until a run reads them.
    pub not_hashed: u64,
    pub groups: Vec<DuplicateGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DuplicateGroup {
    /// The song's title and artist: its MusicBrainz names when a file has a
    /// sure match, else those most of its files give.
    pub title: String,
    pub artist: Option<String>,
    /// Its clusters, the most files first.
    pub clusters: Vec<NotationCluster>,
    pub relations: Vec<ClusterRelation>,
    /// The song's other notations: one file each, related to none shown.
    pub other_versions: usize,
}

/// Files of one notation.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NotationCluster {
    /// Its tracks with something written.
    pub tracks: usize,
    /// By path. Their differences are told against the first.
    pub files: Vec<DuplicateCopy>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DuplicateCopy {
    pub path: String,
    pub name: String,
    pub format: String,
    pub size: u64,
    pub title: String,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub tab_writer: Option<String>,
    pub notes_text: Option<String>,
    /// The first file of the cluster with the same bytes (its position),
    /// when an earlier one has them: the same file again.
    pub same_bytes_as: Option<usize>,
    /// Against the cluster's first file.
    pub track_order_differs: bool,
    pub mixer_differs: bool,
    /// Its tracks with something written, in its order.
    pub tracks: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RelationKind {
    /// `from` has all of `to`'s tracks, its timeline, and more tracks.
    Contains,
    /// They have `shared` tracks the same out of `of`.
    Shares,
    /// No track the same, but notes `similarity` alike.
    Similar,
}

/// How two clusters of a group relate (positions in its `clusters`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClusterRelation {
    pub from: usize,
    pub to: usize,
    pub kind: RelationKind,
    pub shared: usize,
    /// The larger cluster's written tracks.
    pub of: usize,
    /// Same time and key signatures, tempo, markers and repeats.
    pub timeline_same: bool,
    /// For [`RelationKind::Similar`] (0–1, 3 decimals).
    pub similarity: Option<f64>,
    /// The names of the tracks that differ (from either side, once each).
    pub differing: Vec<String>,
}

/// What [`Computed`] was made from: the root, the threshold's bits and the
/// index's [`duplicates_signature`].
type ComputedKey = (PathBuf, u64, [i64; 8]);

/// The groups of a root at a threshold, before text filter and paging.
#[derive(Debug)]
struct Computed {
    key: ComputedKey,
    files: Vec<NotationFile>,
    drafts: Vec<GroupDraft>,
    not_hashed: u64,
}

/// The last groups computed: pages and text filters of the same root and
/// threshold reuse them while the index doesn't change.
#[derive(Debug, Default)]
pub struct DuplicateCache {
    last: Mutex<Option<Arc<Computed>>>,
}

impl DuplicateCache {
    fn get(&self, key: &ComputedKey) -> Option<Arc<Computed>> {
        let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        last.as_ref()
            .filter(|computed| &computed.key == key)
            .map(Arc::clone)
    }

    fn put(&self, computed: Arc<Computed>) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(computed);
    }
}

/// The page of `query` from the index, grouping again only when the root,
/// the threshold or the index changed since `cache` was filled.
pub fn library_duplicates(
    conn: &Connection,
    root: &Path,
    query: &DuplicateQuery,
    cache: &DuplicateCache,
) -> Result<LibraryDuplicates, IndexError> {
    let key = (
        root.to_path_buf(),
        query.threshold.to_bits(),
        duplicates_signature(conn)?,
    );
    let computed = match cache.get(&key) {
        Some(computed) => computed,
        None => {
            let computed = Arc::new(compute(conn, key, query.threshold)?);
            cache.put(Arc::clone(&computed));
            computed
        }
    };
    page_of(conn, &computed, query)
}

/// Group the files of `key`'s root.
fn compute(conn: &Connection, key: ComputedKey, threshold: f64) -> Result<Computed, IndexError> {
    let files = notation_files(conn, &key.0)?;
    let not_hashed = not_hashed_count(conn, &key.0)?;
    let mut cache: HashMap<i64, Option<Fingerprint>> = HashMap::new();
    let mut failure = None;
    let drafts = group_files(&files, threshold, |left, right| {
        let mut fingerprint = |id: i64| -> Option<Fingerprint> {
            if let Some(found) = cache.get(&id) {
                return found.clone();
            }
            let found = match fingerprints_of(conn, &[id]) {
                Ok(mut found) => found.remove(&id),
                Err(err) => {
                    failure = Some(err);
                    None
                }
            };
            cache.insert(id, found.clone());
            found
        };
        let (left, right) = (fingerprint(left.id)?, fingerprint(right.id)?);
        Some(similarity(&left, &right))
    });
    if let Some(err) = failure {
        return Err(err);
    }
    Ok(Computed {
        key,
        files,
        drafts,
        not_hashed,
    })
}

/// Filter `computed` by the query's text and cut its page.
fn page_of(
    conn: &Connection,
    computed: &Computed,
    query: &DuplicateQuery,
) -> Result<LibraryDuplicates, IndexError> {
    let Computed {
        files,
        drafts,
        not_hashed,
        ..
    } = computed;
    let text = folded_query(query.text.as_deref());
    let matching: Vec<&GroupDraft> = drafts
        .iter()
        .filter(|draft| matches_text(draft, text.as_deref()))
        .collect();
    let total = matching.len();
    let page: Vec<&GroupDraft> = matching
        .into_iter()
        .skip(query.offset)
        .take(query.limit.clamp(1, MAX_LIMIT))
        .collect();
    let ids: Vec<i64> = page
        .iter()
        .flat_map(|draft| draft.clusters.iter().flatten())
        .map(|&file| files[file].id)
        .collect();
    let names = track_names_of(conn, &ids)?;
    let groups = page
        .into_iter()
        .map(|draft| build_group(files, draft, &names))
        .collect();
    Ok(LibraryDuplicates {
        total,
        not_hashed: *not_hashed,
        groups,
    })
}

// ── Grouping ─────────────────────────────────────────────────────────────────

/// A group before it's shown: clusters of file positions (each by path,
/// the most files first) and their relations.
#[derive(Debug, Clone, PartialEq)]
struct GroupDraft {
    clusters: Vec<Vec<usize>>,
    relations: Vec<RelationDraft>,
    /// Notations of the song not shown: no copy, no relation.
    other_versions: usize,
    /// Folded artist and title, to sort by.
    sort_key: (String, String),
    /// Its names and its files' titles, artists and paths, folded: what a
    /// text filter looks in.
    haystack: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct RelationDraft {
    from: usize,
    to: usize,
    kind: RelationKind,
    shared: usize,
    of: usize,
    timeline_same: bool,
    similarity: Option<f64>,
}

/// A file's written tracks' hashes, in its order.
fn written(file: &NotationFile) -> Vec<u64> {
    file.tracks
        .iter()
        .filter(|(_, written)| *written)
        .map(|(hash, _)| *hash)
        .collect()
}

/// [`written`], sorted: what a cluster's files share.
fn written_sorted(file: &NotationFile) -> Vec<u64> {
    let mut hashes = written(file);
    hashes.sort_unstable();
    hashes
}

/// How many of two sorted lists' items they share (repeats counted).
fn shared_count(left: &[u64], right: &[u64]) -> usize {
    let (mut left_at, mut right_at, mut shared) = (0, 0, 0);
    while left_at < left.len() && right_at < right.len() {
        match left[left_at].cmp(&right[right_at]) {
            std::cmp::Ordering::Less => left_at += 1,
            std::cmp::Ordering::Greater => right_at += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                left_at += 1;
                right_at += 1;
            }
        }
    }
    shared
}

/// Union-find over `0..len`.
struct Sets(Vec<usize>);

impl Sets {
    fn new(len: usize) -> Self {
        Self((0..len).collect())
    }

    fn root(&mut self, item: usize) -> usize {
        let mut root = item;
        while self.0[root] != root {
            root = self.0[root];
        }
        let mut item = item;
        while self.0[item] != root {
            let next = self.0[item];
            self.0[item] = root;
            item = next;
        }
        root
    }

    fn join(&mut self, left: usize, right: usize) {
        let (left, right) = (self.root(left), self.root(right));
        if left != right {
            self.0[right.max(left)] = left.min(right);
        }
    }
}

/// How cluster `left` relates to `right` (their first files and sorted
/// written tracks); `None`: not at all. `similar` gives two files' notes
/// similarity, asked only when no track is shared.
fn relation(
    (left, left_tracks): (&NotationFile, &[u64]),
    (right, right_tracks): (&NotationFile, &[u64]),
    threshold: f64,
    fuzzy: bool,
    similar: &mut impl FnMut(&NotationFile, &NotationFile) -> Option<f64>,
) -> Option<(bool, RelationDraft)> {
    let shared = shared_count(left_tracks, right_tracks);
    let timeline_same = left.timeline_hash == right.timeline_hash;
    let of = left_tracks.len().max(right_tracks.len());
    let draft = |kind, similarity| RelationDraft {
        from: 0,
        to: 1,
        kind,
        shared,
        of,
        timeline_same,
        similarity,
    };
    if shared == 0 {
        if !fuzzy || threshold >= 1.0 {
            return None;
        }
        let score = similar(left, right)?;
        return (score >= threshold).then(|| {
            let rounded = (score * 1000.0).round() / 1000.0;
            (false, draft(RelationKind::Similar, Some(rounded)))
        });
    }
    if timeline_same && shared == right_tracks.len() && right_tracks.len() < left_tracks.len() {
        return Some((false, draft(RelationKind::Contains, None)));
    }
    if timeline_same && shared == left_tracks.len() && left_tracks.len() < right_tracks.len() {
        // `right` contains `left`: told the other way round.
        return Some((true, draft(RelationKind::Contains, None)));
    }
    Some((false, draft(RelationKind::Shares, None)))
}

/// The groups of `files` with at least two files, sorted by artist and
/// title. `similar` gives the notes similarity of two files (see
/// [`relation`]).
fn group_files(
    files: &[NotationFile],
    threshold: f64,
    mut similar: impl FnMut(&NotationFile, &NotationFile) -> Option<f64>,
) -> Vec<GroupDraft> {
    // Clusters: the files of one notation (an empty score is nobody's
    // duplicate), each by path.
    let mut by_hash: HashMap<u64, Vec<usize>> = HashMap::new();
    for (position, file) in files.iter().enumerate() {
        if file.tracks.iter().any(|(_, written)| *written) {
            by_hash.entry(file.score_hash).or_default().push(position);
        }
    }
    let mut clusters: Vec<Vec<usize>> = by_hash.into_values().collect();
    for cluster in &mut clusters {
        cluster.sort_by(|left, right| files[*left].path.cmp(&files[*right].path));
    }
    clusters.sort_by(|left, right| files[left[0]].path.cmp(&files[right[0]].path));
    let tracks: Vec<Vec<u64>> = clusters
        .iter()
        .map(|cluster| written_sorted(&files[cluster[0]]))
        .collect();

    // Songs: files with the same song key or MusicBrainz recording, or the
    // same notation (a copy retitled brings its song along).
    let mut cluster_of = vec![usize::MAX; files.len()];
    for (index, cluster) in clusters.iter().enumerate() {
        for &file in cluster {
            cluster_of[file] = index;
        }
    }
    let mut songs = Sets::new(files.len());
    for cluster in &clusters {
        for &file in &cluster[1..] {
            songs.join(cluster[0], file);
        }
    }
    let mut first_with: HashMap<String, usize> = HashMap::new();
    for (position, file) in files.iter().enumerate() {
        if cluster_of[position] == usize::MAX {
            continue;
        }
        let keys = [
            file.song_key.as_ref().map(|key| format!("t:{key}")),
            file.mb_song.as_ref().map(|mbid| format!("m:{mbid}")),
        ];
        for key in keys.into_iter().flatten() {
            match first_with.get(&key) {
                Some(&first) => songs.join(first, position),
                None => {
                    first_with.insert(key, position);
                }
            }
        }
    }
    let mut song_clusters: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (position, &cluster) in cluster_of.iter().enumerate() {
        if cluster != usize::MAX {
            song_clusters
                .entry(songs.root(position))
                .or_default()
                .push(cluster);
        }
    }

    // A group per song: its notations with copies or a relation to
    // another of the song's.
    let mut groups: Vec<GroupDraft> = song_clusters
        .into_values()
        .filter_map(|mut members| {
            members.sort_unstable();
            members.dedup();
            song_group(files, &clusters, &tracks, &members, threshold, &mut similar)
        })
        .collect();
    groups.sort_by(|left, right| left.sort_key.cmp(&right.sort_key));
    groups
}

/// The group of a song of notations `members` (positions in `clusters`);
/// `None` when none has a copy or a relation.
fn song_group(
    files: &[NotationFile],
    clusters: &[Vec<usize>],
    tracks: &[Vec<u64>],
    members: &[usize],
    threshold: f64,
    similar: &mut impl FnMut(&NotationFile, &NotationFile) -> Option<f64>,
) -> Option<GroupDraft> {
    let fuzzy = members.len() <= MAX_FUZZY_CLUSTERS;
    let mut relations: Vec<RelationDraft> = Vec::new();
    for (at, &left) in members.iter().enumerate() {
        for &right in &members[at + 1..] {
            let found = relation(
                (&files[clusters[left][0]], &tracks[left]),
                (&files[clusters[right][0]], &tracks[right]),
                threshold,
                fuzzy,
                similar,
            );
            if let Some((swapped, draft)) = found {
                let (from, to) = if swapped {
                    (right, left)
                } else {
                    (left, right)
                };
                relations.push(RelationDraft { from, to, ..draft });
            }
        }
    }
    let related = |cluster: usize| {
        relations
            .iter()
            .any(|relation| relation.from == cluster || relation.to == cluster)
    };
    let mut shown: Vec<usize> = members
        .iter()
        .copied()
        .filter(|&cluster| clusters[cluster].len() > 1 || related(cluster))
        .collect();
    if shown.is_empty() {
        return None;
    }
    shown.sort_by_key(|&cluster| std::cmp::Reverse(clusters[cluster].len()));
    let position = |cluster: usize| shown.iter().position(|&member| member == cluster);
    let relations = relations
        .into_iter()
        .filter_map(|relation| {
            Some(RelationDraft {
                from: position(relation.from)?,
                to: position(relation.to)?,
                ..relation
            })
        })
        .collect();
    let other_versions = members.len() - shown.len();
    let clusters: Vec<Vec<usize>> = shown
        .iter()
        .map(|&cluster| clusters[cluster].clone())
        .collect();
    let (title, artist) = group_names(files, &clusters);
    Some(GroupDraft {
        sort_key: (fold(artist.as_deref().unwrap_or("")), fold(&title)),
        haystack: haystack(files, &clusters, &title, artist.as_deref()),
        clusters,
        relations,
        other_versions,
    })
}

/// The title and artist a group shows: the MusicBrainz names most of its
/// matched files have, else the names most of its files give (the first
/// file's on a tie).
fn group_names(files: &[NotationFile], clusters: &[Vec<usize>]) -> (String, Option<String>) {
    let positions: Vec<usize> = clusters.iter().flatten().copied().collect();
    let most = |names: Vec<(String, Option<String>)>| {
        let mut counts: Vec<((String, Option<String>), usize)> = Vec::new();
        for name in names {
            match counts.iter_mut().find(|(known, _)| *known == name) {
                Some((_, count)) => *count += 1,
                None => counts.push((name, 1)),
            }
        }
        let best = counts.iter().map(|(_, count)| *count).max()?;
        counts
            .into_iter()
            .find(|(_, count)| *count == best)
            .map(|(name, _)| name)
    };
    let matched: Vec<(String, Option<String>)> = positions
        .iter()
        .filter_map(|&position| {
            let file = &files[position];
            let title = file.mb_song_title.clone()?;
            Some((title, file.mb_artist_name.clone()))
        })
        .collect();
    if let Some(names) = most(matched) {
        return names;
    }
    let given: Vec<(String, Option<String>)> = positions
        .iter()
        .map(|&position| {
            let file = &files[position];
            let title = if file.title.trim().is_empty() {
                file_name(&file.path)
            } else {
                file.title.trim().to_owned()
            };
            let artist = file
                .artist
                .as_deref()
                .map(str::trim)
                .filter(|artist| !artist.is_empty())
                .map(str::to_owned);
            (title, artist)
        })
        .collect();
    most(given).unwrap_or_default()
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Whether a group's title, an artist, a title or a path of its files
/// contains `text` (folded); every group without a text.
/// The folded text a group's filter looks in: the fields separated by a
/// character no query holds, so none matches across two.
fn haystack(
    files: &[NotationFile],
    clusters: &[Vec<usize>],
    title: &str,
    artist: Option<&str>,
) -> String {
    let mut fields = vec![title, artist.unwrap_or("")];
    for &position in clusters.iter().flatten() {
        let file = &files[position];
        fields.extend([
            file.title.as_str(),
            file.artist.as_deref().unwrap_or(""),
            &file.path,
        ]);
    }
    fold(&fields.join("\u{1f}"))
}

/// The query's text, folded and trimmed; `None` when there's none.
fn folded_query(text: Option<&str>) -> Option<String> {
    text.map(fold)
        .map(|text| text.trim().replace('\u{1f}', ""))
        .filter(|text| !text.is_empty())
}

/// Whether `draft` holds the folded query `text` (always without one).
fn matches_text(draft: &GroupDraft, text: Option<&str>) -> bool {
    text.is_none_or(|text| draft.haystack.contains(text))
}

// ── What a page shows ────────────────────────────────────────────────────────

fn build_group(
    files: &[NotationFile],
    draft: &GroupDraft,
    names: &HashMap<i64, Vec<String>>,
) -> DuplicateGroup {
    let (title, artist) = group_names(files, &draft.clusters);
    let clusters = draft
        .clusters
        .iter()
        .map(|cluster| build_cluster(files, cluster, names))
        .collect();
    let relations = draft
        .relations
        .iter()
        .map(|relation| ClusterRelation {
            from: relation.from,
            to: relation.to,
            kind: relation.kind,
            shared: relation.shared,
            of: relation.of,
            timeline_same: relation.timeline_same,
            similarity: relation.similarity,
            differing: differing_tracks(
                &files[draft.clusters[relation.from][0]],
                &files[draft.clusters[relation.to][0]],
                names,
            ),
        })
        .collect();
    DuplicateGroup {
        title,
        artist,
        clusters,
        relations,
        other_versions: draft.other_versions,
    }
}

/// A file's written tracks: (hash, name), in its order.
fn written_named(file: &NotationFile, names: &HashMap<i64, Vec<String>>) -> Vec<(u64, String)> {
    let own = names.get(&file.id);
    file.tracks
        .iter()
        .enumerate()
        .filter(|(_, (_, written))| *written)
        .map(|(index, (hash, _))| {
            let name = own
                .and_then(|own| own.get(index))
                .cloned()
                .unwrap_or_else(|| format!("Track {}", index + 1));
            (*hash, name)
        })
        .collect()
}

/// The names of the written tracks one file has and the other hasn't
/// (repeats counted), once each.
fn differing_tracks(
    left: &NotationFile,
    right: &NotationFile,
    names: &HashMap<i64, Vec<String>>,
) -> Vec<String> {
    let mut differing: Vec<String> = Vec::new();
    let sides = [
        (written_named(left, names), written_named(right, names)),
        (written_named(right, names), written_named(left, names)),
    ];
    for (own, other) in sides {
        let mut unmatched: Vec<u64> = other.iter().map(|(hash, _)| *hash).collect();
        for (hash, name) in own {
            match unmatched.iter().position(|other| *other == hash) {
                Some(found) => {
                    unmatched.swap_remove(found);
                }
                None if !differing.contains(&name) => differing.push(name),
                None => {}
            }
        }
    }
    differing
}

fn build_cluster(
    files: &[NotationFile],
    cluster: &[usize],
    names: &HashMap<i64, Vec<String>>,
) -> NotationCluster {
    let first = &files[cluster[0]];
    let first_order = written(first);
    let copies = cluster
        .iter()
        .enumerate()
        .map(|(rank, &position)| {
            let file = &files[position];
            DuplicateCopy {
                path: file.path.clone(),
                name: file_name(&file.path),
                format: file.format.clone(),
                size: file.size,
                title: file.title.clone(),
                artist: file.artist.clone(),
                author: file.author.clone(),
                tab_writer: file.tab_writer.clone(),
                notes_text: file.notes_text.clone(),
                same_bytes_as: cluster[..rank]
                    .iter()
                    .position(|&earlier| files[earlier].bytes_hash == file.bytes_hash),
                track_order_differs: written(file) != first_order,
                mixer_differs: file.mixer_hash != first.mixer_hash,
                tracks: written_named(file, names)
                    .into_iter()
                    .map(|(_, name)| name)
                    .collect(),
            }
        })
        .collect();
    NotationCluster {
        tracks: written(first).len(),
        files: copies,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file at `path` of song `song` with written tracks `tracks`, its
    /// score hash made of them (sorted) and the timeline.
    fn file(
        id: i64,
        path: &str,
        song: Option<&str>,
        tracks: &[u64],
        timeline: u64,
    ) -> NotationFile {
        let mut sorted = tracks.to_vec();
        sorted.sort_unstable();
        let score_hash = sorted
            .iter()
            .fold(timeline.wrapping_mul(31), |hash, track| {
                hash.wrapping_mul(1_000_003) ^ track
            });
        NotationFile {
            id,
            path: path.to_owned(),
            format: "gp5".to_owned(),
            size: 100,
            title: song.unwrap_or("").to_owned(),
            artist: song.map(|_| "John Williams".to_owned()),
            author: None,
            tab_writer: None,
            notes_text: None,
            score_hash,
            timeline_hash: timeline,
            bytes_hash: u64::try_from(id).unwrap_or(0),
            mixer_hash: 5,
            song_key: song.map(|song| format!("johnwilliams\u{1f}{}", song.to_lowercase())),
            mb_song: None,
            mb_artist_name: None,
            mb_song_title: None,
            tracks: tracks.iter().map(|&hash| (hash, true)).collect(),
        }
    }

    fn never(_: &NotationFile, _: &NotationFile) -> Option<f64> {
        None
    }

    fn paths(files: &[NotationFile], draft: &GroupDraft) -> Vec<Vec<String>> {
        draft
            .clusters
            .iter()
            .map(|cluster| cluster.iter().map(|&at| files[at].path.clone()).collect())
            .collect()
    }

    #[test]
    fn copies_of_one_notation_group_whatever_the_title_or_the_track_order() {
        let files = vec![
            file(1, "/a/march.gp3", Some("Imperial March"), &[1, 2, 3], 9),
            // Tracks in another order, another title: the same notation.
            file(2, "/b/vader.gp5", Some("Vader theme"), &[3, 1, 2], 9),
            file(3, "/c/other.gp5", Some("Other"), &[7], 9),
        ];
        let groups = group_files(&files, 0.85, never);
        assert_eq!(groups.len(), 1);
        assert_eq!(
            paths(&files, &groups[0]),
            [["/a/march.gp3", "/b/vader.gp5"]]
        );
        assert!(groups[0].relations.is_empty());
    }

    #[test]
    fn notations_of_one_song_relate_contains_or_shares() {
        let files = vec![
            file(1, "/full.gp5", Some("Imperial March"), &[1, 2, 3, 4], 9),
            // A guitar-only extract.
            file(2, "/extract.gp5", Some("Imperial March"), &[2], 9),
            // The bass rewritten: 3 of 4 the same.
            file(3, "/bass.gp5", Some("Imperial March"), &[1, 2, 3, 5], 9),
            // The same tracks, another tempo.
            file(4, "/tempo.gp5", Some("Imperial March"), &[1, 2, 3, 4], 8),
            // Another song with a shared track: not related.
            file(5, "/elsewhere.gp5", Some("Duel of the Fates"), &[1], 9),
        ];
        let groups = group_files(&files, 0.85, never);
        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert_eq!(group.clusters.len(), 4, "{:?}", paths(&files, group));
        let at = |path: &str| {
            group
                .clusters
                .iter()
                .position(|cluster| files[cluster[0]].path == path)
                .unwrap_or(usize::MAX)
        };
        // Contains goes from the larger; shares either way.
        let find = |from: &str, to: &str| {
            group
                .relations
                .iter()
                .find(|relation| relation.from == at(from) && relation.to == at(to))
                .copied()
        };
        let between = |one: &str, other: &str| find(one, other).or_else(|| find(other, one));
        let contains = find("/full.gp5", "/extract.gp5").expect("full contains extract");
        assert_eq!(contains.kind, RelationKind::Contains);
        assert_eq!((contains.shared, contains.of), (1, 4));
        let shares = between("/full.gp5", "/bass.gp5").expect("full and bass");
        assert_eq!(shares.kind, RelationKind::Shares);
        assert_eq!(
            (shares.shared, shares.of, shares.timeline_same),
            (3, 4, true)
        );
        let tempo = between("/full.gp5", "/tempo.gp5").expect("full and tempo");
        assert_eq!(tempo.kind, RelationKind::Shares);
        assert_eq!((tempo.shared, tempo.of, tempo.timeline_same), (4, 4, false));
        // The extract on another timeline isn't "contained".
        let extract_tempo = between("/tempo.gp5", "/extract.gp5").expect("tempo and extract");
        assert_eq!(extract_tempo.kind, RelationKind::Shares);
    }

    #[test]
    fn a_musicbrainz_recording_joins_two_titles() {
        let mut matched = file(1, "/a.gp5", Some("The Imperial March"), &[1, 2], 9);
        matched.mb_song = Some("s-im".to_owned());
        matched.mb_song_title = Some("The Imperial March (Darth Vader's Theme)".to_owned());
        matched.mb_artist_name = Some("John Williams".to_owned());
        let mut other = file(2, "/b.gp5", Some("Vader"), &[1, 3], 9);
        other.mb_song = Some("s-im".to_owned());
        // Unmatched, but titled like the first: the same song through it.
        let unmatched = file(3, "/c.gp5", Some("The Imperial March"), &[1, 4], 9);
        let files = vec![matched, other, unmatched];
        let groups = group_files(&files, 0.85, never);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].clusters.len(), 3);
        assert_eq!(groups[0].relations.len(), 3, "each pair shares track 1");
        assert_eq!(
            group_names(&files, &groups[0].clusters),
            (
                "The Imperial March (Darth Vader's Theme)".to_owned(),
                Some("John Williams".to_owned())
            )
        );
    }

    #[test]
    fn similar_notes_relate_only_above_the_threshold_and_within_a_song() {
        let files = vec![
            file(1, "/a.gp5", Some("March"), &[1], 9),
            file(2, "/b.gp5", Some("March"), &[2], 9),
            file(3, "/c.gp5", None, &[3], 9),
        ];
        let mut asked = 0;
        let groups = group_files(&files, 0.85, |_, _| {
            asked += 1;
            Some(0.9)
        });
        assert_eq!(asked, 1, "only the two of one song are compared");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].relations[0].kind, RelationKind::Similar);
        assert_eq!(groups[0].relations[0].similarity, Some(0.9));
        assert!(group_files(&files, 0.95, |_, _| Some(0.9)).is_empty());
        assert!(group_files(&files, 1.0, |_, _| Some(1.0)).is_empty(), "off");
    }

    #[test]
    fn a_song_is_one_group_with_its_unique_versions_counted() {
        let files = vec![
            // Two arrangements, each copied, unrelated to each other.
            file(1, "/a1.gp3", Some("The Imperial March"), &[1], 9),
            file(2, "/a2.gp3", Some("The Imperial March"), &[1], 9),
            file(3, "/b1.gp3", Some("The Imperial March"), &[2], 7),
            file(4, "/b2.gp3", Some("The Imperial March"), &[2], 7),
            // A third, alone.
            file(5, "/c.gp3", Some("The Imperial March"), &[3], 6),
            // A copy of the first retitled: the song comes along, and its
            // own unique version with it.
            file(6, "/d.gp5", Some("Vader"), &[1], 9),
            file(7, "/e.gp5", Some("Vader"), &[4], 5),
        ];
        let groups = group_files(&files, 0.85, never);
        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert_eq!(
            paths(&files, group),
            [
                vec!["/a1.gp3", "/a2.gp3", "/d.gp5"],
                vec!["/b1.gp3", "/b2.gp3"]
            ]
        );
        assert!(group.relations.is_empty());
        assert_eq!(group.other_versions, 2);
    }

    #[test]
    fn empty_scores_and_lone_files_are_left_out() {
        let mut empty_one = file(1, "/e1.gp5", Some("Blank"), &[], 9);
        empty_one.tracks = vec![(4, false)];
        let mut empty_two = file(2, "/e2.gp5", Some("Blank"), &[], 9);
        empty_two.tracks = vec![(4, false)];
        let files = vec![empty_one, empty_two, file(3, "/x.gp5", Some("X"), &[1], 9)];
        assert!(group_files(&files, 0.85, never).is_empty());
    }

    #[test]
    fn copies_tell_what_differs_from_the_first() {
        let mut first = file(1, "/a.gp3", Some("March"), &[1, 2], 9);
        first.format = "gp3".to_owned();
        let mut same_bytes = file(2, "/b.gp3", Some("March"), &[1, 2], 9);
        same_bytes.bytes_hash = first.bytes_hash;
        let mut reordered = file(3, "/c.gp5", Some("March"), &[2, 1], 9);
        reordered.mixer_hash = 6;
        reordered.tab_writer = Some("T-Bozz".to_owned());
        let files = vec![first, same_bytes, reordered];
        let names: HashMap<i64, Vec<String>> = [
            (1, vec!["Lead".to_owned(), "Bass".to_owned()]),
            (3, vec!["Bass".to_owned(), "Lead".to_owned()]),
        ]
        .into_iter()
        .collect();
        let groups = group_files(&files, 0.85, never);
        let group = build_group(&files, &groups[0], &names);
        let copies = &group.clusters[0].files;
        assert_eq!(group.clusters[0].tracks, 2);
        assert_eq!(copies[0].same_bytes_as, None);
        assert_eq!(copies[1].same_bytes_as, Some(0));
        assert!(!copies[1].track_order_differs && !copies[1].mixer_differs);
        assert!(copies[2].track_order_differs && copies[2].mixer_differs);
        assert_eq!(copies[2].tab_writer.as_deref(), Some("T-Bozz"));
        assert_eq!(copies[2].tracks, ["Bass", "Lead"]);
        assert_eq!(copies[1].tracks, ["Track 1", "Track 2"], "names not loaded");
    }

    #[test]
    fn differing_tracks_name_both_sides() {
        let left = file(1, "/a.gp5", Some("March"), &[1, 2, 3], 9);
        let right = file(2, "/b.gp5", Some("March"), &[1, 2, 4], 9);
        let names: HashMap<i64, Vec<String>> = [
            (
                1,
                vec!["Lead".to_owned(), "Rhythm".to_owned(), "Bass".to_owned()],
            ),
            (
                2,
                vec!["Lead".to_owned(), "Rhythm".to_owned(), "Bass".to_owned()],
            ),
        ]
        .into_iter()
        .collect();
        assert_eq!(differing_tracks(&left, &right, &names), ["Bass"]);
    }

    #[test]
    fn groups_sort_by_artist_and_title_and_filter_by_text() {
        let mut zappa = file(1, "/z1.gp5", Some("Peaches"), &[1], 9);
        zappa.artist = Some("Zappa".to_owned());
        zappa.song_key = Some("zappa\u{1f}peaches".to_owned());
        let mut zappa_copy = zappa.clone();
        zappa_copy.id = 2;
        zappa_copy.path = "/z2.gp5".to_owned();
        let files = vec![
            zappa,
            zappa_copy,
            file(3, "/a1.gp5", Some("Épique"), &[5], 9),
            file(4, "/a2.gp5", Some("Épique"), &[5], 9),
        ];
        let groups = group_files(&files, 0.85, never);
        let titles: Vec<&str> = groups
            .iter()
            .map(|group| group.sort_key.1.as_str())
            .collect();
        assert_eq!(titles, ["epique", "peaches"]);
        assert!(matches_text(
            &groups[0],
            folded_query(Some("EPIQ")).as_deref()
        ));
        assert!(!matches_text(
            &groups[0],
            folded_query(Some("zappa")).as_deref()
        ));
        assert!(matches_text(
            &groups[1],
            folded_query(Some("z2.gp5")).as_deref()
        ));
        assert!(matches_text(
            &groups[1],
            folded_query(Some("  ")).as_deref()
        ));
    }

    #[test]
    fn shared_count_counts_repeats() {
        assert_eq!(shared_count(&[1, 1, 2, 5], &[1, 1, 1, 5, 6]), 3);
        assert_eq!(shared_count(&[], &[1]), 0);
    }
}

#[cfg(test)]
mod index_tests {
    use super::*;
    use crate::store::index::record::{TrackNotation, TrackRecord};
    use crate::store::index::search::attach_musicbrainz;
    use crate::store::index::store::tests::{entry, memory_db, track};
    use crate::store::index::store::write_entry;

    fn noted(name: &str, hash: u64) -> TrackRecord {
        TrackRecord {
            notation: TrackNotation {
                hash,
                written: true,
            },
            ..track(0, name, "Guitar")
        }
    }

    fn query(text: Option<&str>) -> DuplicateQuery {
        DuplicateQuery {
            text: text.map(str::to_owned),
            threshold: 1.0,
            offset: 0,
            limit: DEFAULT_LIMIT,
        }
    }

    fn cached(cache: &DuplicateCache) -> Option<Arc<Computed>> {
        cache
            .last
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    #[test]
    fn pages_reuse_the_groups_until_the_index_changes() -> Result<(), IndexError> {
        let conn = memory_db();
        attach_musicbrainz(&conn, None)?;
        let root = Path::new("/m");
        let march = |path: &str| {
            entry(
                path,
                "Imperial March",
                "John Williams",
                vec![noted("Lead", 1)],
            )
        };
        write_entry(&conn, &march("/m/a.gp5"), 1)?;
        write_entry(&conn, &march("/m/b.gp3"), 1)?;
        let cache = DuplicateCache::default();

        let first = library_duplicates(&conn, root, &query(None), &cache)?;
        assert_eq!((first.total, first.not_hashed), (1, 0));
        assert_eq!(first.groups[0].title, "Imperial March");
        assert_eq!(first.groups[0].clusters[0].files.len(), 2);
        let computed = cached(&cache).expect("filled");

        // Another text, the same root and threshold: no grouping again.
        let filtered = library_duplicates(&conn, root, &query(Some("vader")), &cache)?;
        assert_eq!(filtered.total, 0);
        assert!(cached(&cache).is_some_and(|now| Arc::ptr_eq(&now, &computed)));

        // Another threshold groups again.
        let mut fuzzy = query(None);
        fuzzy.threshold = 0.5;
        library_duplicates(&conn, root, &fuzzy, &cache)?;
        assert!(cached(&cache).is_some_and(|now| !Arc::ptr_eq(&now, &computed)));

        // A new copy indexed: seen at once.
        write_entry(&conn, &march("/m/c.gp4"), 2)?;
        let after = library_duplicates(&conn, root, &query(None), &cache)?;
        assert_eq!(after.groups[0].clusters[0].files.len(), 3);
        Ok(())
    }
}
