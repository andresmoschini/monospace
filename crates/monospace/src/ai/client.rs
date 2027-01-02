//! Wire contract, synchronous HTTP transport, and single-round repair pipeline for the Studio
//! Worker AI endpoint (`POST /api/generate`).
//!
//! - Production runs use [`UreqTransport`] backed by a single reused `ureq::Agent` (`rustls` /
//!   `aws-lc-rs`, no `gzip`, 35-second global timeout, `MONOSPACE_AI_URL` override).
//! - Unit and integration tests inject `MockAiTransport` so `cargo xtask check` makes zero network
//!   calls.
//! - The response envelope reads `candidate` and intentionally ignores `telemetry`/`effort` fields
//!   so server-side telemetry additions or enum changes never break the client.

use std::time::Duration;

use monospace_core::GlyphCatalog;
use serde::{Deserialize, Serialize};

use crate::ai::validate::{CandidateValidation, validate_candidate};
use crate::ai::{GeneratedDiagram, GenerationProfile};

/// Default Studio Worker endpoint for AI diagram generation.
pub(crate) const DEFAULT_AI_URL: &str =
    "https://monospace-studio.andresmoschini.workers.dev/api/generate";

/// Environment variable that overrides [`DEFAULT_AI_URL`].
pub(crate) const AI_URL_ENV: &str = "MONOSPACE_AI_URL";

/// Maximum prompt length in Unicode scalar values.
pub(crate) const MAX_PROMPT_LENGTH: usize = 1_000;

/// Maximum serialized `currentDiagram` length sent in `Modify` mode.
pub(crate) const MAX_CURRENT_DIAGRAM_LENGTH: usize = 20_000;

/// Maximum `repair.candidate` length sent on an automatic repair round.
pub(crate) const MAX_REPAIR_CANDIDATE_LENGTH: usize = 20_000;

/// Maximum `repair.error` length sent on an automatic repair round.
pub(crate) const MAX_REPAIR_ERROR_LENGTH: usize = 2_000;

/// Total HTTP timeout budget per request to the Studio Worker.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(35);

/// Context sent on the automatic repair round after a candidate fails client validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct RepairPayload {
    pub(crate) candidate: String,
    pub(crate) error: String,
}

/// Request body serialized to `POST /api/generate`.
///
/// Carries no `occupied` field because `Add below` is out of scope for the TUI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GenerateRequest {
    pub(crate) prompt: String,
    pub(crate) profile: GenerationProfile,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) repair: Option<RepairPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) current_diagram: Option<String>,
}

/// Raw `200 OK` JSON envelope returned by `POST /api/generate`.
///
/// Extra server fields such as `telemetry` and `effort` are intentionally ignored.
#[derive(Debug, Deserialize)]
pub(crate) struct GenerateResponseBody {
    pub(crate) candidate: String,
}

/// Raw error JSON envelope returned on non-2xx responses from `POST /api/generate`.
#[derive(Debug, Deserialize)]
pub(crate) struct ErrorResponseBody {
    pub(crate) error: Option<String>,
}

/// Raw HTTP status and UTF-8 body returned by the AI transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransportResponse {
    pub(crate) status: u16,
    pub(crate) body: String,
}

/// Transport-level failure before receiving an HTTP response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TransportError {
    /// Request exceeded the configured timeout budget.
    Timeout,
    /// Service could not be reached or the transfer failed, preserving the underlying error text.
    Unreachable(String),
}

/// Abstract synchronous transport for `POST /api/generate`.
pub(crate) trait AiTransport: Send + Sync {
    /// Sends `request` as JSON with `Content-Type: application/json` and returns the raw HTTP
    /// response (including non-2xx statuses).
    fn post_generate(&self, request: &GenerateRequest)
    -> Result<TransportResponse, TransportError>;
}

/// Production HTTP transport over a single reused `ureq::Agent` (`rustls` / `aws-lc-rs`, no
/// `gzip`).
#[derive(Debug, Clone)]
pub(crate) struct UreqTransport {
    url: String,
    #[cfg(test)]
    timeout: Duration,
    agent: ureq::Agent,
}

impl UreqTransport {
    /// Builds a transport pointing at `MONOSPACE_AI_URL` when set and non-empty, or
    /// [`DEFAULT_AI_URL`] otherwise, with a single reused `ureq::Agent` configured with
    /// [`REQUEST_TIMEOUT`].
    #[must_use]
    pub(crate) fn from_env() -> Self {
        let url = resolve_url(std::env::var(AI_URL_ENV).ok().as_deref());
        let timeout = REQUEST_TIMEOUT;
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .build();
        Self {
            url,
            #[cfg(test)]
            timeout,
            agent: config.into(),
        }
    }
}

