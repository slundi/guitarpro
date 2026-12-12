//! Saving files for the page.
//!
//! The webview can't turn a custom-scheme load into a download (WebKitGTK
//! starts none, neither for a `gio://` attachment nor for a blob made by a
//! `gio://` page), so under the app the page sends the file's bytes to
//! [`save_download`] instead of clicking a download link. The file goes to
//! the OS Downloads folder under the name the page gives, ` (1)` added when
//! the name is taken — what a browser does.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;
use tauri::Manager;
use tauri::http::HeaderMap;
use tauri::ipc::{InvokeBody, Request};

/// The request header carrying the file name, percent-encoded (header
/// values are ASCII; `encodeURIComponent` on the page).
pub const NAME_HEADER: &str = "x-file-name";

/// The name used when the page gives none, or nothing of it is usable.
const FALLBACK_NAME: &str = "download";

/// How many ` (n)` variants to try before giving up.
const MAX_ATTEMPTS: u32 = 10_000;

/// Save the request's raw body in the Downloads folder under the name in
/// [`NAME_HEADER`]. Answers the path it was saved at.
#[tauri::command]
pub async fn save_download(app: tauri::AppHandle, request: Request<'_>) -> Result<String, String> {
    let (name, bytes) = requested_file(request.body(), request.headers())?;
    let dir = app
        .path()
        .download_dir()
        .map_err(|err| format!("no Downloads folder: {err}"))?;
    let saved = tauri::async_runtime::spawn_blocking(move || save_in(&dir, &name, &bytes))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| format!("cannot save the file: {err}"))?;
    tracing::info!(path = %saved.display(), "download saved");
    Ok(saved.display().to_string())
}

/// The file the page sends: its name (decoded from [`NAME_HEADER`], empty
/// without one) and its bytes (the raw body).
fn requested_file(body: &InvokeBody, headers: &HeaderMap) -> Result<(String, Vec<u8>), String> {
    let InvokeBody::Raw(bytes) = body else {
        return Err("expected the file's bytes as the request body".into());
    };
    let name = headers
        .get(NAME_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(|value| percent_decode_str(value).decode_utf8_lossy().into_owned())
        .unwrap_or_default();
    Ok((name, bytes.clone()))
}

/// Write `bytes` in `dir` as `name` (made safe), or `stem (n).ext` with the
/// first free `n`. Never overwrites a file: the name is claimed with
/// `create_new`, so two saves at once can't pick the same one.
pub fn save_in(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = safe_name(name);
    for attempt in 0..MAX_ATTEMPTS {
        let path = dir.join(numbered(&name, attempt));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(bytes)?;
                return Ok(path);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("every name like {name} is taken"),
    ))
}

/// `name` as a plain file name on every OS: no folder part, none of the
/// characters Windows refuses, no control characters, no trailing dots or
/// spaces; [`FALLBACK_NAME`] when nothing is left.
fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|letter| {
            if letter.is_control() || matches!(letter, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                letter
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed.chars().all(|letter| letter == '.') {
        FALLBACK_NAME.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// `name` for the first attempt, then `stem (n).ext`. The extension is
/// what follows the last dot (`My.Song.gp5` → `My.Song (1).gp5`); a name
/// starting with its only dot has none (`.notes` → `.notes (1)`).
fn numbered(name: &str, attempt: u32) -> String {
    if attempt == 0 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({attempt}).{ext}"),
        _ => format!("{name} ({attempt})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_folders_and_forbidden_characters() {
        assert_eq!(safe_name("song.gp5"), "song.gp5");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name(r"C:\Users\x\evil.txt"), "evil.txt");
        assert_eq!(safe_name("a<b>c:d\"e|f?g*h.json"), "a_b_c_d_e_f_g_h.json");
        assert_eq!(safe_name("tab\there.txt"), "tab_here.txt");
        assert_eq!(safe_name("  Été — Ünïcode.gp  "), "Été — Ünïcode.gp");
        assert_eq!(safe_name("trailing. . "), "trailing");
    }

    #[test]
    fn unusable_names_fall_back() {
        for name in ["", "   ", ".", "..", "dir/", "..."] {
            assert_eq!(safe_name(name), FALLBACK_NAME, "{name:?}");
        }
    }

    #[test]
    fn numbers_go_before_the_last_extension() {
        assert_eq!(numbered("My.Song.gp5", 0), "My.Song.gp5");
        assert_eq!(numbered("My.Song.gp5", 1), "My.Song (1).gp5");
        assert_eq!(numbered("score", 2), "score (2)");
        assert_eq!(numbered(".notes", 1), ".notes (1)");
    }

    #[test]
    fn a_taken_name_gets_the_next_number() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let first = save_in(dir.path(), "My.Song.gp5", b"one")?;
        let second = save_in(dir.path(), "My.Song.gp5", b"two")?;
        let third = save_in(dir.path(), "My.Song.gp5", b"three")?;
        assert_eq!(first, dir.path().join("My.Song.gp5"));
        assert_eq!(second, dir.path().join("My.Song (1).gp5"));
        assert_eq!(third, dir.path().join("My.Song (2).gp5"));
        assert_eq!(std::fs::read(&first)?, b"one");
        assert_eq!(std::fs::read(&third)?, b"three");
        Ok(())
    }

    #[test]
    fn the_page_sends_raw_bytes_and_an_encoded_name() -> Result<(), Box<dyn std::error::Error>> {
        let mut headers = HeaderMap::new();
        headers.insert(NAME_HEADER, "%C3%89t%C3%A9.Song.gp5".parse()?);
        let (name, bytes) = requested_file(&InvokeBody::Raw(vec![1, 2]), &headers)?;
        assert_eq!(name, "Été.Song.gp5");
        assert_eq!(bytes, vec![1, 2]);

        // No name: the fallback comes later, from `safe_name`.
        let (name, _) = requested_file(&InvokeBody::Raw(Vec::new()), &HeaderMap::new())?;
        assert_eq!(name, "");

        let json = InvokeBody::Json(serde_json::json!({ "bytes": [1, 2] }));
        assert!(requested_file(&json, &headers).is_err());
        Ok(())
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_an_error() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("not-a-folder");
        std::fs::write(&file, b"")?;
        assert!(save_in(&file, "x.json", b"{}").is_err());
        Ok(())
    }

    #[test]
    fn a_missing_downloads_folder_is_created() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let downloads = dir.path().join("Downloads");
        let saved = save_in(&downloads, "../x.json", b"{}")?;
        assert_eq!(saved, downloads.join("x.json"));
        Ok(())
    }
}
