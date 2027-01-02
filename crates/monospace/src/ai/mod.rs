//! AI diagram generation and modification client, validation pipeline, and background channel.
//!
//! # Design notes
//!
//! - **Zero async runtime (`std::thread::Builder` + `std::sync::mpsc`)**: The TUI event loop runs
//!   synchronously on `rat-salsa`. Running `ureq` on a dedicated worker thread wrapped in
//!   `std::panic::catch_unwind` keeps the UI responsive and prevents worker panics from
//!   terminating the `'ui` loop, while preserving `AppError = Box<dyn std::error::Error>` without
//!   requiring `Send` on `AppError`.
//! - **Request correlation and cancellation (`request_id: u64`)**: Every job carries a monotonic
//!   identifier assigned by the UI thread. Cancelling the modal via `Esc` or `Cancel` invalidates
//!   the active identifier so any late [`AiJobOutcome`] is silently ignored.
//! - **Shared catalog (`Arc<GlyphCatalog>`)**: Workers borrow the application's already-loaded
//!   glyph catalog rather than rebuilding all glyph tables on every request.
//! - **Custom [`PollAiChannel`]**: Implements `rat_salsa::poll::PollEvents<AppEvent, AppError>`
//!   directly over `mpsc::Receiver<AiJobOutcome>`, buffering one peeked item across `poll()` and
//!   `read()` because `std::sync::mpsc::Receiver` has no non-destructive `is_empty` probe.
//! - **Scoped to `Replace` and `Modify`**: Only [`AiMode::Replace`] (`New from AI`) and
//!   [`AiMode::Modify`] (`Modify with AI`) exist; the wire request never carries `occupied`.

pub(crate) mod client;
pub(crate) mod validate;

use std::any::Any;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use monospace_core::GlyphCatalog;
use monospace_diagram::Diagram;
use rat_salsa::Control;
use rat_salsa::poll::PollEvents;
use serde::{Deserialize, Serialize};

use crate::ai::client::{AiTransport, generate_diagram};
use crate::event::AppEvent;
use crate::vocabulary::AppError;

/// Which AI workflow initiated a generation job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AiMode {
    /// `File > New from AI` (or `Ctrl+J` on an empty canvas): generates a fresh diagram.
    Replace,
    /// `Edit > Modify with AI` (or `Ctrl+J` on a non-empty canvas): edits the current diagram.
    Modify,
}

impl AiMode {
    /// Modal dialog title for this mode.
    #[must_use]
    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Replace => "New from AI",
            Self::Modify => "Modify with AI",
        }
    }
}

/// Model/effort profile accepted by `POST /api/generate`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum GenerationProfile {
    /// Default balanced profile (`Luna · medium`).
    #[default]
    #[serde(rename = "luna-medium")]
    LunaMedium,
    /// Faster Luna profile (`Luna · low`).
    #[serde(rename = "luna-low")]
    LunaLow,
    /// Lightweight Mini profile (`Mini · low`).
    #[serde(rename = "mini-low")]
    MiniLow,
}

impl GenerationProfile {
    /// Human-readable label shown in the prompt modal.
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::LunaMedium => "Luna · medium",
            Self::LunaLow => "Luna · low",
            Self::MiniLow => "Mini · low",
        }
    }

    /// Advances to the next profile, wrapping around.
    #[must_use]
    pub(crate) const fn next(self) -> Self {
        match self {
            Self::LunaMedium => Self::LunaLow,
            Self::LunaLow => Self::MiniLow,
            Self::MiniLow => Self::LunaMedium,
        }
    }

    /// Moves to the previous profile, wrapping around.
    #[must_use]
    pub(crate) const fn prev(self) -> Self {
        match self {
            Self::LunaMedium => Self::MiniLow,
            Self::LunaLow => Self::LunaMedium,
            Self::MiniLow => Self::LunaLow,
        }
    }
}

/// Wrapper around [`Diagram`] giving [`AiJobOutcome`] `Debug` and `PartialEq` for [`AppEvent`].
#[derive(Clone)]
pub(crate) struct GeneratedDiagram {
    pub(crate) diagram: Diagram,
}

impl std::fmt::Debug for GeneratedDiagram {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeneratedDiagram")
            .field("shape_count", &self.diagram.shape_count())
            .finish()
    }
}

impl PartialEq for GeneratedDiagram {
    fn eq(&self, other: &Self) -> bool {
        monospace_description::serialize(&self.diagram).ok()
            == monospace_description::serialize(&other.diagram).ok()
    }
}

/// Parameters handed to a background AI worker thread.
#[derive(Debug, Clone)]
pub(crate) struct AiJobRequest {
    pub(crate) request_id: u64,
    pub(crate) mode: AiMode,
    pub(crate) prompt: String,
    pub(crate) profile: GenerationProfile,
    pub(crate) current_diagram: Option<String>,
}

