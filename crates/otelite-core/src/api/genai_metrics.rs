use std::collections::HashMap;

api_type! {
/// Native telemetry capability for one metric within an emitter/model group.
pub struct GenAiMetricCapability {
    /// Request spans eligible to provide this metric.
    pub eligible_count: usize,
    /// Spans carrying an attribute for this metric, whether valid or invalid.
    pub observed_count: usize,
    /// Parsed and usable observations.
    pub valid_count: usize,
    /// Present observations rejected as invalid.
    pub invalid_count: usize,
    /// `available`, `sparse`, or `absent`.
    pub availability: String,
    /// `reliable`, `invalid`, `degenerate`, or `not_assessed`.
    pub quality: String,
    /// `native`, `correlated`, or `unavailable`.
    pub derivation: String,
    /// Attribute keys that supplied observed values, with occurrence counts.
    #[serde(default)]
    pub source_attributes: HashMap<String, usize>,
}
}

api_type! {
/// Correlation outcome counts for one capability group.
///
/// `rule` is `none` when no cross-span correlation rule applies to the group;
/// Codex groups report `codex-one-to-one-v1`.
///
/// Candidate-centred counts for the rule applied to this group:
/// - `matched_count`: request spans with exactly one verified usage candidate
///   (one per candidate used);
/// - `unmatched_count`: request spans in the group with no usage candidate
///   (a request-level gap, also visible as `absent`/`sparse` availability);
/// - `rejected_count`: request spans whose single candidate failed a join
///   invariant (error status, conflicting model);
/// - `ambiguous_count`: usage candidates sitting under a request span with
///   two or more candidates (retries, concurrent sampling, reused
///   identifiers, turn-level counters) — none of them is attributed.
///
/// Only counts and the rule name are exposed — never span or trace
/// identifiers.
pub struct GenAiCorrelationProvenance {
    /// Correlation rule applied: `none` or a versioned rule name.
    pub rule: String,
    /// Request spans joined to exactly one verified usage candidate.
    pub matched_count: usize,
    /// Request spans in the group with no usage candidate.
    pub unmatched_count: usize,
    /// Request spans whose candidate failed a join invariant.
    pub rejected_count: usize,
    /// Usage candidates excluded because their request had multiple candidates.
    pub ambiguous_count: usize,
}
}

api_type! {
/// GenAI telemetry capabilities grouped by provider, model and emitter fingerprint.
pub struct GenAiCapabilityReport {
    pub provider: Option<String>,
    pub model: Option<String>,
    /// Stable non-content fingerprint; it does not expose correlation identifiers.
    pub emitter_fingerprint: String,
    pub emitter: String,
    pub adapter_rule: String,
    /// Canonical request spans after duplicate OTLP deliveries are removed.
    pub request_count: usize,
    pub input_tokens: GenAiMetricCapability,
    pub output_tokens: GenAiMetricCapability,
    pub cache_creation_tokens: GenAiMetricCapability,
    pub cache_read_tokens: GenAiMetricCapability,
    pub ttft: GenAiMetricCapability,
    pub correlation: GenAiCorrelationProvenance,
}
}

api_type! { with PartialEq, Eq;
/// One class of LLM-ish spans that no verified emitter signature matched,
/// with the attribute names a verified signature would still require
/// (#149). Attribute *names* and counts only — never values, span or trace
/// identifiers, or service names (the #120 privacy invariant).
pub struct GenAiUnidentifiedSignature {
    /// Sorted attribute names still required for a verified signature.
    pub required_attributes: Vec<String>,
    /// Spans in the bounded sample with exactly this missing set.
    pub span_count: usize,
}
}

api_type! {
/// Result metadata for a bounded GenAI capability query.
pub struct GenAiCapabilityResponse {
    pub reports: Vec<GenAiCapabilityReport>,
    pub canonical_span_count: usize,
    pub duplicate_span_count: usize,
    /// Older physical spans were excluded by the bounded most-recent sample.
    pub truncated: bool,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
    /// LLM-ish spans with no verified emitter signature, and the attribute
    /// names that would identify them (#149). Empty when every LLM-ish span
    /// in the sample matched a verified signature.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unidentified: Vec<GenAiUnidentifiedSignature>,
}
}

api_type! { with Copy, PartialEq, Eq;
/// One half-open time window `[start_time, end_time)` in nanoseconds.
pub struct ModelPerformanceWindow {
    pub start_time: i64,
    pub end_time: i64,
}
}

