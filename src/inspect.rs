use crate::error::{AppError, AppResult};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const SAMPLE_BYTES: usize = 8192;
const MAX_JSON_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SAV_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DEPTH: usize = 32;
const DEFAULT_MAX_FILES: usize = 100_000;
const DEFAULT_MAX_WALK_DEPTH: usize = 64;
const DEFAULT_MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 10_000;
const MAX_ZIP_DECLARED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const SUSPICIOUS_ZIP_RATIO: f64 = 1_000.0;
const SUSPICIOUS_ZIP_MIN_BYTES: u64 = 1024 * 1024;
#[cfg(feature = "sqlite-inspection")]
const MAX_SQLITE_OBJECTS: usize = 10_000;
#[cfg(feature = "sqlite-inspection")]
const MAX_SQLITE_COLUMNS_PER_TABLE: usize = 2_000;

#[derive(Debug, Clone)]
pub struct InspectionLimits {
    pub max_files: usize,
    pub max_walk_depth: usize,
    pub max_total_bytes: u64,
}

impl Default for InspectionLimits {
    fn default() -> Self {
        Self {
            max_files: DEFAULT_MAX_FILES,
            max_walk_depth: DEFAULT_MAX_WALK_DEPTH,
            max_total_bytes: DEFAULT_MAX_TOTAL_BYTES,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct InspectionReport {
    pub inspected_path: PathBuf,
    pub entries: Vec<FileReport>,
    pub candidate_keys: Vec<CandidateKey>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileReport {
    pub relative_path: PathBuf,
    pub size: u64,
    pub modified_unix_seconds: Option<u64>,
    pub detected_type: DetectedType,
    pub sha256: String,
    pub json_summary: Option<JsonSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binary_summary: Option<BinarySummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zip_summary: Option<ZipSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sqlite_summary: Option<SqliteSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sav_summary: Option<SavSummary>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DetectedType {
    Directory,
    Json,
    Sqlite,
    Zip,
    Gzip,
    SevenZip,
    PeExecutable,
    Text,
    BinaryUnknown,
    Empty,
}

#[derive(Debug, Clone, Serialize)]
pub struct BinarySummary {
    pub sample_size: usize,
    pub signature_hex: String,
    pub distinct_byte_values: usize,
    pub printable_ascii_ratio: f64,
    pub zero_byte_ratio: f64,
    pub entropy_bits_per_byte: f64,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZipSummary {
    pub total_entries: usize,
    pub listed_entries: usize,
    pub declared_compressed_bytes: u64,
    pub declared_uncompressed_bytes: u64,
    pub entries: Vec<ZipEntrySummary>,
    pub truncated: bool,
    pub declared_size_limit_reached: bool,
    pub unsafe_path_entries: usize,
    pub suspicious_ratio_entries: usize,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZipEntrySummary {
    pub name: String,
    pub entry_kind: ZipEntryKind,
    pub compression_method: String,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub unsafe_path: bool,
    pub suspicious_compression_ratio: bool,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ZipEntryKind {
    File,
    Directory,
}

#[derive(Debug, Clone, Serialize)]
pub struct SqliteSummary {
    pub application_id: i64,
    pub user_version: i64,
    pub page_size: i64,
    pub page_count: i64,
    pub schema_objects: Vec<SqliteSchemaObject>,
    pub truncated: bool,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct SqliteSchemaObject {
    pub object_type: String,
    pub name: String,
    pub table_name: String,
    pub columns: Vec<SqliteColumnSummary>,
    pub columns_truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SqliteColumnSummary {
    pub position: i64,
    pub name: String,
    pub declared_type: String,
    pub not_null: bool,
    pub primary_key_position: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SavSummary {
    pub line_count: usize,
    pub delimiter_counts: SavDelimiterCounts,
    pub entity_blocks: usize,
    pub entity_records: usize,
    pub set_directives: usize,
    pub humanoid_entities: usize,
    pub player_entities: usize,
    pub known_by_player_entities: usize,
    pub known_humanoid_entities: usize,
    pub known_humanoids_with_name: usize,
    pub known_humanoids_with_glyph: usize,
    pub known_humanoids_with_skills: usize,
    pub known_humanoids_with_persona: usize,
    pub known_humanoids_with_position: usize,
    pub entities_with_name: usize,
    pub entities_with_glyph: usize,
    pub entities_with_skills: usize,
    pub entities_with_persona: usize,
    pub component_counts: BTreeMap<String, usize>,
    pub component_argument_shapes: BTreeMap<String, SavComponentShape>,
    pub known_humanoid_component_counts: BTreeMap<String, usize>,
    pub malformed_component_lines: usize,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct SavComponentShape {
    pub occurrences: usize,
    pub minimum_pipe_fields: usize,
    pub maximum_pipe_fields: usize,
    pub minimum_star_fields: usize,
    pub maximum_star_fields: usize,
    pub empty_arguments: usize,
}

impl SavComponentShape {
    fn new(arguments: &str) -> Self {
        let pipe_fields = count_delimited_fields(arguments, '|');
        let star_fields = count_delimited_fields(arguments, '*');
        Self {
            occurrences: 1,
            minimum_pipe_fields: pipe_fields,
            maximum_pipe_fields: pipe_fields,
            minimum_star_fields: star_fields,
            maximum_star_fields: star_fields,
            empty_arguments: usize::from(arguments.is_empty()),
        }
    }

    fn observe(&mut self, arguments: &str) {
        let pipe_fields = count_delimited_fields(arguments, '|');
        let star_fields = count_delimited_fields(arguments, '*');
        self.occurrences += 1;
        self.minimum_pipe_fields = self.minimum_pipe_fields.min(pipe_fields);
        self.maximum_pipe_fields = self.maximum_pipe_fields.max(pipe_fields);
        self.minimum_star_fields = self.minimum_star_fields.min(star_fields);
        self.maximum_star_fields = self.maximum_star_fields.max(star_fields);
        self.empty_arguments += usize::from(arguments.is_empty());
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SavDelimiterCounts {
    pub pipe: usize,
    pub star: usize,
    pub semicolon: usize,
    pub colon: usize,
    pub backslash: usize,
    pub newline: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct JsonSummary {
    pub root_type: String,
    pub paths: BTreeMap<String, TypeObservation>,
    pub identifier_candidates: Vec<IdentifierCandidate>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TypeObservation {
    pub observed_types: BTreeSet<String>,
    pub occurrences: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_array_length: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum_array_length: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IdentifierCandidate {
    pub json_path: String,
    pub key_kind: IdentifierKeyKind,
    pub value_types: BTreeSet<String>,
    pub occurrences: usize,
    pub distinct_values: usize,
    pub duplicated_values: usize,
    pub duplicate_occurrences: usize,
    pub status: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IdentifierKeyKind {
    DirectIdentifier,
    ReferenceLike,
}

#[derive(Debug, Clone, Serialize)]
pub struct CandidateKey {
    pub file: PathBuf,
    pub json_path: String,
    pub matched_term: String,
    pub status: &'static str,
}

pub fn anonymize_report(mut report: InspectionReport) -> InspectionReport {
    let original_root = report.inspected_path.display().to_string();
    report.inspected_path = PathBuf::from("<SNAPSHOT>");

    let path_aliases = report
        .entries
        .iter()
        .map(|entry| {
            (
                entry.relative_path.clone(),
                anonymize_relative_path(&entry.relative_path),
            )
        })
        .collect::<Vec<_>>();

    for entry in &mut report.entries {
        let original_relative = entry.relative_path.clone();
        entry.relative_path = path_aliases
            .iter()
            .find_map(|(original, anonymized)| {
                (original == &original_relative).then(|| anonymized.clone())
            })
            .unwrap_or_else(|| anonymize_relative_path(&original_relative));
        if let Some(warning) = &mut entry.warning {
            *warning = anonymize_message(warning, &original_root, &path_aliases);
        }
        if let Some(summary) = &mut entry.zip_summary {
            for zip_entry in &mut summary.entries {
                zip_entry.name = anonymize_archive_name(&zip_entry.name);
            }
        }
        if let Some(summary) = &mut entry.sqlite_summary {
            for object in &mut summary.schema_objects {
                object.name = anonymize_schema_name(&object.name);
                object.table_name = anonymize_schema_name(&object.table_name);
                for column in &mut object.columns {
                    column.name = anonymize_schema_name(&column.name);
                }
            }
        }
    }
    for candidate in &mut report.candidate_keys {
        candidate.file = path_aliases
            .iter()
            .find_map(|(original, anonymized)| {
                (original == &candidate.file).then(|| anonymized.clone())
            })
            .unwrap_or_else(|| anonymize_relative_path(&candidate.file));
    }
    for warning in &mut report.warnings {
        *warning = anonymize_message(warning, &original_root, &path_aliases);
    }

    report
}

pub fn inspect_path(path: &Path) -> AppResult<InspectionReport> {
    inspect_path_with_limits(path, &InspectionLimits::default())
}

pub fn inspect_path_with_limits(
    path: &Path,
    limits: &InspectionLimits,
) -> AppResult<InspectionReport> {
    let canonical = path
        .canonicalize()
        .map_err(|error| AppError::io("abrir la ruta para inspección", path, error))?;
    let metadata = fs::symlink_metadata(&canonical)
        .map_err(|error| AppError::io("consultar la ruta para inspección", &canonical, error))?;
    if metadata.file_type().is_symlink() {
        return Err(AppError::invalid_path(
            &canonical,
            "No se inspeccionan enlaces simbólicos ni reparse points.",
        ));
    }

    let base = if canonical.is_dir() {
        canonical.clone()
    } else {
        canonical
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    };
    let mut files = Vec::new();
    let mut warnings = Vec::new();
    let mut walk_state = WalkState::default();
    collect_files(
        &canonical,
        0,
        limits,
        &mut walk_state,
        &mut files,
        &mut warnings,
    )?;
    files.sort();

    let mut entries = Vec::new();
    let mut candidate_keys = Vec::new();
    for file in files {
        match inspect_file(&base, &file) {
            Ok(report) => {
                if let Some(summary) = &report.json_summary {
                    candidate_keys.extend(find_candidate_keys(&report.relative_path, summary));
                }
                entries.push(report);
            }
            Err(error) => warnings.push(error.to_string()),
        }
    }

    Ok(InspectionReport {
        inspected_path: canonical,
        entries,
        candidate_keys,
        warnings,
    })
}

#[derive(Debug, Default)]
struct WalkState {
    files: usize,
    total_bytes: u64,
    file_limit_reported: bool,
    byte_limit_reported: bool,
}

fn collect_files(
    path: &Path,
    depth: usize,
    limits: &InspectionLimits,
    state: &mut WalkState,
    files: &mut Vec<PathBuf>,
    warnings: &mut Vec<String>,
) -> AppResult<()> {
    if depth > limits.max_walk_depth {
        warnings.push(format!(
            "Se omitió una rama que supera el límite de profundidad {}.",
            limits.max_walk_depth,
        ));
        return Ok(());
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| AppError::io("consultar una entrada", path, error))?;
    if metadata.file_type().is_symlink() {
        warnings.push("Se omitió un enlace por seguridad.".to_owned());
        return Ok(());
    }
    if metadata.is_file() {
        if state.files >= limits.max_files {
            if !state.file_limit_reported {
                warnings.push(format!(
                    "Se alcanzó el límite de {} archivos; el resto fue omitido.",
                    limits.max_files
                ));
                state.file_limit_reported = true;
            }
            return Ok(());
        }
        let Some(next_total) = state.total_bytes.checked_add(metadata.len()) else {
            return Err(AppError::new(
                "inspection_size_overflow",
                "El tamaño total no se puede representar de forma segura.",
                "La suma de tamaños produjo un desbordamiento.",
                Some(path),
                "Inspecciona una carpeta más pequeña.",
            ));
        };
        if next_total > limits.max_total_bytes {
            if !state.byte_limit_reported {
                warnings.push(format!(
                    "Se alcanzó el límite total de {} bytes; los archivos restantes fueron omitidos.",
                    limits.max_total_bytes
                ));
                state.byte_limit_reported = true;
            }
            return Ok(());
        }
        state.files += 1;
        state.total_bytes = next_total;
        files.push(path.to_path_buf());
        return Ok(());
    }
    if !metadata.is_dir() {
        return Ok(());
    }

    let entries =
        fs::read_dir(path).map_err(|error| AppError::io("enumerar una carpeta", path, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| AppError::io("leer una entrada", path, error))?;
        collect_files(&entry.path(), depth + 1, limits, state, files, warnings)?;
    }
    Ok(())
}

fn inspect_file(base: &Path, path: &Path) -> AppResult<FileReport> {
    let metadata =
        fs::metadata(path).map_err(|error| AppError::io("consultar un archivo", path, error))?;
    let mut reader = BufReader::new(
        File::open(path).map_err(|error| AppError::io("abrir un archivo", path, error))?,
    );
    let mut sample = vec![0; SAMPLE_BYTES.min(metadata.len() as usize)];
    reader
        .read_exact(&mut sample)
        .map_err(|error| AppError::io("leer la muestra de un archivo", path, error))?;

    let detected_type = detect_type(&sample);
    let binary_summary =
        (detected_type == DetectedType::BinaryUnknown).then(|| summarize_binary_sample(&sample));
    let mut warning = None;
    let zip_summary = if detected_type == DetectedType::Zip {
        match summarize_zip(path) {
            Ok(summary) => Some(summary),
            Err(error) => {
                warning = Some(error.to_string());
                None
            }
        }
    } else {
        None
    };
    #[cfg(feature = "sqlite-inspection")]
    let sqlite_summary = if detected_type == DetectedType::Sqlite {
        match summarize_sqlite(path) {
            Ok(summary) => Some(summary),
            Err(error) => {
                warning = Some(error.to_string());
                None
            }
        }
    } else {
        None
    };
    #[cfg(not(feature = "sqlite-inspection"))]
    let sqlite_summary = None;
    #[cfg(not(feature = "sqlite-inspection"))]
    if detected_type == DetectedType::Sqlite {
        warning = Some(
            "SQLite detectado, pero esta compilación no incluye inspección de esquema.".to_owned(),
        );
    }
    let json_summary = if detected_type == DetectedType::Json {
        if metadata.len() > MAX_JSON_BYTES {
            warning = Some(format!(
                "JSON no resumido: supera el límite de {} bytes.",
                MAX_JSON_BYTES
            ));
            None
        } else {
            match File::open(path)
                .map_err(|error| AppError::io("abrir el JSON", path, error))
                .and_then(|file| {
                    serde_json::from_reader(BufReader::new(file)).map_err(|error| {
                        AppError::new(
                            "invalid_json",
                            "El archivo parece JSON, pero no se pudo parsear.",
                            error.to_string(),
                            Some(path),
                            "Conserva el archivo como evidencia y revisa si estaba incompleto.",
                        )
                    })
                }) {
                Ok(value) => Some(summarize_json(&value)),
                Err(error) => {
                    warning = Some(error.to_string());
                    None
                }
            }
        }
    } else {
        None
    };
    let sav_summary = if detected_type == DetectedType::Text && is_sav_file(path) {
        if metadata.len() > MAX_SAV_BYTES {
            warning = Some(format!(
                "SAV no resumido: supera el límite de {} bytes.",
                MAX_SAV_BYTES
            ));
            None
        } else {
            match fs::read_to_string(path) {
                Ok(contents) => Some(summarize_sav_text(&contents)),
                Err(error) => {
                    warning = Some(AppError::io("leer el SAV textual", path, error).to_string());
                    None
                }
            }
        }
    } else {
        None
    };

    Ok(FileReport {
        relative_path: path.strip_prefix(base).unwrap_or(path).to_path_buf(),
        size: metadata.len(),
        modified_unix_seconds: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs()),
        detected_type,
        sha256: hash_file(path)?,
        json_summary,
        binary_summary,
        zip_summary,
        sqlite_summary,
        sav_summary,
        warning,
    })
}

fn is_sav_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("sav"))
}

fn detect_type(sample: &[u8]) -> DetectedType {
    if sample.is_empty() {
        return DetectedType::Empty;
    }
    if sample.starts_with(b"SQLite format 3\0") {
        return DetectedType::Sqlite;
    }
    if sample.starts_with(b"PK\x03\x04") || sample.starts_with(b"PK\x05\x06") {
        return DetectedType::Zip;
    }
    if sample.starts_with(&[0x1f, 0x8b]) {
        return DetectedType::Gzip;
    }
    if sample.starts_with(&[0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c]) {
        return DetectedType::SevenZip;
    }
    if sample.starts_with(b"MZ") {
        return DetectedType::PeExecutable;
    }

    let without_bom = sample.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(sample);
    let first_non_whitespace = without_bom
        .iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace());
    if matches!(first_non_whitespace, Some(b'{') | Some(b'[')) {
        return DetectedType::Json;
    }
    if is_probably_text(sample) {
        return DetectedType::Text;
    }
    DetectedType::BinaryUnknown
}

fn is_probably_text(sample: &[u8]) -> bool {
    std::str::from_utf8(sample).is_ok()
        && sample
            .iter()
            .filter(|byte| byte.is_ascii_control() && !byte.is_ascii_whitespace())
            .count()
            * 100
            < sample.len().max(1)
}

fn summarize_binary_sample(sample: &[u8]) -> BinarySummary {
    let mut frequencies = [0_usize; 256];
    let mut printable = 0_usize;
    let mut zeros = 0_usize;
    for byte in sample {
        frequencies[*byte as usize] += 1;
        if byte.is_ascii_graphic() || *byte == b' ' {
            printable += 1;
        }
        if *byte == 0 {
            zeros += 1;
        }
    }

    let sample_size = sample.len();
    let denominator = sample_size.max(1) as f64;
    let entropy_bits_per_byte = frequencies
        .iter()
        .filter(|count| **count > 0)
        .map(|count| {
            let probability = *count as f64 / denominator;
            -probability * probability.log2()
        })
        .sum();

    BinarySummary {
        sample_size,
        signature_hex: sample
            .iter()
            .take(16)
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(" "),
        distinct_byte_values: frequencies.iter().filter(|count| **count > 0).count(),
        printable_ascii_ratio: printable as f64 / denominator,
        zero_byte_ratio: zeros as f64 / denominator,
        entropy_bits_per_byte,
        status: "sample_only_unconfirmed",
    }
}

fn summarize_sav_text(contents: &str) -> SavSummary {
    let mut summary = SavSummary {
        line_count: contents.lines().count(),
        delimiter_counts: count_sav_delimiters(contents),
        entity_blocks: 0,
        entity_records: 0,
        set_directives: 0,
        humanoid_entities: 0,
        player_entities: 0,
        known_by_player_entities: 0,
        known_humanoid_entities: 0,
        known_humanoids_with_name: 0,
        known_humanoids_with_glyph: 0,
        known_humanoids_with_skills: 0,
        known_humanoids_with_persona: 0,
        known_humanoids_with_position: 0,
        entities_with_name: 0,
        entities_with_glyph: 0,
        entities_with_skills: 0,
        entities_with_persona: 0,
        component_counts: BTreeMap::new(),
        component_argument_shapes: BTreeMap::new(),
        known_humanoid_component_counts: BTreeMap::new(),
        malformed_component_lines: 0,
        status: "structure_only_unconfirmed",
    };
    let mut current = SavEntityState::default();
    let mut in_set = false;

    for line in contents.lines() {
        if line == "ENTITY:" {
            finish_sav_entity(&mut summary, &mut current);
            summary.entity_blocks += 1;
            in_set = false;
            continue;
        }
        if line == "SET:" {
            summary.set_directives += 1;
            in_set = true;
            continue;
        }
        if line.is_empty() {
            continue;
        }
        if !in_set {
            if line
                .split_once(';')
                .is_some_and(|(id, _)| id.parse::<i64>().is_ok())
            {
                current.has_id = true;
            }
            continue;
        }
        let Some((component, arguments)) = line.split_once(';') else {
            summary.malformed_component_lines += 1;
            continue;
        };
        if component.is_empty() {
            summary.malformed_component_lines += 1;
            continue;
        }
        *summary
            .component_counts
            .entry(component.to_owned())
            .or_default() += 1;
        summary
            .component_argument_shapes
            .entry(component.to_owned())
            .and_modify(|shape| shape.observe(arguments))
            .or_insert_with(|| SavComponentShape::new(arguments));
        current.components.insert(component.to_owned());
    }

    finish_sav_entity(&mut summary, &mut current);
    summary
}

fn count_sav_delimiters(contents: &str) -> SavDelimiterCounts {
    let mut counts = SavDelimiterCounts::default();
    for character in contents.chars() {
        match character {
            '|' => counts.pipe += 1,
            '*' => counts.star += 1,
            ';' => counts.semicolon += 1,
            ':' => counts.colon += 1,
            '\\' => counts.backslash += 1,
            '\n' => counts.newline += 1,
            _ => {}
        }
    }
    counts
}

fn count_delimited_fields(value: &str, delimiter: char) -> usize {
    if value.is_empty() {
        0
    } else {
        value.split(delimiter).count()
    }
}

#[derive(Default)]
struct SavEntityState {
    has_id: bool,
    components: BTreeSet<String>,
}

fn finish_sav_entity(summary: &mut SavSummary, state: &mut SavEntityState) {
    if !state.has_id && state.components.is_empty() {
        return;
    }
    if state.has_id {
        summary.entity_records += 1;
    }
    let is_humanoid = state.components.contains("Humanoid");
    let is_known_by_player = state.components.contains("Known by player");
    let has_name = state.components.contains("Name");
    let has_glyph = state.components.contains("Glyph");
    let has_skills = state.components.contains("Skills");
    let has_persona = state.components.contains("Persona");
    let has_position = state.components.contains("Position");
    let is_known_humanoid = is_known_by_player && is_humanoid;

    summary.humanoid_entities += usize::from(is_humanoid);
    summary.player_entities += usize::from(state.components.contains("Player"));
    summary.known_by_player_entities += usize::from(is_known_by_player);
    summary.known_humanoid_entities += usize::from(is_known_humanoid);
    summary.known_humanoids_with_name += usize::from(is_known_humanoid && has_name);
    summary.known_humanoids_with_glyph += usize::from(is_known_humanoid && has_glyph);
    summary.known_humanoids_with_skills += usize::from(is_known_humanoid && has_skills);
    summary.known_humanoids_with_persona += usize::from(is_known_humanoid && has_persona);
    summary.known_humanoids_with_position += usize::from(is_known_humanoid && has_position);
    if is_known_humanoid {
        for component in &state.components {
            *summary
                .known_humanoid_component_counts
                .entry(component.clone())
                .or_default() += 1;
        }
    }
    summary.entities_with_name += usize::from(has_name);
    summary.entities_with_glyph += usize::from(has_glyph);
    summary.entities_with_skills += usize::from(has_skills);
    summary.entities_with_persona += usize::from(has_persona);
    *state = SavEntityState::default();
}

fn summarize_zip(path: &Path) -> AppResult<ZipSummary> {
    let file = File::open(path).map_err(|error| AppError::io("abrir el ZIP", path, error))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| {
        AppError::new(
            "invalid_zip",
            "El archivo parece ZIP, pero su directorio no se pudo leer.",
            error.to_string(),
            Some(path),
            "Conserva el archivo como evidencia y comprueba si está incompleto o corrupto.",
        )
    })?;

    let total_entries = archive.len();
    let mut entries = Vec::new();
    let mut declared_compressed_bytes = 0_u64;
    let mut declared_uncompressed_bytes = 0_u64;
    let mut declared_size_limit_reached = false;
    let mut unsafe_path_entries = 0_usize;
    let mut suspicious_ratio_entries = 0_usize;

    for index in 0..total_entries.min(MAX_ZIP_ENTRIES) {
        let entry = archive.by_index(index).map_err(|error| {
            AppError::new(
                "invalid_zip_entry",
                "No se pudo leer una entrada del directorio ZIP.",
                error.to_string(),
                Some(path),
                "No extraigas el archivo; conserva el informe y revisa si el ZIP está corrupto.",
            )
        })?;

        let compressed_size = entry.compressed_size();
        let uncompressed_size = entry.size();
        let next_compressed = declared_compressed_bytes.saturating_add(compressed_size);
        let next_uncompressed = declared_uncompressed_bytes.saturating_add(uncompressed_size);
        if next_uncompressed > MAX_ZIP_DECLARED_BYTES {
            declared_size_limit_reached = true;
            break;
        }
        declared_compressed_bytes = next_compressed;
        declared_uncompressed_bytes = next_uncompressed;

        let unsafe_path = entry.enclosed_name().is_none();
        let suspicious_compression_ratio =
            is_suspicious_zip_ratio(compressed_size, uncompressed_size);

        unsafe_path_entries += usize::from(unsafe_path);
        suspicious_ratio_entries += usize::from(suspicious_compression_ratio);
        entries.push(ZipEntrySummary {
            name: entry.name().to_owned(),
            entry_kind: if entry.is_dir() {
                ZipEntryKind::Directory
            } else {
                ZipEntryKind::File
            },
            compression_method: format!("{:?}", entry.compression()),
            compressed_size,
            uncompressed_size,
            unsafe_path,
            suspicious_compression_ratio,
        });
    }

    Ok(ZipSummary {
        total_entries,
        listed_entries: entries.len(),
        declared_compressed_bytes,
        declared_uncompressed_bytes,
        truncated: total_entries > MAX_ZIP_ENTRIES || declared_size_limit_reached,
        declared_size_limit_reached,
        unsafe_path_entries,
        suspicious_ratio_entries,
        entries,
        status: "directory_only_unconfirmed",
    })
}

fn is_suspicious_zip_ratio(compressed_size: u64, uncompressed_size: u64) -> bool {
    if uncompressed_size < SUSPICIOUS_ZIP_MIN_BYTES {
        return false;
    }
    if compressed_size == 0 {
        return uncompressed_size > 0;
    }
    uncompressed_size as f64 / compressed_size as f64 >= SUSPICIOUS_ZIP_RATIO
}

#[cfg(feature = "sqlite-inspection")]
fn summarize_sqlite(path: &Path) -> AppResult<SqliteSummary> {
    use rusqlite::{Connection, OpenFlags};

    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| {
        AppError::new(
            "invalid_sqlite",
            "El archivo parece SQLite, pero no se pudo abrir en modo de solo lectura.",
            error.to_string(),
            Some(path),
            "Conserva el archivo como evidencia y comprueba si está incompleto o corrupto.",
        )
    })?;

    let application_id = pragma_i64(&connection, "application_id", path)?;
    let user_version = pragma_i64(&connection, "user_version", path)?;
    let page_size = pragma_i64(&connection, "page_size", path)?;
    let page_count = pragma_i64(&connection, "page_count", path)?;

    let mut statement = connection
        .prepare(
            "SELECT type, name, tbl_name
             FROM sqlite_schema
             WHERE type IN ('table', 'view', 'index', 'trigger')
               AND name NOT LIKE 'sqlite_%'
             ORDER BY type, name
             LIMIT ?1",
        )
        .map_err(|error| sqlite_query_error(path, error))?;
    let rows = statement
        .query_map([MAX_SQLITE_OBJECTS as i64 + 1], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|error| sqlite_query_error(path, error))?;

    let mut raw_objects = Vec::new();
    for row in rows {
        raw_objects.push(row.map_err(|error| sqlite_query_error(path, error))?);
    }
    let truncated = raw_objects.len() > MAX_SQLITE_OBJECTS;
    raw_objects.truncate(MAX_SQLITE_OBJECTS);

    let mut schema_objects = Vec::with_capacity(raw_objects.len());
    for (object_type, name, table_name) in raw_objects {
        let (columns, columns_truncated) = if object_type == "table" || object_type == "view" {
            sqlite_columns(&connection, &table_name, path)?
        } else {
            (Vec::new(), false)
        };
        schema_objects.push(SqliteSchemaObject {
            object_type,
            name,
            table_name,
            columns,
            columns_truncated,
        });
    }

    Ok(SqliteSummary {
        application_id,
        user_version,
        page_size,
        page_count,
        schema_objects,
        truncated,
        status: "schema_only_read_only",
    })
}

#[cfg(feature = "sqlite-inspection")]
fn pragma_i64(connection: &rusqlite::Connection, pragma: &str, path: &Path) -> AppResult<i64> {
    connection
        .query_row(&format!("PRAGMA {pragma}"), [], |row| row.get(0))
        .map_err(|error| sqlite_query_error(path, error))
}

#[cfg(feature = "sqlite-inspection")]
fn sqlite_columns(
    connection: &rusqlite::Connection,
    table_name: &str,
    path: &Path,
) -> AppResult<(Vec<SqliteColumnSummary>, bool)> {
    let quoted = table_name.replace('\'', "''");
    let mut statement = connection
        .prepare(&format!("PRAGMA table_info('{quoted}')"))
        .map_err(|error| sqlite_query_error(path, error))?;
    let rows = statement
        .query_map([], |row| {
            Ok(SqliteColumnSummary {
                position: row.get(0)?,
                name: row.get(1)?,
                declared_type: row.get(2)?,
                not_null: row.get::<_, i64>(3)? != 0,
                primary_key_position: row.get(5)?,
            })
        })
        .map_err(|error| sqlite_query_error(path, error))?;
    let mut columns = Vec::new();
    for row in rows.take(MAX_SQLITE_COLUMNS_PER_TABLE + 1) {
        columns.push(row.map_err(|error| sqlite_query_error(path, error))?);
    }
    let truncated = columns.len() > MAX_SQLITE_COLUMNS_PER_TABLE;
    columns.truncate(MAX_SQLITE_COLUMNS_PER_TABLE);
    Ok((columns, truncated))
}

#[cfg(feature = "sqlite-inspection")]
fn sqlite_query_error(path: &Path, error: rusqlite::Error) -> AppError {
    AppError::new(
        "sqlite_schema_error",
        "No se pudo leer el esquema SQLite.",
        error.to_string(),
        Some(path),
        "No modifiques la base; conserva el archivo y revisa si está incompleto.",
    )
}

fn summarize_json(value: &Value) -> JsonSummary {
    let mut summary = JsonSummary {
        root_type: value_type(value).to_owned(),
        paths: BTreeMap::new(),
        identifier_candidates: Vec::new(),
    };
    let mut identifiers = BTreeMap::new();
    visit_json(value, "$", 0, &mut summary, &mut identifiers);
    summary.identifier_candidates = identifiers
        .into_iter()
        .map(|(json_path, accumulator)| accumulator.finish(json_path))
        .collect();
    summary
}

#[derive(Debug)]
struct IdentifierAccumulator {
    key_kind: IdentifierKeyKind,
    value_types: BTreeSet<String>,
    value_counts: BTreeMap<String, usize>,
    occurrences: usize,
}

impl IdentifierAccumulator {
    fn new(key_kind: IdentifierKeyKind) -> Self {
        Self {
            key_kind,
            value_types: BTreeSet::new(),
            value_counts: BTreeMap::new(),
            occurrences: 0,
        }
    }

    fn observe(&mut self, value: &Value) {
        self.value_types.insert(value_type(value).to_owned());
        self.occurrences += 1;
        let fingerprint = fingerprint_json_scalar(value);
        *self.value_counts.entry(fingerprint).or_default() += 1;
    }

    fn finish(self, json_path: String) -> IdentifierCandidate {
        let duplicated_values = self
            .value_counts
            .values()
            .filter(|count| **count > 1)
            .count();
        let duplicate_occurrences = self
            .value_counts
            .values()
            .filter(|count| **count > 1)
            .map(|count| count - 1)
            .sum();

        IdentifierCandidate {
            json_path,
            key_kind: self.key_kind,
            value_types: self.value_types,
            occurrences: self.occurrences,
            distinct_values: self.value_counts.len(),
            duplicated_values,
            duplicate_occurrences,
            status: "candidate_unconfirmed",
        }
    }
}

fn visit_json(
    value: &Value,
    path: &str,
    depth: usize,
    summary: &mut JsonSummary,
    identifiers: &mut BTreeMap<String, IdentifierAccumulator>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let observation = summary.paths.entry(path.to_owned()).or_default();
    observation
        .observed_types
        .insert(value_type(value).to_owned());
    observation.occurrences += 1;
    if let Value::Array(items) = value {
        observation.minimum_array_length = Some(
            observation
                .minimum_array_length
                .map_or(items.len(), |current| current.min(items.len())),
        );
        observation.maximum_array_length = Some(
            observation
                .maximum_array_length
                .map_or(items.len(), |current| current.max(items.len())),
        );
    }

    if let Some(key_kind) = identifier_key_kind(terminal_json_key(path)) {
        if is_scalar_identifier_value(value) {
            identifiers
                .entry(path.to_owned())
                .or_insert_with(|| IdentifierAccumulator::new(key_kind))
                .observe(value);
        }
    }

    match value {
        Value::Object(map) => {
            for (key, child) in map {
                visit_json(
                    child,
                    &format!("{path}.{}", escape_key(key)),
                    depth + 1,
                    summary,
                    identifiers,
                );
            }
        }
        Value::Array(items) => {
            for child in items {
                visit_json(child, &format!("{path}[]"), depth + 1, summary, identifiers);
            }
        }
        _ => {}
    }
}

fn identifier_key_kind(key: &str) -> Option<IdentifierKeyKind> {
    let normalized = key
        .trim_matches(|character| matches!(character, '[' | ']' | '"'))
        .to_ascii_lowercase();
    if matches!(normalized.as_str(), "id" | "uuid" | "guid") {
        return Some(IdentifierKeyKind::DirectIdentifier);
    }
    if normalized.ends_with("_id")
        || normalized.ends_with("-id")
        || (key.ends_with("Id") && key.len() > 2)
    {
        return Some(IdentifierKeyKind::ReferenceLike);
    }
    None
}

fn is_scalar_identifier_value(value: &Value) -> bool {
    matches!(value, Value::String(_) | Value::Number(_))
}

fn fingerprint_json_scalar(value: &Value) -> String {
    let serialized = serde_json::to_vec(value).unwrap_or_default();
    format!("{:x}", Sha256::digest(serialized))
}

fn value_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(number) if number.is_i64() || number.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn escape_key(key: &str) -> String {
    if key
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-')
    {
        key.to_owned()
    } else {
        format!(
            "[{}]",
            serde_json::to_string(key).unwrap_or_else(|_| "\"?\"".to_owned())
        )
    }
}

fn find_candidate_keys(file: &Path, summary: &JsonSummary) -> Vec<CandidateKey> {
    const TERMS: [&str; 12] = [
        "knowledge",
        "known",
        "being",
        "npc",
        "skill",
        "craft",
        "recipe",
        "settlement",
        "location",
        "profession",
        "race",
        "occupation",
    ];

    let mut candidates = Vec::new();
    for path in summary.paths.keys() {
        let lower = terminal_json_key(path).to_ascii_lowercase();
        for term in TERMS {
            if lower.contains(term) {
                candidates.push(CandidateKey {
                    file: file.to_path_buf(),
                    json_path: path.clone(),
                    matched_term: term.to_owned(),
                    status: "candidate_unconfirmed",
                });
            }
        }
    }
    candidates
}

fn terminal_json_key(path: &str) -> &str {
    path.trim_end_matches("[]")
        .rsplit_once('.')
        .map(|(_, key)| key)
        .unwrap_or(path)
}

fn hash_file(path: &Path) -> AppResult<String> {
    let file =
        File::open(path).map_err(|error| AppError::io("abrir para calcular hash", path, error))?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| AppError::io("calcular hash", path, error))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn anonymize_relative_path(path: &Path) -> PathBuf {
    let mut anonymized = PathBuf::new();
    for component in path.components() {
        let value = component.as_os_str().to_string_lossy();
        let digest = Sha256::digest(value.as_bytes());
        let short_hash = format!("{:x}", digest);
        let extension = Path::new(value.as_ref())
            .extension()
            .and_then(|extension| extension.to_str())
            .filter(|extension| {
                !extension.is_empty()
                    && extension.len() <= 12
                    && extension
                        .chars()
                        .all(|character| character.is_ascii_alphanumeric())
            });
        let redacted = match extension {
            Some(extension) => format!("entry-{}.{}", &short_hash[..12], extension),
            None => format!("entry-{}", &short_hash[..12]),
        };
        anonymized.push(redacted);
    }
    anonymized
}

fn anonymize_message(message: &str, root: &str, aliases: &[(PathBuf, PathBuf)]) -> String {
    let mut anonymized = message.to_owned();
    for (original, alias) in aliases {
        let original = original.display().to_string();
        let alias = alias.display().to_string();
        anonymized = anonymized.replace(&original, &alias);
    }
    anonymized.replace(root, "<SNAPSHOT>")
}

fn anonymize_archive_name(name: &str) -> String {
    let normalized = name.replace('\\', "/");
    let mut anonymized = normalized
        .split('/')
        .filter(|component| !component.is_empty())
        .map(|component| {
            let digest = Sha256::digest(component.as_bytes());
            let short_hash = format!("{:x}", digest);
            let extension = Path::new(component)
                .extension()
                .and_then(|extension| extension.to_str())
                .filter(|extension| {
                    !extension.is_empty()
                        && extension.len() <= 12
                        && extension
                            .chars()
                            .all(|character| character.is_ascii_alphanumeric())
                });
            match extension {
                Some(extension) => format!("entry-{}.{}", &short_hash[..12], extension),
                None => format!("entry-{}", &short_hash[..12]),
            }
        })
        .collect::<Vec<_>>()
        .join("/");
    if name.ends_with('/') || name.ends_with('\\') {
        anonymized.push('/');
    }
    anonymized
}

fn anonymize_schema_name(name: &str) -> String {
    let digest = Sha256::digest(name.as_bytes());
    format!("schema-{:x}", digest)[..19].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn create_test_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).expect("create ZIP fixture");
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, contents) in entries {
            writer.start_file(*name, options).expect("start ZIP entry");
            writer.write_all(contents).expect("write ZIP entry");
        }
        writer.finish().expect("finish ZIP fixture");
    }

    #[test]
    fn detects_known_file_signatures() {
        assert_eq!(detect_type(b"SQLite format 3\0rest"), DetectedType::Sqlite);
        assert_eq!(detect_type(b"PK\x03\x04rest"), DetectedType::Zip);
        assert_eq!(detect_type(b"\x1f\x8brest"), DetectedType::Gzip);
        assert_eq!(detect_type(br#" {"npc": []}"#), DetectedType::Json);
        assert_eq!(detect_type(b"plain text"), DetectedType::Text);
    }

    #[test]
    fn summarizes_json_without_copying_values() {
        let value = serde_json::json!({
            "knownNpcs": [{"name": "Private name", "skills": {"smithing": 10}}]
        });
        let summary = summarize_json(&value);
        assert!(summary.paths.contains_key("$.knownNpcs[]"));
        assert!(summary.paths.contains_key("$.knownNpcs[].skills.smithing"));
        let serialized = serde_json::to_string(&summary).expect("summary should serialize");
        assert!(!serialized.contains("Private name"));
    }

    #[test]
    fn summarizes_array_cardinality_across_repeated_paths() {
        let value = serde_json::json!({
            "groups": [
                {"members": [1]},
                {"members": [1, 2, 3]},
                {"members": []}
            ]
        });

        let summary = summarize_json(&value);
        let observation = summary
            .paths
            .get("$.groups[].members")
            .expect("members path");
        assert_eq!(observation.occurrences, 3);
        assert_eq!(observation.minimum_array_length, Some(0));
        assert_eq!(observation.maximum_array_length, Some(3));
    }

    #[test]
    fn identifier_candidates_report_duplicates_without_values() {
        let value = serde_json::json!({
            "recipes": [
                {"id": "private-recipe", "itemId": 10},
                {"id": "private-recipe", "itemId": 11},
                {"id": "another-private-recipe", "itemId": 10}
            ]
        });

        let summary = summarize_json(&value);
        let direct = summary
            .identifier_candidates
            .iter()
            .find(|candidate| candidate.json_path == "$.recipes[].id")
            .expect("direct identifier candidate");
        assert_eq!(direct.key_kind, IdentifierKeyKind::DirectIdentifier);
        assert_eq!(direct.occurrences, 3);
        assert_eq!(direct.distinct_values, 2);
        assert_eq!(direct.duplicated_values, 1);
        assert_eq!(direct.duplicate_occurrences, 1);

        let reference = summary
            .identifier_candidates
            .iter()
            .find(|candidate| candidate.json_path == "$.recipes[].itemId")
            .expect("reference candidate");
        assert_eq!(reference.key_kind, IdentifierKeyKind::ReferenceLike);
        assert_eq!(reference.distinct_values, 2);
        assert_eq!(reference.duplicated_values, 1);

        let serialized = serde_json::to_string(&summary).expect("serialize summary");
        assert!(!serialized.contains("private-recipe"));
        assert!(!serialized.contains("another-private-recipe"));
    }

    #[test]
    fn anonymization_removes_relative_names_but_preserves_extensions() {
        let report = InspectionReport {
            inspected_path: PathBuf::from("/tmp/private-root"),
            entries: vec![FileReport {
                relative_path: PathBuf::from("Ivan World").join("character.json"),
                size: 1,
                modified_unix_seconds: None,
                detected_type: DetectedType::Json,
                sha256: "hash".to_owned(),
                json_summary: None,
                binary_summary: None,
                zip_summary: None,
                sqlite_summary: None,
                sav_summary: None,
                warning: Some("/tmp/private-root/Ivan World/character.json".to_owned()),
            }],
            candidate_keys: vec![CandidateKey {
                file: PathBuf::from("Ivan World").join("character.json"),
                json_path: "$.knownNpcs".to_owned(),
                matched_term: "known".to_owned(),
                status: "candidate_unconfirmed",
            }],
            warnings: vec!["Failure at /tmp/private-root".to_owned()],
        };

        let anonymized = anonymize_report(report);
        let serialized = serde_json::to_string(&anonymized).expect("serialize report");
        assert!(!serialized.contains("Ivan"));
        assert!(!serialized.contains("character"));
        assert!(!serialized.contains("private-root"));
        assert!(serialized.contains(".json"));
        assert!(serialized.contains("<SNAPSHOT>"));
        assert_eq!(
            anonymized.entries[0].relative_path,
            anonymized.candidate_keys[0].file
        );
    }

    #[test]
    fn candidate_terms_match_the_terminal_key_only() {
        let value = serde_json::json!({
            "knownNpcs": [{
                "name": "Synthetic",
                "location": {"region": "Synthetic"},
                "skills": {"smithing": 10}
            }]
        });
        let summary = summarize_json(&value);
        let candidates = find_candidate_keys(Path::new("save.json"), &summary);

        assert!(candidates.iter().any(|candidate| {
            candidate.json_path == "$.knownNpcs" && candidate.matched_term == "npc"
        }));
        assert!(candidates.iter().any(|candidate| {
            candidate.json_path == "$.knownNpcs[].location" && candidate.matched_term == "location"
        }));
        assert!(!candidates.iter().any(|candidate| {
            candidate.json_path == "$.knownNpcs[].location.region"
                && candidate.matched_term == "npc"
        }));
    }

    #[test]
    fn inspection_limits_file_count_without_failing_the_report() {
        let root = tempfile::tempdir().expect("inspection root");
        fs::write(root.path().join("one.json"), b"{}").expect("first file");
        fs::write(root.path().join("two.json"), b"{}").expect("second file");

        let report = inspect_path_with_limits(
            root.path(),
            &InspectionLimits {
                max_files: 1,
                max_walk_depth: 4,
                max_total_bytes: 1024,
            },
        )
        .expect("limited report");

        assert_eq!(report.entries.len(), 1);
        assert!(report
            .warnings
            .iter()
            .any(|warning| warning.contains("límite de 1 archivos")));
    }

    #[test]
    fn inspection_limits_total_bytes() {
        let root = tempfile::tempdir().expect("inspection root");
        fs::write(root.path().join("large.bin"), [0_u8; 16]).expect("large file");

        let report = inspect_path_with_limits(
            root.path(),
            &InspectionLimits {
                max_files: 10,
                max_walk_depth: 4,
                max_total_bytes: 8,
            },
        )
        .expect("limited report");

        assert!(report.entries.is_empty());
        assert!(report
            .warnings
            .iter()
            .any(|warning| warning.contains("límite total de 8 bytes")));
    }

    #[test]
    fn summarizes_unknown_binary_sample_without_extracting_strings() {
        let sample = [0_u8, 0, 255, 255];
        let summary = summarize_binary_sample(&sample);

        assert_eq!(summary.sample_size, 4);
        assert_eq!(summary.signature_hex, "00 00 ff ff");
        assert_eq!(summary.distinct_byte_values, 2);
        assert_eq!(summary.printable_ascii_ratio, 0.0);
        assert_eq!(summary.zero_byte_ratio, 0.5);
        assert!((summary.entropy_bits_per_byte - 1.0).abs() < f64::EPSILON);
        assert_eq!(summary.status, "sample_only_unconfirmed");
    }

    #[test]
    fn summarizes_sav_entity_structure_without_values() {
        let contents = "ENTITY:\n123;private\nSET:\nName;Private|Hero\nGlyph;@|white\nHumanoid;1|2\nKnown by player;1\nSkills;smithing*10\nCrafter;private\nPersona;private\nPosition;1|2|3\nENTITY:\n456;private\nSET:\nName;Private Animal\nGlyph;d|gray\nKnown by player;1\n";

        let summary = summarize_sav_text(contents);
        let serialized = serde_json::to_string(&summary).expect("serialize SAV summary");

        assert_eq!(summary.entity_blocks, 2);
        assert_eq!(summary.entity_records, 2);
        assert_eq!(summary.humanoid_entities, 1);
        assert_eq!(summary.known_by_player_entities, 2);
        assert_eq!(summary.known_humanoid_entities, 1);
        assert_eq!(summary.known_humanoids_with_name, 1);
        assert_eq!(summary.known_humanoids_with_skills, 1);
        assert_eq!(summary.known_humanoids_with_persona, 1);
        assert_eq!(summary.known_humanoids_with_position, 1);
        assert_eq!(summary.entities_with_name, 2);
        assert_eq!(summary.entities_with_skills, 1);
        assert_eq!(summary.component_counts.get("Name"), Some(&2));
        assert_eq!(summary.component_counts.get("Humanoid"), Some(&1));
        assert_eq!(
            summary.known_humanoid_component_counts.get("Crafter"),
            Some(&1)
        );
        assert_eq!(summary.status, "structure_only_unconfirmed");
        assert!(!serialized.contains("Private"));
        assert!(!serialized.contains("smithing"));
    }

    #[test]
    fn binary_entropy_reaches_eight_bits_for_uniform_byte_values() {
        let sample = (0_u8..=255).collect::<Vec<_>>();
        let summary = summarize_binary_sample(&sample);

        assert_eq!(summary.distinct_byte_values, 256);
        assert!((summary.entropy_bits_per_byte - 8.0).abs() < 0.000_001);
        assert_eq!(
            summary.signature_hex,
            "00 01 02 03 04 05 06 07 08 09 0a 0b 0c 0d 0e 0f"
        );
    }

    #[test]
    fn zip_summary_lists_directory_entries_without_extracting_them() {
        let root = tempfile::tempdir().expect("ZIP root");
        let archive_path = root.path().join("fixture.zip");
        create_test_zip(
            &archive_path,
            &[
                ("private/data.json", br#"{"value":"not inspected"}"#),
                ("../escape.bin", &[0, 1, 2]),
            ],
        );

        let summary = summarize_zip(&archive_path).expect("ZIP summary");
        assert_eq!(summary.total_entries, 2);
        assert_eq!(summary.listed_entries, 2);
        assert_eq!(summary.unsafe_path_entries, 1);
        assert!(summary
            .entries
            .iter()
            .any(|entry| entry.name == "../escape.bin" && entry.unsafe_path));
        assert_eq!(summary.status, "directory_only_unconfirmed");
        assert!(!root.path().join("private").exists());
        assert!(!root.path().join("escape.bin").exists());
    }

    #[test]
    fn archive_names_are_anonymized_deterministically() {
        let first = anonymize_archive_name("Private World/character.json");
        let second = anonymize_archive_name("Private World/character.json");

        assert_eq!(first, second);
        assert!(!first.contains("Private"));
        assert!(!first.contains("character"));
        assert!(first.ends_with(".json"));
    }

    #[test]
    fn zip_ratio_guard_flags_only_large_extreme_entries() {
        assert!(!is_suspicious_zip_ratio(1, SUSPICIOUS_ZIP_MIN_BYTES - 1));
        assert!(is_suspicious_zip_ratio(1, SUSPICIOUS_ZIP_MIN_BYTES));
        assert!(is_suspicious_zip_ratio(0, SUSPICIOUS_ZIP_MIN_BYTES));
        assert!(!is_suspicious_zip_ratio(
            SUSPICIOUS_ZIP_MIN_BYTES,
            SUSPICIOUS_ZIP_MIN_BYTES
        ));
    }

    #[cfg(feature = "sqlite-inspection")]
    #[test]
    fn sqlite_summary_reads_schema_without_rows_or_writes() {
        let root = tempfile::tempdir().expect("SQLite root");
        let database_path = root.path().join("private-save.sqlite");
        {
            let connection = rusqlite::Connection::open(&database_path).expect("create SQLite");
            connection
                .execute_batch(
                    "PRAGMA user_version = 7;
                     PRAGMA application_id = 1234;
                     CREATE TABLE private_npcs (
                         id INTEGER PRIMARY KEY,
                         private_name TEXT NOT NULL
                     );
                     INSERT INTO private_npcs (private_name) VALUES ('Secret NPC');",
                )
                .expect("SQLite fixture");
        }

        let summary = summarize_sqlite(&database_path).expect("SQLite summary");
        assert_eq!(summary.user_version, 7);
        assert_eq!(summary.application_id, 1234);
        let table = summary
            .schema_objects
            .iter()
            .find(|object| object.name == "private_npcs")
            .expect("table summary");
        assert_eq!(table.object_type, "table");
        assert!(table
            .columns
            .iter()
            .any(|column| column.name == "private_name" && column.not_null));

        let serialized = serde_json::to_string(&summary).expect("serialize schema");
        assert!(!serialized.contains("Secret NPC"));
        let connection = rusqlite::Connection::open(&database_path).expect("reopen SQLite fixture");
        let count: i64 = connection
            .query_row("SELECT count(*) FROM private_npcs", [], |row| row.get(0))
            .expect("row still exists");
        assert_eq!(count, 1);
    }

    #[test]
    fn sqlite_schema_names_are_anonymized_without_losing_shape() {
        let mut report = InspectionReport {
            inspected_path: PathBuf::from("/tmp/private"),
            entries: vec![FileReport {
                relative_path: PathBuf::from("private.sqlite"),
                size: 1,
                modified_unix_seconds: None,
                detected_type: DetectedType::Sqlite,
                sha256: "hash".to_owned(),
                json_summary: None,
                binary_summary: None,
                zip_summary: None,
                sqlite_summary: Some(SqliteSummary {
                    application_id: 0,
                    user_version: 1,
                    page_size: 4096,
                    page_count: 1,
                    schema_objects: vec![SqliteSchemaObject {
                        object_type: "table".to_owned(),
                        name: "private_npcs".to_owned(),
                        table_name: "private_npcs".to_owned(),
                        columns: vec![SqliteColumnSummary {
                            position: 0,
                            name: "private_name".to_owned(),
                            declared_type: "TEXT".to_owned(),
                            not_null: false,
                            primary_key_position: 0,
                        }],
                        columns_truncated: false,
                    }],
                    truncated: false,
                    status: "schema_only_read_only",
                }),
                sav_summary: None,
                warning: None,
            }],
            candidate_keys: Vec::new(),
            warnings: Vec::new(),
        };

        report = anonymize_report(report);
        let serialized = serde_json::to_string(&report).expect("serialize report");
        assert!(!serialized.contains("private_npcs"));
        assert!(!serialized.contains("private_name"));
        assert!(serialized.contains("schema-"));
        assert!(serialized.contains("\"TEXT\""));
    }
}
