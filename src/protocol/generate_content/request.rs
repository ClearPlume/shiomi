use crate::program::{content::Content as Output, launch::Launch};
use crate::protocol::generate_content::Role;
use crate::request::Reasoning;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request<R> {
    pub system_instruction: Content,
    pub generation_config: GenerationConfig<R>,
    pub contents: Vec<Content>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<Value>,
}

#[derive(Serialize)]
pub struct Content {
    pub parts: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

pub(super) fn history<'a>(launches: impl IntoIterator<Item = &'a Launch>) -> Vec<Content> {
    let mut contents = vec![];
    for (launch, context) in crate::protocol::with_context(launches) {
        for text in context.iter().chain([&launch.directive]) {
            contents.push(Content {
                role: Some(Role::User),
                parts: vec![json!({"text":text})],
            });
        }
        for burn in &launch.trajectory {
            let mut parts = vec![];
            let mut results = vec![];
            for element in &burn.output {
                let mut part = match &element.content {
                    Output::Text(text) if !text.is_empty() || element.echo.is_some() => json!({"text":text}),
                    Output::Reasoning(text) if element.echo.is_some() => json!({"text":text,"thought":true}),
                    Output::ToolCall(call) => {
                        let args = serde_json::from_str::<Value>(&call.arguments).ok().filter(Value::is_object);
                        let mut function = json!({"name":call.name,"args":args.unwrap_or_else(|| json!({}))});
                        if let Some(id) = &call.id {
                            function["id"] = json!(id);
                        }
                        if let Some(result) = burn.results.iter().find(|r| r.identity == call.identity) {
                            let (error, detail) = crate::protocol::feedback(&result.outcome);
                            let response = if error { json!({"error":detail}) } else { json!({"output":detail}) };
                            let mut result = json!({"name":call.name,"response":response});
                            if let Some(id) = &call.id {
                                result["id"] = json!(id);
                            }
                            results.push(json!({"functionResponse":result}));
                        }
                        json!({"functionCall":function})
                    }
                    _ => continue,
                };
                if let Some(signature) = &element.echo {
                    part["thoughtSignature"] = signature.clone();
                }
                parts.push(part);
            }
            if !parts.is_empty() {
                contents.push(Content {
                    role: Some(Role::Model),
                    parts,
                });
            }
            if !results.is_empty() {
                contents.push(Content {
                    role: Some(Role::User),
                    parts: results,
                });
            }
        }
    }
    contents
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
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking_level: Option<ThinkingLevel>,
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
                    Reasoning::Default => None,
                    Reasoning::Max => Some(ThinkingLevel::High),
                    Reasoning::Medium => Some(ThinkingLevel::Medium),
                    Reasoning::Low => Some(ThinkingLevel::Low),
                    // Google 无法禁用推理
                    Reasoning::None => Some(ThinkingLevel::Minimal),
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
