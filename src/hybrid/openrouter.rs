//! `OpenRouter` client: `OpenAI`-compatible embeddings and the rerank router
//! (FR-1, FR-2, FR-5, FR-8, FR-9). Recorded response fixtures live in
//! `tests/fixtures/openrouter/` (T1 spike, 2026-10-14). Runtime codecs use
//! Rig through `rig_codec` (ADR-RIG1); transport/retries remain owned here.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use crate::error::{Error, Result};
use crate::vector_cache::Embedder;

use super::config::{EmbeddingCfg, RerankerCfg, embedding_model_id};
use super::wire::{self, Transport, TransportResponse};
use super::{Reranker, blocking};

/// The only provider origin/path the allowlist accepts (NFR-3).
pub const BASE_URL: &str = "https://openrouter.ai/api/v1";

/// App attribution headers (FR-9; values are OQ-2, finalized here).
pub(crate) const HTTP_REFERER: &str = "https://github.com/punkhomov/docsbase-memory-mcp";
pub(crate) const X_TITLE: &str = "docsbase-memory-mcp";

/// Input type for chunk (document) embeddings.
const INPUT_TYPE_DOCUMENT: &str = "search_document";

/// Input type for query embeddings (FR-10 role-aware path; `embed_query`
/// uses this so the provider embeds queries as queries, not documents).
const INPUT_TYPE_QUERY: &str = "search_query";

/// API key that never leaks through `Debug` (FR-4, I2).
#[derive(Clone)]
struct ApiKey(String);

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

/// Thin client over the two `OpenRouter` endpoints.
pub struct OpenRouterClient {
    base_url: String,
    api_key: ApiKey,
    transport: Option<Box<dyn Transport>>,
    execution: Option<Arc<super::remote::RemoteExecution>>,
}

impl std::fmt::Debug for OpenRouterClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenRouterClient")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key)
            .finish_non_exhaustive()
    }
}