fn resolve_url(override_url: Option<&str>) -> String {
    match override_url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => custom.to_owned(),
        None => DEFAULT_AI_URL.to_owned(),
    }
}

fn map_ureq_error(error: &ureq::Error) -> TransportError {
    match error {
        ureq::Error::Timeout(_) => TransportError::Timeout,
        other => TransportError::Unreachable(other.to_string()),
    }
}

impl AiTransport for UreqTransport {
    fn post_generate(
        &self,
        request: &GenerateRequest,
    ) -> Result<TransportResponse, TransportError> {
        let payload = serde_json::to_string(request)
            .map_err(|error| TransportError::Unreachable(error.to_string()))?;

        let mut response = self
            .agent
            .post(&self.url)
            .header("Content-Type", "application/json")
            .send(payload.as_str())
            .map_err(|error| map_ureq_error(&error))?;

        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|error| map_ureq_error(&error))?;

        Ok(TransportResponse { status, body })
    }
}

/// Truncates `text` to at most `max_chars` Unicode scalar values without splitting UTF-8 bytes.
fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Executes one HTTP request against `transport` and validates the JSON response envelope.
fn request_candidate(
    request: &GenerateRequest,
    transport: &dyn AiTransport,
) -> Result<String, String> {
    let response = transport
        .post_generate(request)
        .map_err(|error| match error {
            TransportError::Timeout => {
                "Generation timed out after 35 seconds. Please try again.".to_owned()
            }
            TransportError::Unreachable(detail) => {
                let detail = detail.trim();
                if detail.is_empty() {
                    "Generation failed: could not reach the generation service.".to_owned()
                } else {
                    format!("Generation failed: could not reach the generation service ({detail}).")
                }
            }
        })?;

    if !(200..300).contains(&response.status) {
        let server_error = serde_json::from_str::<ErrorResponseBody>(&response.body)
            .ok()
            .and_then(|body| body.error)
            .filter(|msg| !msg.trim().is_empty());

        return Err(server_error.unwrap_or_else(|| match response.status {
            429 => "Rate limit exceeded (HTTP 429). Please wait and try again.".to_owned(),
            502 => "Generation service error (HTTP 502). Please try again.".to_owned(),
            504 => "Generation timed out on the server (HTTP 504). Please try again.".to_owned(),
            status => format!("Generation failed with status {status}."),
        }));
    }

    let body = serde_json::from_str::<GenerateResponseBody>(&response.body)
        .map_err(|_| "Generation failed: the server returned an invalid response.".to_owned())?;

    Ok(body.candidate)
}

/// Validates inputs, requests a candidate from `transport`, runs client validation against
/// `catalog`, and performs at most one automatic repair round when the initial candidate is
/// refused.
pub(crate) fn generate_diagram(
    prompt: &str,
    profile: GenerationProfile,
    current_diagram: Option<&str>,
    transport: &dyn AiTransport,
    catalog: &GlyphCatalog,
) -> Result<GeneratedDiagram, String> {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return Err("Please enter a prompt.".to_owned());
    }
    if trimmed.chars().count() > MAX_PROMPT_LENGTH {
        return Err(format!(
            "Prompt must be at most {MAX_PROMPT_LENGTH} characters."
        ));
    }

    let current_diagram = match current_diagram {
        Some(serialized) => {
            if serialized.is_empty() {
                return Err("Current diagram is empty.".to_owned());
            }
            if serialized.chars().count() > MAX_CURRENT_DIAGRAM_LENGTH {
                return Err(format!(
                    "Current diagram exceeds the {MAX_CURRENT_DIAGRAM_LENGTH}-character limit for AI modification."
                ));
            }
            Some(serialized.to_owned())
        }
        None => None,
    };

    let first_request = GenerateRequest {
        prompt: trimmed.to_owned(),
        profile,
        repair: None,
        current_diagram: current_diagram.clone(),
    };

    let first_candidate = request_candidate(&first_request, transport)?;
    let (refused_candidate, first_error) = match validate_candidate(&first_candidate, catalog) {
        CandidateValidation::Accepted { diagram } => return Ok(GeneratedDiagram { diagram }),
        CandidateValidation::Refused {
            refused_candidate,
            error,
        } => (refused_candidate, error),
    };

    let repair_request = GenerateRequest {
        prompt: trimmed.to_owned(),
        profile,
        repair: Some(RepairPayload {
            candidate: truncate_chars(&refused_candidate, MAX_REPAIR_CANDIDATE_LENGTH),
            error: truncate_chars(&first_error, MAX_REPAIR_ERROR_LENGTH),
        }),
        current_diagram,
    };

    let repaired_candidate = request_candidate(&repair_request, transport)?;
    match validate_candidate(&repaired_candidate, catalog) {
        CandidateValidation::Accepted { diagram } => Ok(GeneratedDiagram { diagram }),
        CandidateValidation::Refused { error, .. } => Err(error),
    }
}

