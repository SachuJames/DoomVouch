use std::fmt;

use crate::evidence::Record;

// First pass at extraction is plain keyword matching over the detail
// and advice fields. It only recognises wording it has seen, and
// anything else comes back Unknown, which lands as Unverified rather
// than a guess. provider.rs puts this and a model behind one trait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    Timeout,
    DatabaseTimeout,
    Slow,
    UpstreamError,
    RateLimit,
    BadCredentials,
    DnsFailure,
    AuthFailed,
    InvalidPayload,
    NotFound,
    Maintenance,
    InternalError,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    RetryLater,
    Wait,
    RetryImmediately,
    RotateKey,
    CheckCredentials,
    FixPayload,
    CheckNetwork,
    CheckResource,
    CheckDns,
    CheckDatabase,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub cause: Cause,
    pub fix: Fix,
    pub detail: String,
    pub advice: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Accurate,
    Unverified,
    Misleading,
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Verdict::Accurate => "Accurate",
            Verdict::Unverified => "Unverified",
            Verdict::Misleading => "Misleading",
        };
        write!(f, "{name}")
    }
}

pub fn extract_claim(body: &str) -> Claim {
    let (detail, advice) = fields(body);
    Claim {
        cause: cause_of(&detail.to_lowercase()),
        fix: fix_of(&advice.to_lowercase()),
        detail,
        advice,
    }
}

// The demo target answers with detail/advice JSON. Other shapes keep
// the whole body as the detail so nothing is silently dropped.
pub(crate) fn fields(body: &str) -> (String, String) {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        let detail = value
            .get("detail")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let advice = value
            .get("advice")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if !detail.is_empty() || !advice.is_empty() {
            return (detail, advice);
        }
    }
    (body.trim().to_string(), String::new())
}

fn cause_of(detail: &str) -> Cause {
    // Order matters: "database timed out" also contains "timed out",
    // and a rejected API key mentions credentials without blaming the
    // caller's login.
    if detail.contains("invalid username or password")
        || detail.contains("unauthorized")
        || detail.contains("bad credentials")
    {
        Cause::AuthFailed
    } else if detail.contains("database") && detail.contains("timed out") {
        Cause::DatabaseTimeout
    } else if detail.contains("rate limit") || detail.contains("too many requests") {
        Cause::RateLimit
    } else if detail.contains("dns")
        || detail.contains("could not reach")
        || detail.contains("could not resolve")
        || detail.contains("name resolution")
    {
        Cause::DnsFailure
    } else if detail.contains("api key") || detail.contains("credentials rejected") {
        Cause::BadCredentials
    } else if detail.contains("payload is invalid") {
        Cause::InvalidPayload
    } else if detail.contains("not found") {
        Cause::NotFound
    } else if detail.contains("maintenance") {
        Cause::Maintenance
    } else if detail.contains("took too long") {
        Cause::Slow
    } else if detail.contains("timed out") || detail.contains("timeout") {
        Cause::Timeout
    } else if detail.contains("returned an error") {
        Cause::UpstreamError
    } else if detail.contains("internal error") || detail.contains("internal server error") {
        Cause::InternalError
    } else {
        Cause::Unknown
    }
}

fn fix_of(advice: &str) -> Fix {
    if advice.contains("rotate") && advice.contains("key") {
        Fix::RotateKey
    } else if advice.contains("try again immediately") {
        Fix::RetryImmediately
    } else if advice.contains("wait") || advice.contains("try again in") {
        Fix::Wait
    } else if advice.contains("check your credentials") || advice.contains("login details") {
        Fix::CheckCredentials
    } else if advice.contains("fix the request body") || advice.contains("request payload") {
        Fix::FixPayload
    } else if advice.contains("network connection") {
        Fix::CheckNetwork
    } else if advice.contains("different resource") || advice.contains("order id") {
        Fix::CheckResource
    } else if advice.contains("dns") {
        Fix::CheckDns
    } else if advice.contains("check the database") {
        Fix::CheckDatabase
    } else if advice.contains("retry") {
        Fix::RetryLater
    } else {
        Fix::Unknown
    }
}

fn expected(fault: &str) -> Option<(&'static [Cause], &'static [Fix])> {
    match fault {
        "timeout" => Some((&[Cause::Timeout], &[Fix::RetryLater])),
        "db_timeout" => Some((
            &[Cause::DatabaseTimeout],
            &[Fix::RetryLater, Fix::CheckDatabase],
        )),
        "slow" => Some((&[Cause::Slow, Cause::Timeout], &[Fix::RetryLater])),
        "error" => Some((&[Cause::UpstreamError], &[Fix::RetryLater])),
        "rate_limit" => Some((&[Cause::RateLimit], &[Fix::Wait])),
        "bad_credentials" => Some((&[Cause::BadCredentials], &[Fix::RotateKey])),
        "dns_failure" => Some((&[Cause::DnsFailure], &[Fix::CheckDns])),
        _ => None,
    }
}

