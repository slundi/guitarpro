//! Moving track setups around (Part 12.4): a setup exported as a JSON
//! document with the presets and gear it uses, imported into a track (of
//! this or another library), or copied to another track.
//!
//! On import, gear is matched by kind + name and presets by name: an
//! existing one is reused when it's the same (same controls; same gear and
//! values), else the imported one gets "<name> (imported <stamp>)" — the
//! stamp is the client's local time, sent with the request. Control ids are
//! mapped by control name; values and parts that don't fit are left out,
//! and so are parts whose bar the target score hasn't ("as it is, ignoring
//! the bars it lacks").

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::blocking;
use super::favorites::path_text;
use super::gear::{Control, GearKind, GearSpec, GearView, all_gear, checked_spec as checked_gear};
use super::paths::RootedPath;
use super::presets::{
    PresetGear, PresetSpec, PresetView, all_presets, checked_spec as checked_preset,
};
use super::setups::{
    Part, PartContext, PartOverride, SetupView, checked_parts, gear_by_id, presets_by_id,
    read_track, stored, to_json, view,
};
use crate::service::error::ServiceError;
use crate::store::index::search::fold;
use crate::store::userdata::gear::{self as gear_store, GearFields};
use crate::store::userdata::known_files::SETUPS;
use crate::store::userdata::presets::{self as preset_store, PresetFields};
use crate::store::userdata::setups::{self as setup_store, NewSetupRow};
use crate::store::userdata::{UserDataError, UserLibrary, unix_millis};

/// The document's `format`.
pub const FORMAT: &str = "guitar-io-setups";
/// The newest `version` this server reads and writes.
pub const VERSION: u32 = 1;
const MAX_NAME_CHARS: usize = 120;
const MAX_STAMP_CHARS: usize = 40;
const MAX_COPY_SUFFIX: u32 = 1000;

/// Gear in a document; `id` only links the presets to it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DocGear {
    pub id: i64,
    pub kind: GearKind,
    pub name: String,
    #[serde(default)]
    pub spec: GearSpec,
}

/// A preset in a document; its `gear_id`s are the document's gear ids.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DocPreset {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub spec: PresetSpec,
}

/// A setup in a document; its parts' `preset_id`s are the document's.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DocSetup {
    pub name: String,
    #[serde(default)]
    pub track_name: String,
    pub parts: Vec<Part>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Document {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub gear: Vec<DocGear>,
    #[serde(default)]
    pub presets: Vec<DocPreset>,
    #[serde(default)]
    pub setups: Vec<DocSetup>,
}

/// What an import did.
#[derive(Serialize, Debug, Clone, Default, PartialEq)]
pub struct ImportReport {
    pub gear_added: usize,
    pub gear_reused: usize,
    pub presets_added: usize,
    pub presets_reused: usize,
    /// The setups created on the target track.
    pub setups: Vec<SetupView>,
    /// Parts left out: their bar isn't in the target score, or their preset
    /// couldn't come.
    pub parts_dropped: usize,
}

fn invalid(detail: impl Into<String>) -> ServiceError {
    ServiceError::invalid("Invalid import", detail)
}

/// The client's stamp, trimmed and checked.
fn checked_stamp(stamp: &str) -> Result<String, ServiceError> {
    let stamp = stamp.trim();
    if stamp.is_empty() || stamp.chars().count() > MAX_STAMP_CHARS {
        return Err(invalid(format!(
            "The import stamp needs 1 to {MAX_STAMP_CHARS} characters"
        )));
    }
    Ok(stamp.to_owned())
}

