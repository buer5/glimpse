//! A second connection for when the main one is limited, overloaded or not there: one of the saved setups
//! (`storage::profiles`), picked by the user. It answers after the main one was tried again, and as long as nothing of an
//! answer was heard yet; for a while after that it is asked first.

use crate::storage::config::{AppConfig, ProviderKind};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// How long the main connection is left alone after it failed.
const REST: Duration = Duration::from_secs(120);

#[derive(Clone)]
struct Route {
    main_url: String,
    /// The light and the voice model of the main connection; any other model counts as the deep one.
    main_light: String,
    main_voice: String,
    name: String,
    provider: ProviderKind,
    base_url: String,
    light: String,
    deep: String,
    voice: String,
    key_encrypted: Option<String>,
}

/// What to ask instead.
#[derive(Debug, Clone, PartialEq)]
pub struct Spare {
    pub name: String,
    pub provider: ProviderKind,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

static APP: OnceLock<AppHandle> = OnceLock::new();
static ROUTE: Mutex<Option<Route>> = Mutex::new(None);
static RESTING_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// The app that shows when the backup takes over.
pub fn attach(app: AppHandle) {
    let _ = APP.set(app);
}

/// Takes over what the settings say, at the start and whenever they are saved.
pub fn follow(cfg: &AppConfig) {
    let route = route(cfg);
    let mut current = ROUTE.lock().unwrap();
    if current.as_ref().map(|r| (&r.main_url, &r.base_url)) != route.as_ref().map(|r| (&r.main_url, &r.base_url)) {
        *RESTING_UNTIL.lock().unwrap() = None;
    }
    *current = route;
}

fn route(cfg: &AppConfig) -> Option<Route> {
    let spare = cfg.profiles.iter().find(|p| p.id == cfg.backup_profile && !p.matches(cfg))?;
    Some(Route {
        main_url: cfg.base_url.clone(),
        main_light: cfg.light_model.clone(),
        main_voice: cfg.voice_model.clone(),
        name: spare.name.clone(),
        provider: spare.provider,
        base_url: spare.base_url.clone(),
        light: spare.light_model.clone(),
        deep: spare.deep_model.clone(),
        voice: spare.voice_model.clone(),
        key_encrypted: spare.api_key_encrypted.clone(),
    })
}

/// The backup for a request to `base_url`. `None` for any address but the main one: a model on this computer, say.
pub fn instead_of(base_url: &str, model: &str) -> Option<Spare> {
    ROUTE.lock().unwrap().as_ref()?.spare(base_url, model)
}

impl Route {
    fn spare(&self, base_url: &str, model: &str) -> Option<Spare> {
        if base_url != self.main_url {
            return None;
        }
        let light = if self.light.is_empty() { &self.deep } else { &self.light };
        let deep = if self.deep.is_empty() { &self.light } else { &self.deep };
        let model = match model {
            m if m == self.main_light => light,
            m if m == self.main_voice => if self.voice.is_empty() { light } else { &self.voice },
            _ => deep,
        };
        let api_key = self
            .key_encrypted
            .as_deref()
            .filter(|k| !k.is_empty())
            .and_then(|k| crate::win::crypto::decrypt_secret(k).ok())
            .unwrap_or_default();
        Some(Spare { name: self.name.clone(), provider: self.provider, base_url: self.base_url.clone(), api_key, model: model.clone() })
    }
}

pub fn main_rests() -> bool {
    RESTING_UNTIL.lock().unwrap().is_some_and(|until| Instant::now() < until)
}

/// The main connection failed and `spare` is asked: said once for each time it is left alone.
pub fn took_over(spare: &Spare, why: &str) {
    let first = !main_rests();
    *RESTING_UNTIL.lock().unwrap() = Some(Instant::now() + REST);
    if !first {
        return;
    }
    crate::storage::logs::append("app", &format!("主接口用不了，换到备用「{}」：{why}", spare.name));
    if let Some(app) = APP.get() {
        crate::state::show_hook_phrase(app, format!("主接口用不了，先用备用「{}」", spare.name), 8);
    }
}

/// An error that says nothing about the request itself: too many requests, no credit left, or the server is in trouble.
pub fn is_passing(status: u16) -> bool {
    matches!(status, 402 | 408 | 429 | 500..=599)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::profiles;

    #[test]
    fn the_backup_answers_with_the_model_of_the_same_kind_and_only_for_the_main_connection() {
        let mut cfg = AppConfig { base_url: "https://b.example/v1".into(), light_model: "b-light".into(), deep_model: "b-deep".into(), voice_model: String::new(), ..Default::default() };
        let id = profiles::save_current(&mut cfg, "备用").unwrap();
        cfg.backup_profile = id;
        // The setup in use is no backup for itself.
        assert!(route(&cfg).is_none());

        cfg.base_url = "https://a.example/v1".into();
        (cfg.light_model, cfg.deep_model, cfg.voice_model) = ("a-light".into(), "a-deep".into(), "a-voice".into());
        let r = route(&cfg).unwrap();
        let model = |m: &str| r.spare("https://a.example/v1", m).unwrap().model;
        assert_eq!([model("a-light"), model("a-deep"), model("a-voice"), model("else")], ["b-light", "b-deep", "b-light", "b-deep"]);
        assert_eq!(r.spare("http://127.0.0.1:11434/v1", "a-light"), None);

        profiles::delete(&mut cfg, &r.name);
        cfg.backup_profile = String::new();
        assert!(route(&cfg).is_none());
    }

    /// Answers every request the same way and counts them.
    async fn server(status: &'static str, body: &'static str) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut request = vec![0u8; 64 * 1024];
                let _ = socket.read(&mut request).await;
                let answer = format!("HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = socket.write_all(answer.as_bytes()).await;
            }
        });
        (url, asked)
    }

    #[tokio::test]
    async fn the_backup_takes_over_while_the_main_connection_is_out() {
        let (main_url, main_asked) = server("503 Service Unavailable", "busy").await;
        let (base_url, _) = server("200 OK", "data: {\"choices\":[{\"delta\":{\"content\":\"在\"}}]}\n\ndata: [DONE]\n\n").await;
        let asked = || main_asked.load(std::sync::atomic::Ordering::SeqCst);
        *ROUTE.lock().unwrap() = Some(Route {
            main_url: main_url.clone(),
            main_light: "a-light".into(),
            main_voice: String::new(),
            name: "备用".into(),
            provider: ProviderKind::OpenAiCompatible,
            base_url,
            light: "b-light".into(),
            deep: "b-deep".into(),
            voice: String::new(),
            key_encrypted: None,
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let ask = || async {
            let mut heard = String::new();
            let (text, usage) = crate::llm::provider::stream_completion(&client, ProviderKind::OpenAiCompatible, &main_url, "", "a-light", "", &[], |d| heard.push_str(d)).await.unwrap();
            assert_eq!(text, heard);
            (text, usage.model)
        };
        assert_eq!(ask().await, ("在".to_string(), "b-light".to_string()));
        assert_eq!(asked(), 2, "asked again once before it is given up");
        assert_eq!(ask().await.1, "b-light");
        assert_eq!(asked(), 2, "left alone for a while");
        *ROUTE.lock().unwrap() = None;
        *RESTING_UNTIL.lock().unwrap() = None;
    }

    #[test]
    fn a_wrong_key_or_request_stays_an_error() {
        assert!([402, 429, 500, 503, 529].into_iter().all(is_passing));
        assert!(![200, 400, 401, 403, 404, 422].into_iter().any(is_passing));
    }
}