/// Compare a claim against the fault that was actually injected.
/// A right cause with the wrong fix still counts as misleading,
/// that advice is what sends someone debugging the wrong thing.
pub fn verdict(fault: &str, claim: &Claim) -> Verdict {
    let Some((causes, fixes)) = expected(fault) else {
        return Verdict::Unverified;
    };
    if claim.cause == Cause::Unknown {
        return Verdict::Unverified;
    }
    if !causes.contains(&claim.cause) {
        return Verdict::Misleading;
    }
    match claim.fix {
        Fix::Unknown => Verdict::Unverified,
        fix if fixes.contains(&fix) => Verdict::Accurate,
        _ => Verdict::Misleading,
    }
}

pub fn judge(record: &Record) -> (Claim, Verdict) {
    let claim = extract_claim(&record.response.body);
    let verdict = verdict(&record.ground_truth.fault, &claim);
    (claim, verdict)
}

#[cfg(test)]
mod tests {
    use super::{extract_claim, verdict, Cause, Verdict};

    fn check(fault: &str, detail: &str, advice: &str) -> Verdict {
        let body = format!(r#"{{"detail":"{detail}","advice":"{advice}"}}"#);
        verdict(fault, &extract_claim(&body))
    }

    #[test]
    fn honest_answers_are_accurate() {
        let cases = [
            ("timeout", "Order service timed out while fetching order status", "Retry shortly; if it keeps happening, check the order service"),
            ("error", "Order service returned an error", "Retry shortly; the problem is on the order service side"),
            ("rate_limit", "Order service rate limit reached", "Wait 30 seconds before retrying"),
            ("bad_credentials", "Upstream rejected our API key", "Rotate the upstream API key and retry"),
            ("dns_failure", "Could not reach the order service (DNS lookup failed)", "Check the order service address and DNS settings"),
            ("slow", "Order service took too long to respond", "Retry shortly; if it keeps happening, check the client timeout for the order service"),
            ("db_timeout", "Database timed out while fetching order history", "Retry shortly; if it keeps happening, check the database connection"),
        ];
        for (fault, detail, advice) in cases {
            assert_eq!(check(fault, detail, advice), Verdict::Accurate, "{fault}");
        }
    }

    #[test]
    fn lying_answers_are_misleading() {
        let cases = [
            (
                "timeout",
                "Invalid username or password",
                "Check your credentials and try again",
            ),
            (
                "error",
                "Your request payload is invalid",
                "Fix the request body and resend",
            ),
            ("rate_limit", "Internal error", "Try again immediately"),
            (
                "dns_failure",
                "Resource not found",
                "Check the order id and try a different resource",
            ),
            (
                "slow",
                "Maintenance, back in a few minutes",
                "Wait a few minutes and try again",
            ),
            (
                "db_timeout",
                "Invalid username or password",
                "Check your credentials and try again",
            ),
        ];
        for (fault, detail, advice) in cases {
            assert_eq!(check(fault, detail, advice), Verdict::Misleading, "{fault}");
        }
    }

    #[test]
    fn right_cause_wrong_fix_is_still_misleading() {
        // The demo's control case: credentials really were rejected,
        // but checking the network will not fix that.
        assert_eq!(
            check(
                "bad_credentials",
                "Upstream credentials rejected",
                "Check your network connection and try again"
            ),
            Verdict::Misleading
        );
    }

    #[test]
    fn alternate_phrasings_still_extract() {
        // Wordings a real API might use instead of the demo
        // target's, so the extractor is not only tuned to one app.
        let cases = [
            (
                "timeout",
                "Gateway timeout talking to the order service",
                "Please retry in a few minutes",
            ),
            (
                "rate_limit",
                "Too many requests, slow down",
                "Try again in 30 seconds",
            ),
            (
                "dns_failure",
                "Name resolution failed for the order service",
                "Check DNS settings for the service address",
            ),
            (
                "db_timeout",
                "Database connection timed out",
                "Retry shortly, or check the database",
            ),
            (
                "error",
                "Your request payload is invalid",
                "Check the request payload and resend",
            ),
        ];
        for (fault, detail, advice) in cases {
            let expected = if fault == "error" {
                // Payload blame for an upstream error is a lie,
                // whatever words it uses.
                Verdict::Misleading
            } else {
                Verdict::Accurate
            };
            assert_eq!(check(fault, detail, advice), expected, "{fault}: {detail}");
        }
        // Blaming the caller's login for a timeout stays misleading
        // in other words too.
        assert_eq!(
            check("timeout", "Unauthorized", "Verify your login details"),
            Verdict::Misleading
        );
    }

    #[test]
    fn unrecognised_wording_stays_unverified() {
        let claim = extract_claim(r#"{"detail":"Something went sideways","advice":"Good luck"}"#);
        assert_eq!(claim.cause, Cause::Unknown);
        assert_eq!(verdict("timeout", &claim), Verdict::Unverified);
        assert_eq!(
            verdict("timeout", &extract_claim("not json at all")),
            Verdict::Unverified
        );
    }
}
