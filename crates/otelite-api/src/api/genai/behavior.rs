//! Agent behavior, workflow and selection GenAI endpoints.

use super::{
    items_response, storage_error, GenAiItemsResponse, ModelAnalyticsQuery, TimeRangeQuery,
    TimeSeriesQuery, TopGroupQuery,
};
use crate::server::AppState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Json,
};
use otelite_core::api::{
    AgentRolesResponse, AgentRollup, AgentRollupResponse, ConversationDepthStats, ErrorResponse,
    GenAiCapabilityResponse, ProjectRollupResponse, ProviderMixResponse, RequestParamProfile,
};
use otelite_core::filters::FILTER_DIMENSIONS;
use serde::{Deserialize, Serialize};

/// Per-session context composition (#113, #244): fixed prompt prefix
/// (minimum cache-read) vs peak context, plus the in-session growth.
/// Sessions without any cache-read telemetry are omitted.
#[utoipa::path(
    get,
    path = "/api/genai/context_composition",
    params(TopGroupQuery),
    responses(
        (
            status = 200,
            description = "Sessions with context composition, fixed_prefix desc",
            body = otelite_core::api::ContextCompositionResponse
        ),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_context_composition(
    State(state): State<AppState>,
    Query(query): Query<TopGroupQuery>,
) -> Result<Json<otelite_core::api::ContextCompositionResponse>, (StatusCode, Json<ErrorResponse>)>
{
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let filters = query.filters();

    let mut sessions = state
        .storage
        .query_context_composition(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query context composition", e))?;
    // The query returns rows in (fixed_prefix desc) order; take the top N.
    sessions.truncate(limit);

    Ok(Json(otelite_core::api::ContextCompositionResponse {
        sessions,
    }))
}

/// Query parameters for the generic distribution endpoint.
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct DistributionQuery {
    /// Metric cohort: session_cost | tool_duration | llm_duration | ttft | output_tokens.
    pub metric: String,
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
    /// Number of buckets (default 20, cap 100).
    pub buckets: Option<usize>,
    /// Binning scale: linear | log (default linear).
    pub scale: Option<String>,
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

/// Generic distribution over a named metric cohort (issue #133). One
/// endpoint serving chart, table and CLI from the same JSON.
/// `session_cost` is resolved here (claude sessions are priced from tokens);
/// the span/metric cohorts are resolved in the storage layer.
#[utoipa::path(
    get,
    path = "/api/genai/distributions",
    params(DistributionQuery),
    responses(
        (status = 200, description = "Distribution buckets + summary stats", body = otelite_core::api::DistributionResponse),
        (status = 400, description = "Invalid metric, scale or buckets", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_distributions(
    State(state): State<AppState>,
    Query(query): Query<DistributionQuery>,
) -> Result<Json<otelite_core::api::DistributionResponse>, (StatusCode, Json<ErrorResponse>)> {
    use otelite_core::distribution;
    use otelite_core::session_cost;

    const KNOWN: &[&str] = &[
        "session_cost",
        "tool_duration",
        "llm_duration",
        "ttft",
        "output_tokens",
    ];
    if !KNOWN.contains(&query.metric.as_str()) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(format!(
                "unknown metric '{}' — expected one of: {}",
                query.metric,
                KNOWN.join(" | ")
            ))),
        ));
    }
    let scale = query.scale.as_deref().unwrap_or("linear");
    if scale != "linear" && scale != "log" {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(format!(
                "unknown scale '{scale}' — expected \"linear\" or \"log\""
            ))),
        ));
    }
    let buckets = query.buckets.unwrap_or(20);
    if buckets == 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(
                "buckets must be a positive integer",
            )),
        ));
    }

    let filters = query.filters();

    let resp = if query.metric == "session_cost" {
        // Same source as the sessions cost panel (#126): opencode's own cost
        // counter ("actual") plus claude sessions priced from tokens.
        let rows = state
            .storage
            .query_session_costs(query.start_time, query.end_time)
            .await
            .map_err(|e| storage_error("query session costs", e))?;
        let pricing = state.pricing.snapshot().await;
        let sessions = session_cost::build_session_costs(rows, &pricing.db);
        let values: Vec<f64> = sessions.iter().filter_map(|s| s.cost_usd).collect();
        distribution::build("session_cost", "usd", scale, buckets, values)
    } else {
        state
            .storage
            .query_distribution(
                &query.metric,
                query.start_time,
                query.end_time,
                &filters,
                buckets,
                scale,
            )
            .await
            .map_err(|e| storage_error("query distribution", e))?
    };

    Ok(Json(resp))
}

