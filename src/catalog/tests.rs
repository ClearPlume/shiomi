use super::*;
use crate::error::Error;

#[derive(Clone)]
struct Mock<V>(V, Option<Vec<ModelInfo>>);

impl<V: CatalogProvider> Provider for Mock<V> {
    const NAME: &'static str = V::NAME;

    fn key(&self) -> Result<&str, Error> {
        unreachable!()
    }
    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        self.1
            .clone()
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "model list timed out").into())
    }
}

impl<V: CatalogProvider> CatalogProvider for Mock<V> {
    const ID: ProviderId = V::ID;
}

fn entry(id: &str, time: Option<i64>) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        name: Some(format!("Display {id}")),
        description: Some("description".into()),
        created_at: time.map(|t| DateTime::from_timestamp(t, 0).unwrap()),
    }
}

fn with_home(test: impl FnOnce(&Path)) {
    let home = std::env::temp_dir().join(format!("shiomi-catalog-{}-{:?}", std::process::id(), std::thread::current().id()));
    fs::create_dir(&home).unwrap();
    test(&home);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn cache_names_match_configuration_keys() {
    for id in [DS::ID, Google::ID, Anthropic::ID, OpenAI::ID, OpenRouter::ID, xAI::ID, Xiaomi::ID] {
        assert_eq!(serde_json::to_value(id).unwrap(), id.key());
    }
    assert_eq!(DS::ID.key(), "deepseek");
}

#[test]
fn sorted_snapshot_round_trips_and_exact_ids_resolve_per_provider() {
    with_home(|home| {
        let models = vec![
            entry("shared", None),
            entry("old", Some(1)),
            entry("models/new", Some(2)),
            entry("last", None),
        ];
        let first = Catalog::load(home, Mock(Google::default(), Some(models)));
        assert_eq!(first.error(), None);
        let ids: Vec<_> = first.models().iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["models/new", "old", "shared", "last"]);
        let cached = Catalog::load(home, Mock(Google::default(), None));
        assert_eq!(cached.models(), first.models());
        assert_eq!(cached.updated_at(), first.updated_at());
        assert!(cached.resolve("new").is_none());
        assert_eq!(cached.resolve("models/new").unwrap().id(), "models/new");
        let other = Catalog::load(home, Mock(DS::default(), Some(vec![entry("shared", Some(3))])));
        let _: &Mock<DS> = other.resolve("shared").unwrap().provider();
        let _: &Mock<Google> = cached.resolve("shared").unwrap().provider();
        assert!(other.resolve("models/new").is_none());
        assert_ne!(other.models()[0], cached.models()[2]);
    });
}

#[test]
fn timeout_preserves_one_file_while_another_provider_updates() {
    with_home(|home| {
        let load = || {
            std::thread::scope(|scope| {
                let ds = scope.spawn(|| Catalog::load(home, Mock(DS::default(), None)));
                let google = scope.spawn(|| Catalog::load(home, Mock(Google::default(), Some(vec![entry("new", None)]))));
                (ds.join().unwrap(), google.join().unwrap())
            })
        };
        let (missing, available) = load();
        assert!(missing.updated_at().is_none());
        assert!(missing.error().unwrap().contains("timed out"));
        assert!(available.resolve("new").is_some());

        let old = Catalog::load(home, Mock(DS::default(), Some(vec![entry("old", None)])));
        Catalog::load(home, Mock(Google::default(), Some(vec![entry("gone", None)])));
        let path = home.join("cache/models/deepseek.json");
        let bytes = fs::read(&path).unwrap();
        let (fallback, updated) = load();
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert_eq!(fallback.updated_at(), old.updated_at());
        assert!(fallback.error().unwrap().contains("timed out"));
        assert!(fallback.resolve("old").is_some());
        assert_eq!(updated.error(), None);
        let disk = Catalog::load(home, Mock(Google::default(), None));
        assert!(disk.resolve("new").is_some());
        assert!(disk.resolve("gone").is_none());
    });
}

