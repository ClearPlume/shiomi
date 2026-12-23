use super::Shiomi;
use super::preset::ResolvedPreset;
use crate::catalog::{CatalogReport, Catalogs};
use crate::error::Error;
use crate::tool::RegisteredTool;
use std::path::PathBuf;
use std::sync::Arc;

pub enum Progress {
    Configured(PathBuf),
    SystemReady,
    Catalog(CatalogReport),
}

pub struct Preflight;

impl Preflight {
    pub fn run(home: PathBuf, tools: Vec<RegisteredTool>, report: impl Fn(Progress) + Sync) -> Result<Shiomi, Error> {
        let app = Shiomi::open(home, tools)?;
        let home = app.home().unwrap();
        report(Progress::Configured(home.to_owned()));
        crate::prompt::ensure_entry(home)?;
        report(Progress::SystemReady);
        let catalogs = Catalogs::load(&app, |result| report(Progress::Catalog(result)));
        Ok(Self::prepare_models(app, catalogs))
    }

    pub(super) fn prepare_models(mut app: Shiomi, catalogs: Catalogs) -> Shiomi {
        // Workers have joined and the instance has not been shared with sessions yet.
        let resources = Arc::get_mut(&mut app.0).unwrap();
        let settings = resources.settings.get_mut().unwrap();
        resources.presets = settings
            .presets
            .iter()
            .map(|(name, configured)| (name.clone(), ResolvedPreset::resolve(&catalogs, configured.clone())))
            .collect();
        resources.catalogs = Some(catalogs);
        app
    }
}

#[test]
fn presets_resolve_independently_after_the_catalogs_are_ready() {
    use crate::catalog::tests::engine_catalogs;
    use crate::request::Reasoning;
    use std::fs;

    let home = std::env::temp_dir().join(format!("shiomi-presets-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let path = home.join("settings.toml");
    let presets = r#"
[providers.deepseek]
api_key = "$EXAMPLE_DEEPSEEK_KEY"

[presets.good]
provider = "deepseek"
model = "models/new"
protocol = "chat_completions"
reasoning = "max"

[presets.ordinary]
provider = "google"
model = "models/new"

[presets.gone]
provider = "deepseek"
model = "DeepSeek Flash"

[presets.unsupported]
provider = "deepseek"
model = "models/new"
protocol = "responses"

[presets.invalid]
provider = "deepseek"
model = "models/new"
reasoning = "hidden-value"

[presets.unavailable]
provider = "anthropic"
model = "models/new"
"#;
    let load = |default: &str| {
        fs::write(&path, format!("{default}\n{presets}")).unwrap();
        let app = Shiomi::open(home.clone(), vec![]).unwrap();
        let mut catalogs = engine_catalogs();
        catalogs.anthropic = crate::catalog::Catalog::load(&home, crate::provider::anthropic::Anthropic::default());
        Preflight::prepare_models(app, catalogs)
    };
    let app = load("default_preset = 'good'");
    let preset = app.default_preset().ok().unwrap();
    let binding = preset.engine.binding();
    assert_eq!(binding.model, "models/new");
    assert_eq!(binding.protocol, "chat_completions");
    assert_eq!(preset.reasoning, Reasoning::Max);
    let ordinary = app.presets()["ordinary"].as_ref().ok().unwrap();
    assert_eq!(ordinary.engine.binding().protocol, "generate_content");
    assert_eq!(ordinary.reasoning, Reasoning::Default);

    let reason = |name: &str| app.presets()[name].as_ref().err().unwrap().as_str();
    assert!(reason("gone").contains("找不到模型 DeepSeek Flash"));
    assert!(reason("unsupported").contains("不支持协议"));
    assert_eq!(reason("invalid"), "预设字段 reasoning 无效");
    assert!(reason("unavailable").contains("模型目录不可用"));

    app.set_system_files(vec!["extra.md".into()]).unwrap();
    app.set_settings(
        "get_time",
        crate::app::ToolSettings {
            enabled: false,
            policy: crate::app::Policy::Allow,
        },
    )
    .unwrap();
    let saved: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let original: toml::Value = toml::from_str(&format!("default_preset = 'good'\n{presets}")).unwrap();
    for key in ["default_preset", "presets", "providers"] {
        assert_eq!(saved[key], original[key]);
    }

    for (default, expected) in [
        ("", "未配置默认预设"),
        ("default_preset = 'unknown'", "找不到默认预设 \"unknown\""),
        ("default_preset = 'gone'", "找不到模型 DeepSeek Flash"),
        ("default_preset = 'invalid'", "预设字段 reasoning 无效"),
    ] {
        let app = load(default);
        assert!(app.default_preset().err().unwrap().to_string().contains(expected));
        assert!(app.presets()["good"].is_ok());
    }
    fs::remove_dir_all(home).unwrap();
}
