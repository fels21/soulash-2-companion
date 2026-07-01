use crate::error::{AppError, AppResult};
use serde::Serialize;
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_SEARCH_DEPTH: usize = 5;
const MAX_USER_DATA_DEPTH: usize = 4;
const MAX_USER_DATA_DIRECTORIES: usize = 20_000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct InstallationCandidate {
    pub path: PathBuf,
    pub source: String,
    pub validation: ValidationStatus,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ValidationStatus {
    CompatibleCandidate,
    DirectoryOnly,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DirectoryCandidate {
    pub path: PathBuf,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SaveEntryCandidate {
    pub path: PathBuf,
    pub entry_kind: SaveEntryKind,
    pub size: u64,
    pub modified_unix_seconds: Option<u64>,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SaveEntryKind {
    File,
    Directory,
    Other,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SaveRootCandidate {
    pub path: PathBuf,
    pub source: String,
    pub matched_name: String,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ModCandidate {
    pub path: PathBuf,
    pub name: String,
    pub entry_kind: ModEntryKind,
    pub size: u64,
    pub modified_unix_seconds: Option<u64>,
    pub is_core_name_candidate: bool,
    pub enabled_status: &'static str,
    pub load_order_status: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModEntryKind {
    Directory,
    File,
    Other,
}

pub fn discover_installations(manual_path: Option<&Path>) -> AppResult<Vec<InstallationCandidate>> {
    if let Some(path) = manual_path {
        return Ok(vec![validate_manual_installation(path)?]);
    }

    let mut steam_roots = default_steam_roots();
    steam_roots.sort();
    steam_roots.dedup();
    discover_installations_in_roots(&steam_roots)
}

fn discover_installations_in_roots(
    steam_roots: &[PathBuf],
) -> AppResult<Vec<InstallationCandidate>> {
    let mut candidates = Vec::new();
    for steam_root in steam_roots {
        if !steam_root.is_dir() {
            continue;
        }

        let steamapps = steam_root.join("steamapps");
        let mut libraries = vec![steam_root.clone()];
        let library_file = steamapps.join("libraryfolders.vdf");
        if library_file.is_file() {
            if let Ok(contents) = fs::read_to_string(&library_file) {
                libraries.extend(parse_library_paths(&contents));
            }
        }

        for library in libraries {
            let library_steamapps = library.join("steamapps");
            let common = library_steamapps.join("common");
            collect_soulash_directories(&common, "steam_common", &mut candidates);
            collect_from_manifests(&library_steamapps, &mut candidates);
        }
    }

    deduplicate_installations(candidates)
}

pub fn validate_manual_installation(path: &Path) -> AppResult<InstallationCandidate> {
    let canonical = path
        .canonicalize()
        .map_err(|error| AppError::io("validate the selected installation", path, error))?;
    if !canonical.is_dir() {
        return Err(AppError::invalid_path(
            path,
            "The manual selection must be a folder.",
        ));
    }

    let validation = if contains_soulash_evidence(&canonical) {
        ValidationStatus::CompatibleCandidate
    } else {
        ValidationStatus::DirectoryOnly
    };

    Ok(InstallationCandidate {
        path: canonical,
        source: "manual".to_owned(),
        validation,
    })
}

pub fn find_named_directories(
    root: &Path,
    expected_name: &str,
) -> AppResult<Vec<DirectoryCandidate>> {
    let canonical = root
        .canonicalize()
        .map_err(|error| AppError::io("open the selected folder", root, error))?;
    if !canonical.is_dir() {
        return Err(AppError::invalid_path(root, "Expected a folder."));
    }

    let mut matches = Vec::new();
    visit_directories(&canonical, 0, &mut |path| {
        let matches_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(expected_name));
        if matches_name {
            matches.push(DirectoryCandidate {
                path: path.to_path_buf(),
                source: format!("directory_named_{expected_name}"),
            });
        }
    })?;
    Ok(matches)
}

pub fn list_mod_candidates(game_root: &Path) -> AppResult<Vec<ModCandidate>> {
    let mod_roots = find_named_directories(game_root, "mods")?;
    let mut candidates = Vec::new();
    for mod_root in mod_roots {
        let entries = fs::read_dir(&mod_root.path)
            .map_err(|error| AppError::io("list the mods folder", &mod_root.path, error))?;
        for entry in entries {
            let entry = entry
                .map_err(|error| AppError::io("leer una entrada de mod", &mod_root.path, error))?;
            let file_type = entry.file_type().map_err(|error| {
                AppError::io("consultar una entrada de mod", &entry.path(), error)
            })?;
            if file_type.is_symlink() {
                continue;
            }
            let metadata = entry.metadata().map_err(|error| {
                AppError::io("consultar metadatos de mod", &entry.path(), error)
            })?;
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            candidates.push(ModCandidate {
                path: entry.path(),
                name,
                entry_kind: if file_type.is_dir() {
                    ModEntryKind::Directory
                } else if file_type.is_file() {
                    ModEntryKind::File
                } else {
                    ModEntryKind::Other
                },
                size: metadata.len(),
                modified_unix_seconds: metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_secs()),
                is_core_name_candidate: matches!(lower.as_str(), "core" | "core_2"),
                enabled_status: "unknown",
                load_order_status: "unknown",
            });
        }
    }
    candidates.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(candidates)
}

pub fn list_save_entries(root: &Path) -> AppResult<Vec<SaveEntryCandidate>> {
    let canonical = root
        .canonicalize()
        .map_err(|error| AppError::io("open the saves folder", root, error))?;
    if !canonical.is_dir() {
        return Err(AppError::invalid_path(
            root,
            "The saves path must be a folder.",
        ));
    }

    let entries =
        fs::read_dir(&canonical).map_err(|error| AppError::io("list saves", &canonical, error))?;
    let mut candidates = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| AppError::io("read a save entry", &canonical, error))?;
        let file_type = entry
            .file_type()
            .map_err(|error| AppError::io("consultar el tipo de entrada", &entry.path(), error))?;
        if file_type.is_symlink() {
            continue;
        }
        let metadata = entry
            .metadata()
            .map_err(|error| AppError::io("query a save entry", &entry.path(), error))?;
        let entry_kind = if file_type.is_dir() {
            SaveEntryKind::Directory
        } else if file_type.is_file() {
            SaveEntryKind::File
        } else {
            SaveEntryKind::Other
        };
        candidates.push(SaveEntryCandidate {
            path: entry.path(),
            entry_kind,
            size: metadata.len(),
            modified_unix_seconds: metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_secs()),
            status: "candidate_unconfirmed",
        });
    }
    candidates.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(candidates)
}

fn default_steam_roots() -> Vec<PathBuf> {
    let mut roots = registry_steam_roots();
    for variable in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(value) = env::var_os(variable) {
            roots.push(PathBuf::from(value).join("Steam"));
        }
    }
    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.push(home.join(".steam").join("steam"));
        roots.push(home.join(".local").join("share").join("Steam"));
    }
    roots
}

