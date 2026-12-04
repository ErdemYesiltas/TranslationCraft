//! Where the AI lives: the provider the user set up, its key in the system keychain, and the job
//! that asks it on a thread of its own while the editor stays live.

use craft::ai::{AiError, GenOpts, OpenAiCompat, Provider, ProviderInfo};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use translationcraft_core::ai::{AskError, Translated, translate};
use translationcraft_core::project::View;

pub const CLAUDE: &str = "Claude";
const CLAUDE_ENDPOINT: &str = "https://api.anthropic.com/v1";

/// Name, endpoint and the model to start with.
pub const PRESETS: [(&str, &str, &str); 7] = [
    (CLAUDE, CLAUDE_ENDPOINT, "claude-opus-5-5"),
    ("OpenAI", "https://api.openai.com/v1", ""),
    ("OpenRouter", "https://openrouter.ai/api/v1", ""),
    ("Ollama", "http://127.0.0.1:11434/v1", ""),
    ("LM Studio", "http://127.0.0.1:1234/v1", ""),
    ("llama.cpp", "http://127.0.0.1:8080/v1", ""),
    ("Other", "", ""),
];

/// The provider as the settings keep it. The key is never here: it lives in the keychain, by endpoint.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Setup {
    pub provider: String,
    pub endpoint: String,
    pub model: String,
}

impl Default for Setup {
    fn default() -> Self {
        let (provider, endpoint, model) = PRESETS[0];
        Self { provider: provider.into(), endpoint: endpoint.into(), model: model.into() }
    }
}

impl Setup {
    pub fn ready(&self) -> bool {
        !self.endpoint.trim().is_empty() && !self.model.trim().is_empty()
    }

    /// Where requests go, which is also the keychain slot of its key: Claude's is fixed.
    pub fn place(&self) -> &str {
        if self.provider == CLAUDE { CLAUDE_ENDPOINT } else { self.endpoint.trim() }
    }

    pub fn is_local(&self) -> bool {
        self.provider != CLAUDE && OpenAiCompat::new(self.endpoint.trim(), None, "").is_local()
    }

    /// The host texts are sent to.
    pub fn host(&self) -> String {
        let e = self.place();
        let rest = e.split_once("://").map_or(e, |(_, r)| r);
        rest.split(['/', '?', '#']).next().unwrap_or(rest).to_string()
    }
}

/// Claude through the Messages API.
pub struct Claude {
    pub token: String,
    pub model: String,
}

impl Claude {
    fn agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_send_body(Some(Duration::from_secs(60)))
            .timeout_recv_response(Some(Duration::from_secs(600)))
            .timeout_recv_body(Some(Duration::from_secs(600)))
            .build()
            .into()
    }

    fn failed(e: ureq::Error) -> AiError {
        match e {
            ureq::Error::StatusCode(401 | 403) => AiError::Rejected("authentication failed — check the API key".into()),
            ureq::Error::StatusCode(404) => AiError::Rejected("model not found — check its name".into()),
            ureq::Error::StatusCode(c) => AiError::Rejected(format!("HTTP {c}")),
            other => AiError::Http(other.to_string()),
        }
    }

    /// Models whose refusals the API can answer with another model instead of failing the batch.
    fn falls_back(&self) -> bool {
        ["claude-fable-5-2", "claude-fable-5-1", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5"].contains(&self.model.as_str())
    }
}

impl Provider for Claude {
    fn name(&self) -> String {
        format!("{} (Anthropic)", self.model)
    }

