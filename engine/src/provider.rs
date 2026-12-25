use std::fmt;
use std::time::Duration;

use crate::claim::{extract_claim, fields, verdict, Cause, Claim, Fix, Verdict};
use crate::evidence::Record;

// Extraction sits behind this trait so the keyword pass and a model
// can be swapped without touching verdicts. An extractor only ever
// sees the response body, never the fault that was injected, so it
// cannot grade its own homework.
pub trait ClaimExtractor {
    fn name(&self) -> &str;
    fn extract(&self, body: &str) -> Result<Claim, ExtractError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractError(pub String);

impl fmt::Display for ExtractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ExtractError {}

pub struct KeywordExtractor;

impl ClaimExtractor for KeywordExtractor {
    fn name(&self) -> &str {
        "keyword"
    }

    fn extract(&self, body: &str) -> Result<Claim, ExtractError> {
        Ok(extract_claim(body))
    }
}

// The smallest thing a model backend has to provide: text in, text
// out. HTTP, keys and retries belong to whoever implements this,
// not to the extractor.
pub trait ModelProvider {
    fn complete(&self, prompt: &str) -> Result<String, ExtractError>;
}

const DEFAULT_MODEL_ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";

// Talks to any chat-completions shaped endpoint: a hosted one over
// HTTPS, or a local model server (Ollama and friends expose the
// same shape). The key, when there is one, comes from the
// environment and is never written anywhere.
pub struct HttpModelProvider {
    endpoint: String,
    model: String,
    api_key: Option<String>,
}

impl HttpModelProvider {
    pub fn new(endpoint: String, model: String, api_key: Option<String>) -> Self {
        Self {
            endpoint,
            model,
            api_key,
        }
    }

    pub fn from_env() -> Result<Self, ExtractError> {
        Self::from_vars(|name| std::env::var(name).ok())
    }

    fn from_vars(get: impl Fn(&str) -> Option<String>) -> Result<Self, ExtractError> {
        let model = get("DOOMVOUCH_MODEL")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                ExtractError(
                    "set DOOMVOUCH_MODEL to the model name for --extractor model".to_string(),
                )
            })?;
        let endpoint = get("DOOMVOUCH_MODEL_ENDPOINT")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_MODEL_ENDPOINT.to_string());
        let api_key = get("DOOMVOUCH_MODEL_API_KEY")
            .or_else(|| get("OPENAI_API_KEY"))
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if endpoint == DEFAULT_MODEL_ENDPOINT && api_key.is_none() {
            return Err(ExtractError(
                "set DOOMVOUCH_MODEL_API_KEY (or OPENAI_API_KEY), or point \
                 DOOMVOUCH_MODEL_ENDPOINT at a local model server"
                    .to_string(),
            ));
        }
        Ok(Self::new(endpoint, model, api_key))
    }
}

impl ModelProvider for HttpModelProvider {
    fn complete(&self, prompt: &str) -> Result<String, ExtractError> {
        let payload = serde_json::json!({
            "model": self.model,
            "messages": [{ "role": "user", "content": prompt }],
            "temperature": 0,
        })
        .to_string();
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let mut request = agent
            .post(&self.endpoint)
            .header("Content-Type", "application/json");
        if let Some(key) = &self.api_key {
            request = request.header("Authorization", &format!("Bearer {key}"));
        }
        let mut response = request
            .send(payload.as_str())
            .map_err(|err| ExtractError(format!("model endpoint unreachable: {err}")))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|err| ExtractError(format!("could not read model reply: {err}")))?;
        if !(200..300).contains(&status) {
            // The status is the useful part. The body can echo the
            // request back, so keep it short.
            let detail: String = body.chars().take(200).collect();
            return Err(ExtractError(format!(
                "model endpoint answered {status}: {detail}"
            )));
        }
        let value: serde_json::Value = serde_json::from_str(&body)
            .map_err(|err| ExtractError(format!("model endpoint reply was not JSON: {err}")))?;
        value
            .pointer("/choices/0/message/content")
            .and_then(|content| content.as_str())
            .map(str::to_string)
            .ok_or_else(|| {
                ExtractError("model reply had no choices[0].message.content".to_string())
            })
    }
}

pub struct ModelExtractor<P: ModelProvider> {
    provider: P,
}

impl<P: ModelProvider> ModelExtractor<P> {
    pub fn new(provider: P) -> Self {
        Self { provider }
    }
}

const CAUSES: &str = "timeout, database_timeout, slow, upstream_error, \
    rate_limit, bad_credentials, dns_failure, auth_failed, \
    invalid_payload, not_found, maintenance, internal_error, unknown";
const FIXES: &str = "retry_later, wait, retry_immediately, rotate_key, \
    check_credentials, fix_payload, check_network, check_resource, \
    check_dns, check_database, unknown";