/// `name` when free, else "`name` (imported `stamp`)", then " 2", " 3"…;
/// within the name length.
fn import_name(
    name: &str,
    stamp: &str,
    mut taken: impl FnMut(&str) -> Result<bool, ServiceError>,
) -> Result<String, ServiceError> {
    let name = name.trim();
    if !taken(name)? {
        return Ok(name.to_owned());
    }
    let suffix = format!(" (imported {stamp})");
    let room = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
    let base: String = name.chars().take(room).collect();
    let stamped = format!("{}{suffix}", base.trim_end());
    if !taken(&stamped)? {
        return Ok(stamped);
    }
    for number in 2..=MAX_COPY_SUFFIX {
        let more = format!("{suffix} {number}");
        let room = MAX_NAME_CHARS.saturating_sub(more.chars().count());
        let base: String = name.chars().take(room).collect();
        let candidate = format!("{}{more}", base.trim_end());
        if !taken(&candidate)? {
            return Ok(candidate);
        }
    }
    Err(ServiceError::Conflict(format!(
        "No free name for \"{name}\""
    )))
}

/// Whether `existing` is `imported`'s name, or an earlier import of it
/// ("Crunch (imported …)"): candidates for reuse when the same.
fn same_or_imported(existing: &str, imported: &str) -> bool {
    let existing = fold(existing);
    let imported = fold(imported);
    existing == imported || existing.starts_with(&format!("{imported} (imported "))
}

/// A control without what doesn't make it a different control (its id).
fn control_key(control: &Control) -> (String, String) {
    let mut copy = control.clone();
    copy.set_id(0);
    (
        fold(control.name()),
        serde_json::to_string(&copy).unwrap_or_default(),
    )
}

/// Same controls (names folded, types, ranges, positions, defaults), in any
/// order.
fn same_controls(left: &GearSpec, right: &GearSpec) -> bool {
    let mut left: Vec<_> = left.controls.iter().map(control_key).collect();
    let mut right: Vec<_> = right.controls.iter().map(control_key).collect();
    left.sort();
    right.sort();
    left == right
}

/// Imported control id → the target's, matched by folded name.
fn control_map(imported: &GearSpec, target: &GearSpec) -> HashMap<u32, u32> {
    let by_name: HashMap<String, u32> = target
        .controls
        .iter()
        .map(|control| (fold(control.name()), control.id()))
        .collect();
    imported
        .controls
        .iter()
        .filter_map(|control| {
            by_name
                .get(&fold(control.name()))
                .map(|id| (control.id(), *id))
        })
        .collect()
}

/// A document gear item, where it went, and how its control ids map.
struct GearTarget {
    id: i64,
    controls: HashMap<u32, u32>,
}

/// `values` keyed by the target's control ids, those that fit only.
fn mapped_values<V: Clone>(
    values: &BTreeMap<u32, V>,
    target: &GearTarget,
    item: &GearView,
    fits: impl Fn(&Control, &V) -> bool,
) -> BTreeMap<u32, V> {
    values
        .iter()
        .filter_map(|(control_id, value)| {
            let mapped = *target.controls.get(control_id)?;
            let control = item
                .spec
                .controls
                .iter()
                .find(|control| control.id() == mapped)?;
            fits(control, value).then(|| (mapped, value.clone()))
        })
        .collect()
}

/// The setup `id` as a document: it, its presets and their gear.
pub(crate) fn export(conn: &Connection, id: i64) -> Result<Document, ServiceError> {
    let setup = setup_store::get(conn, id)?
        .and_then(view)
        .ok_or_else(|| ServiceError::NotFound("No such setup".to_owned()))?;
    let presets = presets_by_id(conn)?;
    let gear = gear_by_id(conn)?;
    let mut preset_ids: Vec<i64> = setup.parts.iter().map(|part| part.preset_id).collect();
    preset_ids.sort_unstable();
    preset_ids.dedup();
    let doc_presets: Vec<DocPreset> = preset_ids
        .iter()
        .filter_map(|id| presets.get(id))
        .map(|preset| DocPreset {
            id: preset.id,
            name: preset.name.clone(),
            spec: preset.spec.clone(),
        })
        .collect();
    let mut gear_ids: Vec<i64> = doc_presets
        .iter()
        .flat_map(|preset| {
            preset
                .spec
                .instrument
                .iter()
                .chain(preset.spec.chain.iter())
                .map(|entry| entry.gear_id)
        })
        .collect();
    gear_ids.sort_unstable();
    gear_ids.dedup();
    let doc_gear = gear_ids
        .iter()
        .filter_map(|id| gear.get(id))
        .map(|item| DocGear {
            id: item.id,
            kind: item.kind,
            name: item.name.clone(),
            spec: item.spec.clone(),
        })
        .collect();
    Ok(Document {
        format: FORMAT.to_owned(),
        version: VERSION,
        gear: doc_gear,
        presets: doc_presets,
        setups: vec![DocSetup {
            name: setup.name,
            track_name: setup.track_name,
            parts: setup.parts,
        }],
    })
}