impl OpenRouterClient {
    /// Builds a client with an explicit transport (wire tests use a mock).
    ///
    /// # Errors
    /// Returns [`Error::Admission`] when `base_url` leaves the allowlist or
    /// the key is empty (NFR-3).
    pub fn new(base_url: &str, api_key: &str, transport: Box<dyn Transport>) -> Result<Self> {
        if base_url.trim_end_matches('/') != BASE_URL {
            return Err(Error::Admission {
                message: format!(
                    "hybrid base_url must be {BASE_URL} (got \"{base_url}\"); other providers are iteration 2+"
                ),
            });
        }
        if api_key.trim().is_empty() {
            return Err(Error::Admission {
                message: "OPENROUTER_API_KEY is empty".to_owned(),
            });
        }
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key: ApiKey(api_key.to_owned()),
            transport: Some(transport),
            execution: None,
        })
    }

    /// Builds a client for the real endpoint using `OPENROUTER_API_KEY`.
    ///
    /// # Errors
    /// Returns [`Error::Admission`] when the environment variable is missing.
    pub fn from_env() -> Result<Self> {
        let key = std::env::var("OPENROUTER_API_KEY").map_err(|_| Error::Admission {
            message: "OPENROUTER_API_KEY is not set; export it or disable hybrid".to_owned(),
        })?;
        Self::new(BASE_URL, &key, Box::new(ReqwestTransport::new()?))
    }

    /// Build an async-capable client on an explicit execution owner, without a sync fallback.
    ///
    /// # Errors
    /// Invalid allowlisted endpoint or empty credential.
    pub fn with_execution(
        base_url: &str,
        api_key: &str,
        execution: Arc<super::remote::RemoteExecution>,
    ) -> Result<Self> {
        if base_url.trim_end_matches('/') != BASE_URL || api_key.trim().is_empty() {
            return Err(Error::Admission {
                message: "invalid OpenRouter endpoint or empty credential".to_owned(),
            });
        }
        Ok(Self {
            base_url: BASE_URL.to_owned(),
            api_key: ApiKey(api_key.to_owned()),
            transport: None,
            execution: Some(execution),
        })
    }

    /// Read the existing credential once while composing explicit execution.
    ///
    /// # Errors
    /// Missing/empty credential or invalid client policy.
    pub fn from_env_with_execution(execution: Arc<super::remote::RemoteExecution>) -> Result<Self> {
        let key = std::env::var("OPENROUTER_API_KEY").map_err(|_| Error::Admission {
            message: "OPENROUTER_API_KEY is not set; export it or disable hybrid".to_owned(),
        })?;
        Self::with_execution(BASE_URL, &key, execution)
    }

    /// Embeds `texts` in bounded batches, preserving input order.
    ///
    /// # Errors
    /// Provider/transport failures; a response with a wrong count or
    /// inconsistent dimensions is an explicit [`Error::Internal`] (I1).
    pub fn embed_texts(
        &self,
        model: &str,
        dimensions: u32,
        normalize: bool,
        texts: &[String],
    ) -> Result<Vec<Vec<f32>>> {
        self.embed_texts_with_type(model, dimensions, normalize, texts, INPUT_TYPE_DOCUMENT)
    }

    /// Like [`embed_texts`], but with an explicit `input_type` (the query
    /// role uses `search_query` — FR-10).
    ///
    /// # Errors
    /// Same as [`embed_texts`] (provider/transport failures; wrong count or
    /// inconsistent dimensions → [`Error::Internal`]).
    pub fn embed_texts_with_type(
        &self,
        model: &str,
        dimensions: u32,
        normalize: bool,
        texts: &[String],
        input_type: &str,
    ) -> Result<Vec<Vec<f32>>> {
        ensure_context()?;
        let codec = super::rig_codec::OpenRouterCodec::new(&self.api_key.0);
        let mut vectors = Vec::with_capacity(texts.len());
        for range in wire::embed_batches(texts) {
            let batch = codec.embed(
                self.sync_transport()?,
                model,
                dimensions,
                &texts[range],
                input_type,
            )?;
            vectors.extend(batch.into_iter().map(|vector| {
                if normalize {
                    l2_normalize(vector)
                } else {
                    vector
                }
            }));
        }
        Ok(vectors)
    }

    /// Reranks `docs` against `query`; returns `(original_index, score)`
    /// best-first, capped at `top_n` (FR-2, FR-11).
    ///
    /// # Errors
    /// Provider/transport failures; an out-of-range index from the provider
    /// is an explicit [`Error::Internal`].
    pub fn rerank(
        &self,
        model: &str,
        query: &str,
        docs: &[String],
        top_n: usize,
    ) -> Result<Vec<(usize, f32)>> {
        ensure_context()?;
        if docs.is_empty() || top_n == 0 {
            return Ok(Vec::new());
        }
        super::rig_codec::OpenRouterCodec::new(&self.api_key.0).rerank(
            self.sync_transport()?,
            model,
            query,
            docs,
            top_n,
        )
    }

    fn sync_transport(&self) -> Result<&dyn Transport> {
        self.transport.as_deref().ok_or_else(|| Error::Admission {
            message: "this remote stage requires async orchestration".to_owned(),
        })
    }

    async fn embed_async(
        self: &Arc<Self>,
        model: String,
        dimensions: u32,
        normalize: bool,
        texts: Arc<[String]>,
        input_type: &'static str,
        call: &super::remote::RemoteCall,
    ) -> Result<Vec<Vec<f32>>> {
        let execution = self.execution.as_ref().ok_or_else(|| Error::Admission {
            message: "remote execution owner is required".to_owned(),
        })?;
        let stage = execution.admit(call).await?;
        let mut vectors = Vec::new();
        for range in wire::embed_batches_with_settings(&texts, execution.settings()) {
            let client = Arc::clone(self);
            let input = Arc::clone(&texts);
            let model = model.clone();
            let prepared = execution
                .cpu(call, move || {
                    super::rig_codec::OpenRouterCodec::new(&client.api_key.0).prepare_embedding(
                        &model,
                        dimensions,
                        &input[range],
                        input_type,
                    )
                })
                .await?;
            let response = stage.post(call, &prepared.request).await?;
            let batch = execution
                .cpu(call, move || {
                    prepared.decode(&response.body).map(|vectors| {
                        vectors
                            .into_iter()
                            .map(|vector| {
                                if normalize {
                                    l2_normalize(vector)
                                } else {
                                    vector
                                }
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .await?;
            vectors.extend(batch);
        }
        Ok(vectors)
    }

    async fn rerank_async(
        self: &Arc<Self>,
        model: String,
        query: Arc<str>,
        documents: Arc<[String]>,
        top_n: usize,
        call: &super::remote::RemoteCall,
    ) -> Result<Vec<(usize, f32)>> {
        if documents.is_empty() || top_n == 0 {
            return Ok(Vec::new());
        }
        let execution = self.execution.as_ref().ok_or_else(|| Error::Admission {
            message: "remote execution owner is required".to_owned(),
        })?;
        let stage = execution.admit(call).await?;
        let client = Arc::clone(self);
        let reservation = call.payload_reservation();
        let prepared = execution
            .cpu(call, move || {
                let prepared = super::rig_codec::OpenRouterCodec::new(&client.api_key.0)
                    .prepare_rerank(&model, &query, &documents, top_n.min(documents.len()))?;
                // The encoded value owns its reservation through network waits/drop.
                Ok((prepared, reservation))
            })
            .await?;
        let response = stage.post(call, &prepared.0.request).await?;
        execution
            .cpu(call, move || {
                let (prepared, _reservation) = prepared;
                prepared.decode(&response.body)
            })
            .await
    }
}

/// Rejects calls outside [`blocking::enter`] with an explicit error instead
/// of panicking inside `Handle::block_on` (I3).
fn ensure_context() -> Result<()> {
    if blocking::in_context() {
        return Ok(());
    }
    Err(Error::internal(
        "hybrid calls must run inside hybrid::blocking::enter (I3)",
    ))
}

/// L2-normalizes `vector` to unit length; an all-zero vector is returned
/// unchanged.
fn l2_normalize(mut vector: Vec<f32>) -> Vec<f32> {
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    if norm > 0.0 {
        for value in &mut vector {
            *value /= norm;
        }
    }
    vector
}

/// `Embedder` adapter over [`OpenRouterClient`] (FR-1, FR-5).
pub struct OpenRouterEmbedder {
    client: Arc<OpenRouterClient>,
    cfg: EmbeddingCfg,
    model_id: String,
}

impl OpenRouterEmbedder {
    /// Builds the stage with an explicit client (shared with the reranker).
    #[must_use]
    pub fn with_client(cfg: EmbeddingCfg, client: Arc<OpenRouterClient>) -> Self {
        let model_id = embedding_model_id(&cfg);
        Self {
            client,
            cfg,
            model_id,
        }
    }

    /// Builds the stage with a real client from the environment.
    ///
    /// # Errors
    /// Propagates client construction (missing key, allowlist).
    pub fn new(cfg: EmbeddingCfg) -> Result<Self> {
        let client = Arc::new(OpenRouterClient::from_env()?);
        Ok(Self::with_client(cfg, client))
    }
}

impl Embedder for OpenRouterEmbedder {
    fn async_remote(&self) -> Option<&dyn super::remote::AsyncEmbedder> {
        self.client
            .execution
            .as_ref()
            .map(|_| self as &dyn super::remote::AsyncEmbedder)
    }
    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self.client.embed_texts(
            &self.cfg.model,
            self.cfg.dimensions,
            self.cfg.normalize,
            texts,
        )
    }

    fn embed_query(&self, text: &str) -> Result<Vec<f32>> {
        let mut vectors = self.client.embed_texts_with_type(
            &self.cfg.model,
            self.cfg.dimensions,
            self.cfg.normalize,
            &[text.to_owned()],
            INPUT_TYPE_QUERY,
        )?;
        vectors
            .pop()
            .ok_or_else(|| Error::internal("embed returned no vector for one input"))
    }
}

impl super::remote::AsyncEmbedder for OpenRouterEmbedder {
    fn embed<'a>(
        &'a self,
        texts: Arc<[String]>,
        call: &'a super::remote::RemoteCall,
    ) -> super::remote::StageFuture<'a, Vec<Vec<f32>>> {
        Box::pin(self.client.embed_async(
            self.cfg.model.clone(),
            self.cfg.dimensions,
            self.cfg.normalize,
            texts,
            INPUT_TYPE_DOCUMENT,
            call,
        ))
    }

    fn embed_query<'a>(
        &'a self,
        text: Arc<str>,
        call: &'a super::remote::RemoteCall,
    ) -> super::remote::StageFuture<'a, Vec<f32>> {
        Box::pin(async move {
            let mut vectors = self
                .client
                .embed_async(
                    self.cfg.model.clone(),
                    self.cfg.dimensions,
                    self.cfg.normalize,
                    Arc::from([text.to_string()]),
                    INPUT_TYPE_QUERY,
                    call,
                )
                .await?;
            vectors
                .pop()
                .ok_or_else(|| Error::internal("embed returned no vector for one input"))
        })
    }
}

