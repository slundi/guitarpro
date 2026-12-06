//! The gear the user owns (Part 12.1): instruments, effects, amps, each
//! with its kind's fields (strings and frets, a key range) and its
//! **controls** — dials, switches and selectors, a guitar's pickup selector
//! as much as a pedal's Drive knob. Names are unique per kind (folded:
//! case and accents ignored).

use std::collections::HashSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{blocking, presets};
use crate::service::error::ServiceError;
use crate::store::index::search::fold;
use crate::store::userdata::gear::{self, GearFields, GearRow};
use crate::store::userdata::{UserLibrary, unix_millis};

const UNAVAILABLE: &str = "Gear is unavailable (the user database couldn't be opened)";
const INVALID: &str = "Invalid gear";

pub const MAX_NAME_CHARS: usize = 120;
pub const MAX_NOTES_CHARS: usize = 2000;
pub const MAX_CONTROLS: usize = 64;
pub const MAX_CONTROL_NAME_CHARS: usize = 60;
pub const MAX_UNIT_CHARS: usize = 16;
pub const MAX_OPTIONS: usize = 64;
pub const MAX_STRINGS: u8 = 18;
pub const MAX_FRETS: u8 = 36;
/// A dial has at most this many steps from its min to its max.
pub const MAX_DIAL_STEPS: f64 = 10_000.0;
/// How many " 2", " 3"… a duplicate's name may try.
const MAX_COPY_SUFFIX: u32 = 1000;

/// What an item is; it decides the item's fields.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum GearKind {
    ElectricGuitar,
    AcousticGuitar,
    ClassicalGuitar,
    Bass,
    /// Violin, viola, cello…
    BowedStrings,
    Keyboard,
    Synth,
    Effect,
    Amp,
    MultiEffects,
    Other,
}

impl GearKind {
    /// In the order lists show them.
    pub const ALL: [Self; 11] = [
        Self::ElectricGuitar,
        Self::AcousticGuitar,
        Self::ClassicalGuitar,
        Self::Bass,
        Self::BowedStrings,
        Self::Keyboard,
        Self::Synth,
        Self::Effect,
        Self::Amp,
        Self::MultiEffects,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ElectricGuitar => "electric_guitar",
            Self::AcousticGuitar => "acoustic_guitar",
            Self::ClassicalGuitar => "classical_guitar",
            Self::Bass => "bass",
            Self::BowedStrings => "bowed_strings",
            Self::Keyboard => "keyboard",
            Self::Synth => "synth",
            Self::Effect => "effect",
            Self::Amp => "amp",
            Self::MultiEffects => "multi_effects",
            Self::Other => "other",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    fn order(self) -> usize {
        Self::ALL
            .iter()
            .position(|kind| *kind == self)
            .unwrap_or(Self::ALL.len())
    }

    pub fn has_strings(self) -> bool {
        matches!(
            self,
            Self::ElectricGuitar
                | Self::AcousticGuitar
                | Self::ClassicalGuitar
                | Self::Bass
                | Self::BowedStrings
        )
    }

    pub fn has_frets(self) -> bool {
        self.has_strings() && self != Self::BowedStrings
    }

    pub fn has_keys(self) -> bool {
        matches!(self, Self::Keyboard | Self::Synth)
    }

    /// Can be a preset's instrument.
    pub fn fills_instrument(self) -> bool {
        !matches!(self, Self::Effect | Self::Amp | Self::MultiEffects)
    }

    /// Can be in a preset's effect chain.
    pub fn fills_chain(self) -> bool {
        matches!(
            self,
            Self::Effect | Self::Amp | Self::MultiEffects | Self::Other
        )
    }
}

/// A control's value in a preset: a dial's number, a switch's state, a
/// selector's position.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum ControlValue {
    Switch(bool),
    Dial(f64),
    Selector(String),
}

/// One control of an item. `id` is the server's, kept across edits (a
/// preset's values point at it); 0 for a control not saved yet.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Control {
    /// A knob or a slider: `min` to `max` by `step`, in `unit` ("dB", "h"
    /// for a clock position, nothing for 0–10).
    Dial {
        #[serde(default)]
        id: u32,
        name: String,
        min: f64,
        max: f64,
        step: f64,
        #[serde(default)]
        unit: String,
        /// `min` when not given.
        #[serde(default)]
        default: Option<f64>,
    },
    /// On or off (coil split, a pedal's footswitch, a boost).
    Switch {
        #[serde(default)]
        id: u32,
        name: String,
        #[serde(default)]
        default: bool,
    },
    /// One of named positions (a pickup selector, a channel, a mode).
    Selector {
        #[serde(default)]
        id: u32,
        name: String,
        options: Vec<String>,
        /// The first option when not given.
        #[serde(default)]
        default: Option<String>,
    },
}

