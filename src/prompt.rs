use crate::error::{ConfigError, Error};
use crate::request::Message;
use crate::role::Role::System;
use chrono::Local;
use std::fs;
use std::path::Path;

pub fn system() -> Result<Message, Error> {
    let base = std::env::var("PROMPT_PATH")
        .map_err(|_| Error::Config(ConfigError::NotSet("PROMPT_PATH")))?;
    let base = Path::new(&base);

    if !base.exists() {
        return Err(Error::Config(ConfigError::NotFound {
            name: "PROMPT_PATH".to_string(),
            path: base.display().to_string(),
        }));
    }

    let prompt_files: Vec<String> = std::env::var("PROMPT_FILES")
        .map(|files| {
            files
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.starts_with('#'))
                .map(String::from)
                .collect()
        })
        .map_err(|_| Error::Config(ConfigError::NotSet("PROMPT_FILES")))?;

    for file in &prompt_files {
        if !base.join(file).exists() {
            return Err(Error::Config(ConfigError::NotFound {
                name: file.to_string(),
                path: base.display().to_string(),
            }));
        }
    }

    let system = prompt_files
        .iter()
        .map(|file_name| {
            let content = fs::read_to_string(base.join(file_name)).expect(r"¯\_(ツ)_/¯");
            format!("## {file_name}\n\n{content}")
        })
        .collect::<Vec<String>>()
        .join("\n\n");

    Ok(Message {
        role: System,
        content: system,
        timestamp: Local::now(),
    })
}