#[test]
fn broken_or_misplaced_cache_is_unavailable_until_refresh_succeeds() {
    with_home(|home| {
        let google = Catalog::load(home, Mock(Google::default(), Some(vec![entry("foreign", None)])));
        let path = home.join("cache/models/deepseek.json");
        for bytes in [b"{".to_vec(), fs::read(google.path).unwrap()] {
            fs::write(&path, &bytes).unwrap();
            let mut catalog = Catalog::load(home, Mock(DS::default(), None));
            assert!(catalog.updated_at().is_none());
            assert!(catalog.error().unwrap().contains("deepseek.json"));
            assert_eq!(fs::read(&path).unwrap(), bytes);
            catalog.provider.1 = Some(vec![]);
            catalog.refresh();
            assert_eq!(catalog.error(), None);
            assert!(catalog.updated_at().is_some());
            assert!(catalog.models().is_empty());
        }
    });
}

#[test]
fn failed_save_keeps_last_success_and_retry_clears_error() {
    with_home(|home| {
        let mut catalog = Catalog::load(home, Mock(DS::default(), Some(vec![entry("old", None)])));
        let time = catalog.updated_at().unwrap();
        let bytes = fs::read(&catalog.path).unwrap();
        let temp = catalog.path.with_added_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temp, "busy").unwrap();
        catalog.provider.1 = Some(vec![entry("new", None)]);
        catalog.refresh();
        assert!(catalog.error().unwrap().contains("writing"));
        assert_eq!(catalog.updated_at(), Some(time));
        assert!(catalog.resolve("old").is_some());
        assert_eq!(fs::read(&catalog.path).unwrap(), bytes);
        fs::remove_file(temp).unwrap();
        catalog.refresh();
        assert_eq!(catalog.error(), None);
        assert!(catalog.resolve("old").is_none());
        assert!(catalog.resolve("new").is_some());
    });
}

pub(crate) fn engine_catalogs() -> Catalogs {
    engine_catalogs_with_deepseek(DS(crate::provider::Credentials::resolve(Some("test-key"))))
}

pub(crate) fn engine_catalogs_with_deepseek(deepseek: DS) -> Catalogs {
    fn catalog<V: CatalogProvider>(provider: V) -> Catalog<V> {
        Catalog {
            provider,
            path: PathBuf::new(),
            snapshot: Some(Snapshot {
                provider: V::ID,
                updated_at: Utc::now(),
                models: vec![entry("models/new", None)],
            }),
            error: None,
        }
    }
    let key = crate::provider::Credentials::resolve(Some("test-key"));
    Catalogs {
        deepseek: catalog(deepseek),
        google: catalog(Google(key.clone())),
        anthropic: catalog(Anthropic(key.clone())),
        openai: catalog(OpenAI(key.clone())),
        openrouter: catalog(OpenRouter(key.clone())),
        xai: catalog(xAI(key.clone())),
        xiaomi: catalog(Xiaomi(key)),
    }
}

#[test]
fn public_catalog_models_remain_visible_without_credentials_but_cannot_be_selected() {
    let mut catalogs = engine_catalogs();
    catalogs.openrouter.provider = OpenRouter::default();
    assert_eq!(catalogs.view(OpenRouter::ID).models[0].id, "models/new");
    let error = crate::engine::Engine::resolve(&catalogs, OpenRouter::ID, "models/new", None)
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("OpenRouter 无法发送请求 · api_key 未配置"));
    assert!(error.contains("[providers.openrouter]"));
}

