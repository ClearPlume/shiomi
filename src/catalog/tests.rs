use super::*;
use crate::error::Error;

#[derive(Clone)]
struct Mock<V>(V, Option<Vec<ModelInfo>>);

impl<V: CatalogProvider> Provider for Mock<V> {
    const NAME: &'static str = V::NAME;
    const KEY_ENV: &'static str = V::KEY_ENV;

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
