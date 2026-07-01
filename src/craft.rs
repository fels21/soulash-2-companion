use crate::error::{AppError, AppResult};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct CraftSearchReport {
    pub status: &'static str,
    pub query: String,
    pub static_database: PathBuf,
    pub save_database: PathBuf,
    pub matched_recipes: usize,
    pub known_npcs: usize,
    pub persisted_results: usize,
    pub results: Vec<CraftCandidateResult>,
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct CraftSearchOptions {
    pub only_actionable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftRulesReport {
    pub status: &'static str,
    pub static_database: PathBuf,
    pub save_database: PathBuf,
    pub recipe_requirements: usize,
    pub recipes_with_requirements: usize,
    pub known_npcs: usize,
    pub npc_skill_rows: usize,
    pub crafter_recipe_candidates: usize,
    pub producer_entry_candidates: usize,
    pub unknown_mod_priority_sources: usize,
    pub blockers: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CrafterExplanationReport {
    pub status: &'static str,
    pub static_database: PathBuf,
    pub save_database: PathBuf,
    pub total_tokens: usize,
    pub distinct_tokens: usize,
    pub matching_recipe_tokens: usize,
    pub matching_item_tokens: usize,
    pub numeric_tokens: usize,
    pub unresolved_tokens: usize,
    pub npcs_with_static_matches: usize,
    pub samples: Vec<CrafterTokenSample>,
    pub blockers: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CrafterTokenSample {
    pub npc_alias: String,
    pub token: String,
    pub match_kind: String,
    pub item_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftCandidateResult {
    pub item_id: String,
    pub item_name: Option<String>,
    pub recipe_id: String,
    pub npc_alias: Option<String>,
    pub npc_display_name: Option<String>,
    pub npc_location: Option<NpcLocationHint>,
    pub status: CraftabilityStatus,
    pub required_skill_id: Option<String>,
    pub required_skill_level: Option<i64>,
    pub npc_skill_level: Option<i64>,
    pub matched_skill_ids: Vec<String>,
    pub missing_skill_ids: Vec<String>,
    pub evidence: Vec<String>,
    pub unmet_requirements: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NpcLocationHint {
    pub label: String,
    pub area_id: Option<String>,
    pub x: Option<i64>,
    pub y: Option<i64>,
    pub semantic_kind: String,
    pub semantic_status: String,
    pub raw_fields: Vec<String>,
    pub status: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CraftabilityStatus {
    CandidateByExplicitCrafterUnconfirmed,
    CandidateBySkillAndLevelUnconfirmed,
    CandidateBySkillUnconfirmed,
    InsufficientSkillLevel,
    MissingSkill,
    MissingCrafterRole,
    MissingRecipeMilestone,
    UnknownRequirements,
    NoKnownNpcData,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct RecipeCandidate {
    item_id: String,
    item_name: Option<String>,
    recipe_id: String,
    requirements: Vec<RecipeRequirement>,
    unlock_milestone_ids: Vec<String>,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct RecipeRequirement {
    skill_id: String,
    required_level: Option<i64>,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct KnownNpcCraftData {
    alias: String,
    display_name: Option<String>,
    location: Option<NpcLocationHint>,
    has_crafter: bool,
    skills: Vec<NpcSkillLevel>,
    craft_milestone_candidates: Vec<String>,
    crafter_recipe_candidates: Vec<String>,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
struct NpcSkillLevel {
    skill_id: String,
    current_level: i64,
}

#[cfg(feature = "sqlite-inspection")]
pub fn who_can_craft(
    static_database: &Path,
    save_database: &Path,
    query: &str,
) -> AppResult<CraftSearchReport> {
    who_can_craft_with_options(
        static_database,
        save_database,
        query,
        &CraftSearchOptions::default(),
    )
}

#[cfg(feature = "sqlite-inspection")]
pub fn who_can_craft_with_options(
    static_database: &Path,
    save_database: &Path,
    query: &str,
    options: &CraftSearchOptions,
) -> AppResult<CraftSearchReport> {
    let static_connection = open_database(static_database, "static")?;
    let mut save_connection = open_database(save_database, "de save")?;
    let normalized_query = format!("%{}%", query.to_lowercase());
    let recipes = load_recipe_candidates(&static_connection, static_database, &normalized_query)?;
    let npcs = load_known_npcs(
        &save_connection,
        save_database,
        &static_connection,
        static_database,
    )?;
    let mut results = Vec::new();

    if npcs.is_empty() {
        for recipe in &recipes {
            results.push(CraftCandidateResult {
                item_id: recipe.item_id.clone(),
                item_name: recipe.item_name.clone(),
                recipe_id: recipe.recipe_id.clone(),
                npc_alias: None,
                npc_display_name: None,
                npc_location: None,
                status: CraftabilityStatus::NoKnownNpcData,
                matched_skill_ids: Vec::new(),
                required_skill_id: recipe
                    .requirements
                    .first()
                    .map(|requirement| requirement.skill_id.clone()),
                required_skill_level: recipe
                    .requirements
                    .first()
                    .and_then(|requirement| requirement.required_level),
                npc_skill_level: None,
                missing_skill_ids: recipe
                    .requirements
                    .iter()
                    .map(|requirement| requirement.skill_id.clone())
                    .collect(),
                evidence: vec!["static_recipe_candidate".to_owned()],
                unmet_requirements: vec!["no_known_npcs_indexed".to_owned()],
            });
        }
    } else {
        for recipe in &recipes {
            let explicit_matches = npcs
                .iter()
                .filter(|npc| npc_has_explicit_recipe_candidate(npc, recipe))
                .collect::<Vec<_>>();
            if recipe.requirements.is_empty() {
                if explicit_matches.is_empty() {
                    results.push(CraftCandidateResult {
                        item_id: recipe.item_id.clone(),
                        item_name: recipe.item_name.clone(),
                        recipe_id: recipe.recipe_id.clone(),
                        npc_alias: None,
                        npc_display_name: None,
                        npc_location: None,
                        status: CraftabilityStatus::UnknownRequirements,
                        required_skill_id: None,
                        required_skill_level: None,
                        npc_skill_level: None,
                        matched_skill_ids: Vec::new(),
                        missing_skill_ids: Vec::new(),
                        evidence: vec!["static_recipe_candidate".to_owned()],
                        unmet_requirements: vec!["no_skill_requirement_confirmed".to_owned()],
                    });
                } else {
                    for npc in explicit_matches {
                        results.push(CraftCandidateResult {
                            item_id: recipe.item_id.clone(),
                            item_name: recipe.item_name.clone(),
                            recipe_id: recipe.recipe_id.clone(),
                            npc_alias: Some(npc.alias.clone()),
                            npc_display_name: npc.display_name.clone(),
                            npc_location: npc.location.clone(),
                            status: CraftabilityStatus::CandidateByExplicitCrafterUnconfirmed,
                            required_skill_id: None,
                            required_skill_level: None,
                            npc_skill_level: None,
                            matched_skill_ids: Vec::new(),
                            missing_skill_ids: Vec::new(),
                            evidence: vec![
                                "static_recipe_candidate".to_owned(),
                                "known_npc_candidate".to_owned(),
                                "crafter_component_recipe_candidate".to_owned(),
                            ],
                            unmet_requirements: vec![
                                "craftability_rules_unconfirmed".to_owned(),
                                "crafter_semantics_unconfirmed".to_owned(),
                                "no_skill_requirement_confirmed".to_owned(),
                            ],
                        });
                    }
                }
                continue;
            }
            let candidate_npcs = if explicit_matches.is_empty() {
                npcs.iter().collect::<Vec<_>>()
            } else {
                explicit_matches
            };
            for npc in candidate_npcs {
                let matched = recipe
                    .requirements
                    .iter()
                    .filter(|requirement| npc_skill(npc, &requirement.skill_id).is_some())
                    .map(|requirement| requirement.skill_id.clone())
                    .collect::<Vec<_>>();
                let missing = recipe
                    .requirements
                    .iter()
                    .filter(|requirement| {
                        !matched.iter().any(|known| known == &requirement.skill_id)
                    })
                    .map(|requirement| requirement.skill_id.clone())
                    .collect::<Vec<_>>();
                let insufficient = recipe.requirements.iter().find(|requirement| {
                    requirement.required_level.is_some_and(|required_level| {
                        npc_skill(npc, &requirement.skill_id)
                            .is_some_and(|skill| skill.current_level < required_level)
                    })
                });
                let explicit = npc_has_explicit_recipe_candidate(npc, recipe);
                let milestone_missing =
                    !explicit && !npc_has_recipe_milestone_candidate(npc, recipe);
                let status = if explicit {
                    CraftabilityStatus::CandidateByExplicitCrafterUnconfirmed
                } else if !missing.is_empty() {
                    CraftabilityStatus::MissingSkill
                } else if insufficient.is_some() {
                    CraftabilityStatus::InsufficientSkillLevel
                } else if !npc.has_crafter {
                    CraftabilityStatus::MissingCrafterRole
                } else if milestone_missing {
                    CraftabilityStatus::MissingRecipeMilestone
                } else if recipe
                    .requirements
                    .iter()
                    .any(|requirement| requirement.required_level.is_some())
                {
                    CraftabilityStatus::CandidateBySkillAndLevelUnconfirmed
                } else {
                    CraftabilityStatus::CandidateBySkillUnconfirmed
                };
                let primary_requirement = recipe.requirements.first();
                results.push(CraftCandidateResult {
                    item_id: recipe.item_id.clone(),
                    item_name: recipe.item_name.clone(),
                    recipe_id: recipe.recipe_id.clone(),
                    npc_alias: Some(npc.alias.clone()),
                    npc_display_name: npc.display_name.clone(),
                    npc_location: npc.location.clone(),
                    status,
                    required_skill_id: primary_requirement
                        .map(|requirement| requirement.skill_id.clone()),
                    required_skill_level: primary_requirement
                        .and_then(|requirement| requirement.required_level),
                    npc_skill_level: primary_requirement.and_then(|requirement| {
                        npc_skill(npc, &requirement.skill_id).map(|skill| skill.current_level)
                    }),
                    matched_skill_ids: matched,
                    missing_skill_ids: missing,
                    evidence: craft_evidence(explicit, !milestone_missing),
                    unmet_requirements: craft_unmet_requirements(
                        insufficient.is_some(),
                        !npc.has_crafter,
                        milestone_missing,
                    ),
                });
            }
        }
    }

    if options.only_actionable {
        results.retain(|result| result.status.is_actionable_candidate());
    }

    let persisted_results =
        persist_craft_results(&mut save_connection, save_database, query, &results)?;

    Ok(CraftSearchReport {
        status: if results.is_empty() { "not_found" } else { "unconfirmed_results" },
        query: query.to_owned(),
        static_database: static_database.to_path_buf(),
        save_database: save_database.to_path_buf(),
        matched_recipes: recipes.len(),
        known_npcs: npcs.len(),
        persisted_results,
        results,
        note: "Conservative results persisted in the save database; no entry confirms craftability until full rules and mod priority are validated.".to_owned(),
    })
}

impl CraftabilityStatus {
    #[cfg_attr(not(feature = "sqlite-inspection"), allow(dead_code))]
    fn is_actionable_candidate(self) -> bool {
        matches!(
            self,
            Self::CandidateByExplicitCrafterUnconfirmed
                | Self::CandidateBySkillAndLevelUnconfirmed
                | Self::CandidateBySkillUnconfirmed
        )
    }
}

#[cfg(feature = "sqlite-inspection")]
pub fn explain_craft_rules(
    static_database: &Path,
    save_database: &Path,
) -> AppResult<CraftRulesReport> {
    let static_connection = open_database(static_database, "static")?;
    let save_connection = open_database(save_database, "de save")?;
    let recipe_requirements = table_count(
        &static_connection,
        static_database,
        "static_recipe_requirements",
    )?;
    let recipes_with_requirements = distinct_count(
        &static_connection,
        static_database,
        "static_recipe_requirements",
        "recipe_id",
    )?;
    let known_npcs = latest_save_table_count(&save_connection, save_database, "known_npcs")?;
    let npc_skill_rows =
        latest_save_child_table_count(&save_connection, save_database, "npc_skills")?;
    let crafter_recipe_candidates =
        latest_save_child_table_count(&save_connection, save_database, "npc_crafter_recipes")?;
    let producer_entry_candidates =
        latest_save_child_table_count(&save_connection, save_database, "npc_producer_entries")?;
    let unknown_mod_priority_sources = static_connection
        .query_row(
            "SELECT count(*) FROM sources WHERE priority_status <> 'confirmed_single_core'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|error| sqlite_error(static_database, error))?
        as usize;
    let mut blockers = Vec::new();
    if recipe_requirements == 0 {
        blockers.push("recipe_skill_requirements_not_indexed".to_owned());
    }
    if crafter_recipe_candidates == 0 {
        blockers.push("crafter_component_candidates_not_found".to_owned());
    }
    if unknown_mod_priority_sources > 0 {
        blockers.push("mod_priority_unknown".to_owned());
    }

    Ok(CraftRulesReport {
        status: if blockers.is_empty() { "actionable_candidates" } else { "blocked_or_partial" },
        static_database: static_database.to_path_buf(),
        save_database: save_database.to_path_buf(),
        recipe_requirements,
        recipes_with_requirements,
        known_npcs,
        npc_skill_rows,
        crafter_recipe_candidates,
        producer_entry_candidates,
        unknown_mod_priority_sources,
        blockers,
        note: "Conservative diagnostic: counts available evidence for craft resolution without confirming rules yet.".to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
pub fn explain_crafter(
    static_database: &Path,
    save_database: &Path,
) -> AppResult<CrafterExplanationReport> {
    let static_connection = open_database(static_database, "static")?;
    let save_connection = open_database(save_database, "de save")?;
    attach_static_database(&save_connection, save_database, static_database)?;
    let total_tokens =
        latest_save_child_table_count(&save_connection, save_database, "npc_crafter_recipes")?;
    let distinct_tokens = latest_save_child_distinct_count(
        &save_connection,
        save_database,
        "npc_crafter_recipes",
        "recipe_id",
    )?;
    let matching_recipe_tokens = crafter_match_count(
        &save_connection,
        save_database,
        "static_db.static_recipes",
        "recipe_id",
    )?;
    let matching_item_tokens = crafter_match_count(
        &save_connection,
        save_database,
        "static_db.static_items",
        "item_id",
    )?;
    let numeric_tokens = latest_save_numeric_crafter_count(&save_connection, save_database)?;
    let unresolved_tokens = latest_save_unresolved_crafter_count(&save_connection, save_database)?;
    let npcs_with_static_matches =
        latest_save_npcs_with_crafter_static_matches(&save_connection, save_database)?;
    let samples = load_crafter_samples(&save_connection, save_database)?;
    let unknown_mod_priority_sources = static_connection
        .query_row(
            "SELECT count(*) FROM sources WHERE priority_status <> 'confirmed_single_core'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|error| sqlite_error(static_database, error))?
        as usize;
    let mut blockers = Vec::new();
    if unknown_mod_priority_sources > 0 {
        blockers.push("mod_priority_unknown".to_owned());
    }
    if total_tokens == 0 {
        blockers.push("crafter_component_candidates_not_found".to_owned());
    }
    if matching_recipe_tokens + matching_item_tokens == 0 {
        blockers.push("crafter_tokens_do_not_match_static_index".to_owned());
    }

    Ok(CrafterExplanationReport {
        status: if blockers.is_empty() { "actionable_candidates" } else { "blocked_or_partial" },
        static_database: static_database.to_path_buf(),
        save_database: save_database.to_path_buf(),
        total_tokens,
        distinct_tokens,
        matching_recipe_tokens,
        matching_item_tokens,
        numeric_tokens,
        unresolved_tokens,
        npcs_with_static_matches,
        samples,
        blockers,
        note: "Crafter token diagnostic: matches against static recipes/items are candidate evidence, not final confirmation.".to_owned(),
    })
}

#[cfg(feature = "sqlite-inspection")]
fn craft_evidence(explicit: bool, milestone_matched: bool) -> Vec<String> {
    let mut evidence = vec![
        "static_recipe_candidate".to_owned(),
        "known_npc_candidate".to_owned(),
        "skill_level_requirement_candidate".to_owned(),
    ];
    if explicit {
        evidence.push("crafter_component_recipe_candidate".to_owned());
    } else if milestone_matched {
        evidence.push("recipe_milestone_candidate".to_owned());
    }
    evidence
}

#[cfg(feature = "sqlite-inspection")]
fn craft_unmet_requirements(
    insufficient_skill_level: bool,
    missing_crafter_role: bool,
    missing_recipe_milestone: bool,
) -> Vec<String> {
    let mut unmet = vec![
        "craftability_rules_unconfirmed".to_owned(),
        "crafter_semantics_unconfirmed".to_owned(),
        "mod_priority_unconfirmed".to_owned(),
    ];
    if insufficient_skill_level {
        unmet.push("skill_level_requirement_not_met".to_owned());
    }
    if missing_crafter_role {
        unmet.push("npc_has_no_crafter_component".to_owned());
    }
    if missing_recipe_milestone {
        unmet.push("recipe_milestone_not_known_by_npc".to_owned());
    }
    unmet
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn who_can_craft(
    static_database: &Path,
    save_database: &Path,
    _query: &str,
) -> AppResult<CraftSearchReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include SQLite craft resolution.",
        "The sqlite-inspection feature is disabled.",
        Some(static_database),
        format!(
            "Build with the default sqlite-inspection feature and also check {}.",
            save_database.display()
        ),
    ))
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn who_can_craft_with_options(
    static_database: &Path,
    save_database: &Path,
    query: &str,
    _options: &CraftSearchOptions,
) -> AppResult<CraftSearchReport> {
    who_can_craft(static_database, save_database, query)
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn explain_craft_rules(
    static_database: &Path,
    save_database: &Path,
) -> AppResult<CraftRulesReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include SQLite craft diagnostics.",
        "The sqlite-inspection feature is disabled.",
        Some(static_database),
        format!(
            "Build with the default sqlite-inspection feature and also check {}.",
            save_database.display()
        ),
    ))
}

#[cfg(not(feature = "sqlite-inspection"))]
pub fn explain_crafter(
    static_database: &Path,
    save_database: &Path,
) -> AppResult<CrafterExplanationReport> {
    Err(AppError::new(
        "sqlite_feature_disabled",
        "This build does not include SQLite Crafter diagnostics.",
        "The sqlite-inspection feature is disabled.",
        Some(static_database),
        format!(
            "Build with the default sqlite-inspection feature and also check {}.",
            save_database.display()
        ),
    ))
}

#[cfg(feature = "sqlite-inspection")]
fn open_database(path: &Path, label: &str) -> AppResult<rusqlite::Connection> {
    rusqlite::Connection::open(path).map_err(|error| {
        AppError::new(
            "sqlite_open_failed",
            format!("Could not open SQLite index {label}."),
            error.to_string(),
            Some(path),
            "Rebuild the index and try again.",
        )
    })
}

#[cfg(feature = "sqlite-inspection")]
fn load_recipe_candidates(
    connection: &rusqlite::Connection,
    database_path: &Path,
    query: &str,
) -> AppResult<Vec<RecipeCandidate>> {
    let mut statement = connection
        .prepare(
            "SELECT i.item_id, i.name, r.recipe_id
             FROM static_recipes r
             JOIN static_entities e ON e.id = r.static_entity_id
             JOIN source_files f ON f.id = e.source_file_id
             LEFT JOIN static_items i ON i.static_entity_id = e.id
             WHERE (
                    e.search_entity_id LIKE ?1
                    OR (e.search_display_name IS NOT NULL AND e.search_display_name LIKE ?1)
                    OR lower(r.recipe_id) LIKE ?1
               )
               AND f.relative_path NOT LIKE 'translations/%'
               AND f.relative_path NOT LIKE 'translations\\%'
             ORDER BY i.name, i.item_id, r.recipe_id
             LIMIT 50",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([query], |row| {
            Ok(RecipeCandidate {
                item_id: row
                    .get::<_, Option<String>>(0)?
                    .unwrap_or_else(|| row.get(2).unwrap_or_default()),
                item_name: row.get(1)?,
                recipe_id: row.get(2)?,
                requirements: Vec::new(),
                unlock_milestone_ids: Vec::new(),
            })
        })
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut recipes = Vec::new();
    for row in rows {
        let mut recipe = row.map_err(|error| sqlite_error(database_path, error))?;
        recipe.requirements =
            load_recipe_requirements(connection, database_path, &recipe.recipe_id)?;
        recipe.unlock_milestone_ids =
            load_recipe_unlock_milestones(connection, database_path, &recipe.recipe_id)?;
        recipes.push(recipe);
    }
    Ok(recipes)
}

#[cfg(feature = "sqlite-inspection")]
fn load_recipe_requirements(
    connection: &rusqlite::Connection,
    database_path: &Path,
    recipe_id: &str,
) -> AppResult<Vec<RecipeRequirement>> {
    let mut statement = connection
        .prepare(
            "SELECT DISTINCT skill_id, required_level
             FROM static_recipe_requirements
             WHERE recipe_id = ?1
             ORDER BY skill_id",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([recipe_id], |row| {
            Ok(RecipeRequirement {
                skill_id: row.get(0)?,
                required_level: row.get(1)?,
            })
        })
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut requirements = Vec::new();
    for row in rows {
        requirements.push(row.map_err(|error| sqlite_error(database_path, error))?);
    }
    Ok(requirements)
}

#[cfg(feature = "sqlite-inspection")]
fn load_recipe_unlock_milestones(
    connection: &rusqlite::Connection,
    database_path: &Path,
    recipe_id: &str,
) -> AppResult<Vec<String>> {
    let mut statement = connection
        .prepare(
            "SELECT DISTINCT e.entity_id
             FROM static_recipe_requirements req
             JOIN static_entities e ON e.id = req.static_entity_id
             WHERE req.recipe_id = ?1
             ORDER BY e.entity_id",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([recipe_id], |row| row.get::<_, String>(0))
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut milestones = Vec::new();
    for row in rows {
        milestones.push(row.map_err(|error| sqlite_error(database_path, error))?);
    }
    Ok(milestones)
}

#[cfg(feature = "sqlite-inspection")]
fn load_known_npcs(
    connection: &rusqlite::Connection,
    database_path: &Path,
    static_connection: &rusqlite::Connection,
    static_database_path: &Path,
) -> AppResult<Vec<KnownNpcCraftData>> {
    let mut statement = connection
        .prepare(
            "SELECT id, alias, display_name, has_crafter
             FROM known_npcs
             WHERE save_id = (SELECT max(id) FROM saves)
             ORDER BY alias
             LIMIT 500",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, i64>(3)? != 0,
            ))
        })
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut npcs = Vec::new();
    for row in rows {
        let (npc_id, alias, display_name, has_crafter) =
            row.map_err(|error| sqlite_error(database_path, error))?;
        npcs.push(KnownNpcCraftData {
            alias,
            display_name: resolve_npc_display_name(
                static_connection,
                static_database_path,
                display_name.as_deref(),
            )?,
            location: load_npc_location(connection, database_path, npc_id)?,
            has_crafter,
            skills: load_npc_skills(connection, database_path, npc_id)?,
            craft_milestone_candidates: load_npc_craft_milestones(
                connection,
                database_path,
                npc_id,
            )?,
            crafter_recipe_candidates: load_npc_crafter_recipe_candidates(
                connection,
                database_path,
                npc_id,
            )?,
        });
    }
    Ok(npcs)
}

#[cfg(feature = "sqlite-inspection")]
fn load_npc_location(
    connection: &rusqlite::Connection,
    database_path: &Path,
    npc_id: i64,
) -> AppResult<Option<NpcLocationHint>> {
    let mut statement = connection
        .prepare(
            "SELECT raw_fields, status, area_id, x, y, semantic_label, semantic_kind, semantic_status
             FROM npc_locations WHERE npc_id = ?1 ORDER BY id LIMIT 1",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut rows = statement
        .query([npc_id])
        .map_err(|error| sqlite_error(database_path, error))?;
    let Some(row) = rows
        .next()
        .map_err(|error| sqlite_error(database_path, error))?
    else {
        return Ok(None);
    };
    let raw_fields = row
        .get::<_, String>(0)
        .map_err(|error| sqlite_error(database_path, error))?
        .split('|')
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    Ok(Some(NpcLocationHint {
        label: row
            .get::<_, Option<String>>(5)
            .map_err(|error| sqlite_error(database_path, error))?
            .unwrap_or_else(|| format_position_label(&raw_fields)),
        area_id: row
            .get::<_, Option<String>>(2)
            .map_err(|error| sqlite_error(database_path, error))?
            .or_else(|| raw_fields.get(5).cloned()),
        x: row
            .get::<_, Option<i64>>(3)
            .map_err(|error| sqlite_error(database_path, error))?,
        y: row
            .get::<_, Option<i64>>(4)
            .map_err(|error| sqlite_error(database_path, error))?,
        semantic_kind: row
            .get::<_, Option<String>>(6)
            .map_err(|error| sqlite_error(database_path, error))?
            .unwrap_or_else(|| "position_fields".to_owned()),
        semantic_status: row
            .get::<_, Option<String>>(7)
            .map_err(|error| sqlite_error(database_path, error))?
            .unwrap_or_else(|| "field_order_unconfirmed".to_owned()),
        raw_fields,
        status: row
            .get(1)
            .map_err(|error| sqlite_error(database_path, error))?,
    }))
}

#[cfg(feature = "sqlite-inspection")]
fn format_position_label(fields: &[String]) -> String {
    if fields.is_empty() {
        return "structural location without fields".to_owned();
    }
    if fields.len() < 6 {
        return format!("position {}", fields.join(" / "));
    }
    let area = fields.get(5).map_or("unknown zone", String::as_str);
    let x = fields.get(2).map_or("?", String::as_str);
    let y = fields.get(3).map_or("?", String::as_str);
    if x == "-10000000" || y == "-10000000" {
        return format!("zone {area} · stale coordinates");
    }
    format!("zone {area} · x {x}, y {y}")
}

#[cfg(feature = "sqlite-inspection")]
fn resolve_npc_display_name(
    connection: &rusqlite::Connection,
    database_path: &Path,
    raw_name: Option<&str>,
) -> AppResult<Option<String>> {
    let Some(raw_name) = raw_name.filter(|value| !value.trim().is_empty()) else {
        return Ok(None);
    };
    if !is_static_template_reference(raw_name) {
        return Ok(Some(raw_name.to_owned()));
    }
    let mut statement = connection
        .prepare(
            "SELECT e.display_name
             FROM static_entities e
             JOIN source_files f ON f.id = e.source_file_id
             WHERE e.entity_id = ?1 AND e.display_name IS NOT NULL
             ORDER BY CASE WHEN f.relative_path LIKE 'translations/%' THEN 1 ELSE 0 END,
                      length(e.display_name),
                      e.display_name
             LIMIT 1",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut rows = statement
        .query([raw_name])
        .map_err(|error| sqlite_error(database_path, error))?;
    if let Some(row) = rows
        .next()
        .map_err(|error| sqlite_error(database_path, error))?
    {
        return row
            .get::<_, Option<String>>(0)
            .map_err(|error| sqlite_error(database_path, error));
    }
    Ok(Some(raw_name.to_owned()))
}

#[cfg(feature = "sqlite-inspection")]
fn is_static_template_reference(value: &str) -> bool {
    value.chars().all(|character| character.is_ascii_digit()) || value.starts_with("core_2_")
}

#[cfg(feature = "sqlite-inspection")]
fn load_npc_skills(
    connection: &rusqlite::Connection,
    database_path: &Path,
    npc_id: i64,
) -> AppResult<Vec<NpcSkillLevel>> {
    let mut statement = connection
        .prepare("SELECT skill_id, max(current_level) FROM npc_skills WHERE npc_id = ?1 GROUP BY skill_id ORDER BY skill_id")
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([npc_id], |row| {
            Ok(NpcSkillLevel {
                skill_id: row.get(0)?,
                current_level: row.get(1)?,
            })
        })
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut skills = Vec::new();
    for row in rows {
        skills.push(row.map_err(|error| sqlite_error(database_path, error))?);
    }
    Ok(skills)
}

#[cfg(feature = "sqlite-inspection")]
fn load_npc_craft_milestones(
    connection: &rusqlite::Connection,
    database_path: &Path,
    npc_id: i64,
) -> AppResult<Vec<String>> {
    let mut statement = connection
        .prepare(
            "SELECT DISTINCT milestone_id
             FROM npc_craft_milestones
             WHERE npc_id = ?1
             ORDER BY milestone_id",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([npc_id], |row| row.get::<_, String>(0))
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut milestones = Vec::new();
    for row in rows {
        milestones.push(row.map_err(|error| sqlite_error(database_path, error))?);
    }
    Ok(milestones)
}

#[cfg(feature = "sqlite-inspection")]
fn load_npc_crafter_recipe_candidates(
    connection: &rusqlite::Connection,
    database_path: &Path,
    npc_id: i64,
) -> AppResult<Vec<String>> {
    let mut statement = connection
        .prepare("SELECT DISTINCT recipe_id FROM npc_crafter_recipes WHERE npc_id = ?1 ORDER BY recipe_id")
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([npc_id], |row| row.get::<_, String>(0))
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut recipes = Vec::new();
    for row in rows {
        recipes.push(row.map_err(|error| sqlite_error(database_path, error))?);
    }
    Ok(recipes)
}

#[cfg(feature = "sqlite-inspection")]
fn npc_skill<'a>(npc: &'a KnownNpcCraftData, skill_id: &str) -> Option<&'a NpcSkillLevel> {
    npc.skills.iter().find(|skill| skill.skill_id == skill_id)
}

#[cfg(feature = "sqlite-inspection")]
fn npc_has_explicit_recipe_candidate(npc: &KnownNpcCraftData, recipe: &RecipeCandidate) -> bool {
    npc.crafter_recipe_candidates.iter().any(|candidate| {
        candidate.eq_ignore_ascii_case(&recipe.recipe_id)
            || candidate.eq_ignore_ascii_case(&recipe.item_id)
    })
}

#[cfg(feature = "sqlite-inspection")]
fn npc_has_recipe_milestone_candidate(npc: &KnownNpcCraftData, recipe: &RecipeCandidate) -> bool {
    recipe.unlock_milestone_ids.is_empty()
        || recipe.unlock_milestone_ids.iter().any(|milestone_id| {
            npc.craft_milestone_candidates
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(milestone_id))
        })
}

#[cfg(feature = "sqlite-inspection")]
fn persist_craft_results(
    connection: &mut rusqlite::Connection,
    database_path: &Path,
    query: &str,
    results: &[CraftCandidateResult],
) -> AppResult<usize> {
    use rusqlite::params;

    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS craftability_results (
                 id INTEGER PRIMARY KEY,
                 query TEXT NOT NULL,
                 item_id TEXT NOT NULL,
                 recipe_id TEXT NOT NULL,
                 npc_alias TEXT,
                 status TEXT NOT NULL,
                 required_skill_id TEXT,
                 required_skill_level INTEGER,
                 npc_skill_level INTEGER,
                 matched_skill_ids TEXT NOT NULL,
                 missing_skill_ids TEXT NOT NULL,
                 evidence TEXT NOT NULL,
                 unmet_requirements TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_craftability_results_query ON craftability_results(query);",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let transaction = connection
        .transaction()
        .map_err(|error| sqlite_error(database_path, error))?;
    transaction
        .execute("DELETE FROM craftability_results WHERE query = ?1", [query])
        .map_err(|error| sqlite_error(database_path, error))?;
    for result in results {
        transaction
            .execute(
                "INSERT INTO craftability_results (query, item_id, recipe_id, npc_alias, status, required_skill_id, required_skill_level, npc_skill_level, matched_skill_ids, missing_skill_ids, evidence, unmet_requirements)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    query,
                    result.item_id,
                    result.recipe_id,
                    result.npc_alias,
                    format!("{:?}", result.status),
                    result.required_skill_id,
                    result.required_skill_level,
                    result.npc_skill_level,
                    result.matched_skill_ids.join("|"),
                    result.missing_skill_ids.join("|"),
                    result.evidence.join("|"),
                    result.unmet_requirements.join("|"),
                ],
            )
            .map_err(|error| sqlite_error(database_path, error))?;
    }
    transaction
        .commit()
        .map_err(|error| sqlite_error(database_path, error))?;
    Ok(results.len())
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
fn latest_save_table_count(
    connection: &rusqlite::Connection,
    path: &Path,
    table: &str,
) -> AppResult<usize> {
    let sql = format!("SELECT count(*) FROM {table} WHERE save_id = (SELECT max(id) FROM saves)");
    let count: i64 = connection
        .query_row(&sql, [], |row| row.get(0))
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn latest_save_child_table_count(
    connection: &rusqlite::Connection,
    path: &Path,
    table: &str,
) -> AppResult<usize> {
    let sql = format!(
        "SELECT count(*)
         FROM {table} child
         JOIN known_npcs npc ON npc.id = child.npc_id
         WHERE npc.save_id = (SELECT max(id) FROM saves)"
    );
    let count: i64 = connection
        .query_row(&sql, [], |row| row.get(0))
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn latest_save_child_distinct_count(
    connection: &rusqlite::Connection,
    path: &Path,
    table: &str,
    column: &str,
) -> AppResult<usize> {
    let sql = format!(
        "SELECT count(DISTINCT child.{column})
         FROM {table} child
         JOIN known_npcs npc ON npc.id = child.npc_id
         WHERE npc.save_id = (SELECT max(id) FROM saves)"
    );
    let count: i64 = connection
        .query_row(&sql, [], |row| row.get(0))
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn crafter_match_count(
    connection: &rusqlite::Connection,
    path: &Path,
    static_table: &str,
    static_column: &str,
) -> AppResult<usize> {
    let sql = format!(
        "SELECT count(*)
         FROM npc_crafter_recipes child
         JOIN known_npcs npc ON npc.id = child.npc_id
         WHERE npc.save_id = (SELECT max(id) FROM saves)
           AND EXISTS (SELECT 1 FROM {static_table} static WHERE static.{static_column} = child.recipe_id)"
    );
    let count: i64 = connection
        .query_row(&sql, [], |row| row.get(0))
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn latest_save_numeric_crafter_count(
    connection: &rusqlite::Connection,
    path: &Path,
) -> AppResult<usize> {
    let count: i64 = connection
        .query_row(
            "SELECT count(*)
             FROM npc_crafter_recipes child
             JOIN known_npcs npc ON npc.id = child.npc_id
             WHERE npc.save_id = (SELECT max(id) FROM saves)
               AND child.recipe_id GLOB '[0-9]*'
               AND child.recipe_id NOT GLOB '*[^0-9]*'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn latest_save_unresolved_crafter_count(
    connection: &rusqlite::Connection,
    path: &Path,
) -> AppResult<usize> {
    let count: i64 = connection
        .query_row(
            "SELECT count(*)
             FROM npc_crafter_recipes child
             JOIN known_npcs npc ON npc.id = child.npc_id
             WHERE npc.save_id = (SELECT max(id) FROM saves)
               AND NOT EXISTS (SELECT 1 FROM static_db.static_recipes recipe WHERE recipe.recipe_id = child.recipe_id)
               AND NOT EXISTS (SELECT 1 FROM static_db.static_items item WHERE item.item_id = child.recipe_id)",
            [],
            |row| row.get(0),
        )
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn latest_save_npcs_with_crafter_static_matches(
    connection: &rusqlite::Connection,
    path: &Path,
) -> AppResult<usize> {
    let count: i64 = connection
        .query_row(
            "SELECT count(DISTINCT npc.id)
             FROM npc_crafter_recipes child
             JOIN known_npcs npc ON npc.id = child.npc_id
             WHERE npc.save_id = (SELECT max(id) FROM saves)
               AND (
                   EXISTS (SELECT 1 FROM static_db.static_recipes recipe WHERE recipe.recipe_id = child.recipe_id)
                   OR EXISTS (SELECT 1 FROM static_db.static_items item WHERE item.item_id = child.recipe_id)
               )",
            [],
            |row| row.get(0),
        )
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn load_crafter_samples(
    connection: &rusqlite::Connection,
    database_path: &Path,
) -> AppResult<Vec<CrafterTokenSample>> {
    let mut statement = connection
        .prepare(
            "SELECT npc.alias,
                    child.recipe_id,
                    CASE
                        WHEN recipe.id IS NOT NULL THEN 'recipe_id'
                        WHEN item.id IS NOT NULL THEN 'item_id'
                        WHEN child.recipe_id GLOB '[0-9]*' AND child.recipe_id NOT GLOB '*[^0-9]*' THEN 'numeric_unresolved'
                        ELSE 'unresolved'
                    END AS match_kind,
                    item.name
             FROM npc_crafter_recipes child
             JOIN known_npcs npc ON npc.id = child.npc_id
             LEFT JOIN static_db.static_recipes recipe ON recipe.recipe_id = child.recipe_id
             LEFT JOIN static_db.static_items item ON item.item_id = child.recipe_id
             WHERE npc.save_id = (SELECT max(id) FROM saves)
             ORDER BY match_kind, npc.alias, child.recipe_id
             LIMIT 25",
        )
        .map_err(|error| sqlite_error(database_path, error))?;
    let rows = statement
        .query_map([], |row| {
            Ok(CrafterTokenSample {
                npc_alias: row.get(0)?,
                token: row.get(1)?,
                match_kind: row.get(2)?,
                item_name: row.get(3)?,
            })
        })
        .map_err(|error| sqlite_error(database_path, error))?;
    let mut samples = Vec::new();
    for row in rows {
        samples.push(row.map_err(|error| sqlite_error(database_path, error))?);
    }
    Ok(samples)
}

#[cfg(feature = "sqlite-inspection")]
fn attach_static_database(
    connection: &rusqlite::Connection,
    save_database: &Path,
    static_database: &Path,
) -> AppResult<()> {
    connection
        .execute(
            "ATTACH DATABASE ?1 AS static_db",
            [static_database.display().to_string()],
        )
        .map(|_| ())
        .map_err(|error| sqlite_error(save_database, error))
}

#[cfg(feature = "sqlite-inspection")]
fn distinct_count(
    connection: &rusqlite::Connection,
    path: &Path,
    table: &str,
    column: &str,
) -> AppResult<usize> {
    let sql = format!("SELECT count(DISTINCT {column}) FROM {table}");
    let count: i64 = connection
        .query_row(&sql, [], |row| row.get(0))
        .map_err(|error| sqlite_error(path, error))?;
    Ok(count as usize)
}

#[cfg(feature = "sqlite-inspection")]
fn sqlite_error(path: &Path, error: rusqlite::Error) -> AppError {
    AppError::new(
        "craft_sqlite_error",
        "Could not query the SQLite crafting indexes.",
        error.to_string(),
        Some(path),
        "Rebuild the static and save indexes before resolving crafting.",
    )
}
