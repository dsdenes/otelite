//! Cost, pricing and token-usage GenAI endpoints.

use super::{
    items_response, storage_error, storage_error_message, GenAiItemsResponse, ModelAnalyticsQuery,
    TimeRangeQuery, TopGroupQuery,
};
use crate::server::AppState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Json,
};
use otelite_core::api::{
    AgentTokenUsage, ConversationCostRow, CostSeriesPoint, ErrorResponse, SessionCostRow,
    TokenUsageResponse, TopSpan, TopSpanSort,
};
use otelite_core::filters::GenAiFilters;
use otelite_core::pricing::{CostSource, PricingDatabase, TokenUsage};
use serde::{Deserialize, Serialize};

/// Enrich a batch of TopSpan rows with computed cost fields.
fn enrich_top_spans(rows: &mut [TopSpan], db: &PricingDatabase) {
    for row in rows {
        let usage = TokenUsage {
            input: row.input_tokens,
            output: row.output_tokens,
            cache_creation: row.cache_creation_tokens,
            cache_read: row.cache_read_tokens,
        };
        let result = db.compute_cost(row.model.as_deref(), usage, row.system.as_deref());
        row.cost = result.cost;
        row.cost_source = Some(result.source.as_str().to_string());
        row.cost_reason = result.reason;
        let duration_ms = row.duration / 1_000_000;
        if row.output_tokens > 0 && duration_ms > 0 {
            row.derived_output_tokens_per_sec =
                Some(row.output_tokens as f64 / (duration_ms as f64 / 1000.0));
        }
    }
}

/// Enrich cost-series bucket rows. Cost is computed per-bucket using the
/// bucket's aggregate token counts and the model that dominates the bucket.
/// Provider isn't carried at the bucket level so we pass `None` for system —
/// the fallback table matches on model name alone.
fn enrich_cost_series(rows: &mut [CostSeriesPoint], db: &PricingDatabase) {
    for row in rows {
        let usage = TokenUsage {
            input: row.input_tokens,
            output: row.output_tokens,
            cache_creation: row.cache_creation_tokens,
            cache_read: row.cache_read_tokens,
        };
        let result = db.compute_cost(row.model.as_deref(), usage, None);
        row.cost = result.cost;
        row.cost_source = Some(result.source.as_str().to_string());
    }
}

fn price_model_usage(
    models: &[(String, AgentTokenUsage)],
    db: &PricingDatabase,
) -> (Option<f64>, CostSource) {
    let mut total: Option<f64> = None;
    let mut source = CostSource::None;
    for (model, tokens) in models {
        let usage = TokenUsage {
            input: tokens.input,
            output: tokens.output + tokens.reasoning,
            cache_creation: tokens.cache_write,
            cache_read: tokens.cache_read,
        };
        let result = db.compute_cost(Some(model.as_str()), usage, None);
        if let Some(cost) = result.cost {
            total = Some(total.unwrap_or(0.0) + cost);
            if result.source == CostSource::Fallback {
                source = CostSource::Fallback;
            } else if source == CostSource::None {
                source = result.source;
            }
        }
    }
    (total, source)
}

fn enrich_session_rows(rows: &mut [SessionCostRow], db: &PricingDatabase) {
    for row in rows {
        let (cost, source) = price_model_usage(&row.models, db);
        row.cost = cost;
        row.cost_source = Some(source.as_str().to_string());
    }
}

fn enrich_conversation_rows(rows: &mut [ConversationCostRow], db: &PricingDatabase) {
    for row in rows {
        let (cost, source) = price_model_usage(&row.models, db);
        row.cost = cost;
        row.cost_source = Some(source.as_str().to_string());
    }
}

/// Price a daily tool mix response: fill each row's `total_cost_usd` from
/// the per-model breakdown and return the (day, tool) -> cost rollup for
/// callers that need it directly (#177). Unpriced models contribute
/// nothing — a row with no pricing data keeps a `None` cost, never a
/// fabricated zero (#179).
fn price_daily_tool_mix(
    pricing: &crate::pricing_cache::PricingState,
    response: &mut otelite_core::api::DailyToolMixResponse,
) -> std::collections::HashMap<(String, String), f64> {
    let mut cost: std::collections::HashMap<(String, String), f64> =
        std::collections::HashMap::new();
    for m in &response.model_rows {
        let usage = TokenUsage {
            input: m.input_tokens,
            output: m.output_tokens,
            cache_creation: m.cache_creation_tokens,
            cache_read: m.cache_read_tokens,
        };
        let result = pricing.db.compute_cost(Some(m.model.as_str()), usage, None);
        if let Some(c) = result.cost {
            *cost.entry((m.day.clone(), m.tool.clone())).or_insert(0.0) += c;
        }
    }
    for r in &mut response.rows {
        if let Some(c) = cost.get(&(r.day.clone(), r.tool.clone())) {
            r.total_cost_usd = Some(*c);
        }
    }
    cost
}

