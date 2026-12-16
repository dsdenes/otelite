//! Latency, timing and throughput GenAI endpoints.

use super::{
    items_response, storage_error, GenAiItemsResponse, ModelAnalyticsQuery, ModelTimeSeriesQuery,
    TimeRangeQuery,
};
use crate::server::AppState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Json,
};
use otelite_core::api::{ErrorResponse, LatencyPercentilesResponse};
use serde::{Deserialize, Serialize};

/// Query parameters for the time-in-tool endpoint (#172).
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct TimeInToolQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
    /// Engagement gap ceiling in seconds. Gaps at or below it count in
    /// full; longer gaps are context switches and count zero. Default 300.
    pub max_gap_secs: Option<u64>,
}

/// Active engagement time per tool per UTC day (#172): inter-LLM-span
/// gaps within sessions, with gaps longer than the ceiling treated as
/// context switches (they contribute zero, not a clamped amount).
#[utoipa::path(
    get,
    path = "/api/genai/time_in_tool",
    params(TimeInToolQuery),
    responses(
        (status = 200, description = "Active engagement minutes per tool per UTC day", body = otelite_core::api::TimeInToolResponse),
        (status = 400, description = "Invalid max_gap_secs", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_time_in_tool(
    State(state): State<AppState>,
    Query(query): Query<TimeInToolQuery>,
) -> Result<Json<otelite_core::api::TimeInToolResponse>, (StatusCode, Json<ErrorResponse>)> {
    const DEFAULT_MAX_GAP_SECS: u64 = 300;
    const MAX_GAP_SECS_LIMIT: u64 = 86_400;
    let max_gap_secs = query.max_gap_secs.unwrap_or(DEFAULT_MAX_GAP_SECS);
    if max_gap_secs == 0 || max_gap_secs > MAX_GAP_SECS_LIMIT {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(format!(
                "max_gap_secs must be between 1 and {MAX_GAP_SECS_LIMIT} seconds, got {max_gap_secs}"
            ))),
        ));
    }
    let max_gap_ns = max_gap_secs as i64 * 1_000_000_000;

    state
        .storage
        .query_time_in_tool(query.start_time, query.end_time, max_gap_ns)
        .await
        .map(Json)
        .map_err(|e| storage_error("query time_in_tool", e))
}

/// Query parameters for latency endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct LatencyQuery {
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

/// Query parameters for the latency percentile endpoint.
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct LatencyPercentileQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
    /// Bucket size in seconds (default 3600 = 1 hour). Ignored in
    /// calendar-day mode.
    pub bucket_secs: Option<u64>,
    /// Comma-separated metrics: "duration,ttft" (default: both).
    pub metrics: Option<String>,
    /// Calendar-day bucketing: `1` (or `true`) buckets by local day in
    /// `timezone` instead of the fixed `bucket_secs` grid. DST days are
    /// 23 or 25 hours; empty days are present with null percentiles; calls
    /// are attributed by start time. Requires explicit `start_time` and
    /// `end_time` (#119/#141).
    pub calendar_day: Option<String>,
    /// IANA timezone for `calendar_day=1` (e.g. `Europe/London`,
    /// `America/New_York`). Defaults to UTC. Ignored (and rejected)
    /// without `calendar_day=1`.
    pub timezone: Option<String>,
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

