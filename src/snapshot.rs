use crate::error::{AppError, AppResult};
use sha2::{Digest, Sha256};
use std::fs::{self, File, Metadata};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use tempfile::TempDir;

const DEFAULT_MAX_SNAPSHOT_FILES: usize = 100_000;
const DEFAULT_MAX_SNAPSHOT_BYTES: u64 = 32 * 1024 * 1024 * 1024;
const DEFAULT_FREE_SPACE_MARGIN_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct StabilityPolicy {
    pub observations: usize,
    pub interval: Duration,
    pub copy_attempts: usize,
    pub max_files: usize,
    pub max_total_bytes: u64,
    pub free_space_margin_bytes: u64,
}

impl Default for StabilityPolicy {
    fn default() -> Self {
        Self {
            observations: 3,
            interval: Duration::from_millis(500),
            copy_attempts: 3,
            max_files: DEFAULT_MAX_SNAPSHOT_FILES,
            max_total_bytes: DEFAULT_MAX_SNAPSHOT_BYTES,
            free_space_margin_bytes: DEFAULT_FREE_SPACE_MARGIN_BYTES,
        }
    }
}

#[derive(Debug)]
pub struct SaveSnapshot {
    _temporary_directory: TempDir,
    pub source: PathBuf,
    pub copied_path: PathBuf,
}

pub fn create_snapshot(source: &Path, policy: &StabilityPolicy) -> AppResult<SaveSnapshot> {
    let source = source
        .canonicalize()
        .map_err(|error| AppError::io("open the save", source, error))?;
    ensure_no_symlink(&source)?;
    let source_stats = validate_source_limits(&source, policy)?;
    let attempts = policy.copy_attempts.max(1);
    let mut last_error = None;

    for attempt in 0..attempts {
        wait_until_stable(&source, policy)?;
        match copy_once(&source, source_stats.total_bytes, policy) {
            Ok((temporary_directory, copied_path)) => {
                return Ok(SaveSnapshot {
                    _temporary_directory: temporary_directory,
                    source,
                    copied_path,
                });
            }
            Err(error) if is_retryable(&error) && attempt + 1 < attempts => {
                last_error = Some(error);
                thread::sleep(policy.interval);
            }
            Err(error) => return Err(error),
        }
    }

    Err(last_error.unwrap_or_else(|| {
        AppError::new(
            "snapshot_failed",
            "Could not create the snapshot.",
            "Se agotaron los intentos de copia.",
            Some(&source),
            "Espera a que Soulash 2 termine de guardar y vuelve a intentarlo.",
        )
    }))
}

fn copy_once(
    source: &Path,
    source_bytes: u64,
    policy: &StabilityPolicy,
) -> AppResult<(TempDir, PathBuf)> {
    let temporary_directory = tempfile::Builder::new()
        .prefix("soulash-inspect-")
        .tempdir()
        .map_err(|error| {
            AppError::new(
                "temporary_directory_unavailable",
                "Could not create the temporary folder.",
                error.to_string(),
                None,
                "Check the free space and permissions of the Windows temporary folder.",
            )
        })?;
    let available = fs2::available_space(temporary_directory.path()).map_err(|error| {
        AppError::new(
            "temporary_space_check_failed",
            "Could not check available temporary space.",
            error.to_string(),
            Some(temporary_directory.path()),
            "Comprueba el disco temporal de Windows y vuelve a intentarlo.",
        )
    })?;
    let required = source_bytes.saturating_add(policy.free_space_margin_bytes);
    if available < required {
        return Err(AppError::new(
            "insufficient_temporary_space",
            "There is not enough temporary space to copy the save safely.",
            format!("Available: {available} bytes; required: {required} bytes."),
            Some(temporary_directory.path()),
            "Free space on the temporary drive or choose another temporary location.",
        ));
    }
    let destination_name = source
        .file_name()
        .map(|name| name.to_owned())
        .unwrap_or_else(|| "snapshot".into());
    let destination = temporary_directory.path().join(destination_name);

    let before_copy = fingerprint_tree(source)?;
    copy_tree(source, &destination)?;
    let after_copy = fingerprint_tree(source)?;
    if before_copy != after_copy {
        return Err(AppError::new(
            "save_changed_during_copy",
            "The save changed while it was being copied.",
            "The structure, size, or timestamp changed during the snapshot.",
            Some(source),
            "The app will retry when the save stabilizes.",
        ));
    }
    validate_copy(source, &destination)?;
    Ok((temporary_directory, destination))
}

