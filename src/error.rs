#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Session(String),

    #[error("configuration error: {0}")]
    Config(#[from] ConfigError),

    #[error(transparent)]
    Http(#[from] ureq::Error),

    #[error(transparent)]
    IO(#[from] std::io::Error),

    #[error(transparent)]
    Json(#[from] serde_path_to_error::Error<serde_json::Error>),

    #[error("unexpected response: {0}")]
    Protocol(String),

    #[error("{status}: {body}")]
    Api { status: u16, body: String },
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error(transparent)]
    ParseError(#[from] dotenvy::Error),

    #[error("{0} not set")]
    NotSet(&'static str),

    #[error("{0} contains control characters")]
    Malformed(&'static str),

    #[error("{name} does not exist: {path}")]
    NotFound { name: String, path: String },
}
