//! Track setups (Part 12.3): how a track of a score on disk is played with
//! the user's presets — named ("Studio", "Live"), one default per track,
//! made of **parts**: from a bar, a preset and the values it changes
//! (control values, chain effects on/off — stored like a preset's: only
//! what's set, by control id). Setups follow a moved file (Find / Move,
//! like favorites).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::blocking;
use super::favorites::{Candidate, favorite_info, find_candidates, info_from_song, path_text};
use super::gear::{ControlValue, GearView, all_gear};
use super::paths::RootedPath;
use super::presets::{PresetView, all_presets};
use super::score_file::{parse_song, read_score_file};
use super::tune_path;
use crate::service::error::ServiceError;
use crate::store::index::LibraryIndex;
use crate::store::index::search::fold;
use crate::store::index::store::fingerprints_under;
use crate::store::userdata::favorites::FavoriteInfo;
use crate::store::userdata::known_files::{KnownFile, SETUPS};
use crate::store::userdata::setups::{self, NewSetupRow, SetupRow};
use crate::store::userdata::{UserLibrary, unix_millis};

const UNAVAILABLE: &str = "Track setups are unavailable (the user database couldn't be opened)";
const INVALID: &str = "Invalid setup";

pub const MAX_NAME_CHARS: usize = 120;
pub const MAX_PARTS: usize = 256;

/// What a part changes on one gear item of its preset.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PartOverride {
    pub gear_id: i64,
    /// A chain effect switched on or off (`None`: as in the preset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// By control id.
    #[serde(default)]
    pub values: BTreeMap<u32, ControlValue>,
}

/// From bar `bar` (0-based), preset `preset_id` with `overrides`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub bar: u16,
    pub preset_id: i64,
    #[serde(default)]
    pub overrides: Vec<PartOverride>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct SetupView {
    pub id: i64,
    pub path: String,
    pub track: u8,
    pub track_name: String,
    pub name: String,
    pub is_default: bool,
    pub parts: Vec<Part>,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct NewSetup {
    pub path: String,
    pub track: u8,
    pub name: String,
    pub parts: Vec<Part>,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct SetupUpdate {
    pub name: String,
    pub parts: Vec<Part>,
}

/// A setup in the overview: enough to list it and to know its presets.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct SetupBrief {
    pub id: i64,
    pub track: u8,
    pub track_name: String,
    pub name: String,
    pub is_default: bool,
    pub parts: usize,
    /// The presets its parts use.
    pub presets: Vec<i64>,
}

/// A score with setups, for the overview (and Find when it's gone).
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct SetupFileView {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub exists: bool,
    /// Find can look for it: a fingerprint and an index.
    pub can_find: bool,
    pub setups: Vec<SetupBrief>,
}

fn invalid(detail: impl Into<String>) -> ServiceError {
    ServiceError::invalid(INVALID, detail)
}

fn checked_name(name: &str) -> Result<(String, String), ServiceError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(invalid("A name is needed"));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(invalid(format!(
            "The name is longer than {MAX_NAME_CHARS} characters"
        )));
    }
    Ok((name.to_owned(), fold(name)))
}

/// What the parts are checked against.
pub struct PartContext<'a> {
    /// Bars in the score.
    pub measures: usize,
    pub presets: &'a HashMap<i64, PresetView>,
    pub gear: &'a HashMap<i64, GearView>,
}

fn checked_override(
    entry: PartOverride,
    preset: &PresetView,
    gear: &HashMap<i64, GearView>,
) -> Result<PartOverride, ServiceError> {
    let in_chain = preset
        .spec
        .chain
        .iter()
        .any(|item| item.gear_id == entry.gear_id);
    let is_instrument = preset
        .spec
        .instrument
        .as_ref()
        .is_some_and(|item| item.gear_id == entry.gear_id);
    if !in_chain && !is_instrument {
        return Err(invalid(format!(
            "Preset \"{}\" has no gear {}",
            preset.name, entry.gear_id
        )));
    }
    if entry.enabled.is_some() && !in_chain {
        return Err(invalid("Only a chain effect can be switched on or off"));
    }
    let item = gear
        .get(&entry.gear_id)
        .ok_or_else(|| invalid(format!("No gear {}", entry.gear_id)))?;
    for (control_id, value) in &entry.values {
        let control = item
            .spec
            .controls
            .iter()
            .find(|control| control.id() == *control_id)
            .ok_or_else(|| invalid(format!("\"{}\" has no control {control_id}", item.name)))?;
        if !control.accepts(value) {
            return Err(invalid(format!(
                "\"{}\" › \"{}\": this value doesn't fit",
                item.name,
                control.name()
            )));
        }
    }
    Ok(entry)
}

