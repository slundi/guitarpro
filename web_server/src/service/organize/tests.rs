use std::path::{Path, PathBuf};

use guitarpro::io::metadata_patch::{MetadataValues, PatchFormat, patch_metadata};

use super::*;
use crate::state::AppState;
use crate::store::musicbrainz::data::{
    Album, Artist, Match, Song, Source as DataSource, put_album, put_artist, put_auto_match,
    put_song,
};
use crate::store::userdata::UserLibrary;

/// A GP5 score at `root/relative` whose info says `artist` and `title`.
fn score(root: &Path, relative: &str, artist: &str, title: &str) -> PathBuf {
    let demo = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5"))
        .unwrap_or_default();
    let values: MetadataValues = [
        (MetadataField::Artist, artist.to_owned()),
        (MetadataField::Title, title.to_owned()),
        (MetadataField::Album, String::new()),
    ]
    .into_iter()
    .collect();
    let bytes = patch_metadata(PatchFormat::Gp5, &demo, &values).unwrap_or(demo);
    write(root, relative, &bytes)
}

/// Any file at `root/relative` (a score with an unreadable body has no info:
/// its names are guessed).
fn write(root: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, bytes);
    path
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn item<'a>(plan: &'a OrganizePlan, path: &Path) -> Result<&'a PlanItem, String> {
    plan.items
        .iter()
        .find(|item| item.path == text(path))
        .ok_or_else(|| format!("{} not planned: {:#?}", path.display(), plan.items))
}

fn new_path(plan: &OrganizePlan, path: &Path) -> Result<Option<String>, String> {
    item(plan, path).map(|item| item.new_path.clone())
}

struct Library {
    _dir: tempfile::TempDir,
    _data: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
}

fn library() -> Result<Library, std::io::Error> {
    let dir = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    Ok(Library {
        root: dir.path().canonicalize()?,
        data: data.path().canonicalize()?,
        _dir: dir,
        _data: data,
    })
}

#[tokio::test]
async fn artists_get_folders_orphans_share_one_and_companions_follow()
-> Result<(), Box<dyn std::error::Error>> {
    let lib = library()?;
    let root = &lib.root;
    // Already sorted, under a folder spelled differently.
    let sorted = write(root, "M/metallica/One.gp5", b"not a real score");
    let one = score(root, "pack/a.gp5", "Metallica", "One");
    let fade = score(root, "pack/b.gp5", "Metallica", "Fade to Black");
    let snow = score(root, "pack/c.gp5", "Mew", "Snow");
    let one_lyrics = write(root, "pack/a.pdf", b"lyrics");
    let mixed = write(root, "pack/lyrics.pdf", b"whose?");
    let aces = score(root, "solo/d.gp5", "Iron Maiden", "Aces High");
    let notes = write(root, "solo/notes.txt", b"effects");
    write(root, "solo/Thumbs.db", b"system");
    write(root, "solo/d.gp5.bak", b"backup");
    write(root, "solo/.hidden", b"hidden");
    let nameless = write(root, "track01.gp5", b"no info, no folder");

    let state = AppState::new(root.clone()).with_allow_edit(true);
    let plan = state.organize.plan(PlanRequest::default()).await?;
    let at = |relative: &str| Some(text(&root.join(relative)));

    // The folder already there is reused; its file stays; the new One clashes.
    assert!(plan.items.iter().all(|item| item.path != text(&sorted)));
    let clash = item(&plan, &one)?;
    assert_eq!(clash.status, PlanStatus::Clash);
    assert_eq!(clash.new_path, at("M/metallica/One (2).gp5"));
    assert!(!clash.orphan);
    assert_eq!(
        clash.companions,
        [CompanionMove {
            path: text(&one_lyrics),
            new_path: text(&root.join("M/metallica/One (2).pdf")),
        }],
        "named like its score: follows it, renamed like it"
    );
    assert_eq!(new_path(&plan, &fade)?, at("M/metallica/Fade to Black.gp5"));
    // An artist's only file: the orphan folder under its letter.
    let orphan = item(&plan, &snow)?;
    assert!(orphan.orphan);
    assert_eq!(orphan.new_path, at("M/_Orphan-tracks/Mew - Snow.gp5"));
    // pack/ goes to two places: its other companion stays.
    assert_eq!(plan.left_behind, [text(&mixed)]);
    // solo/ goes to one place: its companion follows, the artist in front;
    // system files and the score's backup don't.
    let solo = item(&plan, &aces)?;
    assert_eq!(
        solo.new_path,
        at("I/_Orphan-tracks/Iron Maiden - Aces High.gp5")
    );
    assert_eq!(
        solo.companions,
        [CompanionMove {
            path: text(&notes),
            new_path: text(&root.join("I/_Orphan-tracks/Iron Maiden - notes.txt")),
        }]
    );
    // No info and right in the root: nowhere to go.
    let stays = item(&plan, &nameless)?;
    assert_eq!(stays.status, PlanStatus::CannotPlace);
    assert_eq!(stays.new_path, None);

    assert_eq!(
        plan.counts,
        PlanCounts {
            moves: 3,
            clashes: 1,
            in_place: 1,
            cannot_place: 1,
            // The title of the file without info, from its name.
            guessed: 1,
            orphans: 2,
            companions: 2,
            left_behind: 1,
            long_paths: 0,
        }
    );
    assert!(!plan.library_counted, "no index");
    assert_eq!(plan.layout, layout::DEFAULT_LAYOUT);
    assert!(plan.move_companions);
    // Nothing moved.
    assert!(one.exists() && !root.join("M/metallica/One (2).gp5").exists());
    Ok(())
}

