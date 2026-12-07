//! Writing an edited score safely: the first backup, an atomic replace,
//! and a rename that takes the backup along.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::rename::same_file;

/// `song.gp5` → `song.gp5.bak`, next to it.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

/// Keep `original` (the file's bytes before any edit) as its backup, unless
/// it has one already: the backup always holds the file as it was before
/// the first edit. Whether one was made.
pub fn make_backup(path: &Path, original: &[u8]) -> io::Result<bool> {
    let backup = backup_path(path);
    let mut file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&backup)
    {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(err) => return Err(err),
    };
    let written = file
        .write_all(original)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::set_permissions(&backup, fs::metadata(path)?.permissions()));
    if let Err(err) = written {
        // A half-written backup would be kept forever as "the original".
        drop(file);
        let _ = fs::remove_file(&backup);
        return Err(err);
    }
    Ok(true)
}

/// Replace the content of `path` with `data` atomically: written to a hidden
/// file in the same folder (the index and the browser skip it), flushed,
/// given the file's permissions, then renamed over it. If anything fails
/// the file is left as it was.
pub fn replace_contents(path: &Path, data: &[u8]) -> io::Result<()> {
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = folder.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let permissions = fs::metadata(path)?.permissions();
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::set_permissions(&temporary, permissions)?;
        fs::rename(&temporary, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written?;
    // The rename itself survives a crash once the folder is flushed (where
    // a folder can be opened, i.e. not on Windows).
    if let Ok(directory) = fs::File::open(folder) {
        let _ = directory.sync_all();
    }
    Ok(())
}

/// Rename the file `from` to `to` (a free name, see `rename::free_path`)
/// and its backup with it — unless a backup already has that name. Refuses
/// to replace another file that appeared at `to` meanwhile.
pub fn rename_with_backup(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() && !same_file(from, to) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} exists", to.display()),
        ));
    }
    fs::rename(from, to)?;
    let (old_backup, new_backup) = (backup_path(from), backup_path(to));
    if old_backup.is_file() && !new_backup.exists() {
        fs::rename(old_backup, new_backup)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_backup_is_kept() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("song.gp5");
        fs::write(&path, b"original")?;
        assert_eq!(backup_path(&path), dir.path().join("song.gp5.bak"));
        assert!(make_backup(&path, b"original")?);
        fs::write(&path, b"edited once")?;
        assert!(!make_backup(&path, b"edited once")?);
        assert_eq!(fs::read(backup_path(&path))?, b"original");
        Ok(())
    }

    #[test]
    fn contents_are_replaced_and_no_temporary_file_stays() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("song.gp5");
        fs::write(&path, b"old")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
        }
        replace_contents(&path, b"new content")?;
        assert_eq!(fs::read(&path)?, b"new content");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1, "only the file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o640);
        }
        // A missing file isn't created.
        assert!(replace_contents(&dir.path().join("missing.gp5"), b"x").is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn a_rename_takes_the_backup_along() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let (from, to) = (dir.path().join("a.gp5"), dir.path().join("B - C.gp5"));
        fs::write(&from, b"edited")?;
        fs::write(backup_path(&from), b"original")?;
        rename_with_backup(&from, &to)?;
        assert_eq!(fs::read(&to)?, b"edited");
        assert_eq!(fs::read(backup_path(&to))?, b"original");
        assert!(!from.exists() && !backup_path(&from).exists());

        // Never over another file.
        let other = dir.path().join("other.gp5");
        fs::write(&other, b"other")?;
        assert!(rename_with_backup(&to, &other).is_err());
        assert_eq!(fs::read(&other)?, b"other");
        Ok(())
    }
}
