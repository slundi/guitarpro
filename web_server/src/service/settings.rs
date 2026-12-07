//! The user's settings kept in the user database (see
//! [`crate::store::userdata::settings`]): only known keys and values get
//! in, an unset one is its default ("Auto" for the language).

use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};

use super::blocking;
use crate::service::error::ServiceError;
use crate::service::metadata::rename;
use crate::store::userdata::UserLibrary;
use crate::store::userdata::settings;

const UNAVAILABLE: &str =
    "Settings can't be kept on the server (its user database couldn't be opened)";

const LANGUAGE: &str = "language";
const RENAME_PATTERN: &str = "rename_pattern";

/// A language of the UI.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    Fr,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "en" => Some(Self::En),
            "fr" => Some(Self::Fr),
            _ => None,
        }
    }
}

/// The stored settings; `None` is the default.
#[derive(Serialize, Debug, Default, Clone, PartialEq, Eq)]
pub struct Settings {
    /// `None`: follow the system's languages.
    pub language: Option<Language>,
    /// How "Rename file" names a score (tokens `{artist}` `{title}`
    /// `{album}`); `None`: [`rename::DEFAULT_PATTERN`].
    pub rename_pattern: Option<String>,
}

/// The settings to change: a field left out is kept, one given as `null`
/// goes back to its default.
#[derive(Deserialize, Debug, Default, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SettingsUpdate {
    #[serde(default, deserialize_with = "present")]
    pub language: Option<Option<Language>>,
    #[serde(default, deserialize_with = "present")]
    pub rename_pattern: Option<Option<String>>,
}

/// A field that is there, `null` or not (serde's `default` covers the
/// field being left out).
fn present<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

pub struct SettingsService {
    userdata: Option<Arc<UserLibrary>>,
}

impl SettingsService {
    pub fn new(userdata: Option<Arc<UserLibrary>>) -> Self {
        Self { userdata }
    }

    fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))
    }

    /// The stored settings.
    pub async fn get(&self) -> Result<Settings, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || read(&userdata)).await
    }

    /// Apply `update`; the settings after it.
    pub async fn update(&self, update: SettingsUpdate) -> Result<Settings, ServiceError> {
        let userdata = self.userdata()?;
        let pattern = match update.rename_pattern {
            Some(Some(pattern)) => {
                Some(Some(rename::check_pattern(&pattern).map_err(|detail| {
                    ServiceError::invalid("Invalid rename pattern", detail)
                })?))
            }
            other => other,
        };
        blocking(move || {
            let conn = userdata.connect()?;
            if let Some(language) = update.language {
                settings::set(&conn, LANGUAGE, language.map(Language::as_str))?;
            }
            if let Some(pattern) = pattern {
                settings::set(&conn, RENAME_PATTERN, pattern.as_deref())?;
            }
            read(&userdata)
        })
        .await
    }

    /// The pattern "Rename file" uses.
    pub async fn rename_pattern(&self) -> String {
        match self.get().await {
            Ok(Settings {
                rename_pattern: Some(pattern),
                ..
            }) => pattern,
            _ => rename::DEFAULT_PATTERN.to_owned(),
        }
    }
}

fn read(userdata: &UserLibrary) -> Result<Settings, ServiceError> {
    let stored = settings::all(&userdata.connect()?)?;
    Ok(Settings {
        // A value this server doesn't know (written by a newer one) is the
        // default.
        language: stored.get(LANGUAGE).and_then(|text| Language::parse(text)),
        rename_pattern: stored
            .get(RENAME_PATTERN)
            .filter(|pattern| rename::check_pattern(pattern).is_ok())
            .cloned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> (tempfile::TempDir, SettingsService) {
        let dir = tempfile::tempdir().expect("temp dir");
        let library = UserLibrary::open(&dir.path().join("library.db")).expect("library");
        (dir, SettingsService::new(Some(Arc::new(library))))
    }

    fn update(json: &str) -> SettingsUpdate {
        serde_json::from_str(json).expect("update")
    }

    #[tokio::test]
    async fn the_language_is_set_kept_and_reset() -> Result<(), ServiceError> {
        let (_dir, service) = service();
        assert_eq!(service.get().await?, Settings::default());
        let set = service.update(update(r#"{"language":"fr"}"#)).await?;
        assert_eq!(set.language, Some(Language::Fr));
        // Left out: kept.
        assert_eq!(
            service.update(update("{}")).await?.language,
            Some(Language::Fr)
        );
        assert_eq!(service.get().await?.language, Some(Language::Fr));
        // null: back to Auto.
        assert_eq!(
            service
                .update(update(r#"{"language":null}"#))
                .await?
                .language,
            None
        );
        Ok(())
    }

    #[test]
    fn unknown_keys_and_languages_are_refused() {
        assert!(serde_json::from_str::<SettingsUpdate>(r#"{"language":"de"}"#).is_err());
        assert!(serde_json::from_str::<SettingsUpdate>(r#"{"theme":"dark"}"#).is_err());
        assert_eq!(update("{}").language, None);
        assert_eq!(update(r#"{"language":null}"#).language, Some(None));
    }

    #[tokio::test]
    async fn a_stored_value_this_server_does_not_know_is_the_default() -> Result<(), ServiceError> {
        let (_dir, service) = service();
        let library = service.userdata()?;
        settings::set(&library.connect()?, LANGUAGE, Some("tlh"))?;
        assert_eq!(service.get().await?.language, None);
        Ok(())
    }

    #[tokio::test]
    async fn the_rename_pattern_is_checked_kept_and_reset() -> Result<(), ServiceError> {
        let (_dir, service) = service();
        assert_eq!(service.rename_pattern().await, rename::DEFAULT_PATTERN);
        let set = service
            .update(update(r#"{"rename_pattern":" {album} - {title} "}"#))
            .await?;
        assert_eq!(set.rename_pattern.as_deref(), Some("{album} - {title}"));
        assert_eq!(service.rename_pattern().await, "{album} - {title}");
        assert!(matches!(
            service
                .update(update(r#"{"rename_pattern":"{year}"}"#))
                .await,
            Err(ServiceError::Invalid { .. })
        ));
        assert_eq!(service.rename_pattern().await, "{album} - {title}");
        service.update(update(r#"{"rename_pattern":null}"#)).await?;
        assert_eq!(service.get().await?.rename_pattern, None);
        assert_eq!(service.rename_pattern().await, rename::DEFAULT_PATTERN);
        // Without a database the default applies.
        assert_eq!(
            SettingsService::new(None).rename_pattern().await,
            rename::DEFAULT_PATTERN
        );
        Ok(())
    }

    #[tokio::test]
    async fn without_a_database_settings_are_unavailable() {
        let service = SettingsService::new(None);
        assert!(matches!(
            service.get().await,
            Err(ServiceError::Unavailable(_))
        ));
        assert!(matches!(
            service.update(SettingsUpdate::default()).await,
            Err(ServiceError::Unavailable(_))
        ));
    }
}
