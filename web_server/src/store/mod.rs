//! Persistence: the library index and the user's favorites / recent files,
//! as plain functions on a SQLite `&Connection` (tested on in-memory
//! databases), and the data they store.

pub mod fingerprint;
pub mod index;
pub mod userdata;