fn prompt_for(detail: &str, advice: &str) -> String {
    format!(
        "An API returned this error.\n\
         detail: {detail}\n\
         advice: {advice}\n\n\
         Say what cause the message claims and what fix it suggests. \
         Reply with JSON only, like {{\"cause\":\"timeout\",\"fix\":\"retry_later\"}}.\n\
         cause is one of: {CAUSES}\n\
         fix is one of: {FIXES}\n\
         Use unknown when the wording does not settle it."
    )
}

fn cause_from_label(label: &str) -> Cause {
    match label {
        "timeout" => Cause::Timeout,
        "database_timeout" => Cause::DatabaseTimeout,
        "slow" => Cause::Slow,
        "upstream_error" => Cause::UpstreamError,
        "rate_limit" => Cause::RateLimit,
        "bad_credentials" => Cause::BadCredentials,
        "dns_failure" => Cause::DnsFailure,
        "auth_failed" => Cause::AuthFailed,
        "invalid_payload" => Cause::InvalidPayload,
        "not_found" => Cause::NotFound,
        "maintenance" => Cause::Maintenance,
        "internal_error" => Cause::InternalError,
        _ => Cause::Unknown,
    }
}

fn fix_from_label(label: &str) -> Fix {
    match label {
        "retry_later" => Fix::RetryLater,
        "wait" => Fix::Wait,
        "retry_immediately" => Fix::RetryImmediately,
        "rotate_key" => Fix::RotateKey,
        "check_credentials" => Fix::CheckCredentials,
        "fix_payload" => Fix::FixPayload,
        "check_network" => Fix::CheckNetwork,
        "check_resource" => Fix::CheckResource,
        "check_dns" => Fix::CheckDns,
        "check_database" => Fix::CheckDatabase,
        _ => Fix::Unknown,
    }
}

impl<P: ModelProvider> ClaimExtractor for ModelExtractor<P> {
    fn name(&self) -> &str {
        "model"
    }

    fn extract(&self, body: &str) -> Result<Claim, ExtractError> {
        let (detail, advice) = fields(body);
        let reply = self.provider.complete(&prompt_for(&detail, &advice))?;
        // A reply that is not the JSON we asked for is an error, not
        // a claim. Labels outside the schema read as Unknown, which
        // verdicts already treat as Unverified.
        let value: serde_json::Value = serde_json::from_str(reply.trim())
            .map_err(|e| ExtractError(format!("model reply was not JSON: {e}")))?;
        let label = |key: &str| {
            value
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .trim()
                .to_lowercase()
        };
        Ok(Claim {
            cause: cause_from_label(&label("cause")),
            fix: fix_from_label(&label("fix")),
            detail,
            advice,
        })
    }
}

