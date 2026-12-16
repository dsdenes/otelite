// ── Session depth vs cost (#180) ─────────────────────────────────────────────

api_type! {
/// One (session, model) aggregate from storage (#180). The API layer
/// prices each row and folds them into per-session costs before the
/// bucket statistics are computed.
pub struct SessionDepthSessionRow {
    pub session_id: String,
    /// Short tool label, same convention as the daily tool mix.
    pub tool: String,
    /// Model name (`(unknown)` when the span carries no model attribute).
    pub model: String,
    /// LLM request spans in this (session, model) group.
    pub turns: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Prompt-cache creation tokens (priced; not part of the user-facing
    /// token totals).
    pub cache_creation_tokens: u64,
    /// Prompt-cache read tokens.
    pub cache_read_tokens: u64,
}
}

api_type! { with Default;
/// Response of the storage query behind `GET /api/genai/session_depth_cost`.
pub struct SessionDepthStorageResponse {
    pub rows: Vec<SessionDepthSessionRow>,
    pub filters_applied: Vec<String>,
}
}

/// One session's input to the bucket statistics (#180).
#[derive(Debug, Clone)]
pub struct SessionDepthSession {
    pub session_id: String,
    pub tool: String,
    /// LLM request spans across all models.
    pub turn_count: u64,
    /// Priced cost; `None` when none of the session's models have pricing
    /// data (excluded from cost stats, never treated as zero).
    pub cost_usd: Option<f64>,
}

api_type! {
/// Aggregate stats for one (tool, turn-count bucket) (#180).
pub struct SessionDepthBucket {
    pub tool: String,
    /// Turn-count bucket label: "1-5", "6-15", "16-30", "31-50", "51+".
    pub bucket: String,
    /// Sessions in the bucket (turn_count >= 2).
    pub sessions: u64,
    /// Mean turn count across the bucket's sessions.
    pub avg_turns: f64,
    /// p50 session cost over the priced sessions; `None` when the bucket
    /// has no priced sessions.
    pub median_cost_usd: Option<f64>,
    /// p95 session cost over the priced sessions; `None` when the bucket
    /// has no priced sessions.
    pub p95_cost_usd: Option<f64>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/session_depth_cost` (#180).
pub struct SessionDepthCostResponse {
    /// Rows in (tool asc, bucket asc) order.
    pub rows: Vec<SessionDepthBucket>,
    pub filters_applied: Vec<String>,
}
}

// ── Productivity (#177) ──────────────────────────────────────────────────────

api_type! {
/// Git output for one (day, tool) pair. Days are UTC calendar days, the same
/// convention as `DailyToolMixRow::day`, so the two endpoints join on the
/// same (day, tool) key. Commits and PRs are emitted by Claude Code only;
/// lines of code by Claude Code and opencode — tools that do not emit a
/// counter report 0 for it (#177).
pub struct ProductivityRow {
    /// Calendar day in ISO-8601 format (YYYY-MM-DD), UTC.
    pub day: String,
    /// Short tool label: "claude_code", "opencode", ...
    pub tool: String,
    /// Commits landed that day.
    pub commits: u64,
    /// Pull requests opened that day.
    pub prs: u64,
    /// Lines of code added that day.
    pub lines_added: i64,
    /// Lines of code removed that day.
    pub lines_removed: i64,
    /// Total USD cost for this tool on this day, priced by the API layer
    /// from the daily tool mix; `None` when no pricing data applies.
    pub cost_usd: Option<f64>,
    /// `cost_usd / commits`; `None` when either is missing or commits is 0.
    pub cost_per_commit_usd: Option<f64>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/productivity`.
pub struct ProductivityResponse {
    /// Rows in (day asc, tool asc) order; a (day, tool) pair appears only
    /// when at least one of its counters moved that day.
    pub rows: Vec<ProductivityRow>,
    pub filters_applied: Vec<String>,
}
}

// ── Skills Activity (#insight-3) ─────────────────────────────────────────────

api_type! {
/// One skill's usage row.
pub struct SkillActivityRow {
    /// Skill name (e.g. "code-review", "inbox-triage").
    pub skill: String,
    /// How the skill was invoked: "implicit" or "explicit".
    pub invoke_type: String,
    /// Number of injections in the window.
    pub injections: u64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/skill_activity`.
pub struct SkillActivityResponse {
    /// Rows sorted by injections descending.
    pub rows: Vec<SkillActivityRow>,
    /// Total injection count.
    pub total_injections: u64,
    pub filters_applied: Vec<String>,
}
}

// ── Skill Outcome Correlation (#168) ─────────────────────────────────────────

api_type! {
/// Correlation row: token/turn comparison for sessions with vs without a skill.
pub struct SkillOutcomeRow {
    /// Skill name.
    pub skill: String,
    /// Sessions that fired this skill in the window.
    pub sessions_with: u64,
    /// Sessions that did NOT fire this skill in the window.
    pub sessions_without: u64,
    /// Mean total tokens (input+output) per session that used this skill.
    pub avg_tokens_with: f64,
    /// Mean total tokens (input+output) per session that did not use this skill.
    pub avg_tokens_without: f64,
    /// avg_tokens_with / avg_tokens_without (None when no "without" sessions exist).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_ratio: Option<f64>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/skill_outcomes`.
pub struct SkillOutcomesResponse {
    pub rows: Vec<SkillOutcomeRow>,
    pub filters_applied: Vec<String>,
}
}

// ── Model-Selection Heatmap (#169) ───────────────────────────────────────────

api_type! {
/// One cell of the model-selection heatmap: (role, tool, model) tuple.
pub struct ModelSelectionRow {
    /// Agent role (e.g. "orchestrator", "researcher") or "(all)" when role is absent.
    pub role: String,
    /// Short tool label: "claude_code", "opencode", "codex", "pi", etc.
    pub tool: String,
    /// Model name as reported by the span.
    pub model: String,
    /// Number of LLM requests for this (role, tool, model) combination.
    pub requests: u64,
    /// Total output tokens for this combination.
    pub output_tokens: u64,
    /// Share of total output tokens in this role (0.0–100.0).
    pub token_share_pct: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/model_selection_heatmap`.
pub struct ModelSelectionHeatmapResponse {
    pub rows: Vec<ModelSelectionRow>,
    /// Distinct roles present.
    pub roles: Vec<String>,
    /// Distinct tools present.
    pub tools: Vec<String>,
    pub filters_applied: Vec<String>,
}
}

// ── Recent Errors (#175) ──────────────────────────────────────────────────────

api_type! {
/// One recent error event from a span or log.
///
/// Error messages are truncated to 200 chars to satisfy the #120 privacy
/// invariant — attribute values that look like prompts are never returned
/// verbatim in full.
pub struct RecentErrorRow {
    /// Tool harness that emitted this span (inferred from scope name).
    pub tool: String,
    /// Span start time in nanoseconds since Unix epoch.
    pub timestamp: i64,
    /// Span or log name.
    pub name: String,
    /// Model, when present on the span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Session ID, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Trace ID — allows drilling into `/traces/{trace_id}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// Error message: `status_message`, finish reason, or log body,
    /// truncated to 200 chars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Source of the error: `"span_status"`, `"finish_reason"`, or `"log"`.
    pub source: String,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/recent_errors`.
pub struct RecentErrorsResponse {
    pub rows: Vec<RecentErrorRow>,
    pub filters_applied: Vec<String>,
}
}