#[derive(Debug, Clone, Copy)]
struct SourceStats {
    files: usize,
    total_bytes: u64,
}

fn validate_source_limits(path: &Path, policy: &StabilityPolicy) -> AppResult<SourceStats> {
    let mut stats = SourceStats {
        files: 0,
        total_bytes: 0,
    };
    visit(path, &mut |current, metadata| {
        if metadata.is_file() {
            stats.files += 1;
            stats.total_bytes = stats
                .total_bytes
                .checked_add(metadata.len())
                .ok_or_else(|| {
                    AppError::new(
                        "snapshot_size_overflow",
                        "The save size cannot be represented safely.",
                        "The size sum overflowed.",
                        Some(current),
                        "No intentes copiar esta ruta completa.",
                    )
                })?;
            if stats.files > policy.max_files {
                return Err(AppError::new(
                    "snapshot_file_limit_exceeded",
                    "The candidate save contains too many files.",
                    format!("Configured limit: {} files.", policy.max_files),
                    Some(path),
                    "Select the real save unit, not a parent folder.",
                ));
            }
            if stats.total_bytes > policy.max_total_bytes {
                return Err(AppError::new(
                    "snapshot_size_limit_exceeded",
                    "The candidate save exceeds the maximum allowed size.",
                    format!("Configured limit: {} bytes.", policy.max_total_bytes),
                    Some(path),
                    "Select the real save unit or deliberately raise the limit.",
                ));
            }
        }
        Ok(())
    })?;
    Ok(stats)
}

fn is_retryable(error: &AppError) -> bool {
    matches!(
        error.code,
        "io_error" | "save_changed_during_copy" | "snapshot_validation_failed"
    )
}

fn wait_until_stable(path: &Path, policy: &StabilityPolicy) -> AppResult<()> {
    let required = policy.observations.max(2);
    let mut previous = fingerprint_tree(path)?;
    for _ in 1..required {
        thread::sleep(policy.interval);
        let current = fingerprint_tree(path)?;
        if current != previous {
            return Err(AppError::new(
                "save_not_stable",
                "The save is still changing.",
                "The size, timestamp, or structure changed while waiting.",
                Some(path),
                "Espera a que Soulash 2 termine de guardar y vuelve a intentarlo.",
            ));
        }
        previous = current;
    }
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path) -> AppResult<()> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| AppError::io("query the save", source, error))?;
    if metadata.file_type().is_symlink() {
        return Err(AppError::invalid_path(
            source,
            "Snapshots do not follow symbolic links or reparse points.",
        ));
    }
    if metadata.is_file() {
        fs::copy(source, destination)
            .map_err(|error| AppError::io("copy the save file", source, error))?;
        return Ok(());
    }
    if !metadata.is_dir() {
        return Err(AppError::invalid_path(
            source,
            "The save must be a file or folder.",
        ));
    }

    fs::create_dir_all(destination)
        .map_err(|error| AppError::io("create the snapshot folder", destination, error))?;
    let entries =
        fs::read_dir(source).map_err(|error| AppError::io("list the save", source, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| AppError::io("read the save", source, error))?;
        copy_tree(&entry.path(), &destination.join(entry.file_name()))?;
    }
    Ok(())
}

fn validate_copy(source: &Path, destination: &Path) -> AppResult<()> {
    let source_fingerprint = content_fingerprint(source)?;
    let destination_fingerprint = content_fingerprint(destination)?;
    if source_fingerprint != destination_fingerprint {
        return Err(AppError::new(
            "snapshot_validation_failed",
            "The temporary copy does not match the save.",
            "The structure, sizes, or hashes differ.",
            Some(source),
            "Vuelve a intentarlo cuando el guardado haya terminado.",
        ));
    }
    Ok(())
}

fn ensure_no_symlink(path: &Path) -> AppResult<()> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| AppError::io("validar la ruta", path, error))?;
    if metadata.file_type().is_symlink() {
        return Err(AppError::invalid_path(
            path,
            "Symbolic links and reparse points are not allowed.",
        ));
    }
    Ok(())
}

fn fingerprint_tree(path: &Path) -> AppResult<Vec<(PathBuf, u64, Option<u128>)>> {
    let base = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or_else(|| Path::new("."))
    };
    let mut fingerprint = Vec::new();
    visit(path, &mut |current, metadata| {
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos());
        fingerprint.push((
            current.strip_prefix(base).unwrap_or(current).to_path_buf(),
            metadata.len(),
            modified,
        ));
        Ok(())
    })?;
    fingerprint.sort();
    Ok(fingerprint)
}

