//! GenAI/LLM token usage API endpoints
//!
//! The endpoint handlers are grouped by family in child modules:
//! - [`cost`]: token usage, pricing and cost analytics
//! - [`latency`]: latency, timing and throughput analytics
//! - [`reliability`]: errors, retries and run-health analytics
//! - [`behavior`]: agent, workflow and selection analytics
//!
//! This module holds the shared query types, filter parsing, response/error
//! helpers and route registration; every handler is re-exported here so the
//! public API paths stay unchanged.

use crate::server::AppState;
use axum::{http::StatusCode, response::Json, routing::get, Router};
use otelite_core::api::ErrorResponse;
use otelite_core::filters::{GenAiFilters, FILTER_DIMENSIONS};
use serde::{Deserialize, Serialize};

mod behavior;
mod cost;
mod latency;
mod reliability;

pub use behavior::*;
pub use cost::*;
pub use latency::*;
pub use reliability::*;

/// Error type returned by GenAI handlers.
pub(crate) type ApiError = (StatusCode, Json<ErrorResponse>);

/// Wrapper for array-shaped GenAI responses so every endpoint can echo the
/// filter dimensions it actually applied (`filters_applied`).
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct GenAiItemsResponse {
    /// Response items (the same rows the endpoint returned before #135)
    pub items: serde_json::Value,
    /// Filter dimensions this endpoint actually applied
    pub filters_applied: Vec<String>,
}

/// Map a storage failure to the standard 500 response.
pub(crate) fn storage_error(context: &str, error: impl std::fmt::Display) -> ApiError {
    storage_error_message(format!("{context}: {error}"))
}

/// Map a ready-made storage error message to the standard 500 response.
fn storage_error_message(message: impl Into<String>) -> ApiError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse::storage_error(message)),
    )
}

/// Serialize items into the standard GenAI envelope, mapping serialization
/// failures to the same storage-error response as query failures.
pub(crate) fn items_response<T: Serialize>(
    items: &T,
    serialize_context: &str,
    filters: Option<&GenAiFilters>,
) -> Result<Json<GenAiItemsResponse>, ApiError> {
    let items = serde_json::to_value(items).map_err(|e| storage_error(serialize_context, e))?;
    Ok(Json(GenAiItemsResponse {
        items,
        filters_applied: filters
            .map(|f| f.applied(&FILTER_DIMENSIONS))
            .unwrap_or_default(),
    }))
}

/// Every GenAI endpoint accepts the five filter-bar dimensions as query
/// params (#135); each endpoint applies the subset it genuinely supports
/// and echoes that set back as `filters_applied`. Unsupported params are
/// ignored — never a 400.
/// Build a `GenAiFilters` from a query struct carrying the five filter
/// fields.
macro_rules! genai_filter_impl {
    ($t:ident) => {
        impl $t {
            /// Build the effective filter set from this query (borrowing —
            /// the handler still needs the raw query fields).
            fn filters(&self) -> GenAiFilters {
                GenAiFilters {
                    agent: self.agent.clone(),
                    model: self.model.clone(),
                    // The filter bar sends a single exact model; the
                    // repeatable `models` patterns are CLI-only for now.
                    models: None,
                    provider: self.provider.clone(),
                    project: self.project.clone(),
                    session: self.session.clone(),
                }
            }
        }
    };
}

/// Query parameters for top-sessions endpoints
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct TopGroupQuery {
    pub start_time: Option<i64>,
    pub end_time: Option<i64>,
    pub limit: Option<usize>,
    /// Agent family filter: `claude`, `opencode`, or `codex`
    pub agent: Option<String>,
    /// Model name filter
    pub model: Option<String>,
    /// Provider filter
    pub provider: Option<String>,
    /// Project id filter (opencode data only)
    pub project: Option<String>,
    /// Session id filter
    pub session: Option<String>,
}

/// Query parameters shared by the new per-model analytics endpoints.
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct ModelAnalyticsQuery {
    pub start_time: Option<i64>,
    pub end_time: Option<i64>,
    /// Agent family filter: `claude`, `opencode`, or `codex`
    pub agent: Option<String>,
    /// Model name filter
    pub model: Option<String>,
    /// Provider filter
    pub provider: Option<String>,
    /// Project id filter (opencode data only)
    pub project: Option<String>,
    /// Session id filter
    pub session: Option<String>,
}

