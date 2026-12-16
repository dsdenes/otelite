use super::*;

api_type! { with Copy, PartialEq, Eq, Default;
/// Quality grade for a single session derived from its spans.
///
/// - `Clean` — no errors, no truncations, no retries.
/// - `Degraded` — at least one retry or truncated span, but no error-status spans.
/// - `Errored` — at least one span with error status, or a `content_filter`/`error` finish reason.
#[serde(rename_all = "snake_case")]
pub enum SessionQuality {
    #[default]
    Clean,
    Degraded,
    Errored,
}
}

impl SessionQuality {
    /// Merge two quality grades: take the worse one.
    pub fn worst(self, other: SessionQuality) -> SessionQuality {
        match (self, other) {
            (SessionQuality::Errored, _) | (_, SessionQuality::Errored) => SessionQuality::Errored,
            (SessionQuality::Degraded, _) | (_, SessionQuality::Degraded) => {
                SessionQuality::Degraded
            },
            _ => SessionQuality::Clean,
        }
    }
}

api_type! { with Default;
/// Aggregate session quality counts for a time window.
pub struct SessionQualitySummary {
    pub clean: u64,
    pub degraded: u64,
    pub errored: u64,
    pub total: u64,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// Per-session cost record (wire). `agent` is the harness that emitted the
/// session ("opencode" or "claude" — codex emits no per-session identifiers,
/// so it never appears). `cost_usd` is `None` when the cost cannot be
/// established (no counter and no priced models) — never a fabricated zero.
pub struct SessionCost {
    pub session_id: String,
    pub agent: String,
    /// Project the session ran in, where the harness reports one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// "actual" (the harness's own cost counter) or "estimated"
    /// (tokens x pricing table).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_source: Option<String>,
    pub tokens: u64,
    /// Wall-clock duration of the session in seconds, where measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    /// `true` when `cost_usd > 3 x median_cost_usd` (see
    /// [`SessionCostResponse::anomaly_rule`]).
    pub anomaly: bool,
    /// Derived quality grade from span evidence: `clean`, `degraded`, or
    /// `errored`. Defaults to `clean` for sessions with no span evidence
    /// (e.g. pure metric-only opencode sessions).
    #[serde(default)]
    pub quality: SessionQuality,
}
}

api_type! {
/// Top-cost sessions response. `sessions` is sorted by cost descending
/// (uncosted sessions last) and truncated to the requested limit; the
/// anomaly flag and median are computed over the **full** window before
/// truncation, so `limit` never hides an outlier.
pub struct SessionCostResponse {
    pub sessions: Vec<SessionCost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_cost_usd: Option<f64>,
    /// The outlier formula, stated for consumers: a session is anomalous
    /// when its cost exceeds three times the median session cost.
    pub anomaly_rule: String,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One log-spaced cost bucket of the per-session cost distribution.
pub struct CostBucket {
    pub min_usd: f64,
    pub max_usd: f64,
    pub count: u64,
}
}

api_type! {
/// Log-spaced distribution of per-session costs (wire).
pub struct CostDistributionResponse {
    pub buckets: Vec<CostBucket>,
}
}

/// Storage-layer per-session cost: token detail per model (the API layer
/// prices it) plus the harness cost counter where one exists. Not a wire
/// type — see [`SessionCostResponse`].
#[derive(Debug, Clone)]
pub struct SessionCostStorage {
    pub agent: String,
    pub session_id: String,
    pub project_id: Option<String>,
    /// The harness's own per-session cost (opencode's cumulative
    /// `session.cost.total` counter, last value in the window); `None` for
    /// harnesses without a cost metric.
    pub counter_cost_usd: Option<f64>,
    /// Total tokens across the session's models.
    pub tokens: u64,
    /// Per-model token detail; priced by the API layer for harnesses
    /// without a cost counter.
    pub models: Vec<(String, AgentTokenUsage)>,
    /// Session duration in seconds, where the harness measures it.
    pub duration_secs: Option<f64>,
}

api_type! {
/// One LLM interaction within a session (derived from a single trace's root GenAI span).
pub struct SessionInteraction {
    pub index: usize,
    /// Wall-clock time of the interaction start (HH:MM:SS, server local time).
    pub time: String,
    pub model: Option<String>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    /// Tokens written to the prompt cache on this turn (expensive; indicates context just grew).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_creation_tokens: Option<u64>,
    /// Time-to-first-token in seconds (None when not instrumented or non-streaming).
    pub ttft_secs: Option<f64>,
    pub duration_ms: i64,
    pub is_error: bool,
    /// True when a stream started (TTFT present) but the span ended in error after >30 s.
    pub is_stall: bool,
    pub response_id: Option<String>,
    pub trace_id: String,
    pub start_time_ns: i64,
    /// Body size in bytes from the `api_request_body` log (present on errored Claude Code spans).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_length: Option<u64>,
    /// LiteLLM proxy correlation ID from the `api_request_body` log (`prompt.id` attribute).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_id: Option<String>,
}
}

api_type! {
/// Context-growth summary for a session.
pub struct SessionContextGrowth {
    pub first_tokens: u64,
    pub last_tokens: u64,
    pub peak_tokens: u64,
    pub interaction_count: usize,
}
}

api_type! {
/// Full session diagnose report returned by GET /api/sessions/:id/diagnose.
pub struct SessionDiagnoseResponse {
    pub session_id: String,
    pub models: Vec<String>,
    /// Formatted start time of the first interaction (RFC 3339).
    pub start_time: String,
    /// Formatted end time of the last interaction (RFC 3339).
    pub end_time: String,
    pub total_interactions: usize,
    pub error_count: usize,
    pub stall_count: usize,
    pub interactions: Vec<SessionInteraction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_growth: Option<SessionContextGrowth>,
}
}

api_type! {
/// One row in the response from GET /api/sessions — a summary line for the
/// Sessions tab list view.
pub struct SessionSummary {
    pub session_id: String,
    /// Models observed within this session (deduplicated).
    pub models: Vec<String>,
    pub interaction_count: usize,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub error_count: usize,
    /// First interaction start time (epoch ns).
    pub first_seen_ns: i64,
    /// Last interaction start time (epoch ns).
    pub last_seen_ns: i64,
    /// Project ids observed in this session (opencode data only).
    pub projects: Vec<String>,
    /// Provider identifiers observed in this session (gen_ai.system /
    /// gen_ai.provider.name / llm.provider).
    pub providers: Vec<String>,
    /// Agent families observed in this session: claude / opencode / codex.
    pub agent_families: Vec<String>,
}
}

api_type! {
/// Wrapper for paginated session lists from GET /api/sessions.
pub struct SessionListResponse {
    pub sessions: Vec<SessionSummary>,
    pub total: usize,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! { with Default;
/// Summary counts for tool approval events (claude_code.tool.blocked_on_user spans).
pub struct ToolApprovalStats {
    /// Approved automatically by config (decision = "accept", source = "config").
    pub auto_accepted: usize,
    /// Approved interactively by the user.
    pub user_accepted: usize,
    /// Rejected by the user.
    pub rejected: usize,
    /// Decision unknown / yolo mode (no approval prompt was shown).
    pub unknown: usize,
    /// Total approval events.
    pub total: usize,
    /// Top tools that were explicitly rejected (tool_name + count).
    pub top_rejected: Vec<ToolApprovalEntry>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// A single tool name with a count, used in approval stats.
pub struct ToolApprovalEntry {
    pub tool_name: String,
    pub count: usize,
}
}

api_type! {
/// Distribution of LLM request stop / finish reasons (claude_code `stop_reason` field).
pub struct StopReasonCount {
    /// The stop_reason value, e.g. "tool_use", "end_turn", "max_tokens".
    pub reason: String,
    pub count: usize,
}
}

api_type! {
/// LLM token usage broken down by request context type (e.g. "interaction" vs "sub-agent").
pub struct ContextTypeSplit {
    /// Value of the `llm_request.context` attribute, or "(unknown)" when absent.
    pub context: String,
    pub calls: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub avg_ms: f64,
}
}

api_type! {
/// Aggregated error message for a tool.
pub struct ToolErrorEntry {
    pub tool_name: String,
    pub error_message: String,
    pub count: usize,
}
}

api_type! {
/// Hour-of-day usage bucket (0–23) with call counts.
pub struct HourOfDayBucket {
    /// Hour of day in UTC, 0–23.
    pub hour: u8,
    pub llm_calls: usize,
    pub tool_calls: usize,
}
}
