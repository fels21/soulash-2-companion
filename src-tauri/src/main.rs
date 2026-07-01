#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use soulash_inspect::craft::{
    explain_craft_rules, explain_crafter, who_can_craft_with_options, CraftRulesReport,
    CraftSearchOptions, CraftSearchReport, CrafterExplanationReport,
};
use soulash_inspect::discovery::{
    find_named_directories, list_mod_candidates, list_save_entries, ModEntryKind,
    SaveEntryCandidate,
};
use soulash_inspect::save::{index_known_npcs_to_sqlite_with_identity, SaveIndexReport};
use soulash_inspect::snapshot::{create_snapshot, StabilityPolicy};
use soulash_inspect::static_index::{
    craftable_catalog_for_save, index_static_entities_to_sqlite, index_static_sources_to_sqlite,
    CraftableCatalogReport, StaticIndexReport, StaticIndexSource,
};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::Manager;

#[derive(Debug, Serialize)]
struct AppIndexReport {
    static_index: StaticIndexReport,
    save_index: SaveIndexReport,
    craft_rules: CraftRulesReport,
    crafter: CrafterExplanationReport,
    static_database: PathBuf,
    save_database: PathBuf,
}

#[derive(Debug, Serialize)]
struct AppSaveRefreshReport {
    save_index: SaveIndexReport,
    craft_rules: CraftRulesReport,
    crafter: CrafterExplanationReport,
    save_database: PathBuf,
}

