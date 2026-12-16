//! Reliability, error and retry GenAI endpoints.

use super::{
    items_response, storage_error, GenAiItemsResponse, ModelAnalyticsQuery, TimeRangeQuery,
};
use crate::server::AppState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Json,
};
use otelite_core::api::{ErrorResponse, RetrievalStats, RetryStats, ToolApprovalStats};
use otelite_core::filters::GenAiFilters;
use serde::{Deserialize, Serialize};

/// Query parameters for finish-reason distribution endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct FinishReasonsQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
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

/// Get the distribution of finish / stop reasons across LLM spans
///
/// Combines OTel plural `gen_ai.response.finish_reasons`, singular `gen_ai.response.finish_reason`,
/// and Claude Code `stop_reason` values from `claude_code.api_response_body` log bodies.
#[utoipa::path(
    get,
    path = "/api/genai/finish_reasons",
    params(FinishReasonsQuery),
    responses(
        (status = 200, description = "Finish reason counts", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_finish_reasons(
    State(state): State<AppState>,
    Query(query): Query<FinishReasonsQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_finish_reasons(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query finish reasons", e))?;

    items_response(&rows, "serialize finish_reasons", Some(&filters))
}

/// Query parameters for the model-performance diagnosis endpoint
/// (#121/#153). The current interval is explicit and required; the rolling
/// baseline is a length, placed immediately before the derived preceding
/// window so it can never overlap either comparison window.
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct ModelPerformanceQueryParams {
    /// Start of the current interval (nanoseconds since Unix epoch)
    pub start_time: i64,
    /// End of the current interval (nanoseconds since Unix epoch)
    pub end_time: i64,
    /// Rolling baseline length in nanoseconds; the baseline sits immediately
    /// before the derived preceding window. Omit to disable it.
    pub rolling_ns: Option<i64>,
    /// Model name filter
    pub model: Option<String>,
    /// Provider filter
    pub provider: Option<String>,
    /// IANA timezone echoed back for calendar alignment (e.g. Europe/London)
    pub timezone: Option<String>,
}

/// Get the model-performance diagnosis: the canonical comparison of a
/// current interval against its preceding interval and an optional rolling
/// baseline, with the deterministic classification and confidence for each
/// identity (#121).
#[utoipa::path(
    get,
    path = "/api/genai/model-performance",
    params(ModelPerformanceQueryParams),
    responses(
        (status = 200, description = "Model-performance diagnosis", body = otelite_core::api::ModelPerformanceDiagnosis),
        (status = 400, description = "Invalid interval or baseline", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_model_performance(
    State(state): State<AppState>,
    Query(query): Query<ModelPerformanceQueryParams>,
) -> Result<Json<otelite_core::api::ModelPerformanceDiagnosis>, (StatusCode, Json<ErrorResponse>)> {
    if query.end_time <= query.start_time {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(format!(
                "end_time must be after start_time (got start={} end={})",
                query.start_time, query.end_time
            ))),
        ));
    }
    if let Some(len) = query.rolling_ns {
        if len <= 0 {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::bad_request(format!(
                    "rolling_ns must be a positive length in nanoseconds (got {len})"
                ))),
            ));
        }
    }
    if let Some(tz) = query.timezone.as_deref() {
        let tz = tz.trim();
        let _parsed: chrono_tz::Tz = std::str::FromStr::from_str(tz).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::bad_request(format!(
                    "unknown IANA timezone '{tz}': {e} (e.g. Europe/London, America/New_York, UTC)"
                ))),
            )
        })?;
    }

    // Preceding window: equal length immediately before the current one.
    // Rolling baseline: the requested length immediately before the
    // preceding window — structurally excluding both comparison windows.
    let current_len = query.end_time - query.start_time;
    let preceding_start = query.start_time - current_len;
    let query_core = otelite_core::api::ModelPerformanceQuery {
        current: otelite_core::api::ModelPerformanceWindow {
            start_time: query.start_time,
            end_time: query.end_time,
        },
        rolling: query
            .rolling_ns
            .map(|len| otelite_core::api::ModelPerformanceWindow {
                start_time: preceding_start - len,
                end_time: preceding_start,
            }),
        model: query.model.clone(),
        provider: query.provider.clone(),
    };

    let response = state
        .storage
        .query_model_performance(&query_core)
        .await
        .map_err(|e| storage_error("query model performance", e))?;
    let capability = state
        .storage
        .query_genai_capabilities(
            Some(query_core.current.start_time),
            Some(query_core.current.end_time),
            &GenAiFilters {
                model: query.model.clone(),
                provider: query.provider.clone(),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| storage_error("query GenAI capabilities for TTFT trust", e))?;

    Ok(Json(otelite_core::model_performance::build_diagnosis(
        &response,
        &capability,
        query.timezone.clone(),
    )))
}