pub fn discover_save_roots(manual_roots: &[PathBuf]) -> AppResult<Vec<SaveRootCandidate>> {
    let mut roots = if manual_roots.is_empty() {
        default_user_data_roots()
    } else {
        manual_roots.to_vec()
    };
    roots.sort();
    roots.dedup();

    let mut candidates = Vec::new();
    let mut visited = 0_usize;
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        discover_soulash_user_directories(&root, &root, 0, &mut visited, &mut candidates)?;
        if visited >= MAX_USER_DATA_DIRECTORIES {
            break;
        }
    }
    deduplicate_save_roots(candidates)
}

fn default_user_data_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for variable in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(value) = env::var_os(variable) {
            roots.push(PathBuf::from(value));
        }
    }
    if let Some(profile) = env::var_os("USERPROFILE") {
        let profile = PathBuf::from(profile);
        roots.push(profile.join("Saved Games"));
        roots.push(profile.join("Documents"));
    }
    roots
}

fn discover_soulash_user_directories(
    scan_root: &Path,
    current: &Path,
    depth: usize,
    visited: &mut usize,
    candidates: &mut Vec<SaveRootCandidate>,
) -> AppResult<()> {
    if depth > MAX_USER_DATA_DEPTH || *visited >= MAX_USER_DATA_DIRECTORIES {
        return Ok(());
    }
    *visited += 1;

    let file_name = current
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if file_name.to_ascii_lowercase().contains("soulash") {
        candidates.push(SaveRootCandidate {
            path: current.to_path_buf(),
            source: format!("user_data_scan:{}", scan_root.display()),
            matched_name: file_name.to_owned(),
            status: "candidate_unconfirmed",
        });
        discover_save_named_descendants(current, current, 0, candidates)?;
        return Ok(());
    }

    let entries = match fs::read_dir(current) {
        Ok(entries) => entries,
        Err(_) if depth > 0 => return Ok(()),
        Err(error) => return Err(AppError::io("list a user-data root", current, error)),
    };
    for entry in entries {
        if *visited >= MAX_USER_DATA_DIRECTORIES {
            break;
        }
        let entry = entry.map_err(|error| AppError::io("leer datos de usuario", current, error))?;
        let file_type = entry
            .file_type()
            .map_err(|error| AppError::io("consultar datos de usuario", &entry.path(), error))?;
        if file_type.is_dir() && !file_type.is_symlink() {
            discover_soulash_user_directories(
                scan_root,
                &entry.path(),
                depth + 1,
                visited,
                candidates,
            )?;
        }
    }
    Ok(())
}