    fn complete(&mut self, prompt: &str, opts: &GenOpts) -> Result<String, AiError> {
        let mut body = serde_json::json!({
            "model": self.model,
            "max_tokens": opts.max_tokens.max(16_000),
            "messages": [{"role": "user", "content": prompt}],
        });
        let mut req = Self::agent()
            .post(format!("{CLAUDE_ENDPOINT}/messages"))
            .header("x-api-key", &self.token)
            .header("anthropic-version", "2026-10-21")
            .header("content-type", "application/json");
        if self.falls_back() {
            body["fallbacks"] = "default".into();
            req = req.header("anthropic-beta", "server-side-fallback-2026-07-01");
        }
        let mut resp = req.send_json(body).map_err(Self::failed)?;
        let v: serde_json::Value = resp.body_mut().read_json().map_err(|e| AiError::BadResponse(e.to_string()))?;
        match v.get("stop_reason").and_then(serde_json::Value::as_str) {
            Some("max_tokens") => return Err(AiError::BadResponse("the reply was cut off".into())),
            Some("refusal") => return Err(AiError::Rejected("the model declined the request".into())),
            _ => {}
        }
        let text: String = v
            .get("content")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter(|b| b.get("type").and_then(serde_json::Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(serde_json::Value::as_str))
            .collect();
        if text.is_empty() { Err(AiError::BadResponse("no text in the reply".into())) } else { Ok(text) }
    }

    fn test(&mut self) -> Result<ProviderInfo, AiError> {
        let mut resp = Self::agent()
            .get(format!("{CLAUDE_ENDPOINT}/models"))
            .header("x-api-key", &self.token)
            .header("anthropic-version", "2026-10-21")
            .call()
            .map_err(Self::failed)?;
        let v: serde_json::Value = resp.body_mut().read_json().map_err(|e| AiError::BadResponse(e.to_string()))?;
        let models = v
            .get("data")
            .and_then(serde_json::Value::as_array)
            .map(|a| a.iter().filter_map(|m| m.get("id").and_then(serde_json::Value::as_str).map(str::to_owned)).collect())
            .unwrap_or_default();
        Ok(ProviderInfo { label: "reachable: api.anthropic.com".into(), models })
    }

    fn is_local(&self) -> bool {
        false
    }
}

/// API keys by endpoint.
pub trait Keys: Send + Sync {
    fn get(&self, endpoint: &str) -> Result<Option<String>, String>;
    fn put(&self, endpoint: &str, key: &str) -> Result<(), String>;
}

/// The system keychain: the macOS Keychain, Windows Credential Manager, the Secret Service.
pub struct Keychain;

const SERVICE: &str = "translationcraft.ai";

impl Keychain {
    fn entry(endpoint: &str) -> Result<keyring_core::Entry, String> {
        if let Err(e) = keyring::Entry::store_status() {
            return Err(e.to_string());
        }
        #[cfg(target_os = "windows")]
        {
            let local = std::collections::HashMap::from([("persistence", "Local")]);
            keyring_core::Entry::new_with_modifiers(SERVICE, endpoint.trim(), &local).map_err(|e| e.to_string())
        }
        #[cfg(not(target_os = "windows"))]
        keyring_core::Entry::new(SERVICE, endpoint.trim()).map_err(|e| e.to_string())
    }
}

impl Keys for Keychain {
    fn get(&self, endpoint: &str) -> Result<Option<String>, String> {
        match Self::entry(endpoint)?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn put(&self, endpoint: &str, key: &str) -> Result<(), String> {
        let entry = Self::entry(endpoint)?;
        if key.is_empty() {
            return match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(e.to_string()),
            };
        }
        entry.set_password(key).map_err(|e| e.to_string())
    }
}

/// Makes the provider a setup and its key name.
pub type Connect = Arc<dyn Fn(&Setup, Option<String>) -> Box<dyn Provider> + Send + Sync>;

pub fn connect() -> Connect {
    Arc::new(|setup: &Setup, key: Option<String>| -> Box<dyn Provider> {
        if setup.provider == CLAUDE {
            Box::new(Claude { token: key.unwrap_or_default(), model: setup.model.trim().into() })
        } else {
            Box::new(OpenAiCompat::new(setup.endpoint.trim(), key, setup.model.trim()))
        }
    })
}

/// What a running job reports.
pub enum Event {
    Progress(usize, usize),
    Done(Translated),
    Tested(Result<Vec<String>, String>),
}

/// A provider asked on its own thread.
pub struct Job {
    pub lng: String,
    /// Each id's text when the job began: a suggestion lands only where nothing changed since.
    pub before: Vec<(String, Option<String>)>,
    pub done: usize,
    pub total: usize,
    rx: Receiver<Event>,
    cancel: Arc<AtomicBool>,
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

fn reply_of(e: AiError) -> AskError {
    match e {
        AiError::BadResponse(_) => AskError::Split,
        other => AskError::Stop(other.to_string()),
    }
}

const ASK: GenOpts = GenOpts { max_tokens: 8192, temperature: 0.0 };

fn spawn(work: impl FnOnce(&dyn Fn(Event), &AtomicBool) + Send + 'static, wake: Wake) -> (Receiver<Event>, Arc<AtomicBool>) {
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = Arc::clone(&cancel);
    std::thread::spawn(move || {
        let send = |e: Event| {
            let _ = tx.send(e);
            wake();
        };
        work(&send, &stop);
    });
    (rx, cancel)
}

impl Job {
    pub fn translate(view: View, lng: String, ids: Vec<String>, setup: Setup, keys: Arc<dyn Keys>, connect: Connect, wake: Wake) -> Self {
        let before = ids.iter().map(|id| (id.clone(), view.text(&lng, id).map(str::to_owned))).collect();
        let total = ids.len();
        let l = lng.clone();
        let (rx, cancel) = spawn(
            move |send, cancel| {
                let key = keys.get(setup.place()).ok().flatten();
                let mut provider = connect(&setup, key);
                let out = translate(
                    &view,
                    &l,
                    &ids,
                    &mut |prompt| provider.complete(prompt, &ASK).map_err(reply_of),
                    &|| cancel.load(Ordering::Relaxed),
                    &mut |done, total| send(Event::Progress(done, total)),
                );
                send(Event::Done(out));
            },
            wake,
        );
        Self { lng, before, done: 0, total, rx, cancel }
    }

