//! Machine-owned Chat Completions profiles. No SDK environment discovery.
use super::{
    EmbeddingCfg, Provider, ProviderRecord, ProviderStatus, ProvidersCfg, RerankerCfg, Stages,
    record_enabled, reject_unknown_keys,
};
use crate::error::{Error, Result};
use crate::hybrid::ProviderState;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) enum ChatProvider {
    Inception,
    Compatible,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    base_url: String,
    tool_models: Vec<String>,
    #[serde(default)]
    stream: bool,
}

fn invalid() -> Error {
    Error::Admission { message: "providers.compatible requires named profiles with HTTPS base_url, nonempty tool_models and optional boolean stream".into() }
}

// Deliberately small URL subset across lean and remote builds. No credentials,
// port overrides, percent escapes, dot segments, queries or fragments.
fn valid_base(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let mut parts = rest.split('/');
    let Some(host) = parts.next() else {
        return false;
    };
    host.contains('.')
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        && parts.all(|part| {
            !matches!(part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        })
}

fn profiles(record: &ProviderRecord) -> Result<BTreeMap<String, Profile>> {
    let rows: BTreeMap<String, Profile> = record
        .params
        .get("profiles")
        .ok_or_else(invalid)?
        .clone()
        .try_into()
        .map_err(|_| invalid())?;
    if rows.is_empty()
        || rows.iter().any(|(alias, p)| {
            alias.is_empty()
                || !alias
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                || !valid_base(&p.base_url)
                || p.tool_models.is_empty()
                || p.tool_models.iter().any(|model| {
                    model.split('/').any(str::is_empty)
                        || model.chars().any(|c| c.is_control() || c.is_whitespace())
                })
        })
    {
        return Err(invalid());
    }
    Ok(rows)
}

fn credential(alias: &str) -> String {
    format!("DOCSBASE_CHAT_{}_API_KEY", alias.to_ascii_uppercase())
}

const MERCURY_MODELS: &[&str] = &["mercury-2.5", "mercury-3"];
const INCEPTION_KEY: &str = "INCEPTION_API_KEY";

fn unsupported() -> Error {
    Error::Admission {
        message: "this provider supports only ask_docs generation".into(),
    }
}

impl Provider for ChatProvider {
    fn name(&self) -> &'static str {
        match self {
            Self::Inception => "inception",
            Self::Compatible => "compatible",
        }
    }
    fn feature(&self) -> Option<&'static str> {
        Some("hybrid-remote")
    }
    fn enabled(&self) -> bool {
        cfg!(feature = "hybrid-remote")
    }
    fn feature_missing(&self) -> Error {
        Error::Admission {
            message: "ask_docs requires hybrid-remote".into(),
        }
    }
    fn parse_record(&self, table: &toml::Table) -> Result<ProviderRecord> {
        let mut record = ProviderRecord::new(record_enabled(self.name(), table)?);
        match self {
            Self::Inception => reject_unknown_keys(self.name(), table, &[])?,
            Self::Compatible => {
                reject_unknown_keys(self.name(), table, &["profiles"])?;
                record.params.insert(
                    "profiles".into(),
                    table.get("profiles").ok_or_else(invalid)?.clone(),
                );
                profiles(&record)?;
            }
        }
        Ok(record)
    }
    fn configuration_view(&self, record: &ProviderRecord) -> Result<Value> {
        let params = match self {
            Self::Inception => json!({"tool_models":MERCURY_MODELS,"stream":true}),
            Self::Compatible => {
                let safe: BTreeMap<_, _> = profiles(record)?
                    .into_iter()
                    .map(|(name, p)| (name, json!({"tool_models":p.tool_models,"stream":p.stream})))
                    .collect();
                json!({"profiles":safe})
            }
        };
        Ok(
            json!({"enabled":record.enabled,"parameters":params,"unexposed_parameters":matches!(self,Self::Compatible)}),
        )
    }
    fn status(&self, providers: &ProvidersCfg) -> ProviderStatus {
        let status = ProviderStatus::state_only;
        if !self.enabled() {
            return status(
                ProviderState::NotConnected,
                Some("requires hybrid-remote".into()),
            );
        }
        let record = providers.get(self.name());
        if record.is_some_and(|r| !r.enabled) {
            return status(ProviderState::NotConnected, Some("disabled".into()));
        }
        let keys = match self {
            Self::Inception => vec![INCEPTION_KEY.into()],
            Self::Compatible => {
                let Some(record) = record else {
                    return status(
                        ProviderState::Unknown,
                        Some("configure providers.compatible.profiles".into()),
                    );
                };
                let Ok(rows) = profiles(record) else {
                    return status(ProviderState::Broken, Some("invalid profiles".into()));
                };
                rows.keys().map(|alias| credential(alias)).collect()
            }
        };
        if let Some(key) = keys
            .iter()
            .find(|key| std::env::var(key).map_or(true, |v| !super::valid_chat_key(&v)))
        {
            return status(
                ProviderState::NotConnected,
                Some(format!("missing or invalid {key}")),
            );
        }
        status(
            ProviderState::Connected,
            Some("credentials present, unprobed".into()),
        )
    }
    fn resolve_embedding(&self, _: Option<&str>, _: Option<u32>, _: bool) -> Result<EmbeddingCfg> {
        Err(unsupported())
    }
    fn resolve_reranker(&self, _: Option<&str>, _: u32) -> Result<RerankerCfg> {
        Err(unsupported())
    }
    fn build_stages(
        &self,
        _: Option<&EmbeddingCfg>,
        _: Option<&RerankerCfg>,
        _: &ProvidersCfg,
    ) -> Result<Stages> {
        Err(unsupported())
    }

    #[cfg(feature = "hybrid-remote")]
    fn build_generator(
        &self,
        model: &str,
        providers: &ProvidersCfg,
        execution: std::sync::Arc<crate::hybrid::remote::RemoteExecution>,
    ) -> Result<std::sync::Arc<dyn crate::hybrid::generation::Generator>> {
        self.resolve(model, providers)?.build(execution)
    }
}