fn discover_save_named_descendants(
    soulash_root: &Path,
    current: &Path,
    depth: usize,
    candidates: &mut Vec<SaveRootCandidate>,
) -> AppResult<()> {
    if depth > 2 {
        return Ok(());
    }
    let entries = match fs::read_dir(current) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    for entry in entries {
        let entry = entry.map_err(|error| AppError::io("read candidate folder", current, error))?;
        let file_type = entry
            .file_type()
            .map_err(|error| AppError::io("query candidate folder", &entry.path(), error))?;
        if !file_type.is_dir() || file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if lower == "save" || lower == "saves" {
            candidates.push(SaveRootCandidate {
                path: entry.path(),
                source: format!("save_named_descendant:{}", soulash_root.display()),
                matched_name: name,
                status: "candidate_unconfirmed",
            });
        } else {
            discover_save_named_descendants(soulash_root, &entry.path(), depth + 1, candidates)?;
        }
    }
    Ok(())
}

fn deduplicate_save_roots(candidates: Vec<SaveRootCandidate>) -> AppResult<Vec<SaveRootCandidate>> {
    let mut seen = BTreeSet::new();
    let mut unique = Vec::new();
    for mut candidate in candidates {
        if let Ok(canonical) = candidate.path.canonicalize() {
            candidate.path = canonical;
        }
        if seen.insert(candidate.path.clone()) {
            unique.push(candidate);
        }
    }
    unique.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(unique)
}

#[cfg(not(windows))]
fn registry_steam_roots() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(windows)]
fn registry_steam_roots() -> Vec<PathBuf> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, RRF_RT_REG_SZ,
    };

    const KEYS: [(HKEY, &str); 3] = [
        (HKEY_CURRENT_USER, r"Software\Valve\Steam"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Valve\Steam"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam"),
    ];
    const VALUES: [&str; 2] = ["SteamPath", "InstallPath"];

    let mut roots = Vec::new();
    for (hive, key_path) in KEYS {
        let key_path = wide_null(key_path);
        let mut key: HKEY = null_mut();
        // SAFETY: Windows receives a valid NUL-terminated key path and writable HKEY pointer.
        let opened = unsafe { RegOpenKeyExW(hive, key_path.as_ptr(), 0, KEY_READ, &mut key) };
        if opened != ERROR_SUCCESS {
            continue;
        }
        for value_name in VALUES {
            let value_name = wide_null(value_name);
            let mut byte_count = 0_u32;
            // SAFETY: First call requests the required buffer size and writes only byte_count.
            let sized = unsafe {
                RegGetValueW(
                    key,
                    null(),
                    value_name.as_ptr(),
                    RRF_RT_REG_SZ,
                    null_mut(),
                    null_mut(),
                    &mut byte_count,
                )
            };
            if sized != ERROR_SUCCESS || byte_count < 2 {
                continue;
            }
            let mut buffer = vec![0_u16; byte_count as usize / 2];
            // SAFETY: Buffer is sized from the preceding successful Windows API call.
            let read = unsafe {
                RegGetValueW(
                    key,
                    null(),
                    value_name.as_ptr(),
                    RRF_RT_REG_SZ,
                    null_mut(),
                    buffer.as_mut_ptr().cast::<c_void>(),
                    &mut byte_count,
                )
            };
            if read == ERROR_SUCCESS {
                while buffer.last() == Some(&0) {
                    buffer.pop();
                }
                if !buffer.is_empty() {
                    roots.push(PathBuf::from(String::from_utf16_lossy(&buffer)));
                }
            }
        }
        // SAFETY: key was returned by a successful RegOpenKeyExW call.
        unsafe {
            RegCloseKey(key);
        }
    }
    roots
}

