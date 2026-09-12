use serde::Deserialize;
use crate::protocol::generate_content::Role;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponseChunk {
    pub candidates: Vec<Candidate>,
    pub model_version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub content: Content,
    pub finish_reason: Option<String>,
}

#[derive(Deserialize)]
pub struct Content {
    pub parts: Vec<Part>,
    pub role: Option<Role>,
}

#[derive(Deserialize)]
pub struct Part {
    pub text: String,
    pub thought: Option<bool>,
}
