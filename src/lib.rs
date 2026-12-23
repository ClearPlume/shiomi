use crate::error::{ConfigError, Error};

pub mod app;
pub mod catalog;
pub mod engine;
pub mod error;
pub mod flight;
pub mod program;
mod prompt;
pub mod protocol;
pub mod provider;
pub mod request;
pub mod role;
pub mod store;
pub mod tool;

pub fn load_env() -> Result<(), Error> {
    match dotenvy::dotenv() {
        Ok(path) => {
            log::debug!("loaded env file from {}", path.display());
            Ok(())
        }
        Err(e) if e.not_found() => Ok(()),
        Err(e) => Err(Error::Config(ConfigError::ParseError(e))),
    }
}

fn replace_file(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    use std::fs;
    use std::io::Write;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_added_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let written = file.write_all(contents).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|_| fs::rename(&temp, path)) {
        let _ = fs::remove_file(temp);
        return Err(e);
    }
    Ok(())
}
