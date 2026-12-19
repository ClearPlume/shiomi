use crate::protocol::ChatMessage;
use crate::protocol::generate_content::Role;
use crate::request::Reasoning;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request<R> {
    pub system_instruction: Content,
    pub generation_config: GenerationConfig<R>,
    pub contents: Vec<Content>,
}

#[derive(Serialize)]
pub struct Content {
    pub parts: Vec<Part>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

impl From<ChatMessage> for Content {
    fn from(message: ChatMessage) -> Self {
        Self {
            parts: vec![Part { text: message.content }],
            role: match message.role {
                crate::role::Role::Assistant => Some(Role::Model),
                crate::role::Role::User => Some(Role::User),
                crate::role::Role::System => None,
            },
        }
    }
}

#[derive(Serialize)]
pub struct Part {
    pub text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationConfig<R> {
    #[serde(flatten)]
    pub reasoning: R,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingField {
    thinking_config: ThinkingConfig,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ThinkingConfig {
    include_thoughts: bool,
    thinking_level: ThinkingLevel,
}

#[derive(Serialize)]
#[serde(rename_all = "UPPERCASE")]
enum ThinkingLevel {
    High,
    Medium,
    Low,
    Minimal,
}

impl From<Reasoning> for ThinkingField {
    fn from(reasoning: Reasoning) -> Self {
        Self {
            thinking_config: ThinkingConfig {
                include_thoughts: true,
                thinking_level: match reasoning {
                    Reasoning::Max => ThinkingLevel::High,
                    Reasoning::Medium => ThinkingLevel::Medium,
                    Reasoning::Low => ThinkingLevel::Low,
                    // Google 无法禁用推理
                    Reasoning::None => ThinkingLevel::Minimal,
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    mod generate_content {
        use crate::protocol::generate_content::request::ThinkingField;
        use crate::protocol::json;
        use crate::request::Reasoning;

        #[test]
        fn max_maps_to_high() {
            let field: ThinkingField = Reasoning::Max.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinkingConfig":{"includeThoughts":true,"thinkingLevel":"HIGH"}}"#,
            );
        }

        #[test]
        fn medium_maps_to_medium() {
            let field: ThinkingField = Reasoning::Medium.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinkingConfig":{"includeThoughts":true,"thinkingLevel":"MEDIUM"}}"#,
            );
        }

        #[test]
        fn low_maps_to_low() {
            let field: ThinkingField = Reasoning::Low.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinkingConfig":{"includeThoughts":true,"thinkingLevel":"LOW"}}"#,
            );
        }

        #[test]
        fn none_maps_to_minimal() {
            let field: ThinkingField = Reasoning::None.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinkingConfig":{"includeThoughts":true,"thinkingLevel":"MINIMAL"}}"#,
            );
        }
    }
}
