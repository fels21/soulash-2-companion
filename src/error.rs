use serde::Serialize;
use std::fmt::{Display, Formatter};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Serialize)]
pub struct AppError {
    pub code: &'static str,
    pub category: &'static str,
    pub recoverable: bool,
    pub message: String,
    pub technical_detail: String,
    pub affected_path: Option<String>,
    pub occurred_at_unix_seconds: u64,
    pub recommended_action: String,
}

impl AppError {
    pub fn new(
        code: &'static str,
        message: impl Into<String>,
        technical_detail: impl Into<String>,
        affected_path: Option<&Path>,
        recommended_action: impl Into<String>,
    ) -> Self {
        let (category, recoverable) = classify_error(code);
        Self {
            code,
            category,
            recoverable,
            message: message.into(),
            technical_detail: technical_detail.into(),
            affected_path: affected_path.map(|path| path.display().to_string()),
            occurred_at_unix_seconds: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            recommended_action: recommended_action.into(),
        }
    }

    pub fn io(action: &str, path: &Path, error: std::io::Error) -> Self {
        Self::new(
            "io_error",
            format!("Could not {action}."),
            error.to_string(),
            Some(path),
            "Comprueba que la ruta existe y que el usuario tiene permiso de lectura.",
        )
    }

    pub fn invalid_path(path: &Path, detail: impl Into<String>) -> Self {
        Self::new(
            "invalid_path",
            "The selected path is not valid for this operation.",
            detail,
            Some(path),
            "Select the correct folder or file manually.",
        )
    }

    pub fn anonymized(mut self) -> Self {
        if let Some(path) = self.affected_path.take() {
            self.technical_detail = self.technical_detail.replace(&path, "<REDACTED_PATH>");
            self.affected_path = Some("<REDACTED_PATH>".to_owned());
        }
        self
    }
}

fn classify_error(code: &str) -> (&'static str, bool) {
    if code.contains("limit")
        || code.contains("space")
        || code == "save_not_stable"
        || code == "save_changed_during_copy"
        || code == "snapshot_validation_failed"
    {
        return ("resource_or_transient", true);
    }
    if code == "invalid_path" {
        return ("invalid_input", true);
    }
    if code.starts_with("invalid_") || code.contains("format") || code.contains("schema") {
        return ("incompatible_or_corrupt", false);
    }
    if code == "io_error" {
        return ("io", true);
    }
    ("internal", false)
}

impl Display for AppError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)?;
        if let Some(path) = &self.affected_path {
            write!(formatter, " ({path})")?;
        }
        write!(formatter, "\nDetail: {}", self.technical_detail)?;
        write!(
            formatter,
            "\nRecommended action: {}",
            self.recommended_action
        )
    }
}

impl std::error::Error for AppError {}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_transient_and_corrupt_errors_differently() {
        let transient = AppError::new("save_not_stable", "message", "detail", None, "retry");
        assert_eq!(transient.category, "resource_or_transient");
        assert!(transient.recoverable);

        let corrupt = AppError::new("invalid_zip", "message", "detail", None, "inspect");
        assert_eq!(corrupt.category, "incompatible_or_corrupt");
        assert!(!corrupt.recoverable);
    }
}