api_type! { with PartialEq, Eq;
/// Selection for the model-performance comparison (#121/#151). The
/// preceding window is derived as the equal-length interval immediately
/// before `current`; the rolling baseline is caller-supplied and must
/// exclude both the current and the derived preceding windows.
pub struct ModelPerformanceQuery {
    /// The interval under diagnosis.
    pub current: ModelPerformanceWindow,
    /// Rolling historical baseline; `None` disables the rolling baseline.
    pub rolling: Option<ModelPerformanceWindow>,
    /// Optional exact request-model filter.
    pub model: Option<String>,
    /// Optional exact provider (system) filter.
    pub provider: Option<String>,
}
}

api_type! { with Copy, PartialEq;
/// One reported percentile value of a metric for one window.
///
/// `delta_vs_preceding` / `delta_vs_rolling` are only populated on the
/// *current* window's values — baselines are compared against, not
/// compared. `relative` is `None` (JSON `null`) for the documented
/// "percentage unavailable" state: the baseline value is zero or the
/// baseline window had no eligible samples.
pub struct ModelPerformancePercentile {
    /// Percentile rank (e.g. 50, 95).
    pub percentile: u8,
    /// Measured value in the metric's native unit (ms for duration/TTFT,
    /// tokens/s for throughput, counts for token metrics, fraction for
    /// error rate).
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_vs_preceding: Option<ModelPerformanceDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_vs_rolling: Option<ModelPerformanceDelta>,
}
}

api_type! { with Copy, PartialEq;
/// Absolute and relative change of one percentile vs a baseline.
pub struct ModelPerformanceDelta {
    /// `current - baseline` in the metric's native unit.
    pub absolute: f64,
    /// Relative change as a fraction (`(current - baseline) / baseline`),
    /// or `null` when the baseline is zero/absent (percentage unavailable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative: Option<f64>,
}
}

api_type! { with PartialEq;
/// One metric's statistics across the three windows for one identity.
///
/// `None` sample = the window had no eligible requests for this metric
/// (never a measured zero — the capability vocabulary applies).
pub struct ModelPerformanceMetric {
    pub current: Option<ModelPerformanceSample>,
    pub preceding: Option<ModelPerformanceSample>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rolling: Option<ModelPerformanceSample>,
}
}

api_type! { with PartialEq;
/// Eligible-sample count and percentiles for one metric in one window.
pub struct ModelPerformanceSample {
    /// Request spans eligible for this metric in the window.
    pub eligible_count: usize,
    pub percentiles: Vec<ModelPerformancePercentile>,
    /// TTFT metric only: valid values at least 90% of the request
    /// duration in this window (buffering-proxy shape). `None` on every
    /// other metric.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_degenerate_count: Option<usize>,
    /// TTFT metric only: true when at least 10 valid values exist and 90%
    /// are near complete duration. `None` on every other metric.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_degenerate: Option<bool>,
}
}

api_type! { with Copy, PartialEq, Eq;
/// Canonical request counts per window for one identity.
pub struct ModelPerformanceCounts {
    pub current: usize,
    pub preceding: usize,
    pub rolling: usize,
}
}

api_type! { with PartialEq;
/// Model-performance diagnosis for one
/// `(provider, request model, emitter fingerprint)` identity (#121/#151).
///
/// The response model is a separate observation (`response_models`) so
/// routing changes are never silently merged into one identity.
pub struct ModelPerformanceIdentity {
    pub provider: Option<String>,
    /// Request model (the selection dimension; response model is separate).
    pub model: Option<String>,
    pub emitter_fingerprint: String,
    /// Distinct response models observed on current-window requests, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub response_models: Vec<String>,
    /// Canonical request population per window (one population per window;
    /// per-metric eligibility is reported inside each metric).
    pub request_counts: ModelPerformanceCounts,
    /// Total request duration, ms; percentiles p50 and p95.
    pub duration: ModelPerformanceMetric,
    /// Derived end-to-end throughput, tokens/s (#119 raw per-call series);
    /// percentiles p10 and p50. Eligible = output tokens present and
    /// duration > 0 — duration-only emitters are simply ineligible here.
    pub throughput: ModelPerformanceMetric,
    /// Time to first token, ms; percentile p50. Eligible = valid
    /// normalised TTFT (canonical normaliser + classifier).
    pub ttft: ModelPerformanceMetric,
    /// Input (context) tokens; percentile p50.
    pub input_tokens: ModelPerformanceMetric,
    /// Cache-creation tokens; percentile p50.
    pub cache_creation_tokens: ModelPerformanceMetric,
    /// Cache-read tokens; percentile p50.
    pub cache_read_tokens: ModelPerformanceMetric,
    /// Output tokens; percentile p50.
    pub output_tokens: ModelPerformanceMetric,
    /// Error rate per window: request and error counts, the rate, and
    /// deltas of the rate vs each baseline (absolute points + relative
    /// where the baseline rate is non-zero).
    pub error_rate: ModelPerformanceErrorRate,
}
}

