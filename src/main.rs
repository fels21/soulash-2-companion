use clap::{Args, Parser, Subcommand};
use serde::Serialize;
use soulash_inspect::craft::{
    explain_craft_rules, explain_crafter, who_can_craft_with_options, CraftRulesReport,
    CraftSearchOptions, CraftSearchReport, CrafterExplanationReport,
};
use soulash_inspect::discovery::{
    discover_installations, discover_save_roots, find_named_directories, list_mod_candidates,
    list_save_entries, DirectoryCandidate, InstallationCandidate, ModCandidate, ModEntryKind,
    SaveEntryCandidate, SaveRootCandidate,
};
use soulash_inspect::error::{AppError, AppResult};
use soulash_inspect::inspect::{anonymize_report, inspect_path, InspectionReport};
use soulash_inspect::output::render;
use soulash_inspect::save::{
    explain_save_locations, index_known_npcs_to_sqlite_with_identity,
    summarize_known_npc_candidates_with_filters, KnownNpcFilters, KnownNpcReport, SaveIndexReport,
    SaveLocationReport,
};
use soulash_inspect::snapshot::{create_snapshot, StabilityPolicy};
use soulash_inspect::static_index::{
    craftable_catalog, index_static_entities_to_sqlite, index_static_sources_to_sqlite,
    search_static_entities_in_sqlite_with_options, search_static_entities_with_options,
    static_index_stats, CraftableCatalogReport, StaticIndexReport, StaticIndexSource,
    StaticIndexStatsReport, StaticSearchKind, StaticSearchOptions, StaticSearchReport,
};
use std::path::{Path, PathBuf};

#[derive(Debug, Parser)]
#[command(name = "soulash-inspect")]
#[command(about = "Inspección local y de solo lectura para Soulash 2")]
#[command(version)]
struct Cli {
    #[arg(long, global = true, help = "Genera salida JSON")]
    json: bool,

    #[arg(
        long,
        global = true,
        value_name = "RUTA",
        help = "Escribe el informe en un archivo"
    )]
    output: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        help = "Redacta la ruta raíz en informes compatibles"
    )]
    anonymize: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    DiscoverInstallation(DiscoverInstallationArgs),
    DiscoverSaveRoots(DiscoverSaveRootsArgs),
    ListMods(GamePathArgs),
    InspectCore(GamePathArgs),
    ListSaves(SavePathArgs),
    InspectSave(InspectSaveArgs),
    FindKnownNpcs(FindKnownNpcsArgs),
    ExportSchema(InspectSaveArgs),
    SearchItem(SearchItemArgs),
    IndexCore(IndexCoreArgs),
    IndexStats(IndexStatsArgs),
    CraftableCatalog(IndexStatsArgs),
    IndexSave(IndexSaveArgs),
    ExplainLocations(ExplainLocationsArgs),
    WhoCanCraft(WhoCanCraftArgs),
    ExplainCraftRules(CraftDatabaseArgs),
    ExplainCrafter(CraftDatabaseArgs),
}

#[derive(Debug, Args)]
struct DiscoverInstallationArgs {
    #[arg(long, value_name = "RUTA")]
    path: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct DiscoverSaveRootsArgs {
    #[arg(
        long = "root",
        value_name = "RUTA",
        help = "Raíz adicional o alternativa que se puede repetir"
    )]
    roots: Vec<PathBuf>,
}

#[derive(Debug, Args)]
struct GamePathArgs {
    #[arg(long, value_name = "RUTA")]
    game_path: PathBuf,
}

#[derive(Debug, Args)]
struct SearchItemArgs {
    #[arg(long, value_name = "RUTA")]
    game_path: PathBuf,

    #[arg(long, value_name = "RUTA")]
    database: Option<PathBuf>,

    #[arg(long, value_name = "skill|item|recipe")]
    kind: Option<String>,

    #[arg(long)]
    craftable: bool,

