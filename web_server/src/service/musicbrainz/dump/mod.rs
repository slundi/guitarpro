//! Importing the MusicBrainz JSON dumps (docs/Roadmap-musicbrainz.md,
//! phase 4), streamed from data.metabrainz.org: nothing on disk but the
//! rows kept.

pub mod entities;
pub mod import;
pub mod stream;
pub mod xz_index;