    pub fn test(setup: Setup, key: Option<String>, connect: Connect, wake: Wake) -> Self {
        let (rx, cancel) = spawn(
            move |send, _| {
                let result = connect(&setup, key).test().map(|info| info.models).map_err(|e| e.to_string());
                send(Event::Tested(result));
            },
            wake,
        );
        Self { lng: String::new(), before: Vec::new(), done: 0, total: 0, rx, cancel }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// The events since the last look.
    pub fn events(&mut self) -> Vec<Event> {
        let events: Vec<Event> = self.rx.try_iter().collect();
        for e in &events {
            if let Event::Progress(done, total) = e {
                (self.done, self.total) = (*done, *total);
            }
        }
        events
    }
}

/// One suggestion under review.
pub struct Pick {
    pub id: String,
    pub text: String,
    pub take: bool,
    pub before: Option<String>,
}

/// A job's suggestions, waiting for the user.
pub struct Review {
    pub lng: String,
    pub picks: Vec<Pick>,
    pub failed: usize,
    pub stopped: Option<String>,
}

impl Review {
    /// A text changed while the job ran comes unticked: applying it would replace the user's own.
    pub fn of(job: &Job, out: Translated, view: Option<&View>) -> Self {
        let before = |id: &str| job.before.iter().find(|(i, _)| i == id).and_then(|(_, t)| t.clone());
        let picks = out
            .suggestions
            .into_iter()
            .map(|s| {
                let before = before(&s.id);
                let same = view.is_none_or(|v| v.text(&job.lng, &s.id).map(str::to_owned) == before);
                Pick { take: s.problems.is_empty() && same, before, id: s.id, text: s.text }
            })
            .collect();
        Self { lng: job.lng.clone(), picks, failed: out.failed.len(), stopped: out.stopped }
    }
}

/// The settings form, open in the inspector's place.
pub struct Form {
    pub setup: Setup,
    /// A key typed to replace the saved one; empty keeps it.
    pub key: String,
    pub has_key: bool,
    pub models: Vec<String>,
    pub tested: Option<Result<usize, String>>,
    pub error: Option<String>,
}

/// Everything the editor knows about AI translation.
pub struct Ai {
    pub setup: Setup,
    pub form: Option<Form>,
    pub job: Option<Job>,
    pub testing: Option<Job>,
    pub review: Option<Review>,
    pub keys: Arc<dyn Keys>,
    pub connect: Connect,
    pub wake: Wake,
}

impl Default for Ai {
    fn default() -> Self {
        Self {
            setup: Setup::default(),
            form: None,
            job: None,
            testing: None,
            review: None,
            keys: Arc::new(Keychain),
            connect: connect(),
            wake: Arc::new(|| {}),
        }
    }
}

impl Ai {
    pub fn open_form(&mut self) {
        let has_key = self.keys.get(self.setup.place()).ok().flatten().is_some();
        self.form = Some(Form { setup: self.setup.clone(), key: String::new(), has_key, models: Vec::new(), tested: None, error: None });
    }