    #[arg(long)]
    producer: bool,

    #[arg(value_name = "TEXTO")]
    query: String,
}

#[derive(Debug, Args)]
struct IndexCoreArgs {
    #[arg(long, value_name = "RUTA")]
    game_path: PathBuf,

    #[arg(long, value_name = "RUTA")]
    database: PathBuf,

    #[arg(long)]
    include_mod_candidates: bool,
}

#[derive(Debug, Args)]
struct IndexStatsArgs {
    #[arg(long, value_name = "RUTA")]
    database: PathBuf,
}

#[derive(Debug, Args)]
struct IndexSaveArgs {
    #[command(flatten)]
    inspect: InspectSaveArgs,

    #[arg(long, value_name = "RUTA")]
    database: PathBuf,
}

#[derive(Debug, Args)]
struct ExplainLocationsArgs {
    #[arg(long, value_name = "RUTA")]
    database: PathBuf,
}

#[derive(Debug, Args)]
struct WhoCanCraftArgs {
    #[command(flatten)]
    databases: CraftDatabaseArgs,

    #[arg(long, help = "Muestra solo candidatos útiles para la UI")]
    only_actionable: bool,

    #[arg(long, help = "Incluye rechazos e incompatibilidades explícitas")]
    include_rejected: bool,

    #[arg(value_name = "OBJETO")]
    query: String,
}

#[derive(Debug, Args)]
struct CraftDatabaseArgs {
    #[arg(long, value_name = "RUTA")]
    static_database: PathBuf,

    #[arg(long, value_name = "RUTA")]
    save_database: PathBuf,
}

#[derive(Debug, Args)]
struct SavePathArgs {
    #[arg(long, value_name = "RUTA")]
    save_path: PathBuf,
}

#[derive(Debug, Args)]
struct InspectSaveArgs {
    #[arg(value_name = "RUTA")]
    path: PathBuf,

    #[arg(long, default_value_t = 3)]
    stability_observations: usize,

    #[arg(long, default_value_t = 500)]
    stability_interval_ms: u64,

    #[arg(long, default_value_t = 3)]
    snapshot_attempts: usize,

    #[arg(long, default_value_t = 100_000)]
    snapshot_max_files: usize,

    #[arg(long, default_value_t = 34_359_738_368_u64)]
    snapshot_max_bytes: u64,
}

#[derive(Debug, Args)]
struct FindKnownNpcsArgs {
    #[command(flatten)]
    inspect: InspectSaveArgs,

    #[arg(long)]
    with_skills: bool,

    #[arg(long)]
    with_position: bool,

    #[arg(long)]
    with_crafter: bool,

    #[arg(long)]
    with_producer: bool,
}

#[derive(Debug, Serialize)]
struct CandidateReport<T> {
    status: &'static str,
    candidates: Vec<T>,
    note: String,
}

