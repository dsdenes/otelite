use super::*;

api_type! {
/// Token usage summary response for GenAI/LLM spans
pub struct TokenUsageResponse {
    /// Overall token usage summary
    pub summary: TokenUsageSummary,
    /// Token usage grouped by model
    pub by_model: Vec<ModelUsage>,
    /// Token usage grouped by system (provider)
    pub by_system: Vec<SystemUsage>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// Overall token usage summary
pub struct TokenUsageSummary {
    /// Total input tokens across all requests
    pub total_input_tokens: u64,
    /// Total output tokens across all requests
    pub total_output_tokens: u64,
    /// Total number of GenAI requests
    pub total_requests: usize,
    /// Total cache creation input tokens (Anthropic prompt caching)
    #[serde(default)]
    pub total_cache_creation_tokens: u64,
    /// Total cache read input tokens (Anthropic prompt caching)
    #[serde(default)]
    pub total_cache_read_tokens: u64,
}
}

api_type! {
/// Token usage for a specific model
pub struct ModelUsage {
    /// Model identity: `provider/model` when a provider is recorded, bare
    /// model otherwise. Never built from a response model when a request
    /// model exists (#143).
    pub model: String,
    /// Input tokens for this model
    pub input_tokens: u64,
    /// Output tokens for this model
    pub output_tokens: u64,
    /// Number of requests for this model
    pub requests: usize,
    /// Dominant response model within this identity when it differs from the
    /// request model (silent provider rerouting), else `null`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_model: Option<String>,
    /// Calls where the recorded response model differs from the request
    /// model (both known).
    #[serde(default)]
    pub rerouted_count: usize,
}
}

api_type! {
/// Token usage for a specific system (provider)
pub struct SystemUsage {
    /// System name (e.g., "openai", "anthropic")
    pub system: String,
    /// Input tokens for this system
    pub input_tokens: u64,
    /// Output tokens for this system
    pub output_tokens: u64,
    /// Number of requests for this system
    pub requests: usize,
}
}

api_type! {
/// A single time-bucketed cost/usage data point
pub struct CostSeriesPoint {
    /// Bucket start timestamp in nanoseconds since Unix epoch
    pub timestamp: i64,
    /// Model name (nullable — spans without a model attribute are grouped under null)
    pub model: Option<String>,
    /// Input tokens in this bucket
    pub input_tokens: u64,
    /// Output tokens in this bucket
    pub output_tokens: u64,
    /// Cache creation input tokens (Anthropic prompt caching)
    pub cache_creation_tokens: u64,
    /// Cache read input tokens (Anthropic prompt caching)
    pub cache_read_tokens: u64,
    /// Number of requests in this bucket
    pub requests: usize,
    /// Estimated cost in USD for this bucket, computed server-side. `None` when
    /// no pricing data matched the bucket's model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    /// Origin of the cost figure: "litellm", "fallback", or "none".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_source: Option<String>,
}
}

api_type! { with Default;
/// Sort dimension for top-N span queries.
#[serde(rename_all = "snake_case")]
pub enum TopSpanSort {
    /// By total token count (default — same as before).
    #[default]
    TotalTokens,
    /// By span duration (slowest first).
    Duration,
    /// By output/context token ratio (most verbose first). The context includes
    /// uncached input plus cache reads and cache creation.
    OutputInputRatio,
    /// By cache efficiency: worst cache-read rate (ascending) first.
    CacheEfficiency,
}
}

api_type! {
/// A single top-N expensive LLM span
pub struct TopSpan {
    pub trace_id: String,
    pub span_id: String,
    /// Span start time (nanoseconds since Unix epoch)
    pub start_time: i64,
    /// Span duration in nanoseconds
    pub duration: i64,
    pub model: Option<String>,
    pub system: Option<String>,
    pub session_id: Option<String>,
    pub prompt_id: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    pub total_tokens: u64,
    /// First finish/stop reason for this span (e.g. "max_tokens", "end_turn").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    /// `gen_ai.conversation.id` attribute if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// Estimated cost in USD, computed server-side from the pricing database.
    /// `None` when no pricing data matched this row's (model, system).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    /// Origin of the cost figure: "litellm", "fallback", or "none".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_source: Option<String>,
    /// Human-readable tooltip explaining why cost is None (e.g.
    /// "no pricing data for claude-foo on bedrock").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_reason: Option<String>,
    /// Derived output token throughput (output_tokens / span_duration_sec).
    /// Span duration includes network + queue time — not pure generation time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_output_tokens_per_sec: Option<f64>,
}
}

api_type! {
/// Aggregated cost/token row for a single session.
pub struct SessionCostRow {
    pub session_id: String,
    pub request_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_source: Option<String>,
    #[serde(skip)]
    pub models: Vec<(String, AgentTokenUsage)>,
}
}

api_type! {
/// Context composition for one session (#113, option B — derived, no new
/// tracing): the fixed prefix is approximated by the MINIMUM cache-read
/// token count across the session's requests (the static portion — system
/// prompt, tool schemas, skills — that every call replays), the peak by
/// the maximum, and growth is the difference (conversation + tool results
/// accumulated during the session). Only sessions with at least one
/// request carrying cache-read telemetry are reported.
pub struct ContextCompositionSession {
    pub session_id: String,
    /// All LLM requests in the session (with or without cache telemetry).
    pub request_count: u64,
    /// Requests that carried cache-read tokens.
    pub cached_requests: u64,
    /// MIN cache_read across cached requests — the fixed-prefix estimate.
    pub fixed_prefix: i64,
    /// MAX cache_read across cached requests — peak replayed context.
    pub peak_context: i64,
    /// peak_context - fixed_prefix: conversation/tool-result growth.
    pub growth: i64,
    /// First/last request in the window, nanoseconds since the epoch.
    pub first_request_ns: i64,
    pub last_request_ns: i64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/context_composition` (#244): per-session
/// context composition, in (fixed_prefix desc) order — the SQL ordering of
/// `query_context_composition`.
pub struct ContextCompositionResponse {
    pub sessions: Vec<ContextCompositionSession>,
}
}

api_type! {
/// Codex sub-agent analytics (#184, option B): per-main-thread sub-agent
/// starts, derived from `codex.thread.started` metrics whose
/// `session_source` is `subagent_thread_spawn_<thread-uuid>_d1`. The
/// uuid is the parent (main) Codex thread — in current Codex data all
/// sub-agent starts are depth 1, so the parent is always a main session.
/// There is deliberately no cost column: Codex spans carry no usage
/// attributes, so cost is not computable from stored data.
pub struct CodexSubagentSessionRow {
    /// Parent (main) Codex thread id.
    pub thread_id: String,
    /// Sub-agent threads started by this session in the window.
    pub subagents: u64,
    pub first_start_ns: i64,
    pub last_start_ns: i64,
}
}

api_type! {
/// One spawn role and its count (`codex.multi_agent.spawn` rows).
pub struct CodexSubagentRoleCount {
    pub role: String,
    pub spawns: u64,
}
}

api_type! {
/// Daily rollup: distinct sessions, sub-agent starts, spawn/resume events.
pub struct CodexSubagentDailyRow {
    /// UTC day start, seconds since the epoch.
    pub day: i64,
    /// Distinct main threads with sub-agent starts that day.
    pub sessions: u64,
    pub subagents: u64,
    pub spawns: u64,
    pub resumes: u64,
}
}

api_type! { with Default;
/// Full response for `query_codex_subagents`.
pub struct CodexSubagentResponse {
    /// Per-session rows, most sub-agents first.
    pub sessions: Vec<CodexSubagentSessionRow>,
    /// Spawn roles, most frequent first.
    pub roles: Vec<CodexSubagentRoleCount>,
    /// Daily rollups, newest day first.
    pub daily: Vec<CodexSubagentDailyRow>,
}
}

api_type! {
/// Aggregated cost/token row for a single conversation.
pub struct ConversationCostRow {
    pub conversation_id: String,
    pub request_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_source: Option<String>,
    #[serde(skip)]
    pub models: Vec<(String, AgentTokenUsage)>,
}
}

api_type! {
/// Distribution entry for a single finish reason
pub struct FinishReasonCount {
    pub reason: String,
    pub count: usize,
}
}

api_type! {
/// Latency / TTFT percentile statistics for LLM spans, grouped by model.
pub struct LatencyStats {
    pub model: Option<String>,
    pub count: usize,
    pub avg_ms: f64,
    pub p50_ms: i64,
    pub p95_ms: i64,
    pub p99_ms: i64,
    /// Number of valid TTFT values used for percentile calculations.
    pub ttft_count: usize,
    /// Number of emitted TTFT values that could not represent first-token latency.
    #[serde(default)]
    pub ttft_invalid_count: usize,
    /// Number of valid values that were at least 90% of complete request duration.
    #[serde(default)]
    pub ttft_degenerate_count: usize,
    /// True when at least 10 valid values exist and 90% are near complete duration.
    #[serde(default)]
    pub ttft_degenerate: bool,
    pub ttft_p50_ms: Option<i64>,
    pub ttft_p95_ms: Option<i64>,
    pub ttft_p99_ms: Option<i64>,
    /// Derived end-to-end output throughput (output_tokens / span_duration),
    /// computed per call from raw nanosecond durations. Span duration
    /// includes provider, queue and network time — NOT pure generation
    /// throughput. Lower-tail / median / upper-reference triple (#119);
    /// p10 is a weak estimate when `throughput_sample_count < 10`.
    /// Only set for spans where both output_tokens > 0 and duration > 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_tokens_per_sec_p10: Option<f64>,
    pub derived_tokens_per_sec_p50: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_tokens_per_sec_p90: Option<f64>,
    /// p95/p99 retained during a documented compatibility period; the
    /// primary presentation is p10/p50/p90 (#119).
    pub derived_tokens_per_sec_p95: Option<f64>,
    pub derived_tokens_per_sec_p99: Option<f64>,
    /// Number of calls eligible for throughput (output_tokens > 0 and
    /// duration > 0). Separate from `count` (all request spans in the
    /// group) — confidence warnings must use this, not `count`.
    #[serde(default)]
    pub throughput_sample_count: usize,
    /// Distribution of input token counts (context / prompt size).
    pub input_tokens_p50: Option<i64>,
    pub input_tokens_p95: Option<i64>,
    pub input_tokens_p99: Option<i64>,
    /// Distribution of output/context token ratio (generation verbosity).
    ///
    /// The legacy field name is retained for API compatibility. Context includes
    /// uncached input plus cache reads and cache creation.
    pub output_input_ratio_p50: Option<f64>,
    pub output_input_ratio_p95: Option<f64>,
    pub output_input_ratio_p99: Option<f64>,
}
}