#[cfg(test)]
type MockResponder =
    Box<dyn Fn(&GenerateRequest) -> Result<TransportResponse, TransportError> + Send + Sync>;

/// Deterministic offline transport for unit and integration tests.
#[cfg(test)]
pub(crate) struct MockAiTransport {
    responder: MockResponder,
    recorded: std::sync::Mutex<Vec<GenerateRequest>>,
}

#[cfg(test)]
impl MockAiTransport {
    /// Builds a mock transport that returns scripted responses in FIFO order.
    pub(crate) fn from_responses(
        mut responses: Vec<Result<TransportResponse, TransportError>>,
    ) -> Self {
        responses.reverse();
        let queue = std::sync::Mutex::new(responses);
        Self::from_fn(move |_| {
            queue
                .lock()
                .expect("mock response queue lock")
                .pop()
                .expect("mock transport received more requests than scripted responses")
        })
    }

    /// Builds a mock transport backed by a custom responder closure.
    pub(crate) fn from_fn<F>(responder: F) -> Self
    where
        F: Fn(&GenerateRequest) -> Result<TransportResponse, TransportError>
            + Send
            + Sync
            + 'static,
    {
        Self {
            responder: Box::new(responder),
            recorded: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// Builds an offline mock transport that always fails without touching the network.
    pub(crate) fn failing() -> Self {
        Self::from_fn(|_| {
            Err(TransportError::Unreachable(
                "offline test transport".to_owned(),
            ))
        })
    }

    /// Returns a snapshot of every [`GenerateRequest`] received so far.
    pub(crate) fn requests(&self) -> Vec<GenerateRequest> {
        self.recorded
            .lock()
            .expect("mock recorded requests lock")
            .clone()
    }
}

#[cfg(test)]
impl AiTransport for MockAiTransport {
    fn post_generate(
        &self,
        request: &GenerateRequest,
    ) -> Result<TransportResponse, TransportError> {
        self.recorded
            .lock()
            .expect("mock recorded requests lock")
            .push(request.clone());
        (self.responder)(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_BOX: &str = r#"{"next_id":2,"shapes":[{"kind":"box","id":1,"at":{"x":1,"y":1},"size":{"width":6,"height":3},"stroke":"light","text":"API"}]}"#;
    const VALID_BOX_WITH_NULLS: &str = r#"{"next_id":1,"shapes":[{"kind":"box","id":4,"at":{"x":1,"y":1},"size":{"width":6,"height":3},"stroke":"light","fill":null,"text":"API"}]}"#;
    const INVALID_STROKE_BOX: &str = r#"{"next_id":1,"shapes":[{"kind":"box","id":1,"at":{"x":0,"y":0},"size":{"width":4,"height":3},"stroke":"light-heavy","fill":null}]}"#;

    fn ok_response(candidate: &str) -> TransportResponse {
        TransportResponse {
            status: 200,
            body: serde_json::json!({
                "candidate": candidate,
                "telemetry": {
                    "model": "future-model",
                    "latencyMs": 1234.0,
                    "profile": "future-profile",
                    "effort": "high"
                }
            })
            .to_string(),
        }
    }

    #[test]
    fn resolve_url_uses_default_when_missing_or_blank_and_respects_override() {
        assert_eq!(resolve_url(None), DEFAULT_AI_URL);
        assert_eq!(resolve_url(Some("")), DEFAULT_AI_URL);
        assert_eq!(resolve_url(Some("   ")), DEFAULT_AI_URL);
        assert_eq!(
            resolve_url(Some("  http://localhost:8787/api/generate  ")),
            "http://localhost:8787/api/generate"
        );
    }

    #[test]
    fn from_env_sets_35_second_timeout() {
        let transport = UreqTransport::from_env();
        assert_eq!(transport.timeout, Duration::from_secs(35));
    }

    #[test]
    fn generate_request_serializes_without_occupied_and_omits_absent_optionals() {
        let replace = GenerateRequest {
            prompt: "draw a box".to_owned(),
            profile: GenerationProfile::LunaMedium,
            repair: None,
            current_diagram: None,
        };
        let value = serde_json::to_value(&replace).expect("serializes");
        assert_eq!(
            value,
            serde_json::json!({
                "prompt": "draw a box",
                "profile": "luna-medium",
            })
        );
        assert!(value.get("occupied").is_none());
        assert!(value.get("currentDiagram").is_none());
        assert!(value.get("repair").is_none());

        let modify = GenerateRequest {
            prompt: "add a database".to_owned(),
            profile: GenerationProfile::MiniLow,
            repair: Some(RepairPayload {
                candidate: "{}".to_owned(),
                error: "bad".to_owned(),
            }),
            current_diagram: Some("{\"next_id\":1,\"shapes\":[]}".to_owned()),
        };
        let value = serde_json::to_value(&modify).expect("serializes");
        assert_eq!(
            value,
            serde_json::json!({
                "prompt": "add a database",
                "profile": "mini-low",
                "repair": { "candidate": "{}", "error": "bad" },
                "currentDiagram": "{\"next_id\":1,\"shapes\":[]}",
            })
        );
        assert!(value.get("occupied").is_none());
    }

    #[test]
    fn replace_mode_succeeds_ignoring_unknown_telemetry_and_normalizing_candidate() {
        let transport =
            MockAiTransport::from_responses(vec![Ok(ok_response(VALID_BOX_WITH_NULLS))]);
        let catalog = monospace_glyph_sets::all();

        let generated = generate_diagram(
            "  draw an API box  ",
            GenerationProfile::LunaMedium,
            None,
            &transport,
            &catalog,
        )
        .expect("generation should succeed even with unknown telemetry/effort values");

        assert_eq!(generated.diagram.shape_count(), 1);

        let requests = transport.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].prompt, "draw an API box");
        assert_eq!(requests[0].profile, GenerationProfile::LunaMedium);
        assert!(requests[0].current_diagram.is_none());
        assert!(requests[0].repair.is_none());
    }

    #[test]
    fn modify_mode_includes_current_diagram_and_performs_single_repair_round() {
        let transport = MockAiTransport::from_responses(vec![
            Ok(ok_response(INVALID_STROKE_BOX)),
            Ok(ok_response(VALID_BOX)),
        ]);
        let catalog = monospace_glyph_sets::all();

        let generated = generate_diagram(
            "rename box",
            GenerationProfile::MiniLow,
            Some(VALID_BOX),
            &transport,
            &catalog,
        )
        .expect("repair round should succeed");

        assert_eq!(generated.diagram.shape_count(), 1);

        let requests = transport.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].current_diagram.as_deref(), Some(VALID_BOX));
        assert!(requests[0].repair.is_none());

        assert_eq!(requests[1].current_diagram.as_deref(), Some(VALID_BOX));
        let repair = requests[1]
            .repair
            .as_ref()
            .expect("second request carries repair");
        assert!(repair.error.contains("non-standalone stroke"));
        assert!(!repair.candidate.contains("null"));
        assert!(repair.candidate.contains("\"next_id\":2"));
    }