fn main() {
    let cli = Cli::parse();
    let json_errors = cli.json;
    let anonymize_errors = cli.anonymize;
    if let Err(error) = run(cli) {
        let error = if anonymize_errors {
            error.anonymized()
        } else {
            error
        };
        if json_errors {
            match serde_json::to_string_pretty(&error) {
                Ok(rendered) => eprintln!("{rendered}"),
                Err(_) => eprintln!("{error}"),
            }
        } else {
            eprintln!("{error}");
        }
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> AppResult<()> {
    let output_options = OutputOptions {
        json: cli.json,
        output: cli.output,
        anonymize: cli.anonymize,
    };

    match cli.command {
        Command::DiscoverInstallation(args) => {
            let candidates = discover_installations(args.path.as_deref())?;
            let candidates = if output_options.anonymize {
                anonymize_installations(candidates)
            } else {
                candidates
            };
            let report = CandidateReport {
                status: if candidates.is_empty() {
                    "not_found"
                } else {
                    "candidates_found"
                },
                candidates,
                note: "Una ruta candidata debe validarse con archivos reales en Windows."
                    .to_owned(),
            };
            render(
                &report,
                output_options.json,
                output_options.output.as_deref(),
                format_installations,
            )
        }
        Command::DiscoverSaveRoots(args) => {
            let candidates = discover_save_roots(&args.roots)?;
            let candidates = anonymize_save_roots_if_requested(candidates, &output_options);
            let report = CandidateReport {
                status: if candidates.is_empty() {
                    "not_found"
                } else {
                    "candidates_found"
                },
                candidates,
                note: "Las rutas se descubren por nombres relacionados con Soulash; deben compararse con el juego real."
                    .to_owned(),
            };
            render(
                &report,
                output_options.json,
                output_options.output.as_deref(),
                format_save_roots,
            )
        }
        Command::ListMods(args) => {
            let candidates = list_mod_candidates(&args.game_path)?;
            let candidates = anonymize_mods_if_requested(candidates, &output_options);
            let report = CandidateReport {
                status: if candidates.is_empty() {
                    "not_found"
                } else {
                    "candidates_found"
                },
                candidates,
                note: "Las entradas se enumeran sin ejecutar contenido; habilitación y orden siguen desconocidos."
                    .to_owned(),
            };
            render(
                &report,
                output_options.json,
                output_options.output.as_deref(),
                format_mod_candidates,
            )
        }
        Command::InspectCore(args) => {
            let candidates = find_named_directories(&args.game_path, "core_2")?;
            if candidates.is_empty() {
                return render_directory_candidates(
                    candidates,
                    "No se encontró una carpeta llamada core_2. No se asume otra ruta.",
                    &output_options,
                );
            }
            let reports = candidates
                .iter()
                .map(|candidate| inspect_path(&candidate.path))
                .collect::<AppResult<Vec<_>>>()?;
            let reports = if output_options.anonymize {
                reports.into_iter().map(anonymize_report).collect()
            } else {
                reports
            };
            render(
                &reports,
                output_options.json,
                output_options.output.as_deref(),
                |reports| format_inspections("Datos core candidatos", reports),
            )
        }
        Command::ListSaves(args) => {
            let candidates = list_save_entries(&args.save_path)?;
            let candidates = anonymize_save_entries_if_requested(candidates, &output_options);
            let report = CandidateReport {
                status: if candidates.is_empty() {
                    "not_found"
                } else {
                    "candidates_found"
                },
                candidates,
                note: "Cada entrada es una candidata; su relación exacta con una partida debe confirmarse."
                    .to_owned(),
            };
            render(
                &report,
                output_options.json,
                output_options.output.as_deref(),
                format_save_entries,
            )
        }
        Command::InspectSave(args) | Command::ExportSchema(args) => {
            let report = inspect_snapshot(&args)?;
            let report = if output_options.anonymize {
                anonymize_report(report)
            } else {
                report
            };
            render(
                &report,
                output_options.json,
                output_options.output.as_deref(),
                |report| format_inspections("Snapshot inspeccionado", std::slice::from_ref(report)),
            )
        }
        Command::FindKnownNpcs(args) => {
            let output = inspect_known_npcs(&args)?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_known_npcs,
            )
        }
        Command::SearchItem(args) => {
            let output = search_items(&args)?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_static_search,
            )
        }
        Command::IndexCore(args) => {
            let output = index_core(&args)?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_static_index,
            )
        }
        Command::IndexStats(args) => {
            let output = static_index_stats(&args.database)?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_static_index_stats,
            )
        }
        Command::CraftableCatalog(args) => {
            let output = craftable_catalog(&args.database)?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_craftable_catalog,
            )
        }
        Command::IndexSave(args) => {
            let output = index_save(&args)?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_save_index,
            )
        }
        Command::ExplainLocations(args) => {
            let output = explain_save_locations(&args.database)?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_save_locations,
            )
        }
        Command::WhoCanCraft(args) => {
            let output = who_can_craft_with_options(
                &args.databases.static_database,
                &args.databases.save_database,
                &args.query,
                &CraftSearchOptions {
                    only_actionable: args.only_actionable && !args.include_rejected,
                },
            )?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_craft_search,
            )
        }
        Command::ExplainCraftRules(args) => {
            let output = explain_craft_rules(&args.static_database, &args.save_database)?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_craft_rules,
            )
        }
        Command::ExplainCrafter(args) => {
            let output = explain_crafter(&args.static_database, &args.save_database)?;
            render(
                &output,
                output_options.json,
                output_options.output.as_deref(),
                format_crafter_explanation,
            )
        }
    }
}

