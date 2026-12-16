api_type! {
/// One bin of a generic distribution (issue #133).
pub struct DistributionBucket {
    /// Inclusive lower bound.
    pub min: f64,
    /// Exclusive upper bound (inclusive for the last bin).
    pub max: f64,
    pub count: u64,
}
}

api_type! {
/// Summary statistics of a distribution's values.
pub struct DistributionStats {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub count: u64,
}
}

api_type! {
/// `GET /api/genai/distributions` response: one named cohort binned
/// linearly or log-spaced, with summary stats.
pub struct DistributionResponse {
    /// Metric name: session_cost | tool_duration | llm_duration | ttft | output_tokens.
    pub metric: String,
    /// Unit of the values: usd | ms | tokens.
    pub unit: String,
    /// Binning scale: linear | log.
    pub scale: String,
    #[serde(default)]
    pub buckets: Vec<DistributionBucket>,
    /// None when the window has no values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<DistributionStats>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// Distribution of `gen_ai.request.temperature` values across LLM calls.
pub struct TemperatureBucket {
    /// Rounded to 2 decimal places. None = attribute not set.
    pub temperature: Option<f64>,
    pub count: usize,
}
}

api_type! {
/// Distribution of `gen_ai.request.max_tokens` values across LLM calls.
pub struct MaxTokensBucket {
    /// None = attribute not set.
    pub max_tokens: Option<i64>,
    pub count: usize,
}
}

api_type! {
/// Distribution of request parameter settings (temperature, max_tokens).
pub struct RequestParamProfile {
    pub temperature_buckets: Vec<TemperatureBucket>,
    pub max_tokens_buckets: Vec<MaxTokensBucket>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// Turn-count distribution across all observed conversations.
pub struct ConversationDepthStats {
    pub total_conversations: usize,
    pub avg_turns: f64,
    pub p50_turns: i64,
    pub p95_turns: i64,
    pub p99_turns: i64,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// Single time-bucket latency point, grouped by model (LLM mode) or span name (all-spans mode).
pub struct LatencySeriesPoint {
    /// Bucket start timestamp in nanoseconds since Unix epoch.
    pub timestamp: i64,
    /// Model name — set when `span_filter=llm` (default); null for `span_filter=all`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Span name — set when `span_filter=all`; null for `span_filter=llm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Number of spans in this bucket.
    pub count: usize,
    /// Number of error spans (status_code = 2) in this bucket.
    pub error_count: usize,
    /// Minimum span duration in milliseconds.
    pub min_ms: i64,
    /// Average span duration in milliseconds.
    pub avg_ms: f64,
    /// 95th-percentile span duration in milliseconds.
    pub p95_ms: i64,
    /// Maximum span duration in milliseconds.
    pub max_ms: i64,
    /// Average time-to-first-token in milliseconds (None when no spans carry TTFT data).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_ttft_ms: Option<f64>,
    /// 95th-percentile time-to-first-token in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p95_ttft_ms: Option<i64>,
    /// Number of valid TTFT values used for this bucket.
    #[serde(default)]
    pub ttft_count: usize,
    /// Number of emitted TTFT values that could not represent first-token latency.
    #[serde(default)]
    pub ttft_invalid_count: usize,
    /// Number of valid TTFT values at least 90% of complete request duration.
    #[serde(default)]
    pub ttft_degenerate_count: usize,
    /// True when at least 10 valid values exist and 90% are near complete duration.
    #[serde(default)]
    pub ttft_degenerate: bool,
    /// End-to-end output throughput p10 tok/s across throughput-eligible
    /// calls in this bucket (output tokens > 0 and duration > 0), computed
    /// per call from the raw nanosecond duration. `None` when no call in
    /// the bucket is eligible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throughput_p10_tok_s: Option<f64>,
    /// 50th percentile end-to-end output throughput in tokens/s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throughput_p50_tok_s: Option<f64>,
    /// 90th percentile end-to-end output throughput in tokens/s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throughput_p90_tok_s: Option<f64>,
    /// Number of throughput-eligible calls (distinct from `count`).
    #[serde(default)]
    pub throughput_sample_count: usize,
}
}

api_type! {
/// One time bucket of the latency percentile series (issue #132).
/// Units are milliseconds, matching the other latency endpoints.
pub struct LatencyPercentilePoint {
    /// Bucket start timestamp in nanoseconds since Unix epoch.
    pub ts: i64,
    /// Bucket end timestamp in nanoseconds since Unix epoch; the bucket
    /// covers `[ts, end_ts)`. In calendar-day mode a DST day is 23 or 25
    /// hours, so `end_ts - ts` is not a fixed 86400 s. Absent from
    /// pre-#119 server responses.
    #[serde(default)]
    pub end_ts: i64,
    /// 10th percentile in milliseconds (lower tail, #119). Weak estimate
    /// when `count < 10`. `None` only for empty calendar-day buckets
    /// (`count == 0`); rolling buckets always have a value. Absent from
    /// pre-#119 server responses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p10_ms: Option<f64>,
    /// 50th percentile in milliseconds. `None` only for empty
    /// calendar-day buckets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p50_ms: Option<f64>,
    /// 90th percentile in milliseconds. `None` only for empty
    /// calendar-day buckets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p90_ms: Option<f64>,
    /// 95th percentile in milliseconds. `None` only for empty
    /// calendar-day buckets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p95_ms: Option<f64>,
    /// 99th percentile in milliseconds. `None` only for empty
    /// calendar-day buckets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p99_ms: Option<f64>,
    /// Number of values in this bucket. Zero only for empty calendar-day
    /// buckets.
    pub count: u64,
    /// Derived end-to-end output throughput percentiles in tokens/second,
    /// computed per call from raw nanosecond durations (never aggregate
    /// tokens / aggregate duration). `None` when the bucket has no
    /// throughput-eligible calls (output_tokens > 0 and duration > 0).
    /// Absent from pre-#119 server responses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throughput_p10_tok_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throughput_p50_tok_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throughput_p90_tok_s: Option<f64>,
    /// Calls in this bucket eligible for throughput. Separate from
    /// `count` — confidence warnings must use this.
    #[serde(default)]
    pub throughput_sample_count: u64,
}
}

api_type! { with Default;
/// Percentile series for one metric ("duration" or "ttft"): the "all"
/// cohort plus one series per model.
pub struct LatencyPercentileSeries {
    /// Percentiles across every model, ascending by `ts`.
    pub all: Vec<LatencyPercentilePoint>,
    /// Per-model percentiles, ascending by `ts`.
    #[serde(default)]
    pub models: std::collections::BTreeMap<String, Vec<LatencyPercentilePoint>>,
}
}

api_type! { with Default;
/// `GET /api/genai/latency_percentiles` response. Keys of `metrics` are the
/// requested metric names ("duration", "ttft").
pub struct LatencyPercentilesResponse {
    #[serde(default)]
    pub metrics: std::collections::BTreeMap<String, LatencyPercentileSeries>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// LLM latency broken down by input-token context size bin.
/// Useful for understanding whether larger prompts are slower.
pub struct LatencyByContextBin {
    /// Human-readable bin label, e.g. "0–1K", "1K–10K", "100K+".
    pub bin: String,
    /// Inclusive lower bound of the bin in tokens.
    pub min_tokens: u64,
    /// Exclusive upper bound (u64::MAX for the open-ended last bin).
    pub max_tokens: u64,
    /// Model (None = spans without a model attribute).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub count: usize,
    pub avg_ms: f64,
    pub p95_ms: i64,
    pub max_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_ttft_ms: Option<f64>,
    /// Number of valid TTFT values used for this bin.
    #[serde(default)]
    pub ttft_count: usize,
    /// Number of emitted TTFT values that could not represent first-token latency.
    #[serde(default)]
    pub ttft_invalid_count: usize,
    /// Number of valid TTFT values at least 90% of complete request duration.
    #[serde(default)]
    pub ttft_degenerate_count: usize,
    /// True when at least 10 valid values exist and 90% are near complete duration.
    #[serde(default)]
    pub ttft_degenerate: bool,
}
}

api_type! {
/// Single time-bucket point for calls-over-time series.
pub struct CallsSeriesPoint {
    /// Bucket start timestamp in nanoseconds since Unix epoch.
    pub timestamp: i64,
    /// Model name — set when `span_filter=llm` (default); null for `span_filter=all`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Span name — set when `span_filter=all`; null for `span_filter=llm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Number of spans in this bucket.
    pub requests: usize,
}
}

api_type! {
/// Per-(model, error_type) breakdown of error spans, bucketed into actionable categories.
pub struct ErrorTypeBreakdown {
    pub model: Option<String>,
    /// Raw `error.type` value as observed (or exception.type / HTTP status code).
    pub error_type: String,
    /// Coarse actionable bucket: "rate_limit" | "timeout" | "context_length" |
    /// "content_filter" | "auth" | "server_error" | "unknown"
    pub bucket: String,
    pub count: usize,
}
}

api_type! {
/// A (request_model → response_model) pair that providers actually served.
/// `differs == true` means the provider silently rerouted to a different model snapshot.
pub struct ModelDriftPair {
    pub request_model: Option<String>,
    pub response_model: Option<String>,
    pub count: usize,
    /// True when both fields are non-null and differ from each other.
    pub differs: bool,
}
}
