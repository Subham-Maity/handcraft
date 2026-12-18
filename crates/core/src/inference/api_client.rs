//! Third-party API inference connector and switchable local/API engine.
//!
//! When connected to an API provider, [`SwitchableEngine::connect_api`] unloads
//! the local `llama.cpp` worker so the ~700 MB GGUF model is freed from RAM.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use serde_json::{Value, json};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use crate::BoxFuture;
use crate::prompt::PromptAction;

use super::engine::{
    BenchRequest, BenchResult, EngineStatus, GenerateRequest, InferenceEngine, InferenceEvent,
    LoadInfo, ModelConfig, RuntimeParams,
};
use super::error::InferenceError;
use super::protocol::TextSegment;

/// Supported third-party LLM API providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiProvider {
    /// Google Gemini (`generativelanguage.googleapis.com`).
    Gemini,
    /// DeepSeek (`api.deepseek.com`).
    DeepSeek,
    /// OpenAI / OpenModel-compatible (`api.openai.com`).
    OpenAi,
    /// Anthropic Claude (`api.anthropic.com`).
    Claude,
    /// NVIDIA Nemotron (`integrate.api.nvidia.com`).
    Nemotron,
    /// xAI Grok (`api.x.ai`).
    Grok,
    /// Custom OpenAI-compatible endpoint (e.g. OpenRouter, freemodel.in).
    Custom,
}

impl ApiProvider {
    /// Default lightweight/fast model name for this provider.
    pub fn default_model(self) -> &'static str {
        match self {
            Self::Gemini => "gemini-2.5-flash",
            Self::DeepSeek => "deepseek-chat",
            Self::OpenAi => "gpt-4o-mini",
            Self::Claude => "claude-3-5-haiku-latest",
            Self::Nemotron => "nvidia/llama-3.1-nemotron-70b-instruct",
            Self::Grok => "grok-2-latest",
            Self::Custom => "gpt-4o-mini",
        }
    }

    /// Human-readable provider label.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Gemini => "Gemini",
            Self::DeepSeek => "DeepSeek",
            Self::OpenAi => "OpenAI",
            Self::Claude => "Claude",
            Self::Nemotron => "Nemotron",
            Self::Grok => "Grok",
            Self::Custom => "Custom",
        }
    }
}

/// Configuration for [`ApiInferenceEngine`].
///
/// The API key is stored in [`Zeroizing`] and redacted in [`std::fmt::Debug`].
#[derive(Clone)]
pub struct ApiConfig {
    /// Target API provider.
    pub provider: ApiProvider,
    /// Secret API key (zeroized on drop, never logged).
    pub api_key: Zeroizing<String>,
    /// Model identifier for the chosen provider.
    pub model: String,
    /// Optional custom OpenAI-compatible base URL (for [`ApiProvider::Custom`]).
    pub base_url: Option<String>,
}

impl std::fmt::Debug for ApiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiConfig")
            .field("provider", &self.provider)
            .field("api_key", &"[REDACTED]")
            .field("model", &self.model)
            .finish()
    }
}

impl ApiConfig {
    /// Creates a new [`ApiConfig`] using the provider's default model if `model` is empty.
    pub fn new(
        provider: ApiProvider,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        let model = model.into();
        let model = if model.trim().is_empty() {
            provider.default_model().to_string()
        } else {
            model
        };
        Self {
            provider,
            api_key: Zeroizing::new(api_key.into()),
            model,
            base_url: None,
        }
    }

    /// Sets a custom OpenAI-compatible base URL (e.g. `https://openrouter.ai/api/v1`).
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        let u = base_url.into();
        if !u.trim().is_empty() {
            self.base_url = Some(u.trim().trim_end_matches('/').to_string());
        }
        self
    }
}

/// [`InferenceEngine`] backed by a third-party HTTPS API via `curl` subprocesses
/// (keeps zero HTTP crates in the dependency tree).
pub struct ApiInferenceEngine {
    config: ApiConfig,
}

impl ApiInferenceEngine {
    /// Creates a new API engine.
    pub fn new(config: ApiConfig) -> Self {
        Self { config }
    }

    /// Sends a minimal test prompt to verify the API key and endpoint.
    pub async fn test_connection(&self) -> Result<String, InferenceError> {
        self.call_chat("Reply with OK.", "ping", 16).await
    }

    /// Asks the connected API model to recommend the best low-RAM local GGUF model
    /// from `catalog_summary` for the given `hardware_summary`.
    pub async fn recommend_local_model(
        &self,
        hardware_summary: &str,
        catalog_summary: &str,
    ) -> Result<String, InferenceError> {
        let system = "You are a hardware-aware local LLM advisor. Given PC specs and a model catalog, \
                      recommend the single best local GGUF model for low RAM usage and explain why in 2 short sentences.";
        let user =
            format!("PC Hardware:\n{hardware_summary}\n\nAvailable Catalog:\n{catalog_summary}");
        self.call_chat(system, &user, 256).await
    }