api_type! { with Copy, PartialEq;
/// Error-rate evidence for one window: counts plus the rate with its
/// deltas. `None` = no requests in the window (not a zero rate).
pub struct ModelPerformanceErrorValue {
    pub requests: usize,
    pub errors: usize,
    /// `errors / requests` in the range 0.0..=1.0.
    pub rate: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_vs_preceding: Option<ModelPerformanceDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_vs_rolling: Option<ModelPerformanceDelta>,
}
}

api_type! { with PartialEq;
/// Error-rate statistics across the three windows.
pub struct ModelPerformanceErrorRate {
    pub current: Option<ModelPerformanceErrorValue>,
    pub preceding: Option<ModelPerformanceErrorValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rolling: Option<ModelPerformanceErrorValue>,
}
}

api_type! { with PartialEq;
/// Deterministic comparison of a current interval against an equal-length
/// preceding interval and an optional rolling historical baseline
/// (#121/#151). Classification and confidence wording are added by #152;
/// this object is the evidence base and must stay byte-stable across
/// API and CLI (parity oracle, #155).
pub struct ModelPerformanceResponse {
    pub current_window: ModelPerformanceWindow,
    /// Equal-length interval immediately before `current_window`.
    pub preceding_window: ModelPerformanceWindow,
    /// Rolling baseline as selected; `None` when the caller disabled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rolling_window: Option<ModelPerformanceWindow>,
    pub identities: Vec<ModelPerformanceIdentity>,
    /// The bounded most-recent sample excluded older spans.
    pub truncated: bool,
}
}

api_type! { with PartialEq;
/// Envelope for the model-performance diagnosis endpoint and CLI
/// (#121/#153). The raw #151 comparison (`identities`) is the canonical
/// evidence; the #152 `assessments` classify it deterministically and are
/// the only source of causal-sounding wording (they are never recomputed by
/// surfaces). `timezone` is echoed for calendar alignment.
pub struct ModelPerformanceDiagnosis {
    pub current_window: ModelPerformanceWindow,
    /// Equal-length interval immediately before `current_window`.
    pub preceding_window: ModelPerformanceWindow,
    /// Rolling baseline as selected; `None` when the caller disabled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rolling_window: Option<ModelPerformanceWindow>,
    /// IANA timezone echoed back for calendar alignment (when supplied).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    /// The bounded most-recent sample excluded older spans.
    pub truncated: bool,
    /// Canonical per-identity raw comparison evidence (#151).
    pub identities: Vec<ModelPerformanceIdentity>,
    /// Deterministic per-identity assessments (#152), in the same order as
    /// `identities`.
    pub assessments: Vec<crate::model_performance::ModelPerformanceAssessment>,
}
}

/// Minimum eligible current-window requests for any model-performance
/// assessment; every assessment reports its sample count and fewer samples
/// classify as `InsufficientTelemetry` (#152).
pub const MODEL_PERFORMANCE_MIN_ELIGIBLE_SAMPLES: usize = 10;
/// A relative change of at least this fraction is material for ms/token
/// metrics (direction-neutral; the regression classes apply the direction).
pub const MODEL_PERFORMANCE_MATERIAL_RELATIVE_CHANGE: f64 = 0.20;
/// A change of at least this many percentage points is material for the
/// error rate.
pub const MODEL_PERFORMANCE_MATERIAL_ERROR_RATE_POINTS: f64 = 0.05;

api_type! {
/// Error-rate summary for LLM spans grouped by model.
pub struct ErrorRateByModel {
    pub model: Option<String>,
    pub total: usize,
    pub errors: usize,
    /// Fraction in the range 0.0..1.0.
    pub error_rate: f64,
}
}

api_type! {
/// Aggregated per-tool usage for tool-execution spans.
pub struct ToolUsage {
    pub tool_name: String,
    pub count: usize,
    pub success_count: usize,
    pub error_count: usize,
    pub avg_duration_ms: f64,
    pub total_duration_ms: i64,
}
}