/// Query parameters for time-series endpoints.
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct TimeSeriesQuery {
    pub start_time: Option<i64>,
    pub end_time: Option<i64>,
    /// Bucket size in seconds (default 3600 = 1 hour).
    pub bucket_secs: Option<u64>,
    /// Span filter: "llm" (default) = LLM spans only; "all" = all OTel spans grouped by name.
    pub span_filter: Option<String>,
    /// Agent family filter: `claude`, `opencode`, or `codex`
    pub agent: Option<String>,
    /// Model name filter
    pub model: Option<String>,
    /// Provider filter
    pub provider: Option<String>,
    /// Project id filter (opencode data only)
    pub project: Option<String>,
    /// Session id filter
    pub session: Option<String>,
}

/// Query parameters for time-series endpoints that also accept a model filter.
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct ModelTimeSeriesQuery {
    pub start_time: Option<i64>,
    pub end_time: Option<i64>,
    /// Bucket size in seconds (default 3600 = 1 hour).
    pub bucket_secs: Option<u64>,
    /// Optional model filter (e.g. "claude-opus-4-7").
    /// Agent family filter: `claude`, `opencode`, or `codex`
    pub agent: Option<String>,
    /// Model name filter
    pub model: Option<String>,
    /// Provider filter
    pub provider: Option<String>,
    /// Project id filter (opencode data only)
    pub project: Option<String>,
    /// Session id filter
    pub session: Option<String>,
    /// Span filter: "llm" (default) = LLM spans only; "all" = all OTel spans grouped by name.
    pub span_filter: Option<String>,
}

/// Query parameters for endpoints that only filter by time.
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct TimeRangeQuery {
    pub start_time: Option<i64>,
    pub end_time: Option<i64>,
    /// Agent family filter: `claude`, `opencode`, or `codex`
    pub agent: Option<String>,
    /// Model name filter
    pub model: Option<String>,
    /// Provider filter
    pub provider: Option<String>,
    /// Project id filter (opencode data only)
    pub project: Option<String>,
    /// Session id filter
    pub session: Option<String>,
}

genai_filter_impl!(TokenUsageQuery);
genai_filter_impl!(CostSeriesQuery);
genai_filter_impl!(FinishReasonsQuery);
genai_filter_impl!(LatencyQuery);
genai_filter_impl!(ErrorRateQuery);
genai_filter_impl!(ModelAnalyticsQuery);
genai_filter_impl!(CacheQuery);
genai_filter_impl!(ModelTimeSeriesQuery);
genai_filter_impl!(TopSpansQuery);
genai_filter_impl!(TopGroupQuery);
genai_filter_impl!(LatencyPercentileQuery);
genai_filter_impl!(DistributionQuery);
genai_filter_impl!(ToolUsageQuery);
genai_filter_impl!(RetryStatsQuery);
genai_filter_impl!(RecentRetriesQuery);
genai_filter_impl!(RetrievalStatsQuery);
genai_filter_impl!(TimeRangeQuery);
genai_filter_impl!(TimeSeriesQuery);