/// How far from a dial's step a value may be (float noise).
const STEP_TOLERANCE: f64 = 1e-6;

impl Control {
    pub fn name(&self) -> &str {
        match self {
            Self::Dial { name, .. } | Self::Switch { name, .. } | Self::Selector { name, .. } => {
                name
            }
        }
    }

    pub fn id(&self) -> u32 {
        match self {
            Self::Dial { id, .. } | Self::Switch { id, .. } | Self::Selector { id, .. } => *id,
        }
    }

    pub(crate) fn set_id(&mut self, new: u32) {
        match self {
            Self::Dial { id, .. } | Self::Switch { id, .. } | Self::Selector { id, .. } => {
                *id = new;
            }
        }
    }

    /// Whether `value` is one this control can take: a dial's number in
    /// range and on a step, a switch's state, one of a selector's positions.
    pub fn accepts(&self, value: &ControlValue) -> bool {
        match (self, value) {
            (Self::Dial { min, max, step, .. }, ControlValue::Dial(number)) => {
                let steps = (number - min) / step;
                number.is_finite()
                    && *number >= *min
                    && *number <= *max
                    && (steps - steps.round()).abs() < STEP_TOLERANCE
            }
            (Self::Switch { .. }, ControlValue::Switch(_)) => true,
            (Self::Selector { options, .. }, ControlValue::Selector(position)) => {
                options.contains(position)
            }
            _ => false,
        }
    }
}

/// An item's fields; those its kind hasn't are dropped.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct GearSpec {
    /// Stringed instruments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strings: Option<u8>,
    /// Fretted instruments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frets: Option<u8>,
    /// Keyboards and synths: the lowest and highest keys, as MIDI note
    /// numbers (60 is middle C, C4); both or neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lowest: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest: Option<u8>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub controls: Vec<Control>,
    /// The id the next new control gets (ids are never reused, so a
    /// preset's value for a removed control can't land on a new one). The
    /// server's: what a client sends is ignored.
    #[serde(default)]
    pub next_control_id: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct GearView {
    pub id: i64,
    pub kind: GearKind,
    pub name: String,
    pub spec: GearSpec,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
}

/// An item to add, or what an item becomes.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct NewGear {
    pub kind: GearKind,
    pub name: String,
    #[serde(default)]
    pub spec: GearSpec,
}

fn invalid(detail: impl Into<String>) -> ServiceError {
    ServiceError::invalid(INVALID, detail)
}

/// The trimmed name and its folded key.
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

fn checked_control(control: Control) -> Result<Control, ServiceError> {
    let id = control.id();
    let name = control.name().trim().to_owned();
    if name.is_empty() {
        return Err(invalid("Every control needs a name"));
    }
    if name.chars().count() > MAX_CONTROL_NAME_CHARS {
        return Err(invalid(format!(
            "The control name \"{name}\" is longer than {MAX_CONTROL_NAME_CHARS} characters"
        )));
    }
    match control {
        Control::Dial {
            min,
            max,
            step,
            unit,
            default,
            ..
        } => {
            if !(min.is_finite() && max.is_finite() && step.is_finite()) || min >= max {
                return Err(invalid(format!(
                    "\"{name}\": the minimum must be below the maximum"
                )));
            }
            if step <= 0.0 || (max - min) / step > MAX_DIAL_STEPS {
                return Err(invalid(format!(
                    "\"{name}\": the step must be above 0, with at most {MAX_DIAL_STEPS} steps"
                )));
            }
            let unit = unit.trim().to_owned();
            if unit.chars().count() > MAX_UNIT_CHARS {
                return Err(invalid(format!(
                    "\"{name}\": the unit is longer than {MAX_UNIT_CHARS} characters"
                )));
            }
            let default = default.unwrap_or(min);
            if !default.is_finite() || default < min || default > max {
                return Err(invalid(format!(
                    "\"{name}\": the default value must be between the minimum and the maximum"
                )));
            }
            Ok(Control::Dial {
                id,
                name,
                min,
                max,
                step,
                unit,
                default: Some(default),
            })
        }
        Control::Switch { default, .. } => Ok(Control::Switch { id, name, default }),
        Control::Selector {
            options, default, ..
        } => {
            let options: Vec<String> = options
                .iter()
                .map(|option| option.trim().to_owned())
                .collect();
            if options.len() < 2 || options.len() > MAX_OPTIONS {
                return Err(invalid(format!(
                    "\"{name}\": a selector has 2 to {MAX_OPTIONS} positions"
                )));
            }
            let mut seen = HashSet::new();
            for option in &options {
                if option.is_empty() || option.chars().count() > MAX_CONTROL_NAME_CHARS {
                    return Err(invalid(format!(
                        "\"{name}\": every position needs a name of at most {MAX_CONTROL_NAME_CHARS} characters"
                    )));
                }
                if !seen.insert(fold(option)) {
                    return Err(invalid(format!(
                        "\"{name}\": two positions are named \"{option}\""
                    )));
                }
            }
            let default = match default.map(|text| text.trim().to_owned()) {
                None => options[0].clone(),
                Some(text) if options.contains(&text) => text,
                Some(text) => {
                    return Err(invalid(format!(
                        "\"{name}\": the default position \"{text}\" isn't one of its positions"
                    )));
                }
            };
            Ok(Control::Selector {
                id,
                name,
                options,
                default: Some(default),
            })
        }
    }
}