/// Result delivered back to the UI loop over [`PollAiChannel`].
#[derive(Debug, PartialEq)]
pub(crate) struct AiJobOutcome {
    pub(crate) request_id: u64,
    pub(crate) mode: AiMode,
    pub(crate) result: Result<GeneratedDiagram, String>,
}

/// Creates a connected `(Sender, PollAiChannel)` pair for delivering background AI outcomes into
/// the `rat-salsa` event loop.
#[must_use]
pub(crate) fn channel() -> (Sender<AiJobOutcome>, PollAiChannel) {
    let (tx, rx) = mpsc::channel();
    (tx, PollAiChannel { rx, pending: None })
}

/// `rat-salsa` event source that polls a `std::sync::mpsc::Receiver<AiJobOutcome>` without
/// blocking the UI thread.
pub(crate) struct PollAiChannel {
    rx: Receiver<AiJobOutcome>,
    pending: Option<AiJobOutcome>,
}

impl PollEvents<AppEvent, AppError> for PollAiChannel {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn poll(&mut self) -> Result<bool, AppError> {
        if self.pending.is_some() {
            return Ok(true);
        }
        match self.rx.try_recv() {
            Ok(outcome) => {
                self.pending = Some(outcome);
                Ok(true)
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => Ok(false),
        }
    }

    fn read(&mut self) -> Result<Control<AppEvent>, AppError> {
        let outcome = self.pending.take().or_else(|| self.rx.try_recv().ok());
        Ok(match outcome {
            Some(outcome) => Control::Event(AppEvent::Ai(outcome)),
            None => Control::Continue,
        })
    }
}

/// Spawns a background worker thread for `request`, reusing `catalog` and catching any unwind so
/// worker panics surface as clean error outcomes instead of terminating the `'ui` loop.
///
/// Returns `Err` when the OS thread cannot be spawned so the caller can immediately unlock
/// in-flight state and report the failure instead of deadlocking.
pub(crate) fn spawn_ai_job(
    request: AiJobRequest,
    transport: Arc<dyn AiTransport>,
    catalog: Arc<GlyphCatalog>,
    tx: Sender<AiJobOutcome>,
) -> Result<(), String> {
    spawn_ai_job_with(request, transport, catalog, tx, |name, job| {
        std::thread::Builder::new()
            .name(name)
            .spawn(job)
            .map(|_| ())
    })
}

/// Internal worker launcher accepting an injectable spawner so thread-spawn failures can be
/// exercised deterministically in offline tests.
pub(crate) fn spawn_ai_job_with<S>(
    request: AiJobRequest,
    transport: Arc<dyn AiTransport>,
    catalog: Arc<GlyphCatalog>,
    tx: Sender<AiJobOutcome>,
    spawner: S,
) -> Result<(), String>
where
    S: FnOnce(String, Box<dyn FnOnce() + Send + 'static>) -> io::Result<()>,
{
    let request_id = request.request_id;
    let mode = request.mode;
    let job: Box<dyn FnOnce() + Send + 'static> = Box::new(move || {
        let result = match catch_unwind(AssertUnwindSafe(|| {
            generate_diagram(
                &request.prompt,
                request.profile,
                request.current_diagram.as_deref(),
                transport.as_ref(),
                catalog.as_ref(),
            )
        })) {
            Ok(outcome) => outcome,
            Err(_) => Err("Generation failed: internal worker error.".to_owned()),
        };
        let _ = tx.send(AiJobOutcome {
            request_id,
            mode,
            result,
        });
    });

