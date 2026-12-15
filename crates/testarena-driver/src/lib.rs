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

impl std::str::FromStr for Engine {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "chromium" => Ok(Engine::Chromium),
            "firefox" => Ok(Engine::Firefox),
            "webkit" => Ok(Engine::Webkit),
            other => Err(format!(
                "unknown browser `{other}` (chromium, firefox or webkit)"
            )),
        }
    }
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
    /// Folder to record a video of the session into (as `video.webm`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_video: Option<std::path::PathBuf>,
    /// Record a Playwright trace, saved when the session closes.
    #[serde(default)]
    pub trace: bool,
}

/// Files a session left behind when it closed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionArtifacts {
    #[serde(default)]
    pub video: Option<std::path::PathBuf>,
    #[serde(default)]
    pub trace: Option<std::path::PathBuf>,
}

/// Page size in CSS pixels. `mobile` turns on touch events and, where the
/// engine supports it (not Firefox), the mobile meta-viewport behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub mobile: bool,
}

impl Viewport {
    pub const DESKTOP: Viewport = Viewport {
        width: 1280,
        height: 800,
        mobile: false,
    };
    /// A portrait tablet the size of an 11-inch iPad.
    pub const TABLET: Viewport = Viewport {
        width: 820,
        height: 1180,
        mobile: true,
    };
    /// A typical modern phone in portrait.
    pub const PHONE: Viewport = Viewport {
        width: 390,
        height: 844,
        mobile: true,
    };

    /// Names accepted by [`Viewport::parse`] besides `WIDTHxHEIGHT`.
    pub const PRESETS: [&'static str; 3] = ["desktop", "tablet", "phone"];

    /// `desktop`, `tablet`, `phone`, or `WIDTHxHEIGHT` (a desktop-style
    /// window of that size), case-insensitive.
    pub fn parse(text: &str) -> Result<Viewport, String> {
        let text = text.trim().to_ascii_lowercase();
        match text.as_str() {
            "desktop" => return Ok(Self::DESKTOP),
            "tablet" => return Ok(Self::TABLET),
            "phone" | "mobile" => return Ok(Self::PHONE),
            _ => {}
        }
        let size = text.split_once('x').and_then(|(w, h)| {
            Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?))
        });
        match size {
            Some((width, height)) if (200..=7680).contains(&width) && (200..=4320).contains(&height) => {
                Ok(Viewport { width, height, mobile: false })
            }
            Some(_) => Err(format!("viewport `{text}` is out of range (200 to 7680 by 200 to 4320)")),
            None => Err(format!(
                "unknown viewport `{text}`; use desktop, tablet, phone or WIDTHxHEIGHT such as 1440x900"
            )),
        }
    }
}

impl std::fmt::Display for Viewport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match *self {
            Self::DESKTOP => Some("desktop"),
            Self::TABLET => Some("tablet"),
            Self::PHONE => Some("phone"),
            _ => None,
        };
        match name {
            Some(n) => write!(f, "{n} ({}×{})", self.width, self.height),
            None if self.mobile => write!(f, "{}×{} (touch)", self.width, self.height),
            None => write!(f, "{}×{}", self.width, self.height),
        }
    }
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
    /// Playwright code that finds the acted-on element without snapshot
    /// refs, e.g. `page.getByRole('button', { name: 'Buy', exact: true })`.
    #[serde(default)]
    pub locator: Option<String>,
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

/// Find the built sidecar: `$TESTARENA_DRIVER` if set, else the first
/// `driver/dist/index.js` in one of `roots` or their parent folders.
///
/// Callers pass, for example, the working directory and the executable's
/// folder, so both a source checkout and an unpacked release work.
pub fn locate_sidecar(roots: &[std::path::PathBuf]) -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("TESTARENA_DRIVER") {
        return Some(path.into());
    }
    roots.iter().find_map(|root| {
        root.ancestors()
            .map(|dir| dir.join("driver").join("dist").join("index.js"))
            .find(|candidate| candidate.is_file())
    })
}

/// The usual places to look for the sidecar: the working directory and the
/// folder of the running executable.
pub fn default_sidecar_roots() -> Vec<std::path::PathBuf> {
    let mut roots: Vec<std::path::PathBuf> = std::env::current_dir().into_iter().collect();
    roots.extend(
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf)),
    );
    roots
}

/// One accessibility rule broken on a page (from axe-core).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A11yViolation {
    /// axe rule id, e.g. `image-alt`.
    pub id: String,
    /// `minor`, `moderate`, `serious` or `critical`.
    #[serde(default)]
    pub impact: Option<String>,
    pub help: String,
    #[serde(default)]
    pub help_url: String,
    /// Elements that break the rule.
    pub nodes: u32,
    /// Selectors of the first few of them.
    #[serde(default)]
    pub targets: Vec<String>,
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
    /// Close the session. With `trace_path`, save the trace started at
    /// launch there.
    async fn close(
        &self,
        session: &SessionId,
        trace_path: Option<&std::path::Path>,
    ) -> Result<SessionArtifacts, DriverError>;
    /// Run the bundled axe-core audit (WCAG 2.1 A/AA) on the current page.
    async fn audit_accessibility(
        &self,
        _session: &SessionId,
    ) -> Result<Vec<A11yViolation>, DriverError> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_viewports() {
        assert_eq!(Viewport::parse("Phone"), Ok(Viewport::PHONE));
        assert_eq!(Viewport::parse("tablet"), Ok(Viewport::TABLET));
        assert_eq!(Viewport::parse("desktop"), Ok(Viewport::DESKTOP));
        assert_eq!(
            Viewport::parse("1440x900"),
            Ok(Viewport {
                width: 1440,
                height: 900,
                mobile: false
            })
        );
        assert!(Viewport::parse("10x10")
            .unwrap_err()
            .contains("out of range"));
        assert!(Viewport::parse("huge")
            .unwrap_err()
            .contains("unknown viewport"));
        assert_eq!(Viewport::PHONE.to_string(), "phone (390×844)");
        assert_eq!(Viewport::parse("800x600").unwrap().to_string(), "800×600");
    }

    #[test]
    fn viewport_json_defaults_to_not_mobile() {
        let v: Viewport = serde_json::from_str(r#"{"width":1,"height":2}"#).unwrap();
        assert!(!v.mobile);
        assert_eq!(
            serde_json::to_value(Viewport::PHONE).unwrap()["mobile"],
            true
        );
    }

    #[test]
    fn finds_the_sidecar_in_a_parent_folder() {
        let root = std::env::temp_dir().join(format!("testarena-locate-{}", std::process::id()));
        let nested = root.join("project").join("tests");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(root.join("driver/dist")).unwrap();
        std::fs::write(root.join("driver/dist/index.js"), "").unwrap();
        let other = std::env::temp_dir().join("testarena-locate-none");
        assert_eq!(
            locate_sidecar(&[other, nested]),
            Some(root.join("driver").join("dist").join("index.js"))
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
