//! The loop's machinery, the configuration, and the failure that was reported.
//!
//! The name is the framework's, so this crate reads against the framework's documentation without
//! a translation table.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use monospace_core::GlyphCatalog;
use rat_salsa::{SalsaAppContext, SalsaContext};

use crate::ai::client::AiTransport;
use crate::ai::{AiJobOutcome, AiJobRequest};
use crate::clipboard::{ClipboardSink, SystemClipboardSink};
use crate::config::Config;
use crate::event::AppEvent;
use crate::vocabulary::AppError;

/// The loop's half of the pair `run_tui` takes.
pub(crate) struct AppGlobal {
    /// The frame count, the timings, the terminal and the queue. Read through `SalsaContext`,
    /// written by the loop.
    ctx: SalsaAppContext<AppEvent, AppError>,

    /// What the application is configured with. Read once, at startup, and not after.
    pub cfg: Config,

    /// The glyphs the diagram is drawn with, shared with background AI workers without rebuilding.
    pub catalog: Arc<GlyphCatalog>,

    /// Destination for clipboard copy actions (local clipboard plus terminal OSC-52 in
    /// production; injectable in tests).
    clipboard: Box<dyn ClipboardSink>,

    /// Channel sender delivering background AI job outcomes back to the event loop.
    ai_tx: Sender<AiJobOutcome>,

    /// HTTP transport injected into background AI workers (`UreqTransport` in production,
    /// `MockAiTransport` in tests).
    ai_transport: Arc<dyn AiTransport>,

    /// Test hook simulating an OS thread-spawn failure in [`Self::spawn_ai_job`].
    #[cfg(test)]
    fail_ai_spawn: bool,

    /// The failure the error handler took, kept to be written out with the terminal back.
    failure: Option<AppError>,
}

impl AppGlobal {
    /// Builds the production global using the system clipboard sink and explicit AI channel and
    /// transport wiring. The loop installs the context itself, before `init` is called.
    #[must_use]
    pub(crate) fn new_with_ai(
        cfg: Config,
        catalog: GlyphCatalog,
        ai_tx: Sender<AiJobOutcome>,
        ai_transport: Arc<dyn AiTransport>,
    ) -> Self {
        Self::with_clipboard_and_ai(cfg, catalog, SystemClipboardSink, ai_tx, ai_transport)
    }

    /// Builds a test global with a failing offline mock AI transport so tests can never issue real
    /// network requests.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new(cfg: Config, catalog: GlyphCatalog) -> Self {
        Self::with_clipboard(cfg, catalog, SystemClipboardSink)
    }

    /// Builds a test global with an explicit [`ClipboardSink`] and a failing offline mock AI
    /// transport.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_clipboard(
        cfg: Config,
        catalog: GlyphCatalog,
        clipboard: impl ClipboardSink + 'static,
    ) -> Self {
        let (ai_tx, _poll) = crate::ai::channel();
        Self::with_clipboard_and_ai(
            cfg,
            catalog,
            clipboard,
            ai_tx,
            Arc::new(crate::ai::client::MockAiTransport::failing()),
        )
    }

    /// Builds the global with explicit clipboard and AI transport/channel wiring.
    #[must_use]
    pub(crate) fn with_clipboard_and_ai(
        cfg: Config,
        catalog: GlyphCatalog,
        clipboard: impl ClipboardSink + 'static,
        ai_tx: Sender<AiJobOutcome>,
        ai_transport: Arc<dyn AiTransport>,
    ) -> Self {
        Self {
            ctx: SalsaAppContext::default(),
            cfg,
            catalog: Arc::new(catalog),
            clipboard: Box::new(clipboard),
            ai_tx,
            ai_transport,
            #[cfg(test)]
            fail_ai_spawn: false,
            failure: None,
        }
    }

    /// Configures whether [`Self::spawn_ai_job`] simulates a thread-spawn failure in tests.
    #[cfg(test)]
    pub(crate) fn set_fail_ai_spawn(&mut self, fail: bool) {
        self.fail_ai_spawn = fail;
    }

    /// Spawns a background AI generation job sharing `self.catalog` and delivering its outcome
    /// over the registered [`crate::ai::PollAiChannel`].
    pub(crate) fn spawn_ai_job(&self, request: AiJobRequest) -> Result<(), String> {
        #[cfg(test)]
        if self.fail_ai_spawn {
            return crate::ai::spawn_ai_job_with(
                request,
                Arc::clone(&self.ai_transport),
                Arc::clone(&self.catalog),
                self.ai_tx.clone(),
                |_, _| Err(std::io::Error::other("simulated thread spawn failure")),
            );
        }

        crate::ai::spawn_ai_job(
            request,
            Arc::clone(&self.ai_transport),
            Arc::clone(&self.catalog),
            self.ai_tx.clone(),
        )
    }

    /// Copies `text` to the configured clipboard sink.
    pub(crate) fn copy_to_clipboard(&self, text: &str) -> Result<(), AppError> {
        self.clipboard.copy(text)
    }

    /// Keeps the failure the error handler was given.
    pub(crate) fn set_failure(&mut self, failure: AppError) {
        self.failure = Some(failure);
    }

    /// Takes the failure, if there is one.
    pub(crate) fn take_failure(&mut self) -> Option<AppError> {
        self.failure.take()
    }
}

impl SalsaContext<AppEvent, AppError> for AppGlobal {
    fn set_salsa_ctx(&mut self, app_ctx: SalsaAppContext<AppEvent, AppError>) {
        self.ctx = app_ctx;
    }

    fn salsa_ctx(&self) -> &SalsaAppContext<AppEvent, AppError> {
        &self.ctx
    }
}
