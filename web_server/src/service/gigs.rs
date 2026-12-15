//! The bands' gigs (Roadmap-web 21.7): band, venue, date and time, a target
//! length (breaks included), and the set list in order — the band's songs
//! and breaks. Lengths and totals are the client's (a song's typed length,
//! else MusicBrainz's, from the bands' songs).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::blocking;
use crate::service::error::ServiceError;
use crate::store::userdata::gigs::{self, Entry, Gig};
use crate::store::userdata::{UserLibrary, bands, unix_millis};

const UNAVAILABLE: &str = "Gigs are unavailable (the user database couldn't be opened)";

const MAX_ENTRIES: usize = 500;
const MAX_VENUE_CHARS: usize = 120;
const MAX_LABEL_CHARS: usize = 60;
/// The longest target and break: a day.
const MAX_SECONDS: u32 = 24 * 3600;

/// A line of a set list, as the API spells it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum EntryView {
    /// A band song's id (`SongView::id`).
    Song { song: i64 },
    /// Its length in seconds; its name ("" for none).
    Break {
        length_s: u32,
        #[serde(default)]
        label: String,
    },
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct GigView {
    pub id: i64,
    pub band: i64,
    pub venue: String,
    /// `YYYY-MM-DD`, and `HH:MM` or "".
    pub date: String,
    pub time: String,
    /// The slot, breaks included, in seconds.
    pub target_s: Option<u32>,
    pub entries: Vec<EntryView>,
}

/// A new gig (no `id`) or all there's to know of one.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct GigEdit {
    #[serde(default)]
    pub id: Option<i64>,
    pub band: i64,
    #[serde(default)]
    pub venue: String,
    pub date: String,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub target_s: Option<u32>,
    #[serde(default)]
    pub entries: Vec<EntryView>,
}

/// The gigs now, and the one saved.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub id: i64,
    pub gigs: Vec<GigView>,
}

fn invalid(detail: impl Into<String>) -> ServiceError {
    ServiceError::invalid("Invalid gig", detail)
}

fn no_such_gig() -> ServiceError {
    ServiceError::NotFound("This gig is gone".to_owned())
}

