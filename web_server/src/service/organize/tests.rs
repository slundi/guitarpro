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

/// The plan's moves, as the dialog sends them.
fn moves_of(plan: &OrganizePlan) -> Vec<MoveRequest> {
    plan.items
        .iter()
        .filter_map(|item| {
            Some(MoveRequest {
                path: item.path.clone(),
                new_path: item.new_path.clone()?,
                stamp: item.stamp.clone(),
                companions: item.companions.clone(),
            })
        })
        .collect()
}

/// Wait for the run to end; its result.
async fn finished(service: &OrganizeService) -> Result<ApplyResult, Box<dyn std::error::Error>> {
    for _ in 0..500 {
        let status = service.status()?;
        if !status.running {
            return status.result.ok_or_else(|| "no result".into());
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    Err("the run didn't end".into())
}

#[tokio::test]
async fn a_plan_moves_and_what_the_server_knows_follows() -> Result<(), Box<dyn std::error::Error>>
{
    let lib = library()?;
    let root = &lib.root;
    let one = score(root, "Downloads/pack/a.gp5", "Metallica", "One");
    score(root, "Downloads/pack/b.gp5", "Metallica", "Fade to Black");
    write(root, "Downloads/pack/a.pdf", b"lyrics");
    let snow = score(root, "Downloads/solo/c.gp5", "Mew", "Snow");
    write(root, "Downloads/solo/Thumbs.db", b"system");
    let changed = score(root, "Downloads/late/d.gp5", "Muse", "Uprising");
    let userdata = UserLibrary::open(&lib.data.join("library.db"))?;
    let state = AppState::new(root.clone())
        .with_userdata(Some(userdata))
        .with_allow_edit(true);
    state.favorites.add(&text(&one)).await?;
    let scope = root.join("Downloads");
    let plan = state
        .organize
        .plan(PlanRequest {
            path: Some(text(&scope)),
        })
        .await?;
    // A file appears where one goes, another changes after the plan.
    write(root, "M/Metallica/One.gp5", b"appeared");
    std::fs::write(&changed, b"changed since")?;

    let started = state
        .organize
        .apply(ApplyRequest {
            path: Some(text(&scope)),
            moves: moves_of(&plan),
        })
        .await?;
    assert!(started.running);
    assert_eq!(started.total, 4);
    let result = finished(&state.organize).await?;

    assert_eq!(result.moved.len(), 3, "{result:#?}");
    assert!(!result.cancelled);
    let moved_one = result
        .moved
        .iter()
        .find(|file| file.path == text(&one))
        .ok_or("One didn't move")?;
    assert!(moved_one.renamed);
    assert_eq!(
        moved_one.new_path,
        text(&root.join("M/Metallica/One (2).gp5"))
    );
    assert_eq!(
        moved_one.companions[0].new_path,
        text(&root.join("M/Metallica/One (2).pdf")),
        "named like its score"
    );
    assert!(root.join("M/Metallica/One (2).pdf").is_file());
    assert!(root.join("M/Metallica/Fade to Black.gp5").is_file());
    assert!(root.join("M/_Orphan-tracks/Mew - Snow.gp5").is_file());
    assert!(!snow.exists());
    assert_eq!(result.not_moved.len(), 1);
    assert_eq!(result.not_moved[0].kind, NotMovedKind::Changed);
    assert!(changed.exists(), "skipped");

    assert!(!root.join("Downloads/pack").exists(), "emptied: removed");
    assert!(root.join("Downloads/solo/Thumbs.db").exists());
    assert_eq!(result.kept_folders, [text(&root.join("Downloads/solo"))]);
    assert!(
        root.join("Downloads").exists(),
        "the folder organized stays"
    );

    let favorites = state.favorites.list().await?;
    assert_eq!(
        favorites
            .iter()
            .map(|favorite| favorite.path.clone())
            .collect::<Vec<_>>(),
        std::slice::from_ref(&moved_one.new_path),
        "the favorite followed"
    );
    Ok(())
}

#[tokio::test]
async fn moving_needs_editing_files_and_one_run_at_a_time() -> Result<(), Box<dyn std::error::Error>>
{
    let lib = library()?;
    let off = AppState::new(lib.root.clone());
    assert!(matches!(
        off.organize.apply(ApplyRequest::default()).await,
        Err(ServiceError::Forbidden(_))
    ));
    assert!(matches!(
        off.organize.status(),
        Err(ServiceError::Forbidden(_))
    ));
    assert!(matches!(
        off.organize.cancel(),
        Err(ServiceError::Forbidden(_))
    ));

    let state = AppState::new(lib.root.clone()).with_allow_edit(true);
    assert!(matches!(
        state.organize.apply(ApplyRequest::default()).await,
        Err(ServiceError::Invalid { .. })
    ));
    let one = MoveRequest {
        path: text(&lib.root.join("a.gp5")),
        new_path: text(&lib.root.join("M/a.gp5")),
        stamp: "0:0".to_owned(),
        companions: Vec::new(),
    };
    let too_many = ApplyRequest {
        path: None,
        moves: vec![one.clone(); MAX_MOVES + 1],
    };
    assert!(matches!(
        state.organize.apply(too_many).await,
        Err(ServiceError::Invalid { .. })
    ));
    assert!(state.organize.status()?.result.is_none(), "no run yet");

    // A run going on: another is refused; cancelling stops it.
    let paths: Vec<PathBuf> = (0..40)
        .map(|number| {
            score(
                &lib.root,
                &format!("pack/{number}.gp5"),
                "Mew",
                &format!("Song {number}"),
            )
        })
        .collect();
    let plan = state.organize.plan(PlanRequest::default()).await?;
    let request = ApplyRequest {
        path: None,
        moves: moves_of(&plan),
    };
    // Hold the edit lock: the run waits on its first file.
    let lock = state.metadata.edit_lock().await;
    state.organize.apply(request.clone()).await?;
    assert!(matches!(
        state.organize.apply(request).await,
        Err(ServiceError::Conflict(_))
    ));
    assert!(state.organize.cancel()?.running);
    drop(lock);
    let result = finished(&state.organize).await?;
    assert!(result.cancelled);
    assert!(
        result.moved.len() <= 1,
        "stopped after the file it was moving"
    );
    assert!(paths.iter().filter(|path| path.exists()).count() >= paths.len() - 1);
    Ok(())
}

/// Edit info's save of `paths` with `artist` and `title`, moving them to
/// their place.
fn move_request(
    paths: &[&Path],
    values: &[(MetadataField, &str)],
    dry_run: bool,
) -> crate::service::metadata::SaveRequest {
    crate::service::metadata::SaveRequest {
        paths: paths.iter().map(|path| text(path)).collect(),
        set: values
            .iter()
            .map(|(field, value)| (*field, (*value).to_owned()))
            .collect(),
        move_to_place: true,
        dry_run,
        ..crate::service::metadata::SaveRequest::default()
    }
}

fn index_row(
    index: &LibraryIndex,
    path: &Path,
    artist: &str,
    title: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let conn = index.connect()?;
    let candidate = Candidate::stat(path)?;
    conn.execute(
        "INSERT INTO files (path, size, mtime, title, artist, format, indexed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'gp5', 0)",
        rusqlite::params![
            text(path),
            candidate.size as i64,
            candidate.mtime,
            title,
            artist
        ],
    )?;
    Ok(())
}

#[tokio::test]
async fn edit_info_moves_a_file_to_its_place_with_its_artists_orphan()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::service::metadata::SaveStatus;
    let lib = library()?;
    let root = &lib.root;
    let snow = score(root, "M/_Orphan-tracks/Mew - Snow.gp5", "Mew", "Snow");
    let snow_notes = write(root, "M/_Orphan-tracks/Mew - Snow.txt", b"capo 2");
    let file = score(root, "pack/a.gp5", "", "");
    let lyrics = write(root, "pack/a.pdf", b"lyrics");
    let other_notes = write(root, "pack/notes.txt", b"not named like it");
    let index = LibraryIndex::open(&lib.data.join("index.db"))?;
    index_row(&index, &snow, "Mew", "Snow")?;
    let userdata = UserLibrary::open(&lib.data.join("library.db"))?;
    let state = AppState::new(root.clone())
        .with_index(Some(index))
        .with_userdata(Some(userdata))
        .with_allow_edit(true);
    state.favorites.add(&text(&snow)).await?;
    let names = [
        (MetadataField::Artist, "Mew"),
        (MetadataField::Title, "Comforting Sounds"),
    ];

    // The preview: where it goes, what goes with it; nothing moves.
    let preview = state
        .metadata
        .save(move_request(&[&file], &names, true))
        .await?;
    let item = &preview[0];
    let target = root.join("M/Mew/Comforting Sounds.gp5");
    assert_eq!(item.new_path, Some(text(&target)), "{item:#?}");
    assert_eq!(item.companions.len(), 1);
    assert_eq!(
        item.companions[0].new_path,
        text(&root.join("M/Mew/Comforting Sounds.pdf"))
    );
    assert_eq!(item.also_moved.len(), 1);
    assert_eq!(
        item.also_moved[0].new_path,
        text(&root.join("M/Mew/Snow.gp5"))
    );
    assert!(file.exists() && snow.exists(), "a dry run moves nothing");

    let saved = state
        .metadata
        .save(move_request(&[&file], &names, false))
        .await?;
    let item = &saved[0];
    assert_eq!(item.status, SaveStatus::Saved, "{item:#?}");
    assert!(item.warnings.is_empty(), "{:?}", item.warnings);
    assert!(target.is_file() && !file.exists());
    assert!(root.join("M/Mew/Comforting Sounds.pdf").is_file() && !lyrics.exists());
    assert!(other_notes.exists(), "only same-name companions follow");
    assert!(root.join("M/Mew/Snow.gp5").is_file() && !snow.exists());
    assert!(
        root.join("M/Mew/Snow.txt").is_file() && !snow_notes.exists(),
        "the orphan's companion too"
    );
    assert!(root.join("pack").exists(), "still holds notes.txt");
    assert_eq!(item.removed_folders, [text(&root.join("M/_Orphan-tracks"))]);
    let favorites = state.favorites.list().await?;
    assert_eq!(
        favorites
            .iter()
            .map(|favorite| favorite.path.clone())
            .collect::<Vec<_>>(),
        [text(&root.join("M/Mew/Snow.gp5"))],
        "the orphan's favorite followed"
    );

    // Saved again: in place, nothing to do.
    let again = state
        .metadata
        .save(move_request(&[&target], &[], false))
        .await?;
    assert_eq!(again[0].status, SaveStatus::Unchanged, "{:#?}", again[0]);
    Ok(())
}

#[tokio::test]
async fn edit_info_moves_by_the_organizers_rules() -> Result<(), Box<dyn std::error::Error>> {
    use crate::service::metadata::{SaveRequest, SaveStatus};
    let lib = library()?;
    let root = &lib.root;
    let state = AppState::new(root.clone()).with_allow_edit(true);
    let file = score(root, "pack/a.gp5", "", "");

    // Not with a rename.
    let both = SaveRequest {
        rename: true,
        ..move_request(&[&file], &[], false)
    };
    assert!(matches!(
        state.metadata.save(both).await,
        Err(ServiceError::Invalid { .. })
    ));

    // No artist: it stays, said so.
    let nameless = write(root, "track01.gp5", b"no info, no folder");
    let stays = state
        .metadata
        .save(move_request(&[&nameless], &[], false))
        .await?;
    assert_eq!(
        stays[0].status,
        SaveStatus::Failed,
        "unreadable: {:#?}",
        stays[0]
    );
    let untitled = score(root, "untitled.gp5", "", "");
    let stays = state
        .metadata
        .save(move_request(&[&untitled], &[], false))
        .await?;
    assert_eq!(stays[0].status, SaveStatus::Unchanged, "{:#?}", stays[0]);
    assert!(
        stays[0]
            .warnings
            .iter()
            .any(|warning| warning.contains("can't be placed"))
    );

    // Without the index, an artist folder holding scores already: no orphan.
    write(root, "M/Metallica/Fade to Black.gp5", b"already sorted");
    let one = [
        (MetadataField::Artist, "Metallica"),
        (MetadataField::Title, "One"),
    ];
    let saved = state
        .metadata
        .save(move_request(&[&file], &one, false))
        .await?;
    assert_eq!(
        saved[0].new_path,
        Some(text(&root.join("M/Metallica/One.gp5"))),
        "{:#?}",
        saved[0]
    );
    assert_eq!(
        saved[0].removed_folders,
        [text(&root.join("pack"))],
        "emptied: removed"
    );
    assert!(root.exists());

    // MusicBrainz-less, two files of a batch: the second one isn't an orphan.
    let first = score(root, "drop/x.gp5", "Mansun", "Wide Open Space");
    let second = score(root, "drop/y.gp5", "Mansun", "Taxloss");
    let batch = state
        .metadata
        .save(move_request(&[&first, &second], &[], true))
        .await?;
    let targets: Vec<Option<String>> = batch.iter().map(|item| item.new_path.clone()).collect();
    assert_eq!(
        targets,
        [
            Some(text(&root.join("M/Mansun/Wide Open Space.gp5"))),
            Some(text(&root.join("M/Mansun/Taxloss.gp5")))
        ]
    );
    Ok(())
}