/// `parts` as stored: at least one, the first from bar 1, bars rising and
/// in the score, every preset there, every override on gear of its preset
/// (switching on/off only chain effects) with values that fit; overrides
/// changing nothing dropped.
pub fn checked_parts(
    parts: Vec<Part>,
    context: &PartContext<'_>,
) -> Result<Vec<Part>, ServiceError> {
    if parts.is_empty() {
        return Err(invalid("A setup needs at least one part"));
    }
    if parts.len() > MAX_PARTS {
        return Err(invalid(format!("At most {MAX_PARTS} parts")));
    }
    if parts[0].bar != 0 {
        return Err(invalid("The first part starts at bar 1"));
    }
    let mut previous: Option<u16> = None;
    let mut checked = Vec::with_capacity(parts.len());
    for part in parts {
        if previous.is_some_and(|bar| part.bar <= bar) {
            return Err(invalid("Each part starts after the one before"));
        }
        if usize::from(part.bar) >= context.measures {
            return Err(invalid(format!(
                "Bar {} of {}",
                usize::from(part.bar) + 1,
                context.measures
            )));
        }
        previous = Some(part.bar);
        let preset = context
            .presets
            .get(&part.preset_id)
            .ok_or_else(|| invalid(format!("No preset {} (removed?)", part.preset_id)))?;
        let mut seen = HashSet::new();
        let mut overrides = Vec::new();
        for entry in part.overrides {
            if !seen.insert(entry.gear_id) {
                return Err(invalid("A gear item is overridden twice in a part"));
            }
            let entry = checked_override(entry, preset, context.gear)?;
            if entry.enabled.is_some() || !entry.values.is_empty() {
                overrides.push(entry);
            }
        }
        checked.push(Part {
            bar: part.bar,
            preset_id: part.preset_id,
            overrides,
        });
    }
    Ok(checked)
}

pub(crate) fn view(row: SetupRow) -> Option<SetupView> {
    match serde_json::from_str::<Vec<Part>>(&row.parts) {
        Ok(parts) => Some(SetupView {
            id: row.id,
            path: row.path,
            track: row.track,
            track_name: row.track_name,
            name: row.name,
            is_default: row.is_default,
            parts,
            added_at: row.added_at,
        }),
        Err(err) => {
            tracing::warn!(id = row.id, "setup with unreadable parts left out: {err}");
            None
        }
    }
}

/// The score at `path`: track `track`'s name, its bar count, what's
/// recorded of it. Call from blocking code.
pub(crate) fn read_track(
    path: &Path,
    track: u8,
) -> Result<(String, usize, FavoriteInfo), ServiceError> {
    let (ext, bytes) = read_score_file(path)?;
    let song = parse_song(&ext, &bytes)?;
    let found = song.tracks.get(usize::from(track)).ok_or_else(|| {
        ServiceError::invalid(
            "No such track",
            format!("Track {} of {}", usize::from(track) + 1, song.tracks.len()),
        )
    })?;
    Ok((
        found.name.trim().to_owned(),
        song.measure_headers.len(),
        info_from_song(path, &song),
    ))
}

pub(crate) fn presets_by_id(conn: &Connection) -> Result<HashMap<i64, PresetView>, ServiceError> {
    Ok(all_presets(conn)?
        .into_iter()
        .map(|preset| (preset.id, preset))
        .collect())
}

pub(crate) fn gear_by_id(conn: &Connection) -> Result<HashMap<i64, GearView>, ServiceError> {
    Ok(all_gear(conn)?
        .into_iter()
        .map(|item| (item.id, item))
        .collect())
}

pub(crate) fn to_json(parts: &[Part]) -> Result<String, ServiceError> {
    serde_json::to_string(parts).map_err(|err| ServiceError::Internal(err.to_string()))
}

pub(crate) fn stored(conn: &Connection, id: i64) -> Result<SetupView, ServiceError> {
    setups::get(conn, id)?
        .and_then(view)
        .ok_or_else(|| ServiceError::Internal("setup not stored".to_owned()))
}

fn file_title(file: Option<&KnownFile>, path: &str) -> String {
    file.map(|found| found.title.clone())
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| {
            Path::new(path).file_name().map_or_else(
                || path.to_owned(),
                |name| name.to_string_lossy().into_owned(),
            )
        })
}