/// Whether `text` is a day of the calendar written `YYYY-MM-DD`.
fn is_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    let digits = |part: &str, len: usize| {
        part.len() == len && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    if !(digits(year, 4) && digits(month, 2) && digits(day, 2)) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        year.parse::<u32>(),
        month.parse::<u32>(),
        day.parse::<u32>(),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// Whether `text` is a time of day written `HH:MM`.
fn is_time(text: &str) -> bool {
    let Some((hours, minutes)) = text.split_once(':') else {
        return false;
    };
    let number = |part: &str, below: u32| {
        part.len() == 2
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse::<u32>().is_ok_and(|value| value < below)
    };
    number(hours, 24) && number(minutes, 60)
}

fn too_long(text: &str, max: usize) -> bool {
    text.chars().count() > max
}

/// `edit` as stored, checked against the band's songs (`songs`).
fn checked(edit: GigEdit, songs: &std::collections::HashSet<i64>) -> Result<Gig, ServiceError> {
    let venue = edit.venue.split_whitespace().collect::<Vec<_>>().join(" ");
    if too_long(&venue, MAX_VENUE_CHARS) {
        return Err(invalid(format!(
            "A venue has at most {MAX_VENUE_CHARS} characters"
        )));
    }
    if !is_date(&edit.date) {
        return Err(invalid(format!(
            "Expected a date as YYYY-MM-DD, got '{}'",
            edit.date
        )));
    }
    let time = edit.time.trim().to_owned();
    if !time.is_empty() && !is_time(&time) {
        return Err(invalid(format!("Expected a time as HH:MM, got '{time}'")));
    }
    if edit
        .target_s
        .is_some_and(|target| target == 0 || target > MAX_SECONDS)
    {
        return Err(invalid("A target is between a second and a day"));
    }
    if edit.entries.len() > MAX_ENTRIES {
        return Err(invalid(format!("At most {MAX_ENTRIES} songs and breaks")));
    }
    let entries = edit
        .entries
        .into_iter()
        .map(|entry| match entry {
            EntryView::Song { song } if songs.contains(&song) => Ok(Entry::Song(song)),
            EntryView::Song { .. } => Err(invalid("A song isn't the band's (any more)")),
            EntryView::Break { length_s, .. } if length_s > MAX_SECONDS => {
                Err(invalid("A break is a day at most"))
            }
            EntryView::Break { length_s, label } => {
                let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
                if too_long(&label, MAX_LABEL_CHARS) {
                    return Err(invalid(format!(
                        "A break's name has at most {MAX_LABEL_CHARS} characters"
                    )));
                }
                Ok(Entry::Break { length_s, label })
            }
        })
        .collect::<Result<_, _>>()?;
    Ok(Gig {
        id: edit.id.unwrap_or(0),
        band: edit.band,
        venue,
        date: edit.date,
        time,
        target_s: edit.target_s,
        entries,
    })
}

fn view(gig: Gig) -> GigView {
    GigView {
        id: gig.id,
        band: gig.band,
        venue: gig.venue,
        date: gig.date,
        time: gig.time,
        target_s: gig.target_s,
        entries: gig
            .entries
            .into_iter()
            .map(|entry| match entry {
                Entry::Song(song) => EntryView::Song { song },
                Entry::Break { length_s, label } => EntryView::Break { length_s, label },
            })
            .collect(),
    }
}

fn all(conn: &rusqlite::Connection) -> Result<Vec<GigView>, ServiceError> {
    Ok(gigs::all(conn)?.into_iter().map(view).collect())
}

pub struct GigService {
    userdata: Option<Arc<UserLibrary>>,
}

impl GigService {
    pub fn new(userdata: Option<Arc<UserLibrary>>) -> Self {
        Self { userdata }
    }

    fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))
    }

    /// Every gig by date and time.
    pub async fn gigs(&self) -> Result<Vec<GigView>, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || all(&userdata.connect()?)).await
    }

    /// Make or change a gig, its set list instead of the last.
    pub async fn save(&self, edit: GigEdit) -> Result<Saved, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let mut conn = userdata.connect()?;
            if !bands::bands(&conn)?.iter().any(|band| band.id == edit.band) {
                return Err(ServiceError::NotFound("This band is gone".to_owned()));
            }
            let songs = bands::song_ids(&conn, edit.band)?;
            let gig = checked(edit, &songs)?;
            let id = gigs::save(&mut conn, &gig, unix_millis())?.ok_or_else(no_such_gig)?;
            Ok(Saved {
                id,
                gigs: all(&conn)?,
            })
        })
        .await
    }

    /// Delete a gig; the gigs now.
    pub async fn remove(&self, id: i64) -> Result<Vec<GigView>, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let conn = userdata.connect()?;
            if !gigs::remove(&conn, id)? {
                return Err(no_such_gig());
            }
            all(&conn)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::Path;

    use super::*;
    use crate::store::userdata::bands::SongStatus;
    use crate::store::userdata::favorites::FavoriteInfo;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn edit(band: i64, entries: Vec<EntryView>) -> GigEdit {
        GigEdit {
            id: None,
            band,
            venue: "  Le   Bar ".to_owned(),
            date: "2027-06-20".to_owned(),
            time: "21:30".to_owned(),
            target_s: Some(5400),
            entries,
        }
    }

    #[test]
    fn dates_and_times_are_checked() {
        for date in ["2027-06-20", "2028-02-29", "2000-02-29", "1999-12-31"] {
            assert!(is_date(date), "{date}");
        }
        for date in [
            "2027-02-29",
            "1900-02-29",
            "2027-13-01",
            "2027-04-31",
            "2027-6-20",
            "20-06-2027",
            "2027-06-00",
            "x",
        ] {
            assert!(!is_date(date), "{date}");
        }
        assert!(is_time("00:00") && is_time("23:59"));
        assert!(!is_time("24:00") && !is_time("9:30") && !is_time("21h30") && !is_time("21:60"));
    }

    #[test]
    fn a_gig_is_checked_against_its_band() {
        let songs: HashSet<i64> = [4].into();
        let song = |song: i64| EntryView::Song { song };
        let pause = |length_s: u32, label: &str| EntryView::Break {
            length_s,
            label: label.to_owned(),
        };
        let Ok(gig) = checked(
            edit(1, vec![song(4), pause(900, "  Short   break "), song(4)]),
            &songs,
        ) else {
            panic!("refused");
        };
        assert_eq!((gig.venue.as_str(), gig.time.as_str()), ("Le Bar", "21:30"));
        assert_eq!(
            gig.entries[1],
            Entry::Break {
                length_s: 900,
                label: "Short break".to_owned()
            }
        );
        let refused = [
            edit(1, vec![song(5)]),
            edit(1, vec![pause(MAX_SECONDS + 1, "")]),
            edit(1, vec![pause(60, &"x".repeat(MAX_LABEL_CHARS + 1))]),
            edit(1, vec![song(4); MAX_ENTRIES + 1]),
            GigEdit {
                date: "tomorrow".to_owned(),
                ..edit(1, vec![])
            },
            GigEdit {
                time: "late".to_owned(),
                ..edit(1, vec![])
            },
            GigEdit {
                target_s: Some(0),
                ..edit(1, vec![])
            },
            GigEdit {
                venue: "x".repeat(MAX_VENUE_CHARS + 1),
                ..edit(1, vec![])
            },
        ];
        for (index, gig) in refused.into_iter().enumerate() {
            assert!(checked(gig, &songs).is_err(), "{index}");
        }
        let no_time = checked(
            GigEdit {
                time: " ".to_owned(),
                target_s: None,
                ..edit(1, vec![])
            },
            &songs,
        );
        assert!(no_time.is_ok_and(|gig| gig.time.is_empty() && gig.target_s.is_none()));
    }

    #[tokio::test]
    async fn gigs_are_made_changed_and_deleted() -> TestResult {
        let dir = tempfile::tempdir()?;
        let userdata = Arc::new(UserLibrary::open(&dir.path().join("library.db"))?);
        let service = GigService::new(Some(Arc::clone(&userdata)));
        assert!(GigService::new(None).gigs().await.is_err());
        let band = {
            let mut conn = userdata.connect()?;
            let bands::Saved::Done(band) = bands::save_band(&mut conn, None, "Duo", None, &[], 1)?
            else {
                return Err("no band".into());
            };
            let info = FavoriteInfo {
                title: "A".to_owned(),
                artist: None,
                fingerprint: None,
            };
            bands::set_status(
                &mut conn,
                band,
                &[],
                &[("/m/a.gp5".to_owned(), info)],
                SongStatus::Approved,
                1,
            )?;
            band
        };
        let song = bands::songs_under(&userdata.connect()?, Path::new("/m"))?[0].id;
        let made = service
            .save(edit(band, vec![EntryView::Song { song }]))
            .await?;
        assert_eq!(made.gigs.len(), 1);
        assert_eq!(made.gigs[0].entries, [EntryView::Song { song }]);
        let changed = GigEdit {
            id: Some(made.id),
            entries: vec![],
            ..edit(band, vec![])
        };
        assert!(
            service.save(changed.clone()).await?.gigs[0]
                .entries
                .is_empty()
        );
        assert!(matches!(
            service
                .save(GigEdit {
                    id: Some(99),
                    ..changed.clone()
                })
                .await,
            Err(ServiceError::NotFound(_))
        ));
        assert!(matches!(
            service
                .save(GigEdit {
                    band: 99,
                    ..changed
                })
                .await,
            Err(ServiceError::NotFound(_))
        ));
        assert!(service.remove(made.id).await?.is_empty());
        assert!(service.remove(made.id).await.is_err());
        assert!(service.gigs().await?.is_empty());
        Ok(())
    }
}