fn content_fingerprint(path: &Path) -> AppResult<Vec<(PathBuf, u64, Option<String>)>> {
    let base = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or_else(|| Path::new("."))
    };
    let mut fingerprint = Vec::new();
    visit(path, &mut |current, metadata| {
        let hash = metadata.is_file().then(|| hash_file(current)).transpose()?;
        fingerprint.push((
            current.strip_prefix(base).unwrap_or(current).to_path_buf(),
            metadata.len(),
            hash,
        ));
        Ok(())
    })?;
    fingerprint.sort();
    Ok(fingerprint)
}

fn visit(
    path: &Path,
    visitor: &mut impl FnMut(&Path, &Metadata) -> AppResult<()>,
) -> AppResult<()> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| AppError::io("query the save", path, error))?;
    if metadata.file_type().is_symlink() {
        return Err(AppError::invalid_path(
            path,
            "A symbolic link or reparse point was found inside the save.",
        ));
    }
    visitor(path, &metadata)?;
    if metadata.is_dir() {
        let entries =
            fs::read_dir(path).map_err(|error| AppError::io("list the save", path, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| AppError::io("read the save", path, error))?;
            visit(&entry.path(), visitor)?;
        }
    }
    Ok(())
}

fn hash_file(path: &Path) -> AppResult<String> {
    let file = File::open(path).map_err(|error| AppError::io("abrir el snapshot", path, error))?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| AppError::io("validar el snapshot", path, error))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn snapshot_copies_and_validates_a_directory() {
        let source_root = tempfile::tempdir().expect("source tempdir");
        let save = source_root.path().join("save-one");
        fs::create_dir(&save).expect("save directory");
        fs::write(save.join("data.json"), br#"{"known":[]}"#).expect("fixture");

        let snapshot = create_snapshot(
            &save,
            &StabilityPolicy {
                observations: 2,
                interval: Duration::from_millis(1),
                copy_attempts: 1,
                ..StabilityPolicy::default()
            },
        )
        .expect("snapshot");

        assert_ne!(snapshot.source, snapshot.copied_path);
        assert_eq!(
            fs::read(snapshot.copied_path.join("data.json")).expect("copied file"),
            br#"{"known":[]}"#
        );
    }

    #[test]
    fn unstable_source_is_rejected_before_copying() {
        let source_root = tempfile::tempdir().expect("source tempdir");
        let save = source_root.path().join("changing.save");
        fs::write(&save, b"a").expect("fixture");

        let changing_save = save.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            fs::write(changing_save, b"a larger value").expect("change fixture");
        });

        let error = create_snapshot(
            &save,
            &StabilityPolicy {
                observations: 3,
                interval: Duration::from_millis(20),
                copy_attempts: 1,
                ..StabilityPolicy::default()
            },
        )
        .expect_err("changing source should fail");
        writer.join().expect("writer");

        assert_eq!(error.code, "save_not_stable");
    }

    #[test]
    fn snapshot_rejects_sources_over_the_size_limit() {
        let source_root = tempfile::tempdir().expect("source tempdir");
        let save = source_root.path().join("large.save");
        fs::write(&save, [0_u8; 16]).expect("fixture");

        let error = create_snapshot(
            &save,
            &StabilityPolicy {
                observations: 2,
                interval: Duration::from_millis(1),
                copy_attempts: 1,
                max_total_bytes: 8,
                ..StabilityPolicy::default()
            },
        )
        .expect_err("oversized source should fail");

        assert_eq!(error.code, "snapshot_size_limit_exceeded");
    }

    #[test]
    fn snapshot_rejects_sources_over_the_file_limit() {
        let source_root = tempfile::tempdir().expect("source tempdir");
        let save = source_root.path().join("many-files");
        fs::create_dir(&save).expect("save directory");
        fs::write(save.join("one"), b"1").expect("first file");
        fs::write(save.join("two"), b"2").expect("second file");

        let error = create_snapshot(
            &save,
            &StabilityPolicy {
                observations: 2,
                interval: Duration::from_millis(1),
                copy_attempts: 1,
                max_files: 1,
                ..StabilityPolicy::default()
            },
        )
        .expect_err("too many files should fail");

        assert_eq!(error.code, "snapshot_file_limit_exceeded");
    }
}
