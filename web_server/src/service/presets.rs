//! Presets (Part 12.2): an optional instrument and an ordered effect chain
//! from the user's gear, each with the control values the user set — a
//! control left alone follows its gear's default. Values point at control
//! ids, which survive renaming a control. Names are unique (folded).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::gear::{ControlValue, GearView, all_gear};
use super::{blocking, setups};
use crate::service::error::ServiceError;
use crate::store::index::search::fold;
use crate::store::userdata::presets::{self, PresetFields, PresetRow};
use crate::store::userdata::{UserLibrary, unix_millis};

const UNAVAILABLE: &str = "Presets are unavailable (the user database couldn't be opened)";
const INVALID: &str = "Invalid preset";

pub const MAX_NAME_CHARS: usize = 120;
pub const MAX_NOTES_CHARS: usize = 2000;
pub const MAX_CHAIN: usize = 32;
const MAX_COPY_SUFFIX: u32 = 1000;

const fn enabled() -> bool {
    true
}

/// One gear item in a preset, with the values set for its controls (by
/// control id).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PresetGear {
    pub gear_id: i64,
    /// In the chain: switched on (the instrument always is).
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub values: BTreeMap<u32, ControlValue>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct PresetSpec {
    #[serde(default)]
    pub instrument: Option<PresetGear>,
    /// In signal order.
    #[serde(default)]
    pub chain: Vec<PresetGear>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct PresetView {
    pub id: i64,
    pub name: String,
    pub spec: PresetSpec,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct NewPreset {
    pub name: String,
    #[serde(default)]
    pub spec: PresetSpec,
}

/// A preset using a gear item, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetUse {
    pub name: String,
    pub as_instrument: bool,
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

/// `entry`'s values checked against its gear's controls.
fn checked_values(entry: &PresetGear, item: &GearView) -> Result<(), ServiceError> {
    for (control_id, value) in &entry.values {
        let Some(control) = item
            .spec
            .controls
            .iter()
            .find(|control| control.id() == *control_id)
        else {
            return Err(invalid(format!(
                "\"{}\" has no control {control_id}",
                item.name
            )));
        };
        if !control.accepts(value) {
            return Err(invalid(format!(
                "\"{}\" › \"{}\": this value doesn't fit",
                item.name,
                control.name()
            )));
        }
    }
    Ok(())
}

/// `spec` as stored: every gear item there and fit for its place (the
/// instrument one that can be played, the chain effects, amps…; each item
/// once), every value one its control can take, the instrument switched on.
pub fn checked_spec(
    spec: PresetSpec,
    gear: &HashMap<i64, GearView>,
) -> Result<PresetSpec, ServiceError> {
    let find = |entry: &PresetGear| {
        gear.get(&entry.gear_id)
            .ok_or_else(|| invalid(format!("No gear {} (removed?)", entry.gear_id)))
    };
    let mut seen = HashSet::new();
    let instrument = match spec.instrument {
        None => None,
        Some(entry) => {
            let item = find(&entry)?;
            if !item.kind.fills_instrument() {
                return Err(invalid(format!(
                    "\"{}\" can't be the instrument",
                    item.name
                )));
            }
            checked_values(&entry, item)?;
            seen.insert(entry.gear_id);
            Some(PresetGear {
                enabled: true,
                ..entry
            })
        }
    };
    if spec.chain.len() > MAX_CHAIN {
        return Err(invalid(format!("At most {MAX_CHAIN} items in the chain")));
    }
    for entry in &spec.chain {
        let item = find(entry)?;
        if !item.kind.fills_chain() {
            return Err(invalid(format!(
                "\"{}\" can't be in the effect chain",
                item.name
            )));
        }
        if !seen.insert(entry.gear_id) {
            return Err(invalid(format!("\"{}\" is in the preset twice", item.name)));
        }
        checked_values(entry, item)?;
    }
    let notes = spec.notes.trim().to_owned();
    if notes.chars().count() > MAX_NOTES_CHARS {
        return Err(invalid(format!(
            "The notes are longer than {MAX_NOTES_CHARS} characters"
        )));
    }
    Ok(PresetSpec {
        instrument,
        chain: spec.chain,
        notes,
    })
}

fn view(row: PresetRow) -> Option<PresetView> {
    match serde_json::from_str::<PresetSpec>(&row.spec) {
        Ok(spec) => Some(PresetView {
            id: row.id,
            name: row.name,
            spec,
            added_at: row.added_at,
        }),
        Err(err) => {
            tracing::warn!(
                id = row.id,
                "preset with an unreadable spec left out: {err}"
            );
            None
        }
    }
}

/// The presets using gear item `gear_id`.
pub(crate) fn uses_of(conn: &Connection, gear_id: i64) -> Result<Vec<PresetUse>, ServiceError> {
    let mut uses = Vec::new();
    for preset in presets::list(conn)?.into_iter().filter_map(view) {
        let spec = &preset.spec;
        if spec
            .instrument
            .as_ref()
            .is_some_and(|entry| entry.gear_id == gear_id)
        {
            uses.push(PresetUse {
                name: preset.name,
                as_instrument: true,
            });
        } else if spec.chain.iter().any(|entry| entry.gear_id == gear_id) {
            uses.push(PresetUse {
                name: preset.name,
                as_instrument: false,
            });
        }
    }
    Ok(uses)
}

/// Every readable preset, by name.
pub(crate) fn all_presets(conn: &Connection) -> Result<Vec<PresetView>, ServiceError> {
    let mut items: Vec<PresetView> = presets::list(conn)?.into_iter().filter_map(view).collect();
    items.sort_by_cached_key(|item| (fold(&item.name), item.id));
    Ok(items)
}

fn gear_by_id(conn: &Connection) -> Result<HashMap<i64, GearView>, ServiceError> {
    Ok(all_gear(conn)?
        .into_iter()
        .map(|item| (item.id, item))
        .collect())
}

fn to_json(spec: &PresetSpec) -> Result<String, ServiceError> {
    serde_json::to_string(spec).map_err(|err| ServiceError::Internal(err.to_string()))
}

fn duplicate_name(name: &str) -> ServiceError {
    ServiceError::Conflict(format!("There is already a preset named \"{name}\""))
}

fn stored(conn: &Connection, id: i64) -> Result<PresetView, ServiceError> {
    presets::get(conn, id)?
        .and_then(view)
        .ok_or_else(|| ServiceError::Internal("preset not stored".to_owned()))
}

pub struct PresetService {
    userdata: Option<Arc<UserLibrary>>,
}

impl PresetService {
    pub fn new(userdata: Option<Arc<UserLibrary>>) -> Self {
        Self { userdata }
    }

    fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))
    }

    /// Every preset, by name.
    pub async fn list(&self) -> Result<Vec<PresetView>, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || all_presets(&userdata.connect()?)).await
    }

    pub async fn add(&self, new: NewPreset) -> Result<PresetView, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let (name, name_key) = checked_name(&new.name)?;
            let conn = userdata.connect()?;
            let spec = checked_spec(new.spec, &gear_by_id(&conn)?)?;
            if presets::name_taken(&conn, &name_key, None)? {
                return Err(duplicate_name(&name));
            }
            let spec_json = to_json(&spec)?;
            let fields = PresetFields {
                name: &name,
                name_key: &name_key,
                spec: &spec_json,
            };
            let id = presets::insert(&conn, fields, unix_millis())?;
            stored(&conn, id)
        })
        .await
    }

    pub async fn update(&self, id: i64, new: NewPreset) -> Result<PresetView, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let (name, name_key) = checked_name(&new.name)?;
            let conn = userdata.connect()?;
            if presets::get(&conn, id)?.is_none() {
                return Err(ServiceError::NotFound("No such preset".to_owned()));
            }
            let spec = checked_spec(new.spec, &gear_by_id(&conn)?)?;
            if presets::name_taken(&conn, &name_key, Some(id))? {
                return Err(duplicate_name(&name));
            }
            let spec_json = to_json(&spec)?;
            let fields = PresetFields {
                name: &name,
                name_key: &name_key,
                spec: &spec_json,
            };
            presets::update(&conn, id, fields)?;
            stored(&conn, id)
        })
        .await
    }

    /// Forget preset `id`; whether it was there. Refused while a track
    /// setup uses it.
    pub async fn remove(&self, id: i64) -> Result<bool, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let conn = userdata.connect()?;
            let uses = setups::uses_of_preset(&conn, id)?;
            if !uses.is_empty() {
                return Err(ServiceError::Conflict(format!(
                    "Used by track setups: {}",
                    uses.join(", ")
                )));
            }
            Ok(presets::remove(&conn, id)?)
        })
        .await
    }

    /// A copy of preset `id` named `name` (the client's "X (copy)"), with
    /// " 2", " 3"… when taken.
    pub async fn duplicate(&self, id: i64, name: String) -> Result<PresetView, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let (wanted, _) = checked_name(&name)?;
            let conn = userdata.connect()?;
            let original = presets::get(&conn, id)?
                .and_then(view)
                .ok_or_else(|| ServiceError::NotFound("No such preset".to_owned()))?;
            let name = free_name(&wanted, |candidate| {
                Ok(presets::name_taken(&conn, &fold(candidate), None)?)
            })?;
            let spec_json = to_json(&original.spec)?;
            let name_key = fold(&name);
            let fields = PresetFields {
                name: &name,
                name_key: &name_key,
                spec: &spec_json,
            };
            let copy = presets::insert(&conn, fields, unix_millis())?;
            stored(&conn, copy)
        })
        .await
    }
}