/// Where preset `preset_id` is used: "Title › Track › Setup" per setup.
pub(crate) fn uses_of_preset(
    conn: &Connection,
    preset_id: i64,
) -> Result<Vec<String>, ServiceError> {
    let files: HashMap<String, KnownFile> = SETUPS
        .all(conn)?
        .into_iter()
        .map(|file| (file.path.clone(), file))
        .collect();
    Ok(setups::all(conn)?
        .into_iter()
        .filter_map(view)
        .filter(|setup| setup.parts.iter().any(|part| part.preset_id == preset_id))
        .map(|setup| {
            let title = file_title(files.get(&setup.path), &setup.path);
            let track = if setup.track_name.is_empty() {
                format!("{}", usize::from(setup.track) + 1)
            } else {
                setup.track_name.clone()
            };
            format!("{title} › {track} › {}", setup.name)
        })
        .collect())
}

pub struct SetupService {
    userdata: Option<Arc<UserLibrary>>,
    index: Option<Arc<LibraryIndex>>,
    root: PathBuf,
}

impl SetupService {
    pub fn new(
        userdata: Option<Arc<UserLibrary>>,
        index: Option<Arc<LibraryIndex>>,
        root: PathBuf,
    ) -> Self {
        Self {
            userdata,
            index,
            root,
        }
    }

    fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))
    }

    /// The setups of the score at `path` (under the root).
    pub async fn of_file(&self, path: String) -> Result<Vec<SetupView>, ServiceError> {
        let userdata = self.userdata()?;
        let root = self.root.clone();
        blocking(move || {
            if !Path::new(&path).starts_with(&root) {
                return Err(ServiceError::OutsideRoot);
            }
            Ok(setups::of_file(&userdata.connect()?, &path)?
                .into_iter()
                .filter_map(view)
                .collect())
        })
        .await
    }

    /// The scores under the root that have setups, by title.
    pub async fn files(&self) -> Result<Vec<SetupFileView>, ServiceError> {
        let userdata = self.userdata()?;
        let root = self.root.clone();
        let has_index = self.index.is_some();
        blocking(move || {
            let conn = userdata.connect()?;
            let mut by_path: HashMap<String, Vec<SetupBrief>> = HashMap::new();
            for setup in setups::all(&conn)?.into_iter().filter_map(view) {
                let mut presets: Vec<i64> = setup.parts.iter().map(|part| part.preset_id).collect();
                presets.sort_unstable();
                presets.dedup();
                by_path
                    .entry(setup.path.clone())
                    .or_default()
                    .push(SetupBrief {
                        id: setup.id,
                        track: setup.track,
                        track_name: setup.track_name,
                        name: setup.name,
                        is_default: setup.is_default,
                        parts: setup.parts.len(),
                        presets,
                    });
            }
            let mut files: Vec<SetupFileView> = SETUPS
                .all(&conn)?
                .into_iter()
                .filter(|file| Path::new(&file.path).starts_with(&root))
                .map(|file| SetupFileView {
                    title: file_title(Some(&file), &file.path),
                    exists: tune_path::exists(&file.path),
                    can_find: has_index && file.fingerprint.is_some(),
                    setups: by_path.remove(&file.path).unwrap_or_default(),
                    artist: file.artist,
                    path: file.path,
                })
                .collect();
            files.sort_by_cached_key(|file| (fold(&file.title), file.path.clone()));
            Ok(files)
        })
        .await
    }

    pub async fn add(&self, new: NewSetup) -> Result<SetupView, ServiceError> {
        let userdata = self.userdata()?;
        let path = RootedPath::score_file(&self.root, &new.path)?.into_path_buf();
        blocking(move || {
            let (name, name_key) = checked_name(&new.name)?;
            let (track_name, measures, info) = read_track(&path, new.track)?;
            let text = path_text(&path)?;
            let conn = userdata.connect()?;
            let presets = presets_by_id(&conn)?;
            let gear = gear_by_id(&conn)?;
            let context = PartContext {
                measures,
                presets: &presets,
                gear: &gear,
            };
            let parts = checked_parts(new.parts, &context)?;
            if setups::name_taken(&conn, text, new.track, &name_key, None)? {
                return Err(ServiceError::Conflict(format!(
                    "This track already has a setup named \"{name}\""
                )));
            }
            SETUPS.upsert(&conn, text, &info)?;
            let parts_json = to_json(&parts)?;
            let row = NewSetupRow {
                path: text,
                track: new.track,
                track_name: &track_name,
                name: &name,
                name_key: &name_key,
                parts: &parts_json,
            };
            let id = setups::insert(&conn, row, unix_millis())?;
            stored(&conn, id)
        })
        .await
    }

    /// Rename setup `id` and replace its parts (checked against its score).
    pub async fn update(&self, id: i64, update: SetupUpdate) -> Result<SetupView, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let (name, name_key) = checked_name(&update.name)?;
            let conn = userdata.connect()?;
            let row = setups::get(&conn, id)?
                .ok_or_else(|| ServiceError::NotFound("No such setup".to_owned()))?;
            let (_, measures, _) = read_track(Path::new(&row.path), row.track)?;
            let presets = presets_by_id(&conn)?;
            let gear = gear_by_id(&conn)?;
            let context = PartContext {
                measures,
                presets: &presets,
                gear: &gear,
            };
            let parts = checked_parts(update.parts, &context)?;
            if setups::name_taken(&conn, &row.path, row.track, &name_key, Some(id))? {
                return Err(ServiceError::Conflict(format!(
                    "This track already has a setup named \"{name}\""
                )));
            }
            setups::update(&conn, id, &name, &name_key, &to_json(&parts)?)?;
            stored(&conn, id)
        })
        .await
    }

    pub async fn remove(&self, id: i64) -> Result<bool, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || Ok(setups::remove(&mut userdata.connect()?, id)?)).await
    }

    /// Make setup `id` its track's default; the setup.
    pub async fn set_default(&self, id: i64) -> Result<SetupView, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let mut conn = userdata.connect()?;
            if !setups::set_default(&mut conn, id)? {
                return Err(ServiceError::NotFound("No such setup".to_owned()));
            }
            stored(&conn, id)
        })
        .await
    }

    /// Where the moved score once at `path` may be now.
    pub async fn find(&self, path: String) -> Result<Vec<Candidate>, ServiceError> {
        let userdata = self.userdata()?;
        let index = self.index.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "Find needs the library index, which is disabled (--no-index)".to_owned(),
            )
        })?;
        let root = self.root.clone();
        blocking(move || {
            let file = SETUPS
                .get(&userdata.connect()?, &path)?
                .ok_or_else(|| ServiceError::NotFound("No setups for this file".to_owned()))?;
            let target = file.fingerprint.ok_or_else(|| {
                ServiceError::invalid(
                    "Can't find this file",
                    "It couldn't be read when its setups were saved",
                )
            })?;
            let indexed = fingerprints_under(&index.connect()?, &root)?;
            Ok(find_candidates(&target, &file.path, indexed))
        })
        .await
    }

    /// Make the setups of the score once at `from` follow it to `raw_to`
    /// (under the root, without setups of its own); how many moved.
    pub async fn relocate(&self, from: String, raw_to: &str) -> Result<usize, ServiceError> {
        let userdata = self.userdata()?;
        let to = RootedPath::score_file(&self.root, raw_to)?.into_path_buf();
        blocking(move || {
            let text = path_text(&to)?.to_owned();
            let mut conn = userdata.connect()?;
            if SETUPS.get(&conn, &from)?.is_none() {
                return Err(ServiceError::NotFound("No setups for this file".to_owned()));
            }
            if text != from && SETUPS.get(&conn, &text)?.is_some() {
                return Err(ServiceError::Conflict(
                    "That file has setups of its own".to_owned(),
                ));
            }
            let info = favorite_info(&to);
            Ok(setups::relocate(&mut conn, &from, &text, &info)?)
        })
        .await
    }

    /// Forget every setup of the score once at `path`; how many.
    pub async fn forget(&self, path: String) -> Result<usize, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || Ok(setups::forget_file(&mut userdata.connect()?, &path)?)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::gear::{GearService, NewGear};
    use crate::service::presets::{NewPreset, PresetService};
    use serde_json::json;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    struct Setup {
        _dir: tempfile::TempDir,
        root: PathBuf,
        gear: GearService,
        presets: PresetService,
        setups: SetupService,
    }

    /// A root with a score, a guitar (Pickup selector 1), a pedal (Drive 1)
    /// and a delay, presets Clean (guitar + delay off) and Crunch (guitar +
    /// pedal + delay).
    async fn setup() -> (Setup, GearView, GearView, GearView, PresetView, PresetView) {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().canonicalize().expect("canonical").join("root");
        std::fs::create_dir_all(&root).expect("root");
        std::fs::copy(fixture("Demo v5.gp5"), root.join("demo.gp5")).expect("copy");
        let library = Arc::new(UserLibrary::open(&dir.path().join("library.db")).expect("library"));
        let setup = Setup {
            gear: GearService::new(Some(Arc::clone(&library))),
            presets: PresetService::new(Some(Arc::clone(&library))),
            setups: SetupService::new(Some(library), None, root.clone()),
            root,
            _dir: dir,
        };
        let add_gear = |value: serde_json::Value| {
            let new: NewGear = serde_json::from_value(value).expect("gear");
            setup.gear.add(new)
        };
        let guitar = add_gear(
            json!({ "kind": "electric_guitar", "name": "PRS", "spec": { "controls": [
            { "type": "selector", "name": "Pickup", "options": ["Neck", "Bridge"] }
        ] } }),
        )
        .await
        .expect("guitar");
        let pedal = add_gear(
            json!({ "kind": "effect", "name": "DS-1", "spec": { "controls": [
            { "type": "dial", "name": "Drive", "min": 0, "max": 10, "step": 1 }
        ] } }),
        )
        .await
        .expect("pedal");
        let delay = add_gear(json!({ "kind": "effect", "name": "Delay" }))
            .await
            .expect("delay");
        let add_preset = |value: serde_json::Value| {
            let new: NewPreset = serde_json::from_value(value).expect("preset");
            setup.presets.add(new)
        };
        let clean = add_preset(json!({ "name": "Clean", "spec": {
            "instrument": { "gear_id": guitar.id }, "chain": [{ "gear_id": delay.id, "enabled": false }]
        } }))
        .await
        .expect("clean");
        let crunch = add_preset(json!({ "name": "Crunch", "spec": {
            "instrument": { "gear_id": guitar.id }, "chain": [{ "gear_id": pedal.id }, { "gear_id": delay.id }]
        } }))
        .await
        .expect("crunch");
        (setup, guitar, pedal, delay, clean, crunch)
    }

    fn new_setup(path: &Path, value: serde_json::Value) -> NewSetup {
        let mut value = value;
        value["path"] = json!(path.to_string_lossy());
        serde_json::from_value(value).expect("setup")
    }

    #[tokio::test]
    async fn add_list_update_default_remove() -> Result<(), ServiceError> {
        let (setup, guitar, pedal, delay, clean, crunch) = setup().await;
        let score = setup.root.join("demo.gp5");
        let live = setup
            .setups
            .add(new_setup(
                &score,
                json!({ "track": 0, "name": " Live ", "parts": [
                { "bar": 0, "preset_id": clean.id },
                { "bar": 4, "preset_id": crunch.id, "overrides": [
                    { "gear_id": pedal.id, "values": { "1": 7 } },
                    { "gear_id": delay.id, "enabled": false },
                    { "gear_id": guitar.id }
                ] }
            ] }),
            ))
            .await?;
        assert_eq!((live.name.as_str(), live.is_default), ("Live", true));
        assert!(!live.track_name.is_empty());
        // The override changing nothing is dropped.
        assert_eq!(live.parts[1].overrides.len(), 2);

        let studio = setup
            .setups
            .add(new_setup(&score, json!({ "track": 0, "name": "Studio", "parts": [{ "bar": 0, "preset_id": crunch.id }] })))
            .await?;
        assert!(!studio.is_default);
        let clash = setup
            .setups
            .add(new_setup(&score, json!({ "track": 0, "name": "live", "parts": [{ "bar": 0, "preset_id": clean.id }] })))
            .await;
        assert!(matches!(clash, Err(ServiceError::Conflict(_))));

        let text = score.to_string_lossy().into_owned();
        let listed = setup.setups.of_file(text.clone()).await?;
        assert_eq!(listed.len(), 2);

        let renamed = setup
            .setups
            .update(
                studio.id,
                SetupUpdate {
                    name: "Studio take".to_owned(),
                    parts: vec![Part {
                        bar: 0,
                        preset_id: clean.id,
                        overrides: vec![],
                    }],
                },
            )
            .await?;
        assert_eq!(
            (renamed.name.as_str(), renamed.parts[0].preset_id),
            ("Studio take", clean.id)
        );
        assert!(setup.setups.set_default(studio.id).await?.is_default);
        assert!(
            !setup
                .setups
                .of_file(text.clone())
                .await?
                .iter()
                .any(|item| item.id == live.id && item.is_default)
        );

        // A preset in use can't go; the message names where.
        let refused = setup.presets.remove(crunch.id).await;
        match refused {
            Err(ServiceError::Conflict(detail)) => assert!(detail.contains("Live"), "{detail}"),
            other => panic!("{other:?}"),
        }

        let files = setup.setups.files().await?;
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].setups.len(), 2);
        assert!(files[0].exists && !files[0].can_find);
        assert!(
            files[0]
                .setups
                .iter()
                .any(|brief| brief.presets == vec![clean.id, crunch.id])
        );

        assert!(setup.setups.remove(live.id).await?);
        assert!(!setup.setups.remove(live.id).await?);
        assert!(setup.presets.remove(crunch.id).await?);
        Ok(())
    }

    #[tokio::test]
    async fn parts_are_checked() {
        let (setup, guitar, pedal, delay, clean, crunch) = setup().await;
        let score = setup.root.join("demo.gp5");
        let bad = [
            json!([]),
            json!([{ "bar": 1, "preset_id": clean.id }]),
            json!([{ "bar": 0, "preset_id": clean.id }, { "bar": 0, "preset_id": crunch.id }]),
            json!([{ "bar": 0, "preset_id": clean.id }, { "bar": 60000, "preset_id": crunch.id }]),
            json!([{ "bar": 0, "preset_id": 999 }]),
            // The pedal isn't in Clean.
            json!([{ "bar": 0, "preset_id": clean.id, "overrides": [{ "gear_id": pedal.id, "values": { "1": 3 } }] }]),
            // The instrument can't be switched off.
            json!([{ "bar": 0, "preset_id": clean.id, "overrides": [{ "gear_id": guitar.id, "enabled": false }] }]),
            json!([{ "bar": 0, "preset_id": crunch.id, "overrides": [{ "gear_id": pedal.id, "values": { "1": 11 } }] }]),
            json!([{ "bar": 0, "preset_id": crunch.id, "overrides": [{ "gear_id": pedal.id, "values": { "9": 1 } }] }]),
            json!([{ "bar": 0, "preset_id": crunch.id, "overrides": [
                { "gear_id": delay.id, "enabled": true }, { "gear_id": delay.id, "enabled": false }
            ] }]),
        ];
        for parts in bad {
            let result = setup
                .setups
                .add(new_setup(
                    &score,
                    json!({ "track": 0, "name": "Bad", "parts": parts.clone() }),
                ))
                .await;
            assert!(
                matches!(result, Err(ServiceError::Invalid { .. })),
                "{parts}: {result:?}"
            );
        }
        let no_track = setup
            .setups
            .add(new_setup(
                &score,
                json!({ "track": 99, "name": "X", "parts": [{ "bar": 0, "preset_id": clean.id }] }),
            ))
            .await;
        assert!(matches!(no_track, Err(ServiceError::Invalid { .. })));
        let outside = setup
            .setups
            .add(
                serde_json::from_value(
                    json!({ "path": "/etc/passwd", "track": 0, "name": "X", "parts": [] }),
                )
                .expect("setup"),
            )
            .await;
        assert!(outside.is_err());
    }

    #[tokio::test]
    async fn setups_follow_a_moved_file_and_can_be_forgotten() -> Result<(), ServiceError> {
        let (setup, _, _, _, clean, _) = setup().await;
        let score = setup.root.join("demo.gp5");
        setup
            .setups
            .add(new_setup(&score, json!({ "track": 0, "name": "Live", "parts": [{ "bar": 0, "preset_id": clean.id }] })))
            .await?;
        let moved = setup.root.join("moved.gp5");
        std::fs::rename(&score, &moved).map_err(|err| ServiceError::Internal(err.to_string()))?;
        let from = score.to_string_lossy().into_owned();
        let files = setup.setups.files().await?;
        assert!(!files[0].exists);
        // Find needs the index (none here).
        assert!(matches!(
            setup.setups.find(from.clone()).await,
            Err(ServiceError::Unavailable(_))
        ));

        assert_eq!(
            setup
                .setups
                .relocate(from.clone(), &moved.to_string_lossy())
                .await?,
            1
        );
        let to = moved.to_string_lossy().into_owned();
        assert_eq!(setup.setups.of_file(to.clone()).await?.len(), 1);
        assert!(setup.setups.files().await?[0].exists);
        assert!(matches!(
            setup.setups.relocate(from, &to).await,
            Err(ServiceError::NotFound(_))
        ));
        assert_eq!(setup.setups.forget(to).await?, 1);
        assert!(setup.setups.files().await?.is_empty());
        Ok(())
    }
}
