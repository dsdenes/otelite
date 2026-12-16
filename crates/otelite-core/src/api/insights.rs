// ── New insight response types (issues #157–#164) ────────────────────────────

api_type! {
/// One row in the effort × model cost breakdown (#157).
/// `token_type` is the raw `type` label from `claude_code.token.usage`
/// (input / output / cacheRead / cacheCreation).
pub struct EffortBreakdownRow {
    pub effort: String,
    pub model: String,
    pub token_type: String,
    pub tokens: u64,
    /// Estimated cost; `None` when the model has no known pricing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/effort_breakdown` (#157).
pub struct EffortBreakdownResponse {
    pub rows: Vec<EffortBreakdownRow>,
    /// Filter dimensions the endpoint actually applied.
    pub filters_applied: Vec<String>,
}
}

api_type! { with Default;
/// Agent efficiency stats — tokens/loc and tokens/commit (#158).
pub struct EfficiencyStats {
    /// Total tokens spent in the window across all agents.
    pub total_tokens: u64,
    /// Net lines added (added − removed) across opencode + Claude Code.
    pub net_lines_added: i64,
    /// Total commits recorded by Claude Code.
    pub total_commits: u64,
    /// Total pull requests recorded by Claude Code.
    pub total_prs: u64,
    /// Tokens per net line added; `None` when net lines is zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_per_loc: Option<f64>,
    /// Tokens per commit; `None` when commits is zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_per_commit: Option<f64>,
    /// Per-agent breakdown of the same stats.
    pub by_agent: Vec<AgentEfficiencyRow>,
    /// Filter dimensions the endpoint actually applied.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One agent's row in `EfficiencyStats.by_agent`.
pub struct AgentEfficiencyRow {
    pub agent: String,
    pub tokens: u64,
    pub lines_added: i64,
    pub lines_removed: i64,
    pub commits: u64,
}
}

api_type! {
/// Codex TTFT histogram percentiles (#159), sourced from
/// `codex.turn.ttft.duration_ms` metric histograms.
pub struct CodexTtftByModel {
    pub model: String,
    pub count: u64,
    /// p50 TTFT in milliseconds, derived from histogram buckets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p50_ms: Option<f64>,
    /// p90 TTFT in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p90_ms: Option<f64>,
    /// p95 TTFT in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p95_ms: Option<f64>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/codex_ttft` (#159).
pub struct CodexTtftResponse {
    pub models: Vec<CodexTtftByModel>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One MCP (server, tool) pair with error stats (#161).
pub struct McpHealthEntry {
    pub server: String,
    pub tool: String,
    pub ok_calls: u64,
    pub error_calls: u64,
    pub total_calls: u64,
    /// `error_calls / total_calls`; 0.0 when total is zero.
    pub error_rate: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/mcp_health` (#161).
pub struct McpHealthResponse {
    /// Sorted by error_rate descending, ties by total_calls descending.
    pub entries: Vec<McpHealthEntry>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// Summary stats for one risk level in the Guardian breakdown (#162).
pub struct GuardianRiskLevelEntry {
    pub risk_level: String,
    pub count: u64,
    pub approval_rate: f64,
    /// Number of denied reviews at this risk level.
    #[serde(default)]
    pub denied: u64,
}
}

api_type! {
/// Summary stats for one action type in the Guardian breakdown (#162).
pub struct GuardianActionEntry {
    pub action: String,
    pub count: u64,
    pub denial_rate: f64,
    /// Number of denied reviews for this action type.
    #[serde(default)]
    pub denied: u64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/guardian_stats` (#162).
pub struct GuardianStatsResponse {
    pub total_reviews: u64,
    pub approval_rate: f64,
    pub by_risk_level: Vec<GuardianRiskLevelEntry>,
    pub by_action: Vec<GuardianActionEntry>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One sub-agent role in the multi-agent topology (#163).
pub struct MultiAgentRoleEntry {
    pub role: String,
    pub spawns: u64,
    pub resumes: u64,
    pub share_pct: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/multi_agent_stats` (#163).
pub struct MultiAgentStatsResponse {
    pub total_spawns: u64,
    pub total_resumes: u64,
    /// Roles sorted by spawns descending.
    pub roles: Vec<MultiAgentRoleEntry>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// Codex busy-vs-idle breakdown per (model, project) (#164).
pub struct CodexTurnBreakdownRow {
    pub model: String,
    /// Basename of the `cwd` attribute (project directory name).
    pub project: String,
    pub turn_count: u64,
    pub avg_duration_ms: f64,
    /// Average CPU-busy time per turn in milliseconds (tool execution etc.).
    pub avg_busy_ms: f64,
    /// Average idle (model-wait) time per turn in milliseconds.
    pub avg_idle_ms: f64,
    /// `avg_busy_ms / avg_duration_ms`; 0.0 when duration is zero.
    pub busy_ratio: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/codex_turn_breakdown` (#164).
pub struct CodexTurnBreakdownResponse {
    /// Sorted by turn_count descending.
    pub rows: Vec<CodexTurnBreakdownRow>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One UTC calendar day in the Codex idle-ratio series (#181).
pub struct CodexIdleRatioRow {
    /// UTC calendar day `YYYY-MM-DD` (same convention as the daily tool mix).
    pub date: String,
    /// Per-span idle ratio `idle_ns / (busy_ns + idle_ns)` averaged over
    /// the day's spans — a fraction 0-1. High = model wait dominates;
    /// low = tool execution dominates.
    pub avg_idle_ratio: f64,
    pub avg_busy_ms: f64,
    pub avg_idle_ms: f64,
    pub span_count: u64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/codex_idle_ratio` (#181). Empty when no
/// Codex spans carry both `busy_ns` and `idle_ns` in the window.
pub struct CodexIdleRatioResponse {
    /// Rows in date ascending order.
    pub rows: Vec<CodexIdleRatioRow>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One (session, model) row in the session×model cross-tab (#115).
pub struct SessionModelRow {
    /// Short prefix of the session ID (first 8 hex chars) for display.
    pub session_id: String,
    pub model: String,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Estimated cost in USD; None when no pricing matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/session_model_breakdown` (#115).
pub struct SessionModelBreakdown {
    /// Rows sorted by cost desc (nulls last), then requests desc.
    pub rows: Vec<SessionModelRow>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One speed/effort-level bucket (#114).
pub struct SpeedBucket {
    /// The value of the `speed` attribute (e.g. "normal", "extended").
    /// `None` = spans that carry no speed attribute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<String>,
    pub model: String,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/speed_distribution` (#114).
pub struct SpeedDistribution {
    /// Rows sorted by requests desc.
    pub rows: Vec<SpeedBucket>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One tool's row in the cross-tool TTFT comparison.
pub struct CrossToolTtftRow {
    /// Short human-readable label derived from `otel.scope.name`
    /// (e.g. "claude_code", "opencode", "codex").
    pub tool: String,
    pub model: String,
    /// Valid TTFT samples behind the aggregates (normalised via the
    /// canonical normaliser; rejected values are not counted).
    pub count: u64,
    /// Emitted TTFT values that could not represent first-token latency
    /// (unparsable, negative, or exceeding the span duration).
    #[serde(default)]
    pub invalid_count: usize,
    /// Valid values at least 90% of the complete request duration
    /// (buffering-proxy shape: the "first token" is the whole response).
    #[serde(default)]
    pub degenerate_count: usize,
    /// True when at least 10 valid values exist and 90% are near complete
    /// duration — the row's numbers are request duration, not TTFT.
    #[serde(default)]
    pub degenerate: bool,
    /// Average TTFT in milliseconds.
    pub avg_ms: f64,
    /// Minimum TTFT in milliseconds.
    pub min_ms: f64,
    /// p90 TTFT in milliseconds (NULL when fewer than 10 samples).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p90_ms: Option<f64>,
    /// Maximum TTFT in milliseconds.
    pub max_ms: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/cross_tool_ttft`.
pub struct CrossToolTtftResponse {
    /// Rows sorted by tool asc, avg_ms asc.
    pub rows: Vec<CrossToolTtftRow>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One hook event's overhead row.
pub struct HookOverheadRow {
    /// The hook event name (PreToolUse, PostToolUse, …).
    pub event: String,
    /// Total invocations in the window.
    pub count: u64,
    /// Sum of all hook durations in milliseconds.
    pub total_ms: f64,
    /// Average duration per invocation in milliseconds.
    pub avg_ms: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/hook_overhead`.
pub struct HookOverheadResponse {
    /// Rows sorted by total_ms descending.
    pub rows: Vec<HookOverheadRow>,
    /// Grand total hook time across all event types, in milliseconds.
    pub grand_total_ms: f64,
    pub filters_applied: Vec<String>,
}
}

// ── Tool Failure Rates (#insight-1) ──────────────────────────────────────────

api_type! {
/// One tool's failure-rate row.
pub struct ToolFailureRow {
    /// Tool name (e.g. "edit", "ram_memorize").
    pub tool: String,
    /// Total invocations in the window.
    pub total: u64,
    /// Number of failed invocations.
    pub failures: u64,
    /// Failure percentage (0.0–100.0).
    pub fail_pct: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/tool_failure_rates`.
pub struct ToolFailureRatesResponse {
    /// Rows sorted by failures descending.
    pub rows: Vec<ToolFailureRow>,
    pub filters_applied: Vec<String>,
}
}

// ── Daily Tool Mix (#insight-2, tokens+cost #179) ─────────────────────────────

api_type! {
/// One tool's activity for a single calendar day.
pub struct DailyToolMixRow {
    /// Calendar day in ISO-8601 format (YYYY-MM-DD), UTC.
    pub day: String,
    /// Short tool label: "claude_code", "opencode", "codex".
    pub tool: String,
    /// Number of metric datapoints for this tool on this day.
    pub datapoints: u64,
    /// LLM input tokens for this tool on this day (#179).
    pub input_tokens: u64,
    /// LLM output tokens for this tool on this day (#179).
    pub output_tokens: u64,
    /// LLM prompt-cache read tokens for this tool on this day (#179).
    pub cache_read_tokens: u64,
    /// Total USD cost for this tool on this day, priced by the API layer
    /// from the per-model breakdown; `None` when no pricing data applies
    /// (#179).
    pub total_cost_usd: Option<f64>,
}
}

api_type! {
/// Per-model token breakdown behind a (day, tool) row. The API layer prices
/// these rows to fill `DailyToolMixRow::total_cost_usd` (#179).
pub struct DailyToolMixModelRow {
    /// Calendar day in ISO-8601 format (YYYY-MM-DD), UTC.
    pub day: String,
    /// Short tool label.
    pub tool: String,
    /// Model name (`(unknown)` when the span carries no model attribute).
    pub model: String,
    /// LLM input tokens.
    pub input_tokens: u64,
    /// LLM output tokens.
    pub output_tokens: u64,
    /// LLM prompt-cache creation tokens (priced; not part of the
    /// user-facing token totals).
    pub cache_creation_tokens: u64,
    /// LLM prompt-cache read tokens.
    pub cache_read_tokens: u64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/daily_tool_mix`.
pub struct DailyToolMixResponse {
    /// Rows in (day asc, tool asc) order.
    pub rows: Vec<DailyToolMixRow>,
    /// Per-model token breakdown in (day asc, tool asc, model asc) order
    /// (#179).
    pub model_rows: Vec<DailyToolMixModelRow>,
    /// Distinct tool labels present in the data.
    pub tools: Vec<String>,
    pub filters_applied: Vec<String>,
}
}