    async fn call_chat(
        &self,
        system: &str,
        user: &str,
        max_tokens: u32,
    ) -> Result<String, InferenceError> {
        let config = self.config.clone();
        let system = system.to_string();
        let user = user.to_string();

        tokio::task::spawn_blocking(move || {
            send_provider_request(&config, &system, &user, max_tokens)
        })
        .await
        .map_err(|e| InferenceError::WorkerCrashed(format!("API task join error: {e}")))?
    }
}

impl InferenceEngine for ApiInferenceEngine {
    fn ensure_loaded<'a>(
        &'a self,
        _model: &'a ModelConfig,
        _params: RuntimeParams,
    ) -> BoxFuture<'a, Result<LoadInfo, InferenceError>> {
        Box::pin(async {
            Ok(LoadInfo {
                load_ms: 0,
                n_ctx_train: 8192,
                peak_rss_bytes: 0,
                already_loaded: true,
            })
        })
    }

    fn generate<'a>(
        &'a self,
        req: GenerateRequest,
        events: mpsc::Sender<InferenceEvent>,
    ) -> BoxFuture<'a, Result<(), InferenceError>> {
        Box::pin(async move {
            let (system, user) = format_prompt(&req.action, &req.segments);
            let started = Instant::now();
            let text = self.call_chat(&system, &user, req.max_tokens).await?;
            let ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
            let tokens = u32::try_from(text.split_whitespace().count()).unwrap_or(0);

            let _ = events
                .send(InferenceEvent::Done {
                    request_id: req.id,
                    index: req.start_index,
                    text,
                    tokens,
                    ms,
                    truncated: false,
                })
                .await;
            Ok(())
        })
    }

    fn cancel(&self, _request_id: u64) {}

    fn unload(&self) -> BoxFuture<'_, Result<(), InferenceError>> {
        Box::pin(async { Ok(()) })
    }

    fn bench(&self, _req: BenchRequest) -> BoxFuture<'_, Result<BenchResult, InferenceError>> {
        Box::pin(async {
            Ok(BenchResult {
                prefill_tokens: 0,
                prefill_ms: 0,
                decode_tokens: 0,
                decode_ms: 0,
                peak_rss_bytes: 0,
            })
        })
    }

    fn status(&self) -> EngineStatus {
        EngineStatus::Ready {
            model_id: format!(
                "{}:{}",
                self.config.provider.display_name(),
                self.config.model
            ),
        }
    }
}

/// Wraps a local [`InferenceEngine`] and an optional [`ApiInferenceEngine`].
///
/// Connecting an API unloads the local worker so RAM drops from ~700 MB to a few MBs.
pub struct SwitchableEngine {
    local: Arc<dyn InferenceEngine>,
    api: RwLock<Option<Arc<ApiInferenceEngine>>>,
}

impl SwitchableEngine {
    /// Creates a new [`SwitchableEngine`] starting in local mode.
    pub fn new(local: Arc<dyn InferenceEngine>) -> Self {
        Self {
            local,
            api: RwLock::new(None),
        }
    }

    /// Connects a third-party API provider and unloads the local model to free RAM.
    pub async fn connect_api(&self, config: ApiConfig) -> Result<(), InferenceError> {
        let engine = Arc::new(ApiInferenceEngine::new(config));
        if let Ok(mut guard) = self.api.write() {
            *guard = Some(engine);
        }
        self.local.unload().await
    }

    /// Disconnects the API provider and returns to local-model mode.
    pub fn disconnect_api(&self) {
        if let Ok(mut guard) = self.api.write() {
            *guard = None;
        }
    }

    /// Returns the active API engine if connected.
    pub fn active_api(&self) -> Option<Arc<ApiInferenceEngine>> {
        self.api.read().ok().and_then(|g| g.clone())
    }

    fn active(&self) -> Arc<dyn InferenceEngine> {
        if let Some(api) = self.active_api() {
            api
        } else {
            Arc::clone(&self.local)
        }
    }
}

impl InferenceEngine for SwitchableEngine {
    fn ensure_loaded<'a>(
        &'a self,
        model: &'a ModelConfig,
        params: RuntimeParams,
    ) -> BoxFuture<'a, Result<LoadInfo, InferenceError>> {
        let engine = self.active();
        Box::pin(async move { engine.ensure_loaded(model, params).await })
    }

    fn generate<'a>(
        &'a self,
        req: GenerateRequest,
        events: mpsc::Sender<InferenceEvent>,
    ) -> BoxFuture<'a, Result<(), InferenceError>> {
        let engine = self.active();
        Box::pin(async move { engine.generate(req, events).await })
    }

    fn cancel(&self, request_id: u64) {
        self.active().cancel(request_id);
    }

    fn unload(&self) -> BoxFuture<'_, Result<(), InferenceError>> {
        let engine = self.active();
        Box::pin(async move { engine.unload().await })
    }

    fn unload_if_idle(&self) -> BoxFuture<'_, bool> {
        let engine = self.active();
        Box::pin(async move { engine.unload_if_idle().await })
    }

    fn bench(&self, req: BenchRequest) -> BoxFuture<'_, Result<BenchResult, InferenceError>> {
        let engine = self.active();
        Box::pin(async move { engine.bench(req).await })
    }

    fn status(&self) -> EngineStatus {
        self.active().status()
    }
}