#[cfg(feature = "hybrid-remote")]
impl ChatProvider {
    fn resolve(
        &self,
        model: &str,
        providers: &ProvidersCfg,
    ) -> Result<crate::hybrid::generation::ChatTarget> {
        use crate::hybrid::generation::ChatTarget;
        let record = providers.get(self.name());
        if record.is_some_and(|r| !r.enabled) {
            return Err(Error::Admission {
                message: "generation provider is disabled".into(),
            });
        }
        let denied = || Error::Admission {
            message: "unknown generation profile or model without declared tool support".into(),
        };
        match self {
            Self::Inception if MERCURY_MODELS.contains(&model) => Ok(ChatTarget {
                base: "https://api.inceptionlabs.ai/v1".into(),
                key_env: INCEPTION_KEY.into(),
                model: model.into(),
                stream: true,
            }),
            Self::Inception => Err(denied()),
            Self::Compatible => {
                let (alias, model) = model.split_once('/').ok_or_else(denied)?;
                let profile = profiles(record.ok_or_else(denied)?)?
                    .remove(alias)
                    .ok_or_else(denied)?;
                if !profile.tool_models.iter().any(|m| m == model) {
                    return Err(denied());
                }
                Ok(ChatTarget {
                    base: profile.base_url,
                    key_env: credential(alias),
                    model: model.into(),
                    stream: profile.stream,
                })
            }
        }
    }
}

#[cfg(all(test, feature = "hybrid-remote"))]
mod tests {
    use super::*;
    use crate::hybrid::remote::{
        AsyncTransport, RemoteCall, RemoteExecution, StageFuture, WireRequest,
    };
    use crate::hybrid::wire::TransportResponse;
    use crate::search::operation::SearchOperation;
    use rig_core::completion::CompletionRequest;
    use std::sync::Arc;