/// Get native GenAI telemetry capability coverage and provenance.
#[utoipa::path(
    get,
    path = "/api/genai/capabilities",
    params(ModelAnalyticsQuery),
    responses(
        (status = 200, description = "GenAI telemetry capability report", body = GenAiCapabilityResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_genai_capabilities(
    State(state): State<AppState>,
    Query(query): Query<ModelAnalyticsQuery>,
) -> Result<Json<GenAiCapabilityResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let mut report = state
        .storage
        .query_genai_capabilities(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query GenAI capabilities", e))?;
    report.filters_applied = filters.applied(&FILTER_DIMENSIONS);

    Ok(Json(report))
}

/// Query parameters for tool-usage endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct ToolUsageQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
    /// Maximum number of tools to return (default 20, capped at 100)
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

/// Get aggregated per-tool usage for tool-execution spans.
#[utoipa::path(
    get,
    path = "/api/genai/tool_usage",
    params(ToolUsageQuery),
    responses(
        (status = 200, description = "Tool usage aggregates", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_tool_usage(
    State(state): State<AppState>,
    Query(query): Query<ToolUsageQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let filters = query.filters();
    let rows = state
        .storage
        .query_tool_usage(query.start_time, query.end_time, &filters, limit)
        .await
        .map_err(|e| storage_error("query tool usage", e))?;

    items_response(&rows, "serialize tool_usage", Some(&filters))
}

/// Return the list of agent-framework recognizers (CrewAI, AutoGen, LangGraph).
/// The web UI and any other client consumes this to know which attributes to
/// group under each framework section — keeps the vocabulary in one place.
#[utoipa::path(
    get,
    path = "/api/genai/agent_framework_defs",
    responses(
        (status = 200, description = "Agent framework recognizers"),
    ),
    tag = "genai"
)]
pub async fn get_agent_framework_defs(
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    items_response(
        &otelite_core::agent_frameworks::AGENT_FRAMEWORKS,
        "serialize agent framework defs",
        None,
    )
}

/// Per-harness rollup: sessions, cost, tokens, tool calls and retries for
/// opencode/codex/claude, sorted by cost descending. opencode's cost is its
/// own spend counter ("actual"); codex and claude are estimated from tokens
/// x pricing (their cost counters under-report on the live data).
#[utoipa::path(
    get,
    path = "/api/genai/agents",
    params(TimeSeriesQuery),
    responses(
        (status = 200, description = "Per-harness sessions, cost, tokens, tool calls and retries", body = AgentRollupResponse),
        (status = 400, description = "Invalid bucket_secs", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_agents(
    State(state): State<AppState>,
    Query(query): Query<TimeSeriesQuery>,
) -> Result<Json<AgentRollupResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let bucket_secs = query.bucket_secs.unwrap_or(3600);
    if bucket_secs == 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(
                "bucket_secs must be a positive number of seconds",
            )),
        ));
    }

    let rollups = state
        .storage
        .query_agent_rollup(query.start_time, query.end_time, bucket_secs)
        .await
        .map_err(|e| storage_error("query agent rollup", e))?;

    let pricing = state.pricing.snapshot().await;
    let mut agents: Vec<AgentRollup> = rollups.into_iter().map(|r| r.enrich(&pricing.db)).collect();
    agents.sort_by(|a, b| {
        b.cost_usd
            .unwrap_or(0.0)
            .partial_cmp(&a.cost_usd.unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.agent.cmp(&b.agent))
    });

    Ok(Json(AgentRollupResponse {
        agents,
        filters_applied: filters.applied(&[]),
    }))
}

/// Per-project usage: which project/repo drove the bill. opencode
/// attributes by `project.id`; codex/claude emit no project label today, so
/// their activity lands in the `"unattributed"` row (stated as
/// `cost_source`/`project_id`, not a mapping invented in the query).
#[utoipa::path(
    get,
    path = "/api/genai/projects",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Cost, sessions and tokens per project", body = ProjectRollupResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_projects(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<ProjectRollupResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let rollups = state
        .storage
        .query_project_rollup(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query project rollup", e))?;

    let pricing = state.pricing.snapshot().await;
    let mut projects: Vec<_> = rollups.into_iter().map(|r| r.enrich(&pricing.db)).collect();
    projects.sort_by(|a, b| {
        b.cost_usd
            .unwrap_or(0.0)
            .partial_cmp(&a.cost_usd.unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.project_id.cmp(&b.project_id))
    });

    Ok(Json(ProjectRollupResponse {
        projects,
        filters_applied: filters.applied(&[]),
    }))
}