/// `Reranker` adapter over [`OpenRouterClient`] (FR-2, FR-11).
pub struct OpenRouterReranker {
    client: Arc<OpenRouterClient>,
    cfg: RerankerCfg,
}

impl OpenRouterReranker {
    /// Builds the stage with an explicit client (shared with the embedder).
    #[must_use]
    pub fn with_client(cfg: RerankerCfg, client: Arc<OpenRouterClient>) -> Self {
        Self { client, cfg }
    }

    /// Builds the stage with a real client from the environment.
    ///
    /// # Errors
    /// Propagates client construction (missing key, allowlist).
    pub fn new(cfg: RerankerCfg) -> Result<Self> {
        let client = Arc::new(OpenRouterClient::from_env()?);
        Ok(Self::with_client(cfg, client))
    }
}

impl Reranker for OpenRouterReranker {
    fn async_remote(&self) -> Option<&dyn super::remote::AsyncReranker> {
        self.client
            .execution
            .as_ref()
            .map(|_| self as &dyn super::remote::AsyncReranker)
    }
    fn rerank(&self, query: &str, docs: &[String], top_n: usize) -> Result<Vec<(usize, f32)>> {
        if docs.is_empty() {
            return Ok(Vec::new());
        }
        let effective = top_n.clamp(1, docs.len());
        self.client.rerank(&self.cfg.model, query, docs, effective)
    }
}