    pub fn test(&mut self) {
        let Some(f) = &mut self.form else { return };
        let key = if f.key.is_empty() { self.keys.get(f.setup.place()).ok().flatten() } else { Some(f.key.clone()) };
        f.tested = None;
        self.testing = Some(Job::test(f.setup.clone(), key, Arc::clone(&self.connect), Arc::clone(&self.wake)));
    }

    pub fn save(&mut self) {
        let Some(f) = &mut self.form else { return };
        if !f.key.is_empty()
            && let Err(e) = self.keys.put(f.setup.place(), &f.key)
        {
            f.error = Some(e);
            return;
        }
        self.setup = f.setup.clone();
        self.form = None;
    }

    pub fn start(&mut self, view: &View, lng: &str, ids: Vec<String>) {
        if ids.is_empty() || self.job.is_some() || !self.setup.ready() {
            return;
        }
        self.review = None;
        self.job = Some(Job::translate(
            view.clone(),
            lng.into(),
            ids,
            self.setup.clone(),
            Arc::clone(&self.keys),
            Arc::clone(&self.connect),
            Arc::clone(&self.wake),
        ));
    }

    pub fn poll(&mut self, view: Option<&View>) {
        if let Some(job) = &mut self.job {
            let mut done = false;
            for e in job.events() {
                if let Event::Done(out) = e {
                    self.review = Some(Review::of(job, out, view));
                    done = true;
                }
            }
            if done {
                self.job = None;
            }
        }
        if let Some(t) = &mut self.testing {
            for e in t.events() {
                if let Event::Tested(r) = e {
                    if let Some(f) = &mut self.form {
                        f.tested = Some(r.as_ref().map(Vec::len).map_err(Clone::clone));
                        f.models = r.unwrap_or_default();
                    }
                    self.testing = None;
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
pub mod testing {
    use super::{Connect, Keys, Setup};
    use craft::ai::{AiError, GenOpts, Provider, ProviderInfo};
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    pub struct Memory(pub Mutex<BTreeMap<String, String>>);

    impl Keys for Memory {
        fn get(&self, endpoint: &str) -> Result<Option<String>, String> {
            Ok(self.0.lock().map_err(|e| e.to_string())?.get(endpoint).cloned())
        }

        fn put(&self, endpoint: &str, key: &str) -> Result<(), String> {
            self.0.lock().map_err(|e| e.to_string())?.insert(endpoint.into(), key.into());
            Ok(())
        }
    }

    /// Answers every item with its text and a tag, the way a model replies; refuses without the key.
    pub struct Echo {
        key: Option<String>,
    }

    impl Provider for Echo {
        fn name(&self) -> String {
            "echo".into()
        }

        fn complete(&mut self, prompt: &str, _: &GenOpts) -> Result<String, AiError> {
            if self.key.as_deref() != Some("sk-test") {
                return Err(AiError::Rejected("authentication failed".into()));
            }
            let list = &prompt[prompt.rfind("Items:\n").unwrap_or(0) + 7..];
            let items: Vec<serde_json::Value> = serde_json::from_str(list).map_err(|e| AiError::BadResponse(e.to_string()))?;
            let reply: serde_json::Map<String, serde_json::Value> = items
                .iter()
                .map(|it| (it["n"].as_str().unwrap_or_default().to_string(), format!("{} [tr]", it["text"].as_str().unwrap_or_default()).into()))
                .collect();
            Ok(serde_json::Value::Object(reply).to_string())
        }

        fn test(&mut self) -> Result<ProviderInfo, AiError> {
            Ok(ProviderInfo { label: "echo".into(), models: vec!["echo-1".into()] })
        }

        fn is_local(&self) -> bool {
            true
        }
    }

    pub fn echo() -> Connect {
        Arc::new(|_: &Setup, key: Option<String>| -> Box<dyn Provider> { Box::new(Echo { key }) })
    }
}