struct OutputOptions {
    json: bool,
    output: Option<PathBuf>,
    anonymize: bool,
}

fn inspect_snapshot(args: &InspectSaveArgs) -> AppResult<InspectionReport> {
    let policy = StabilityPolicy {
        observations: args.stability_observations.max(2),
        interval: std::time::Duration::from_millis(args.stability_interval_ms),
        copy_attempts: args.snapshot_attempts.max(1),
        max_files: args.snapshot_max_files.max(1),
        max_total_bytes: args.snapshot_max_bytes.max(1),
        ..StabilityPolicy::default()
    };
    let snapshot = create_snapshot(&args.path, &policy)?;
    inspect_path(&snapshot.copied_path)
}

fn inspect_known_npcs(args: &FindKnownNpcsArgs) -> AppResult<KnownNpcReport> {
    let inspect = &args.inspect;
    let policy = StabilityPolicy {
        observations: inspect.stability_observations.max(2),
        interval: std::time::Duration::from_millis(inspect.stability_interval_ms),
        copy_attempts: inspect.snapshot_attempts.max(1),
        max_files: inspect.snapshot_max_files.max(1),
        max_total_bytes: inspect.snapshot_max_bytes.max(1),
        ..StabilityPolicy::default()
    };
    let filters = KnownNpcFilters {
        with_skills: args.with_skills,
        with_position: args.with_position,
        with_crafter: args.with_crafter,
        with_producer: args.with_producer,
    };
    let snapshot = create_snapshot(&inspect.path, &policy)?;
    summarize_known_npc_candidates_with_filters(&snapshot.copied_path, &filters)
}

fn index_save(args: &IndexSaveArgs) -> AppResult<SaveIndexReport> {
    let inspect = &args.inspect;
    let policy = StabilityPolicy {
        observations: inspect.stability_observations.max(2),
        interval: std::time::Duration::from_millis(inspect.stability_interval_ms),
        copy_attempts: inspect.snapshot_attempts.max(1),
        max_files: inspect.snapshot_max_files.max(1),
        max_total_bytes: inspect.snapshot_max_bytes.max(1),
        ..StabilityPolicy::default()
    };
    let snapshot = create_snapshot(&inspect.path, &policy)?;
    index_known_npcs_to_sqlite_with_identity(&snapshot.copied_path, &args.database, &inspect.path)
}

fn search_items(args: &SearchItemArgs) -> AppResult<StaticSearchReport> {
    let options = search_options(args)?;
    if let Some(database) = &args.database {
        return search_static_entities_in_sqlite_with_options(database, &args.query, &options);
    }
    let candidates = find_named_directories(&args.game_path, "core_2")?;
    let Some(core) = candidates.first() else {
        return Err(AppError::invalid_path(
            &args.game_path,
            "No se encontró una carpeta core_2 para buscar datos estáticos.",
        ));
    };
    search_static_entities_with_options(&core.path, &args.query, &options)
}

fn search_options(args: &SearchItemArgs) -> AppResult<StaticSearchOptions> {
    let kind = match &args.kind {
        Some(kind) => Some(StaticSearchKind::parse(kind).ok_or_else(|| {
            AppError::new(
                "invalid_search_kind",
                "El tipo de búsqueda estática no es válido.",
                format!("Tipo recibido: {kind}"),
                None,
                "Usa skill, item o recipe.",
            )
        })?),
        None => None,
    };
    Ok(StaticSearchOptions {
        kind,
        craftable_only: args.craftable,
        producer_only: args.producer,
    })
}