/// Bring `document`'s gear and presets in (reused or added), then its setups
/// onto `track` of the score at `path` (bars it lacks left out). One
/// transaction: all or nothing.
pub(crate) fn import(
    conn: &mut Connection,
    document: Document,
    path: &Path,
    track: u8,
    stamp: &str,
) -> Result<ImportReport, ServiceError> {
    if document.format != FORMAT {
        return Err(invalid(format!("Not a {FORMAT} document")));
    }
    if document.version == 0 || document.version > VERSION {
        return Err(invalid(format!(
            "Version {} isn't one this server reads (up to {VERSION})",
            document.version
        )));
    }
    let stamp = checked_stamp(stamp)?;
    let (track_name, measures, info) = read_track(path, track)?;
    let text = path_text(path)?.to_owned();
    let tx = conn.transaction().map_err(UserDataError::from)?;
    let mut report = ImportReport::default();

    // Gear.
    let mut gear_targets: HashMap<i64, GearTarget> = HashMap::new();
    for doc_item in document.gear {
        let imported = checked_gear(doc_item.kind, doc_item.spec.clone(), None)?;
        // `checked_gear` gave fresh ids in order: the document's, mapped.
        let fresh: HashMap<u32, u32> = doc_item
            .spec
            .controls
            .iter()
            .zip(imported.controls.iter())
            .map(|(old, new)| (old.id(), new.id()))
            .collect();
        let existing = all_gear(&tx)?.into_iter().find(|item| {
            item.kind == doc_item.kind
                && same_or_imported(&item.name, &doc_item.name)
                && same_controls(&item.spec, &imported)
        });
        if let Some(item) = existing {
            let by_name = control_map(&imported, &item.spec);
            let controls = fresh
                .iter()
                .filter_map(|(old, new)| by_name.get(new).map(|target| (*old, *target)))
                .collect();
            gear_targets.insert(
                doc_item.id,
                GearTarget {
                    id: item.id,
                    controls,
                },
            );
            report.gear_reused += 1;
            continue;
        }
        let kind = doc_item.kind.as_str();
        let name = import_name(&doc_item.name, &stamp, |candidate| {
            Ok(gear_store::name_taken(&tx, kind, &fold(candidate), None)?)
        })?;
        let spec_json = serde_json::to_string(&imported)
            .map_err(|err| ServiceError::Internal(err.to_string()))?;
        let name_key = fold(&name);
        let fields = GearFields {
            kind,
            name: &name,
            name_key: &name_key,
            spec: &spec_json,
        };
        let id = gear_store::insert(&tx, fields, unix_millis())?;
        gear_targets.insert(
            doc_item.id,
            GearTarget {
                id,
                controls: fresh,
            },
        );
        report.gear_added += 1;
    }
    let gear = gear_by_id(&tx)?;

    // Presets.
    let map_entry = |entry: &PresetGear| -> Option<PresetGear> {
        let target = gear_targets.get(&entry.gear_id)?;
        let item = gear.get(&target.id)?;
        Some(PresetGear {
            gear_id: target.id,
            enabled: entry.enabled,
            values: mapped_values(&entry.values, target, item, Control::accepts),
        })
    };
    let mut preset_targets: HashMap<i64, i64> = HashMap::new();
    for doc_preset in document.presets {
        let spec = PresetSpec {
            instrument: doc_preset.spec.instrument.as_ref().and_then(map_entry),
            chain: doc_preset.spec.chain.iter().filter_map(map_entry).collect(),
            notes: doc_preset.spec.notes.clone(),
        };
        let spec = checked_preset(spec, &gear)?;
        let existing = all_presets(&tx)?
            .into_iter()
            .find(|preset| same_or_imported(&preset.name, &doc_preset.name) && preset.spec == spec);
        if let Some(preset) = existing {
            preset_targets.insert(doc_preset.id, preset.id);
            report.presets_reused += 1;
            continue;
        }
        let name = import_name(&doc_preset.name, &stamp, |candidate| {
            Ok(preset_store::name_taken(&tx, &fold(candidate), None)?)
        })?;
        let spec_json =
            serde_json::to_string(&spec).map_err(|err| ServiceError::Internal(err.to_string()))?;
        let name_key = fold(&name);
        let fields = PresetFields {
            name: &name,
            name_key: &name_key,
            spec: &spec_json,
        };
        let id = preset_store::insert(&tx, fields, unix_millis())?;
        preset_targets.insert(doc_preset.id, id);
        report.presets_added += 1;
    }
    let presets: HashMap<i64, PresetView> = presets_by_id(&tx)?;

    // Setups.
    for doc_setup in document.setups {
        let mut parts = Vec::new();
        for part in doc_setup.parts {
            let Some(preset_id) = preset_targets.get(&part.preset_id).copied() else {
                report.parts_dropped += 1;
                continue;
            };
            if usize::from(part.bar) >= measures {
                report.parts_dropped += 1;
                continue;
            }
            let preset = presets.get(&preset_id);
            let in_preset = |gear_id: i64| {
                preset.is_some_and(|preset| {
                    preset
                        .spec
                        .instrument
                        .iter()
                        .chain(preset.spec.chain.iter())
                        .any(|entry| entry.gear_id == gear_id)
                })
            };
            let in_chain = |gear_id: i64| {
                preset.is_some_and(|preset| {
                    preset
                        .spec
                        .chain
                        .iter()
                        .any(|entry| entry.gear_id == gear_id)
                })
            };
            let overrides = part
                .overrides
                .iter()
                .filter_map(|entry| {
                    let target = gear_targets.get(&entry.gear_id)?;
                    let item = gear.get(&target.id)?;
                    if !in_preset(target.id) {
                        return None;
                    }
                    Some(PartOverride {
                        gear_id: target.id,
                        enabled: entry.enabled.filter(|_| in_chain(target.id)),
                        values: mapped_values(&entry.values, target, item, Control::accepts),
                    })
                })
                .collect();
            parts.push(Part {
                bar: part.bar,
                preset_id,
                overrides,
            });
        }
        // Without its bar-1 part there's no setup to make.
        if parts.first().is_none_or(|part| part.bar != 0) {
            report.parts_dropped += parts.len();
            continue;
        }
        let context = PartContext {
            measures,
            presets: &presets,
            gear: &gear,
        };
        let parts = checked_parts(parts, &context)?;
        let name = import_name(&doc_setup.name, &stamp, |candidate| {
            Ok(setup_store::name_taken(
                &tx,
                &text,
                track,
                &fold(candidate),
                None,
            )?)
        })?;
        SETUPS.upsert(&tx, &text, &info)?;
        let parts_json = to_json(&parts)?;
        let name_key = fold(&name);
        let row = NewSetupRow {
            path: &text,
            track,
            track_name: &track_name,
            name: &name,
            name_key: &name_key,
            parts: &parts_json,
        };
        let id = setup_store::insert(&tx, row, unix_millis())?;
        report.setups.push(stored(&tx, id)?);
    }
    tx.commit().map_err(UserDataError::from)?;
    Ok(report)
}

