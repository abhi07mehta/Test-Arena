//! Test-Arena core: test plans, the agent loop and run results.
//!
//! See `docs/ARCHITECTURE.md` for how the pieces fit together.

pub mod agent;
pub mod plan;
pub mod run;
pub mod secrets;

pub use agent::{run_goal, GoalResult, StepRecord};
pub use plan::{Budget, Plan, PlanError};
pub use run::{run_browser, run_plan, BrowserResult, RunOptions};
pub use secrets::Secrets;