/// Query parameters for token usage endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct TokenUsageQuery {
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

/// Get token usage statistics for GenAI/LLM spans
///
/// Returns aggregated token usage grouped by model and system (provider).
/// Only includes spans with `gen_ai.system` attribute.
#[utoipa::path(
    get,
    path = "/api/genai/usage",
    params(TokenUsageQuery),
    responses(
        (status = 200, description = "Token usage summary", body = TokenUsageResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_token_usage(
    State(state): State<AppState>,
    Query(query): Query<TokenUsageQuery>,
) -> Result<Json<TokenUsageResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let (summary, by_model, by_system) = state
        .storage
        .query_token_usage(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query token usage", e))?;

    Ok(Json(TokenUsageResponse {
        summary,
        by_model,
        by_system,
        filters_applied: filters.applied(&otelite_core::filters::FILTER_DIMENSIONS),
    }))
}

/// Query parameters for cost-over-time endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct CostSeriesQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
    /// Bucket size in seconds (defaults to 3600 = 1 hour)
    pub bucket: Option<i64>,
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

/// Get time-bucketed token usage (cost-over-time)
///
/// Aggregates input/output/cache tokens and request counts into fixed-size time buckets
/// grouped by model. Use for charting cost trends.
#[utoipa::path(
    get,
    path = "/api/genai/cost_series",
    params(CostSeriesQuery),
    responses(
        (status = 200, description = "Cost series points", body = GenAiItemsResponse),
        (status = 400, description = "Invalid bucket parameter", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_cost_series(
    State(state): State<AppState>,
    Query(query): Query<CostSeriesQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let bucket_seconds = query.bucket.unwrap_or(3600);
    if bucket_seconds <= 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(
                "bucket must be a positive number of seconds",
            )),
        ));
    }
    let bucket_ns = bucket_seconds.saturating_mul(1_000_000_000);
    let filters = query.filters();

    let mut series = state
        .storage
        .query_cost_series(query.start_time, query.end_time, bucket_ns, &filters)
        .await
        .map_err(|e| storage_error("query cost series", e))?;

    let pricing = state.pricing.snapshot().await;
    enrich_cost_series(&mut series, &pricing.db);

    items_response(&series, "serialize cost series", Some(&filters))
}

/// Query parameters for the cost projection endpoint (#170): the window
/// is always a rolling 30 days ending at `end_time` (default: now).
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct ProjectionQuery {
    /// As-of instant (nanoseconds since Unix epoch). The projection rolls
    /// back 30 days from here; defaults to now.
    pub end_time: Option<i64>,
}

/// Monthly cost projection at the trailing 7-day rate (#170): where the
/// current month lands if recent spend holds. The 30-day rolling window
/// is fixed so the 30-day average is always defined.
#[utoipa::path(
    get,
    path = "/api/genai/cost_projection",
    params(ProjectionQuery),
    responses(
        (status = 200, description = "Projected monthly spend at the trailing 7-day rate", body = otelite_core::api::CostProjectionResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_cost_projection(
    State(state): State<AppState>,
    Query(query): Query<ProjectionQuery>,
) -> Result<Json<otelite_core::api::CostProjectionResponse>, (StatusCode, Json<ErrorResponse>)> {
    const DAY_NS: i64 = 86_400 * 1_000_000_000;
    let as_of_ns = query
        .end_time
        .unwrap_or_else(|| chrono::Utc::now().timestamp_nanos_opt().unwrap_or(i64::MAX));
    let window_start = as_of_ns - 30 * DAY_NS;
    let filters = GenAiFilters::default();

    let mut series = state
        .storage
        .query_cost_series(Some(window_start), Some(as_of_ns), DAY_NS, &filters)
        .await
        .map_err(|e| storage_error("query cost series for projection", e))?;

    let pricing = state.pricing.snapshot().await;
    enrich_cost_series(&mut series, &pricing.db);

    Ok(Json(otelite_core::cost_projection::compute(
        &series, as_of_ns,
    )))
}

/// LLM cost by project × tool × model (#173). Codex/Claude Code spans
/// carry no project label and land in "unattributed" — a known
/// limitation documented in the UI.
#[utoipa::path(
    get,
    path = "/api/genai/cost_by_project",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Cost rows grouped by (project, tool, model)", body = otelite_core::api::CostByProjectResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_cost_by_project(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::CostByProjectResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_cost_by_project_model_tool(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query cost_by_project", e))?;

    // Price each (project, tool, model) row; unpriced models keep a
    // `None` cost — never a fabricated zero.
    let pricing = state.pricing.snapshot().await;
    for r in &mut response.rows {
        let usage = TokenUsage {
            input: r.input_tokens,
            output: r.output_tokens,
            cache_creation: r.cache_creation_tokens,
            cache_read: r.cache_read_tokens,
        };
        let result = pricing.db.compute_cost(Some(r.model.as_str()), usage, None);
        r.cost_usd = result.cost;
        r.cost_source = Some(result.source.as_str().to_string());
    }

    Ok(Json(response))
}

