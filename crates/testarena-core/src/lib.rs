//! Test-Arena core: test plans, the agent loop and run results.
//!
//! See `docs/ARCHITECTURE.md` for how the pieces fit together.

pub mod agent;
pub mod export;
pub mod history;
pub mod keychain;
pub mod persona;
pub mod plan;
pub mod report;
mod report_html;
pub mod run;
pub mod rundir;
pub mod scope;
pub mod secrets;

pub use agent::{run_goal, Finding, FindingKind, GoalEnv, GoalResult, StepRecord};
pub use persona::Persona;
pub use plan::{Budget, Checks, CostLimit, Evidence, Mode, Plan, PlanError};
pub use report::{usage_line, RunReport};
pub use run::{run_browser, run_plan, BrowserResult, Progress, ProgressSink, RunOptions};
pub use scope::Scope;
pub use secrets::Secrets;
