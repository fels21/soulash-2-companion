use crate::error::{AppError, AppResult};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const ACTORS_SAVE_FILE: &str = "actors.sav";
const PLAYER_SAVE_FILE: &str = "player.sav";
const GENERAL_SAVE_FILE: &str = "general.json";

#[derive(Debug, Clone, Serialize)]
pub struct KnownNpcReport {
    pub status: &'static str,
    pub parser_version: &'static str,
    pub save_format: &'static str,
    pub metadata: SaveMetadataSummary,
    pub total_known_humanoid_candidates: usize,
    pub total_known_player_entities: usize,
    pub candidates: Vec<KnownNpcCandidate>,
    pub sources: Vec<KnownNpcSourceSummary>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveIndexReport {
    pub status: &'static str,
    pub parser_version: &'static str,
    pub database_path: String,
    pub known_npcs: usize,
    pub npc_skills: usize,
    pub npc_locations: usize,
    pub game_version: Option<String>,
    pub day: Option<i64>,
    pub year: Option<i64>,
    pub warnings: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveLocationReport {
    pub status: &'static str,
    pub database_path: String,
    pub npc_locations: usize,
    pub distinct_area_ids: usize,
    pub region_file_locations: usize,
    pub owner_candidate_locations: usize,
    pub unresolved_region_locations: usize,
    pub current_coordinate_locations: usize,
    pub stale_coordinate_locations: usize,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct KnownNpcFilters {
    pub with_skills: bool,
    pub with_position: bool,
    pub with_crafter: bool,
    pub with_producer: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveMetadataSummary {
    pub present: bool,
    pub day: Option<i64>,
    pub year: Option<i64>,
    pub game_version: Option<String>,
    pub required_mod_count: Option<usize>,
    pub world_name_present: bool,
    pub player_name_present: bool,
    pub status: &'static str,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnownNpcCandidate {
    pub alias: String,
    #[serde(skip_serializing)]
    pub display_name: Option<String>,
    #[serde(skip_serializing)]
    pub static_template_id: Option<String>,
    pub source_file_role: &'static str,
    pub has_name: bool,
    pub has_persona: bool,
    pub has_position: bool,
    pub has_crafter: bool,
    pub has_producer: bool,
    pub skills: Vec<KnownNpcSkill>,
    pub craft_milestone_candidates: Vec<String>,
    pub crafter_recipe_candidates: Vec<String>,
    pub producer_entry_candidates: Vec<String>,
    pub position: Option<KnownNpcPosition>,
    #[serde(skip_serializing)]
    pub member_faction_id: Option<String>,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnownNpcSkill {
    pub skill_id: String,
    pub current_level: i64,
    pub potential_level: i64,
    pub progress: i64,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnownNpcPosition {
    pub field_count: usize,
    pub numeric_fields: usize,
    pub fields: Vec<String>,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnownNpcSourceSummary {
    pub file_role: &'static str,
    pub present: bool,
    pub entity_records: usize,
    pub humanoid_entities: usize,
    pub known_by_player_entities: usize,
    pub known_humanoid_entities: usize,
    pub known_player_entities: usize,
    pub known_humanoid_candidates: usize,
    pub known_candidates_with_name: usize,
    pub known_candidates_with_glyph: usize,
    pub known_candidates_with_persona: usize,
    pub known_candidates_with_skills: usize,
    pub known_candidates_with_position: usize,
    pub known_candidates_with_crafter: usize,
    pub known_candidates_with_producer: usize,
    pub known_candidate_component_counts: BTreeMap<String, usize>,
    pub skills_summary: KnownNpcSkillsSummary,
    pub crafter_arguments: KnownNpcArgumentSummary,
    pub producer_arguments: KnownNpcArgumentSummary,
    pub position_arguments: KnownNpcArgumentSummary,
    pub member_arguments: KnownNpcArgumentSummary,
    pub relations_arguments: KnownNpcArgumentSummary,
    pub ability_user_arguments: KnownNpcArgumentSummary,
    #[serde(skip_serializing)]
    entities: Vec<SavEntity>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct KnownNpcSkillsSummary {
    pub candidates_with_parseable_skills: usize,
    pub total_skill_entries: usize,
    pub minimum_skill_entries: Option<usize>,
    pub maximum_skill_entries: Option<usize>,
    pub maximum_current_level: Option<i64>,
    pub maximum_potential_level: Option<i64>,
    pub malformed_skill_components: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct KnownNpcArgumentSummary {
    pub candidates_with_component: usize,
    pub total_pipe_fields: usize,
    pub minimum_pipe_fields: Option<usize>,
    pub maximum_pipe_fields: Option<usize>,
    pub empty_arguments: usize,
}

#[derive(Debug, Clone, Default)]
struct SavEntity {
    has_id: bool,
    entity_id: Option<String>,
    components: BTreeMap<String, String>,
}

impl SavEntity {
    fn has(&self, component: &str) -> bool {
        self.components.contains_key(component)
    }

    fn arguments(&self, component: &str) -> Option<&str> {
        self.components.get(component).map(String::as_str)
    }

    fn is_known_humanoid(&self) -> bool {
        self.has_id && self.has("Known by player") && self.has("Humanoid")
    }

    fn is_player(&self) -> bool {
        self.has("Player")
    }

    fn is_known_humanoid_candidate(&self) -> bool {
        self.is_known_humanoid() && !self.is_player() && !self.is_unavailable_known_memory()
    }

    fn is_unavailable_known_memory(&self) -> bool {
        self.is_known_humanoid()
            && !self.has("Health")
            && !self.has("Member")
            && !self.has("Position")
    }
}

pub fn summarize_known_npc_candidates(snapshot_root: &Path) -> AppResult<KnownNpcReport> {
    summarize_known_npc_candidates_with_filters(snapshot_root, &KnownNpcFilters::default())
}

pub fn summarize_known_npc_candidates_with_filters(
    snapshot_root: &Path,
    filters: &KnownNpcFilters,
) -> AppResult<KnownNpcReport> {
    let metadata = summarize_save_metadata(snapshot_root);
    let actors = summarize_source(snapshot_root, ACTORS_SAVE_FILE, "actors")?;
    let player = summarize_source(snapshot_root, PLAYER_SAVE_FILE, "player")?;
    let total_known_humanoid_candidates =
        actors.known_humanoid_candidates + player.known_humanoid_candidates;
    let total_known_player_entities = actors.known_player_entities + player.known_player_entities;
    let status = if total_known_humanoid_candidates == 0 {
        "no_known_npc_candidates"
    } else {
        "known_npc_candidates_found"
    };

    Ok(KnownNpcReport {
        status,
        parser_version: "sav-entity-structure-v1",
        save_format: "soulash2_text_sav_unconfirmed",
        metadata,
        total_known_humanoid_candidates,
        total_known_player_entities,
        candidates: known_npc_candidates(&actors, &player, filters),
        sources: vec![actors, player],
        note: "Known by player + Humanoid without Player is counted as a candidate, not yet as a confirmed visible NPC.".to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
pub fn index_known_npcs_to_sqlite(
    snapshot_root: &Path,
    database_path: &Path,
) -> AppResult<SaveIndexReport> {
    index_known_npcs_to_sqlite_with_identity(snapshot_root, database_path, snapshot_root)
}

#[cfg(feature = "sqlite-inspection")]
pub fn index_known_npcs_to_sqlite_with_identity(
    snapshot_root: &Path,
    database_path: &Path,
    save_identity: &Path,
) -> AppResult<SaveIndexReport> {
    use rusqlite::{params, Connection};

    let report = summarize_known_npc_candidates(snapshot_root)?;
    if let Some(parent) = database_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| AppError::io("create the save index folder", parent, error))?;
    }
    let mut connection = Connection::open(database_path).map_err(|error| {
        AppError::new(
            "sqlite_open_failed",
            "Could not open the save SQLite index.",
            error.to_string(),
            Some(database_path),
            "Comprueba permisos de escritura y vuelve a indexar.",
        )
    })?;
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS saves (
                 id INTEGER PRIMARY KEY,
                 save_key TEXT NOT NULL UNIQUE,
                 parser_version TEXT NOT NULL,
                 game_version TEXT,
                 day INTEGER,
                 year INTEGER,
                 required_mod_count INTEGER,
                 world_name_present INTEGER NOT NULL,
                 player_name_present INTEGER NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS known_npcs (
                 id INTEGER PRIMARY KEY,
                 save_id INTEGER NOT NULL REFERENCES saves(id) ON DELETE CASCADE,
                 alias TEXT NOT NULL,
                 display_name TEXT,
                 static_template_id TEXT,
                 source_file_role TEXT NOT NULL,
                 has_name INTEGER NOT NULL,
                 has_persona INTEGER NOT NULL,
                 has_crafter INTEGER NOT NULL,
                 has_producer INTEGER NOT NULL,
                 status TEXT NOT NULL,
                 UNIQUE(save_id, alias)
             );
             CREATE TABLE IF NOT EXISTS npc_skills (
                 id INTEGER PRIMARY KEY,
                 npc_id INTEGER NOT NULL REFERENCES known_npcs(id) ON DELETE CASCADE,
                 skill_id TEXT NOT NULL,
                 current_level INTEGER NOT NULL,
                 potential_level INTEGER NOT NULL,
                 progress INTEGER NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS npc_craft_milestones (
                 id INTEGER PRIMARY KEY,
                 npc_id INTEGER NOT NULL REFERENCES known_npcs(id) ON DELETE CASCADE,
                 milestone_id TEXT NOT NULL,
                 token_index INTEGER NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS npc_locations (
                 id INTEGER PRIMARY KEY,
                 npc_id INTEGER NOT NULL REFERENCES known_npcs(id) ON DELETE CASCADE,
                 field_count INTEGER NOT NULL,
                 numeric_fields INTEGER NOT NULL,
                 area_id TEXT,
                 x INTEGER,
                 y INTEGER,
                 raw_fields TEXT NOT NULL,
                 semantic_label TEXT,
                 semantic_kind TEXT,
                 semantic_status TEXT,
                 status TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS npc_crafter_recipes (
                 id INTEGER PRIMARY KEY,
                 npc_id INTEGER NOT NULL REFERENCES known_npcs(id) ON DELETE CASCADE,
                 recipe_id TEXT NOT NULL,
                 token_index INTEGER NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS npc_producer_entries (
                 id INTEGER PRIMARY KEY,
                 npc_id INTEGER NOT NULL REFERENCES known_npcs(id) ON DELETE CASCADE,
                 entry_id TEXT NOT NULL,
                 token_index INTEGER NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_known_npcs_save_alias ON known_npcs(save_id, alias);
             CREATE INDEX IF NOT EXISTS idx_npc_skills_skill_id ON npc_skills(skill_id);
             CREATE INDEX IF NOT EXISTS idx_npc_craft_milestones_milestone_id ON npc_craft_milestones(milestone_id);
             CREATE INDEX IF NOT EXISTS idx_npc_crafter_recipes_recipe_id ON npc_crafter_recipes(recipe_id);
             CREATE INDEX IF NOT EXISTS idx_npc_producer_entries_entry_id ON npc_producer_entries(entry_id);",
        )
        .map_err(|error| save_sqlite_error(database_path, error))?;
    ensure_known_npc_display_name_column(&connection, database_path)?;
    ensure_known_npc_template_column(&connection, database_path)?;
    ensure_npc_location_semantic_columns(&connection, database_path)?;

    let transaction = connection
        .transaction()
        .map_err(|error| save_sqlite_error(database_path, error))?;
    let save_key = save_key(save_identity);
    transaction
        .execute("DELETE FROM saves WHERE save_key = ?1", params![save_key])
        .map_err(|error| save_sqlite_error(database_path, error))?;
    transaction
        .execute(
            "INSERT INTO saves (save_key, parser_version, game_version, day, year, required_mod_count, world_name_present, player_name_present, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                save_key,
                report.parser_version,
                report.metadata.game_version,
                report.metadata.day,
                report.metadata.year,
                report.metadata.required_mod_count.map(|value| value as i64),
                i64::from(report.metadata.world_name_present),
                i64::from(report.metadata.player_name_present),
                report.status
            ],
        )
        .map_err(|error| save_sqlite_error(database_path, error))?;
    let save_id = transaction.last_insert_rowid();

    let mut skill_rows = 0_usize;
    let mut location_rows = 0_usize;
    let location_resolver = LocationResolver::new(snapshot_root);
    for candidate in &report.candidates {
        transaction
            .execute(
                "INSERT INTO known_npcs (save_id, alias, display_name, static_template_id, source_file_role, has_name, has_persona, has_crafter, has_producer, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    save_id,
                    candidate.alias,
                    candidate.display_name,
                    candidate.static_template_id,
                    candidate.source_file_role,
                    i64::from(candidate.has_name),
                    i64::from(candidate.has_persona),
                    i64::from(candidate.has_crafter),
                    i64::from(candidate.has_producer),
                    candidate.status
                ],
            )
            .map_err(|error| save_sqlite_error(database_path, error))?;
        let npc_id = transaction.last_insert_rowid();
        for skill in &candidate.skills {
            transaction
                .execute(
                    "INSERT INTO npc_skills (npc_id, skill_id, current_level, potential_level, progress, status)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        npc_id,
                        skill.skill_id,
                        skill.current_level,
                        skill.potential_level,
                        skill.progress,
                        skill.status
                    ],
                )
                .map_err(|error| save_sqlite_error(database_path, error))?;
            skill_rows += 1;
        }
        for (index, milestone_id) in candidate.craft_milestone_candidates.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO npc_craft_milestones (npc_id, milestone_id, token_index, status)
                     VALUES (?1, ?2, ?3, 'skills_milestone_candidate')",
                    params![npc_id, milestone_id, index as i64],
                )
                .map_err(|error| save_sqlite_error(database_path, error))?;
        }
        for (index, recipe_id) in candidate.crafter_recipe_candidates.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO npc_crafter_recipes (npc_id, recipe_id, token_index, status)
                     VALUES (?1, ?2, ?3, 'component_token_candidate')",
                    params![npc_id, recipe_id, index as i64],
                )
                .map_err(|error| save_sqlite_error(database_path, error))?;
        }
        for (index, entry_id) in candidate.producer_entry_candidates.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO npc_producer_entries (npc_id, entry_id, token_index, status)
                     VALUES (?1, ?2, ?3, 'component_token_candidate')",
                    params![npc_id, entry_id, index as i64],
                )
                .map_err(|error| save_sqlite_error(database_path, error))?;
        }
        if let Some((position, semantic)) = location_resolver.location_candidate(
            candidate.position.as_ref(),
            candidate.member_faction_id.as_deref(),
        ) {
            transaction
                .execute(
                    "INSERT INTO npc_locations (npc_id, field_count, numeric_fields, area_id, x, y, raw_fields, semantic_label, semantic_kind, semantic_status, status)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        npc_id,
                        position.field_count as i64,
                        position.numeric_fields as i64,
                        semantic.area_id,
                        semantic.x,
                        semantic.y,
                        position.fields.join("|"),
                        semantic.label,
                        semantic.kind,
                        semantic.status,
                        position.status
                    ],
                )
                .map_err(|error| save_sqlite_error(database_path, error))?;
            location_rows += 1;
        }
    }
    transaction
        .commit()
        .map_err(|error| save_sqlite_error(database_path, error))?;

    Ok(SaveIndexReport {
        status: "indexed",
        parser_version: report.parser_version,
        database_path: database_path.display().to_string(),
        known_npcs: report.candidates.len(),
        npc_skills: skill_rows,
        npc_locations: location_rows,
        game_version: report.metadata.game_version,
        day: report.metadata.day,
        year: report.metadata.year,
        warnings: report.metadata.warnings,
        note: "Known NPC candidates persisted from the save; real names and location semantics are still pending.".to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
pub fn explain_save_locations(database_path: &Path) -> AppResult<SaveLocationReport> {
    let connection = rusqlite::Connection::open(database_path).map_err(|error| {
        AppError::new(
            "sqlite_open_failed",
            "Could not open the save SQLite index.",
            error.to_string(),
            Some(database_path),
            "Rebuild the save index and try again.",
        )
    })?;
    Ok(SaveLocationReport {
        status: "ok",
        database_path: database_path.display().to_string(),
        npc_locations: latest_location_count(&connection, database_path, "count(*)")?,
        distinct_area_ids: latest_location_count(&connection, database_path, "count(DISTINCT area_id)")?,
        region_file_locations: latest_location_where_count(
            &connection,
            database_path,
            "semantic_kind = 'region_file'",
        )?,
        owner_candidate_locations: latest_location_where_count(
            &connection,
            database_path,
            "semantic_kind = 'region_owner_candidate'",
        )?,
        unresolved_region_locations: latest_location_where_count(
            &connection,
            database_path,
            "semantic_status NOT IN ('region_file_exists_name_unresolved', 'region_owner_name_candidate_unconfirmed')",
        )?,
        current_coordinate_locations: latest_location_where_count(
            &connection,
            database_path,
            "x IS NOT NULL AND y IS NOT NULL AND x <> -10000000 AND y <> -10000000",
        )?,
        stale_coordinate_locations: latest_location_where_count(
            &connection,
            database_path,
            "x = -10000000 OR y = -10000000",
        )?,
        note: "Conservative diagnostic: Position points to region files, but city/region names are still unresolved.".to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
fn latest_location_count(
    connection: &rusqlite::Connection,
    database_path: &Path,
    expression: &str,
) -> AppResult<usize> {
    let sql = format!(
        "SELECT {expression}
         FROM npc_locations loc
         JOIN known_npcs npc ON npc.id = loc.npc_id
         WHERE npc.save_id = (SELECT max(id) FROM saves)"
    );
    let count: i64 = connection
        .query_row(&sql, [], |row| row.get(0))
        .map_err(|error| save_sqlite_error(database_path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn latest_location_where_count(
    connection: &rusqlite::Connection,
    database_path: &Path,
    predicate: &str,
) -> AppResult<usize> {
    let sql = format!(
        "SELECT count(*)
         FROM npc_locations loc
         JOIN known_npcs npc ON npc.id = loc.npc_id
         WHERE npc.save_id = (SELECT max(id) FROM saves) AND ({predicate})"
    );
    let count: i64 = connection
        .query_row(&sql, [], |row| row.get(0))
        .map_err(|error| save_sqlite_error(database_path, error))?;
    Ok(count as usize)
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn index_known_npcs_to_sqlite(
    _snapshot_root: &Path,
    database_path: &Path,
) -> AppResult<SaveIndexReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include SQLite save indexing.",
        "The sqlite-inspection feature is disabled.",
        Some(database_path),
        "Compila con la feature predeterminada sqlite-inspection para indexar saves.",
    ))
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn index_known_npcs_to_sqlite_with_identity(
    _snapshot_root: &Path,
    database_path: &Path,
    _save_identity: &Path,
) -> AppResult<SaveIndexReport> {
    index_known_npcs_to_sqlite(_snapshot_root, database_path)
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn explain_save_locations(database_path: &Path) -> AppResult<SaveLocationReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include SQLite location diagnostics.",
        "The sqlite-inspection feature is disabled.",
        Some(database_path),
        "Compila con la feature predeterminada sqlite-inspection para diagnosticar ubicaciones.",
    ))
}

#[cfg(feature = "sqlite-inspection")]
fn save_sqlite_error(path: &Path, error: rusqlite::Error) -> AppError {
    AppError::new(
        "save_sqlite_index_error",
        "Could not update the save SQLite index.",
        error.to_string(),
        Some(path),
        "Rebuild the save index from a stable snapshot.",
    )
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn save_key(snapshot_root: &Path) -> String {
    let digest = Sha256::digest(snapshot_root.display().to_string().as_bytes());
    format!("save-{:x}", digest)[..21].to_owned()
}

fn summarize_save_metadata(snapshot_root: &Path) -> SaveMetadataSummary {
    let path = snapshot_root.join(GENERAL_SAVE_FILE);
    if !path.exists() {
        return SaveMetadataSummary {
            present: false,
            day: None,
            year: None,
            game_version: None,
            required_mod_count: None,
            world_name_present: false,
            player_name_present: false,
            status: "missing",
            warnings: vec![format!("{GENERAL_SAVE_FILE} not found in snapshot root")],
        };
    }
    let mut warnings = Vec::new();
    let value = match fs::read_to_string(&path)
        .map_err(|error| error.to_string())
        .and_then(|contents| {
            serde_json::from_str::<Value>(&contents).map_err(|error| error.to_string())
        }) {
        Ok(value) => value,
        Err(error) => {
            return SaveMetadataSummary {
                present: true,
                day: None,
                year: None,
                game_version: None,
                required_mod_count: None,
                world_name_present: false,
                player_name_present: false,
                status: "invalid_json",
                warnings: vec![error],
            }
        }
    };
    let Some(object) = value.as_object() else {
        warnings.push("general.json root is not an object".to_owned());
        return SaveMetadataSummary {
            present: true,
            day: None,
            year: None,
            game_version: None,
            required_mod_count: None,
            world_name_present: false,
            player_name_present: false,
            status: "unsupported_shape",
            warnings,
        };
    };

    SaveMetadataSummary {
        present: true,
        day: object.get("day").and_then(Value::as_i64),
        year: object.get("year").and_then(Value::as_i64),
        game_version: object
            .get("game_version")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        required_mod_count: object
            .get("required_mods")
            .and_then(Value::as_array)
            .map(Vec::len),
        world_name_present: object.get("world_name").and_then(Value::as_str).is_some(),
        player_name_present: object.get("player_name").and_then(Value::as_str).is_some(),
        status: "structure_only",
        warnings,
    }
}

fn known_npc_candidates(
    actors: &KnownNpcSourceSummary,
    player: &KnownNpcSourceSummary,
    filters: &KnownNpcFilters,
) -> Vec<KnownNpcCandidate> {
    let mut candidates = Vec::new();
    collect_known_npc_candidates(actors, filters, &mut candidates);
    collect_known_npc_candidates(player, filters, &mut candidates);
    candidates.sort_by(|left, right| left.alias.cmp(&right.alias));
    candidates
}

fn collect_known_npc_candidates(
    source: &KnownNpcSourceSummary,
    filters: &KnownNpcFilters,
    output: &mut Vec<KnownNpcCandidate>,
) {
    for entity in &source.entities {
        if !entity.is_known_humanoid_candidate() {
            continue;
        }
        let entity_id = entity.entity_id.as_deref().unwrap_or("unknown");
        let name_arguments = entity.arguments("Name");
        let skill_arguments = entity.arguments("Skills");
        let candidate = KnownNpcCandidate {
            alias: npc_alias(entity_id),
            display_name: name_arguments.and_then(parse_display_name),
            static_template_id: name_arguments.and_then(parse_static_template_id),
            source_file_role: source.file_role,
            has_name: entity.has("Name"),
            has_persona: entity.has("Persona"),
            has_position: entity.has("Position"),
            has_crafter: entity.has("Crafter"),
            has_producer: entity.has("Producer"),
            skills: skill_arguments
                .map(parse_known_npc_skills)
                .unwrap_or_default(),
            craft_milestone_candidates: skill_arguments
                .map(parse_known_npc_craft_milestones)
                .unwrap_or_default(),
            crafter_recipe_candidates: entity
                .arguments("Crafter")
                .map(parse_component_id_tokens)
                .unwrap_or_default(),
            producer_entry_candidates: entity
                .arguments("Producer")
                .map(parse_component_id_tokens)
                .unwrap_or_default(),
            position: entity.arguments("Position").map(parse_known_npc_position),
            member_faction_id: entity.arguments("Member").and_then(parse_member_faction_id),
            status: "known_humanoid_candidate_unconfirmed",
        };
        if candidate_matches_filters(&candidate, filters) {
            output.push(candidate);
        }
    }
}

#[cfg(feature = "sqlite-inspection")]
fn ensure_known_npc_display_name_column(
    connection: &rusqlite::Connection,
    database_path: &Path,
) -> AppResult<()> {
    let has_column = connection
        .prepare("PRAGMA table_info(known_npcs)")
        .and_then(|mut statement| {
            let rows = statement.query_map([], |row| row.get::<_, String>(1))?;
            for row in rows {
                if row? == "display_name" {
                    return Ok(true);
                }
            }
            Ok(false)
        })
        .map_err(|error| save_sqlite_error(database_path, error))?;
    if !has_column {
        connection
            .execute("ALTER TABLE known_npcs ADD COLUMN display_name TEXT", [])
            .map_err(|error| save_sqlite_error(database_path, error))?;
    }
    Ok(())
}

#[cfg(feature = "sqlite-inspection")]
fn ensure_known_npc_template_column(
    connection: &rusqlite::Connection,
    database_path: &Path,
) -> AppResult<()> {
    if !table_has_column(
        connection,
        database_path,
        "known_npcs",
        "static_template_id",
    )? {
        connection
            .execute(
                "ALTER TABLE known_npcs ADD COLUMN static_template_id TEXT",
                [],
            )
            .map_err(|error| save_sqlite_error(database_path, error))?;
    }
    Ok(())
}

#[cfg(feature = "sqlite-inspection")]
fn ensure_npc_location_semantic_columns(
    connection: &rusqlite::Connection,
    database_path: &Path,
) -> AppResult<()> {
    for (column, definition) in [
        ("area_id", "TEXT"),
        ("x", "INTEGER"),
        ("y", "INTEGER"),
        ("semantic_label", "TEXT"),
        ("semantic_kind", "TEXT"),
        ("semantic_status", "TEXT"),
    ] {
        if !table_has_column(connection, database_path, "npc_locations", column)? {
            connection
                .execute(
                    &format!("ALTER TABLE npc_locations ADD COLUMN {column} {definition}"),
                    [],
                )
                .map_err(|error| save_sqlite_error(database_path, error))?;
        }
    }
    Ok(())
}

#[cfg(feature = "sqlite-inspection")]
fn table_has_column(
    connection: &rusqlite::Connection,
    database_path: &Path,
    table: &str,
    column: &str,
) -> AppResult<bool> {
    let sql = format!("PRAGMA table_info({table})");
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| save_sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|error| save_sqlite_error(database_path, error))?;
    for row in rows {
        if row.map_err(|error| save_sqlite_error(database_path, error))? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn parse_display_name(arguments: &str) -> Option<String> {
    let fields = arguments.split('|').map(str::trim).collect::<Vec<_>>();
    let first = fields.first().copied().unwrap_or_default();
    let first_is_template_reference =
        first.chars().all(|character| character.is_ascii_digit()) || first.starts_with("core_2_");
    if first_is_template_reference {
        let generated_name = fields
            .iter()
            .skip(1)
            .copied()
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !generated_name.is_empty() {
            return Some(generated_name);
        }
    }
    (!first.is_empty()).then(|| first.to_owned())
}

fn parse_static_template_id(arguments: &str) -> Option<String> {
    let first = arguments.split('|').next().map(str::trim)?;
    let is_template_reference =
        first.chars().all(|character| character.is_ascii_digit()) || first.starts_with("core_2_");
    is_template_reference.then(|| first.to_owned())
}

fn candidate_matches_filters(candidate: &KnownNpcCandidate, filters: &KnownNpcFilters) -> bool {
    if filters.with_skills && candidate.skills.is_empty() {
        return false;
    }
    if filters.with_position && candidate.position.is_none() {
        return false;
    }
    if filters.with_crafter && !candidate.has_crafter {
        return false;
    }
    if filters.with_producer && !candidate.has_producer {
        return false;
    }
    true
}

fn npc_alias(entity_id: &str) -> String {
    let digest = Sha256::digest(entity_id.as_bytes());
    format!("npc-{:x}", digest)[..16].to_owned()
}

fn parse_known_npc_skills(arguments: &str) -> Vec<KnownNpcSkill> {
    let fields = arguments.split('|').collect::<Vec<_>>();
    let Some(count_field) = fields.first() else {
        return Vec::new();
    };
    let Ok(skill_count) = count_field.parse::<usize>() else {
        return Vec::new();
    };
    let mut skills = Vec::new();
    for raw_skill in fields.iter().skip(1).take(skill_count) {
        let skill_fields = raw_skill.split('*').collect::<Vec<_>>();
        if skill_fields.len() < 4 {
            continue;
        }
        let (Ok(current_level), Ok(potential_level), Ok(progress)) = (
            skill_fields[1].parse::<i64>(),
            skill_fields[2].parse::<i64>(),
            skill_fields[3].parse::<i64>(),
        ) else {
            continue;
        };
        skills.push(KnownNpcSkill {
            skill_id: skill_fields[0].to_owned(),
            current_level,
            potential_level,
            progress,
            status: "candidate_unconfirmed",
        });
    }
    skills
}

fn parse_known_npc_craft_milestones(arguments: &str) -> Vec<String> {
    let fields = arguments.split('|').map(str::trim).collect::<Vec<_>>();
    let skill_count = fields
        .first()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    fields
        .iter()
        .skip(1 + skill_count)
        .flat_map(|field| field.split('*'))
        .map(str::trim)
        .filter(|token| token.starts_with("core_2_"))
        .map(ToOwned::to_owned)
        .collect()
}

fn parse_known_npc_position(arguments: &str) -> KnownNpcPosition {
    let fields = arguments
        .split('|')
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    KnownNpcPosition {
        field_count: fields.len(),
        numeric_fields: fields
            .iter()
            .filter(|field| field.parse::<i64>().is_ok())
            .count(),
        fields,
        status: "field_order_unconfirmed",
    }
}

fn parse_member_faction_id(arguments: &str) -> Option<String> {
    arguments
        .split('|')
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "0")
        .filter(|value| value.chars().all(|character| character.is_ascii_digit()))
        .map(ToOwned::to_owned)
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn current_xy(position: Option<&KnownNpcPosition>) -> (Option<i64>, Option<i64>) {
    let Some(position) = position else {
        return (None, None);
    };
    let x = position
        .fields
        .get(2)
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|value| *value != -10_000_000);
    let y = position
        .fields
        .get(3)
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|value| *value != -10_000_000);
    (x, y)
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct LocationSemantics {
    area_id: Option<String>,
    x: Option<i64>,
    y: Option<i64>,
    label: String,
    kind: &'static str,
    status: &'static str,
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct LocationResolver {
    root: std::path::PathBuf,
    factions: FactionKnowledge,
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
impl LocationResolver {
    fn new(snapshot_root: &Path) -> Self {
        Self {
            root: snapshot_root.to_path_buf(),
            factions: load_faction_knowledge(snapshot_root),
        }
    }

    fn location_candidate(
        &self,
        position: Option<&KnownNpcPosition>,
        member_faction_id: Option<&str>,
    ) -> Option<(KnownNpcPosition, LocationSemantics)> {
        if let Some(knowledge) =
            member_faction_id.and_then(|id| self.factions.member_town_locations.get(id))
        {
            let position_clone = position.cloned().unwrap_or_else(|| KnownNpcPosition {
                field_count: 4,
                numeric_fields: 3,
                fields: vec![
                    "member".to_owned(),
                    knowledge.member_faction_id.clone(),
                    knowledge.town_faction_id.clone(),
                    knowledge.region_id.clone(),
                ],
                status: "knowledge_member_town_candidate",
            });
            let (x, y) = current_xy(position);
            let coordinate_text = if let (Some(x), Some(y)) = (x, y) {
                format!(" · x {x}, y {y}")
            } else {
                String::new()
            };
            return Some((
                position_clone,
                LocationSemantics {
                    area_id: Some(knowledge.region_id.clone()),
                    x,
                    y,
                    label: format!(
                        "{} · region {}{}",
                        knowledge.town_name, knowledge.region_id, coordinate_text
                    ),
                    kind: "knowledge_member_town",
                    status: "knowledge_member_town_candidate",
                },
            ));
        }
        position.cloned().map(|position| {
            let semantic = location_semantics(&self.root, &self.factions.names, &position);
            (position, semantic)
        })
    }
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct FactionKnowledge {
    names: BTreeMap<String, String>,
    member_town_locations: BTreeMap<String, MemberTownLocation>,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct MemberTownLocation {
    member_faction_id: String,
    town_faction_id: String,
    town_name: String,
    region_id: String,
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn location_semantics(
    snapshot_root: &Path,
    faction_names: &BTreeMap<String, String>,
    position: &KnownNpcPosition,
) -> LocationSemantics {
    let area_id = position.fields.get(5).cloned();
    let x = position
        .fields
        .get(2)
        .and_then(|value| value.parse::<i64>().ok());
    let y = position
        .fields
        .get(3)
        .and_then(|value| value.parse::<i64>().ok());
    let Some(area_id_value) = area_id.clone() else {
        return LocationSemantics {
            area_id,
            x,
            y,
            label: format!("position {}", position.fields.join(" / ")),
            kind: "position_fields",
            status: "field_order_unconfirmed",
        };
    };
    let region_path = snapshot_root
        .join("regions")
        .join(format!("region_{area_id_value}.sav"));
    let region_exists = region_path.exists();
    let owner_name = region_owner_name(&region_path, faction_names);
    let coordinates_current =
        x.is_some_and(|value| value != -10_000_000) && y.is_some_and(|value| value != -10_000_000);
    if !coordinates_current {
        let (kind, status) = if region_exists {
            ("stale_region_file", "stale_position_coordinates")
        } else {
            ("stale_region_id", "stale_position_coordinates")
        };
        return LocationSemantics {
            area_id,
            x,
            y,
            label: format!("region {area_id_value} · stale position"),
            kind,
            status,
        };
    }
    let coordinate_text = format!(
        " · x {}, y {}",
        x.unwrap_or_default(),
        y.unwrap_or_default()
    );
    let (label, kind, status) = if let Some(owner_name) = owner_name {
        (
            format!("{owner_name} · region {area_id_value}{coordinate_text}"),
            "region_owner_candidate",
            "region_owner_name_candidate_unconfirmed",
        )
    } else if region_exists {
        (
            format!("region {area_id_value}{coordinate_text}"),
            "region_file",
            "region_file_exists_name_unresolved",
        )
    } else {
        (
            format!("region {area_id_value}{coordinate_text}"),
            "region_id",
            "region_file_missing",
        )
    };
    LocationSemantics {
        area_id,
        x,
        y,
        label,
        kind,
        status,
    }
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn load_faction_knowledge(snapshot_root: &Path) -> FactionKnowledge {
    let path = snapshot_root.join("factions.sav");
    let Ok(contents) = fs::read_to_string(path) else {
        return FactionKnowledge::default();
    };
    let mut names = BTreeMap::new();
    for entry in contents.split('|') {
        let fields = entry.split('*').collect::<Vec<_>>();
        if fields.len() < 2
            || !fields[0]
                .chars()
                .all(|character| character.is_ascii_digit())
        {
            continue;
        }
        let name = fields[1].trim();
        if name.is_empty() || name.parse::<i64>().is_ok() {
            continue;
        }
        names
            .entry(fields[0].to_owned())
            .or_insert_with(|| name.to_owned());
    }
    let mut member_town_locations = BTreeMap::new();
    for entry in contents.split('|') {
        let fields = entry.split('*').collect::<Vec<_>>();
        if fields.len() < 4
            || !fields[0]
                .chars()
                .all(|character| character.is_ascii_digit())
        {
            continue;
        }
        let member_faction_id = fields[0].trim();
        let Some((town_faction_id, region_id)) =
            faction_town_region_candidate(snapshot_root, &fields, member_faction_id, &names)
        else {
            continue;
        };
        let town_name = names
            .get(town_faction_id)
            .cloned()
            .unwrap_or_else(|| town_faction_id.to_owned());
        member_town_locations.insert(
            member_faction_id.to_owned(),
            MemberTownLocation {
                member_faction_id: member_faction_id.to_owned(),
                town_faction_id: town_faction_id.to_owned(),
                town_name,
                region_id: region_id.to_owned(),
            },
        );
    }
    FactionKnowledge {
        names,
        member_town_locations,
    }
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn faction_town_region_candidate<'a>(
    snapshot_root: &Path,
    fields: &'a [&'a str],
    member_faction_id: &str,
    names: &BTreeMap<String, String>,
) -> Option<(&'a str, &'a str)> {
    fields
        .windows(3)
        .filter_map(|window| {
            let [marker, town_faction_id, region_id] = window else {
                return None;
            };
            let town_faction_id = town_faction_id.trim();
            let region_id = region_id.trim();
            if marker.trim() != "0"
                || town_faction_id == member_faction_id
                || !names.contains_key(town_faction_id)
                || !region_id
                    .chars()
                    .all(|character| character.is_ascii_digit())
                || !snapshot_root
                    .join("regions")
                    .join(format!("region_{region_id}.sav"))
                    .exists()
            {
                return None;
            }
            Some((town_faction_id, region_id))
        })
        .last()
}

#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
fn region_owner_name(
    region_path: &Path,
    faction_names: &BTreeMap<String, String>,
) -> Option<String> {
    let contents = fs::read_to_string(region_path).ok()?;
    let mut counts = BTreeMap::<String, usize>::new();
    for line in contents.lines() {
        let Some(arguments) = line.strip_prefix("Ownership;") else {
            continue;
        };
        for field in arguments.split('|').take(3) {
            if faction_names.contains_key(field) {
                *counts.entry(field.to_owned()).or_default() += 1;
            }
        }
    }
    counts
        .into_iter()
        .max_by(|left, right| left.1.cmp(&right.1).then_with(|| right.0.cmp(&left.0)))
        .and_then(|(owner_id, _count)| faction_names.get(&owner_id).cloned())
}

fn parse_component_id_tokens(arguments: &str) -> Vec<String> {
    arguments
        .split('|')
        .filter_map(|token| {
            let token = token.trim();
            if token.is_empty() || token == "0" {
                return None;
            }
            if token.starts_with("core_") || token.parse::<i64>().is_ok() {
                return Some(token.to_owned());
            }
            None
        })
        .collect()
}

fn summarize_source(
    snapshot_root: &Path,
    file_name: &'static str,
    file_role: &'static str,
) -> AppResult<KnownNpcSourceSummary> {
    let path = snapshot_root.join(file_name);
    if !path.exists() {
        return Ok(KnownNpcSourceSummary {
            file_role,
            present: false,
            entity_records: 0,
            humanoid_entities: 0,
            known_by_player_entities: 0,
            known_humanoid_entities: 0,
            known_player_entities: 0,
            known_humanoid_candidates: 0,
            known_candidates_with_name: 0,
            known_candidates_with_glyph: 0,
            known_candidates_with_persona: 0,
            known_candidates_with_skills: 0,
            known_candidates_with_position: 0,
            known_candidates_with_crafter: 0,
            known_candidates_with_producer: 0,
            known_candidate_component_counts: BTreeMap::new(),
            skills_summary: KnownNpcSkillsSummary::default(),
            crafter_arguments: KnownNpcArgumentSummary::default(),
            producer_arguments: KnownNpcArgumentSummary::default(),
            position_arguments: KnownNpcArgumentSummary::default(),
            member_arguments: KnownNpcArgumentSummary::default(),
            relations_arguments: KnownNpcArgumentSummary::default(),
            ability_user_arguments: KnownNpcArgumentSummary::default(),
            entities: Vec::new(),
            warnings: vec![format!("{file_name} not found in snapshot root")],
        });
    }

    let contents = fs::read_to_string(&path)
        .map_err(|error| AppError::io("read the entity SAV file", &path, error))?;
    Ok(summarize_entities(
        file_role,
        &parse_sav_entities(&contents),
    ))
}

fn parse_sav_entities(contents: &str) -> Vec<SavEntity> {
    let mut entities = Vec::new();
    let mut current = SavEntity::default();
    let mut in_set = false;

    for line in contents.lines() {
        if line == "ENTITY:" {
            finish_entity(&mut entities, &mut current);
            in_set = false;
            continue;
        }
        if line == "SET:" {
            in_set = true;
            continue;
        }
        if line.is_empty() {
            continue;
        }
        if !in_set {
            if let Some((id, _)) = line.split_once(';') {
                if id.parse::<i64>().is_ok() {
                    current.has_id = true;
                    current.entity_id = Some(id.to_owned());
                }
            }
            continue;
        }
        if let Some((component, arguments)) = line.split_once(';') {
            if !component.is_empty() {
                current
                    .components
                    .insert(component.to_owned(), arguments.to_owned());
            }
        }
    }

    finish_entity(&mut entities, &mut current);
    entities
}

fn finish_entity(entities: &mut Vec<SavEntity>, current: &mut SavEntity) {
    if current.has_id || !current.components.is_empty() {
        entities.push(std::mem::take(current));
    }
}

fn summarize_entities(file_role: &'static str, entities: &[SavEntity]) -> KnownNpcSourceSummary {
    let mut summary = KnownNpcSourceSummary {
        file_role,
        present: true,
        entity_records: 0,
        humanoid_entities: 0,
        known_by_player_entities: 0,
        known_humanoid_entities: 0,
        known_player_entities: 0,
        known_humanoid_candidates: 0,
        known_candidates_with_name: 0,
        known_candidates_with_glyph: 0,
        known_candidates_with_persona: 0,
        known_candidates_with_skills: 0,
        known_candidates_with_position: 0,
        known_candidates_with_crafter: 0,
        known_candidates_with_producer: 0,
        known_candidate_component_counts: BTreeMap::new(),
        skills_summary: KnownNpcSkillsSummary::default(),
        crafter_arguments: KnownNpcArgumentSummary::default(),
        producer_arguments: KnownNpcArgumentSummary::default(),
        position_arguments: KnownNpcArgumentSummary::default(),
        member_arguments: KnownNpcArgumentSummary::default(),
        relations_arguments: KnownNpcArgumentSummary::default(),
        ability_user_arguments: KnownNpcArgumentSummary::default(),
        entities: entities.to_vec(),
        warnings: Vec::new(),
    };

    for entity in entities {
        summary.entity_records += usize::from(entity.has_id);
        summary.humanoid_entities += usize::from(entity.has("Humanoid"));
        summary.known_by_player_entities += usize::from(entity.has("Known by player"));
        summary.known_humanoid_entities += usize::from(entity.is_known_humanoid());
        summary.known_player_entities +=
            usize::from(entity.is_known_humanoid() && entity.is_player());
        let is_candidate = entity.is_known_humanoid_candidate();
        if !is_candidate {
            continue;
        }
        summary.known_humanoid_candidates += 1;
        summary.known_candidates_with_name += usize::from(entity.has("Name"));
        summary.known_candidates_with_glyph += usize::from(entity.has("Glyph"));
        summary.known_candidates_with_persona += usize::from(entity.has("Persona"));
        summary.known_candidates_with_skills += usize::from(entity.has("Skills"));
        summary.known_candidates_with_position += usize::from(entity.has("Position"));
        summary.known_candidates_with_crafter += usize::from(entity.has("Crafter"));
        summary.known_candidates_with_producer += usize::from(entity.has("Producer"));
        if let Some(arguments) = entity.arguments("Skills") {
            observe_skills(arguments, &mut summary.skills_summary);
        }
        if let Some(arguments) = entity.arguments("Crafter") {
            summary.crafter_arguments.observe(arguments);
        }
        if let Some(arguments) = entity.arguments("Producer") {
            summary.producer_arguments.observe(arguments);
        }
        if let Some(arguments) = entity.arguments("Position") {
            summary.position_arguments.observe(arguments);
        }
        if let Some(arguments) = entity.arguments("Member") {
            summary.member_arguments.observe(arguments);
        }
        if let Some(arguments) = entity.arguments("Relations") {
            summary.relations_arguments.observe(arguments);
        }
        if let Some(arguments) = entity.arguments("Ability user") {
            summary.ability_user_arguments.observe(arguments);
        }
        for component in entity.components.keys() {
            *summary
                .known_candidate_component_counts
                .entry(component.clone())
                .or_default() += 1;
        }
    }

    summary
}

impl KnownNpcArgumentSummary {
    fn observe(&mut self, arguments: &str) {
        let pipe_fields = count_pipe_fields(arguments);
        self.candidates_with_component += 1;
        self.total_pipe_fields += pipe_fields;
        self.minimum_pipe_fields = Some(
            self.minimum_pipe_fields
                .map_or(pipe_fields, |current| current.min(pipe_fields)),
        );
        self.maximum_pipe_fields = Some(
            self.maximum_pipe_fields
                .map_or(pipe_fields, |current| current.max(pipe_fields)),
        );
        self.empty_arguments += usize::from(arguments.is_empty());
    }
}

fn observe_skills(arguments: &str, summary: &mut KnownNpcSkillsSummary) {
    let fields = arguments.split('|').collect::<Vec<_>>();
    let Some(count_field) = fields.first() else {
        summary.malformed_skill_components += 1;
        return;
    };
    let Ok(skill_count) = count_field.parse::<usize>() else {
        summary.malformed_skill_components += 1;
        return;
    };
    if fields.len().saturating_sub(1) < skill_count {
        summary.malformed_skill_components += 1;
        return;
    }

    let mut local_max_current = None;
    let mut local_max_potential = None;
    for raw_skill in fields.iter().skip(1).take(skill_count) {
        let skill_fields = raw_skill.split('*').collect::<Vec<_>>();
        if skill_fields.len() < 4 {
            summary.malformed_skill_components += 1;
            return;
        }
        let Ok(current_level) = skill_fields[1].parse::<i64>() else {
            summary.malformed_skill_components += 1;
            return;
        };
        let Ok(potential_level) = skill_fields[2].parse::<i64>() else {
            summary.malformed_skill_components += 1;
            return;
        };
        if skill_fields[3].parse::<i64>().is_err() {
            summary.malformed_skill_components += 1;
            return;
        }
        local_max_current =
            Some(local_max_current.map_or(current_level, |value: i64| value.max(current_level)));
        local_max_potential = Some(
            local_max_potential.map_or(potential_level, |value: i64| value.max(potential_level)),
        );
    }

    summary.candidates_with_parseable_skills += 1;
    summary.total_skill_entries += skill_count;
    summary.minimum_skill_entries = Some(
        summary
            .minimum_skill_entries
            .map_or(skill_count, |current| current.min(skill_count)),
    );
    summary.maximum_skill_entries = Some(
        summary
            .maximum_skill_entries
            .map_or(skill_count, |current| current.max(skill_count)),
    );
    if let Some(max_current) = local_max_current {
        summary.maximum_current_level = Some(
            summary
                .maximum_current_level
                .map_or(max_current, |current| current.max(max_current)),
        );
    }
    if let Some(max_potential) = local_max_potential {
        summary.maximum_potential_level = Some(
            summary
                .maximum_potential_level
                .map_or(max_potential, |current| current.max(max_potential)),
        );
    }
}

fn count_pipe_fields(arguments: &str) -> usize {
    if arguments.is_empty() {
        0
    } else {
        arguments.split('|').count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_generated_npc_names_without_static_template_id() {
        assert_eq!(
            parse_display_name("2385|Ilysia|||Of Ivory Sandsworn|"),
            Some("Ilysia Of Ivory Sandsworn".to_owned())
        );
        assert_eq!(
            parse_display_name("core_2_Troll_Adult|Zgred|||Brutewalker|"),
            Some("Zgred Brutewalker".to_owned())
        );
        assert_eq!(
            parse_display_name("Private NPC"),
            Some("Private NPC".to_owned())
        );
    }

    #[test]
    fn resolves_member_faction_town_as_knowledge_location() {
        let root = tempfile::tempdir().expect("root");
        fs::create_dir_all(root.path().join("regions")).expect("regions");
        fs::write(root.path().join("regions").join("region_2501.sav"), "").expect("region");
        fs::write(
            root.path().join("factions.sav"),
            "2|0|0|0|72*H1*410115|678*Dirtsnag*1123608*1*990*1*31*4*1123608*3076915*4202953*4519517*0*0*0*1*3043*0*72*2501*0",
        )
        .expect("factions");
        let resolver = LocationResolver::new(root.path());
        let position = parse_known_npc_position("0|0|-10000000|-10000000|-10000000|2501|-1");
        let (_stored_position, semantic) = resolver
            .location_candidate(Some(&position), Some("678"))
            .expect("knowledge location");
        assert_eq!(semantic.label, "H1 · region 2501");
        assert_eq!(semantic.area_id.as_deref(), Some("2501"));
        assert_eq!(semantic.kind, "knowledge_member_town");
        assert_eq!(semantic.status, "knowledge_member_town_candidate");
    }

    #[test]
    fn resolves_member_town_after_variable_workplace_list() {
        let root = tempfile::tempdir().expect("root");
        fs::create_dir_all(root.path().join("regions")).expect("regions");
        fs::write(root.path().join("regions").join("region_1770.sav"), "").expect("region");
        fs::write(
            root.path().join("factions.sav"),
            "14*Bligdeep*27630|35*Limpbun*23310*1*76657*1*4*16*28205*31108*36560*38687*41239*41526*61954*3608910*3681662*3681839*3763008*4115209*4116267*4516675*4517225*5053523*13*144&6.000000*145&6.000000*146&6.000000*147&6.000000*148&0.000000*149&0.000000*159&0.000000*161&0.000000*2100&509.000000*2111&6.000000*2114&6.000000*2138&2.000000*3093&1475.000000*8*144&-38*145&-146*146&-70*147&-301*2100&-184429*2111&-62*2114&-222*3093&-333786*0*5*57*538*2097*2107*3189*0*14*1770*0*0*0*0*0&0&0&255*0*14*0&0&0&255*",
        )
        .expect("factions");
        let resolver = LocationResolver::new(root.path());
        let position = parse_known_npc_position("0|0|-10000000|-10000000|-10000000|1770|-1");
        let (_stored_position, semantic) = resolver
            .location_candidate(Some(&position), Some("35"))
            .expect("knowledge location");
        assert_eq!(semantic.label, "Bligdeep · region 1770");
        assert_eq!(semantic.area_id.as_deref(), Some("1770"));
        assert_eq!(semantic.kind, "knowledge_member_town");
        assert_eq!(semantic.status, "knowledge_member_town_candidate");
    }

    #[test]
    fn counts_known_humanoids_without_exposing_values() {
        let contents = "ENTITY:\n1;private\nSET:\nName;Secret One\nGlyph;@\nHumanoid;1\nKnown by player;1\nSkills;2|core_secret*10*20*3|core_other*4*9*0|ability_secret\nCrafter;0|1|2\nProducer;0|1\nPosition;1|2|3\nMember;1|2|3|4\nRelations;1|2\nAbility user;1|2|3|4|5\nENTITY:\n2;private\nSET:\nName;Secret Two\nGlyph;@\nHumanoid;1\nSkills;1|core_unknown*1*2*0\nENTITY:\n3;private\nSET:\nName;Player\nGlyph;@\nHumanoid;1\nKnown by player;1\nPlayer;1\n";

        let entities = parse_sav_entities(contents);
        let summary = summarize_entities("actors", &entities);
        assert_eq!(summary.entity_records, 3);
        assert_eq!(summary.known_humanoid_entities, 2);
        assert_eq!(summary.known_player_entities, 1);
        assert_eq!(summary.known_humanoid_candidates, 1);
        assert_eq!(summary.known_candidates_with_skills, 1);
        assert_eq!(summary.known_candidates_with_crafter, 1);
        assert_eq!(summary.known_candidates_with_position, 1);
        assert_eq!(summary.skills_summary.candidates_with_parseable_skills, 1);
        assert_eq!(summary.skills_summary.total_skill_entries, 2);
        assert_eq!(summary.skills_summary.maximum_current_level, Some(10));
        assert_eq!(summary.skills_summary.maximum_potential_level, Some(20));
        assert_eq!(summary.crafter_arguments.maximum_pipe_fields, Some(3));
        assert_eq!(summary.producer_arguments.maximum_pipe_fields, Some(2));
        assert_eq!(summary.position_arguments.maximum_pipe_fields, Some(3));
        assert_eq!(summary.member_arguments.maximum_pipe_fields, Some(4));
        assert_eq!(summary.relations_arguments.maximum_pipe_fields, Some(2));
        assert_eq!(summary.ability_user_arguments.maximum_pipe_fields, Some(5));
        assert_eq!(
            summary.known_candidate_component_counts.get("Crafter"),
            Some(&1)
        );
        let report = KnownNpcReport {
            status: "known_npc_candidates_found",
            parser_version: "test",
            save_format: "test",
            metadata: SaveMetadataSummary {
                present: false,
                day: None,
                year: None,
                game_version: None,
                required_mod_count: None,
                world_name_present: false,
                player_name_present: false,
                status: "missing",
                warnings: Vec::new(),
            },
            total_known_humanoid_candidates: summary.known_humanoid_candidates,
            total_known_player_entities: summary.known_player_entities,
            candidates: known_npc_candidates(
                &summary,
                &KnownNpcSourceSummary {
                    file_role: "player",
                    present: true,
                    entity_records: 0,
                    humanoid_entities: 0,
                    known_by_player_entities: 0,
                    known_humanoid_entities: 0,
                    known_player_entities: 0,
                    known_humanoid_candidates: 0,
                    known_candidates_with_name: 0,
                    known_candidates_with_glyph: 0,
                    known_candidates_with_persona: 0,
                    known_candidates_with_skills: 0,
                    known_candidates_with_position: 0,
                    known_candidates_with_crafter: 0,
                    known_candidates_with_producer: 0,
                    known_candidate_component_counts: BTreeMap::new(),
                    skills_summary: KnownNpcSkillsSummary::default(),
                    crafter_arguments: KnownNpcArgumentSummary::default(),
                    producer_arguments: KnownNpcArgumentSummary::default(),
                    position_arguments: KnownNpcArgumentSummary::default(),
                    member_arguments: KnownNpcArgumentSummary::default(),
                    relations_arguments: KnownNpcArgumentSummary::default(),
                    ability_user_arguments: KnownNpcArgumentSummary::default(),
                    entities: Vec::new(),
                    warnings: Vec::new(),
                },
                &KnownNpcFilters::default(),
            ),
            sources: vec![summary],
            note: "test".to_owned(),
        };
        assert_eq!(report.candidates.len(), 1);
        assert_eq!(report.candidates[0].skills.len(), 2);
        assert_eq!(report.candidates[0].skills[0].skill_id, "core_secret");
        assert_eq!(
            report.candidates[0]
                .position
                .as_ref()
                .expect("position")
                .field_count,
            3
        );
        let serialized = serde_json::to_string(&report).expect("serialize report");
        assert!(!serialized.contains("Secret"));
        assert!(!serialized.contains("private"));
    }
}