    spawner("monospace-ai-worker".to_owned(), job)
        .map_err(|error| format!("Generation failed: could not start worker thread ({error})."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::client::{MockAiTransport, TransportResponse};

    #[test]
    fn profiles_cycle_and_format_expected_labels() {
        assert_eq!(GenerationProfile::default(), GenerationProfile::LunaMedium);
        assert_eq!(GenerationProfile::LunaMedium.label(), "Luna · medium");
        assert_eq!(GenerationProfile::LunaLow.label(), "Luna · low");
        assert_eq!(GenerationProfile::MiniLow.label(), "Mini · low");

        assert_eq!(
            GenerationProfile::LunaMedium.next(),
            GenerationProfile::LunaLow
        );
        assert_eq!(
            GenerationProfile::LunaLow.next(),
            GenerationProfile::MiniLow
        );
        assert_eq!(
            GenerationProfile::MiniLow.next(),
            GenerationProfile::LunaMedium
        );

        assert_eq!(
            GenerationProfile::LunaMedium.prev(),
            GenerationProfile::MiniLow
        );
        assert_eq!(
            GenerationProfile::MiniLow.prev(),
            GenerationProfile::LunaLow
        );
        assert_eq!(
            GenerationProfile::LunaLow.prev(),
            GenerationProfile::LunaMedium
        );
    }

    #[test]
    fn poll_ai_channel_delivers_outcomes_and_handles_empty_channel() {
        let (tx, mut poll) = channel();
        assert!(!poll.poll().expect("poll empty"));
        assert!(matches!(
            poll.read().expect("read empty"),
            Control::Continue
        ));

        let outcome = AiJobOutcome {
            request_id: 7,
            mode: AiMode::Replace,
            result: Err("boom".to_owned()),
        };
        tx.send(outcome).expect("send outcome");

        assert!(poll.poll().expect("poll ready"));
        assert!(poll.poll().expect("poll idempotent"));

        match poll.read().expect("read ready") {
            Control::Event(AppEvent::Ai(received)) => {
                assert_eq!(received.request_id, 7);
                assert_eq!(received.mode, AiMode::Replace);
                assert_eq!(received.result, Err("boom".to_owned()));
            }
            other => panic!("expected AppEvent::Ai, got {other:?}"),
        }

        assert!(!poll.poll().expect("poll drained"));
    }

    #[test]
    fn spawn_ai_job_converts_worker_panic_into_clean_error_outcome() {
        let (tx, mut poll) = channel();
        let catalog = Arc::new(monospace_glyph_sets::all());
        let panicking = Arc::new(MockAiTransport::from_fn(|_| {
            panic!("simulated worker panic");
        }));

        spawn_ai_job(
            AiJobRequest {
                request_id: 11,
                mode: AiMode::Modify,
                prompt: "add box".to_owned(),
                profile: GenerationProfile::LunaMedium,
                current_diagram: Some(r#"{"next_id":1,"shapes":[]}"#.to_owned()),
            },
            panicking,
            catalog,
            tx,
        )
        .expect("worker thread spawns");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !poll.poll().expect("poll") {
            assert!(
                std::time::Instant::now() < deadline,
                "worker did not deliver panic outcome in time"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        match poll.read().expect("read panic outcome") {
            Control::Event(AppEvent::Ai(outcome)) => {
                assert_eq!(outcome.request_id, 11);
                assert_eq!(outcome.mode, AiMode::Modify);
                assert_eq!(
                    outcome.result,
                    Err("Generation failed: internal worker error.".to_owned())
                );
            }
            other => panic!("expected AppEvent::Ai, got {other:?}"),
        }
    }

    #[test]
    fn spawn_ai_job_delivers_success_outcome_over_channel_with_shared_catalog() {
        let (tx, mut poll) = channel();
        let catalog = Arc::new(monospace_glyph_sets::all());
        let candidate = r#"{"next_id":2,"shapes":[{"kind":"box","id":1,"at":{"x":0,"y":0},"size":{"width":6,"height":3},"stroke":"light","text":"OK"}]}"#;
        let transport = Arc::new(MockAiTransport::from_responses(vec![Ok(
            TransportResponse {
                status: 200,
                body: serde_json::json!({ "candidate": candidate }).to_string(),
            },
        )]));

        spawn_ai_job(
            AiJobRequest {
                request_id: 42,
                mode: AiMode::Replace,
                prompt: "a box".to_owned(),
                profile: GenerationProfile::LunaMedium,
                current_diagram: None,
            },
            transport,
            catalog,
            tx,
        )
        .expect("worker thread spawns");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !poll.poll().expect("poll") {
            assert!(
                std::time::Instant::now() < deadline,
                "worker did not deliver success outcome in time"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        match poll.read().expect("read success outcome") {
            Control::Event(AppEvent::Ai(outcome)) => {
                assert_eq!(outcome.request_id, 42);
                assert_eq!(outcome.mode, AiMode::Replace);
                let generated = outcome.result.expect("expected Ok");
                assert_eq!(generated.diagram.shape_count(), 1);
            }
            other => panic!("expected AppEvent::Ai, got {other:?}"),
        }
    }

    #[test]
    fn spawn_ai_job_returns_error_when_thread_spawn_fails() {
        let (tx, mut poll) = channel();
        let catalog = Arc::new(monospace_glyph_sets::all());
        let transport = Arc::new(MockAiTransport::failing());

        let error = spawn_ai_job_with(
            AiJobRequest {
                request_id: 99,
                mode: AiMode::Replace,
                prompt: "a box".to_owned(),
                profile: GenerationProfile::LunaMedium,
                current_diagram: None,
            },
            transport,
            catalog,
            tx,
            |_, _| Err(io::Error::other("resource temporarily unavailable")),
        )
        .expect_err("spawn failure must return Err");

        assert!(
            error.contains("resource temporarily unavailable"),
            "spawn error lost detail: {error}"
        );
        assert!(
            !poll.poll().expect("poll empty after spawn error"),
            "failed spawn should not enqueue a stale event"
        );
    }
}
