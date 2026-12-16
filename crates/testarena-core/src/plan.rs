//! Test plan files (YAML) that live in the user's repository.

use crate::persona::Persona;
use crate::scope::{origin_of, Scope};
use serde::{Deserialize, Serialize};
use std::path::Path;
use testarena_ai::{known_price, Price, Usage};
use testarena_driver::{Engine, Viewport};

/// A test plan: where to test, in which browsers, and what to achieve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub name: String,
    pub base_url: String,
    #[serde(default = "default_browsers")]
    pub browsers: Vec<Engine>,
    /// Model to use, as `provider/model`, e.g. `anthropic/claude-sonnet` or `ollama/qwen3`.
    #[serde(default)]
    pub model: Option<String>,
    /// `desktop` (default), `tablet`, `phone`, `WIDTHxHEIGHT`, or
    /// `{ width, height, mobile }`.
    #[serde(default = "default_viewport", deserialize_with = "viewport_setting")]
    pub viewport: Viewport,
    #[serde(default)]
    pub budget: Budget,
    /// Automatic checks run on every page the agent visits.
    #[serde(default)]
    pub checks: Checks,
    /// Extra evidence to record per browser. Both are off by default: they
    /// are large and can contain whatever the pages showed, secrets included.
    #[serde(default)]
    pub evidence: Evidence,
    /// Extra origins the agent may navigate to besides `base_url`'s, e.g. a
    /// separate login domain. Navigation anywhere else is blocked.
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    /// Names of secrets to load from the OS keychain. Values never appear in the plan.
    #[serde(default)]
    pub secrets: Vec<String>,
    /// `goals` (default) tests each goal; `explore` lets the agent roam the
    /// site and report anything broken, with `goals` as optional focus areas.
    #[serde(default)]
    pub mode: Mode,
    /// Plain-English goals, tested in order. In explore mode, optional areas
    /// to explore one after another.
    #[serde(default)]
    pub goals: Vec<String>,
    /// Kinds of user to play. Every goal runs once per browser and persona;
    /// empty means one neutral tester per browser.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub personas: Vec<Persona>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Goals,
    Explore,
}

/// The goal used in explore mode when the plan names no focus areas.
pub const DEFAULT_EXPLORE_GOAL: &str =
    "Explore the whole site like a new user and report anything broken";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Budget {
    #[serde(default = "default_max_steps")]
    pub max_steps: u32,
    /// Stop calling the model once the estimated spend reaches this many
    /// US dollars, across all browsers.
    #[serde(default)]
    pub max_cost_usd: Option<f64>,
    /// Model price in USD per million tokens, for models without a built-in
    /// price or when list prices change.
    #[serde(default)]
    pub price: Option<Price>,
}

/// Recordings kept in each browser's run folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    /// `video.webm` of the whole session.
    #[serde(default)]
    pub video: bool,
    /// Playwright `trace.zip` (open with `npx playwright show-trace`).
    #[serde(default)]
    pub trace: bool,
}

/// Automatic checks; all on by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checks {
    /// axe-core WCAG 2.1 A/AA scan of each new page.
    #[serde(default = "yes")]
    pub accessibility: bool,
}

impl Default for Checks {
    fn default() -> Self {
        Self {
            accessibility: true,
        }
    }
}

fn yes() -> bool {
    true
}

/// A spending cap with the price used to check it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CostLimit {
    pub price: Price,
    pub max_usd: f64,
    /// Browsers calling the model at the same time.
    pub parallel: u32,
}

impl CostLimit {
    /// True when one more call from every browser, at the average cost per
    /// call so far, would reach the cap. Stopping early this way keeps runs
    /// under the cap unless a call costs far more than the average.
    pub fn reached(&self, usage: Usage) -> bool {
        let spent = self.price.cost(usage);
        let average = if usage.calls == 0 {
            0.0
        } else {
            spent / usage.calls as f64
        };
        spent + average * f64::from(self.parallel.max(1)) >= self.max_usd
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_steps: default_max_steps(),
            max_cost_usd: None,
            price: None,
        }
    }
}

fn default_browsers() -> Vec<Engine> {
    vec![Engine::Chromium]
}

fn default_viewport() -> Viewport {
    Viewport::DESKTOP
}