#[cfg(windows)]
fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn parse_library_paths(contents: &str) -> Vec<PathBuf> {
    values_for_key(contents, "path")
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

fn collect_soulash_directories(
    common: &Path,
    source: &str,
    candidates: &mut Vec<InstallationCandidate>,
) {
    let Ok(entries) = fs::read_dir(common) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_candidate = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.to_ascii_lowercase().contains("soulash"));
        if path.is_dir() && is_candidate {
            candidates.push(InstallationCandidate {
                validation: if contains_soulash_evidence(&path) {
                    ValidationStatus::CompatibleCandidate
                } else {
                    ValidationStatus::DirectoryOnly
                },
                path,
                source: source.to_owned(),
            });
        }
    }
}

fn collect_from_manifests(steamapps: &Path, candidates: &mut Vec<InstallationCandidate>) {
    let Ok(entries) = fs::read_dir(steamapps) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_manifest = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("appmanifest_") && name.ends_with(".acf"));
        if !is_manifest {
            continue;
        }
        let Ok(contents) = fs::read_to_string(&path) else {
            continue;
        };
        let lower = contents.to_ascii_lowercase();
        if !lower.contains("soulash") {
            continue;
        }
        if let Some(install_dir) = extract_vdf_value(&contents, "installdir") {
            let game_path = steamapps.join("common").join(install_dir);
            if game_path.is_dir() {
                candidates.push(InstallationCandidate {
                    validation: if contains_soulash_evidence(&game_path) {
                        ValidationStatus::CompatibleCandidate
                    } else {
                        ValidationStatus::DirectoryOnly
                    },
                    path: game_path,
                    source: format!("manifest:{}", path.display()),
                });
            }
        }
    }
}

fn extract_vdf_value(contents: &str, key: &str) -> Option<String> {
    values_for_key(contents, key).into_iter().next()
}

fn values_for_key(contents: &str, expected_key: &str) -> Vec<String> {
    let tokens = parse_vdf_strings(contents);
    tokens
        .windows(2)
        .filter_map(|pair| {
            pair[0]
                .eq_ignore_ascii_case(expected_key)
                .then(|| pair[1].clone())
        })
        .collect()
}

fn parse_vdf_strings(contents: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut characters = contents.chars().peekable();

    while let Some(character) = characters.next() {
        if character == '/' && characters.peek() == Some(&'/') {
            characters.next();
            for current in characters.by_ref() {
                if current == '\n' {
                    break;
                }
            }
            continue;
        }
        if character != '"' {
            continue;
        }

        let mut token = String::new();
        let mut escaped = false;
        let mut terminated = false;
        for current in characters.by_ref() {
            if escaped {
                match current {
                    '"' => token.push('"'),
                    '\\' => token.push('\\'),
                    'n' => token.push('\n'),
                    'r' => token.push('\r'),
                    't' => token.push('\t'),
                    other => {
                        token.push('\\');
                        token.push(other);
                    }
                }
                escaped = false;
                continue;
            }
            match current {
                '\\' => escaped = true,
                '"' => {
                    terminated = true;
                    break;
                }
                other => token.push(other),
            }
        }
        if terminated {
            tokens.push(token);
        } else {
            break;
        }
    }

    tokens
}