/// Give `controls` their ids: one `previous` (the stored version) had is
/// kept, any other (0, unknown, a repeat) gets a new one; the next free id.
fn assign_ids(controls: &mut [Control], previous: Option<&GearSpec>) -> u32 {
    let known: HashSet<u32> = previous
        .map(|spec| spec.controls.iter().map(Control::id).collect())
        .unwrap_or_default();
    let highest = known.iter().copied().max().unwrap_or(0);
    let mut next = previous
        .map_or(1, |spec| spec.next_control_id)
        .max(highest + 1)
        .max(1);
    let mut used = HashSet::new();
    for control in controls {
        let id = control.id();
        if id != 0 && known.contains(&id) && used.insert(id) {
            continue;
        }
        control.set_id(next);
        used.insert(next);
        next += 1;
    }
    next
}

/// `spec` with ids for its controls when some have none (gear saved before
/// ids existed); `None` when they all have one.
fn with_ids(spec: &GearSpec) -> Option<GearSpec> {
    let mut seen = HashSet::new();
    let complete = spec.controls.iter().all(|control| {
        let id = control.id();
        id != 0 && id < spec.next_control_id && seen.insert(id)
    });
    if complete {
        return None;
    }
    // Unique ids already there are kept (a preset may use them).
    let mut repaired = spec.clone();
    repaired.next_control_id = assign_ids(&mut repaired.controls, Some(spec));
    Some(repaired)
}

/// `spec` as stored for `kind`: fields the kind hasn't dropped, the rest
/// checked, controls trimmed, their defaults filled in and their ids given
/// (`previous`: the stored version, whose ids are kept).
pub fn checked_spec(
    kind: GearKind,
    spec: GearSpec,
    previous: Option<&GearSpec>,
) -> Result<GearSpec, ServiceError> {
    let strings = if kind.has_strings() {
        spec.strings
    } else {
        None
    };
    if let Some(count) = strings
        && !(1..=MAX_STRINGS).contains(&count)
    {
        return Err(invalid(format!("Strings: 1 to {MAX_STRINGS}")));
    }
    let frets = if kind.has_frets() { spec.frets } else { None };
    if let Some(count) = frets
        && count > MAX_FRETS
    {
        return Err(invalid(format!("Frets: 0 to {MAX_FRETS}")));
    }
    let (lowest, highest) = if kind.has_keys() {
        (spec.lowest, spec.highest)
    } else {
        (None, None)
    };
    match (lowest, highest) {
        (None, None) => {}
        (Some(low), Some(high)) if low < high && high <= 127 => {}
        _ => {
            return Err(invalid(
                "The key range needs a lowest key below the highest (MIDI 0–127)",
            ));
        }
    }
    let notes = spec.notes.trim().to_owned();
    if notes.chars().count() > MAX_NOTES_CHARS {
        return Err(invalid(format!(
            "The notes are longer than {MAX_NOTES_CHARS} characters"
        )));
    }
    if spec.controls.len() > MAX_CONTROLS {
        return Err(invalid(format!("At most {MAX_CONTROLS} controls")));
    }
    let mut names = HashSet::new();
    let mut controls = Vec::with_capacity(spec.controls.len());
    for control in spec.controls {
        let control = checked_control(control)?;
        if !names.insert(fold(control.name())) {
            return Err(invalid(format!(
                "Two controls are named \"{}\"",
                control.name()
            )));
        }
        controls.push(control);
    }
    let next_control_id = assign_ids(&mut controls, previous);
    Ok(GearSpec {
        strings,
        frets,
        lowest,
        highest,
        notes,
        controls,
        next_control_id,
    })
}

/// `name` with " 2", " 3"… until `taken` says no, kept within the name
/// length.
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

fn view(row: GearRow) -> Option<GearView> {
    let Some(kind) = GearKind::parse(&row.kind) else {
        tracing::warn!(id = row.id, kind = %row.kind, "gear of an unknown kind left out");
        return None;
    };
    match serde_json::from_str::<GearSpec>(&row.spec) {
        Ok(spec) => Some(GearView {
            id: row.id,
            kind,
            name: row.name,
            spec,
            added_at: row.added_at,
        }),
        Err(err) => {
            tracing::warn!(id = row.id, "gear with an unreadable spec left out: {err}");
            None
        }
    }
}