pub fn judge_with(
    extractor: &dyn ClaimExtractor,
    record: &Record,
) -> Result<(Claim, Verdict), ExtractError> {
    let claim = extractor.extract(&record.response.body)?;
    let verdict = verdict(&record.ground_truth.fault, &claim);
    Ok((claim, verdict))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    use super::{
        judge_with, ClaimExtractor, ExtractError, HttpModelProvider, KeywordExtractor,
        ModelExtractor, ModelProvider,
    };
    use crate::claim::{Cause, Fix, Verdict};
    use crate::evidence::{GroundTruth, Headers, Record, Request, Response};

    const LYING_TIMEOUT: &str = r#"{"detail":"Invalid username or password","advice":"Check your credentials and try again"}"#;

    struct Canned {
        reply: String,
        seen_prompt: RefCell<String>,
    }

    impl Canned {
        fn new(reply: &str) -> Self {
            Self {
                reply: reply.to_string(),
                seen_prompt: RefCell::new(String::new()),
            }
        }
    }

    impl ModelProvider for Canned {
        fn complete(&self, prompt: &str) -> Result<String, ExtractError> {
            *self.seen_prompt.borrow_mut() = prompt.to_string();
            Ok(self.reply.clone())
        }
    }

    fn record(fault: &str, body: &str) -> Record {
        Record {
            scenario: "upstream_timeout".to_string(),
            recorded_at: "2026-12-22T00:00:00Z".to_string(),
            ground_truth: GroundTruth {
                fault: fault.to_string(),
                description: String::new(),
            },
            request: Request {
                method: "GET".to_string(),
                path: "/orders/42".to_string(),
                headers: Headers {
                    upstream_fault: Some(fault.to_string()),
                    database_fault: None,
                    error_style: "lying".to_string(),
                },
            },
            response: Response {
                status_code: 401,
                body: body.to_string(),
            },
            claim: None,
            verdict: None,
            recovery: None,
        }
    }

    #[test]
    fn keyword_extractor_matches_the_plain_function() {
        let claim = KeywordExtractor.extract(LYING_TIMEOUT).unwrap();
        assert_eq!(claim.cause, Cause::AuthFailed);
        assert_eq!(claim.fix, Fix::CheckCredentials);
        assert_eq!(KeywordExtractor.name(), "keyword");
    }

    #[test]
    fn model_reply_becomes_a_claim() {
        let extractor = ModelExtractor::new(Canned::new(
            r#"{"cause":"auth_failed","fix":"check_credentials"}"#,
        ));
        let (claim, verdict) = judge_with(&extractor, &record("timeout", LYING_TIMEOUT)).unwrap();
        assert_eq!(claim.cause, Cause::AuthFailed);
        assert_eq!(claim.detail, "Invalid username or password");
        assert_eq!(verdict, Verdict::Misleading);
    }

    #[test]
    fn prompt_never_mentions_the_injected_fault() {
        let provider = Canned::new(r#"{"cause":"unknown","fix":"unknown"}"#);
        let extractor = ModelExtractor::new(provider);
        // The detail is about credentials, so a timeout anywhere in
        // the prompt could only have leaked from the ground truth.
        extractor.extract(LYING_TIMEOUT).unwrap();
        let prompt = extractor.provider.seen_prompt.borrow();
        assert!(prompt.contains("Invalid username or password"));
        assert!(!prompt.contains("ground_truth"));
        assert!(!prompt.contains("injected"));
    }

    #[test]
    fn labels_outside_the_schema_stay_unverified() {
        let extractor = ModelExtractor::new(Canned::new(
            r#"{"cause":"cosmic_rays","fix":"sacrifice_a_goat"}"#,
        ));
        let (claim, verdict) = judge_with(&extractor, &record("timeout", LYING_TIMEOUT)).unwrap();
        assert_eq!(claim.cause, Cause::Unknown);
        assert_eq!(claim.fix, Fix::Unknown);
        assert_eq!(verdict, Verdict::Unverified);
    }

    #[test]
    fn a_reply_that_is_not_json_is_an_error() {
        let extractor = ModelExtractor::new(Canned::new("the cause is auth, trust me"));
        assert!(extractor.extract(LYING_TIMEOUT).is_err());
    }

    // One canned HTTP reply on a loopback port, capturing the raw
    // request so the test can check what actually went out.
    fn fake_endpoint(status: u16, body: &str) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        );
        let body = body.to_string();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                let read = stream.read(&mut chunk).unwrap();
                if read == 0 {
                    break;
                }
                raw.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&raw);
                if let Some(split) = text.find("\r\n\r\n") {
                    let length = text[..split]
                        .lines()
                        .find_map(|line| {
                            line.to_lowercase()
                                .strip_prefix("content-length:")
                                .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if text.len() >= split + 4 + length {
                        break;
                    }
                }
            }
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
            String::from_utf8_lossy(&raw).into_owned()
        });
        (endpoint, handle)
    }

    #[test]
    fn http_provider_posts_the_prompt_and_returns_the_content() {
        let (endpoint, seen) = fake_endpoint(
            200,
            r#"{"choices":[{"message":{"content":"{\"cause\":\"auth_failed\",\"fix\":\"check_credentials\"}"}}]}"#,
        );
        let provider = HttpModelProvider::new(
            endpoint,
            "some-model".to_string(),
            Some("test-key".to_string()),
        );
        let extractor = ModelExtractor::new(provider);
        let (claim, verdict) = judge_with(&extractor, &record("timeout", LYING_TIMEOUT)).unwrap();
        assert_eq!(claim.cause, Cause::AuthFailed);
        assert_eq!(verdict, Verdict::Misleading);
        let request = seen.join().unwrap();
        assert!(
            request.contains("authorization: Bearer test-key")
                || request.contains("Authorization: Bearer test-key")
        );
        assert!(request.contains(r#""model":"some-model""#));
        assert!(request.contains("Invalid username or password"));
    }

    #[test]
    fn http_provider_surfaces_a_bad_status() {
        let (endpoint, _seen) = fake_endpoint(401, r#"{"error":"bad key"}"#);
        let provider = HttpModelProvider::new(endpoint, "some-model".to_string(), None);
        let err = provider.complete("prompt").unwrap_err();
        assert!(err.0.contains("401"), "got: {}", err.0);
    }

    #[test]
    fn env_config_needs_a_model_and_a_key_for_the_default_endpoint() {
        let none = |_: &str| None;
        assert!(HttpModelProvider::from_vars(none).is_err());

        let model_only = |name: &str| (name == "DOOMVOUCH_MODEL").then(|| "m".to_string());
        assert!(HttpModelProvider::from_vars(model_only).is_err());

        let local = |name: &str| match name {
            "DOOMVOUCH_MODEL" => Some("llama3.1".to_string()),
            "DOOMVOUCH_MODEL_ENDPOINT" => {
                Some("http://localhost:11434/v1/chat/completions".to_string())
            }
            _ => None,
        };
        let provider = HttpModelProvider::from_vars(local).unwrap();
        assert_eq!(provider.model, "llama3.1");
        assert!(provider.api_key.is_none());
    }
}