#[test]
fn engine_resolves_defaults_and_explicit_protocols_and_projects_reasoning() {
    use crate::engine::Engine;
    use crate::protocol::{Protocol, ProtocolId::*, Serves};
    use crate::request::Reasoning;
    use serde_json::{Value, json};

    fn check<P: Protocol, V: Serves<P>>(_: P, model: Model<V>, none: Value) {
        let request = |level| json!(P::request(model.id(), V::reasoning(&model, level), "", &[], []));
        let mut default = request(Reasoning::Default);
        if P::NAME == "generate_content" {
            assert_eq!(default["generationConfig"], json!({"thinkingConfig":{"includeThoughts":true}}));
            assert_eq!(request(Reasoning::None)["generationConfig"], none);
            assert!(model.provider().url(model.id()).ends_with("/models/new:streamGenerateContent?alt=sse"));
        } else {
            assert_eq!(default["model"], "models/new");
            for key in ["thinking", "reasoning", "reasoning_effort", "output_config"] {
                assert!(default.get(key).is_none(), "{} {key}", V::NAME);
            }
            default.as_object_mut().unwrap().extend(none.as_object().unwrap().clone());
            assert_eq!(request(Reasoning::None), default);
        }
    }

    let catalogs = engine_catalogs();
    for (provider, name, protocol, is_default) in [
        (DS::ID, DS::NAME, Messages, true),
        (DS::ID, DS::NAME, ChatCompletions, false),
        (Anthropic::ID, Anthropic::NAME, Messages, true),
        (Google::ID, Google::NAME, GenerateContent, true),
        (OpenAI::ID, OpenAI::NAME, ChatCompletions, true),
        (OpenRouter::ID, OpenRouter::NAME, ChatCompletions, true),
        (xAI::ID, xAI::NAME, ChatCompletions, true),
        (Xiaomi::ID, Xiaomi::NAME, Messages, true),
        (Xiaomi::ID, Xiaomi::NAME, ChatCompletions, false),
    ] {
        let resolve = |protocol| Engine::resolve(&catalogs, provider, "models/new", protocol).unwrap();
        let engine = resolve(Some(protocol));
        let binding = engine.binding();
        assert_eq!(binding.provider, name);
        assert_eq!(binding.protocol, json!(protocol));
        assert_eq!(binding.model, "models/new");
        if is_default {
            assert_eq!(resolve(None).binding().protocol, binding.protocol);
        }
        let disabled = json!({"thinking":{"type":"disabled"}});
        let off = json!({"reasoning":{"effort":"none"}});
        match engine {
            Engine::DeepSeekMessages(p, m) => check(p, m, disabled),
            Engine::DeepSeekChat(p, m) => check(p, m, disabled),
            Engine::AnthropicMessages(p, m) => check(p, m, disabled),
            Engine::GoogleGenerate(p, m) => check(p, m, json!({"thinkingConfig":{"includeThoughts":true,"thinkingLevel":"MINIMAL"}})),
            Engine::OpenAIChat(p, m) => check(p, m, json!({"reasoning_effort":"none"})),
            Engine::OpenRouterChat(p, m) => check(p, m, off),
            Engine::XAIChat(p, m) => check(p, m, json!({"reasoning":{"effort":"low"}})),
            Engine::XiaomiMessages(p, m) => check(p, m, disabled),
            Engine::XiaomiChat(p, m) => check(p, m, off),
        }
    }
}

#[test]
fn engine_rejects_missing_models_catalogs_and_unsupported_protocols() {
    use crate::engine::Engine;
    use crate::protocol::ProtocolId::*;
    let mut catalogs = engine_catalogs();
    for (provider, protocol) in [
        (DS::ID, Responses),
        (Google::ID, Interactions),
        (Anthropic::ID, ChatCompletions),
        (Xiaomi::ID, GenerateContent),
        (OpenAI::ID, Messages),
    ] {
        let error = Engine::resolve(&catalogs, provider, "models/new", Some(protocol)).err().unwrap();
        assert!(error.to_string().contains("不支持协议"));
    }
    assert!(Engine::resolve(&catalogs, Google::ID, "new", None).is_err());
    catalogs.deepseek.snapshot = None;
    catalogs.deepseek.error = Some("offline".into());
    let error = Engine::resolve(&catalogs, DS::ID, "models/new", None).err().unwrap();
    assert!(error.to_string().contains("offline"));
}