    #[test]
    fn stops_after_at_most_one_repair_round_when_repaired_candidate_also_fails() {
        let transport = MockAiTransport::from_responses(vec![
            Ok(ok_response(INVALID_STROKE_BOX)),
            Ok(ok_response(INVALID_STROKE_BOX)),
        ]);
        let catalog = monospace_glyph_sets::all();

        let error = generate_diagram(
            "draw something",
            GenerationProfile::LunaLow,
            None,
            &transport,
            &catalog,
        )
        .expect_err("second failure must stop without a third request");

        assert!(error.contains("non-standalone stroke"));
        assert_eq!(transport.requests().len(), 2);
    }

    #[test]
    fn caps_repair_candidate_and_error_lengths_before_resending() {
        let huge_invalid = "x".repeat(MAX_REPAIR_CANDIDATE_LENGTH + 500);
        let transport = MockAiTransport::from_responses(vec![
            Ok(ok_response(&huge_invalid)),
            Ok(ok_response(VALID_BOX)),
        ]);
        let catalog = monospace_glyph_sets::all();

        let _ = generate_diagram(
            "draw box",
            GenerationProfile::LunaMedium,
            None,
            &transport,
            &catalog,
        )
        .expect("repaired candidate succeeds");

        let requests = transport.requests();
        let repair = requests[1].repair.as_ref().expect("repair payload present");
        assert_eq!(
            repair.candidate.chars().count(),
            MAX_REPAIR_CANDIDATE_LENGTH
        );
        assert!(repair.error.chars().count() <= MAX_REPAIR_ERROR_LENGTH);
    }

