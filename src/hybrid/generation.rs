//! Rig completion capability on the existing provider execution owner.
use super::remote::{RemoteCall, StageFuture, WireRequest};
use crate::error::{Error, Result};
use rig_core::completion::{CompletionRequest, CompletionResponse};
use rig_core::providers::openai::wire::{Chat, OPENROUTER, OpenAIConfig};
use rig_core::wire::{Mode, Operation, Wire, WireFrame, decode_reply};
use std::sync::Arc;

/// A model capable of tool-calling completion; no private runtime or retries.
pub trait Generator: Send + Sync {
    /// Generate one complete assistant turn under the caller's operation.
    fn complete<'a>(
        &'a self,
        request: CompletionRequest,
        call: &'a RemoteCall,
    ) -> StageFuture<'a, CompletionResponse>;
}

pub(crate) struct ChatTarget {
    pub(crate) base: String,
    pub(crate) key_env: String,
    pub(crate) model: String,
    pub(crate) stream: bool,
}

impl ChatTarget {
    pub(crate) fn openrouter(model: &str) -> Result<Self> {
        // Existing OpenRouter addresses are an explicit assertion of tool
        // capability. Do not route the built-in retrieval pins to chat.
        if matches!(
            model,
            super::config::DEFAULT_EMBEDDING_MODEL | super::config::DEFAULT_RERANK_MODEL
        ) {
            return Err(Error::Admission {
                message: "retrieval model cannot generate answers".into(),
            });
        }
        Ok(Self {
            base: super::openrouter::BASE_URL.into(),
            key_env: "OPENROUTER_API_KEY".into(),
            model: model.into(),
            stream: false,
        })
    }

    pub(crate) fn build(
        self,
        execution: Arc<super::remote::RemoteExecution>,
    ) -> Result<Arc<dyn Generator>> {
        let key = std::env::var(&self.key_env).unwrap_or_default();
        self.with_key(key, execution)
    }

    pub(crate) fn with_key(
        self,
        key: String,
        execution: Arc<super::remote::RemoteExecution>,
    ) -> Result<Arc<dyn Generator>> {
        if !super::provider::valid_chat_key(&key) {
            return Err(Error::Admission {
                message: format!("{} is not set or invalid", self.key_env),
            });
        }
        let config = if self.key_env == "OPENROUTER_API_KEY" {
            OpenAIConfig::with_key(&OPENROUTER, key)
        } else {
            OpenAIConfig::new(key).with_base_url(&self.base)
        };
        Ok(Arc::new(ChatGenerator {
            codec: config.chat(self.model),
            mode: if self.stream {
                Mode::Streaming
            } else {
                Mode::Unary
            },
            execution,
        }))
    }
}

struct ChatGenerator {
    codec: Chat,
    mode: Mode,
    execution: Arc<super::remote::RemoteExecution>,
}
impl Generator for ChatGenerator {
    fn complete<'a>(
        &'a self,
        input: CompletionRequest,
        call: &'a RemoteCall,
    ) -> StageFuture<'a, CompletionResponse> {
        Box::pin(async move {
            let stage = self.execution.admit(call).await?;
            let codec = self.codec.clone();
            let mode = self.mode;
            let prepared = self
                .execution
                .cpu(call, move || prepare(codec, mode, input))
                .await?;
            let response = stage
                .post_once(
                    call,
                    &prepared.request,
                    crate::ask::AskLimits::RESPONSE_BYTES,
                )
                .await?;
            self.execution
                .cpu(call, move || prepared.decode(response.body))
                .await
        })
    }
}

struct Prepared {
    request: WireRequest,
    codec: Chat,
    mode: Mode,
    input: CompletionRequest,
}
fn prepare(codec: Chat, mode: Mode, input: CompletionRequest) -> Result<Prepared> {
    let input = rig_core::operation::Completion::prepare(input, &codec.describe())
        .map_err(|_| Error::internal("Rig rejected generation history or options"))?;
    let encoded = codec
        .encode(input.clone(), mode)
        .map_err(|_| Error::internal("Rig could not encode generation request"))?;
    let request = super::rig_codec::encode_request(encoded, |_| {})?;
    Ok(Prepared {
        request,
        codec,
        mode,
        input,
    })
}
impl Prepared {
    fn decode(self, body: String) -> Result<CompletionResponse> {
        let frames = match self.mode {
            Mode::Unary => vec![WireFrame::Bytes(body.into_bytes())],
            Mode::Streaming => stream_frames(&body)?,
        };
        let response = decode_reply(&self.codec, &self.input, self.mode, frames)
            .map_err(|_| Error::internal("invalid generation response from provider"))?;
        // Rig may successfully decode a failed provider turn. Preserve the
        // harness's output_limit stop for length and content filtering.
        if response.stop().is_failure()
            && !response
                .finish_reason()
                .is_some_and(|reason| reason.truncated_output())
        {
            return Err(Error::internal(
                "provider failed to finish the generation turn",
            ));
        }
        Ok(response)
    }
}

// The existing transport limits the complete SSE body before decoding.
// Delay all tool execution until the provider has closed the turn.
fn stream_frames(body: &str) -> Result<Vec<WireFrame>> {
    let mut frames = Vec::new();
    let mut event = String::new();
    let mut done = false;
    for line in body.trim_start_matches('\u{feff}').lines().chain([""]) {
        if line.is_empty() {
            if !event.is_empty() {
                event.pop();
                done = event == "[DONE]";
                if !done {
                    // A whole message can terminate Rig early, before a
                    // subsequent in-band error or usage event.
                    let frame: serde_json::Value = serde_json::from_str(&event)
                        .map_err(|_| Error::internal("invalid generation stream event"))?;
                    if frame["object"] == "chat.completion"
                        || frame["choices"].as_array().is_none_or(|choices| {
                            choices.iter().any(|choice| choice.get("message").is_some())
                        })
                    {
                        return Err(Error::internal("expected streaming chat deltas"));
                    }
                }
                frames.push(WireFrame::Text(std::mem::take(&mut event)));
            }
        } else if let Some(value) = line.strip_prefix("data:") {
            if done {
                return Err(Error::internal("data after end of generation stream"));
            }
            event.push_str(value.strip_prefix(' ').unwrap_or(value));
            event.push('\n');
        }
    }
    if !done {
        return Err(Error::internal("incomplete generation stream"));
    }
    Ok(frames)
}

#[cfg(test)]
#[test]
fn truncated_and_concatenated_streams_never_dispatch_tools() {
    for partial in ["", "data: {}\n\n", "data: [DONE]\n\ndata: {}\n\n"] {
        assert!(stream_frames(partial).is_err());
    }
}

#[cfg(test)]
#[test]
fn failed_stream_or_whole_message_cannot_dispatch_partial_calls() {
    use serde_json::json;
    let call = json!({"index":0,"id":"x","type":"function","function":{"name":"get_doc","arguments":"{}"}});
    for (kind, reason) in [("delta", "error"), ("message", "tool_calls")] {
        let chunk = json!({"id":"turn","choices":[{"index":0,"finish_reason":reason,(kind):{"role":"assistant","tool_calls":[call]}}]});
        let prepared = prepare(
            OpenAIConfig::new("synthetic").chat("m"),
            Mode::Streaming,
            CompletionRequest::new("test"),
        )
        .unwrap();
        assert!(
            prepared
                .decode(format!("data: {chunk}\n\ndata: [DONE]\n\n"))
                .is_err(),
            "{kind} {reason}"
        );
    }
}