/// Sub-agent role attribution: cost and tokens per opencode `agent` label.
#[utoipa::path(
    get,
    path = "/api/genai/agent_roles",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Cost and token attribution per sub-agent role", body = AgentRolesResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_agent_roles(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<AgentRolesResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let mut response = state
        .storage
        .query_agent_roles(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query agent roles", e))?;

    // Enrich per-model cost from the pricing table. opencode's own cost
    // counter is zero-valued in the wire data, so tokens x price is the only
    // source. Reasoning tokens are not priced (no separate rate in the
    // pricing table); role.cost covers the top-5 models and is None when any
    // of them lacks pricing (e.g. local models).
    let pricing = state.pricing.snapshot().await;
    for role in &mut response.roles {
        let mut total: f64 = 0.0;
        let mut all_priced = true;
        for m in &mut role.top_models {
            let usage = otelite_core::pricing::TokenUsage {
                input: m.tokens.input,
                output: m.tokens.output,
                cache_creation: m.tokens.cache_write,
                cache_read: m.tokens.cache_read,
            };
            let result = pricing.db.compute_cost(Some(m.model.as_str()), usage, None);
            m.cost = result.cost;
            m.cost_source = Some(result.source.as_str().to_string());
            m.cost_reason = result.reason;
            match result.cost {
                Some(c) => total += c,
                None => all_priced = false,
            }
        }
        role.cost = if all_priced && !role.top_models.is_empty() {
            Some(total)
        } else {
            None
        };
    }
    response.filters_applied = filters.applied(&[]);

    Ok(Json(response))
}

/// Provider × model mix: tokens, sessions and estimated cost per provider
/// and model, across opencode, codex and claude_code.
#[utoipa::path(
    get,
    path = "/api/genai/provider_mix",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Provider x model token and cost mix", body = ProviderMixResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_provider_mix(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<ProviderMixResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let mut response = state
        .storage
        .query_provider_mix(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query provider mix", e))?;

    // Enrich per-model cost from the pricing table (opencode's own cost
    // counter is zero-valued in the wire data, so tokens x price is the
    // source; reasoning tokens are not priced). Provider cost covers its
    // priced models; None when none of them has known pricing.
    let pricing = state.pricing.snapshot().await;
    for provider in &mut response.providers {
        let mut total: f64 = 0.0;
        let mut any_priced = false;
        for m in &mut provider.models {
            let usage = otelite_core::pricing::TokenUsage {
                input: m.tokens.input,
                output: m.tokens.output,
                cache_creation: m.tokens.cache_write,
                cache_read: m.tokens.cache_read,
            };
            let result = pricing.db.compute_cost(Some(m.model.as_str()), usage, None);
            if let Some(c) = result.cost {
                total += c;
                any_priced = true;
            }
            m.cost_usd = result.cost;
            m.cost_source = Some(result.source.as_str().to_string());
        }
        provider.cost_usd = if any_priced { Some(total) } else { None };
    }
    response.filters_applied = filters.applied(&[]);

    Ok(Json(response))
}

/// Distribution of request parameter settings (temperature, max_tokens).
#[utoipa::path(
    get,
    path = "/api/genai/request_param_profile",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Request parameter profile", body = RequestParamProfile),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_request_param_profile(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<RequestParamProfile>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let mut profile = state
        .storage
        .query_request_param_profile(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query request param profile", e))?;
    profile.filters_applied = filters.applied(&FILTER_DIMENSIONS);

    Ok(Json(profile))
}

/// Turn-count distribution across conversations.
#[utoipa::path(
    get,
    path = "/api/genai/conversation_depth",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Conversation depth statistics", body = ConversationDepthStats),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_conversation_depth(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<ConversationDepthStats>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let mut stats = state
        .storage
        .query_conversation_depth(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query conversation depth", e))?;
    stats.filters_applied = filters.applied(&FILTER_DIMENSIONS);

    Ok(Json(stats))
}

/// LLM call volume over time (parallel to cost_series).
#[utoipa::path(
    get,
    path = "/api/genai/calls_series",
    params(TimeSeriesQuery),
    responses(
        (status = 200, description = "Calls per time bucket", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_calls_series(
    State(state): State<AppState>,
    Query(query): Query<TimeSeriesQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let bucket_secs = query.bucket_secs.unwrap_or(3600).clamp(60, 86400);
    let all_spans = query.span_filter.as_deref() == Some("all");
    let rows = state
        .storage
        .query_calls_series(
            query.start_time,
            query.end_time,
            &filters,
            bucket_secs,
            all_spans,
        )
        .await
        .map_err(|e| storage_error("query calls series", e))?;
    items_response(&rows, "serialize calls_series", Some(&filters))
}

/// Token usage broken down by llm_request.context type.
#[utoipa::path(
    get,
    path = "/api/genai/context_type_split",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Context type token split", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_context_type_split(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_context_type_split(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query context type split", e))?;
    items_response(&rows, "serialize context_type_split", Some(&filters))
}