api_type! {
/// Retry statistics across LLM spans.
pub struct RetryStats {
    pub total_llm_calls: usize,
    /// Calls with attempt > 1 (Claude Code) or comparable retry markers.
    pub retried_calls: usize,
    /// Sum of (attempt - 1) across all calls — total extra attempts.
    pub extra_attempts: usize,
    /// Fraction in the range 0.0..1.0.
    pub retry_rate: f64,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One retried LLM call, newest first. A row is any LLM span whose final
/// attempt marker (`attempt` / `retry_count` / `gen_ai.request.attempt`)
/// is greater than 1 — the same detection `retry_stats` uses, so the
/// aggregate and the list always agree.
pub struct RetryIncident {
    pub trace_id: String,
    pub span_id: String,
    /// Span start time (nanoseconds since Unix epoch)
    pub start_time: i64,
    /// Span duration in nanoseconds
    pub duration: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Final attempt number (2 = one retry).
    pub attempt: i64,
    /// Time to first token of the successful attempt, in milliseconds, if
    /// the instrumentation recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_ms: Option<i64>,
    /// First finish/stop reason of the successful attempt, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
}
}

api_type! {
/// Retrieval / RAG statistics aggregated across retriever spans.
pub struct RetrievalStats {
    pub total_retrievals: usize,
    pub avg_documents_per_query: f64,
    /// None when no retrieval span emitted a document score.
    pub avg_top_document_score: Option<f64>,
    pub top_queries: Vec<TopRetrievalQuery>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// A single grouped retrieval query with aggregate stats.
pub struct TopRetrievalQuery {
    pub query: String,
    pub count: usize,
    pub avg_documents: f64,
    pub avg_top_score: Option<f64>,
}
}

api_type! {
/// Truncation rate (finish_reason = max_tokens/length) per model.
pub struct TruncationRateByModel {
    pub model: Option<String>,
    pub total: usize,
    pub truncated: usize,
    /// Fraction in the range 0.0..1.0.
    pub rate: f64,
}
}

api_type! {
/// Cache token efficiency per model.
/// `hit_rate` = cache_read_tokens / (cache_read_tokens + input_tokens).
/// Only set when at least one of the token counts is non-zero.
pub struct CacheHitRateByModel {
    pub model: Option<String>,
    pub total_input_tokens: u64,
    pub total_cache_read_tokens: u64,
    pub total_cache_creation_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_rate: Option<f64>,
}
}

api_type! { with PartialEq;
/// Cache economics for one time bucket (all models combined).
///
/// `hit_rate` uses the same definition as the model table:
/// `cache_read / (cache_read + input)`, `None` when the denominator is 0.
pub struct CacheEconSeriesPoint {
    /// Bucket start timestamp in nanoseconds since Unix epoch
    pub timestamp: i64,
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_rate: Option<f64>,
}
}

api_type! { with PartialEq;
/// Cache economics for one model over the whole window.
///
/// `hit_rate` = `cache_read / (cache_read + input)` (same definition as
/// [`CacheHitRateByModel`]); `read_write_ratio` = `cache_read / cache_write`,
/// `None` when there were no cache writes. `est_savings_usd` /
/// `savings_known` are enriched by the API layer from the pricing table —
/// `savings_known` is false (and savings null) when the model's cache-read
/// price is unknown.
pub struct CacheEconModelEntry {
    pub model: String,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_rate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_write_ratio: Option<f64>,
    /// Estimated savings from cache reads: `cache_read × (input_rate −
    /// cache_read_rate)`. `None` when the cache-read price is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub est_savings_usd: Option<f64>,
    pub savings_known: bool,
}
}

api_type! { with PartialEq;
/// Response for `GET /api/genai/cache_hit_rate?by_model=1` — per-model cache
/// economics plus a time-bucketed read/write series.
pub struct CacheEconomicsResponse {
    pub series: Vec<CacheEconSeriesPoint>,
    pub models: Vec<CacheEconModelEntry>,
}
}

api_type! { with PartialEq;
/// Reasoning ("thinking") token share for one model.
///
/// `share_pct` is `reasoning_tokens / output_tokens × 100` — `None` when the
/// model produced no output tokens in the window. Reasoning tokens are a
/// separate token category from output in both opencode and codex telemetry,
/// so the share is "how much of what the model answered was thinking".
/// `cost_usd` (enriched by the API layer) prices the reasoning tokens at the
/// model's output rate — that is what thinking actually costs.
pub struct ReasoningShareByModel {
    pub model: String,
    pub reasoning_tokens: u64,
    pub output_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}
}

api_type! { with PartialEq;
/// Reasoning tokens per codex reasoning-effort level.
///
/// Codex's `handle_responses` spans carry the effort but no model, so this
/// breakdown is global, not per model (see `ReasoningShareResponse`).
pub struct ReasoningEffortEntry {
    pub effort: String,
    pub reasoning_tokens: u64,
    pub calls: u64,
}
}

api_type! { with PartialEq;
/// Response for `GET /api/genai/reasoning_share` — "how much am I paying for
/// thinking", by model plus a global per-effort breakdown.
///
/// Sources: opencode `token.usage` counters (types `reasoning`/`output`) and
/// codex `turn.token_usage` histograms (`reasoning_output`/`output`). Claude
/// Code is deliberately absent: its `llm_request` spans carry no
/// thinking-token attributes (verified on the live DB), so nothing would be
/// real to report.
pub struct ReasoningShareResponse {
    pub models: Vec<ReasoningShareByModel>,
    pub effort: Vec<ReasoningEffortEntry>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}