fn format_prompt(action: &PromptAction, segments: &[TextSegment]) -> (String, String) {
    let text: String = segments
        .iter()
        .filter(|s| !s.special)
        .map(|s| s.s.as_str())
        .collect::<Vec<_>>()
        .join(" ");

    let system = match action {
        PromptAction::Fix => {
            "Fix spelling, grammar, and punctuation. Return only the corrected text."
        }
        PromptAction::Rewrite => {
            "Rewrite the user's text according to the instruction provided. \
             Return only the rewritten text."
        }
        PromptAction::ImprovePrompt => {
            "Improve this prompt to be clearer, more specific, and more effective for an LLM. \
             Return only the improved prompt."
        }
    };
    (system.to_string(), text)
}

fn send_provider_request(
    config: &ApiConfig,
    system: &str,
    user: &str,
    max_tokens: u32,
) -> Result<String, InferenceError> {
    let key = config.api_key.as_str();
    let (url, headers, body) = match config.provider {
        ApiProvider::Gemini => {
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
                config.model
            );
            let body = json!({
                "systemInstruction": { "parts": [{ "text": system }] },
                "contents": [{ "parts": [{ "text": user }] }],
                "generationConfig": { "maxOutputTokens": max_tokens }
            });
            (url, vec![("x-goog-api-key", key.to_string())], body)
        }
        ApiProvider::Claude => {
            let body = json!({
                "model": config.model,
                "max_tokens": max_tokens,
                "system": system,
                "messages": [{ "role": "user", "content": user }]
            });
            (
                "https://api.anthropic.com/v1/messages".to_string(),
                vec![
                    ("x-api-key", key.to_string()),
                    ("anthropic-version", "2023-06-01".to_string()),
                ],
                body,
            )
        }
        ApiProvider::DeepSeek
        | ApiProvider::OpenAi
        | ApiProvider::Nemotron
        | ApiProvider::Grok
        | ApiProvider::Custom => {
            let url = match config.provider {
                ApiProvider::DeepSeek => "https://api.deepseek.com/chat/completions".to_string(),
                ApiProvider::OpenAi => "https://api.openai.com/v1/chat/completions".to_string(),
                ApiProvider::Nemotron => {
                    "https://integrate.api.nvidia.com/v1/chat/completions".to_string()
                }
                ApiProvider::Grok => "https://api.x.ai/v1/chat/completions".to_string(),
                ApiProvider::Custom => {
                    let base = config.base_url.as_deref().unwrap_or("");
                    if base.ends_with("/chat/completions") {
                        base.to_string()
                    } else {
                        format!("{}/chat/completions", base.trim_end_matches('/'))
                    }
                }
                _ => unreachable!(),
            };
            let body = json!({
                "model": config.model,
                "max_tokens": max_tokens,
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user }
                ]
            });
            (url, vec![("Authorization", format!("Bearer {key}"))], body)
        }
    };

    let resp_json = post_json_curl(&url, &headers, &body)?;
    extract_text(config.provider, &resp_json)
}

fn post_json_curl(
    url: &str,
    headers: &[(&str, String)],
    body: &Value,
) -> Result<Value, InferenceError> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-sS",
        "--fail-with-body",
        "-X",
        "POST",
        url,
        "-H",
        "Content-Type: application/json",
    ]);
    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }
    cmd.args(["--data-binary", "@-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let payload = serde_json::to_vec(body)
            .map_err(|e| InferenceError::Protocol(format!("JSON encode error: {e}")))?;
        stdin.write_all(&payload)?;
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let msg = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(InferenceError::WorkerError {
            code: "api_http_error".to_string(),
            message: if msg.is_empty() {
                String::from_utf8_lossy(&output.stdout).trim().to_string()
            } else {
                msg
            },
        });
    }

    serde_json::from_slice::<Value>(&output.stdout)
        .map_err(|e| InferenceError::Protocol(format!("Invalid API JSON: {e}")))
}

fn extract_text(provider: ApiProvider, v: &Value) -> Result<String, InferenceError> {
    let text = match provider {
        ApiProvider::Gemini => v["candidates"][0]["content"]["parts"][0]["text"].as_str(),
        ApiProvider::Claude => v["content"][0]["text"].as_str(),
        ApiProvider::DeepSeek
        | ApiProvider::OpenAi
        | ApiProvider::Nemotron
        | ApiProvider::Grok
        | ApiProvider::Custom => v["choices"][0]["message"]["content"].as_str(),
    };
    text.map(|s| s.trim().to_string())
        .ok_or_else(|| InferenceError::Protocol("API response missing generated text".to_string()))
}
