//! Token usage and cost.

use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// Tokens spent on model calls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub calls: u64,
    /// Prompt tokens, including cached ones.
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// Price of a model in US dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
}

impl Price {
    pub const FREE: Price = Price {
        input_per_mtok: 0.0,
        output_per_mtok: 0.0,
    };

    pub fn cost(&self, usage: Usage) -> f64 {
        (usage.input_tokens as f64 * self.input_per_mtok
            + usage.output_tokens as f64 * self.output_per_mtok)
            / 1_000_000.0
    }
}

/// Built-in prices for a `provider/model` spec, when known. Prices change:
/// plans can set `budget.price` to override. Cache discounts are ignored,
/// so estimates err on the high side.
pub fn known_price(spec: &str) -> Option<Price> {
    let (provider, model) = spec.split_once('/')?;
    let p = |input_per_mtok, output_per_mtok| {
        Some(Price {
            input_per_mtok,
            output_per_mtok,
        })
    };
    match provider {
        // Local or scripted: nothing to pay.
        "ollama" | "scripted" => Some(Price::FREE),
        // Anthropic first-party list prices (USD per million tokens).
        "anthropic" => {
            const TABLE: &[(&str, f64, f64)] = &[
                ("claude-fable-5-2", 8.0, 40.0),
                ("claude-fable-5-1", 10.0, 50.0),
                ("claude-fable-5", 10.0, 50.0),
                ("claude-opus-5-5", 4.0, 20.0),
                ("claude-opus-5", 5.0, 25.0),
                ("claude-opus-4", 5.0, 25.0), // 4.5 and later
                ("claude-opus-4-0", 15.0, 75.0),
                ("claude-opus-4-1", 15.0, 75.0),
                ("claude-opus-4-2025", 15.0, 75.0), // dated Opus 4.0 ids
                ("claude-sonnet-5", 2.0, 10.0),
                ("claude-sonnet-4", 3.0, 15.0),
                ("claude-haiku-5-5", 0.10, 0.50),
                ("claude-haiku-4", 1.0, 5.0),
            ];
            // Longest matching prefix wins (claude-opus-5-5 before claude-opus-5).
            TABLE
                .iter()
                .filter(|(prefix, _, _)| model.starts_with(prefix))
                .max_by_key(|(prefix, _, _)| prefix.len())
                .and_then(|&(_, i, o)| p(i, o))
        }
        _ => None,
    }
}

/// Thread-safe running total, kept by each provider.
#[derive(Debug, Default)]
pub struct UsageMeter(Mutex<Usage>);

impl UsageMeter {
    pub fn record(&self, input_tokens: u64, output_tokens: u64) {
        let mut u = self.0.lock().unwrap_or_else(|e| e.into_inner());
        u.calls += 1;
        u.input_tokens += input_tokens;
        u.output_tokens += output_tokens;
    }

    pub fn total(&self) -> Usage {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_known_models_by_longest_prefix() {
        assert_eq!(
            known_price("anthropic/claude-opus-5-5")
                .unwrap()
                .input_per_mtok,
            4.0
        );
        assert_eq!(
            known_price("anthropic/claude-opus-5")
                .unwrap()
                .input_per_mtok,
            5.0
        );
        assert_eq!(
            known_price("anthropic/claude-sonnet-5-5")
                .unwrap()
                .output_per_mtok,
            10.0
        );
        assert_eq!(known_price("ollama/qwen3:8b"), Some(Price::FREE));
        assert_eq!(
            known_price("anthropic/claude-opus-4-1")
                .unwrap()
                .input_per_mtok,
            15.0
        );
        assert_eq!(
            known_price("anthropic/claude-opus-4-20250514")
                .unwrap()
                .output_per_mtok,
            75.0
        );
        assert_eq!(
            known_price("anthropic/claude-opus-4-6")
                .unwrap()
                .input_per_mtok,
            5.0
        );
        assert_eq!(known_price("anthropic/claude-unknown"), None);
        assert_eq!(known_price("openai/gpt-x"), None);
    }

    #[test]
    fn cost_and_meter() {
        let m = UsageMeter::default();
        m.record(1_000_000, 0);
        m.record(500_000, 100_000);
        let u = m.total();
        assert_eq!(
            (u.calls, u.input_tokens, u.output_tokens),
            (2, 1_500_000, 100_000)
        );
        let price = Price {
            input_per_mtok: 2.0,
            output_per_mtok: 10.0,
        };
        assert!((price.cost(u) - 4.0).abs() < 1e-9);
    }
}
