use crate::error::{AppError, AppResult};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[cfg(feature = "sqlite-inspection")]
const STATIC_INDEX_SCHEMA_VERSION: i64 = 2;
const MAX_RAW_ENTITY_SCALAR_FIELDS: usize = 64;

#[derive(Debug, Clone, Serialize)]
pub struct StaticSearchReport {
    pub status: &'static str,
    pub query: String,
    pub searched_files: usize,
    pub indexed_entities: usize,
    pub results: Vec<StaticSearchResult>,
    pub warnings: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct StaticSearchOptions {
    pub kind: Option<StaticSearchKind>,
    pub craftable_only: bool,
    pub producer_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticSearchKind {
    Skill,
    Item,
    Recipe,
}

impl StaticSearchKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "skill" | "skills" => Some(Self::Skill),
            "item" | "items" => Some(Self::Item),
            "recipe" | "recipes" | "craftable" | "craftables" => Some(Self::Recipe),
            _ => None,
        }
    }

    #[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
    fn as_str(self) -> &'static str {
        match self {
            Self::Skill => "skill",
            Self::Item => "item",
            Self::Recipe => "recipe",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StaticIndexReport {
    pub status: &'static str,
    pub schema_version: i64,
    pub database_path: PathBuf,
    pub source_root: PathBuf,
    pub searched_files: usize,
    pub indexed_entities: usize,
    pub warnings: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StaticIndexStatsReport {
    pub status: &'static str,
    pub schema_version: i64,
    pub database_path: PathBuf,
    pub sources: usize,
    pub source_files: usize,
    pub static_entities: usize,
    pub static_skills: usize,
    pub static_items: usize,
    pub static_recipes: usize,
    pub static_references: usize,
    pub resolved_references: usize,
    pub unresolved_references: usize,
    pub import_warnings: usize,
    pub duplicate_id_warnings: usize,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftableCatalogReport {
    pub status: &'static str,
    pub database_path: PathBuf,
    pub total_items: usize,
    pub categories: Vec<CraftableCategorySummary>,
    pub skills: Vec<CraftableSkillSummary>,
    pub items: Vec<CraftableCatalogItem>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftableCategorySummary {
    pub category: String,
    pub item_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftableSkillSummary {
    pub skill_id: String,
    pub item_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftableCatalogItem {
    pub item_id: String,
    pub item_name: Option<String>,
    pub category: String,
    pub skill_id: Option<String>,
    pub required_level: Option<i64>,
    pub craft_time: Option<i64>,
    pub tool_count: usize,
    pub resource_count: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct StaticIndexSource {
    pub root: PathBuf,
    pub kind: String,
    pub priority_status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StaticSearchResult {
    pub entity_id: String,
    pub display_name: Option<String>,
    pub entity_kind: String,
    pub source_file: PathBuf,
    pub json_path: String,
    pub match_fields: Vec<String>,
    pub semantic: StaticSearchSemantic,
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct StaticSearchSemantic {
    pub is_skill: bool,
    pub is_item: bool,
    pub is_recipe: bool,
    pub has_craftable: Option<bool>,
    pub has_producer: Option<bool>,
    pub craft_time: Option<i64>,
    pub tool_count: Option<usize>,
    pub resource_count: Option<usize>,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct StaticEntity {
    source_index: usize,
    entity_id: String,
    display_name: Option<String>,
    entity_kind: String,
    source_file: PathBuf,
    json_path: String,
    raw_json: String,
    references: Vec<StaticReference>,
    semantic: StaticSemanticRecord,
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct StaticSemanticRecord {
    skill: Option<StaticSkillRecord>,
    item: Option<StaticItemRecord>,
    recipe: Option<StaticRecipeRecord>,
    recipe_requirements: Vec<StaticRecipeRequirementRecord>,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct StaticSkillRecord {
    skill_id: String,
    name: Option<String>,
    status: &'static str,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct StaticItemRecord {
    item_id: String,
    name: Option<String>,
    has_craftable: bool,
    has_producer: bool,
    status: &'static str,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct StaticRecipeRecord {
    recipe_id: String,
    craft_time: Option<i64>,
    tool_count: usize,
    resource_count: Option<usize>,
    status: &'static str,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct StaticRecipeRequirementRecord {
    recipe_id: String,
    skill_id: String,
    required_level: Option<i64>,
    status: &'static str,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct StaticReference {
    field_path: String,
    target_id: String,
    reference_kind: String,
    status: &'static str,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct StaticSourceFile {
    source_index: usize,
    relative_path: PathBuf,
    sha256: String,
    size: u64,
    modified_unix_seconds: Option<u64>,
}

pub fn search_static_entities(root: &Path, query: &str) -> AppResult<StaticSearchReport> {
    search_static_entities_with_options(root, query, &StaticSearchOptions::default())
}

pub fn search_static_entities_with_options(
    root: &Path,
    query: &str,
    options: &StaticSearchOptions,
) -> AppResult<StaticSearchReport> {
    let loaded = load_static_entities(root)?;
    let normalized_query = normalize_search_text(query);
    let mut results = loaded
        .entities
        .iter()
        .filter_map(|entity| match_entity(entity, &normalized_query))
        .filter(|result| result_matches_options(result, options))
        .collect::<Vec<_>>();
    results.sort_by(|left, right| {
        left.display_name
            .cmp(&right.display_name)
            .then_with(|| left.entity_id.cmp(&right.entity_id))
    });

    Ok(StaticSearchReport {
        status: if results.is_empty() { "not_found" } else { "matches_found" },
        query: query.to_owned(),
        searched_files: loaded.searched_files,
        indexed_entities: loaded.entities.len(),
        results,
        warnings: loaded.warnings,
        note: "Results based only on inspected static JSON; recipes, mods, and crafting are still unresolved.".to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
pub fn search_static_entities_in_sqlite(
    database_path: &Path,
    query: &str,
) -> AppResult<StaticSearchReport> {
    search_static_entities_in_sqlite_with_options(
        database_path,
        query,
        &StaticSearchOptions::default(),
    )
}

#[cfg(feature = "sqlite-inspection")]
pub fn static_index_stats(database_path: &Path) -> AppResult<StaticIndexStatsReport> {
    let connection = open_static_index(database_path)?;
    let schema_version = checked_schema_version(&connection, database_path)?;
    Ok(StaticIndexStatsReport {
        status: "ok",
        schema_version,
        database_path: database_path.to_path_buf(),
        sources: table_count(&connection, database_path, "sources")?,
        source_files: table_count(&connection, database_path, "source_files")?,
        static_entities: table_count(&connection, database_path, "static_entities")?,
        static_skills: table_count(&connection, database_path, "static_skills")?,
        static_items: table_count(&connection, database_path, "static_items")?,
        static_recipes: table_count(&connection, database_path, "static_recipes")?,
        static_references: table_count(&connection, database_path, "static_references")?,
        resolved_references: reference_status_count(&connection, database_path, "resolved_candidate")?,
        unresolved_references: reference_status_count(&connection, database_path, "unresolved_candidate")?,
        import_warnings: table_count(&connection, database_path, "import_warnings")?,
        duplicate_id_warnings: duplicate_warning_count(&connection, database_path)?,
        note: "Static SQLite index stats; counts remain candidates until mod merge and final semantics are confirmed.".to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
pub fn craftable_catalog(database_path: &Path) -> AppResult<CraftableCatalogReport> {
    let connection = open_static_index(database_path)?;
    checked_schema_version(&connection, database_path)?;
    let items = load_craftable_catalog_items(&connection, database_path)?;
    let categories = summarize_catalog_categories(&items);
    let skills = summarize_catalog_skills(&items);
    Ok(CraftableCatalogReport {
        status: if items.is_empty() { "empty" } else { "ok" },
        database_path: database_path.to_path_buf(),
        total_items: items.len(),
        categories,
        skills,
        items,
        note: "Static craftable catalog; categories and requirements remain subject to mod priority/merge.".to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
pub fn craftable_catalog_for_save(
    static_database_path: &Path,
    save_database_path: &Path,
) -> AppResult<CraftableCatalogReport> {
    let connection = open_static_index(static_database_path)?;
    checked_schema_version(&connection, static_database_path)?;
    if !save_database_path.exists() {
        return Ok(empty_save_catalog(
            static_database_path,
            "Available catalog is empty: no save index exists yet. Index a save to calculate actionable recipes.",
        ));
    }
    attach_save_index(&connection, static_database_path, save_database_path)?;
    if !save_catalog_tables_available(&connection, static_database_path)? {
        return Ok(empty_save_catalog(
            static_database_path,
            "Available catalog is empty: the save index is old or incomplete. Reindex or sync the save.",
        ));
    }
    let items = load_available_craftable_catalog_items(&connection, static_database_path)?;
    let categories = summarize_catalog_categories(&items);
    let skills = summarize_catalog_skills(&items);
    Ok(CraftableCatalogReport {
        status: if items.is_empty() { "empty" } else { "ok" },
        database_path: static_database_path.to_path_buf(),
        total_items: items.len(),
        categories,
        skills,
        items,
        note: "Catalog of craftables available in the save: filters to actionable known NPCs and sorts by required level descending.".to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
fn empty_save_catalog(static_database_path: &Path, note: &str) -> CraftableCatalogReport {
    CraftableCatalogReport {
        status: "empty",
        database_path: static_database_path.to_path_buf(),
        total_items: 0,
        categories: Vec::new(),
        skills: Vec::new(),
        items: Vec::new(),
        note: note.to_owned(),
    }
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn craftable_catalog(database_path: &Path) -> AppResult<CraftableCatalogReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include the SQLite craftable catalog.",
        "The sqlite-inspection feature is disabled.",
        Some(database_path),
        "Build with the default sqlite-inspection feature to read the catalog.",
    ))
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn craftable_catalog_for_save(
    static_database_path: &Path,
    _save_database_path: &Path,
) -> AppResult<CraftableCatalogReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include the SQLite craftable catalog.",
        "The sqlite-inspection feature is disabled.",
        Some(static_database_path),
        "Build with the default sqlite-inspection feature to read the catalog.",
    ))
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn static_index_stats(database_path: &Path) -> AppResult<StaticIndexStatsReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include SQLite stats.",
        "The sqlite-inspection feature is disabled.",
        Some(database_path),
        "Build with the default sqlite-inspection feature to read stats.",
    ))
}

#[cfg(feature = "sqlite-inspection")]
pub fn search_static_entities_in_sqlite_with_options(
    database_path: &Path,
    query: &str,
    options: &StaticSearchOptions,
) -> AppResult<StaticSearchReport> {
    use rusqlite::params;

    let connection = open_static_index(database_path)?;
    checked_schema_version(&connection, database_path)?;

    let normalized_query = format!("%{}%", normalize_search_text(query));
    let searched_files: usize = connection
        .query_row("SELECT count(*) FROM source_files", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|error| sqlite_error(database_path, error))?
        as usize;
    let indexed_entities: usize = connection
        .query_row("SELECT count(*) FROM static_entities", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|error| sqlite_error(database_path, error))?
        as usize;
    let warnings = load_import_warnings(&connection, database_path)?;

    let mut statement = connection
        .prepare(
            "SELECT e.entity_id, e.display_name, e.entity_kind, f.relative_path, e.json_path,
                    CASE WHEN e.search_entity_id LIKE ?1 THEN 1 ELSE 0 END AS id_match,
                    CASE WHEN e.search_display_name IS NOT NULL AND e.search_display_name LIKE ?1 THEN 1 ELSE 0 END AS name_match,
                    e.status,
                    CASE WHEN sk.id IS NOT NULL THEN 1 ELSE 0 END AS is_skill,
                    CASE WHEN it.id IS NOT NULL THEN 1 ELSE 0 END AS is_item,
                    CASE WHEN r.id IS NOT NULL THEN 1 ELSE 0 END AS is_recipe,
                    it.has_craftable,
                    it.has_producer,
                    r.craft_time,
                    r.tool_count,
                    r.resource_count
             FROM static_entities e
             JOIN source_files f ON f.id = e.source_file_id
             LEFT JOIN static_skills sk ON sk.static_entity_id = e.id
             LEFT JOIN static_items it ON it.static_entity_id = e.id
             LEFT JOIN static_recipes r ON r.static_entity_id = e.id
                 WHERE (e.search_entity_id LIKE ?1
                    OR (e.search_display_name IS NOT NULL AND e.search_display_name LIKE ?1))
                   AND (?2 IS NULL
                        OR (?2 = 'skill' AND sk.id IS NOT NULL)
                        OR (?2 = 'item' AND it.id IS NOT NULL)
                        OR (?2 = 'recipe' AND r.id IS NOT NULL))
                   AND f.relative_path NOT LIKE 'translations/%'
                   AND f.relative_path NOT LIKE 'translations\\%'
                   AND (?3 = 0 OR it.has_craftable = 1)
                   AND (?4 = 0 OR it.has_producer = 1)
             ORDER BY e.display_name, e.entity_id
             LIMIT 500",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map(
            params![
                normalized_query,
                options.kind.map(StaticSearchKind::as_str),
                i64::from(options.craftable_only),
                i64::from(options.producer_only)
            ],
            |row| {
                let mut match_fields = Vec::new();
                if row.get::<_, i64>(5)? == 1 {
                    match_fields.push("id".to_owned());
                }
                if row.get::<_, i64>(6)? == 1 {
                    match_fields.push("name".to_owned());
                }
                let status = row.get::<_, String>(7)?;
                Ok(StaticSearchResult {
                    entity_id: row.get(0)?,
                    display_name: row.get(1)?,
                    entity_kind: row.get(2)?,
                    source_file: PathBuf::from(row.get::<_, String>(3)?),
                    json_path: row.get(4)?,
                    match_fields,
                    semantic: StaticSearchSemantic {
                        is_skill: row.get::<_, i64>(8)? == 1,
                        is_item: row.get::<_, i64>(9)? == 1,
                        is_recipe: row.get::<_, i64>(10)? == 1,
                        has_craftable: row.get::<_, Option<i64>>(11)?.map(|value| value != 0),
                        has_producer: row.get::<_, Option<i64>>(12)?.map(|value| value != 0),
                        craft_time: row.get(13)?,
                        tool_count: row.get::<_, Option<i64>>(14)?.map(|value| value as usize),
                        resource_count: row.get::<_, Option<i64>>(15)?.map(|value| value as usize),
                    },
                    status,
                })
            },
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut results = Vec::new();
    for row in rows {
        results.push(row.map_err(|error| sqlite_error(database_path, error))?);
    }

    Ok(StaticSearchReport {
        status: if results.is_empty() { "not_found" } else { "matches_found" },
        query: query.to_owned(),
        searched_files,
        indexed_entities,
        results,
        warnings,
        note: "Results read from the static SQLite index; mods, recipes, and crafting remain unresolved.".to_owned(),
    })
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn search_static_entities_in_sqlite(
    database_path: &Path,
    _query: &str,
) -> AppResult<StaticSearchReport> {
    search_static_entities_in_sqlite_with_options(
        database_path,
        _query,
        &StaticSearchOptions::default(),
    )
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn search_static_entities_in_sqlite_with_options(
    database_path: &Path,
    _query: &str,
    _options: &StaticSearchOptions,
) -> AppResult<StaticSearchReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include SQLite search.",
        "The sqlite-inspection feature is disabled.",
        Some(database_path),
        "Compila con la feature predeterminada sqlite-inspection o busca sin --database.",
    ))
}

#[cfg(feature = "sqlite-inspection")]
pub fn index_static_entities_to_sqlite(
    root: &Path,
    database_path: &Path,
) -> AppResult<StaticIndexReport> {
    index_static_sources_to_sqlite(
        &[StaticIndexSource {
            root: root.to_path_buf(),
            kind: "core".to_owned(),
            priority_status: "confirmed_single_core".to_owned(),
        }],
        database_path,
    )
}

#[cfg(feature = "sqlite-inspection")]
pub fn index_static_sources_to_sqlite(
    sources: &[StaticIndexSource],
    database_path: &Path,
) -> AppResult<StaticIndexReport> {
    use rusqlite::{params, Connection};

    let loaded = load_static_sources(sources)?;
    if let Some(parent) = database_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| AppError::io("create the SQLite index folder", parent, error))?;
    }
    let mut connection = Connection::open(database_path).map_err(|error| {
        AppError::new(
            "sqlite_open_failed",
            "Could not open the SQLite index.",
            error.to_string(),
            Some(database_path),
            "Comprueba permisos de escritura y vuelve a indexar.",
        )
    })?;
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             BEGIN IMMEDIATE;
             DROP TABLE IF EXISTS import_warnings;
             DROP TABLE IF EXISTS static_recipes;
             DROP TABLE IF EXISTS static_recipe_requirements;
             DROP TABLE IF EXISTS static_items;
             DROP TABLE IF EXISTS static_skills;
             DROP TABLE IF EXISTS static_references;
             DROP TABLE IF EXISTS static_entities;
             DROP TABLE IF EXISTS source_files;
             DROP TABLE IF EXISTS sources;
             CREATE TABLE sources (
                 id INTEGER PRIMARY KEY,
                 kind TEXT NOT NULL,
                 root_path TEXT NOT NULL,
                 priority_status TEXT NOT NULL
             );
             CREATE TABLE source_files (
                 id INTEGER PRIMARY KEY,
                 source_id INTEGER NOT NULL REFERENCES sources(id),
                 relative_path TEXT NOT NULL,
                 file_kind TEXT NOT NULL,
                 sha256 TEXT NOT NULL,
                 size INTEGER NOT NULL,
                 modified_unix_seconds INTEGER
             );
             CREATE TABLE static_entities (
                 id INTEGER PRIMARY KEY,
                 source_file_id INTEGER NOT NULL REFERENCES source_files(id),
                 entity_id TEXT NOT NULL,
                 display_name TEXT,
                 search_entity_id TEXT NOT NULL,
                 search_display_name TEXT,
                 entity_kind TEXT NOT NULL,
                 json_path TEXT NOT NULL,
                 raw_json TEXT NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE TABLE static_references (
                 id INTEGER PRIMARY KEY,
                 static_entity_id INTEGER NOT NULL REFERENCES static_entities(id),
                 field_path TEXT NOT NULL,
                 target_id TEXT NOT NULL,
                 reference_kind TEXT NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE TABLE static_skills (
                 id INTEGER PRIMARY KEY,
                 static_entity_id INTEGER NOT NULL REFERENCES static_entities(id),
                 skill_id TEXT NOT NULL,
                 name TEXT,
                 status TEXT NOT NULL
             );
             CREATE TABLE static_items (
                 id INTEGER PRIMARY KEY,
                 static_entity_id INTEGER NOT NULL REFERENCES static_entities(id),
                 item_id TEXT NOT NULL,
                 name TEXT,
                 has_craftable INTEGER NOT NULL,
                 has_producer INTEGER NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE TABLE static_recipes (
                 id INTEGER PRIMARY KEY,
                 static_entity_id INTEGER NOT NULL REFERENCES static_entities(id),
                 recipe_id TEXT NOT NULL,
                 craft_time INTEGER,
                 tool_count INTEGER NOT NULL,
                 resource_count INTEGER,
                 status TEXT NOT NULL
             );
             CREATE TABLE static_recipe_requirements (
                 id INTEGER PRIMARY KEY,
                 static_entity_id INTEGER NOT NULL REFERENCES static_entities(id),
                 recipe_id TEXT NOT NULL,
                 skill_id TEXT NOT NULL,
                 required_level INTEGER,
                 status TEXT NOT NULL
             );
             CREATE TABLE import_warnings (
                 id INTEGER PRIMARY KEY,
                 message TEXT NOT NULL
             );
             CREATE INDEX idx_static_entities_search_entity_id ON static_entities(search_entity_id);
             CREATE INDEX idx_static_entities_search_display_name ON static_entities(search_display_name);
             CREATE INDEX idx_static_references_target_id ON static_references(target_id);
             CREATE INDEX idx_static_skills_skill_id ON static_skills(skill_id);
             CREATE INDEX idx_static_items_item_id ON static_items(item_id);
             CREATE INDEX idx_static_recipes_recipe_id ON static_recipes(recipe_id);
             CREATE INDEX idx_static_recipe_requirements_recipe_id ON static_recipe_requirements(recipe_id);
             PRAGMA user_version = 2;
             COMMIT;",
        )
        .map_err(|error| sqlite_error(database_path, error))?;

    let transaction = connection
        .transaction()
        .map_err(|error| sqlite_error(database_path, error))?;
    let entity_ids = entity_id_set(&loaded.entities);
    let mut import_warnings = loaded.warnings.clone();
    import_warnings.extend(duplicate_entity_warnings(&loaded.entities));
    for (index, source) in loaded.sources.iter().enumerate() {
        transaction
            .execute(
                "INSERT INTO sources (id, kind, root_path, priority_status) VALUES (?1, ?2, ?3, ?4)",
                params![
                    index as i64 + 1,
                    source.kind,
                    source.root.display().to_string(),
                    source.priority_status
                ],
            )
            .map_err(|error| sqlite_error(database_path, error))?;
    }

    let mut file_ids = std::collections::BTreeMap::new();
    for (index, file) in loaded.json_files.iter().enumerate() {
        let file_id = index as i64 + 1;
        transaction
            .execute(
                "INSERT INTO source_files (id, source_id, relative_path, file_kind, sha256, size, modified_unix_seconds) VALUES (?1, ?2, ?3, 'json', ?4, ?5, ?6)",
                params![
                    file_id,
                    file.source_index as i64 + 1,
                    path_to_index_string(&file.relative_path),
                    file.sha256,
                    file.size as i64,
                    file.modified_unix_seconds.map(|value| value as i64)
                ],
            )
            .map_err(|error| sqlite_error(database_path, error))?;
        file_ids.insert((file.source_index, file.relative_path.clone()), file_id);
    }

    for entity in &loaded.entities {
        let source_file_id = *file_ids
            .get(&(entity.source_index, entity.source_file.clone()))
            .ok_or_else(|| {
                AppError::new(
                    "static_index_missing_source_file",
                    "A static entity has no registered source file.",
                    entity.source_file.display().to_string(),
                    Some(database_path),
                    "Retry a full index rebuild.",
                )
            })?;
        transaction
            .execute(
                "INSERT INTO static_entities (source_file_id, entity_id, display_name, search_entity_id, search_display_name, entity_kind, json_path, raw_json, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'candidate_unconfirmed')",
                params![
                    source_file_id,
                    entity.entity_id,
                    entity.display_name,
                    normalize_search_text(&entity.entity_id),
                    entity.display_name.as_deref().map(normalize_search_text),
                    entity.entity_kind,
                    entity.json_path,
                    entity.raw_json
                ],
            )
            .map_err(|error| sqlite_error(database_path, error))?;
        let static_entity_id = transaction.last_insert_rowid();
        for reference in &entity.references {
            let reference_status = if entity_ids.contains(&reference.target_id) {
                "resolved_candidate"
            } else {
                reference.status
            };
            transaction
                .execute(
                    "INSERT INTO static_references (static_entity_id, field_path, target_id, reference_kind, status) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        static_entity_id,
                        reference.field_path,
                        reference.target_id,
                        reference.reference_kind,
                        reference_status
                    ],
                )
                .map_err(|error| sqlite_error(database_path, error))?;
        }
        if let Some(skill) = &entity.semantic.skill {
            transaction
                .execute(
                    "INSERT INTO static_skills (static_entity_id, skill_id, name, status) VALUES (?1, ?2, ?3, ?4)",
                    params![static_entity_id, skill.skill_id, skill.name, skill.status],
                )
                .map_err(|error| sqlite_error(database_path, error))?;
        }
        if let Some(item) = &entity.semantic.item {
            transaction
                .execute(
                    "INSERT INTO static_items (static_entity_id, item_id, name, has_craftable, has_producer, status) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        static_entity_id,
                        item.item_id,
                        item.name,
                        i64::from(item.has_craftable),
                        i64::from(item.has_producer),
                        item.status
                    ],
                )
                .map_err(|error| sqlite_error(database_path, error))?;
        }
        if let Some(recipe) = &entity.semantic.recipe {
            transaction
                .execute(
                    "INSERT INTO static_recipes (static_entity_id, recipe_id, craft_time, tool_count, resource_count, status) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        static_entity_id,
                        recipe.recipe_id,
                        recipe.craft_time,
                        recipe.tool_count as i64,
                        recipe.resource_count.map(|value| value as i64),
                        recipe.status
                    ],
                )
                .map_err(|error| sqlite_error(database_path, error))?;
        }
        for requirement in &entity.semantic.recipe_requirements {
            transaction
                .execute(
                    "INSERT INTO static_recipe_requirements (static_entity_id, recipe_id, skill_id, required_level, status) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        static_entity_id,
                        requirement.recipe_id,
                        requirement.skill_id,
                        requirement.required_level,
                        requirement.status
                    ],
                )
                .map_err(|error| sqlite_error(database_path, error))?;
        }
    }
    for warning in &import_warnings {
        transaction
            .execute(
                "INSERT INTO import_warnings (message) VALUES (?1)",
                params![warning],
            )
            .map_err(|error| sqlite_error(database_path, error))?;
    }
    transaction
        .commit()
        .map_err(|error| sqlite_error(database_path, error))?;

    Ok(StaticIndexReport {
        status: "indexed",
        schema_version: STATIC_INDEX_SCHEMA_VERSION,
        database_path: database_path.to_path_buf(),
        source_root: loaded
            .sources
            .first()
            .map(|source| source.root.clone())
            .unwrap_or_default(),
        searched_files: loaded.searched_files,
        indexed_entities: loaded.entities.len(),
        warnings: import_warnings,
        note: "SQLite index rebuilt from static JSON; mods, merge, and crafting remain pending."
            .to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
fn entity_id_set(entities: &[StaticEntity]) -> std::collections::BTreeSet<String> {
    entities
        .iter()
        .map(|entity| entity.entity_id.clone())
        .collect()
}

#[cfg(feature = "sqlite-inspection")]
fn duplicate_entity_warnings(entities: &[StaticEntity]) -> Vec<String> {
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for entity in entities {
        *counts.entry(&entity.entity_id).or_default() += 1;
    }
    counts
        .into_iter()
        .filter(|(_entity_id, count)| *count > 1)
        .map(|(entity_id, count)| {
            format!("duplicate static entity id candidate: {entity_id} ({count} occurrences)")
        })
        .collect()
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn index_static_entities_to_sqlite(
    _root: &Path,
    database_path: &Path,
) -> AppResult<StaticIndexReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include SQLite indexing.",
        "The sqlite-inspection feature is disabled.",
        Some(database_path),
        "Build with the default sqlite-inspection feature to create indexes.",
    ))
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn index_static_sources_to_sqlite(
    _sources: &[StaticIndexSource],
    database_path: &Path,
) -> AppResult<StaticIndexReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include SQLite indexing.",
        "The sqlite-inspection feature is disabled.",
        Some(database_path),
        "Build with the default sqlite-inspection feature to create indexes.",
    ))
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct LoadedStaticEntities {
    sources: Vec<StaticIndexSource>,
    json_files: Vec<StaticSourceFile>,
    searched_files: usize,
    entities: Vec<StaticEntity>,
    warnings: Vec<String>,
}

fn load_static_entities(root: &Path) -> AppResult<LoadedStaticEntities> {
    load_static_sources(&[StaticIndexSource {
        root: root.to_path_buf(),
        kind: "core".to_owned(),
        priority_status: "confirmed_single_core".to_owned(),
    }])
}

fn load_static_sources(sources: &[StaticIndexSource]) -> AppResult<LoadedStaticEntities> {
    let mut loaded_sources = Vec::new();
    let mut all_json_files = Vec::new();
    let mut all_entities = Vec::new();
    let mut warnings = Vec::new();

    for source in sources {
        let source_index = loaded_sources.len();
        let canonical = source
            .root
            .canonicalize()
            .map_err(|error| AppError::io("open static data", &source.root, error))?;
        if !canonical.is_dir() {
            return Err(AppError::invalid_path(
                &source.root,
                "Expected a static data folder.",
            ));
        }
        loaded_sources.push(StaticIndexSource {
            root: canonical.clone(),
            kind: source.kind.clone(),
            priority_status: source.priority_status.clone(),
        });

        let mut json_files = Vec::new();
        collect_json_files(&canonical, &mut json_files)?;
        json_files.sort();

        for file in &json_files {
            match read_json(file).and_then(|value| {
                let relative = file.strip_prefix(&canonical).unwrap_or(file).to_path_buf();
                if !is_translation_path(&relative) {
                    collect_entities_from_json(&value, source_index, &relative, &mut all_entities);
                }
                Ok(())
            }) {
                Ok(()) => {}
                Err(error) => warnings.push(error.to_string()),
            }
        }

        let mut relative_json_files = Vec::new();
        for file in json_files {
            let relative_path = file.strip_prefix(&canonical).unwrap_or(&file).to_path_buf();
            match source_file_metadata(&file, source_index, relative_path) {
                Ok(source_file) => relative_json_files.push(source_file),
                Err(error) => warnings.push(error.to_string()),
            }
        }
        all_json_files.extend(relative_json_files);
    }

    let searched_files = all_json_files.len();

    Ok(LoadedStaticEntities {
        sources: loaded_sources,
        searched_files,
        json_files: all_json_files,
        entities: all_entities,
        warnings,
    })
}

fn source_file_metadata(
    path: &Path,
    source_index: usize,
    relative_path: PathBuf,
) -> AppResult<StaticSourceFile> {
    let metadata =
        fs::metadata(path).map_err(|error| AppError::io("query static JSON", path, error))?;
    Ok(StaticSourceFile {
        source_index,
        relative_path,
        sha256: hash_file(path)?,
        size: metadata.len(),
        modified_unix_seconds: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs()),
    })
}

fn hash_file(path: &Path) -> AppResult<String> {
    let mut reader = BufReader::new(
        File::open(path).map_err(|error| AppError::io("open static JSON", path, error))?,
    );
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| AppError::io("hash static JSON", path, error))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(feature = "sqlite-inspection")]
fn sqlite_error(path: &Path, error: rusqlite::Error) -> AppError {
    AppError::new(
        "sqlite_index_error",
        "Could not update the SQLite index.",
        error.to_string(),
        Some(path),
        "Delete the incomplete index and index again.",
    )
}

#[cfg(feature = "sqlite-inspection")]
fn open_static_index(path: &Path) -> AppResult<rusqlite::Connection> {
    rusqlite::Connection::open(path).map_err(|error| {
        AppError::new(
            "sqlite_open_failed",
            "Could not open the SQLite index.",
            error.to_string(),
            Some(path),
            "Ejecuta index-core y vuelve a intentarlo.",
        )
    })
}

#[cfg(feature = "sqlite-inspection")]
fn attach_save_index(
    connection: &rusqlite::Connection,
    static_database_path: &Path,
    save_database_path: &Path,
) -> AppResult<()> {
    connection
        .execute(
            "ATTACH DATABASE ?1 AS save_db",
            [save_database_path.display().to_string()],
        )
        .map_err(|error| sqlite_error(static_database_path, error))?;
    Ok(())
}

#[cfg(feature = "sqlite-inspection")]
fn save_catalog_tables_available(
    connection: &rusqlite::Connection,
    static_database_path: &Path,
) -> AppResult<bool> {
    for table in [
        "saves",
        "known_npcs",
        "npc_skills",
        "npc_craft_milestones",
        "npc_crafter_recipes",
    ] {
        let present: i64 = connection
            .query_row(
                "SELECT count(*) FROM save_db.sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .map_err(|error| sqlite_error(static_database_path, error))?;
        if present == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(feature = "sqlite-inspection")]
fn checked_schema_version(connection: &rusqlite::Connection, path: &Path) -> AppResult<i64> {
    let schema_version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| sqlite_error(path, error))?;
    if schema_version != STATIC_INDEX_SCHEMA_VERSION {
        return Err(AppError::new(
            "sqlite_schema_version_unsupported",
            "The SQLite index version is not compatible.",
            format!("Found version: {schema_version}; expected: {STATIC_INDEX_SCHEMA_VERSION}."),
            Some(path),
            "Rebuild the index with index-core.",
        ));
    }
    Ok(schema_version)
}

#[cfg(feature = "sqlite-inspection")]
fn table_count(connection: &rusqlite::Connection, path: &Path, table: &str) -> AppResult<usize> {
    let sql = format!("SELECT count(*) FROM {table}");
    let count: i64 = connection
        .query_row(&sql, [], |row| row.get(0))
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn reference_status_count(
    connection: &rusqlite::Connection,
    path: &Path,
    status: &str,
) -> AppResult<usize> {
    let count: i64 = connection
        .query_row(
            "SELECT count(*) FROM static_references WHERE status = ?1",
            [status],
            |row| row.get(0),
        )
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn duplicate_warning_count(connection: &rusqlite::Connection, path: &Path) -> AppResult<usize> {
    let count: i64 = connection
        .query_row(
            "SELECT count(*) FROM import_warnings WHERE message LIKE 'duplicate static entity id candidate:%'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn load_import_warnings(
    connection: &rusqlite::Connection,
    database_path: &Path,
) -> AppResult<Vec<String>> {
    let mut statement = connection
        .prepare("SELECT message FROM import_warnings ORDER BY id LIMIT 100")
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut warnings = Vec::new();
    for row in rows {
        warnings.push(row.map_err(|error| sqlite_error(database_path, error))?);
    }
    Ok(warnings)
}

#[cfg(feature = "sqlite-inspection")]
fn load_craftable_catalog_items(
    connection: &rusqlite::Connection,
    database_path: &Path,
) -> AppResult<Vec<CraftableCatalogItem>> {
    let mut statement = connection
        .prepare(
            "SELECT i.item_id,
                    i.name,
                    COALESCE(req.skill_id, 'unknown') AS skill_id,
                    req.required_level,
                    r.craft_time,
                    r.tool_count,
                    r.resource_count
             FROM static_items i
             JOIN static_recipes r ON r.static_entity_id = i.static_entity_id
                         JOIN static_entities e ON e.id = i.static_entity_id
                         JOIN source_files f ON f.id = e.source_file_id
             LEFT JOIN static_recipe_requirements req ON req.recipe_id = r.recipe_id
             WHERE i.has_craftable = 1
                             AND f.relative_path NOT LIKE 'translations/%'
                             AND f.relative_path NOT LIKE 'translations\\%'
                             AND EXISTS (
                                     SELECT 1 FROM static_references component
                                     WHERE component.static_entity_id = i.static_entity_id
                                         AND component.reference_kind = 'components'
                                         AND component.target_id = 'item'
                             )
             ORDER BY req.required_level DESC NULLS LAST, i.name, i.item_id
             LIMIT 5000",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([], |row| {
            let item_id = row.get::<_, String>(0)?;
            let item_name = row.get::<_, Option<String>>(1)?;
            let skill_id = row
                .get::<_, Option<String>>(2)?
                .filter(|value| value != "unknown");
            Ok(CraftableCatalogItem {
                category: catalog_category(skill_id.as_deref(), item_name.as_deref(), &item_id),
                item_id,
                item_name,
                skill_id,
                required_level: row.get(3)?,
                craft_time: row.get(4)?,
                tool_count: row.get::<_, i64>(5)? as usize,
                resource_count: row.get::<_, Option<i64>>(6)?.map(|value| value as usize),
            })
        })
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut seen = std::collections::BTreeSet::<String>::new();
    let mut deduplicated = Vec::new();
    for row in rows {
        let item = row.map_err(|error| sqlite_error(database_path, error))?;
        if seen.insert(item.item_id.clone()) {
            deduplicated.push(item);
        }
    }
    Ok(deduplicated)
}

#[cfg(feature = "sqlite-inspection")]
fn load_available_craftable_catalog_items(
    connection: &rusqlite::Connection,
    database_path: &Path,
) -> AppResult<Vec<CraftableCatalogItem>> {
    let mut statement = connection
        .prepare(
            "SELECT i.item_id,
                    i.name,
                    COALESCE(req.skill_id, 'unknown') AS skill_id,
                    req.required_level,
                    r.craft_time,
                    r.tool_count,
                    r.resource_count
             FROM static_items i
             JOIN static_recipes r ON r.static_entity_id = i.static_entity_id
             JOIN static_entities e ON e.id = i.static_entity_id
             JOIN source_files f ON f.id = e.source_file_id
             LEFT JOIN static_recipe_requirements req ON req.recipe_id = r.recipe_id
             WHERE i.has_craftable = 1
               AND f.relative_path NOT LIKE 'translations/%'
               AND f.relative_path NOT LIKE 'translations\\%'
               AND EXISTS (
                   SELECT 1 FROM static_references component
                   WHERE component.static_entity_id = i.static_entity_id
                     AND component.reference_kind = 'components'
                     AND component.target_id = 'item'
               )
               AND (
                   EXISTS (
                       SELECT 1
                       FROM save_db.known_npcs npc
                       JOIN save_db.npc_crafter_recipes crafter ON crafter.npc_id = npc.id
                       WHERE npc.save_id = (SELECT max(id) FROM save_db.saves)
                         AND (
                             lower(crafter.recipe_id) = lower(r.recipe_id)
                             OR lower(crafter.recipe_id) = lower(i.item_id)
                         )
                   )
                   OR EXISTS (
                       SELECT 1
                       FROM save_db.known_npcs npc
                       WHERE npc.save_id = (SELECT max(id) FROM save_db.saves)
                         AND npc.has_crafter = 1
                         AND EXISTS (
                             SELECT 1
                             FROM static_recipe_requirements req_any
                             WHERE req_any.recipe_id = r.recipe_id
                         )
                         AND NOT EXISTS (
                             SELECT 1
                             FROM static_recipe_requirements req_missing
                             WHERE req_missing.recipe_id = r.recipe_id
                               AND NOT EXISTS (
                                   SELECT 1
                                   FROM save_db.npc_skills npc_skill
                                   WHERE npc_skill.npc_id = npc.id
                                     AND npc_skill.skill_id = req_missing.skill_id
                                     AND (
                                         req_missing.required_level IS NULL
                                         OR npc_skill.current_level >= req_missing.required_level
                                     )
                               )
                         )
                         AND EXISTS (
                             SELECT 1
                             FROM static_recipe_requirements req_milestone
                             JOIN static_entities milestone ON milestone.id = req_milestone.static_entity_id
                             JOIN save_db.npc_craft_milestones npc_milestone ON npc_milestone.npc_id = npc.id
                             WHERE req_milestone.recipe_id = r.recipe_id
                               AND lower(npc_milestone.milestone_id) = lower(milestone.entity_id)
                         )
                   )
               )
             ORDER BY req.required_level DESC NULLS LAST, i.name, i.item_id
             LIMIT 5000",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([], |row| {
            let item_id = row.get::<_, String>(0)?;
            let item_name = row.get::<_, Option<String>>(1)?;
            let skill_id = row
                .get::<_, Option<String>>(2)?
                .filter(|value| value != "unknown");
            Ok(CraftableCatalogItem {
                category: catalog_category(skill_id.as_deref(), item_name.as_deref(), &item_id),
                item_id,
                item_name,
                skill_id,
                required_level: row.get(3)?,
                craft_time: row.get(4)?,
                tool_count: row.get::<_, i64>(5)? as usize,
                resource_count: row.get::<_, Option<i64>>(6)?.map(|value| value as usize),
            })
        })
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut seen = std::collections::BTreeSet::<String>::new();
    let mut deduplicated = Vec::new();
    for row in rows {
        let item = row.map_err(|error| sqlite_error(database_path, error))?;
        if seen.insert(item.item_id.clone()) {
            deduplicated.push(item);
        }
    }
    Ok(deduplicated)
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn catalog_category(skill_id: Option<&str>, item_name: Option<&str>, item_id: &str) -> String {
    if let Some(skill_id) = skill_id {
        let normalized = skill_id.trim_start_matches("core_2_").replace('_', " ");
        if !normalized.is_empty() {
            return normalized;
        }
    }
    let haystack = format!("{} {}", item_name.unwrap_or_default(), item_id).to_ascii_lowercase();
    for (needle, category) in [
        ("sword", "swords"),
        ("axe", "axes"),
        ("bow", "bows"),
        ("armor", "armor"),
        ("leather", "leather"),
        ("cloth", "tailoring"),
        ("shirt", "tailoring"),
        ("pants", "tailoring"),
        ("potion", "alchemy"),
        ("seed", "agriculture"),
        ("wood", "carpentry"),
        ("wall", "construction"),
        ("floor", "construction"),
    ] {
        if haystack.contains(needle) {
            return category.to_owned();
        }
    }
    "sin categoria confirmada".to_owned()
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn summarize_catalog_categories(items: &[CraftableCatalogItem]) -> Vec<CraftableCategorySummary> {
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for item in items {
        *counts.entry(item.category.clone()).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(category, item_count)| CraftableCategorySummary {
            category,
            item_count,
        })
        .collect()
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn summarize_catalog_skills(items: &[CraftableCatalogItem]) -> Vec<CraftableSkillSummary> {
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for item in items {
        if let Some(skill_id) = &item.skill_id {
            *counts.entry(skill_id.clone()).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|(skill_id, item_count)| CraftableSkillSummary {
            skill_id,
            item_count,
        })
        .collect()
}

fn collect_json_files(root: &Path, files: &mut Vec<PathBuf>) -> AppResult<()> {
    for entry in
        fs::read_dir(root).map_err(|error| AppError::io("list static data", root, error))?
    {
        let entry = entry.map_err(|error| AppError::io("read static data", root, error))?;
        let file_type = entry
            .file_type()
            .map_err(|error| AppError::io("query static data", &entry.path(), error))?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect_json_files(&entry.path(), files)?;
        } else if file_type.is_file()
            && entry
                .path()
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        {
            files.push(entry.path());
        }
    }
    Ok(())
}

fn read_json(path: &Path) -> AppResult<Value> {
    let file = File::open(path).map_err(|error| AppError::io("open static JSON", path, error))?;
    serde_json::from_reader(BufReader::new(file)).map_err(|error| {
        AppError::new(
            "invalid_json",
            "Could not parse a static JSON file.",
            error.to_string(),
            Some(path),
            "Keep the file as a warning and continue with the rest of the index.",
        )
    })
}

fn collect_entities_from_json(
    value: &Value,
    source_index: usize,
    source_file: &Path,
    entities: &mut Vec<StaticEntity>,
) {
    collect_entities_at(value, source_index, source_file, "$", entities);
}

fn collect_entities_at(
    value: &Value,
    source_index: usize,
    source_file: &Path,
    json_path: &str,
    entities: &mut Vec<StaticEntity>,
) {
    match value {
        Value::Object(object) => {
            if let Some(entity) = entity_from_object(object, source_index, source_file, json_path) {
                entities.push(entity);
            }
            for (key, child) in object {
                collect_entities_at(
                    child,
                    source_index,
                    source_file,
                    &format!("{json_path}.{}", escape_json_path(key)),
                    entities,
                );
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_entities_at(
                    item,
                    source_index,
                    source_file,
                    &format!("{json_path}[]"),
                    entities,
                );
            }
        }
        _ => {}
    }
}

fn entity_from_object(
    object: &serde_json::Map<String, Value>,
    source_index: usize,
    source_file: &Path,
    json_path: &str,
) -> Option<StaticEntity> {
    let entity_id = string_field(object, "id")
        .or_else(|| string_field(object, "key"))
        .or_else(|| string_field(object, "name"))?;
    let display_name = string_field(object, "name")
        .or_else(|| string_field(object, "title"))
        .or_else(|| localized_name(object));
    Some(StaticEntity {
        source_index,
        entity_id,
        display_name,
        entity_kind: infer_entity_kind(source_file, object).to_owned(),
        source_file: source_file.to_path_buf(),
        json_path: json_path.to_owned(),
        raw_json: raw_entity_json_sample(object),
        references: collect_references(object, json_path),
        semantic: semantic_record(object, source_file),
    })
}

fn semantic_record(
    object: &serde_json::Map<String, Value>,
    source_file: &Path,
) -> StaticSemanticRecord {
    StaticSemanticRecord {
        skill: semantic_skill(object, source_file),
        item: semantic_item(object),
        recipe: semantic_recipe(object),
        recipe_requirements: semantic_recipe_requirements(object),
    }
}

fn semantic_skill(
    object: &serde_json::Map<String, Value>,
    source_file: &Path,
) -> Option<StaticSkillRecord> {
    let path = source_file.to_string_lossy().to_ascii_lowercase();
    if !path.contains("skill") && !object.contains_key("exp_sources") {
        return None;
    }
    Some(StaticSkillRecord {
        skill_id: string_field(object, "id")?,
        name: string_field(object, "name").or_else(|| localized_name(object)),
        status: "candidate_unconfirmed",
    })
}

fn semantic_item(object: &serde_json::Map<String, Value>) -> Option<StaticItemRecord> {
    if !(object.contains_key("item")
        || object.contains_key("craftable")
        || object.contains_key("producer"))
    {
        return None;
    }
    Some(StaticItemRecord {
        item_id: string_field(object, "id")?,
        name: string_field(object, "name").or_else(|| localized_name(object)),
        has_craftable: object.contains_key("craftable"),
        has_producer: object.contains_key("producer"),
        status: "candidate_unconfirmed",
    })
}

fn semantic_recipe(object: &serde_json::Map<String, Value>) -> Option<StaticRecipeRecord> {
    let craftable = object.get("craftable")?.as_object()?;
    Some(StaticRecipeRecord {
        recipe_id: string_field(object, "id")?,
        craft_time: craftable.get("time").and_then(Value::as_i64),
        tool_count: craftable
            .get("tools")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        resource_count: craftable
            .get("resources")
            .and_then(Value::as_array)
            .map(Vec::len)
            .or_else(|| {
                craftable
                    .get("resource_types")
                    .and_then(Value::as_array)
                    .map(Vec::len)
            }),
        status: "candidate_unconfirmed",
    })
}

fn semantic_recipe_requirements(
    object: &serde_json::Map<String, Value>,
) -> Vec<StaticRecipeRequirementRecord> {
    let Some(skill_id) = string_field(object, "skill_id") else {
        return Vec::new();
    };
    let required_level = object
        .get("requirements")
        .and_then(Value::as_object)
        .and_then(|requirements| requirements.get("skill"))
        .and_then(Value::as_i64);
    let Some(rewards) = object.get("rewards").and_then(Value::as_array) else {
        return Vec::new();
    };
    rewards
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|reward| reward.get("recipe").and_then(Value::as_str))
        .map(|recipe_id| StaticRecipeRequirementRecord {
            recipe_id: recipe_id.to_owned(),
            skill_id: skill_id.clone(),
            required_level,
            status: "milestone_requirement_candidate",
        })
        .collect()
}

fn raw_entity_json_sample(object: &serde_json::Map<String, Value>) -> String {
    let mut sample = serde_json::Map::new();
    let mut omitted_nested = false;
    let mut copied = 0_usize;
    for (key, value) in object {
        if copied >= MAX_RAW_ENTITY_SCALAR_FIELDS {
            omitted_nested = true;
            break;
        }
        match value {
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
                sample.insert(key.clone(), value.clone());
                copied += 1;
            }
            Value::Array(_) | Value::Object(_) => omitted_nested = true,
        }
    }
    if omitted_nested {
        sample.insert("_omitted_nested".to_owned(), Value::Bool(true));
    }
    Value::Object(sample).to_string()
}

fn collect_references(
    object: &serde_json::Map<String, Value>,
    base_path: &str,
) -> Vec<StaticReference> {
    let mut references = Vec::new();
    collect_references_in_object(object, base_path, &mut references);
    references
}

fn collect_references_in_object(
    object: &serde_json::Map<String, Value>,
    path: &str,
    references: &mut Vec<StaticReference>,
) {
    for (key, child) in object {
        let child_path = format!("{path}.{}", escape_json_path(key));
        if is_reference_key(key) {
            collect_reference_values(child, &child_path, key, references);
        }
        collect_references_at(child, &child_path, references);
    }
}

fn collect_references_at(value: &Value, path: &str, references: &mut Vec<StaticReference>) {
    match value {
        Value::Object(object) => collect_references_in_object(object, path, references),
        Value::Array(items) => {
            for item in items {
                collect_references_at(item, &format!("{path}[]"), references);
            }
        }
        _ => {}
    }
}

fn collect_reference_values(
    value: &Value,
    path: &str,
    key: &str,
    references: &mut Vec<StaticReference>,
) {
    match value {
        Value::String(target) => push_reference(path, key, target, references),
        Value::Number(target) => push_reference(path, key, &target.to_string(), references),
        Value::Array(items) => {
            for item in items {
                collect_reference_values(item, &format!("{path}[]"), key, references);
            }
        }
        _ => {}
    }
}

fn push_reference(path: &str, key: &str, target: &str, references: &mut Vec<StaticReference>) {
    if target.is_empty() {
        return;
    }
    references.push(StaticReference {
        field_path: path.to_owned(),
        target_id: target.to_owned(),
        reference_kind: key.to_owned(),
        status: "unresolved_candidate",
    });
}

fn is_reference_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower == "id"
        || lower.ends_with("_id")
        || lower.ends_with("-id")
        || lower.ends_with("id")
        || matches!(
            lower.as_str(),
            "item"
                | "items"
                | "components"
                | "products"
                | "requires"
                | "requirements"
                | "tools"
                | "resources"
                | "skill"
                | "skills"
        )
}

fn string_field(object: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn path_to_index_string(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn is_translation_path(path: &Path) -> bool {
    path_to_index_string(path)
        .to_ascii_lowercase()
        .starts_with("translations/")
}

fn localized_name(object: &serde_json::Map<String, Value>) -> Option<String> {
    for key in ["names", "localized_name", "display_name"] {
        match object.get(key) {
            Some(Value::String(value)) => return Some(value.clone()),
            Some(Value::Object(values)) => {
                if let Some(value) = values.values().find_map(Value::as_str) {
                    return Some(value.to_owned());
                }
            }
            _ => {}
        }
    }
    None
}

fn infer_entity_kind(source_file: &Path, object: &serde_json::Map<String, Value>) -> &'static str {
    if object.contains_key("craftable") || object.contains_key("components") {
        return "item_or_recipe_candidate";
    }
    let path = source_file.to_string_lossy().to_ascii_lowercase();
    if path.contains("skill") {
        "skill_candidate"
    } else if path.contains("recipe") || path.contains("craft") {
        "recipe_candidate"
    } else if path.contains("item") {
        "item_candidate"
    } else {
        "static_entity_candidate"
    }
}

fn match_entity(entity: &StaticEntity, normalized_query: &str) -> Option<StaticSearchResult> {
    if normalized_query.is_empty() {
        return None;
    }
    let mut match_fields = Vec::new();
    if normalize_search_text(&entity.entity_id).contains(normalized_query) {
        match_fields.push("id".to_owned());
    }
    if entity
        .display_name
        .as_deref()
        .is_some_and(|name| normalize_search_text(name).contains(normalized_query))
    {
        match_fields.push("name".to_owned());
    }
    (!match_fields.is_empty()).then(|| StaticSearchResult {
        entity_id: entity.entity_id.clone(),
        display_name: entity.display_name.clone(),
        entity_kind: entity.entity_kind.clone(),
        source_file: entity.source_file.clone(),
        json_path: entity.json_path.clone(),
        match_fields,
        semantic: semantic_for_search(&entity.semantic),
        status: "candidate_unconfirmed".to_owned(),
    })
}

fn result_matches_options(result: &StaticSearchResult, options: &StaticSearchOptions) -> bool {
    if let Some(kind) = options.kind {
        let matches_kind = match kind {
            StaticSearchKind::Skill => result.semantic.is_skill,
            StaticSearchKind::Item => result.semantic.is_item,
            StaticSearchKind::Recipe => result.semantic.is_recipe,
        };
        if !matches_kind {
            return false;
        }
    }
    if options.craftable_only && result.semantic.has_craftable != Some(true) {
        return false;
    }
    if options.producer_only && result.semantic.has_producer != Some(true) {
        return false;
    }
    true
}

fn semantic_for_search(semantic: &StaticSemanticRecord) -> StaticSearchSemantic {
    StaticSearchSemantic {
        is_skill: semantic.skill.is_some(),
        is_item: semantic.item.is_some(),
        is_recipe: semantic.recipe.is_some(),
        has_craftable: semantic.item.as_ref().map(|item| item.has_craftable),
        has_producer: semantic.item.as_ref().map(|item| item.has_producer),
        craft_time: semantic
            .recipe
            .as_ref()
            .and_then(|recipe| recipe.craft_time),
        tool_count: semantic.recipe.as_ref().map(|recipe| recipe.tool_count),
        resource_count: semantic
            .recipe
            .as_ref()
            .and_then(|recipe| recipe.resource_count),
    }
}

fn normalize_search_text(value: &str) -> String {
    let mut normalized = String::new();
    for character in value.chars() {
        if let Some(replacement) = normalized_search_replacement(character) {
            normalized.push_str(replacement);
        } else {
            normalized.extend(character.to_lowercase());
        }
    }
    normalized
}

fn normalized_search_replacement(character: char) -> Option<&'static str> {
    match character {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' | 'Ā' => {
            Some("a")
        }
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'É' | 'È' | 'Ê' | 'Ë' | 'Ē' => Some("e"),
        'í' | 'ì' | 'î' | 'ï' | 'ī' | 'Í' | 'Ì' | 'Î' | 'Ï' | 'Ī' => Some("i"),
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' | 'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' | 'Ō' => {
            Some("o")
        }
        'ú' | 'ù' | 'û' | 'ü' | 'ū' | 'Ú' | 'Ù' | 'Û' | 'Ü' | 'Ū' => Some("u"),
        'ñ' | 'Ñ' => Some("n"),
        'ç' | 'Ç' => Some("c"),
        'ý' | 'ÿ' | 'Ý' => Some("y"),
        'æ' | 'Æ' => Some("ae"),
        'œ' | 'Œ' => Some("oe"),
        'ß' => Some("ss"),
        _ => None,
    }
}

fn escape_json_path(key: &str) -> String {
    key.replace('.', "\\.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_static_entities_without_requiring_schema_assumptions() {
        let root = tempfile::tempdir().expect("static root");
        fs::create_dir_all(root.path().join("items")).expect("items dir");
        fs::write(
            root.path().join("items").join("fixture.json"),
            r#"[{"id":"core_2_private_blade","name":"Private Blade","craftable":{"time":10,"tools":[],"resources":[]}},{"id":"core_2_other","name":"Other"}]"#,
        )
        .expect("fixture json");

        let report = search_static_entities(root.path(), "blade").expect("search report");

        assert_eq!(report.status, "matches_found");
        assert_eq!(report.searched_files, 1);
        assert_eq!(report.indexed_entities, 2);
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.results[0].entity_id, "core_2_private_blade");
        assert_eq!(
            report.results[0].match_fields,
            vec!["id".to_owned(), "name".to_owned()]
        );
        assert!(report.results[0].semantic.is_item);
        assert!(report.results[0].semantic.is_recipe);
        assert_eq!(report.results[0].semantic.has_craftable, Some(true));
    }

    #[test]
    fn keeps_searching_when_one_static_json_is_invalid() {
        let root = tempfile::tempdir().expect("static root");
        fs::write(
            root.path().join("valid.json"),
            r#"{"id":"core_2_private_hammer","name":"Private Hammer"}"#,
        )
        .expect("valid json");
        fs::write(root.path().join("broken.json"), b"{").expect("broken json");

        let report = search_static_entities(root.path(), "hammer").expect("search report");

        assert_eq!(report.status, "matches_found");
        assert_eq!(report.searched_files, 2);
        assert_eq!(report.indexed_entities, 1);
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.warnings.len(), 1);
    }

    #[test]
    fn search_normalizes_case_and_accents_in_memory() {
        let root = tempfile::tempdir().expect("static root");
        fs::write(
            root.path().join("items.json"),
            r#"[{"id":"core_2_cafe","name":"Café del Alba"}]"#,
        )
        .expect("items json");

        let report = search_static_entities(root.path(), "CAFE").expect("search report");

        assert_eq!(report.status, "matches_found");
        assert_eq!(report.results.len(), 1);
        assert_eq!(
            report.results[0].match_fields,
            vec!["id".to_owned(), "name".to_owned()]
        );
    }

    #[test]
    fn translation_files_are_not_indexed_as_playable_entities() {
        let root = tempfile::tempdir().expect("static root");
        fs::create_dir_all(root.path().join("items")).expect("items dir");
        fs::create_dir_all(root.path().join("translations").join("pl").join("items"))
            .expect("translations dir");
        fs::write(
            root.path().join("items").join("shield.json"),
            r#"[{"id":"core_2_wooden_shield","name":"Wooden Shield","components":["item"],"item":{"type":1},"craftable":{"time":10,"tools":[],"resources":[]}}]"#,
        )
        .expect("english item");
        fs::write(
            root.path()
                .join("translations")
                .join("pl")
                .join("items")
                .join("shield.json"),
            r#"[{"id":"core_2_wooden_shield","name":"Drewniana Tarcza","components":["item"],"item":{"type":1},"craftable":{"time":10,"tools":[],"resources":[]}}]"#,
        )
        .expect("translated item");

        let english = search_static_entities(root.path(), "wooden").expect("english search");
        let translated =
            search_static_entities(root.path(), "drewniana").expect("translated search");

        assert_eq!(english.indexed_entities, 1);
        assert_eq!(english.results.len(), 1);
        assert_eq!(
            english.results[0].display_name.as_deref(),
            Some("Wooden Shield")
        );
        assert_eq!(translated.status, "not_found");
        assert!(is_translation_path(Path::new(
            "translations\\pl\\items\\shield.json"
        )));
    }

    #[cfg(feature = "sqlite-inspection")]
    #[test]
    fn searches_static_entities_from_sqlite() {
        let root = tempfile::tempdir().expect("static root");
        fs::write(
            root.path().join("items.json"),
            r#"[{"id":"core_2_private_axe","name":"Priváte Axe","item":{}}]"#,
        )
        .expect("items json");
        let database = root.path().join("index.sqlite");
        index_static_entities_to_sqlite(root.path(), &database).expect("index report");

        let report = search_static_entities_in_sqlite(&database, "PRIVATE").expect("search report");

        assert_eq!(report.status, "matches_found");
        assert_eq!(report.indexed_entities, 1);
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.results[0].entity_id, "core_2_private_axe");
        assert_eq!(
            report.results[0].match_fields,
            vec!["id".to_owned(), "name".to_owned()]
        );
        assert!(report.results[0].semantic.is_item);
        assert!(!report.results[0].semantic.is_recipe);
    }

    #[cfg(feature = "sqlite-inspection")]
    #[test]
    fn indexes_static_entities_into_sqlite_transactionally() {
        let root = tempfile::tempdir().expect("static root");
        fs::write(
            root.path().join("items.json"),
            r#"[
                {"id":"core_2_private_pick","name":"Private Pick","components":["core_2_private_handle"],"item":{"type":1},"craftable":{"time":30,"tools":["core_2_hammer"],"resources":["core_2_wood"]}},
                {"id":"core_2_private_handle","name":"Private Handle"},
                {"id":"core_2_private_handle","name":"Private Handle Duplicate"},
                {"id":"core_2_private_skill","name":"Private Skill","exp_sources":[]}
            ]"#,
        )
        .expect("items json");
        let database = root.path().join("index.sqlite");

        let report = index_static_entities_to_sqlite(root.path(), &database).expect("index report");

        assert_eq!(report.status, "indexed");
        assert_eq!(report.schema_version, 2);
        assert_eq!(report.indexed_entities, 4);
        assert_eq!(report.warnings.len(), 1);
        let connection = rusqlite::Connection::open(&database).expect("open index");
        let entity_count: i64 = connection
            .query_row("SELECT count(*) FROM static_entities", [], |row| row.get(0))
            .expect("entity count");
        assert_eq!(entity_count, 4);
        let reference_count: i64 = connection
            .query_row("SELECT count(*) FROM static_references", [], |row| {
                row.get(0)
            })
            .expect("reference count");
        assert!(reference_count >= 3);
        let component_reference_count: i64 = connection
            .query_row(
                "SELECT count(*) FROM static_references WHERE reference_kind = 'components'",
                [],
                |row| row.get(0),
            )
            .expect("component references");
        assert_eq!(component_reference_count, 1);
        let resolved_reference_count: i64 = connection
            .query_row(
                "SELECT count(*) FROM static_references WHERE reference_kind = 'components' AND status = 'resolved_candidate'",
                [],
                |row| row.get(0),
            )
            .expect("resolved references");
        assert_eq!(resolved_reference_count, 1);
        let duplicate_warning_count: i64 = connection
            .query_row(
                "SELECT count(*) FROM import_warnings WHERE message LIKE 'duplicate static entity id candidate:%'",
                [],
                |row| row.get(0),
            )
            .expect("duplicate warnings");
        assert_eq!(duplicate_warning_count, 1);
        let sha256: String = connection
            .query_row("SELECT sha256 FROM source_files", [], |row| row.get(0))
            .expect("sha256");
        assert_eq!(sha256.len(), 64);
        let raw_json: String = connection
            .query_row("SELECT raw_json FROM static_entities", [], |row| row.get(0))
            .expect("raw json");
        assert!(raw_json.contains("core_2_private_pick"));
        let skill_count: i64 = connection
            .query_row("SELECT count(*) FROM static_skills", [], |row| row.get(0))
            .expect("skill count");
        assert_eq!(skill_count, 1);
        let item_count: i64 = connection
            .query_row("SELECT count(*) FROM static_items", [], |row| row.get(0))
            .expect("item count");
        assert_eq!(item_count, 1);
        let recipe_count: i64 = connection
            .query_row("SELECT count(*) FROM static_recipes", [], |row| row.get(0))
            .expect("recipe count");
        assert_eq!(recipe_count, 1);
        let user_version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("user version");
        assert_eq!(user_version, STATIC_INDEX_SCHEMA_VERSION);
    }

    #[cfg(feature = "sqlite-inspection")]
    #[test]
    fn craftable_catalog_for_save_keeps_only_actionable_and_sorts_by_required_level() {
        let root = tempfile::tempdir().expect("static root");
        fs::write(
            root.path().join("items.json"),
            r#"[
                {"id":"core_2_low_blade","name":"Low Blade","components":["item"],"item":{"type":1},"craftable":{"time":10,"tools":[],"resources":[]}},
                {"id":"core_2_high_blade","name":"High Blade","components":["item"],"item":{"type":1},"craftable":{"time":10,"tools":[],"resources":[]}},
                {"id":"core_2_locked_blade","name":"Locked Blade","components":["item"],"item":{"type":1},"craftable":{"time":10,"tools":[],"resources":[]}}
            ]"#,
        )
        .expect("items json");
        fs::write(
            root.path().join("milestones.json"),
            r#"[
                {"id":"core_2_low_unlock","name":"Low","requirements":{"skill":4},"rewards":[{"recipe":"core_2_low_blade"}],"skill_id":"core_skill_one"},
                {"id":"core_2_high_unlock","name":"High","requirements":{"skill":10},"rewards":[{"recipe":"core_2_high_blade"}],"skill_id":"core_skill_one"},
                {"id":"core_2_locked_unlock","name":"Locked","requirements":{"skill":20},"rewards":[{"recipe":"core_2_locked_blade"}],"skill_id":"core_skill_one"}
            ]"#,
        )
        .expect("milestones json");
        let static_database = root.path().join("static.sqlite");
        index_static_entities_to_sqlite(root.path(), &static_database).expect("static index");

        let save_database = root.path().join("save.sqlite");
        let save = rusqlite::Connection::open(&save_database).expect("save db");
        save.execute_batch(
            "CREATE TABLE saves (id INTEGER PRIMARY KEY);
             CREATE TABLE known_npcs (id INTEGER PRIMARY KEY, save_id INTEGER NOT NULL, has_crafter INTEGER NOT NULL);
             CREATE TABLE npc_skills (npc_id INTEGER NOT NULL, skill_id TEXT NOT NULL, current_level INTEGER NOT NULL);
             CREATE TABLE npc_craft_milestones (npc_id INTEGER NOT NULL, milestone_id TEXT NOT NULL);
             CREATE TABLE npc_crafter_recipes (npc_id INTEGER NOT NULL, recipe_id TEXT NOT NULL);
             INSERT INTO saves (id) VALUES (1);
             INSERT INTO known_npcs (id, save_id, has_crafter) VALUES (10, 1, 1);
             INSERT INTO npc_skills (npc_id, skill_id, current_level) VALUES (10, 'core_skill_one', 10);
             INSERT INTO npc_craft_milestones (npc_id, milestone_id) VALUES
                 (10, 'core_2_low_unlock'),
                 (10, 'core_2_high_unlock');",
        )
        .expect("save schema");

        let report = craftable_catalog_for_save(&static_database, &save_database).expect("catalog");

        assert_eq!(report.status, "ok");
        assert_eq!(report.total_items, 2);
        assert_eq!(report.items[0].item_id, "core_2_high_blade");
        assert_eq!(report.items[0].required_level, Some(10));
        assert_eq!(report.items[1].item_id, "core_2_low_blade");
        assert_eq!(report.items[1].required_level, Some(4));
        assert!(report
            .items
            .iter()
            .all(|item| item.item_id != "core_2_locked_blade"));
    }
}