#[tokio::test]
async fn a_folder_of_a_pack_is_sorted_by_guessed_names() -> Result<(), Box<dyn std::error::Error>> {
    let lib = library()?;
    let root = &lib.root;
    let named = write(root, "Downloads/01 - Metallica - One.gp5", b"no info");
    let in_folder = write(root, "Downloads/Metallica/Fade_to_Black.gp5", b"no info");
    let elsewhere = score(root, "Other/x.gp5", "Mew", "Snow");

    let state = AppState::new(root.clone()).with_allow_edit(true);
    let plan = state
        .organize
        .plan(PlanRequest {
            path: Some(text(&root.join("Downloads"))),
        })
        .await?;
    assert_eq!(plan.scope, text(&root.join("Downloads")));
    let from_name = item(&plan, &named)?;
    assert_eq!(
        from_name.new_path,
        Some(text(&root.join("M/Metallica/One.gp5")))
    );
    assert_eq!(from_name.sources.artist, Some(names::Source::FileName));
    let from_folder = item(&plan, &in_folder)?;
    assert_eq!(
        from_folder.new_path,
        Some(text(&root.join("M/Metallica/Fade to Black.gp5")))
    );
    assert_eq!(from_folder.sources.artist, Some(names::Source::Folder));
    assert_eq!(plan.counts.guessed, 2);
    // Out of the folder organized: not planned.
    assert!(item(&plan, &elsewhere).is_err());
    Ok(())
}

#[tokio::test]
async fn an_orphan_elsewhere_leaves_the_orphan_folder_when_its_artist_gains_a_file()
-> Result<(), Box<dyn std::error::Error>> {
    let lib = library()?;
    let root = &lib.root;
    let old = score(root, "M/_Orphan-tracks/Mew - Snow.gp5", "Mew", "Snow");
    let new = score(root, "new/x.gp5", "Mew", "Comforting Sounds");
    let scope = PlanRequest {
        path: Some(text(&root.join("new"))),
    };

    // Without the index only the folder's files count: still an orphan.
    let state = AppState::new(root.clone()).with_allow_edit(true);
    let plan = state.organize.plan(scope.clone()).await?;
    assert_eq!(
        new_path(&plan, &new)?,
        Some(text(
            &root.join("M/_Orphan-tracks/Mew - Comforting Sounds.gp5")
        ))
    );

    let index = LibraryIndex::open(&lib.data.join("index.db"))?;
    {
        let conn = index.connect()?;
        let candidate = Candidate::stat(&old)?;
        conn.execute(
            "INSERT INTO files (path, size, mtime, title, artist, format, indexed_at)
             VALUES (?1, ?2, ?3, 'Snow', 'Mew', 'gp5', 0)",
            rusqlite::params![text(&old), candidate.size as i64, candidate.mtime],
        )?;
    }
    let state = AppState::new(root.clone())
        .with_index(Some(index))
        .with_allow_edit(true);
    let plan = state.organize.plan(scope).await?;
    assert!(plan.library_counted);
    assert_eq!(
        new_path(&plan, &new)?,
        Some(text(&root.join("M/Mew/Comforting Sounds.gp5")))
    );
    let leaving = item(&plan, &old)?;
    assert!(leaving.outside_scope);
    assert!(!leaving.orphan);
    assert_eq!(leaving.new_path, Some(text(&root.join("M/Mew/Snow.gp5"))));
    Ok(())
}