/// The item of `row`, its control ids given (and stored) if it had none.
fn repaired(conn: &rusqlite::Connection, row: GearRow) -> Result<Option<GearView>, ServiceError> {
    let Some(mut item) = view(row) else {
        return Ok(None);
    };
    if let Some(spec) = with_ids(&item.spec) {
        let spec_json =
            serde_json::to_string(&spec).map_err(|err| ServiceError::Internal(err.to_string()))?;
        let name_key = fold(&item.name);
        let fields = GearFields {
            kind: item.kind.as_str(),
            name: &item.name,
            name_key: &name_key,
            spec: &spec_json,
        };
        gear::update(conn, item.id, fields)?;
        item.spec = spec;
    }
    Ok(Some(item))
}

/// Every readable item (control ids repaired), by kind then name.
pub(crate) fn all_gear(conn: &rusqlite::Connection) -> Result<Vec<GearView>, ServiceError> {
    let mut items = Vec::new();
    for row in gear::list(conn)? {
        if let Some(item) = repaired(conn, row)? {
            items.push(item);
        }
    }
    items.sort_by_cached_key(|item| (item.kind.order(), fold(&item.name), item.id));
    Ok(items)
}

/// Item `id` (control ids repaired), if readable.
pub(crate) fn one_gear(
    conn: &rusqlite::Connection,
    id: i64,
) -> Result<Option<GearView>, ServiceError> {
    match gear::get(conn, id)? {
        Some(row) => repaired(conn, row),
        None => Ok(None),
    }
}

fn used_by(names: &[String]) -> String {
    names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

fn duplicate_name(kind: GearKind, name: &str) -> ServiceError {
    ServiceError::Conflict(format!(
        "There is already a {} named \"{name}\"",
        kind.as_str().replace('_', " ")
    ))
}

pub struct GearService {
    userdata: Option<Arc<UserLibrary>>,
}

impl GearService {
    pub fn new(userdata: Option<Arc<UserLibrary>>) -> Self {
        Self { userdata }
    }

    fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))
    }

    /// Every item, by kind then name.
    pub async fn list(&self) -> Result<Vec<GearView>, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || all_gear(&userdata.connect()?)).await
    }

    pub async fn add(&self, new: NewGear) -> Result<GearView, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let (name, name_key) = checked_name(&new.name)?;
            let spec = checked_spec(new.kind, new.spec, None)?;
            let spec_json = serde_json::to_string(&spec)
                .map_err(|err| ServiceError::Internal(err.to_string()))?;
            let conn = userdata.connect()?;
            if gear::name_taken(&conn, new.kind.as_str(), &name_key, None)? {
                return Err(duplicate_name(new.kind, &name));
            }
            let fields = GearFields {
                kind: new.kind.as_str(),
                name: &name,
                name_key: &name_key,
                spec: &spec_json,
            };
            let id = gear::insert(&conn, fields, unix_millis())?;
            stored(&conn, id)
        })
        .await
    }

    /// Replace item `id` (its kind may change: fields it hasn't are
    /// dropped — but not to a kind a preset using it can't take).
    pub async fn update(&self, id: i64, new: NewGear) -> Result<GearView, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let (name, name_key) = checked_name(&new.name)?;
            let conn = userdata.connect()?;
            let stored_item = one_gear(&conn, id)?
                .ok_or_else(|| ServiceError::NotFound("No such gear".to_owned()))?;
            let spec = checked_spec(new.kind, new.spec, Some(&stored_item.spec))?;
            let spec_json = serde_json::to_string(&spec)
                .map_err(|err| ServiceError::Internal(err.to_string()))?;
            let blocked: Vec<String> = presets::uses_of(&conn, id)?
                .into_iter()
                .filter(|used| {
                    if used.as_instrument {
                        !new.kind.fills_instrument()
                    } else {
                        !new.kind.fills_chain()
                    }
                })
                .map(|used| used.name)
                .collect();
            if !blocked.is_empty() {
                return Err(ServiceError::Conflict(format!(
                    "Used by presets that need another kind: {}",
                    used_by(&blocked)
                )));
            }
            if gear::name_taken(&conn, new.kind.as_str(), &name_key, Some(id))? {
                return Err(duplicate_name(new.kind, &name));
            }
            let fields = GearFields {
                kind: new.kind.as_str(),
                name: &name,
                name_key: &name_key,
                spec: &spec_json,
            };
            gear::update(&conn, id, fields)?;
            stored(&conn, id)
        })
        .await
    }

    /// Forget item `id`; whether it was there. Refused while a preset uses
    /// it.
    pub async fn remove(&self, id: i64) -> Result<bool, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let conn = userdata.connect()?;
            let users: Vec<String> = presets::uses_of(&conn, id)?
                .into_iter()
                .map(|used| used.name)
                .collect();
            if !users.is_empty() {
                return Err(ServiceError::Conflict(format!(
                    "Used by presets: {}",
                    used_by(&users)
                )));
            }
            Ok(gear::remove(&conn, id)?)
        })
        .await
    }

    /// A copy of item `id` named `name` (the client's "X (copy)", in its
    /// language), with " 2", " 3"… when that name is taken.
    pub async fn duplicate(&self, id: i64, name: String) -> Result<GearView, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let (wanted, _) = checked_name(&name)?;
            let conn = userdata.connect()?;
            let original = one_gear(&conn, id)?
                .ok_or_else(|| ServiceError::NotFound("No such gear".to_owned()))?;
            let kind = original.kind.as_str();
            let name = free_name(&wanted, |candidate| {
                Ok(gear::name_taken(&conn, kind, &fold(candidate), None)?)
            })?;
            let spec_json = serde_json::to_string(&original.spec)
                .map_err(|err| ServiceError::Internal(err.to_string()))?;
            let name_key = fold(&name);
            let fields = GearFields {
                kind,
                name: &name,
                name_key: &name_key,
                spec: &spec_json,
            };
            let copy = gear::insert(&conn, fields, unix_millis())?;
            stored(&conn, copy)
        })
        .await
    }
}