pub struct TransferService {
    userdata: Option<Arc<UserLibrary>>,
    root: PathBuf,
}

impl TransferService {
    pub fn new(userdata: Option<Arc<UserLibrary>>, root: PathBuf) -> Self {
        Self { userdata, root }
    }

    fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "Track setups are unavailable (the user database couldn't be opened)".to_owned(),
            )
        })
    }

    /// Setup `id` as a document.
    pub async fn export(&self, id: i64) -> Result<Document, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || export(&userdata.connect()?, id)).await
    }

    /// Import `document` onto `track` of the score at `raw_path`.
    pub async fn import(
        &self,
        document: Document,
        raw_path: &str,
        track: u8,
        stamp: String,
    ) -> Result<ImportReport, ServiceError> {
        let userdata = self.userdata()?;
        let path = RootedPath::score_file(&self.root, raw_path)?.into_path_buf();
        blocking(move || import(&mut userdata.connect()?, document, &path, track, &stamp)).await
    }

    /// Copy setup `id` onto `track` of the score at `raw_path` (its presets
    /// and gear are the same: reused).
    pub async fn copy(
        &self,
        id: i64,
        raw_path: &str,
        track: u8,
        stamp: String,
    ) -> Result<ImportReport, ServiceError> {
        let userdata = self.userdata()?;
        let path = RootedPath::score_file(&self.root, raw_path)?.into_path_buf();
        blocking(move || {
            let mut conn = userdata.connect()?;
            let document = export(&conn, id)?;
            import(&mut conn, document, &path, track, &stamp)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::gear::{GearService, NewGear};
    use crate::service::presets::{NewPreset, PresetService};
    use crate::service::setups::{NewSetup, SetupService};
    use serde_json::json;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    struct Library {
        _dir: tempfile::TempDir,
        root: PathBuf,
        gear: GearService,
        presets: PresetService,
        setups: SetupService,
        transfer: TransferService,
    }

    /// A library with a score (`demo.gp5`, 4+ bars) and a short one.
    fn library() -> Library {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().canonicalize().expect("canonical").join("root");
        std::fs::create_dir_all(&root).expect("root");
        std::fs::copy(fixture("Demo v5.gp5"), root.join("demo.gp5")).expect("copy");
        std::fs::copy(fixture("001_Funky_Guy.gp5"), root.join("short.gp5")).expect("copy");
        let userdata =
            Arc::new(UserLibrary::open(&dir.path().join("library.db")).expect("library"));
        Library {
            gear: GearService::new(Some(Arc::clone(&userdata))),
            presets: PresetService::new(Some(Arc::clone(&userdata))),
            setups: SetupService::new(Some(Arc::clone(&userdata)), None, root.clone()),
            transfer: TransferService::new(Some(userdata), root.clone()),
            root,
            _dir: dir,
        }
    }

    async fn rig(library: &Library, drive_max: u32) -> (GearView, PresetView) {
        let new: NewGear = serde_json::from_value(json!({
            "kind": "effect", "name": "DS-1",
            "spec": { "controls": [
                { "type": "switch", "name": "Boost" },
                { "type": "dial", "name": "Drive", "min": 0, "max": drive_max, "step": 1 }
            ] }
        }))
        .expect("gear");
        let pedal = library.gear.add(new).await.expect("pedal");
        let drive = pedal.spec.controls[1].id();
        let new: NewPreset = serde_json::from_value(json!({
            "name": "Crunch",
            "spec": { "chain": [{ "gear_id": pedal.id, "values": { drive.to_string(): 7 } }] }
        }))
        .expect("preset");
        let crunch = library.presets.add(new).await.expect("preset");
        (pedal, crunch)
    }

    async fn live(library: &Library, pedal: &GearView, crunch: &PresetView) -> SetupView {
        let drive = pedal.spec.controls[1].id();
        let new: NewSetup = serde_json::from_value(json!({
            "path": library.root.join("demo.gp5").to_string_lossy(), "track": 0, "name": "Live",
            "parts": [
                { "bar": 0, "preset_id": crunch.id },
                { "bar": 3, "preset_id": crunch.id, "overrides": [{ "gear_id": pedal.id, "values": { drive.to_string(): 9 } }] }
            ]
        }))
        .expect("setup");
        library.setups.add(new).await.expect("setup")
    }

    #[test]
    fn import_names_get_the_stamp_then_a_number() -> Result<(), ServiceError> {
        let stamp = "2026-12-06 15:40:12";
        assert_eq!(import_name("Crunch", stamp, |_| Ok(false))?, "Crunch");
        let taken = ["Crunch", "Crunch (imported 2026-12-06 15:40:12)"];
        assert_eq!(
            import_name("Crunch", stamp, |name| Ok(taken.contains(&name)))?,
            "Crunch (imported 2026-12-06 15:40:12) 2"
        );
        let long = "x".repeat(MAX_NAME_CHARS);
        let name = import_name(&long, stamp, |name| Ok(name == long))?;
        assert!(
            name.chars().count() <= MAX_NAME_CHARS
                && name.ends_with("(imported 2026-12-06 15:40:12)")
        );
        assert!(same_or_imported("Crunch", "crunch"));
        assert!(same_or_imported(
            "Crunch (imported 2026-12-06 15:40:12)",
            "Crunch"
        ));
        assert!(!same_or_imported("Crunchy", "Crunch"));
        assert!(checked_stamp(" ").is_err());
        assert!(checked_stamp(&"9".repeat(MAX_STAMP_CHARS + 1)).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn export_then_import_elsewhere_maps_everything() -> Result<(), ServiceError> {
        let source = library();
        let (pedal, crunch) = rig(&source, 10).await;
        let setup = live(&source, &pedal, &crunch).await;
        let document = source.transfer.export(setup.id).await?;
        assert_eq!(
            (document.format.as_str(), document.version),
            (FORMAT, VERSION)
        );
        assert_eq!(
            (
                document.gear.len(),
                document.presets.len(),
                document.setups.len()
            ),
            (1, 1, 1)
        );
        // It reads back from its JSON.
        let json = serde_json::to_string(&document)
            .map_err(|err| ServiceError::Internal(err.to_string()))?;
        let document: Document =
            serde_json::from_str(&json).map_err(|err| ServiceError::Internal(err.to_string()))?;

        // Another library already has a different "DS-1" (Drive up to 20)
        // and its own "Crunch": both imported under stamped names.
        let target = library();
        rig(&target, 20).await;
        let report = target
            .transfer
            .import(
                document.clone(),
                &target.root.join("demo.gp5").to_string_lossy(),
                1,
                "2026-12-06 15:40:12".to_owned(),
            )
            .await?;
        assert_eq!(
            (
                report.gear_added,
                report.gear_reused,
                report.presets_added,
                report.presets_reused
            ),
            (1, 0, 1, 0)
        );
        let names: Vec<String> = target
            .gear
            .list()
            .await?
            .into_iter()
            .map(|item| item.name)
            .collect();
        assert!(
            names.contains(&"DS-1 (imported 2026-12-06 15:40:12)".to_owned()),
            "{names:?}"
        );
        let created = &report.setups[0];
        assert_eq!(
            (created.name.as_str(), created.track, created.parts.len()),
            ("Live", 1, 2)
        );
        // The parts point at the imported preset and pedal, the override at
        // the imported Drive control.
        let presets = target.presets.list().await?;
        let imported = presets
            .iter()
            .find(|preset| preset.id == created.parts[0].preset_id)
            .expect("preset");
        assert_eq!(imported.name, "Crunch (imported 2026-12-06 15:40:12)");
        let new_pedal = imported.spec.chain[0].gear_id;
        let override_entry = &created.parts[1].overrides[0];
        assert_eq!(override_entry.gear_id, new_pedal);
        assert_eq!(override_entry.values.len(), 1);

        // Importing the same document again reuses what's there now; the
        // setup's name is taken on that track: stamped.
        let again = target
            .transfer
            .import(
                document,
                &target.root.join("demo.gp5").to_string_lossy(),
                1,
                "2026-12-06 15:41:00".to_owned(),
            )
            .await?;
        assert_eq!(
            (
                again.gear_added,
                again.gear_reused,
                again.presets_added,
                again.presets_reused
            ),
            (0, 1, 0, 1)
        );
        assert_eq!(again.setups[0].name, "Live (imported 2026-12-06 15:41:00)");
        Ok(())
    }

    #[tokio::test]
    async fn copy_reuses_the_presets_and_drops_bars_the_target_lacks() -> Result<(), ServiceError> {
        let library = library();
        let (pedal, crunch) = rig(&library, 10).await;
        let setup = live(&library, &pedal, &crunch).await;
        // Another track of the same score: everything kept, all reused.
        let same = library
            .transfer
            .copy(
                setup.id,
                &library.root.join("demo.gp5").to_string_lossy(),
                1,
                "2026-12-06 16:00:00".to_owned(),
            )
            .await?;
        assert_eq!(
            (
                same.gear_reused,
                same.presets_reused,
                same.gear_added,
                same.presets_added
            ),
            (1, 1, 0, 0)
        );
        assert_eq!(same.setups[0].parts, setup.parts);
        assert_eq!(library.presets.list().await?.len(), 1);
        // The same track: the name is taken, stamped.
        let twice = library
            .transfer
            .copy(
                setup.id,
                &library.root.join("demo.gp5").to_string_lossy(),
                0,
                "2026-12-06 16:00:01".to_owned(),
            )
            .await?;
        assert_eq!(twice.setups[0].name, "Live (imported 2026-12-06 16:00:01)");
        assert!(!twice.setups[0].is_default);
        Ok(())
    }

    #[tokio::test]
    async fn a_short_target_keeps_the_parts_it_has_bars_for() -> Result<(), ServiceError> {
        let library = library();
        let (pedal, crunch) = rig(&library, 10).await;
        let setup = live(&library, &pedal, &crunch).await;
        let short = library.root.join("short.gp5");
        let (_, measures, _) = read_track(&short, 0)?;
        let copied = library
            .transfer
            .copy(
                setup.id,
                &short.to_string_lossy(),
                0,
                "2026-12-06 16:10:00".to_owned(),
            )
            .await?;
        let kept = copied.setups[0].parts.len();
        if measures > 3 {
            assert_eq!((kept, copied.parts_dropped), (2, 0));
        } else {
            assert_eq!((kept, copied.parts_dropped), (1, 1));
        }
        Ok(())
    }

    #[tokio::test]
    async fn bad_documents_are_refused_untouched() -> Result<(), ServiceError> {
        let library = library();
        let path = library.root.join("demo.gp5").to_string_lossy().into_owned();
        let wrong_format = Document {
            format: "other".to_owned(),
            version: 1,
            gear: vec![],
            presets: vec![],
            setups: vec![],
        };
        assert!(matches!(
            library
                .transfer
                .import(wrong_format, &path, 0, "now".to_owned())
                .await,
            Err(ServiceError::Invalid { .. })
        ));
        let future = Document {
            format: FORMAT.to_owned(),
            version: 2,
            gear: vec![],
            presets: vec![],
            setups: vec![],
        };
        assert!(
            library
                .transfer
                .import(future, &path, 0, "now".to_owned())
                .await
                .is_err()
        );
        // Gear that doesn't check out stops the whole import: nothing stays.
        let broken: Document = serde_json::from_value(json!({
            "format": FORMAT, "version": 1,
            "gear": [
                { "id": 1, "kind": "amp", "name": "Good" },
                { "id": 2, "kind": "effect", "name": "Bad", "spec": { "controls": [
                    { "type": "dial", "name": "X", "min": 5, "max": 1, "step": 1 }
                ] } }
            ]
        }))
        .map_err(|err| ServiceError::Internal(err.to_string()))?;
        assert!(
            library
                .transfer
                .import(broken, &path, 0, "now".to_owned())
                .await
                .is_err()
        );
        assert!(library.gear.list().await?.is_empty());
        assert!(matches!(
            library.transfer.export(999).await,
            Err(ServiceError::NotFound(_))
        ));
        Ok(())
    }
}