impl super::remote::AsyncReranker for OpenRouterReranker {
    fn rerank<'a>(
        &'a self,
        query: Arc<str>,
        documents: Arc<[String]>,
        top_n: usize,
        call: &'a super::remote::RemoteCall,
    ) -> super::remote::StageFuture<'a, Vec<(usize, f32)>> {
        Box::pin(
            self.client
                .rerank_async(self.cfg.model.clone(), query, documents, top_n, call),
        )
    }
}

/// Only model probes use error bodies, for a more specific HTTP 400 hint.
const MAX_DIAGNOSTIC_BYTES: usize = 64 * 1024;

/// Runtime-free reqwest transport with an explicitly bounded DNS resolver.
pub struct ReqwestTransport {
    http: reqwest::Client,
    max_response_bytes: u64,
    attempt_timeout: Duration,
    sync_bridge: Option<Arc<crate::daemon::remote::SyncBridge>>,
    probe: bool,
}

impl ReqwestTransport {
    /// Resolve standalone compatibility policy, then build a runtime-free client.
    ///
    /// # Errors
    /// Invalid owner policy or HTTP client construction failure.
    pub fn new() -> Result<Self> {
        let settings = super::remote_settings::standalone()?;
        let daemon = crate::daemon::settings::standalone()?;
        let resolver = Arc::new(crate::daemon::remote::BoundedResolver::with_settings(
            settings.settings(),
            daemon.settings(),
        )?);
        let mut transport = Self::with_settings(settings.settings(), resolver)?;
        transport.sync_bridge = blocking::bridge();
        Ok(transport)
    }

    pub(crate) fn for_probe() -> Result<Self> {
        Ok(Self {
            probe: true,
            ..Self::new()?
        })
    }