/// Query parameters for error-rate endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct ErrorRateQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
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

/// Get error rate per model across LLM spans.
#[utoipa::path(
    get,
    path = "/api/genai/error_rate",
    params(ErrorRateQuery),
    responses(
        (status = 200, description = "Error rate per model", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_error_rate(
    State(state): State<AppState>,
    Query(query): Query<ErrorRateQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_error_rate(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query error rate", e))?;

    items_response(&rows, "serialize error_rate", Some(&filters))
}

/// Query parameters for the recent-retries endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct RecentRetriesQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
    /// Maximum number of incidents to return (default 20, capped at 100)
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

/// Get recent retry incidents: LLM calls whose final attempt marker is > 1,
/// newest first. The one-call answer to "when did my streaming retries
/// happen" — previously required bisecting retry_stats and scanning traces.
#[utoipa::path(
    get,
    path = "/api/genai/retries",
    params(RecentRetriesQuery),
    responses(
        (status = 200, description = "Retried LLM calls, newest first", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_recent_retries(
    State(state): State<AppState>,
    Query(query): Query<RecentRetriesQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let filters = query.filters();

    let rows = state
        .storage
        .query_recent_retries(query.start_time, query.end_time, &filters, limit)
        .await
        .map_err(|e| storage_error("query recent retries", e))?;

    items_response(&rows, "serialize recent retries", Some(&filters))
}

/// Query parameters for retry-stats endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct RetryStatsQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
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

/// Get retry statistics across LLM spans.
#[utoipa::path(
    get,
    path = "/api/genai/retry_stats",
    params(RetryStatsQuery),
    responses(
        (status = 200, description = "Retry statistics", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_retry_stats(
    State(state): State<AppState>,
    Query(query): Query<RetryStatsQuery>,
) -> Result<Json<RetryStats>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let mut stats = state
        .storage
        .query_retry_stats(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query retry stats", e))?;

    stats.filters_applied = filters.applied(&otelite_core::filters::FILTER_DIMENSIONS);

    Ok(Json(stats))
}

/// Query parameters for retrieval-stats endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct RetrievalStatsQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
    /// Maximum number of top queries to return (default 5, capped at 20)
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

/// Get aggregated retrieval / RAG statistics across retriever spans.
///
/// Retriever spans are identified by `openinference.span.kind = 'RETRIEVER'` or
/// the presence of a `retrieval.query` attribute. Returns total counts, average
/// documents per query, average top-1 document score, and the top-N most-frequent
/// queries.
#[utoipa::path(
    get,
    path = "/api/genai/retrieval_stats",
    params(RetrievalStatsQuery),
    responses(
        (status = 200, description = "Retrieval statistics", body = RetrievalStats),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_retrieval_stats(
    State(state): State<AppState>,
    Query(query): Query<RetrievalStatsQuery>,
) -> Result<Json<RetrievalStats>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let limit = query.limit.unwrap_or(5).clamp(1, 20);

    let mut stats = state
        .storage
        .query_retrieval_stats(query.start_time, query.end_time, &filters, limit)
        .await
        .map_err(|e| storage_error("query retrieval stats", e))?;

    stats.filters_applied = filters.applied(&otelite_core::filters::FILTER_DIMENSIONS);

    Ok(Json(stats))
}

/// Per-(model, error_type) breakdown of error spans, bucketed into actionable categories.
#[utoipa::path(
    get,
    path = "/api/genai/error_types",
    params(ModelAnalyticsQuery),
    responses(
        (status = 200, description = "Error type breakdown per model", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_error_types(
    State(state): State<AppState>,
    Query(query): Query<ModelAnalyticsQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_error_types(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query error types", e))?;
    items_response(&rows, "serialize error_types", Some(&filters))
}

/// All observed (request_model → response_model) pairs with a `differs` flag.
/// `differs == true` indicates silent provider rerouting.
#[utoipa::path(
    get,
    path = "/api/genai/model_drift",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Request→response model pairs", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_model_drift(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_model_drift(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query model drift", e))?;
    items_response(&rows, "serialize model_drift", Some(&filters))
}

/// Tool approval/rejection summary (claude_code.tool.blocked_on_user spans).
#[utoipa::path(
    get,
    path = "/api/genai/tool_approvals",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Tool approval statistics", body = ToolApprovalStats),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_tool_approvals(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<ToolApprovalStats>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let mut stats = state
        .storage
        .query_tool_approvals(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query tool approvals", e))?;
    stats.filters_applied = filters.applied(&otelite_core::filters::FILTER_DIMENSIONS);

    Ok(Json(stats))
}

/// Distribution of stop_reason values across LLM spans.
#[utoipa::path(
    get,
    path = "/api/genai/stop_reasons",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Stop reason distribution", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_stop_reasons(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_stop_reasons(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query stop reasons", e))?;
    items_response(&rows, "serialize stop_reasons", Some(&filters))
}

/// MCP call success/error health per server+tool (#161).
#[utoipa::path(
    get,
    path = "/api/genai/mcp_health",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "MCP health", body = otelite_core::api::McpHealthResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_mcp_health(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::McpHealthResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_mcp_health(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query mcp health", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Codex Guardian review summary by risk level and action (#162).
#[utoipa::path(
    get,
    path = "/api/genai/guardian_stats",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Guardian stats", body = otelite_core::api::GuardianStatsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_guardian_stats(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::GuardianStatsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_guardian_stats(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query guardian stats", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Tool failure rates from opencode.tool.duration.
#[utoipa::path(
    get,
    path = "/api/genai/tool_failure_rates",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Tool failure rates sorted by failure count", body = otelite_core::api::ToolFailureRatesResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_tool_failure_rates(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::ToolFailureRatesResponse>, (StatusCode, Json<ErrorResponse>)> {
    let response = state
        .storage
        .query_tool_failure_rates(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query tool_failure_rates", e))?;
    Ok(Json(response))
}

#[utoipa::path(
    get,
    path = "/api/genai/session_quality_summary",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Aggregate session quality counts: clean / degraded / errored", body = otelite_core::api::SessionQualitySummary),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_session_quality_summary(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::SessionQualitySummary>, (StatusCode, Json<ErrorResponse>)> {
    let response = state
        .storage
        .query_session_quality_summary(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query session_quality_summary", e))?;
    Ok(Json(response))
}

/// Query parameters for the `GET /api/genai/recent_errors` endpoint.
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct RecentErrorsQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
    /// Filter by tool harness label (`claude_code`, `opencode`, `codex`, `pi`, …)
    pub tool: Option<String>,
    /// Maximum number of rows to return (default 50, max 200)
    pub limit: Option<usize>,
}

#[utoipa::path(
    get,
    path = "/api/genai/recent_errors",
    params(RecentErrorsQuery),
    responses(
        (status = 200, description = "Most recent error events from spans and logs", body = otelite_core::api::RecentErrorsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_recent_errors(
    State(state): State<AppState>,
    Query(query): Query<RecentErrorsQuery>,
) -> Result<Json<otelite_core::api::RecentErrorsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let response = state
        .storage
        .query_recent_errors(query.start_time, query.end_time, query.tool, query.limit)
        .await
        .map_err(|e| storage_error("query recent_errors", e))?;
    Ok(Json(response))
}