/// Get latency / TTFT percentile statistics per model for LLM spans.
#[utoipa::path(
    get,
    path = "/api/genai/latency_stats",
    params(LatencyQuery),
    responses(
        (status = 200, description = "Latency statistics per model", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_latency_stats(
    State(state): State<AppState>,
    Query(query): Query<LatencyQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_latency_stats(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query latency stats", e))?;

    items_response(&rows, "serialize latency_stats", Some(&filters))
}

/// Bucketed p50/p90/p95/p99 latency percentiles by model (issue #132).
/// Duration comes from LLM request spans (all harnesses); TTFT from the
/// spans' normalized TTFT attribute plus the codex turn TTFT histogram
/// (disjoint cohort — codex request spans carry no TTFT attribute).
#[utoipa::path(
    get,
    path = "/api/genai/latency_percentiles",
    params(LatencyPercentileQuery),
    responses(
        (status = 200, description = "Percentile series per metric and model", body = LatencyPercentilesResponse),
        (status = 400, description = "Invalid bucket_secs or metrics", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_latency_percentiles(
    State(state): State<AppState>,
    Query(query): Query<LatencyPercentileQuery>,
) -> Result<Json<LatencyPercentilesResponse>, (StatusCode, Json<ErrorResponse>)> {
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
    let metrics: Vec<&str> = query
        .metrics
        .as_deref()
        .unwrap_or("duration,ttft")
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    for m in &metrics {
        if *m != "duration" && *m != "ttft" {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::bad_request(format!(
                    "unknown metric '{m}' — expected \"duration\" and/or \"ttft\""
                ))),
            ));
        }
    }
    if metrics.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(
                "metrics must include \"duration\" and/or \"ttft\"",
            )),
        ));
    }

    // Calendar-day mode (#141): explicit, never a silent switch. The
    // timezone must validate as an IANA zone; the window must be explicit.
    let calendar_day = match query.calendar_day.as_deref() {
        None => false,
        Some("1" | "true" | "yes") => true,
        Some("0" | "false" | "no") => false,
        Some(v) => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::bad_request(format!(
                    "calendar_day must be 1/0, true/false or yes/no, got '{v}'"
                ))),
            ))
        },
    };
    let timezone: Option<String> = match (query.timezone.as_deref(), calendar_day) {
        (Some(tz), true) => {
            let tz = tz.trim();
            let _parsed: chrono_tz::Tz = std::str::FromStr::from_str(tz).map_err(|e| {
                (
                    StatusCode::BAD_REQUEST,
                    Json(ErrorResponse::bad_request(format!(
                        "unknown IANA timezone '{tz}': {e} (e.g. Europe/London, America/New_York, UTC)"
                    ))),
                )
            })?;
            Some(tz.to_string())
        },
        (None, true) => Some("UTC".to_string()),
        (Some(tz), false) => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::bad_request(format!(
                    "timezone '{tz}' is only used with calendar_day=1"
                ))),
            ))
        },
        (None, false) => None,
    };
    if calendar_day && (query.start_time.is_none() || query.end_time.is_none()) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(
                "calendar_day=1 requires explicit start_time and end_time",
            )),
        ));
    }
    let timezone = timezone.as_deref();

    let mut rows = state
        .storage
        .query_latency_percentiles(
            query.start_time,
            query.end_time,
            &filters,
            bucket_secs,
            &metrics,
            timezone,
        )
        .await
        .map_err(|e| storage_error("query latency percentiles", e))?;

    rows.filters_applied = filters.applied(&otelite_core::filters::FILTER_DIMENSIONS);

    Ok(Json(rows))
}