#[derive(Debug, Serialize)]
struct AppDiagnosticsReport {
    craft_rules: CraftRulesReport,
    crafter: CrafterExplanationReport,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct AppConfig {
    game_path: Option<String>,
    save_path: Option<String>,
    query: Option<String>,
    always_on_top: Option<bool>,
    sync_mode: Option<String>,
}

#[derive(Debug, Serialize)]
struct AppEnvironmentReport {
    mode: &'static str,
    static_database: PathBuf,
    save_database: PathBuf,
    config_path: PathBuf,
}

#[derive(Debug, Serialize)]
struct AppSaveListReport {
    root: PathBuf,
    entries: Vec<SaveEntryCandidate>,
}

#[tauri::command]
fn index_paths(
    app: tauri::AppHandle,
    game_path: String,
    save_path: String,
) -> Result<AppIndexReport, String> {
    let databases = database_paths(&app)?;
    let game_path = PathBuf::from(game_path);
    let save_path = PathBuf::from(save_path);
    let static_index = index_static(&game_path, &databases.static_database)?;
    let snapshot = create_snapshot(&save_path, &fast_snapshot_policy()).map_err(to_message)?;
    let save_index = index_known_npcs_to_sqlite_with_identity(
        &snapshot.copied_path,
        &databases.save_database,
        &save_path,
    )
    .map_err(to_message)?;
    let craft_rules = explain_craft_rules(&databases.static_database, &databases.save_database)
        .map_err(to_message)?;
    let crafter = explain_crafter(&databases.static_database, &databases.save_database)
        .map_err(to_message)?;
    Ok(AppIndexReport {
        static_index,
        save_index,
        craft_rules,
        crafter,
        static_database: databases.static_database,
        save_database: databases.save_database,
    })
}

#[tauri::command]
fn search_craft(
    app: tauri::AppHandle,
    query: String,
    only_actionable: bool,
) -> Result<CraftSearchReport, String> {
    let databases = database_paths(&app)?;
    who_can_craft_with_options(
        &databases.static_database,
        &databases.save_database,
        &query,
        &CraftSearchOptions { only_actionable },
    )
    .map_err(to_message)
}

#[tauri::command]
fn refresh_save(app: tauri::AppHandle, save_path: String) -> Result<AppSaveRefreshReport, String> {
    let databases = database_paths(&app)?;
    if !databases.static_database.exists() {
        return Err(
            "Press Index once first to create the static core/mods index.".to_owned(),
        );
    }
    let save_path = PathBuf::from(save_path);
    let snapshot = create_snapshot(&save_path, &fast_snapshot_policy()).map_err(to_message)?;
    let save_index = index_known_npcs_to_sqlite_with_identity(
        &snapshot.copied_path,
        &databases.save_database,
        &save_path,
    )
    .map_err(to_message)?;
    let craft_rules = explain_craft_rules(&databases.static_database, &databases.save_database)
        .map_err(to_message)?;
    let crafter = explain_crafter(&databases.static_database, &databases.save_database)
        .map_err(to_message)?;
    Ok(AppSaveRefreshReport {
        save_index,
        craft_rules,
        crafter,
        save_database: databases.save_database,
    })
}

#[tauri::command]
fn diagnose_craft(app: tauri::AppHandle) -> Result<AppDiagnosticsReport, String> {
    let databases = database_paths(&app)?;
    Ok(AppDiagnosticsReport {
        craft_rules: explain_craft_rules(&databases.static_database, &databases.save_database)
            .map_err(to_message)?,
        crafter: explain_crafter(&databases.static_database, &databases.save_database)
            .map_err(to_message)?,
    })
}

#[tauri::command]
fn app_environment(app: tauri::AppHandle) -> Result<AppEnvironmentReport, String> {
    let databases = database_paths(&app)?;
    Ok(AppEnvironmentReport {
        mode: "tauri",
        static_database: databases.static_database,
        save_database: databases.save_database,
        config_path: config_path(&app)?,
    })
}

#[tauri::command]
fn load_config(app: tauri::AppHandle) -> Result<AppConfig, String> {
    let path = config_path(&app)?;
    if !path.exists() {
        return Ok(AppConfig::default());
    }
    let contents = fs::read_to_string(&path)
        .map_err(|error| format!("Could not read local config: {error}"))?;
    serde_json::from_str(&contents)
        .map_err(|error| format!("Could not parse local config: {error}"))
}

#[tauri::command]
fn save_config(app: tauri::AppHandle, config: AppConfig) -> Result<(), String> {
    let path = config_path(&app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create config folder: {error}"))?;
    }
    let contents = serde_json::to_string_pretty(&config)
        .map_err(|error| format!("Could not serialize local config: {error}"))?;
    fs::write(&path, contents)
        .map_err(|error| format!("Could not write local config: {error}"))
}

#[tauri::command]
fn list_saves_near(save_path: String) -> Result<AppSaveListReport, String> {
    let selected = PathBuf::from(save_path);
    let root = save_listing_root(&selected);
    let entries = list_save_entries(&root).map_err(to_message)?;
    Ok(AppSaveListReport { root, entries })
}

#[tauri::command]
fn list_craftables(app: tauri::AppHandle) -> Result<CraftableCatalogReport, String> {
    let databases = database_paths(&app)?;
    craftable_catalog_for_save(&databases.static_database, &databases.save_database)
        .map_err(to_message)
}

fn index_static(game_path: &Path, database: &Path) -> Result<StaticIndexReport, String> {
    let candidates = find_named_directories(game_path, "core_2").map_err(to_message)?;
    let Some(core) = candidates.first() else {
        return Err("Could not find core_2 inside the selected installation.".to_owned());
    };
    let mut sources = vec![StaticIndexSource {
        root: core.path.clone(),
        kind: "core".to_owned(),
        priority_status: "confirmed_single_core".to_owned(),
    }];
    for candidate in list_mod_candidates(game_path).map_err(to_message)? {
        if candidate.entry_kind == ModEntryKind::Directory && !candidate.is_core_name_candidate {
            sources.push(StaticIndexSource {
                root: candidate.path,
                kind: "mod_candidate".to_owned(),
                priority_status: "unknown_unmerged".to_owned(),
            });
        }
    }
    if sources.len() == 1 {
        index_static_entities_to_sqlite(&core.path, database).map_err(to_message)
    } else {
        index_static_sources_to_sqlite(&sources, database).map_err(to_message)
    }
}

fn fast_snapshot_policy() -> StabilityPolicy {
    StabilityPolicy {
        observations: 2,
        interval: std::time::Duration::from_millis(250),
        copy_attempts: 3,
        max_files: 100_000,
        max_total_bytes: 34_359_738_368,
        ..StabilityPolicy::default()
    }
}

struct DatabasePaths {
    static_database: PathBuf,
    save_database: PathBuf,
}

fn database_paths(app: &tauri::AppHandle) -> Result<DatabasePaths, String> {
    let mut root = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not resolve the local app folder: {error}"))?;
    root.push("indexes");
    fs::create_dir_all(&root)
        .map_err(|error| format!("Could not create local index folder: {error}"))?;
    Ok(DatabasePaths {
        static_database: root.join("static-index.sqlite"),
        save_database: root.join("save-index.sqlite"),
    })
}

fn config_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let mut root = app.path().app_config_dir().map_err(|error| {
        format!("Could not resolve local config folder: {error}")
    })?;
    root.push("settings.json");
    Ok(root)
}

fn save_listing_root(path: &Path) -> PathBuf {
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("saves"))
    {
        return path.to_path_buf();
    }
    path.parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| path.to_path_buf())
}

fn to_message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            index_paths,
            search_craft,
            refresh_save,
            diagnose_craft,
            app_environment,
            load_config,
            save_config,
            list_saves_near,
            list_craftables
        ])
        .run(tauri::generate_context!())
        .expect("error while running Soulash 2 Companion");
}
