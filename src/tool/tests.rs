use super::*;
use crate::app::Shiomi;
use serde::Deserialize;
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

struct Ping;

impl Tool for Ping {
    const NAME: &'static str = "ping";
    const DESCRIPTION: &'static str = "Return a greeting";
    type Args = Empty;
    type Output = String;

    fn invoke(&self, _cwd: &std::path::Path, _: Empty) -> Result<String, String> {
        Ok(format!("你好\n{}", "潮".repeat(100)))
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    /// 文件路径
    path: String,
    limit: Option<u32>,
}

#[derive(Serialize)]
struct Lines {
    text: String,
    count: u32,
}

#[derive(Default)]
struct Read(Arc<AtomicUsize>);

impl Tool for Read {
    const NAME: &'static str = "read";
    const DESCRIPTION: &'static str = "Read lines";
    type Args = ReadArgs;
    type Output = Lines;

    fn invoke(&self, _cwd: &std::path::Path, args: ReadArgs) -> Result<Lines, String> {
        self.0.fetch_add(1, Ordering::Relaxed);
        match args.path.as_str() {
            "missing" => Err("未找到\n文件".into()),
            _ if args.limit == Some(1) => Ok(Lines {
                text: "甲".into(), count: 1
            }),
            _ => Ok(Lines {
                text: "甲\n乙".into(),
                count: 2,
            }),
        }
    }

    fn describe_args(&self, args: &ReadArgs) -> Option<String> {
        args.limit.is_none().then(|| format!("读取 {}", args.path))
    }

    fn describe_output(&self, output: &Lines) -> Option<String> {
        (output.count > 1).then(|| format!("读取了 {} 行", output.count))
    }
}

#[test]
fn app_registers_heterogeneous_tools_with_derived_schemas() {
    let tools = vec![RegisteredTool::new(Ping), RegisteredTool::new(Read::default())];
    let app = Shiomi::open("Test".into(), std::env::temp_dir().join("shiomi-schema-test"), tools).unwrap();
    let specs = app.specs();
    assert_eq!(specs.len(), 2);
    assert_eq!(specs[0].name, "ping");
    assert_eq!(specs[0].parameters["type"], "object");
    let spec = &specs[1];
    assert_eq!(spec.name, "read");
    assert_eq!(spec.description, Read::DESCRIPTION);
    let schema = &spec.parameters;
    assert_eq!(schema["required"], json!(["path"]));
    assert_eq!(schema["properties"]["path"]["description"], "文件路径");
    assert_eq!(schema["properties"]["path"]["type"], "string");
    assert_eq!(schema["properties"]["limit"]["type"], json!(["integer", "null"]));
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(app.specs()[1].parameters, *schema);
}

#[test]
fn string_output_stays_unquoted_and_only_the_summary_is_truncated() {
    let tool = RegisteredTool::new(Ping);
    let call = tool.prepare("{}").unwrap();
    assert_eq!(call.description, "ping");
    let (outcome, summary) = call.resolve(&std::env::temp_dir(), Verdict::Allow(Grant::Policy));
    assert_eq!(summary.unwrap(), format!("你好 {}…", "潮".repeat(96)));
    assert!(
        matches!(outcome, Outcome::Executed { grant: Grant::Policy, success: true, detail } if detail == format!("你好\n{}", "潮".repeat(100)))
    );
}

#[test]
fn custom_descriptions_leave_the_original_call_and_full_result_intact() {
    let count = Arc::default();
    let tool = RegisteredTool::new(Read(Arc::clone(&count)));
    let call = ToolCall {
        identity: "local".into(),
        id: Some("remote".into()),
        name: "read".into(),
        description: None,
        arguments: r#"{ "path": "a.txt" }"#.into(),
    };
    let prepared = tool.prepare(&call.arguments).unwrap();
    assert_eq!(prepared.description, "读取 a.txt");
    assert_eq!(count.load(Ordering::Relaxed), 0);
    let (outcome, summary) = prepared.resolve(&std::env::temp_dir(), Verdict::Allow(Grant::Asked));
    assert_eq!(count.load(Ordering::Relaxed), 1);
    assert_eq!(summary.as_deref(), Some("读取了 2 行"));
    let result = ToolResult::new(&call, outcome);
    assert_eq!(result.identity, call.identity);
    assert_eq!(result.id, call.id);
    assert_eq!(call.arguments, r#"{ "path": "a.txt" }"#);
    assert!(
        matches!(result.outcome, Outcome::Executed { grant: Grant::Asked, success: true, detail } if detail == r#"{"text":"甲\n乙","count":2}"#)
    );
}

#[test]
fn default_descriptions_preserve_field_order_and_use_compact_json() {
    let tool = RegisteredTool::new(Read::default());
    let call = tool.prepare(r#"{"path":"a.txt","limit":1}"#).unwrap();
    assert_eq!(call.description, "read  path: a.txt; limit: 1");
    let (_, summary) = call.resolve(&std::env::temp_dir(), Verdict::Allow(Grant::Asked));
    assert_eq!(summary.as_deref(), Some(r#"{"text":"甲","count":1}"#));
}

#[test]
fn invalid_denied_and_dropped_calls_never_invoke() {
    let count = Arc::default();
    let tool = RegisteredTool::new(Read(Arc::clone(&count)));
    for (raw, hint) in [
        ("{", "EOF"),
        ("{}", "path"),
        (r#"{"path":false}"#, "path"),
        (r#"{"path":"a","limit":-1}"#, "limit"),
        (r#"{"path":"a","extra":1}"#, "extra"),
        (r#"["a",1]"#, "object"),
    ] {
        assert!(
            matches!(tool.prepare(raw), Err(Outcome::InvalidArguments(reason)) if reason.contains(hint)),
            "{raw}"
        );
    }
    let call = tool.prepare(r#"{"path":"a"}"#).unwrap();
    assert!(
        matches!(call.resolve(&std::env::temp_dir(), Verdict::Deny(Some("保留".into()))), (Outcome::Denied(Some(note)), None) if note == "保留")
    );
    drop(tool.prepare(r#"{"path":"a"}"#).unwrap());
    assert_eq!(count.load(Ordering::Relaxed), 0);
}

#[test]
fn execution_errors_keep_the_original_message() {
    let tool = RegisteredTool::new(Read::default());
    let call = tool.prepare(r#"{"path":"missing"}"#).unwrap();
    let (outcome, summary) = call.resolve(&std::env::temp_dir(), Verdict::Allow(Grant::Asked));
    assert_eq!(summary.as_deref(), Some("未找到 文件"));
    assert!(matches!(outcome, Outcome::Executed { success: false, detail, .. } if detail == "未找到\n文件"));
}
