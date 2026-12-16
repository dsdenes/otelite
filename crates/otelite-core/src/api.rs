//! Shared API response types for Otelite
//!
//! This module defines the canonical API response structures used across
//! otelite-server, otelite-cli, and otelite-tui. All types derive both Serialize
//! and Deserialize to support both server-side serialization and client-side
//! deserialization.

#[macro_use]
mod macros;

mod agents;
mod context;
mod cost_efficiency;
mod genai;
mod genai_metrics;
mod insights;
mod metrics;
mod providers;
mod session_activity;
mod session_reporting;
mod sessions;
mod telemetry;

pub use agents::*;
pub use context::*;
pub use cost_efficiency::*;
pub use genai::*;
pub use genai_metrics::*;
pub use insights::*;
pub use metrics::*;
pub use providers::*;
pub use session_activity::*;
pub use session_reporting::*;
pub use sessions::*;
pub use telemetry::*;

#[cfg(test)]
mod project_rollup_tests {
    use super::*;
    use crate::pricing::PricingDatabase;

    fn priced_db() -> PricingDatabase {
        // $2.5/M input, $10/M output.
        PricingDatabase::from_litellm_json(
            r#"{ "m1": { "input_cost_per_token": 2.5e-6, "output_cost_per_token": 1e-5 } }"#,
        )
        .unwrap()
    }

    fn usage(input: u64, output: u64) -> AgentTokenUsage {
        AgentTokenUsage {
            input,
            output,
            cache_read: 0,
            cache_write: 0,
            reasoning: 0,
        }
    }

    fn storage(
        project_id: &str,
        sessions: u64,
        counter: Option<f64>,
        disjoint: bool,
        models: Vec<(&str, AgentTokenUsage)>,
    ) -> ProjectRollupStorage {
        ProjectRollupStorage {
            project_id: project_id.to_string(),
            sessions,
            counter_cost_usd: counter,
            counter_disjoint_from_tokens: disjoint,
            models: models
                .into_iter()
                .map(|(m, t)| (m.to_string(), t))
                .collect(),
        }
    }

    #[test]
    fn enrich_actual_counter_wins_over_estimate() {
        let r = storage("p1", 4, Some(1.2), false, vec![("m1", usage(1_000, 100))])
            .enrich(&priced_db());
        assert_eq!(r.cost_usd, Some(1.2), "opencode's counter is authoritative");
        assert_eq!(r.cost_source.as_deref(), Some("actual"));
        assert_eq!(r.sessions, 4);
        assert_eq!(r.tokens.input, 1_000);
        // top models still priced individually
        assert_eq!(r.top_models.len(), 1);
        assert!(
            (r.top_models[0].cost_usd.unwrap() - (1000.0 * 2.5e-6 + 100.0 * 1e-5)).abs() < 1e-9
        );
    }

    #[test]
    fn enrich_estimated_when_no_counter() {
        let r = storage(
            "unattributed",
            2,
            None,
            true,
            vec![("m1", usage(1_000, 100))],
        )
        .enrich(&priced_db());
        // 1000 x 2.5e-6 + 100 x 1e-5 = 0.0025 + 0.001 = 0.0035
        assert!((r.cost_usd.unwrap() - 0.0035).abs() < 1e-9);
        assert_eq!(r.cost_source.as_deref(), Some("estimated"));
    }

    #[test]
    fn enrich_mixed_adds_disjoint_costs() {
        // counter covers label-less opencode sessions; models price
        // codex/claude tokens — disjoint, so they add.
        let r = storage(
            "unattributed",
            3,
            Some(0.5),
            true,
            vec![("m1", usage(1_000, 100))],
        )
        .enrich(&priced_db());
        assert!((r.cost_usd.unwrap() - (0.5 + 0.0035)).abs() < 1e-9);
        assert_eq!(r.cost_source.as_deref(), Some("mixed"));
    }

    #[test]
    fn enrich_zero_disjoint_counter_is_not_a_source() {
        let r = storage(
            "unattributed",
            1,
            Some(0.0),
            true,
            vec![("m1", usage(1_000, 0))],
        )
        .enrich(&priced_db());
        assert!((r.cost_usd.unwrap() - 0.0025).abs() < 1e-9);
        assert_eq!(
            r.cost_source.as_deref(),
            Some("estimated"),
            "a $0 counter must not upgrade the source to mixed"
        );
    }

    #[test]
    fn enrich_no_pricing_gives_null_cost() {
        let r = storage(
            "p1",
            1,
            None,
            false,
            vec![("unknown-model", usage(100, 100))],
        )
        .enrich(&PricingDatabase::empty());
        assert_eq!(r.cost_usd, None, "never a fabricated zero");
        assert_eq!(r.cost_source.as_deref(), Some("estimated"));
        assert_eq!(r.top_models[0].cost_usd, None);
    }

    #[test]
    fn enrich_unpriced_models_sort_last() {
        let r = storage(
            "p1",
            1,
            None,
            false,
            vec![("m1", usage(10, 0)), ("unknown-model", usage(9_999, 0))],
        )
        .enrich(&priced_db());
        assert_eq!(
            r.top_models
                .iter()
                .map(|m| m.model.as_str())
                .collect::<Vec<_>>(),
            vec!["m1", "unknown-model"],
            "priced model sorts ahead of a bigger unpriced one"
        );
    }

    #[test]
    fn enrich_caps_top_models_at_five() {
        let names: Vec<String> = (0..7).map(|i| format!("m{i}")).collect();
        let models: Vec<(&str, AgentTokenUsage)> =
            names.iter().map(|n| (n.as_str(), usage(1, 1))).collect();
        let r = storage("p1", 1, None, false, models).enrich(&priced_db());
        assert_eq!(r.top_models.len(), 5);
    }

    #[test]
    fn fold_tokens_sums_all_categories() {
        let mut a = AgentTokenUsage {
            input: 1,
            output: 2,
            cache_read: 3,
            cache_write: 4,
            reasoning: 5,
        };
        a.fold_tokens(usage(10, 20));
        assert_eq!(a.input, 11);
        assert_eq!(a.output, 22);
        assert_eq!(a.cache_read, 3);
        assert_eq!(a.cache_write, 4);
        assert_eq!(a.reasoning, 5);
    }

    #[test]
    fn test_log_entry_preserves_original_severity_text() {
        let mut record = crate::telemetry::LogRecord::new(
            crate::telemetry::log::SeverityLevel::Info,
            "severity-reproduction",
            1,
        );
        record.severity_text = Some("Information".to_string());

        let entry: LogEntry = record.into();

        assert_eq!(entry.severity, "INFO");
        assert_eq!(entry.severity_text.as_deref(), Some("Information"));
    }

    #[test]
    fn test_log_entry_derives_severity_text_when_absent() {
        let record = crate::telemetry::LogRecord::new(
            crate::telemetry::log::SeverityLevel::Warn,
            "no text",
            1,
        );

        let entry: LogEntry = record.into();

        assert_eq!(entry.severity, "WARN");
        assert_eq!(entry.severity_text.as_deref(), Some("WARN"));
    }
}