    #[test]
    fn rejects_empty_or_oversized_prompt_and_oversized_current_diagram_before_transport() {
        let transport = MockAiTransport::from_responses(vec![]);
        let catalog = monospace_glyph_sets::all();

        let empty = generate_diagram(
            "   \n\t ",
            GenerationProfile::LunaMedium,
            None,
            &transport,
            &catalog,
        )
        .expect_err("empty prompt rejected");
        assert!(empty.contains("prompt"));

        let huge_prompt = "a".repeat(MAX_PROMPT_LENGTH + 1);
        let too_long = generate_diagram(
            &huge_prompt,
            GenerationProfile::LunaMedium,
            None,
            &transport,
            &catalog,
        )
        .expect_err("oversized prompt rejected");
        assert!(too_long.contains("1000"));

        let huge_diagram = "x".repeat(MAX_CURRENT_DIAGRAM_LENGTH + 1);
        let too_big = generate_diagram(
            "edit",
            GenerationProfile::LunaMedium,
            Some(&huge_diagram),
            &transport,
            &catalog,
        )
        .expect_err("oversized currentDiagram rejected");
        assert!(too_big.contains("20000"));

        assert_eq!(transport.requests().len(), 0);
    }

    #[test]
    fn maps_http_error_statuses_invalid_envelopes_timeout_and_preserves_unreachable_detail() {
        let catalog = monospace_glyph_sets::all();

        // Server-provided JSON error message is surfaced verbatim.
        let t_429 = MockAiTransport::from_responses(vec![Ok(TransportResponse {
            status: 429,
            body: r#"{"error":"Too many requests; retry in 30s."}"#.to_owned(),
        })]);
        let err = generate_diagram("hi", GenerationProfile::LunaMedium, None, &t_429, &catalog)
            .expect_err("429 fails");
        assert_eq!(err, "Too many requests; retry in 30s.");

        // Non-JSON error bodies map cleanly for 429, 502, 504, 405, and 400.
        for (status, expected) in [
            (429, "429"),
            (502, "502"),
            (504, "504"),
            (405, "405"),
            (400, "400"),
        ] {
            let t = MockAiTransport::from_responses(vec![Ok(TransportResponse {
                status,
                body: "plain text".to_owned(),
            })]);
            let err = generate_diagram("hi", GenerationProfile::LunaMedium, None, &t, &catalog)
                .expect_err("non-2xx fails");
            assert!(err.contains(expected), "status {status} -> {err}");
        }

        // Timeout maps cleanly.
        let t_timeout = MockAiTransport::from_responses(vec![Err(TransportError::Timeout)]);
        let err = generate_diagram(
            "hi",
            GenerationProfile::LunaMedium,
            None,
            &t_timeout,
            &catalog,
        )
        .expect_err("timeout fails");
        assert!(err.contains("timed out"));

        // Unreachable transport error preserves the underlying detail.
        let t_net = MockAiTransport::from_responses(vec![Err(TransportError::Unreachable(
            "dns lookup failed: host not found".to_owned(),
        ))]);
        let err = generate_diagram("hi", GenerationProfile::LunaMedium, None, &t_net, &catalog)
            .expect_err("network error fails");
        assert!(err.contains("could not reach"));
        assert!(
            err.contains("dns lookup failed: host not found"),
            "transport detail was lost: {err}"
        );

        // Missing candidate in 200 response is rejected.
        let t_bad_json = MockAiTransport::from_responses(vec![Ok(TransportResponse {
            status: 200,
            body: r#"{"telemetry":{"model":"m"}}"#.to_owned(),
        })]);
        let err = generate_diagram(
            "hi",
            GenerationProfile::LunaMedium,
            None,
            &t_bad_json,
            &catalog,
        )
        .expect_err("missing candidate fails");
        assert!(err.contains("invalid response"));
    }
}
