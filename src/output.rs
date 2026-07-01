use crate::error::{AppError, AppResult};
use serde::Serialize;
use std::fs;
use std::path::Path;

pub fn render<T: Serialize>(
    value: &T,
    json: bool,
    output: Option<&Path>,
    human: impl FnOnce(&T) -> String,
) -> AppResult<()> {
    let rendered = if json {
        serde_json::to_string_pretty(value).map_err(|error| {
            AppError::new(
                "serialization_error",
                "No se pudo generar la salida JSON.",
                error.to_string(),
                output,
                "Revisa el informe técnico y vuelve a ejecutar el comando.",
            )
        })?
    } else {
        human(value)
    };

    if let Some(path) = output {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| AppError::io("crear la carpeta del informe", parent, error))?;
        }
        fs::write(path, rendered)
            .map_err(|error| AppError::io("escribir el informe", path, error))?;
    } else {
        println!("{rendered}");
    }

    Ok(())
}