fn viewport_setting<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Viewport, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Setting {
        Name(String),
        Size(Viewport),
    }
    match Setting::deserialize(d)? {
        Setting::Name(name) => Viewport::parse(&name).map_err(serde::de::Error::custom),
        Setting::Size(v) => Ok(v),
    }
}

fn default_max_steps() -> u32 {
    40
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("could not read plan file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid plan YAML: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("invalid plan: {0}")]
    Invalid(String),
}

impl Plan {
    pub fn from_yaml(text: &str) -> Result<Self, PlanError> {
        let mut plan: Plan = serde_yaml::from_str(text)?;
        if plan.mode == Mode::Explore && plan.goals.is_empty() {
            plan.goals.push(DEFAULT_EXPLORE_GOAL.to_string());
        }
        plan.validate()?;
        Ok(plan)
    }

    pub fn load(path: &Path) -> Result<Self, PlanError> {
        Self::from_yaml(&std::fs::read_to_string(path)?)
    }

    /// The same plan run in other browsers (e.g. from `--browsers`).
    pub fn with_browsers(mut self, browsers: Vec<Engine>) -> Result<Self, PlanError> {
        self.browsers = browsers;
        self.validate()?;
        Ok(self)
    }

    /// The same plan played by other personas (e.g. from `--personas`);
    /// an empty list removes them.
    pub fn with_personas(mut self, personas: Vec<Persona>) -> Result<Self, PlanError> {
        self.personas = personas;
        self.validate()?;
        Ok(self)
    }

    /// The personas each browser runs: `[None]` without personas.
    pub fn persona_lanes(&self) -> Vec<Option<&Persona>> {
        if self.personas.is_empty() {
            vec![None]
        } else {
            self.personas.iter().map(Some).collect()
        }
    }

    /// Origins this plan may visit: `base_url`'s plus `allowed_origins`.
    pub fn scope(&self) -> Scope {
        Scope::new(
            std::iter::once(self.base_url.clone()).chain(self.allowed_origins.iter().cloned()),
        )
    }

    fn validate(&self) -> Result<(), PlanError> {
        if self.goals.is_empty() {
            return Err(PlanError::Invalid(
                "a plan needs at least one goal (or `mode: explore`)".into(),
            ));
        }
        if self.browsers.is_empty() {
            return Err(PlanError::Invalid(
                "a plan needs at least one browser".into(),
            ));
        }
        if !(self.base_url.starts_with("http://") || self.base_url.starts_with("https://")) {
            return Err(PlanError::Invalid(format!(
                "base_url must start with http:// or https://, got `{}`",
                self.base_url
            )));
        }
        for (i, persona) in self.personas.iter().enumerate() {
            if self.personas[..i].iter().any(|p| p.id == persona.id) {
                return Err(PlanError::Invalid(format!(
                    "persona `{}` is listed more than once",
                    persona.id
                )));
            }
        }
        for (i, engine) in self.browsers.iter().enumerate() {
            if self.browsers[..i].contains(engine) {
                return Err(PlanError::Invalid(format!(
                    "browser `{engine}` is listed more than once"
                )));
            }
        }
        if origin_of(&self.base_url).is_none() {
            return Err(PlanError::Invalid(format!(
                "base_url `{}` is not a valid http(s) URL",
                self.base_url
            )));
        }
        if let Some(bad) = self.allowed_origins.iter().find(|o| origin_of(o).is_none()) {
            return Err(PlanError::Invalid(format!(
                "allowed_origins entry `{bad}` must be an http(s) origin like https://login.example.com"
            )));
        }
        if let Some(bad) = self
            .secrets
            .iter()
            .find(|n| !crate::secrets::is_valid_name(n))
        {
            return Err(PlanError::Invalid(format!(
                "secret name `{bad}` must use only letters, digits and _, and not start with a digit"
            )));
        }
        if let Some(bad) = self
            .secrets
            .iter()
            .find(|n| testarena_ai::PROVIDER_SETTINGS.contains(&n.as_str()))
        {
            return Err(PlanError::Invalid(format!(
                "`{bad}` is a model provider setting, not a test secret; plans cannot use it"
            )));
        }
        if self.budget.max_steps == 0 {
            return Err(PlanError::Invalid(
                "budget.max_steps must be at least 1".into(),
            ));
        }
        if !(200..=7680).contains(&self.viewport.width)
            || !(200..=4320).contains(&self.viewport.height)
        {
            return Err(PlanError::Invalid(
                "viewport must be 200 to 7680 wide and 200 to 4320 high".into(),
            ));
        }
        if let Some(max) = self.budget.max_cost_usd {
            if !(max.is_finite() && max > 0.0) {
                return Err(PlanError::Invalid(
                    "budget.max_cost_usd must be a positive number".into(),
                ));
            }
        }
        if let Some(p) = self.budget.price {
            let ok = |x: f64| x.is_finite() && x >= 0.0;
            if !(ok(p.input_per_mtok) && ok(p.output_per_mtok)) {
                return Err(PlanError::Invalid(
                    "budget.price values must be zero or more".into(),
                ));
            }
        }
        Ok(())
    }

    /// Model calls the plan may make at most: one per step, per browser.
    pub fn max_model_calls(&self) -> u64 {
        // Each browser runs its personas one after another, each with the full step budget.
        u64::from(self.budget.max_steps)
            * self.browsers.len() as u64
            * self.persona_lanes().len() as u64
    }

    /// A rough estimate of the run's model cost before it starts, if every
    /// step is used and each sees a full-size page (about 10,000 prompt
    /// tokens) and gets about 2,000 tokens back, thinking included. Busy
    /// pages and long thinking can cost more; `budget.max_cost_usd` is the
    /// hard limit.
    pub fn estimated_max_cost(&self, price: Price) -> f64 {
        const INPUT_PER_CALL: u64 = 10_000;
        const OUTPUT_PER_CALL: u64 = 2_000;
        let calls = self.max_model_calls();
        price.cost(Usage {
            calls,
            input_tokens: calls * INPUT_PER_CALL,
            output_tokens: calls * OUTPUT_PER_CALL,
        })
    }

    /// Price of `model` (`provider/model`): the plan's `budget.price`, else
    /// the built-in list price, else `None`.
    pub fn price_for(&self, model: &str) -> Option<Price> {
        self.budget.price.or_else(|| known_price(model))
    }

    /// The spending cap for `model`, if the plan sets one. Fails when there
    /// is a cap but no way to price the model.
    pub fn cost_limit(&self, model: &str) -> Result<Option<CostLimit>, String> {
        let Some(max_usd) = self.budget.max_cost_usd else {
            return Ok(None);
        };
        match self.price_for(model) {
            Some(price) => Ok(Some(CostLimit {
                price,
                max_usd,
                parallel: self.browsers.len() as u32,
            })),
            None => Err(format!(
                "budget.max_cost_usd is set but there is no built-in price for `{model}`; \
                 add budget.price: {{ input_per_mtok: …, output_per_mtok: … }} to the plan"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_worst_case_cost() {
        let plan = Plan::from_yaml(
            "name: t\nbase_url: http://localhost/\nbrowsers: [chromium, firefox]\nbudget: { max_steps: 10 }\ngoals: [x]\n",
        )
        .unwrap();
        assert_eq!(plan.max_model_calls(), 20);
        // 20 calls x (10k in at $2/M + 2k out at $10/M) = 20 x $0.04 = $0.80
        let price = Price {
            input_per_mtok: 2.0,
            output_per_mtok: 10.0,
        };
        assert!((plan.estimated_max_cost(price) - 0.80).abs() < 1e-9);
    }

    #[test]
    fn evidence_defaults_off() {
        let base = "name: t\nbase_url: http://localhost/\ngoals: [x]\n";
        assert_eq!(Plan::from_yaml(base).unwrap().evidence, Evidence::default());
        let on = format!("{base}evidence: {{ video: true, trace: true }}\n");
        let e = Plan::from_yaml(&on).unwrap().evidence;
        assert!(e.video && e.trace);
    }

    #[test]
    fn accessibility_checks_default_on() {
        let base = "name: t\nbase_url: http://localhost/\ngoals: [x]\n";
        assert!(Plan::from_yaml(base).unwrap().checks.accessibility);
        let off = format!("{base}checks: {{ accessibility: false }}\n");
        assert!(!Plan::from_yaml(&off).unwrap().checks.accessibility);
        let empty = format!("{base}checks: {{}}\n");
        assert!(Plan::from_yaml(&empty).unwrap().checks.accessibility);
    }

    #[test]
    fn viewport_settings() {
        let parse = |v: &str| {
            Plan::from_yaml(&format!(
                "name: t\nbase_url: http://localhost/\n{v}goals: [x]\n"
            ))
            .map(|p| p.viewport)
        };
        assert_eq!(parse("").unwrap(), Viewport::DESKTOP);
        assert_eq!(parse("viewport: phone\n").unwrap(), Viewport::PHONE);
        assert_eq!(parse("viewport: 1440x900\n").unwrap().width, 1440);
        let custom = parse("viewport: { width: 360, height: 740, mobile: true }\n").unwrap();
        assert!(custom.mobile && custom.width == 360);
        assert!(parse("viewport: watch\n").is_err());
        assert!(parse("viewport: { width: 50, height: 740 }\n").is_err());
    }

    #[test]
    fn personas_multiply_the_worst_case_and_must_be_unique() {
        let base = "name: t\nbase_url: http://localhost/\nbrowsers: [chromium, firefox]\nbudget: { max_steps: 10 }\ngoals: [x]\n";
        let plain = Plan::from_yaml(base).unwrap();
        assert_eq!(plain.max_model_calls(), 20);
        assert_eq!(plain.persona_lanes(), vec![None]);
        let with = Plan::from_yaml(&format!(
            "{base}personas: [impatient, power-user, error-prone]\n"
        ))
        .unwrap();
        assert_eq!(with.max_model_calls(), 60);
        assert_eq!(with.persona_lanes().len(), 3);
        let err =
            Plan::from_yaml(&format!("{base}personas: [impatient, impatient]\n")).unwrap_err();
        assert!(
            err.to_string()
                .contains("`impatient` is listed more than once"),
            "{err}"
        );
    }

    #[test]
    fn cost_limits() {
        let mut plan = Plan::from_yaml(
            "name: t\nbase_url: http://localhost/\nbudget: { max_cost_usd: 0.5 }\ngoals: [x]\n",
        )
        .unwrap();
        let limit = plan
            .cost_limit("anthropic/claude-sonnet-5-5")
            .unwrap()
            .unwrap();
        assert_eq!(limit.price.input_per_mtok, 2.0);
        assert_eq!(limit.parallel, 1);
        // $0.10 over 2 calls: the next ($0.05) still fits under $0.50.
        assert!(!limit.reached(Usage {
            calls: 2,
            input_tokens: 50_000,
            output_tokens: 0
        }));
        // $0.40 over 2 calls: the next ($0.20) would cross it.
        assert!(limit.reached(Usage {
            calls: 2,
            input_tokens: 200_000,
            output_tokens: 0
        }));
        // Before the first call nothing is known; only a zero cap stops.
        assert!(!limit.reached(Usage::default()));
        // Three browsers reserve three calls.
        let three = CostLimit {
            parallel: 3,
            ..limit
        };
        assert!(three.reached(Usage {
            calls: 2,
            input_tokens: 100_000,
            output_tokens: 0
        }));
        assert!(plan
            .cost_limit("openai/some-model")
            .unwrap_err()
            .contains("budget.price"));

        plan.budget.price = Some(Price {
            input_per_mtok: 1.0,
            output_per_mtok: 1.0,
        });
        assert!(plan.cost_limit("openai/some-model").unwrap().is_some());
        plan.budget.max_cost_usd = None;
        assert_eq!(plan.cost_limit("openai/some-model"), Ok(None));
    }

    #[test]
    fn rejects_provider_settings_as_secrets() {
        let yaml =
            "name: t\nbase_url: http://localhost/\nsecrets: [USER, OPENAI_API_KEY]\ngoals: [x]\n";
        let err = Plan::from_yaml(yaml).unwrap_err().to_string();
        assert!(
            err.contains("`OPENAI_API_KEY` is a model provider setting"),
            "{err}"
        );
    }

    #[test]
    fn rejects_bad_cost_settings() {
        for budget in [
            "{ max_cost_usd: 0 }",
            "{ max_cost_usd: -1 }",
            "{ price: { input_per_mtok: -1, output_per_mtok: 1 } }",
        ] {
            let yaml =
                format!("name: t\nbase_url: http://localhost/\nbudget: {budget}\ngoals: [x]\n");
            assert!(Plan::from_yaml(&yaml).is_err(), "{budget}");
        }
    }

    const EXAMPLE: &str = r#"
name: Checkout
base_url: http://localhost:3000
browsers: [chromium, firefox]
budget: { max_steps: 25 }
goals:
  - Log in with the test account
  - Complete checkout
"#;

    #[test]
    fn parses_example_plan() {
        let plan = Plan::from_yaml(EXAMPLE).unwrap();
        assert_eq!(plan.browsers, vec![Engine::Chromium, Engine::Firefox]);
        assert_eq!(plan.budget.max_steps, 25);
        assert_eq!(plan.goals.len(), 2);
    }

    #[test]
    fn with_browsers_overrides_and_validates() {
        let plan = Plan::from_yaml(
            "name: t\nbase_url: http://localhost/\nbrowsers: [chromium, firefox, webkit]\ngoals: [x]\n",
        )
        .unwrap();
        let one = plan.clone().with_browsers(vec![Engine::Webkit]).unwrap();
        assert_eq!(one.browsers, vec![Engine::Webkit]);
        assert!(plan.clone().with_browsers(vec![]).is_err());
        assert!(plan
            .with_browsers(vec![Engine::Chromium, Engine::Chromium])
            .is_err());
    }

    #[test]
    fn defaults_to_chromium() {
        let plan =
            Plan::from_yaml("name: x\nbase_url: https://example.com\ngoals: [Open home]").unwrap();
        assert_eq!(plan.browsers, vec![Engine::Chromium]);
        assert_eq!(plan.budget.max_steps, 40);
    }

    #[test]
    fn rejects_plan_without_goals() {
        let err = Plan::from_yaml("name: x\nbase_url: https://example.com\ngoals: []").unwrap_err();
        assert!(matches!(err, PlanError::Invalid(_)));
    }

    #[test]
    fn rejects_bad_secret_names() {
        let err = Plan::from_yaml("name: x\nbase_url: http://x/\nsecrets: [my-pass]\ngoals: [a]")
            .unwrap_err();
        assert!(err.to_string().contains("my-pass"));
    }

    #[test]
    fn scope_includes_base_url_and_extra_origins() {
        let plan = Plan::from_yaml(
            "name: x\nbase_url: http://localhost:3000/app\nallowed_origins: [https://login.example.com/]\ngoals: [a]",
        )
        .unwrap();
        assert_eq!(
            plan.scope().origins(),
            ["http://localhost:3000", "https://login.example.com"]
        );
        let err =
            Plan::from_yaml("name: x\nbase_url: http://x/\nallowed_origins: [login]\ngoals: [a]")
                .unwrap_err();
        assert!(err.to_string().contains("allowed_origins"));
    }

    #[test]
    fn rejects_duplicate_browsers() {
        let err = Plan::from_yaml(
            "name: x\nbase_url: http://x/\nbrowsers: [firefox, chromium, firefox]\ngoals: [a]",
        )
        .unwrap_err();
        assert!(err.to_string().contains("more than once"));
    }

    #[test]
    fn example_plans_are_valid() {
        for (name, text) in [
            ("smoke", include_str!("../../../examples/plans/smoke.yaml")),
            (
                "checkout",
                include_str!("../../../examples/plans/checkout.yaml"),
            ),
            (
                "explore",
                include_str!("../../../examples/plans/explore.yaml"),
            ),
        ] {
            Plan::from_yaml(text).unwrap_or_else(|e| panic!("{name}.yaml: {e}"));
        }
    }

    #[test]
    fn explore_mode_needs_no_goals() {
        let plan = Plan::from_yaml("name: x\nbase_url: http://x/\nmode: explore").unwrap();
        assert_eq!(plan.mode, Mode::Explore);
        assert_eq!(plan.goals, [DEFAULT_EXPLORE_GOAL]);
        let plan =
            Plan::from_yaml("name: x\nbase_url: http://x/\nmode: explore\ngoals: [Checkout]")
                .unwrap();
        assert_eq!(plan.goals, ["Checkout"]);
        assert!(Plan::from_yaml("name: x\nbase_url: http://x/").is_err());
    }

    #[test]
    fn rejects_non_http_url() {
        let err = Plan::from_yaml("name: x\nbase_url: file:///etc\ngoals: [a]").unwrap_err();
        assert!(matches!(err, PlanError::Invalid(_)));
    }
}