/// `name` with " 2", " 3"… until `taken` says no, within the name length.
fn free_name(
    name: &str,
    mut taken: impl FnMut(&str) -> Result<bool, ServiceError>,
) -> Result<String, ServiceError> {
    if !taken(name)? {
        return Ok(name.to_owned());
    }
    for number in 2..=MAX_COPY_SUFFIX {
        let suffix = format!(" {number}");
        let room = MAX_NAME_CHARS - suffix.chars().count();
        let base: String = name.chars().take(room).collect();
        let candidate = format!("{}{suffix}", base.trim_end());
        if !taken(&candidate)? {
            return Ok(candidate);
        }
    }
    Err(ServiceError::Conflict(format!(
        "No free name for a copy of \"{name}\""
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::gear::{GearService, NewGear};
    use serde_json::json;

    struct Setup {
        _dir: tempfile::TempDir,
        gear: GearService,
        presets: PresetService,
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().expect("temp dir");
        let library = Arc::new(UserLibrary::open(&dir.path().join("library.db")).expect("library"));
        Setup {
            _dir: dir,
            gear: GearService::new(Some(Arc::clone(&library))),
            presets: PresetService::new(Some(library)),
        }
    }

    async fn add_gear(setup: &Setup, value: serde_json::Value) -> GearView {
        let new: NewGear = serde_json::from_value(value).expect("gear");
        setup.gear.add(new).await.expect("added")
    }

    fn preset(value: serde_json::Value) -> NewPreset {
        serde_json::from_value(value).expect("preset")
    }

    /// A guitar (Pickup selector id 1, Volume dial id 2), a drive pedal
    /// (Drive id 1, Boost switch id 2) and an amp.
    async fn rig(setup: &Setup) -> (GearView, GearView, GearView) {
        let guitar = add_gear(setup, json!({
            "kind": "electric_guitar", "name": "PRS",
            "spec": { "controls": [
                { "type": "selector", "name": "Pickup", "options": ["Neck", "Bridge"] },
                { "type": "dial", "name": "Volume", "min": 0, "max": 10, "step": 1, "default": 10 }
            ] }
        }))
        .await;
        let drive = add_gear(
            setup,
            json!({
                "kind": "effect", "name": "DS-1",
                "spec": { "controls": [
                    { "type": "dial", "name": "Drive", "min": 0, "max": 10, "step": 0.5 },
                    { "type": "switch", "name": "Boost" }
                ] }
            }),
        )
        .await;
        let amp = add_gear(setup, json!({ "kind": "amp", "name": "Combo" })).await;
        (guitar, drive, amp)
    }

    #[tokio::test]
    async fn add_list_update_duplicate_remove() -> Result<(), ServiceError> {
        let setup = setup();
        let (guitar, drive, amp) = rig(&setup).await;
        let crunch = setup
            .presets
            .add(preset(json!({
                "name": " Crunch ",
                "spec": {
                    "instrument": { "gear_id": guitar.id, "enabled": false, "values": { "1": "Bridge" } },
                    "chain": [
                        { "gear_id": drive.id, "values": { "1": 7.5, "2": true } },
                        { "gear_id": amp.id, "enabled": false }
                    ]
                }
            })))
            .await?;
        assert_eq!(crunch.name, "Crunch");
        let instrument = crunch.spec.instrument.clone().expect("instrument");
        // The instrument is always on; only set values are kept.
        assert!(instrument.enabled);
        assert_eq!(instrument.values.len(), 1);
        assert_eq!(
            crunch.spec.chain[0].values.get(&1),
            Some(&ControlValue::Dial(7.5))
        );
        assert!(!crunch.spec.chain[1].enabled);

        // An effects-only preset is fine.
        let lead = setup
            .presets
            .add(preset(
                json!({ "name": "lead", "spec": { "chain": [{ "gear_id": drive.id }] } }),
            ))
            .await?;
        let names: Vec<String> = setup
            .presets
            .list()
            .await?
            .into_iter()
            .map(|item| item.name)
            .collect();
        assert_eq!(names, ["Crunch", "lead"]);

        let clash = setup.presets.add(preset(json!({ "name": "CRUNCH" }))).await;
        assert!(matches!(clash, Err(ServiceError::Conflict(_))));

        let renamed = setup
            .presets
            .update(
                lead.id,
                preset(json!({ "name": "Lead", "spec": { "notes": " solo " } })),
            )
            .await?;
        assert_eq!(
            (
                renamed.name.as_str(),
                renamed.spec.notes.as_str(),
                renamed.spec.chain.len()
            ),
            ("Lead", "solo", 0)
        );
        assert!(matches!(
            setup
                .presets
                .update(999, preset(json!({ "name": "X" })))
                .await,
            Err(ServiceError::NotFound(_))
        ));

        let copy = setup
            .presets
            .duplicate(crunch.id, "Crunch (copy)".to_owned())
            .await?;
        let again = setup
            .presets
            .duplicate(crunch.id, "Crunch (copy)".to_owned())
            .await?;
        assert_eq!(again.name, "Crunch (copy) 2");
        assert_eq!(copy.spec, crunch.spec);

        assert!(setup.presets.remove(copy.id).await?);
        assert!(!setup.presets.remove(copy.id).await?);
        Ok(())
    }

    #[tokio::test]
    async fn presets_are_checked_against_the_gear() {
        let setup = setup();
        let (guitar, drive, amp) = rig(&setup).await;
        let bad = [
            json!({ "instrument": { "gear_id": 999 } }),
            json!({ "instrument": { "gear_id": drive.id } }),
            json!({ "chain": [{ "gear_id": guitar.id }] }),
            json!({ "chain": [{ "gear_id": amp.id }, { "gear_id": amp.id }] }),
            json!({ "chain": [{ "gear_id": drive.id, "values": { "9": 1 } }] }),
            json!({ "chain": [{ "gear_id": drive.id, "values": { "1": 11 } }] }),
            json!({ "chain": [{ "gear_id": drive.id, "values": { "1": 7.3 } }] }),
            json!({ "chain": [{ "gear_id": drive.id, "values": { "2": 1 } }] }),
            json!({ "instrument": { "gear_id": guitar.id, "values": { "1": "Middle" } } }),
            json!({ "notes": "n".repeat(MAX_NOTES_CHARS + 1) }),
        ];
        for spec in bad {
            let result = setup
                .presets
                .add(preset(json!({ "name": "Bad", "spec": spec.clone() })))
                .await;
            assert!(
                matches!(result, Err(ServiceError::Invalid { .. })),
                "{spec}: {result:?}"
            );
        }
        let too_long: Vec<serde_json::Value> = (0..=MAX_CHAIN)
            .map(|_| json!({ "gear_id": amp.id }))
            .collect();
        assert!(
            setup
                .presets
                .add(preset(
                    json!({ "name": "Long", "spec": { "chain": too_long } })
                ))
                .await
                .is_err()
        );
        assert!(
            serde_json::from_value::<NewPreset>(json!({ "name": "X", "spec": { "colour": 1 } }))
                .is_err()
        );
    }

    #[tokio::test]
    async fn gear_in_use_is_kept_and_keeps_its_role() -> Result<(), ServiceError> {
        let setup = setup();
        let (guitar, drive, _) = rig(&setup).await;
        setup
            .presets
            .add(preset(json!({
                "name": "Crunch",
                "spec": { "instrument": { "gear_id": guitar.id }, "chain": [{ "gear_id": drive.id }] }
            })))
            .await?;
        let conn = setup.presets.userdata()?.connect()?;
        assert_eq!(
            uses_of(&conn, guitar.id)?,
            [PresetUse {
                name: "Crunch".to_owned(),
                as_instrument: true
            }]
        );
        assert!(matches!(
            setup.gear.remove(drive.id).await,
            Err(ServiceError::Conflict(_))
        ));
        // An effect may become an amp (still in a chain), not a guitar.
        let as_amp: NewGear =
            serde_json::from_value(json!({ "kind": "amp", "name": "DS-1" })).expect("gear");
        setup.gear.update(drive.id, as_amp).await?;
        let as_guitar: NewGear =
            serde_json::from_value(json!({ "kind": "electric_guitar", "name": "DS-1" }))
                .expect("gear");
        assert!(matches!(
            setup.gear.update(drive.id, as_guitar).await,
            Err(ServiceError::Conflict(_))
        ));

        // Renaming a control keeps its id, so the preset's values still point at it.
        let renamed: NewGear = serde_json::from_value(json!({
            "kind": "electric_guitar", "name": "PRS",
            "spec": { "controls": [
                { "type": "selector", "id": 1, "name": "Pickup selector", "options": ["Neck", "Bridge"] },
                { "type": "dial", "id": 2, "name": "Vol", "min": 0, "max": 10, "step": 1 }
            ] }
        }))
        .expect("gear");
        let kept = setup.gear.update(guitar.id, renamed).await?;
        let kept_ids: Vec<u32> = kept
            .spec
            .controls
            .iter()
            .map(|control| control.id())
            .collect();
        assert_eq!(kept_ids, [1, 2]);

        // Once out of every preset, it can go.
        let crunch = setup.presets.list().await?.remove(0);
        setup.presets.remove(crunch.id).await?;
        assert!(setup.gear.remove(drive.id).await?);
        Ok(())
    }

    #[tokio::test]
    async fn without_a_database_presets_are_unavailable() {
        let service = PresetService::new(None);
        assert!(matches!(
            service.list().await,
            Err(ServiceError::Unavailable(_))
        ));
    }
}
