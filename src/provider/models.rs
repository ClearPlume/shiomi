use crate::catalog::ModelInfo;
use crate::error::Error;
use serde::{Deserialize, de::DeserializeOwned};
use std::time::{Duration, Instant};
use ureq::{RequestBuilder, typestate::WithoutBody};

// All pages of one refresh share the same time budget.
pub(super) fn get<T: DeserializeOwned>(request: RequestBuilder<WithoutBody>, started: Instant) -> Result<T, Error> {
    let remaining = Duration::from_secs(15)
        .checked_sub(started.elapsed())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, "model list timed out"))?;
    let mut response = request.config().timeout_global(Some(remaining)).max_redirects(0).build().call()?;
    if !response.status().is_success() {
        return Err(Error::Protocol(format!("model list: {}", response.status())));
    }
    Ok(response.body_mut().read_json()?)
}

pub(super) fn validate(models: Vec<ModelInfo>) -> Result<Vec<ModelInfo>, Error> {
    if models.iter().any(|m| m.id.trim().is_empty()) {
        return Err(Error::Protocol("empty model ID".into()));
    }
    Ok(models)
}

// Shared wire format for OpenAI-compatible lists, including OpenRouter entries.
#[derive(Deserialize)]
pub(super) struct Entry {
    id: String,
    name: Option<String>,
    description: Option<String>,
    #[serde(default, with = "chrono::serde::ts_seconds_option")]
    created: Option<chrono::DateTime<chrono::Utc>>,
}

impl From<Entry> for ModelInfo {
    fn from(entry: Entry) -> Self {
        Self {
            id: entry.id,
            name: entry.name,
            description: entry.description,
            created_at: entry.created,
        }
    }
}

pub(super) fn bearer(url: &str, key: &str) -> Result<Vec<ModelInfo>, Error> {
    #[derive(Deserialize)]
    struct List {
        data: Vec<Entry>,
    }
    let request = ureq::get(url).header("Authorization", super::sensitive(&format!("Bearer {key}"))?);
    let list: List = get(request, Instant::now())?;
    validate(list.data.into_iter().map(Into::into).collect())
}

#[cfg(test)]
pub(super) fn replay(pages: &[&str], load: impl FnOnce(&str) -> Result<Vec<ModelInfo>, Error>) -> (Result<Vec<ModelInfo>, Error>, Vec<String>) {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/models", listener.local_addr().unwrap());
    std::thread::scope(|scope| {
        let worker = scope.spawn(move || {
            let mut requests = Vec::new();
            for body in pages {
                let start = Instant::now();
                let mut socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && start.elapsed() < Duration::from_secs(3) => {
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        Err(e) => panic!("expected model list request: {e}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let headers = BufReader::new(&socket)
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>();
                requests.push(headers.join("\n"));
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            requests
        });
        (load(&url), worker.join().unwrap())
    })
}

#[test]
fn bearer_list_preserves_ids_and_optional_metadata() {
    let (result, requests) = replay(
        &[r#"{"data":[{"id":"a","name":"Flash","effort":{}},{"id":"b","created":1767225600,"aliases":["c"]}]}"#],
        |url| bearer(url, "fake"),
    );
    assert!(requests[0].to_ascii_lowercase().contains("authorization: bearer fake"));
    let list = result.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name.as_deref(), Some("Flash"));
    assert_eq!(list[0].created_at, None);
    assert_eq!(list[1].id, "b");
    assert_eq!(list[1].created_at.unwrap().timestamp(), 1767225600);
    for bad in [r#"{"data":[{"id":" "}]}"#, r#"{"data":[]} garbage"#] {
        assert!(replay(&[bad], |url| bearer(url, "fake")).0.is_err());
    }
}