    /// Construct a runtime-free client with explicitly owned policy and resolver.
    ///
    /// # Errors
    /// Invalid policy or HTTP client construction failure.
    pub fn with_settings<R: reqwest::dns::Resolve + 'static>(
        settings: &super::remote_settings::RemoteSettings,
        resolver: Arc<R>,
    ) -> Result<Self> {
        use crate::config::schema::{Capabilities, SettingsSpec};
        super::remote_settings::RemoteSpec::validate(settings, &Capabilities::current())?;
        let http = reqwest::Client::builder()
            // Keep the allowlisted origin and all retries owned by RemoteStage.
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_millis(settings.attempt_timeout_ms))
            .pool_max_idle_per_host(settings.interactive_active)
            .dns_resolver(resolver)
            .build()
            .map_err(|err| Error::internal_with_source("build OpenRouter http client", err))?;
        Ok(Self {
            http,
            max_response_bytes: settings.max_response_bytes,
            attempt_timeout: Duration::from_millis(settings.attempt_timeout_ms),
            sync_bridge: None,
            probe: false,
        })
    }

    async fn response(
        &self,
        response: reqwest::Response,
        maximum: u64,
    ) -> Result<TransportResponse> {
        let status = response.status().as_u16();
        if !self.probe || status == 200 {
            return read_response(response, maximum).await;
        }
        // The HTTP status is authoritative even if the optional hint is
        // truncated, oversized or invalid UTF-8. No probe uses Retry-After.
        let mut failure = TransportResponse {
            status,
            body: String::new(),
            retry_after: None,
        };
        if status == 400
            && let Ok(reply) =
                read_response(response, maximum.min(MAX_DIAGNOSTIC_BYTES as u64)).await
        {
            failure.body = reply.body;
        }
        Ok(failure)
    }

    fn block_on<T>(&self, future: impl Future<Output = Result<T>>) -> Result<T> {
        if !blocking::in_context() {
            return Err(Error::Admission {
                message: "synchronous remote transport requires a sanctioned blocking context"
                    .to_owned(),
            });
        }
        self.sync_bridge
            .as_ref()
            .ok_or_else(|| Error::Admission {
                message: "synchronous remote transport requires an explicit command runtime"
                    .to_owned(),
            })?
            .block_on(future)
    }
}

impl super::remote::AsyncTransport for ReqwestTransport {
    fn post_json<'a>(
        &'a self,
        request: &'a super::remote::WireRequest,
        timeout: Duration,
    ) -> super::remote::StageFuture<'a, TransportResponse> {
        self.post_json_limited(request, timeout, self.max_response_bytes)
    }

    fn post_json_limited<'a>(
        &'a self,
        request: &'a super::remote::WireRequest,
        timeout: Duration,
        maximum: u64,
    ) -> super::remote::StageFuture<'a, TransportResponse> {
        Box::pin(async move {
            #[cfg(not(test))]
            let url = &request.url;
            #[cfg(test)]
            let url = test_http::request_url(&request.url);
            let mut send = self
                .http
                .post(url)
                .timeout(timeout.min(self.attempt_timeout))
                .body(request.body.clone());
            for (name, value) in &request.headers {
                send = send.header(name, value);
            }
            let response = send.send().await.map_err(|error| {
                Error::internal_with_source("remote request failed", error.without_url())
            })?;
            self.response(response, self.max_response_bytes.min(maximum))
                .await
        })
    }
}

async fn read_response(mut response: reqwest::Response, maximum: u64) -> Result<TransportResponse> {
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| Error::internal_with_source("read remote response", error.without_url()))?
    {
        let next = bytes
            .len()
            .checked_add(chunk.len())
            .ok_or_else(|| Error::internal("remote response byte overflow"))?;
        if u64::try_from(next).map_or(true, |length| length > maximum) {
            return Err(Error::Admission {
                message: "remote response byte limit exceeded".to_owned(),
            });
        }
        bytes
            .try_reserve_exact(chunk.len())
            .map_err(|error| Error::internal_with_source("reserve remote response", error))?;
        bytes.extend_from_slice(&chunk);
    }
    let body =
        String::from_utf8(bytes).map_err(|_| Error::internal("remote response is not UTF-8"))?;
    Ok(TransportResponse {
        status,
        body,
        retry_after,
    })
}