fn index_core(args: &IndexCoreArgs) -> AppResult<StaticIndexReport> {
    let candidates = find_named_directories(&args.game_path, "core_2")?;
    let Some(core) = candidates.first() else {
        return Err(AppError::invalid_path(
            &args.game_path,
            "No se encontró una carpeta core_2 para indexar datos estáticos.",
        ));
    };
    if !args.include_mod_candidates {
        return index_static_entities_to_sqlite(&core.path, &args.database);
    }

    let mut sources = vec![StaticIndexSource {
        root: core.path.clone(),
        kind: "core".to_owned(),
        priority_status: "confirmed_single_core".to_owned(),
    }];
    for candidate in list_mod_candidates(&args.game_path)? {
        if candidate.entry_kind == ModEntryKind::Directory && !candidate.is_core_name_candidate {
            sources.push(StaticIndexSource {
                root: candidate.path,
                kind: "mod_candidate".to_owned(),
                priority_status: "unknown_unmerged".to_owned(),
            });
        }
    }
    index_static_sources_to_sqlite(&sources, &args.database)
}

fn render_directory_candidates(
    candidates: Vec<DirectoryCandidate>,
    note: &str,
    options: &OutputOptions,
) -> AppResult<()> {
    let report = CandidateReport {
        status: if candidates.is_empty() {
            "not_found"
        } else {
            "candidates_found"
        },
        candidates,
        note: note.to_owned(),
    };
    render(
        &report,
        options.json,
        options.output.as_deref(),
        format_directories,
    )
}

fn format_installations(report: &CandidateReport<InstallationCandidate>) -> String {
    let mut output = format!("Estado: {}\n{}\n", report.status, report.note);
    for candidate in &report.candidates {
        output.push_str(&format!(
            "- {} [{}; {:?}]\n",
            candidate.path.display(),
            candidate.source,
            candidate.validation
        ));
    }
    output
}

fn format_directories(report: &CandidateReport<DirectoryCandidate>) -> String {
    let mut output = format!("Estado: {}\n{}\n", report.status, report.note);
    for candidate in &report.candidates {
        output.push_str(&format!(
            "- {} [{}]\n",
            candidate.path.display(),
            candidate.source
        ));
    }
    output
}

fn format_save_entries(report: &CandidateReport<SaveEntryCandidate>) -> String {
    let mut output = format!("Estado: {}\n{}\n", report.status, report.note);
    for candidate in &report.candidates {
        output.push_str(&format!(
            "- {} [{:?}; {} bytes; modificado: {:?}; {}]\n",
            candidate.path.display(),
            candidate.entry_kind,
            candidate.size,
            candidate.modified_unix_seconds,
            candidate.status
        ));
    }
    output
}

fn format_mod_candidates(report: &CandidateReport<ModCandidate>) -> String {
    let mut output = format!("Estado: {}\n{}\n", report.status, report.note);
    for candidate in &report.candidates {
        output.push_str(&format!(
            "- {} [{:?}; core candidato: {}; habilitado: {}; orden: {}]\n",
            candidate.path.display(),
            candidate.entry_kind,
            candidate.is_core_name_candidate,
            candidate.enabled_status,
            candidate.load_order_status
        ));
    }
    output
}

fn format_save_roots(report: &CandidateReport<SaveRootCandidate>) -> String {
    let mut output = format!("Estado: {}\n{}\n", report.status, report.note);
    for candidate in &report.candidates {
        output.push_str(&format!(
            "- {} [coincidencia: {}; fuente: {}; {}]\n",
            candidate.path.display(),
            candidate.matched_name,
            candidate.source,
            candidate.status
        ));
    }
    output
}

