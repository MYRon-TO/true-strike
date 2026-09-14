//! Atomic same-directory configuration replacement.

use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::{AppCommandError, ConfigSavePhase};

static NEXT_TEMPORARY_ID: AtomicU64 = AtomicU64::new(1);

#[doc(hidden)]
pub fn replace_atomically(path: &Path, bytes: &[u8]) -> Result<(), AppCommandError> {
    let temporary_path = temporary_path(path);
    let result = write_and_replace(path, &temporary_path, bytes);
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary_path);
    }
    result
}

fn temporary_path(path: &Path) -> PathBuf {
    let id = NEXT_TEMPORARY_ID
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            (value != u64::MAX).then_some(value + 1)
        })
        .unwrap_or_else(|_| panic!("scheme temporary-file id space exhausted"));
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("scheme");
    path.with_file_name(format!(".{file_name}.{}.{}.tmp", std::process::id(), id))
}

fn write_and_replace(
    path: &Path,
    temporary_path: &Path,
    bytes: &[u8],
) -> Result<(), AppCommandError> {
    let mut temporary = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary_path)
        .map_err(|cause| save_failed(path, ConfigSavePhase::WriteTemporaryFile, cause))?;
    temporary
        .write_all(bytes)
        .and_then(|()| temporary.flush())
        .map_err(|cause| save_failed(path, ConfigSavePhase::WriteTemporaryFile, cause))?;
    drop(temporary);
    std::fs::rename(temporary_path, path)
        .map_err(|cause| save_failed(path, ConfigSavePhase::ReplaceOriginal, cause))
}

fn save_failed(path: &Path, phase: ConfigSavePhase, cause: std::io::Error) -> AppCommandError {
    AppCommandError::ConfigSaveFailed {
        config_path: path.to_path_buf(),
        phase,
        diagnostic: cause.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_changes_complete_file_and_leaves_no_temporary_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("scheme.json");
        std::fs::write(&path, b"old").unwrap();
        replace_atomically(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn write_failure_preserves_original() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("missing").join("scheme.json");
        let error = replace_atomically(&path, b"new").unwrap_err();
        assert!(matches!(
            error,
            AppCommandError::ConfigSaveFailed {
                phase: ConfigSavePhase::WriteTemporaryFile,
                ..
            }
        ));
    }
}