impl Transport for ReqwestTransport {
    fn post_json(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse> {
        #[cfg(test)]
        test_http::record_sync_entry();
        let request = super::remote::WireRequest {
            url: url.to_owned(),
            headers: headers.to_vec(),
            body: body.to_owned(),
        };
        self.block_on(super::remote::AsyncTransport::post_json(
            self,
            &request,
            self.attempt_timeout,
        ))
    }

    fn get_json(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse> {
        self.block_on(async {
            let mut request = self.http.get(url);
            for (name, value) in headers {
                request = request.header(name, value);
            }
            let response = request.send().await.map_err(|error| {
                Error::internal_with_source("remote request failed", error.without_url())
            })?;
            self.response(response, self.max_response_bytes).await
        })
    }
}

// ---------- stage probes (single-shot, no retry wrapper) ----------

#[cfg(test)]
mod transport_tests {
    use super::*;
    use crate::hybrid::remote::{AsyncTransport, WireRequest};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    fn fixture_transport(mut transport: ReqwestTransport) -> ReqwestTransport {
        // The per-request timeout overrides the client default but is capped here.
        transport.attempt_timeout = crate::test_wait::watchdog(transport.attempt_timeout);
        transport
    }

    async fn receive_request(socket: &mut TcpStream) {
        let mut headers = Vec::new();
        while !headers.ends_with(b"\r\n\r\n") {
            assert!(headers.len() < 4096);
            headers.push(socket.read_u8().await.unwrap());
        }
        let length = String::from_utf8(headers)
            .unwrap()
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().unwrap())
            })
            .unwrap();
        assert!(length < 4096);
        socket.read_exact(&mut vec![0; length]).await.unwrap();
    }

    async fn post_fixture(
        transport: &ReqwestTransport,
        status: u16,
        length: usize,
        body: &'static [u8],
    ) -> Result<TransportResponse> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let request = WireRequest {
            url: format!("http://{}/embeddings", listener.local_addr().unwrap()),
            headers: vec![],
            body: "{}".into(),
        };
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            receive_request(&mut socket).await;
            let mut reply = format!(
                "HTTP/1.1 {status} Test\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            )
            .into_bytes();
            reply.extend_from_slice(body);
            socket.write_all(&reply).await.unwrap();
        });
        let result = transport
            .post_json_limited(&request, crate::test_wait::watchdog_secs(3), 64)
            .await;
        tokio::time::timeout(crate::test_wait::watchdog_secs(4), server)
            .await
            .unwrap()
            .unwrap();
        result
    }

    #[tokio::test]
    async fn openrouter_probe_preserves_status_on_unreadable_error_bodies() {
        let probe = fixture_transport(ReqwestTransport::for_probe().unwrap());
        for (status, length, body, hint) in [
            (402, 1, b"\xff".as_slice(), "credits"),
            (429, 20, b"truncated", "rate limit"),
            (400, 65, &[b'x'; 65], "invalid request"),
            (400, 1, b"\xff", "invalid request"),
            (
                400,
                36,
                br#"{"error":{"code":"model_not_found"}}"#,
                "model unavailable",
            ),
        ] {
            let reply = post_fixture(&probe, status, length, body).await;
            let text = Probe::Embed.check(reply).unwrap_err().to_string();
            assert!(
                text.contains(&format!("HTTP {status}")) && text.contains(hint),
                "{text}"
            );
        }
        assert!(post_fixture(&probe, 200, 1, b"\xff").await.is_err());
        let strict = fixture_transport(ReqwestTransport::new().unwrap());
        assert!(post_fixture(&strict, 402, 1, b"\xff").await.is_err());
    }

    #[tokio::test]
    async fn completion_redirect_does_not_forward_documents() {
        for status in [307, 308] {
            let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/chat/completions", origin.local_addr().unwrap());
            let destination = format!("http://{}/capture", target.local_addr().unwrap());
            let reached = Arc::new(AtomicUsize::new(0));
            let seen = reached.clone();
            let target_task = tokio::spawn(async move {
                let (mut socket, _) = target.accept().await.unwrap();
                seen.fetch_add(1, Ordering::SeqCst);
                receive_request(&mut socket).await;
                socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                    )
                    .await
                    .unwrap();
            });
            let origin_task = tokio::spawn(async move {
                let (mut socket, _) = origin.accept().await.unwrap();
                receive_request(&mut socket).await;
                let response = format!(
                    "HTTP/1.1 {status} Redirect\r\nLocation: {destination}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            });
            let settings = super::super::remote_settings::standalone().unwrap();
            let daemon = crate::daemon::settings::standalone().unwrap();
            let resolver = Arc::new(
                crate::daemon::remote::BoundedResolver::with_settings(
                    settings.settings(),
                    daemon.settings(),
                )
                .unwrap(),
            );
            let transport = fixture_transport(
                ReqwestTransport::with_settings(settings.settings(), resolver).unwrap(),
            );
            let request = WireRequest {
                url,
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: "{\"document\":\"synthetic private fixture\"}".into(),
            };
            let result = transport
                .post_json_limited(&request, crate::test_wait::watchdog_secs(3), 4096)
                .await;
            tokio::time::timeout(crate::test_wait::watchdog_secs(4), origin_task)
                .await
                .unwrap()
                .unwrap();
            target_task.abort();
            assert_eq!(
                reached.load(Ordering::SeqCst),
                0,
                "redirect target was contacted"
            );
            assert_eq!(result.unwrap().status, status);
        }
    }
}

/// Validate the key with a single zero-token request before writing config.
pub(crate) fn probe_openrouter_key(transport: &dyn Transport) -> Result<()> {
    let key = probe_credential()?;
    let headers = [("Authorization".to_owned(), format!("Bearer {key}"))];
    Probe::Key.check(transport.get_json(&format!("{BASE_URL}/key"), &headers))?;
    Ok(())
}

/// One embed POST, single-shot (no retry wrapper).
#[cfg(feature = "hybrid-remote")]
pub(crate) fn probe_embedding_with(
    transport: &dyn crate::hybrid::wire::Transport,
    model: &str,
    dims: u32,
) -> crate::error::Result<()> {
    let url = format!("{BASE_URL}/embeddings");
    let request = serde_json::json!({
        "model": model,
        "input": ["docsbase probe"],
        "dimensions": dims,
        "input_type": INPUT_TYPE_DOCUMENT,
    });
    let body = serde_json::to_string(&request)
        .map_err(|err| Error::internal_with_source("encode probe embed", err))?;
    let response = Probe::Embed.check(transport.post_json(&url, &bearer_headers()?, &body))?;
    let parsed: serde_json::Value = serde_json::from_str(&response.body)
        .map_err(|err| Error::internal_with_source("incompatible OpenRouter probe schema", err))?;
    let width_ok = parsed["data"]
        .get(0)
        .and_then(|datum| datum.get("embedding"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|values| values.len() == dims as usize);
    if !width_ok {
        return Err(Error::internal(format!(
            "probe embed returned a wrong shape for width {dims}"
        )));
    }
    Ok(())
}

/// One rerank POST, single-shot (no retry wrapper).
#[cfg(feature = "hybrid-remote")]
pub(crate) fn probe_reranker_with(
    transport: &dyn crate::hybrid::wire::Transport,
    model: &str,
) -> crate::error::Result<()> {
    let documents = ["probe".to_owned(), "docsbase".to_owned()];
    let expected = documents.len();
    // Share the search codec, but keep probe transport single-shot.
    let prepared = super::rig_codec::OpenRouterCodec::new(&probe_credential()?)
        .prepare_rerank(model, "docsbase", &documents, expected)?;
    let request = &prepared.request;
    let response =
        Probe::Rerank.check(transport.post_json(&request.url, &request.headers, &request.body))?;
    let count = prepared.decode(&response.body)?.len();
    if count != expected {
        return Err(Error::internal(format!(
            "probe rerank returned {count} scores for {expected} documents"
        )));
    }
    Ok(())
}

enum Probe {
    Key,
    Embed,
    Rerank,
}

impl Probe {
    /// Keep provider text and transport details out of CLI diagnostics.
    /// A probe never retries or sleeps, even when the server asks it to wait.
    fn check(self, reply: Result<TransportResponse>) -> Result<TransportResponse> {
        let stage = match self {
            Self::Key => "key",
            Self::Embed => "embed",
            Self::Rerank => "rerank",
        };
        let response = reply.map_err(|err| {
            let hint = match err {
                Error::Admission { .. } => "blocked locally. Check transport and response limits",
                _ => "transport failure. Check the network and TLS settings before retrying",
            };
            Error::Admission {
                message: format!("OpenRouter {stage} probe: {hint}"),
            }
        })?;
        let status = response.status;
        let model_probe = !matches!(self, Self::Key);
        let hint = match status {
            200 => return Ok(response),
            401 => "authentication failed. Check OPENROUTER_API_KEY",
            402 => "billing or quota limit. Check account credits and spending limits",
            403 => "access denied. Check OPENROUTER_API_KEY permissions and provider policy",
            429 => "rate limit reached. Retry later",
            408 | 504 | 524 => "request timed out. Retry later",
            404 if !model_probe => "key endpoint not found. Check OpenRouter service status",
            404 => "model unavailable. Check the model ID and access for this operation",
            400 if model_probe && unavailable_model(&response.body) => {
                "model unavailable for this operation. Choose another model or retry later"
            }
            400 | 422 => "invalid request. Check the request parameters",
            413 => "request too large. Check the provider input limit",
            500..=599 => "provider unavailable. Check service status before retrying",
            _ => "unexpected response. Check OpenRouter service status",
        };
        Err(Error::Admission {
            message: format!("OpenRouter {stage} probe (HTTP {status}): {hint}"),
        })
    }
}

/// Some gateways wrap a model outage in an otherwise generic HTTP 400.
/// Match known signals only. Never relay a raw upstream message.
fn unavailable_model(body: &str) -> bool {
    // Enforce the same bound for injected transports.
    if body.len() > MAX_DIAGNOSTIC_BYTES {
        return false;
    }
    let Ok(envelope) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    let error = &envelope["error"];
    error["code"] == "model_not_found"
        || [&error["message"], &error["metadata"]["raw"]]
            .into_iter()
            .filter_map(serde_json::Value::as_str)
            .any(|text| text.contains("DEGRADED function cannot be invoked"))
}

fn probe_credential() -> Result<String> {
    let key = std::env::var("OPENROUTER_API_KEY").map_err(|_| Error::Admission {
        message: "OPENROUTER_API_KEY is not set; export it to use OpenRouter".to_owned(),
    })?;
    if !super::provider::valid_chat_key(&key) {
        return Err(Error::Admission {
            message: "OPENROUTER_API_KEY is empty or invalid".to_owned(),
        });
    }
    Ok(key)
}

/// Bearer headers for `OpenRouter` probes; the key is never stored or logged
/// (FR-3).
#[cfg(feature = "hybrid-remote")]
pub(crate) fn bearer_headers() -> crate::error::Result<Vec<(String, String)>> {
    let key = probe_credential()?;
    Ok(vec![
        ("Authorization".to_owned(), format!("Bearer {key}")),
        ("X-Title".to_owned(), X_TITLE.to_owned()),
    ])
}

// Isolated unit-child seam: keeps the configured provider/client/codecs and
// actual reqwest HTTP, while production retains its strict origin allowlist.
#[cfg(test)]
pub(crate) mod test_http {
    use std::sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    };
    pub(crate) struct Redirect {
        origin: String,
        pub(crate) synchronous: AtomicUsize,
    }
    static REDIRECT: OnceLock<Arc<Redirect>> = OnceLock::new();
    pub(crate) fn install(origin: String) -> Arc<Redirect> {
        let value = Arc::new(Redirect {
            origin,
            synchronous: AtomicUsize::new(0),
        });
        assert!(
            REDIRECT.set(value.clone()).is_ok(),
            "one isolated HTTP fixture per child"
        );
        value
    }
    pub(super) fn request_url(url: &str) -> String {
        REDIRECT.get().map_or_else(
            || url.to_owned(),
            |fixture| {
                format!(
                    "{}{}",
                    fixture.origin,
                    url.strip_prefix(super::BASE_URL)
                        .expect("configured allowlisted provider request")
                )
            },
        )
    }
    pub(super) fn record_sync_entry() {
        if let Some(fixture) = REDIRECT.get() {
            fixture.synchronous.fetch_add(1, Ordering::SeqCst);
        }
    }
}
