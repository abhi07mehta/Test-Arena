//! Browser driver abstraction.
//!
//! [`BrowserDriver`] is what the core talks to. [`SidecarDriver`] implements it
//! by spawning the Playwright sidecar (`driver/` in this repo) and exchanging
//! JSON-RPC 2.0 messages, one per line, over its stdin/stdout.

mod sidecar;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
pub use sidecar::SidecarDriver;
pub use testarena_ai::Action;

/// Browser engine to launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Chromium,
    Firefox,
    Webkit,
}

impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(match self {
            Engine::Chromium => "chromium",
            Engine::Firefox => "firefox",
            Engine::Webkit => "webkit",
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptions {
    pub engine: Engine,
    pub headless: bool,
    pub viewport: Viewport,
    /// Origins main-frame navigations may go to (e.g. `http://localhost:3000`).
    /// Navigations elsewhere are dropped and reported as `blocked` events.
    /// Empty means no restriction.
    #[serde(default)]
    pub allowed_origins: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

impl Viewport {
    pub const DESKTOP: Viewport = Viewport {
        width: 1280,
        height: 800,
    };
}

/// Opaque id of a browser session inside the sidecar.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionId(pub String);

/// What the agent sees after each step.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Observation {
    pub url: String,
    pub title: String,
    /// Accessibility snapshot with element refs.
    pub snapshot: String,
    /// Console errors, page errors and failed requests since the last observation.
    #[serde(default)]
    pub events: Vec<PageEvent>,
    /// Path of the screenshot, when one was requested and taken.
    #[serde(default)]
    pub screenshot: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageEvent {
    /// `console`, `pageerror`, `requestfailed`, `http` (a 4xx/5xx response:
    /// `"<status> <method> <url>"`) or `blocked` (a navigation
    /// outside the allowed origins; `message` is its URL).
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionOutcome {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum DriverError {
    #[error("could not start the browser sidecar: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("sidecar protocol error: {0}")]
    Protocol(String),
    #[error("sidecar returned an error: {0}")]
    Remote(String),
}

/// Something that can drive a real browser.
#[async_trait]
pub trait BrowserDriver: Send + Sync {
    async fn launch(&self, opts: LaunchOptions) -> Result<SessionId, DriverError>;
    async fn goto(&self, session: &SessionId, url: &str) -> Result<(), DriverError>;
    /// Snapshot the page. With `screenshot`, also save a PNG there.
    async fn observe(
        &self,
        session: &SessionId,
        screenshot: Option<&std::path::Path>,
    ) -> Result<Observation, DriverError>;
    async fn act(&self, session: &SessionId, action: &Action)
        -> Result<ActionOutcome, DriverError>;
    async fn close(&self, session: &SessionId) -> Result<(), DriverError>;
}