fn format_inspections(title: &str, reports: &[InspectionReport]) -> String {
    let mut output = format!("{title}\n");
    for report in reports {
        output.push_str(&format!("\nRuta: {}\n", report.inspected_path.display()));
        output.push_str(&format!("Archivos: {}\n", report.entries.len()));
        output.push_str(&format!(
            "Claves candidatas: {}\n",
            report.candidate_keys.len()
        ));
        for entry in &report.entries {
            output.push_str(&format!(
                "- {}: {:?}, {} bytes\n",
                entry.relative_path.display(),
                entry.detected_type,
                entry.size
            ));
            if let Some(warning) = &entry.warning {
                output.push_str(&format!("  Advertencia: {warning}\n"));
            }
            if let Some(summary) = &entry.json_summary {
                output.push_str(&format!(
                    "  IDs/referencias candidatas: {}\n",
                    summary.identifier_candidates.len()
                ));
            }
            if let Some(summary) = &entry.binary_summary {
                output.push_str(&format!(
                    "  Muestra binaria: {} bytes, entropía {:.3} bits/byte, firma {}\n",
                    summary.sample_size, summary.entropy_bits_per_byte, summary.signature_hex
                ));
            }
            if let Some(summary) = &entry.zip_summary {
                output.push_str(&format!(
                    "  ZIP: {}/{} entradas listadas, {} bytes declarados, {} rutas inseguras\n",
                    summary.listed_entries,
                    summary.total_entries,
                    summary.declared_uncompressed_bytes,
                    summary.unsafe_path_entries
                ));
            }
            if let Some(summary) = &entry.sqlite_summary {
                output.push_str(&format!(
                    "  SQLite: {} objetos de esquema, user_version {}, solo lectura\n",
                    summary.schema_objects.len(),
                    summary.user_version
                ));
            }
            if let Some(summary) = &entry.sav_summary {
                output.push_str(&format!(
                    "  SAV: {} líneas, {} entidades, {} humanoides, {} componentes\n",
                    summary.line_count,
                    summary.entity_records,
                    summary.humanoid_entities,
                    summary.component_counts.len()
                ));
            }
        }
        for warning in &report.warnings {
            output.push_str(&format!("Advertencia: {warning}\n"));
        }
    }
    output
}

fn format_known_npcs(report: &KnownNpcReport) -> String {
    let mut output = format!(
        "Estado: {}\n{}\nCandidatos humanoides conocidos: {}\nEntidades de jugador conocidas: {}\n",
        report.status,
        report.note,
        report.total_known_humanoid_candidates,
        report.total_known_player_entities
    );
    for source in &report.sources {
        output.push_str(&format!(
            "- {}: presente={}, candidatos={}, humanoides conocidos={}, skills={}, skill entries={}, crafter={}, producer={}, posición={}, member={}, relations={}\n",
            source.file_role,
            source.present,
            source.known_humanoid_candidates,
            source.known_humanoid_entities,
            source.known_candidates_with_skills,
            source.skills_summary.total_skill_entries,
            source.known_candidates_with_crafter,
            source.known_candidates_with_producer,
            source.known_candidates_with_position,
            source.member_arguments.candidates_with_component,
            source.relations_arguments.candidates_with_component
        ));
        for warning in &source.warnings {
            output.push_str(&format!("  Advertencia: {warning}\n"));
        }
    }
    output
}

fn format_static_search(report: &StaticSearchReport) -> String {
    let mut output = format!(
        "Estado: {}\n{}\nArchivos JSON: {}\nEntidades indexadas: {}\nResultados: {}\n",
        report.status,
        report.note,
        report.searched_files,
        report.indexed_entities,
        report.results.len()
    );
    for result in &report.results {
        output.push_str(&format!(
            "- {} {:?} [{}; {}; {}; skill={}, item={}, recipe={}]\n",
            result.entity_id,
            result.display_name,
            result.entity_kind,
            result.source_file.display(),
            result.status,
            result.semantic.is_skill,
            result.semantic.is_item,
            result.semantic.is_recipe
        ));
    }
    for warning in &report.warnings {
        output.push_str(&format!("Advertencia: {warning}\n"));
    }
    output
}