fn contains_soulash_evidence(path: &Path) -> bool {
    let Ok(entries) = fs::read_dir(path) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let Ok(file_type) = entry.file_type() else {
            return false;
        };
        (file_type.is_dir() && name == "data")
            || (file_type.is_file()
                && name.ends_with(".exe")
                && (name == "soulash.exe" || name.starts_with("soulash2")))
    })
}

fn deduplicate_installations(
    candidates: Vec<InstallationCandidate>,
) -> AppResult<Vec<InstallationCandidate>> {
    let mut seen = BTreeSet::new();
    let mut unique = Vec::new();
    for mut candidate in candidates {
        if let Ok(canonical) = candidate.path.canonicalize() {
            candidate.path = canonical;
        }
        if seen.insert(candidate.path.clone()) {
            unique.push(candidate);
        }
    }
    unique.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(unique)
}

fn visit_directories(root: &Path, depth: usize, visitor: &mut impl FnMut(&Path)) -> AppResult<()> {
    if depth > MAX_SEARCH_DEPTH {
        return Ok(());
    }
    visitor(root);
    let entries = fs::read_dir(root).map_err(|error| AppError::io("list folders", root, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| AppError::io("read a folder", root, error))?;
        let file_type = entry
            .file_type()
            .map_err(|error| AppError::io("query a folder", &entry.path(), error))?;
        if file_type.is_dir() && !file_type.is_symlink() {
            visit_directories(&entry.path(), depth + 1, visitor)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_library_paths() {
        let input = r#"
        "libraryfolders"
        {
          "0"
          {
            "path" "C:\\Program Files (x86)\\Steam"
          }
          "1"
          {
            "path" "D:\\Steam Library"
          }
        }"#;

        let paths = parse_library_paths(input);
        assert_eq!(
            paths,
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\Steam Library")
            ]
        );
    }

    #[test]
    fn parses_vdf_pairs_across_lines_comments_and_unicode() {
        let input = r#"
        // Steam may include comments and unrelated strings.
        "path"
        "E:\\Juegos José\\Steam"
        "label" "Biblioteca \"principal\""
        "#;

        assert_eq!(
            parse_library_paths(input),
            vec![PathBuf::from(r"E:\Juegos José\Steam")]
        );
        assert_eq!(
            extract_vdf_value(input, "label"),
            Some("Biblioteca \"principal\"".to_owned())
        );
    }

    #[test]
    fn extracts_manifest_install_directory() {
        let input = "\"name\" \"Soulash 2\"\n\"installdir\" \"Soulash 2\"";
        assert_eq!(
            extract_vdf_value(input, "installdir"),
            Some("Soulash 2".to_owned())
        );
    }

    #[test]
    fn documentation_name_is_not_installation_evidence() {
        let root = tempfile::tempdir().expect("temporary directory");
        fs::write(root.path().join("prompt_soulash.md"), "documentation").expect("fixture");
        assert!(!contains_soulash_evidence(root.path()));

        fs::create_dir(root.path().join("data")).expect("data directory");
        assert!(contains_soulash_evidence(root.path()));
    }

    #[test]
    fn discovers_game_from_simulated_additional_steam_library() {
        let root = tempfile::tempdir().expect("Steam root");
        let additional = tempfile::tempdir().expect("additional library");
        let root_steamapps = root.path().join("steamapps");
        fs::create_dir_all(&root_steamapps).expect("root steamapps");
        fs::write(
            root_steamapps.join("libraryfolders.vdf"),
            format!(
                "\"libraryfolders\" {{ \"1\" {{ \"path\" \"{}\" }} }}",
                additional.path().display()
            ),
        )
        .expect("library file");

        let additional_steamapps = additional.path().join("steamapps");
        let game = additional_steamapps.join("common").join("Soulash 2");
        fs::create_dir_all(game.join("data")).expect("game data");
        fs::write(
            additional_steamapps.join("appmanifest_123.acf"),
            "\"name\" \"Soulash 2\"\n\"installdir\" \"Soulash 2\"",
        )
        .expect("manifest");

        let candidates = discover_installations_in_roots(&[root.path().to_path_buf()])
            .expect("discovery should succeed");

        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0].path,
            game.canonicalize().expect("canonical game")
        );
        assert_eq!(
            candidates[0].validation,
            ValidationStatus::CompatibleCandidate
        );
    }

    #[test]
    fn missing_manifest_does_not_create_a_false_candidate() {
        let root = tempfile::tempdir().expect("Steam root");
        fs::create_dir_all(root.path().join("steamapps").join("common")).expect("Steam common");

        let candidates = discover_installations_in_roots(&[root.path().to_path_buf()])
            .expect("discovery should succeed");
        assert!(candidates.is_empty());
    }

    #[test]
    fn lists_save_entries_with_conservative_metadata() {
        let root = tempfile::tempdir().expect("save root");
        fs::write(root.path().join("single.save"), b"save bytes").expect("save file");
        fs::create_dir(root.path().join("folder-save")).expect("save directory");

        let entries = list_save_entries(root.path()).expect("save listing");
        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .all(|entry| entry.status == "candidate_unconfirmed"));
        assert!(entries.iter().any(|entry| {
            entry.entry_kind == SaveEntryKind::File && entry.size == b"save bytes".len() as u64
        }));
        assert!(entries
            .iter()
            .any(|entry| entry.entry_kind == SaveEntryKind::Directory));
    }

    #[test]
    fn lists_mod_entries_without_claiming_enabled_state_or_order() {
        let game = tempfile::tempdir().expect("game root");
        let mods = game.path().join("data").join("mods");
        fs::create_dir_all(mods.join("core_2")).expect("core fixture");
        fs::create_dir_all(mods.join("Example Mod")).expect("mod fixture");
        fs::write(mods.join("notes.txt"), b"not executable").expect("file fixture");

        let candidates = list_mod_candidates(game.path()).expect("mod listing");
        assert_eq!(candidates.len(), 3);
        assert!(candidates
            .iter()
            .all(|candidate| candidate.enabled_status == "unknown"
                && candidate.load_order_status == "unknown"));
        assert!(candidates
            .iter()
            .any(|candidate| candidate.name == "core_2" && candidate.is_core_name_candidate));
    }

    #[test]
    fn manual_selection_distinguishes_compatible_and_incomplete_directories() {
        let compatible = tempfile::tempdir().expect("compatible directory");
        fs::create_dir(compatible.path().join("data")).expect("data directory");
        let compatible_result =
            validate_manual_installation(compatible.path()).expect("compatible selection");
        assert_eq!(
            compatible_result.validation,
            ValidationStatus::CompatibleCandidate
        );

        let incomplete = tempfile::tempdir().expect("incomplete directory");
        let incomplete_result =
            validate_manual_installation(incomplete.path()).expect("incomplete selection");
        assert_eq!(
            incomplete_result.validation,
            ValidationStatus::DirectoryOnly
        );
    }

    #[test]
    fn partial_vdf_does_not_invent_a_library_path() {
        let input = "\"libraryfolders\" { \"1\" { \"path\" \"D:\\\\unfinished";
        assert!(parse_library_paths(input).is_empty());
    }

    #[test]
    fn discovers_soulash_and_nested_saves_as_unconfirmed_candidates() {
        let root = tempfile::tempdir().expect("user data root");
        let soulash = root.path().join("Publisher").join("Soulash2");
        let saves = soulash.join("profile").join("saves");
        fs::create_dir_all(&saves).expect("save tree");

        let candidates = discover_save_roots(&[root.path().to_path_buf()]).expect("save discovery");

        assert_eq!(candidates.len(), 2);
        assert!(candidates.iter().all(|candidate| {
            candidate.status == "candidate_unconfirmed" && candidate.path.starts_with(root.path())
        }));
        assert!(candidates.iter().any(|candidate| candidate.path == saves));
    }

    #[test]
    fn unrelated_user_directories_are_not_reported_as_save_roots() {
        let root = tempfile::tempdir().expect("user data root");
        fs::create_dir_all(root.path().join("OtherGame").join("saves")).expect("unrelated tree");

        let candidates = discover_save_roots(&[root.path().to_path_buf()]).expect("save discovery");
        assert!(candidates.is_empty());
    }
}