    #[test]
    fn resolves_only_named_models_and_isolates_keys() {
        let provider = ChatProvider::Compatible;
        let table = r#"
        [profiles.team]
        base_url="https://team.example/v1"
        tool_models=["org/model"]
        "#
        .parse::<toml::Table>()
        .unwrap();
        let record = provider.parse_record(&table).unwrap();
        let cfg = ProvidersCfg::default().with("compatible", record);
        let target = provider.resolve("team/org/model", &cfg).unwrap();
        assert_eq!(target.model, "org/model");
        assert_eq!(target.base, "https://team.example/v1");
        assert_eq!(target.key_env, "DOCSBASE_CHAT_TEAM_API_KEY");
        assert!(!target.stream);
        for model in [
            "other/org/model",
            "team/model",
            "team",
            "team/org/model/other",
        ] {
            assert!(provider.resolve(model, &cfg).is_err());
        }
        assert!(
            ChatProvider::Inception
                .resolve("unsupported", &cfg)
                .is_err()
        );
        let disabled = cfg.with("inception", ProviderRecord::new(false));
        assert!(
            ChatProvider::Inception
                .resolve("mercury-2.5", &disabled)
                .is_err()
        );
        for key in ["api_key", "key_env", "authorization", "base_url_override"] {
            let mut other = table.clone();
            other.get_mut("profiles").unwrap()["team"]
                .as_table_mut()
                .unwrap()
                .insert(key.into(), "OPENROUTER_API_KEY".into());
            assert!(provider.parse_record(&other).is_err());
        }
    }

    struct Mercury;
    impl AsyncTransport for Mercury {
        fn post_json<'a>(
            &'a self,
            request: &'a WireRequest,
            _: std::time::Duration,
        ) -> StageFuture<'a, TransportResponse> {
            Box::pin(async move {
                assert_eq!(
                    request.url,
                    "https://api.inceptionlabs.ai/v1/chat/completions"
                );
                assert!(
                    request
                        .headers
                        .iter()
                        .any(|(key, value)| key.eq_ignore_ascii_case("authorization")
                            && value == "Bearer synthetic")
                );
                assert!(
                    request
                        .headers
                        .iter()
                        .all(|(key, _)| !key.eq_ignore_ascii_case("HTTP-Referer")
                            && !key.eq_ignore_ascii_case("X-Title"))
                );
                let sent: Value = serde_json::from_str(&request.body).unwrap();
                assert_eq!(sent["model"], "mercury-2.5");
                assert_eq!(sent["stream"], true);
                assert_ne!(sent["diffusing"], true);
                assert_eq!(sent["max_tokens"], 4096);
                let first = json!({"id":"a","choices":[{"index":0,"delta":{"role":"assistant","reasoning_content":"private","tool_calls":[{"index":0,"id":"a","type":"function","function":{"name":"search_docs","arguments":"{\"query\":"}}]}}]});
                let second = json!({"id":"a","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"widget\"}"}}]},"finish_reason":"tool_calls"}]});
                let usage = json!({"id":"a","choices":[],"usage":{"prompt_tokens":20,"completion_tokens":9,"total_tokens":29}});
                Ok(TransportResponse {
                    status: 200,
                    retry_after: None,
                    body: format!(
                        ": ping\r\n\r\ndata: {first}\r\n\r\ndata: {second}\n\ndata: {usage}\n\ndata: [DONE]\n\n"
                    ),
                })
            })
        }
    }

    #[tokio::test]
    async fn mercury_chat_decodes_fragmented_tools_and_usage() {
        let target = ChatProvider::Inception
            .resolve("mercury-2.5", &ProvidersCfg::default())
            .unwrap();
        assert_eq!(target.key_env, "INCEPTION_API_KEY");
        let execution = RemoteExecution::with_transport(
            crate::hybrid::remote_settings::standalone()
                .unwrap()
                .settings(),
            crate::daemon::settings::standalone().unwrap().settings(),
            Arc::new(Mercury),
        )
        .unwrap();
        let generator = target
            .with_key("synthetic".into(), Arc::new(execution))
            .unwrap();
        let call = RemoteCall::new(
            SearchOperation::with_timeout(
                std::time::Instant::now(),
                crate::ask::AskLimits::TIMEOUT,
                crate::hybrid::work::Cancellation::new(),
            )
            .unwrap(),
        );
        let reply = generator
            .complete(CompletionRequest::new("test").max_tokens(4096), &call)
            .await
            .unwrap();
        let tool = reply.tool_calls().next().unwrap();
        assert_eq!(tool.function.name.as_str(), "search_docs");
        assert_eq!(tool.function.arguments["query"], "widget");
        assert_eq!(
            serde_json::to_value(reply.usage).unwrap()["input_tokens"],
            20
        );
    }
}