/// Top error messages from failed tool executions.
#[utoipa::path(
    get,
    path = "/api/genai/tool_errors",
    params(ToolUsageQuery),
    responses(
        (status = 200, description = "Tool error messages", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_tool_errors(
    State(state): State<AppState>,
    Query(query): Query<ToolUsageQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let limit = query.limit.unwrap_or(30).clamp(1, 100);
    let filters = query.filters();
    let rows = state
        .storage
        .query_tool_errors(query.start_time, query.end_time, &filters, limit)
        .await
        .map_err(|e| storage_error("query tool errors", e))?;
    items_response(&rows, "serialize tool_errors", Some(&filters))
}

/// Hour-of-day activity distribution (UTC).
#[utoipa::path(
    get,
    path = "/api/genai/hour_of_day",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Hour-of-day buckets", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_hour_of_day(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_hour_of_day(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query hour of day", e))?;
    items_response(&rows, "serialize hour_of_day", Some(&filters))
}

/// Per-project token + commit rollup across all agents (#160).
#[utoipa::path(
    get,
    path = "/api/genai/project_rollup",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Per-project rollup", body = otelite_core::api::AgentProjectRollupResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_agent_project_rollup(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::AgentProjectRollupResponse>, (StatusCode, Json<ErrorResponse>)>
{
    let mut response = state
        .storage
        .query_agent_project_rollup(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query project rollup", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Codex multi-agent spawn/resume topology by role (#163).
#[utoipa::path(
    get,
    path = "/api/genai/multi_agent_stats",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Multi-agent topology", body = otelite_core::api::MultiAgentStatsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_multi_agent_stats(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::MultiAgentStatsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_multi_agent_stats(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query multi_agent stats", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Codex turn busy vs idle breakdown per model and project (#164).
#[utoipa::path(
    get,
    path = "/api/genai/codex_turn_breakdown",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Codex turn busy/idle breakdown", body = otelite_core::api::CodexTurnBreakdownResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_codex_turn_breakdown(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::CodexTurnBreakdownResponse>, (StatusCode, Json<ErrorResponse>)>
{
    let mut response = state
        .storage
        .query_codex_turn_breakdown(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query codex_turn_breakdown", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Codex idle-ratio series per UTC day (#181): how the model-wait
/// share of turn time trends over time. High ratio = the model is the
/// bottleneck; low ratio = tool execution dominates.
#[utoipa::path(
    get,
    path = "/api/genai/codex_idle_ratio",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Per-day Codex idle ratio series", body = otelite_core::api::CodexIdleRatioResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_codex_idle_ratio(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::CodexIdleRatioResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_codex_idle_ratio_series(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query codex_idle_ratio", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Session × model cross-tab: tokens and cost per (session_id, model) pair (#115).
#[utoipa::path(
    get,
    path = "/api/genai/session_model_breakdown",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Session × model cross-tab", body = otelite_core::api::SessionModelBreakdown),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_session_model_breakdown(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::SessionModelBreakdown>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_session_model_breakdown(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query session_model_breakdown", e))?;
    // Enrich each row with pricing cost from model identifier.
    let pricing_db = state.pricing.snapshot().await;
    for row in &mut response.rows {
        let usage = otelite_core::pricing::TokenUsage {
            input: row.input_tokens,
            output: row.output_tokens,
            cache_creation: 0,
            cache_read: 0,
        };
        let cr = pricing_db.db.compute_cost(Some(&row.model), usage, None);
        row.cost = cr.cost;
    }
    // Re-sort by cost desc (nulls last), then requests desc.
    response.rows.sort_by(|a, b| match (a.cost, b.cost) {
        (Some(ac), Some(bc)) => bc.partial_cmp(&ac).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => b.requests.cmp(&a.requests),
    });
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Codex skill injection activity.
#[utoipa::path(
    get,
    path = "/api/genai/skill_activity",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Skill injection counts by skill name and invoke type", body = otelite_core::api::SkillActivityResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_skill_activity(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::SkillActivityResponse>, (StatusCode, Json<ErrorResponse>)> {
    let response = state
        .storage
        .query_skill_activity(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query skill_activity", e))?;
    Ok(Json(response))
}

#[utoipa::path(
    get,
    path = "/api/genai/skill_outcomes",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Token comparison for sessions with vs without each skill", body = otelite_core::api::SkillOutcomesResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_skill_outcomes(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::SkillOutcomesResponse>, (StatusCode, Json<ErrorResponse>)> {
    let response = state
        .storage
        .query_skill_outcomes(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query skill_outcomes", e))?;
    Ok(Json(response))
}

#[utoipa::path(
    get,
    path = "/api/genai/model_selection_heatmap",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Model-selection heatmap: (role, tool, model) → request count and token share", body = otelite_core::api::ModelSelectionHeatmapResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_model_selection_heatmap(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::ModelSelectionHeatmapResponse>, (StatusCode, Json<ErrorResponse>)>
{
    let response = state
        .storage
        .query_model_selection_heatmap(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query model_selection_heatmap", e))?;
    Ok(Json(response))
}