fn format_static_index(report: &StaticIndexReport) -> String {
    let mut output = format!(
        "Estado: {}\n{}\nBase: {}\nArchivos JSON: {}\nEntidades indexadas: {}\nWarnings: {}\n",
        report.status,
        report.note,
        report.database_path.display(),
        report.searched_files,
        report.indexed_entities,
        report.warnings.len()
    );
    for warning in &report.warnings {
        output.push_str(&format!("Advertencia: {warning}\n"));
    }
    output
}

fn format_static_index_stats(report: &StaticIndexStatsReport) -> String {
    format!(
        "Estado: {}\n{}\nBase: {}\nFuentes: {}\nArchivos: {}\nEntidades: {}\nSkills: {}\nItems: {}\nRecetas: {}\nReferencias: {} (resueltas: {}, no resueltas: {})\nWarnings: {} (duplicados: {})\n",
        report.status,
        report.note,
        report.database_path.display(),
        report.sources,
        report.source_files,
        report.static_entities,
        report.static_skills,
        report.static_items,
        report.static_recipes,
        report.static_references,
        report.resolved_references,
        report.unresolved_references,
        report.import_warnings,
        report.duplicate_id_warnings
    )
}

fn format_craftable_catalog(report: &CraftableCatalogReport) -> String {
    let mut output = format!(
        "Estado: {}\n{}\nBase: {}\nCraftables: {}\nCategorías: {}\nSkills: {}\n",
        report.status,
        report.note,
        report.database_path.display(),
        report.total_items,
        report.categories.len(),
        report.skills.len()
    );
    for category in report.categories.iter().take(20) {
        output.push_str(&format!(
            "- {}: {}\n",
            category.category, category.item_count
        ));
    }
    output
}

fn format_save_index(report: &SaveIndexReport) -> String {
    format!(
        "Estado: {}\n{}\nBase: {}\nNPC conocidos candidatos: {}\nSkills: {}\nUbicaciones estructurales: {}\nVersión: {:?}\nDía/Año: {:?}/{:?}\nWarnings: {}\n",
        report.status,
        report.note,
        report.database_path,
        report.known_npcs,
        report.npc_skills,
        report.npc_locations,
        report.game_version,
        report.day,
        report.year,
        report.warnings.len()
    )
}

fn format_save_locations(report: &SaveLocationReport) -> String {
    format!(
        "Estado: {}\n{}\nBase: {}\nUbicaciones NPC: {}\nÁreas distintas: {}\nRegiones con archivo: {}\nPropietario candidato: {}\nRegiones sin resolver: {}\nCoordenadas actuales: {}\nCoordenadas no actuales: {}\n",
        report.status,
        report.note,
        report.database_path,
        report.npc_locations,
        report.distinct_area_ids,
        report.region_file_locations,
        report.owner_candidate_locations,
        report.unresolved_region_locations,
        report.current_coordinate_locations,
        report.stale_coordinate_locations
    )
}

fn format_craft_search(report: &CraftSearchReport) -> String {
    let mut output = format!(
        "Estado: {}\n{}\nRecetas candidatas: {}\nNPC conocidos: {}\nResultados: {}\n",
        report.status,
        report.note,
        report.matched_recipes,
        report.known_npcs,
        report.results.len()
    );
    for result in &report.results {
        output.push_str(&format!(
            "- item={} npc={:?} estado={:?} req={:?}/{:?} npc_lvl={:?} skills={:?} faltan={:?}\n",
            result.item_id,
            result.npc_alias,
            result.status,
            result.required_skill_id,
            result.required_skill_level,
            result.npc_skill_level,
            result.matched_skill_ids,
            result.missing_skill_ids
        ));
    }
    output
}