fn stored(conn: &rusqlite::Connection, id: i64) -> Result<GearView, ServiceError> {
    gear::get(conn, id)?
        .and_then(view)
        .ok_or_else(|| ServiceError::Internal("gear not stored".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> (tempfile::TempDir, GearService) {
        let dir = tempfile::tempdir().expect("temp dir");
        let library = UserLibrary::open(&dir.path().join("library.db")).expect("library");
        (dir, GearService::new(Some(Arc::new(library))))
    }

    fn new_gear(json: serde_json::Value) -> NewGear {
        serde_json::from_value(json).expect("new gear")
    }

    fn dial(name: &str, min: f64, max: f64, step: f64) -> Control {
        Control::Dial {
            id: 0,
            name: name.to_owned(),
            min,
            max,
            step,
            unit: String::new(),
            default: None,
        }
    }

    fn selector(name: &str, options: &[&str], default: Option<&str>) -> Control {
        Control::Selector {
            id: 0,
            name: name.to_owned(),
            options: options.iter().map(|option| (*option).to_owned()).collect(),
            default: default.map(str::to_owned),
        }
    }

    fn numbered(mut control: Control, id: u32) -> Control {
        control.set_id(id);
        control
    }

    fn ids(spec: &GearSpec) -> Vec<u32> {
        spec.controls.iter().map(Control::id).collect()
    }

    fn with_controls(controls: Vec<Control>) -> GearSpec {
        GearSpec {
            controls,
            ..GearSpec::default()
        }
    }

    #[test]
    fn kinds_round_trip_and_know_their_fields() {
        for kind in GearKind::ALL {
            assert_eq!(GearKind::parse(kind.as_str()), Some(kind));
            let json = serde_json::to_string(&kind).expect("json");
            assert_eq!(json, format!("\"{}\"", kind.as_str()));
        }
        assert_eq!(GearKind::parse("theremin"), None);
        assert!(GearKind::ElectricGuitar.has_frets());
        assert!(GearKind::BowedStrings.has_strings() && !GearKind::BowedStrings.has_frets());
        assert!(GearKind::Synth.has_keys() && !GearKind::Synth.has_strings());
        assert!(!GearKind::Effect.has_strings() && !GearKind::Effect.has_keys());
    }

    #[test]
    fn fields_the_kind_has_not_are_dropped() -> Result<(), ServiceError> {
        let spec = GearSpec {
            strings: Some(4),
            frets: Some(20),
            lowest: Some(21),
            highest: Some(108),
            ..GearSpec::default()
        };
        let effect = checked_spec(GearKind::Effect, spec.clone(), None)?;
        assert_eq!(
            effect,
            GearSpec {
                next_control_id: 1,
                ..GearSpec::default()
            }
        );
        let violin = checked_spec(GearKind::BowedStrings, spec.clone(), None)?;
        assert_eq!(
            (violin.strings, violin.frets, violin.lowest),
            (Some(4), None, None)
        );
        let piano = checked_spec(GearKind::Keyboard, spec, None)?;
        assert_eq!(
            (piano.strings, piano.lowest, piano.highest),
            (None, Some(21), Some(108))
        );
        Ok(())
    }

    #[test]
    fn kind_fields_are_checked() {
        let bad = [
            (
                GearKind::ElectricGuitar,
                GearSpec {
                    strings: Some(0),
                    ..GearSpec::default()
                },
            ),
            (
                GearKind::Bass,
                GearSpec {
                    strings: Some(19),
                    ..GearSpec::default()
                },
            ),
            (
                GearKind::ElectricGuitar,
                GearSpec {
                    frets: Some(37),
                    ..GearSpec::default()
                },
            ),
            (
                GearKind::Synth,
                GearSpec {
                    lowest: Some(60),
                    ..GearSpec::default()
                },
            ),
            (
                GearKind::Synth,
                GearSpec {
                    lowest: Some(72),
                    highest: Some(60),
                    ..GearSpec::default()
                },
            ),
            (
                GearKind::Keyboard,
                GearSpec {
                    lowest: Some(0),
                    highest: Some(128),
                    ..GearSpec::default()
                },
            ),
            (
                GearKind::Other,
                GearSpec {
                    notes: "n".repeat(MAX_NOTES_CHARS + 1),
                    ..GearSpec::default()
                },
            ),
        ];
        for (kind, spec) in bad {
            assert!(
                checked_spec(kind, spec.clone(), None).is_err(),
                "{kind:?} {spec:?}"
            );
        }
    }

    #[test]
    fn controls_get_trimmed_and_their_defaults() -> Result<(), ServiceError> {
        let spec = checked_spec(
            GearKind::ElectricGuitar,
            with_controls(vec![
                selector(" Pickup ", &[" 1 Neck", "3 Both ", "5 Bridge"], None),
                dial("Volume", 0.0, 10.0, 0.5),
                Control::Switch {
                    id: 0,
                    name: "Coil split".to_owned(),
                    default: true,
                },
            ]),
            None,
        )?;
        assert_eq!(
            spec.controls[0],
            numbered(
                selector("Pickup", &["1 Neck", "3 Both", "5 Bridge"], Some("1 Neck")),
                1
            )
        );
        assert_eq!(
            spec.controls[1],
            Control::Dial {
                id: 2,
                name: "Volume".to_owned(),
                min: 0.0,
                max: 10.0,
                step: 0.5,
                unit: String::new(),
                default: Some(0.0),
            }
        );
        assert!(matches!(
            spec.controls[2],
            Control::Switch { default: true, .. }
        ));
        Ok(())
    }

    #[test]
    fn bad_controls_are_refused() {
        let bad = vec![
            vec![dial(" ", 0.0, 10.0, 1.0)],
            vec![dial("Drive", 10.0, 0.0, 1.0)],
            vec![dial("Drive", 0.0, 10.0, 0.0)],
            vec![dial("Drive", 0.0, 100_000.0, 1.0)],
            vec![dial("Drive", 0.0, f64::INFINITY, 1.0)],
            vec![Control::Dial {
                id: 0,
                name: "Drive".to_owned(),
                min: 0.0,
                max: 10.0,
                step: 1.0,
                unit: String::new(),
                default: Some(11.0),
            }],
            vec![dial("Drive", 0.0, 10.0, 1.0), dial("DRIVE", 0.0, 10.0, 1.0)],
            vec![selector("Channel", &["Clean"], None)],
            vec![selector("Channel", &["Clean", "clean"], None)],
            vec![selector("Channel", &["Clean", ""], None)],
            vec![selector("Channel", &["Clean", "Lead"], Some("Crunch"))],
            (0..=MAX_CONTROLS)
                .map(|index| dial(&format!("K{index}"), 0.0, 1.0, 1.0))
                .collect(),
        ];
        for controls in bad {
            assert!(
                checked_spec(GearKind::Effect, with_controls(controls.clone()), None).is_err(),
                "{controls:?}"
            );
        }
    }

    #[test]
    fn control_ids_are_kept_and_never_reused() -> Result<(), ServiceError> {
        let first = checked_spec(
            GearKind::Effect,
            with_controls(vec![
                dial("Drive", 0.0, 10.0, 1.0),
                dial("Tone", 0.0, 10.0, 1.0),
                dial("Level", 0.0, 10.0, 1.0),
            ]),
            None,
        )?;
        assert_eq!((ids(&first), first.next_control_id), (vec![1, 2, 3], 4));

        // Tone removed, Level moved first and renamed, a new control, and a
        // client inventing ids (99, a repeat of 1): only stored ids are kept.
        let edited = with_controls(vec![
            numbered(dial("Volume", 0.0, 10.0, 1.0), 3),
            numbered(dial("Drive", 0.0, 10.0, 1.0), 1),
            dial("Mix", 0.0, 10.0, 1.0),
            numbered(dial("Boost", 0.0, 1.0, 1.0), 99),
            numbered(dial("Again", 0.0, 1.0, 1.0), 1),
        ]);
        let second = checked_spec(GearKind::Effect, edited, Some(&first))?;
        assert_eq!(ids(&second), vec![3, 1, 4, 5, 6]);
        assert_eq!(second.next_control_id, 7);

        // Removing the newest doesn't hand its id out again.
        let mut fewer = second.clone();
        fewer.controls.truncate(2);
        let third = checked_spec(GearKind::Effect, fewer, Some(&second))?;
        let mut more = third.clone();
        more.controls.push(dial("New", 0.0, 1.0, 1.0));
        let fourth = checked_spec(GearKind::Effect, more, Some(&third))?;
        assert_eq!(ids(&fourth), vec![3, 1, 7]);
        Ok(())
    }

    #[test]
    fn gear_without_ids_is_repaired_keeping_good_ones() {
        let old = with_controls(vec![
            dial("A", 0.0, 1.0, 1.0),
            numbered(dial("B", 0.0, 1.0, 1.0), 5),
            dial("C", 0.0, 1.0, 1.0),
        ]);
        let fixed = with_ids(&old).expect("repaired");
        assert_eq!((ids(&fixed), fixed.next_control_id), (vec![6, 5, 7], 8));
        assert_eq!(with_ids(&fixed), None);
    }

    #[test]
    fn values_fit_their_control() {
        let drive = dial("Drive", 0.0, 10.0, 0.5);
        assert!(drive.accepts(&ControlValue::Dial(7.5)));
        assert!(drive.accepts(&ControlValue::Dial(10.0)));
        assert!(!drive.accepts(&ControlValue::Dial(7.3)));
        assert!(!drive.accepts(&ControlValue::Dial(10.5)));
        assert!(!drive.accepts(&ControlValue::Switch(true)));
        let time = dial("Time", 20.0, 1000.0, 0.1);
        assert!(time.accepts(&ControlValue::Dial(400.3)));
        let switch = Control::Switch {
            id: 0,
            name: "On".to_owned(),
            default: false,
        };
        assert!(switch.accepts(&ControlValue::Switch(false)));
        assert!(!switch.accepts(&ControlValue::Dial(1.0)));
        let pickup = selector("Pickup", &["Neck", "Bridge"], None);
        assert!(pickup.accepts(&ControlValue::Selector("Bridge".to_owned())));
        assert!(!pickup.accepts(&ControlValue::Selector("Middle".to_owned())));
        // A JSON true is a switch's, a number a dial's, text a selector's.
        let parsed: Vec<ControlValue> =
            serde_json::from_str(r#"[true, 7, 7.5, "Neck"]"#).expect("values");
        assert_eq!(
            parsed,
            [
                ControlValue::Switch(true),
                ControlValue::Dial(7.0),
                ControlValue::Dial(7.5),
                ControlValue::Selector("Neck".to_owned())
            ]
        );
    }

    #[tokio::test]
    async fn gear_saved_without_ids_gets_them_on_read() -> Result<(), ServiceError> {
        let (_dir, service) = service();
        let conn = service.userdata()?.connect()?;
        let spec = r#"{"controls":[{"type":"switch","name":"A"},{"type":"switch","name":"B"}]}"#;
        let fields = GearFields {
            kind: "effect",
            name: "Old",
            name_key: "old",
            spec,
        };
        let id = gear::insert(&conn, fields, 1)?;
        let listed = service.list().await?.remove(0);
        assert_eq!(
            (ids(&listed.spec), listed.spec.next_control_id),
            (vec![1, 2], 3)
        );
        // Stored: the next read gives the same ids.
        let again = one_gear(&conn, id)?.expect("item");
        assert_eq!(again.spec, listed.spec);
        Ok(())
    }

    #[test]
    fn roles_by_kind() {
        assert!(
            GearKind::ElectricGuitar.fills_instrument() && !GearKind::ElectricGuitar.fills_chain()
        );
        assert!(GearKind::Effect.fills_chain() && !GearKind::Effect.fills_instrument());
        assert!(GearKind::Synth.fills_instrument());
        assert!(GearKind::Other.fills_instrument() && GearKind::Other.fills_chain());
    }

    #[test]
    fn a_spec_reads_from_the_api_json() {
        let new = new_gear(serde_json::json!({
            "kind": "effect",
            "name": "DS-1",
            "spec": { "controls": [
                { "type": "dial", "name": "Dist", "min": 0, "max": 10, "step": 1 },
                { "type": "switch", "name": "On" },
                { "type": "selector", "name": "Mode", "options": ["A", "B"] }
            ] }
        }));
        assert_eq!(new.kind, GearKind::Effect);
        assert_eq!(new.spec.controls.len(), 3);
        assert!(
            serde_json::from_value::<NewGear>(serde_json::json!({
                "kind": "effect", "name": "X", "spec": { "colour": "red" }
            }))
            .is_err()
        );
    }

    #[test]
    fn free_names_count_up() -> Result<(), ServiceError> {
        let taken = ["PRS (copy)", "PRS (copy) 2"];
        let name = free_name("PRS (copy)", |candidate| Ok(taken.contains(&candidate)))?;
        assert_eq!(name, "PRS (copy) 3");
        let long = "x".repeat(MAX_NAME_CHARS);
        let name = free_name(&long, |candidate| Ok(candidate == long))?;
        assert_eq!(name.chars().count(), MAX_NAME_CHARS);
        assert!(name.ends_with(" 2"));
        Ok(())
    }

    #[tokio::test]
    async fn add_list_update_duplicate_remove() -> Result<(), ServiceError> {
        let (_dir, service) = service();
        let pedal = service
            .add(new_gear(
                serde_json::json!({ "kind": "effect", "name": " Boss DS-1 " }),
            ))
            .await?;
        assert_eq!(pedal.name, "Boss DS-1");
        let guitar = service
            .add(new_gear(serde_json::json!({
                "kind": "electric_guitar", "name": "PRS", "spec": { "strings": 6, "frets": 24 }
            })))
            .await?;
        // By kind (guitars first), then name.
        let names: Vec<String> = service
            .list()
            .await?
            .into_iter()
            .map(|item| item.name)
            .collect();
        assert_eq!(names, ["PRS", "Boss DS-1"]);

        // Same name, other case and accents, same kind: refused.
        let clash = service
            .add(new_gear(
                serde_json::json!({ "kind": "effect", "name": "boss ds-1" }),
            ))
            .await;
        assert!(matches!(clash, Err(ServiceError::Conflict(_))));
        // Another kind may share it.
        service
            .add(new_gear(
                serde_json::json!({ "kind": "amp", "name": "Boss DS-1" }),
            ))
            .await?;

        // Becoming a bass keeps strings and frets; becoming an amp drops them.
        let bass = service
            .update(
                guitar.id,
                new_gear(serde_json::json!({
                    "kind": "bass", "name": "PRS bass", "spec": { "strings": 4, "frets": 21 }
                })),
            )
            .await?;
        assert_eq!(
            (bass.kind, bass.spec.strings, bass.added_at),
            (GearKind::Bass, Some(4), guitar.added_at)
        );
        let amp = service
            .update(
                guitar.id,
                new_gear(serde_json::json!({
                    "kind": "amp", "name": "PRS amp", "spec": { "strings": 4 }
                })),
            )
            .await?;
        assert_eq!(amp.spec.strings, None);
        assert!(matches!(
            service
                .update(
                    guitar.id,
                    new_gear(serde_json::json!({ "kind": "amp", "name": "boss DS-1" }))
                )
                .await,
            Err(ServiceError::Conflict(_))
        ));
        assert!(matches!(
            service
                .update(
                    999,
                    new_gear(serde_json::json!({ "kind": "amp", "name": "Z" }))
                )
                .await,
            Err(ServiceError::NotFound(_))
        ));

        let copy = service
            .duplicate(pedal.id, "Boss DS-1 (copy)".to_owned())
            .await?;
        let again = service
            .duplicate(pedal.id, "Boss DS-1 (copy)".to_owned())
            .await?;
        assert_eq!(
            (copy.name.as_str(), again.name.as_str()),
            ("Boss DS-1 (copy)", "Boss DS-1 (copy) 2")
        );
        assert_eq!(
            (copy.kind, copy.spec.clone()),
            (pedal.kind, pedal.spec.clone())
        );
        assert!(matches!(
            service.duplicate(999, "X".to_owned()).await,
            Err(ServiceError::NotFound(_))
        ));

        assert!(service.remove(copy.id).await?);
        assert!(!service.remove(copy.id).await?);
        assert_eq!(service.list().await?.len(), 4);
        Ok(())
    }

    #[tokio::test]
    async fn unreadable_rows_are_left_out() -> Result<(), ServiceError> {
        let (_dir, service) = service();
        let conn = service.userdata()?.connect()?;
        for (kind, name, spec) in [
            ("theremin", "a", "{}"),
            ("effect", "b", "not json"),
            ("effect", "c", "{}"),
        ] {
            let fields = GearFields {
                kind,
                name,
                name_key: name,
                spec,
            };
            gear::insert(&conn, fields, 1)?;
        }
        let names: Vec<String> = service
            .list()
            .await?
            .into_iter()
            .map(|item| item.name)
            .collect();
        assert_eq!(names, ["c"]);
        Ok(())
    }

    #[tokio::test]
    async fn without_a_database_gear_is_unavailable() {
        let service = GearService::new(None);
        assert!(matches!(
            service.list().await,
            Err(ServiceError::Unavailable(_))
        ));
    }
}