/// Session depth vs cost (#180): per (tool, turn-count bucket) median /
/// p95 session cost — where does cost explode as sessions get longer?
#[utoipa::path(
    get,
    path = "/api/genai/session_depth_cost",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Median/p95 session cost by tool and turn-count bucket", body = otelite_core::api::SessionDepthCostResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_session_depth_cost(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::SessionDepthCostResponse>, (StatusCode, Json<ErrorResponse>)> {
    use std::collections::HashMap;

    let storage_resp = state
        .storage
        .query_session_depth_storage(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query session_depth_cost", e))?;

    // Fold (session, model) rows into per-session (turns, priced cost).
    // A session with at least one priced model row carries a cost; the
    // unpriced remainder is simply absent from the sum.
    let mut sessions: HashMap<(String, String), (u64, Option<f64>)> = HashMap::new();
    let pricing = state.pricing.snapshot().await;
    for r in &storage_resp.rows {
        let usage = TokenUsage {
            input: r.input_tokens,
            output: r.output_tokens,
            cache_creation: r.cache_creation_tokens,
            cache_read: r.cache_read_tokens,
        };
        let result = pricing.db.compute_cost(Some(r.model.as_str()), usage, None);
        let entry = sessions
            .entry((r.session_id.clone(), r.tool.clone()))
            .or_insert((0, None));
        entry.0 += r.turns;
        if let Some(c) = result.cost {
            entry.1 = Some(entry.1.unwrap_or(0.0) + c);
        }
    }
    let inputs: Vec<otelite_core::api::SessionDepthSession> = sessions
        .into_iter()
        .map(|((session_id, tool), (turn_count, cost_usd))| {
            otelite_core::api::SessionDepthSession {
                session_id,
                tool,
                turn_count,
                cost_usd,
            }
        })
        .collect();

    let rows = otelite_core::session_depth::bucket_stats(&inputs);
    Ok(Json(otelite_core::api::SessionDepthCostResponse {
        rows,
        filters_applied: storage_resp.filters_applied,
    }))
}

