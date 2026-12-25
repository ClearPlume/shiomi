use super::Shiomi;
use crate::catalog::{CatalogReport, Catalogs};
use crate::error::Error;
use crate::program::launch::Environment;
use crate::tool::RegisteredTool;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub enum Progress {
    Configured { environment: Environment, created_template: bool },
    SystemReady,
    Catalog(CatalogReport),
}

pub struct Preflight;

const SETTINGS_TEMPLATE: &str = r#"# Shiomi settings. Uncomment and adapt the examples you want to use.
# Credentials may refer to an environment variable with "$NAME".
# Keep default_preset above the first table header.
# default_preset = "deepseek-flash"

# [providers.deepseek]
# api_key = "$DEEPSEEK_API_KEY"

# [presets.deepseek-flash]
# provider = "deepseek"
# model = "deepseek-flash"
"#;

fn ensure_settings(home: &Path) -> Result<bool, Error> {
    fs::create_dir_all(home)?;
    let path = home.join("settings.toml");
    let result = match fs::File::create_new(&path) {
        Ok(mut file) => file.write_all(SETTINGS_TEMPLATE.as_bytes()).map(|()| true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    };
    result.map_err(|e| Error::Session(format!("{}: {e}", path.display())))
}

impl Preflight {
    pub fn run(
        home: PathBuf,
        cwd: Option<&Path>,
        tools: Vec<RegisteredTool>,
        report: impl Fn(Progress) + Sync,
    ) -> Result<(Shiomi, Environment), Error> {
        let created_template = ensure_settings(&home)?;
        let app = Shiomi::open(home, tools)?;
        let mut environment = app.environment()?;
        if let Some(cwd) = cwd {
            environment.set_cwd(cwd)?;
        }
        report(Progress::Configured {
            environment: environment.clone(),
            created_template,
        });
        crate::prompt::ensure_entry(&environment.home)?;
        report(Progress::SystemReady);
        let catalogs = Catalogs::load(&app, |result| report(Progress::Catalog(result)));
        Ok((Self::prepare_models(app, catalogs), environment))
    }

    pub(super) fn prepare_models(mut app: Shiomi, catalogs: Catalogs) -> Shiomi {
        // Workers have joined and the instance has not been shared with sessions yet.
        let resources = Arc::get_mut(&mut app.0).unwrap();
        let settings = resources.settings.get_mut().unwrap();
        *resources.presets.get_mut().unwrap() = settings.resolve_presets(&catalogs);
        *resources.catalogs.get_mut().unwrap() = Some(catalogs);
        app
    }
}

#[test]
fn settings_template_uses_defaults_and_never_replaces_existing_settings() {
    let parent = std::env::temp_dir().join(format!("shiomi-settings-template-{}", std::process::id()));
    let home = parent.join("instance");
    let path = home.join("settings.toml");
    assert!(ensure_settings(&home).unwrap());
    let template = fs::read_to_string(&path).unwrap();
    assert!(template.lines().all(|line| line.is_empty() || line.starts_with('#')));
    assert!(template.contains("# api_key") && template.contains("# default_preset"));
    let settings: toml::Table = toml::from_str(&template).unwrap();
    assert!(settings.is_empty());
    assert!(!ensure_settings(&home).unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), template);
    for existing in [b"".as_slice(), b"[system]\r\nfiles = ['style.md'] # custom\r\n"] {
        fs::write(&path, existing).unwrap();
        assert!(!ensure_settings(&home).unwrap());
        assert_eq!(fs::read(&path).unwrap(), existing);
    }
    fs::remove_dir_all(parent).unwrap();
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
    let resolved = app.presets();
    let ordinary = resolved["ordinary"].as_ref().ok().unwrap();
    assert_eq!(ordinary.engine.binding().protocol, "generate_content");
    assert_eq!(ordinary.reasoning, Reasoning::Default);

    let reason = |name: &str| resolved[name].as_ref().err().unwrap().as_str();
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

#[test]
fn reload_presets_keeps_other_settings_and_rejects_invalid_file_atomically() {
    use crate::catalog::tests::engine_catalogs_with_deepseek;
    use crate::provider::deepseek::DS;
    use std::fs;
    let home = std::env::temp_dir().join(format!("shiomi-reload-{}", std::process::id()));
    fs::create_dir_all(&home).unwrap();
    let path = home.join("settings.toml");
    fs::write(
        &path,
        "default_preset='missing-key'\n[presets.missing-key]\nprovider='deepseek'\nmodel='models/new'\n[presets.old]\nprovider='xiaomi'\nmodel='models/new'\n",
    )
    .unwrap();
    let app = Preflight::prepare_models(Shiomi::open(home.clone(), vec![]).unwrap(), engine_catalogs_with_deepseek(DS::default()));
    let deepseek = crate::provider::ProviderId::DeepSeek;
    let google = crate::provider::ProviderId::Google;
    let original = app.catalog_view(deepseek).unwrap();
    let other = app.catalog_view(google).unwrap();
    assert!(app.default_preset().err().unwrap().to_string().contains("[providers.deepseek]"));
    let refreshed = app.refresh_catalog(deepseek).unwrap();
    assert!(refreshed.error.is_some());
    assert_eq!(refreshed.updated_at, original.updated_at);
    assert_eq!(refreshed.models, original.models);
    assert_eq!(app.catalog_view(google).unwrap().error, other.error);
    assert!(
        app.resolve_model(deepseek, "models/new")
            .err()
            .unwrap()
            .to_string()
            .contains("api_key 未配置")
    );
    assert!(app.resolve_preset("old").is_ok());
    fs::write(
        &path,
        "[tools.test]\nenabled=false\n[presets.new]\nprovider='google'\nmodel='models/new'\n[presets.bad]\nprovider='google'\nmodel='missing'\n",
    )
    .unwrap();
    app.reload_presets().unwrap();
    assert!(app.resolve_preset("new").is_ok());
    assert!(app.resolve_preset("old").is_err());
    assert!(app.presets()["bad"].is_err());
    assert!(app.settings("test").enabled);
    fs::write(&path, "[presets\nsecret='value'").unwrap();
    assert!(app.reload_presets().is_err());
    assert!(app.resolve_preset("new").is_ok());
    fs::remove_dir_all(home).unwrap();
}