fn format_craft_rules(report: &CraftRulesReport) -> String {
    let mut output = format!(
        "Estado: {}\n{}\nRequisitos de receta: {}\nRecetas con requisitos: {}\nNPC conocidos: {}\nSkills NPC: {}\nCrafter tokens: {}\nProducer tokens: {}\nFuentes con prioridad desconocida: {}\n",
        report.status,
        report.note,
        report.recipe_requirements,
        report.recipes_with_requirements,
        report.known_npcs,
        report.npc_skill_rows,
        report.crafter_recipe_candidates,
        report.producer_entry_candidates,
        report.unknown_mod_priority_sources
    );
    for blocker in &report.blockers {
        output.push_str(&format!("Bloqueo: {blocker}\n"));
    }
    output
}

fn format_crafter_explanation(report: &CrafterExplanationReport) -> String {
    let mut output = format!(
        "Estado: {}\n{}\nTokens Crafter: {}\nTokens distintos: {}\nCoinciden con recipe_id: {}\nCoinciden con item_id: {}\nNuméricos sin resolver: {}\nSin resolver: {}\nNPC con coincidencias estáticas: {}\n",
        report.status,
        report.note,
        report.total_tokens,
        report.distinct_tokens,
        report.matching_recipe_tokens,
        report.matching_item_tokens,
        report.numeric_tokens,
        report.unresolved_tokens,
        report.npcs_with_static_matches
    );
    for blocker in &report.blockers {
        output.push_str(&format!("Bloqueo: {blocker}\n"));
    }
    for sample in &report.samples {
        output.push_str(&format!(
            "- npc={} token={} tipo={} item={:?}\n",
            sample.npc_alias, sample.token, sample.match_kind, sample.item_name
        ));
    }
    output
}

fn anonymize_installations(
    mut candidates: Vec<InstallationCandidate>,
) -> Vec<InstallationCandidate> {
    for (index, candidate) in candidates.iter_mut().enumerate() {
        candidate.path = PathBuf::from(format!("<INSTALLATION_{}>", index + 1));
        if candidate.source.starts_with("manifest:") {
            candidate.source = "steam_manifest".to_owned();
        }
    }
    candidates
}

fn anonymize_save_entries_if_requested(
    mut candidates: Vec<SaveEntryCandidate>,
    options: &OutputOptions,
) -> Vec<SaveEntryCandidate> {
    if options.anonymize {
        for (index, candidate) in candidates.iter_mut().enumerate() {
            candidate.path = PathBuf::from(format!("<SAVE_CANDIDATE_{}>", index + 1));
        }
    }
    candidates
}

fn anonymize_save_roots_if_requested(
    mut candidates: Vec<SaveRootCandidate>,
    options: &OutputOptions,
) -> Vec<SaveRootCandidate> {
    if options.anonymize {
        for (index, candidate) in candidates.iter_mut().enumerate() {
            candidate.path = PathBuf::from(format!("<SAVE_ROOT_CANDIDATE_{}>", index + 1));
            candidate.source = "user_data_scan".to_owned();
            candidate.matched_name = "<REDACTED_NAME>".to_owned();
        }
    }
    candidates
}

fn anonymize_mods_if_requested(
    mut candidates: Vec<ModCandidate>,
    options: &OutputOptions,
) -> Vec<ModCandidate> {
    if options.anonymize {
        for (index, candidate) in candidates.iter_mut().enumerate() {
            candidate.path = PathBuf::from(format!("<MOD_CANDIDATE_{}>", index + 1));
            candidate.name = format!("<MOD_NAME_{}>", index + 1);
        }
    }
    candidates
}

#[allow(dead_code)]
fn require_existing_path(path: &Path) -> AppResult<()> {
    path.exists()
        .then_some(())
        .ok_or_else(|| AppError::invalid_path(path, "La ruta indicada no existe en este equipo."))
}