/// Register every GenAI endpoint on the shared API router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/genai/usage", get(get_token_usage))
        .route("/api/genai/cost_series", get(get_cost_series))
        .route("/api/genai/top_spans", get(get_top_spans))
        .route("/api/genai/retries", get(get_recent_retries))
        .route("/api/genai/top_sessions", get(get_top_sessions))
        .route(
            "/api/genai/context_composition",
            get(get_context_composition),
        )
        .route("/api/genai/top_conversations", get(get_top_conversations))
        .route("/api/genai/finish_reasons", get(get_finish_reasons))
        .route("/api/genai/latency_stats", get(get_latency_stats))
        .route(
            "/api/genai/latency_percentiles",
            get(get_latency_percentiles),
        )
        .route("/api/genai/distributions", get(get_distributions))
        .route("/api/genai/capabilities", get(get_genai_capabilities))
        .route("/api/genai/model-performance", get(get_model_performance))
        .route("/api/genai/error_rate", get(get_error_rate))
        .route("/api/genai/tool_usage", get(get_tool_usage))
        .route("/api/genai/retry_stats", get(get_retry_stats))
        .route("/api/genai/retrieval_stats", get(get_retrieval_stats))
        .route("/api/genai/pricing_metadata", get(get_pricing_metadata))
        .route(
            "/api/genai/agent_framework_defs",
            get(get_agent_framework_defs),
        )
        .route("/api/genai/truncation_rate", get(get_truncation_rate))
        .route("/api/genai/cache_hit_rate", get(get_cache_hit_rate))
        .route("/api/genai/agent_roles", get(get_agent_roles))
        .route("/api/genai/reasoning_share", get(get_reasoning_share))
        .route("/api/genai/agents", get(get_agents))
        .route("/api/genai/projects", get(get_projects))
        .route("/api/genai/provider_mix", get(get_provider_mix))
        .route(
            "/api/genai/request_param_profile",
            get(get_request_param_profile),
        )
        .route("/api/genai/conversation_depth", get(get_conversation_depth))
        .route("/api/genai/latency_series", get(get_latency_series))
        .route("/api/genai/calls_series", get(get_calls_series))
        .route("/api/genai/latency_by_context", get(get_latency_by_context))
        .route("/api/genai/error_types", get(get_error_types))
        .route("/api/genai/model_drift", get(get_model_drift))
        .route("/api/genai/tool_approvals", get(get_tool_approvals))
        .route("/api/genai/stop_reasons", get(get_stop_reasons))
        .route("/api/genai/context_type_split", get(get_context_type_split))
        .route("/api/genai/tool_errors", get(get_tool_errors))
        .route("/api/genai/hour_of_day", get(get_hour_of_day))
        .route("/api/genai/effort_breakdown", get(get_effort_breakdown))
        .route("/api/genai/efficiency_stats", get(get_efficiency_stats))
        .route("/api/genai/codex_ttft", get(get_codex_ttft))
        .route("/api/genai/project_rollup", get(get_agent_project_rollup))
        .route("/api/genai/mcp_health", get(get_mcp_health))
        .route("/api/genai/guardian_stats", get(get_guardian_stats))
        .route("/api/genai/multi_agent_stats", get(get_multi_agent_stats))
        .route(
            "/api/genai/codex_turn_breakdown",
            get(get_codex_turn_breakdown),
        )
        .route("/api/genai/codex_idle_ratio", get(get_codex_idle_ratio))
        .route("/api/genai/session_duration", get(get_session_duration))
        .route("/api/genai/loc_efficiency", get(get_loc_efficiency))
        .route("/api/genai/rare_tool_sessions", get(get_rare_tool_sessions))
        .route(
            "/api/genai/human_response_latency",
            get(get_human_response_latency),
        )
        .route(
            "/api/genai/session_model_breakdown",
            get(get_session_model_breakdown),
        )
        .route("/api/genai/speed_distribution", get(get_speed_distribution))
        .route("/api/genai/cross_tool_ttft", get(get_cross_tool_ttft))
        .route("/api/genai/hook_overhead", get(get_hook_overhead))
        .route("/api/genai/bob_hook_overhead", get(get_bob_hook_overhead))
        .route(
            "/api/genai/tool_switch_overhead",
            get(get_tool_switch_overhead),
        )
        .route("/api/genai/tool_failure_rates", get(get_tool_failure_rates))
        .route("/api/genai/daily_tool_mix", get(get_daily_tool_mix))
        .route("/api/genai/productivity", get(get_productivity))
        .route("/api/genai/cost_projection", get(get_cost_projection))
        .route("/api/genai/cost_by_project", get(get_cost_by_project))
        .route("/api/genai/session_depth_cost", get(get_session_depth_cost))
        .route("/api/genai/time_in_tool", get(get_time_in_tool))
        .route("/api/genai/skill_activity", get(get_skill_activity))
        .route("/api/genai/skill_outcomes", get(get_skill_outcomes))
        .route(
            "/api/genai/model_selection_heatmap",
            get(get_model_selection_heatmap),
        )
        .route(
            "/api/genai/session_quality_summary",
            get(get_session_quality_summary),
        )
        .route("/api/genai/recent_errors", get(get_recent_errors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_error_maps_context_and_detail() {
        let (status, Json(body)) = storage_error("query token usage", "disk full");

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body.code, "STORAGE_ERROR");
        assert_eq!(
            body.error,
            "Storage operation failed: query token usage: disk full"
        );
    }

    #[test]
    fn items_response_serializes_items_and_filters() {
        let filters = GenAiFilters {
            model: Some("claude-sonnet-5".to_string()),
            ..Default::default()
        };
        let Json(response) =
            items_response(&vec![1, 2], "serialize test items", Some(&filters)).unwrap();

        assert_eq!(response.items, serde_json::json!([1, 2]));
        assert_eq!(response.filters_applied, vec!["model"]);

        let Json(static_response) = items_response(&vec![3], "serialize test items", None).unwrap();
        assert_eq!(static_response.items, serde_json::json!([3]));
        assert!(static_response.filters_applied.is_empty());
    }
}