/// Query parameters for top-spans endpoint
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct TopSpansQuery {
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
    /// Maximum number of spans to return (default 20, capped at 100)
    pub limit: Option<usize>,
    /// Sort dimension: total_tokens (default), duration, output_input_ratio
    /// (output divided by all input context), cache_efficiency
    #[serde(default)]
    pub sort_by: TopSpanSort,
    /// When true, return only spans with finish_reason max_tokens or length
    #[serde(default)]
    pub truncated_only: bool,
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

/// Get the top-N LLM spans by the requested sort dimension
#[utoipa::path(
    get,
    path = "/api/genai/top_spans",
    params(TopSpansQuery),
    responses(
        (status = 200, description = "Top spans", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_top_spans(
    State(state): State<AppState>,
    Query(query): Query<TopSpansQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let filters = query.filters();

    let mut spans = state
        .storage
        .query_top_spans(
            query.start_time,
            query.end_time,
            &filters,
            limit,
            query.sort_by,
            query.truncated_only,
        )
        .await
        .map_err(|e| storage_error("query top spans", e))?;

    let pricing = state.pricing.snapshot().await;
    enrich_top_spans(&mut spans, &pricing.db);

    items_response(&spans, "serialize top spans", Some(&filters))
}

/// Get the top-N sessions by total token usage
#[utoipa::path(
    get,
    path = "/api/genai/top_sessions",
    params(TopGroupQuery),
    responses(
        (status = 200, description = "Top sessions", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_top_sessions(
    State(state): State<AppState>,
    Query(query): Query<TopGroupQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let filters = query.filters();

    let mut rows = state
        .storage
        .query_top_sessions(query.start_time, query.end_time, &filters, limit)
        .await
        .map_err(|e| storage_error("query top sessions", e))?;

    let pricing = state.pricing.snapshot().await;
    enrich_session_rows(&mut rows, &pricing.db);

    items_response(&rows, "serialize top sessions", Some(&filters))
}

/// Get the top-N conversations (gen_ai.conversation.id) by total token usage
#[utoipa::path(
    get,
    path = "/api/genai/top_conversations",
    params(TopGroupQuery),
    responses(
        (status = 200, description = "Top conversations", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_top_conversations(
    State(state): State<AppState>,
    Query(query): Query<TopGroupQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let filters = query.filters();

    let mut rows = state
        .storage
        .query_top_conversations(query.start_time, query.end_time, &filters, limit)
        .await
        .map_err(|e| storage_error("query top conversations", e))?;

    let pricing = state.pricing.snapshot().await;
    enrich_conversation_rows(&mut rows, &pricing.db);

    items_response(&rows, "serialize top conversations", Some(&filters))
}

/// Metadata about the pricing database currently in use by the server.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PricingMetadata {
    /// "litellm" when the upstream LiteLLM fetch has succeeded at least once;
    /// "fallback" when only the hardcoded Claude 4.x table is available.
    pub source: &'static str,
    /// Number of entries in the active pricing database (0 for fallback-only).
    pub entry_count: usize,
    /// Unix milliseconds of the last successful LiteLLM fetch, if any.
    pub last_fetched_unix_ms: Option<i64>,
    /// Unix milliseconds of the last failed LiteLLM fetch, if any.
    pub last_failed_unix_ms: Option<i64>,
    /// Date the hardcoded Claude 4.x fallback table was last verified against
    /// Anthropic's list rates.
    pub fallback_last_verified: &'static str,
    /// URL to the LiteLLM source file for attribution / deep-linking.
    pub source_url: &'static str,
    /// MIT-license acknowledgement for the LiteLLM data.
    pub license: &'static str,
    /// User-facing disclaimer text — safe to render inline.
    pub disclaimer: &'static str,
    /// Filter dimensions the endpoint actually applied (global filter bar, #135)
    pub filters_applied: Vec<String>,
}

const PRICING_DISCLAIMER: &str =
    "Cost figures are best-effort estimates. Per-token rates sourced from the LiteLLM \
     community pricing database (MIT-licensed, © 2023 Berri AI). When the upstream \
     fetch is unavailable, a small hand-curated Claude 4.x fallback table is used.";

/// Return metadata describing which pricing database the server is currently
/// using. The frontend reads this once to render the disclaimer banner and a
/// source/freshness badge.
#[utoipa::path(
    get,
    path = "/api/genai/pricing_metadata",
    responses(
        (status = 200, description = "Pricing metadata", body = PricingMetadata),
    ),
    tag = "genai"
)]
pub async fn get_pricing_metadata(State(state): State<AppState>) -> Json<PricingMetadata> {
    let snapshot = state.pricing.snapshot().await;
    Json(PricingMetadata {
        source: if snapshot.db.is_litellm() {
            "litellm"
        } else {
            "fallback"
        },
        entry_count: snapshot.db.len(),
        last_fetched_unix_ms: snapshot.last_fetched_unix_ms,
        last_failed_unix_ms: snapshot.last_failed_unix_ms,
        fallback_last_verified: otelite_core::pricing::FALLBACK_LAST_VERIFIED,
        source_url: otelite_core::pricing::LITELLM_SOURCE_URL,
        license: otelite_core::pricing::LITELLM_LICENSE,
        disclaimer: PRICING_DISCLAIMER,
        filters_applied: Vec::new(),
    })
}

/// Truncation rate (finish_reason = max_tokens / length) per model.
#[utoipa::path(
    get,
    path = "/api/genai/truncation_rate",
    params(ModelAnalyticsQuery),
    responses(
        (status = 200, description = "Truncation rate by model", body = GenAiItemsResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_truncation_rate(
    State(state): State<AppState>,
    Query(query): Query<ModelAnalyticsQuery>,
) -> Result<Json<GenAiItemsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();

    let rows = state
        .storage
        .query_truncation_rate(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query truncation rate", e))?;
    items_response(&rows, "serialize truncation_rate", Some(&filters))
}

/// Query parameters for the cache hit rate / cache economics endpoint.
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct CacheQuery {
    pub start_time: Option<i64>,
    pub end_time: Option<i64>,
    // Filter dimensions: model only applies without `by_model`; the economics
    // payload is always per-model.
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
    /// Pass `1` (or `true`) to return the cache-economics payload
    /// (per-model read/write split, hit rate, read:write ratio, estimated
    /// savings, plus a time-bucketed series). Without it, the original
    /// per-model hit-rate list is returned unchanged.
    pub by_model: Option<String>,
    /// Bucket size in seconds for the economics series (default 3600).
    /// Only used with `by_model=1`.
    pub bucket_secs: Option<u64>,
}

/// `by_model=1` (or `true`) enables the cache-economics payload.
fn by_model_enabled(v: Option<&str>) -> bool {
    matches!(v, Some("1") | Some("true"))
}

/// Cache token hit rate per model; with `by_model=1` returns the full cache
/// economics payload instead (`CacheEconomicsResponse`).
#[utoipa::path(
    get,
    path = "/api/genai/cache_hit_rate",
    params(CacheQuery),
    responses(
        (status = 200, description = "Per-model cache hit rate (default) or cache economics with by_model=1", body = serde_json::Value),
        (status = 400, description = "Invalid bucket_secs", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_cache_hit_rate(
    State(state): State<AppState>,
    Query(query): Query<CacheQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorResponse>)> {
    if by_model_enabled(query.by_model.as_deref()) {
        let bucket_secs = query.bucket_secs.unwrap_or(3600);
        if bucket_secs == 0 {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::bad_request(
                    "bucket_secs must be a positive number of seconds",
                )),
            ));
        }
        let mut response = state
            .storage
            .query_cache_economics(
                query.start_time,
                query.end_time,
                (bucket_secs as i64) * 1_000_000_000,
            )
            .await
            .map_err(|e| storage_error("query cache economics", e))?;
        // Enrich per-model estimated savings. The cache-read price is
        // unknown when the pricing table has no entry or no cache-read rate
        // for the model — savings stay null and savings_known is false.
        let pricing = state.pricing.snapshot().await;
        for m in &mut response.models {
            let r = pricing
                .db
                .compute_cache_savings(Some(&m.model), m.cache_read_tokens, None);
            m.est_savings_usd = r.cost;
            m.savings_known = r.cost.is_some();
        }
        let value = serde_json::to_value(response)
            .map_err(|e| storage_error("serialize cache economics", e))?;
        // The economics payload is always per-model and drawn from
        // opencode metrics — nothing from the bar is applied to it.
        let obj = value
            .as_object()
            .ok_or_else(|| storage_error_message("cache economics payload is not a JSON object"))?;
        let mut obj = obj.clone();
        obj.insert(
            "filters_applied".to_string(),
            serde_json::Value::Array(Vec::new()),
        );
        return Ok(Json(serde_json::Value::Object(obj)));
    }

    let filters = query.filters();
    let rows = state
        .storage
        .query_cache_hit_rate(query.start_time, query.end_time, &filters)
        .await
        .map_err(|e| storage_error("query cache hit rate", e))?;
    let items =
        serde_json::to_value(rows).map_err(|e| storage_error("serialize cache hit rate", e))?;
    // The per-model rows are an array, so — like the other list endpoints —
    // they are wrapped in the standard { items, filters_applied } envelope
    // rather than merged into the payload (issue #139: merging required an
    // object and 500'd on the array).
    Ok(Json(serde_json::json!({
        "items": items,
        "filters_applied": filters.applied(&otelite_core::filters::FILTER_DIMENSIONS),
    })))
}

/// Reasoning ("thinking") token share per model, plus a global
/// per-effort breakdown. Reasoning tokens are priced at the model's output
/// rate — that is what thinking costs.
#[utoipa::path(
    get,
    path = "/api/genai/reasoning_share",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Reasoning token share by model and effort", body = ReasoningShareResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_reasoning_share(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::ReasoningShareResponse>, (StatusCode, Json<ErrorResponse>)> {
    let filters = query.filters();
    let mut response = state
        .storage
        .query_reasoning_share(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query reasoning share", e))?;

    // Enrich per-model cost: reasoning tokens billed at the output rate.
    let pricing = state.pricing.snapshot().await;
    for m in &mut response.models {
        let usage = TokenUsage {
            input: 0,
            output: m.reasoning_tokens,
            cache_creation: 0,
            cache_read: 0,
        };
        m.cost_usd = pricing
            .db
            .compute_cost(Some(m.model.as_str()), usage, None)
            .cost;
    }
    // The rollup mixes opencode metrics and codex spans; the filter bar's
    // dimensions aren't addressable across both parts, so nothing is applied
    // and the UI greys the whole bar for this section.
    response.filters_applied = filters.applied(&[]);

    Ok(Json(response))
}

/// Claude Code effort breakdown by effort level × model × token type (#157).
#[utoipa::path(
    get,
    path = "/api/genai/effort_breakdown",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Effort breakdown", body = otelite_core::api::EffortBreakdownResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_effort_breakdown(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::EffortBreakdownResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_effort_breakdown(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query effort breakdown", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Cross-agent efficiency stats: tokens/commit, tokens/LOC (#158).
#[utoipa::path(
    get,
    path = "/api/genai/efficiency_stats",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Efficiency stats", body = otelite_core::api::EfficiencyStats),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_efficiency_stats(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::EfficiencyStats>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_efficiency_stats(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query efficiency stats", e))?;
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Lines-of-code efficiency per (tool, model) (#178): what producing
/// 100 added lines cost. Only the tools that emit an LOC metric
/// appear (claude_code, opencode); unpriced models read as null,
/// never as a fabricated zero.
#[utoipa::path(
    get,
    path = "/api/genai/loc_efficiency",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Lines-of-code efficiency per (tool, model)", body = otelite_core::api::LocEfficiencyResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_loc_efficiency(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::LocEfficiencyResponse>, (StatusCode, Json<ErrorResponse>)> {
    let resp = state
        .storage
        .query_loc_efficiency(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query loc_efficiency", e))?;

    let pricing = state.pricing.snapshot().await;
    let rows = otelite_core::loc_efficiency::price_rows(
        |model, usage: TokenUsage| pricing.db.compute_cost(Some(model), usage, None).cost,
        &resp.rows,
    );

    let mut response = otelite_core::api::LocEfficiencyResponse {
        rows,
        filters_applied: Vec::new(),
    };
    response.filters_applied = query.filters().applied(&[]);
    Ok(Json(response))
}

/// Query parameters for GET /api/genai/rare_tool_sessions (#176).
#[derive(Debug, Deserialize, Serialize, utoipa::IntoParams, utoipa::ToSchema)]
pub struct RareToolSessionsQuery {
    /// Tools with fewer sessions in the window than this are "rare"
    /// (default 10). The main tools (claude_code, opencode, codex, bob)
    /// are always excluded, whatever the threshold.
    pub rare_session_threshold: Option<u64>,
    /// Start time (nanoseconds since Unix epoch)
    pub start_time: Option<i64>,
    /// End time (nanoseconds since Unix epoch)
    pub end_time: Option<i64>,
}

/// Rare-tool session summary (#176): pi, deepseek, and any
/// experimental harness outside the main-tool set — when each session
/// ran, which model, how much it cost, and a task hint from the
/// dominant span name.
#[utoipa::path(
    get,
    path = "/api/genai/rare_tool_sessions",
    params(RareToolSessionsQuery),
    responses(
        (status = 200, description = "Rare-tool sessions, newest first", body = otelite_core::api::RareToolSessionsResponse),
        (status = 400, description = "Invalid rare_session_threshold", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_rare_tool_sessions(
    State(state): State<AppState>,
    Query(query): Query<RareToolSessionsQuery>,
) -> Result<Json<otelite_core::api::RareToolSessionsResponse>, (StatusCode, Json<ErrorResponse>)> {
    use otelite_core::rare_tools;

    const MAX_RARE_THRESHOLD: u64 = 1000;
    let threshold = query
        .rare_session_threshold
        .unwrap_or(rare_tools::DEFAULT_RARE_SESSION_THRESHOLD);
    if threshold == 0 || threshold > MAX_RARE_THRESHOLD {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(format!(
                "rare_session_threshold must be between 1 and {MAX_RARE_THRESHOLD} sessions, got {threshold}"
            ))),
        ));
    }

    let resp = state
        .storage
        .query_rare_tool_sessions(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query rare_tool_sessions", e))?;

    let pricing = state.pricing.snapshot().await;
    let rows = rare_tools::build_sessions(
        &resp.rows,
        &resp.span_names,
        threshold,
        |model, usage: TokenUsage| pricing.db.compute_cost(Some(model), usage, None).cost,
    );

    Ok(Json(otelite_core::api::RareToolSessionsResponse {
        rows,
        filters_applied: Vec::new(),
    }))
}

/// Daily tool activity mix (claude_code / opencode / codex datapoints per day).
#[utoipa::path(
    get,
    path = "/api/genai/daily_tool_mix",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Datapoints per tool per calendar day", body = otelite_core::api::DailyToolMixResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_daily_tool_mix(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::DailyToolMixResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_daily_tool_mix(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query daily_tool_mix", e))?;

    // Price the per-model breakdown and roll cost up to (day, tool) (#179).
    let pricing = state.pricing.snapshot().await;
    price_daily_tool_mix(&pricing, &mut response);

    Ok(Json(response))
}

/// Git output per tool per day: commits, PRs, lines of code, with the
/// daily tool mix's cost joined on (day, tool) for cost-per-commit (#177).
#[utoipa::path(
    get,
    path = "/api/genai/productivity",
    params(TimeRangeQuery),
    responses(
        (status = 200, description = "Commits, PRs and lines of code per tool per calendar day", body = otelite_core::api::ProductivityResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    ),
    tag = "genai"
)]
pub async fn get_productivity(
    State(state): State<AppState>,
    Query(query): Query<TimeRangeQuery>,
) -> Result<Json<otelite_core::api::ProductivityResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut response = state
        .storage
        .query_productivity_summary(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query productivity_summary", e))?;

    // Join the daily tool mix's priced cost rollup onto (day, tool) — the
    // existing cost data, priced exactly like /api/genai/daily_tool_mix.
    let mix = state
        .storage
        .query_daily_tool_mix(query.start_time, query.end_time)
        .await
        .map_err(|e| storage_error("query daily_tool_mix for productivity cost", e))?;
    let pricing = state.pricing.snapshot().await;
    let cost = {
        let mut mix = mix;
        price_daily_tool_mix(&pricing, &mut mix)
    };
    for r in &mut response.rows {
        if let Some(c) = cost.get(&(r.day.clone(), r.tool.clone())) {
            r.cost_usd = Some(*c);
            r.cost_per_commit_usd = if r.commits > 0 {
                Some(*c / r.commits as f64)
            } else {
                None
            };
        }
    }

    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_model_flag_accepts_one_and_true_only() {
        assert!(by_model_enabled(Some("1")));
        assert!(by_model_enabled(Some("true")));
        assert!(!by_model_enabled(Some("0")));
        assert!(!by_model_enabled(Some("yes")));
        assert!(!by_model_enabled(Some("2")));
        assert!(!by_model_enabled(None));
    }

    #[test]
    fn price_model_usage_sums_priced_models_and_includes_reasoning() {
        let db = PricingDatabase::empty();
        let models = vec![
            (
                "claude-sonnet-5".to_string(),
                AgentTokenUsage {
                    input: 100,
                    output: 50,
                    cache_read: 0,
                    cache_write: 0,
                    reasoning: 25,
                },
            ),
            (
                "unpriced-local-model".to_string(),
                AgentTokenUsage {
                    input: 1_000,
                    output: 500,
                    ..Default::default()
                },
            ),
        ];

        let expected = db
            .compute_cost(
                Some("claude-sonnet-5"),
                TokenUsage {
                    input: 100,
                    output: 75,
                    ..Default::default()
                },
                None,
            )
            .cost
            .unwrap();
        let (cost, source) = price_model_usage(&models, &db);

        assert_eq!(cost, Some(expected));
        assert_eq!(source, CostSource::Fallback);
    }

    #[test]
    fn price_model_usage_is_none_when_no_model_is_priced() {
        let db = PricingDatabase::empty();
        let models = vec![(
            "unpriced-local-model".to_string(),
            AgentTokenUsage {
                input: 1_000,
                output: 500,
                ..Default::default()
            },
        )];

        let (cost, source) = price_model_usage(&models, &db);

        assert_eq!(cost, None);
        assert_eq!(source, CostSource::None);
    }
}