/// LLM span latency (min/avg/p95/max + TTFT) per time bucket, grouped by model.
#[utoipa::path(
    get,
    path = "/api/genai/latency_series",
    params(ModelTimeSeriesQuery),
    responses(
        (status = 200, description = "Latency stats per time bucket", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_latency_series(
    State(state): State<AppState>,
    Query(query): Query<ModelTimeSeriesQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let bucket_secs = query.bucket_secs.unwrap_or(3600).clamp(60, 86400);
    let all_spans = query.span_filter.as_deref() == Some("all");
    let rows = state
        .storage
        .query_latency_series(
            query.start_time,
            query.end_time,
            bucket_secs,
            &filters,
            all_spans,
            None,
        )
        .await
        .map_err(|e| storage_error("query latency series", e))?;
    items_response(&rows, "serialize latency_series", Some(&filters))
}

/// LLM latency broken down by input-token context size bin × model.
/// Useful for answering "do larger prompts cause slower responses?"
#[utoipa::path(
    get,
    path = "/api/genai/latency_by_context",
    params(ModelAnalyticsQuery),
    responses(
        (status = 200, description = "Latency per context size bin", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_latency_by_context(
    State(state): State<AppState>,
    Query(query): Query<ModelAnalyticsQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_latency_by_context(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query latency by context", e))?;
    items_response(&rows, "serialize latency_by_context", Some(&filters))
}

/// Codex TTFT histogram percentiles per model (#159).
#[utoipa::path(
    get,
    path = "/api/genai/codex_ttft",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Codex TTFT percentiles", body = otelite_core::api::CodexTtftResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_codex_ttft(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::CodexTtftResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_codex_ttft(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query codex ttft", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Session-duration distribution (#183): which length your sessions
/// have, per tool. opencode is measured from its own
/// `opencode.session.duration` metric; the other tools are
/// approximated from the span time range. Very short sessions may
/// indicate context failures or frustration; very long ones may be
/// inefficient.
#[utoipa::path(
    get,
    path = "/api/genai/session_duration",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Per-(tool, bucket) duration histogram and scalar stats", body = otelite_core::api::SessionDurationResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_session_duration(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::SessionDurationResponse>, (StatusCode, Json<ErrorResponse>)> {
    let resp = state
        .storage
        .query_session_durations(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query session_duration", e))?;
    let mut response = otelite_core::session_duration::distribution(&resp.rows);
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Query parameters for GET /api/genai/human_response_latency (#171).
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct HumanResponseLatencyQuery {
    /// Gap cap in seconds: gaps beyond it are context switches (meal
    /// breaks, overnight), not thinking time (default 1800 = 30 min).
    pub max_gap_secs: Option<u64>,
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
}

/// Human response latency (#171): the gap between an assistant turn
/// ending and the next prompt of the same session and tool — how long
/// reading and thinking took. Small gaps mean the flow state is
/// intact; the hour-of-day view shows which windows you work in per
/// tool. Gaps beyond `max_gap_secs` (default 30 min) are excluded.
#[utoipa::path(
    get,
    path = "/api/genai/human_response_latency",
    params(HumanResponseLatencyQuery),
    responses(
        (status = 200, description = "Per-tool and per-hour human latency percentiles", body = otelite_core::api::HumanResponseLatencyResponse),
        (status = 400, description = "Invalid max_gap_secs", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_human_response_latency(
    State(state): State<AppState>,
    Query(query): Query<HumanResponseLatencyQuery>,
) -> Result<Json<otelite_core::api::HumanResponseLatencyResponse>, (StatusCode, Json<ErrorResponse>)>
{
    use otelite_core::human_latency;

    const DEFAULT_MAX_GAP_SECS: u64 = 1800;
    const MAX_MAX_GAP_SECS: u64 = 86_400;
    let max_gap_secs = query.max_gap_secs.unwrap_or(DEFAULT_MAX_GAP_SECS);
    if max_gap_secs == 0 || max_gap_secs > MAX_MAX_GAP_SECS {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(format!(
                "max_gap_secs must be between 1 and {MAX_MAX_GAP_SECS} seconds, got {max_gap_secs}"
            ))),
        ));
    }

    let resp = state
        .storage
        .query_human_response_latency(query.start_time, query.end_time, max_gap_secs)
        .await
        .map_err(|e| storage_error("query human_response_latency", e))?;

    let (by_tool, by_hour) = human_latency::summarize(&resp.rows);
    Ok(Json(otelite_core::api::HumanResponseLatencyResponse {
        by_tool,
        by_hour,
        filters_applied: Vec::new(),
    }))
}

/// Speed/effort attribute distribution across Claude Code LLM spans (#114).
#[utoipa::path(
    get,
    path = "/api/genai/speed_distribution",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Speed/effort distribution by model", body = otelite_core::api::SpeedDistribution),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_speed_distribution(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::SpeedDistribution>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_speed_distribution(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query speed_distribution", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Cross-tool TTFT comparison from span-level ttft_ms attribute.
#[utoipa::path(
    get,
    path = "/api/genai/cross_tool_ttft",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "TTFT statistics by tool and model", body = otelite_core::api::CrossToolTtftResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_cross_tool_ttft(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::CrossToolTtftResponse>, (StatusCode, Json<ErrorResponse>)> {
    let response = state
        .storage
        .query_cross_tool_ttft(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query cross_tool_ttft", e))?;
    Ok(Json(response))
}

/// Codex hook overhead: total and average duration per hook event type.
#[utoipa::path(
    get,
    path = "/api/genai/hook_overhead",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Hook overhead by event type", body = otelite_core::api::HookOverheadResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_hook_overhead(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::HookOverheadResponse>, (StatusCode, Json<ErrorResponse>)> {
    let response = state
        .storage
        .query_hook_overhead(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query hook_overhead", e))?;
    Ok(Json(response))
}

/// Bob hook overhead (#167): the Codex hook-overhead mirror for Bob.
/// Returns an empty response until Bob emits
/// `bob.hooks.run.duration_ms` (upstream request tracked in #167).
#[utoipa::path(
    get,
    path = "/api/genai/bob_hook_overhead",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Bob hook overhead by event type", body = otelite_core::api::HookOverheadResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_bob_hook_overhead(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::HookOverheadResponse>, (StatusCode, Json<ErrorResponse>)> {
    let response = state
        .storage
        .query_bob_hook_overhead(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query bob_hook_overhead", e))?;
    Ok(Json(response))
}

/// Tool-switch overhead (#166): where switching tools mid-session costs
/// time — switch gaps and the cold-vs-warm TTFT comparison at each
/// tool boundary.
#[utoipa::path(
    get,
    path = "/api/genai/tool_switch_overhead",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Tool switch counts, gaps, and cold/warm TTFT", body = otelite_core::api::ToolSwitchOverheadResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_tool_switch_overhead(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::ToolSwitchOverheadResponse>, (StatusCode, Json<ErrorResponse>)>
{
    let storage_resp = state
        .storage
        .query_tool_switch_storage(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query tool_switch_overhead", e))?;
    Ok(Json(otelite_core::tool_switch::analyze(&storage_resp.rows)))
}