#[tokio::test]
async fn musicbrainz_names_and_the_settings_shape_the_plan()
-> Result<(), Box<dyn std::error::Error>> {
    let lib = library()?;
    let root = &lib.root;
    let typo = score(root, "in/a.gp5", "Metalica", "one (live)");
    let other = score(root, "in/b.gp5", "Metallica", "Fade to Black");
    write(root, "in/notes.txt", b"not moved: companions off");

    let db = MusicBrainzDb::open(&lib.data.join("musicbrainz.db"))?;
    {
        let mut conn = db.connect()?;
        let artist = Artist {
            mbid: "a1".to_owned(),
            name: "Metallica".to_owned(),
            sort_name: "Metallica".to_owned(),
            ..Artist::default()
        };
        put_artist(&mut conn, &artist, DataSource::Api, 1)?;
        let album = Album {
            mbid: "r1".to_owned(),
            artist_mbid: "a1".to_owned(),
            title: "S&M".to_owned(),
            ..Album::default()
        };
        put_album(&conn, &album, DataSource::Api, 1)?;
        let song = Song {
            mbid: "s1".to_owned(),
            artist_mbid: "a1".to_owned(),
            title: "One".to_owned(),
            year: Some(1999),
            ..Song::default()
        };
        put_song(&conn, &song, DataSource::Api, 1)?;
        let found = Match {
            artist_mbid: Some("a1".to_owned()),
            album_mbid: Some("r1".to_owned()),
            song_mbid: Some("s1".to_owned()),
            confidence: 100,
        };
        put_auto_match(&conn, &text(&typo), &found, 1)?;
    }
    let userdata = UserLibrary::open(&lib.data.join("library.db"))?;
    let state = AppState::new(root.clone())
        .with_userdata(Some(userdata))
        .with_musicbrainz(Some(db))
        .with_allow_edit(true);
    let update: crate::service::settings::SettingsUpdate = serde_json::from_str(
        r#"{"layout_pattern":"{artist}/{year}/{album}/{title}","orphan_folder":"Singles","move_companions":false}"#,
    )?;
    state.settings.update(update).await?;

    let plan = state.organize.plan(PlanRequest::default()).await?;
    let matched = item(&plan, &typo)?;
    assert_eq!(matched.sources.artist, Some(names::Source::Musicbrainz));
    assert_eq!(matched.names.year, Some(1999));
    assert_eq!(
        matched.new_path,
        Some(text(&root.join("Metallica/1999/S&M/One.gp5")))
    );
    // Both are Metallica now (MusicBrainz fixed the typo): no orphan.
    assert_eq!(
        new_path(&plan, &other)?,
        Some(text(&root.join(
            "Metallica/_Unknown year/_Unknown album/Fade to Black.gp5"
        )))
    );
    assert_eq!(plan.orphan_folder, "Singles");
    assert!(!plan.move_companions);
    assert_eq!(plan.counts.companions, 0);
    Ok(())
}

#[tokio::test]
async fn planning_needs_editing_and_a_folder_under_the_root()
-> Result<(), Box<dyn std::error::Error>> {
    let lib = library()?;
    let file = score(&lib.root, "a.gp5", "Mew", "Snow");
    let off = AppState::new(lib.root.clone());
    assert!(matches!(
        off.organize.plan(PlanRequest::default()).await,
        Err(ServiceError::Forbidden(_))
    ));
    let state = AppState::new(lib.root.clone()).with_allow_edit(true);
    let refused = [
        (text(&lib.data), "outside"),
        (text(&file), "a file"),
        (text(&lib.root.join("missing")), "missing"),
    ];
    for (path, what) in refused {
        let result = state.organize.plan(PlanRequest { path: Some(path) }).await;
        assert!(result.is_err(), "{what}");
    }
    // An empty library plans nothing.
    let empty = library()?;
    let state = AppState::new(empty.root.clone()).with_allow_edit(true);
    let plan = state
        .organize
        .plan(PlanRequest {
            path: Some("  ".to_owned()),
        })
        .await?;
    assert!(plan.items.is_empty());
    assert_eq!(plan.counts, PlanCounts::default());
    Ok(())
}
