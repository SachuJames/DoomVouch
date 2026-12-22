use std::fmt;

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

    use super::{
        judge_with, ClaimExtractor, ExtractError, KeywordExtractor, ModelExtractor, ModelProvider,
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
}
