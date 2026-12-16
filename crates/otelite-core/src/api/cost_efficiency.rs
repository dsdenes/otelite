// ── Cost projection (#170) ───────────────────────────────────────────────────

api_type! {
/// Per-model row of the monthly cost projection (#170).
pub struct CostProjectionModel {
    /// Model name.
    pub model: String,
    /// Average daily cost over the trailing 7 calendar days (USD).
    pub avg_daily: f64,
    /// Projected cost for the current calendar month at the 7-day rate:
    /// month-to-date + `avg_daily` × days remaining (USD).
    pub projected: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/cost_projection` (#170).
pub struct CostProjectionResponse {
    /// Average daily spend over the trailing 7 calendar days (USD).
    pub avg_daily_7d: f64,
    /// Average daily spend over the trailing 30 calendar days (USD).
    pub avg_daily_30d: f64,
    /// Full days after today in the current UTC calendar month (0 on the
    /// last day).
    pub days_remaining: u32,
    /// Projected total spend for the current calendar month at the 7-day
    /// rate: month-to-date + `avg_daily_7d` × `days_remaining` (USD).
    pub projected_month_total: f64,
    /// Per-model projections, sorted by projected cost descending.
    pub by_model: Vec<CostProjectionModel>,
    pub filters_applied: Vec<String>,
}
}

// ── Cost by project (#173) ───────────────────────────────────────────────────

api_type! {
/// One (project, tool, model) cost row. `cost_usd` / `cost_source` are
/// filled by the API layer from the pricing data; `cost_usd` stays `None`
/// when the model has no known pricing — never a fabricated zero (#173).
pub struct CostByProjectRow {
    /// Project label (`project.id` from opencode spans); spans without a
    /// project label (codex / claude_code) group under "unattributed".
    pub project: String,
    /// Short tool label, same convention as the daily tool mix.
    pub tool: String,
    /// Model name (`(unknown)` when the span carries no model attribute).
    pub model: String,
    /// LLM requests in the window for this (project, tool, model).
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Prompt-cache creation tokens (priced; not part of the user-facing
    /// token totals).
    pub cache_creation_tokens: u64,
    /// Prompt-cache read tokens.
    pub cache_read_tokens: u64,
    /// Total USD cost for this row, or `None` when unpriced.
    pub cost_usd: Option<f64>,
    /// Where the price came from (e.g. "litellm", "fallback"), set
    /// alongside `cost_usd`.
    pub cost_source: Option<String>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/cost_by_project` (#173).
pub struct CostByProjectResponse {
    /// Rows in (project asc, tool asc, model asc) order; the web/CLI sort
    /// by cost for display.
    pub rows: Vec<CostByProjectRow>,
    pub filters_applied: Vec<String>,
}
}

// ── Session duration distribution (#183) ────────────────────────────────────

api_type! {
/// One session's duration observation (#183): the (tool, session) pair
/// and its duration in seconds.
pub struct SessionDurationRow {
    pub session_id: String,
    /// Short tool label, same convention as the daily tool mix.
    pub tool: String,
    pub duration_secs: f64,
}
}

api_type! { with Default;
/// Response of the storage query behind `GET /api/genai/session_duration`
/// (#183): one row per (tool, session).
pub struct SessionDurationStorageResponse {
    pub rows: Vec<SessionDurationRow>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One (tool, bucket) histogram cell (#183).
pub struct SessionDurationBucket {
    pub tool: String,
    /// Fixed label: `<5m`, `5-15m`, `15-30m`, `30-60m`, `>60m`.
    pub bucket: String,
    pub count: u64,
    /// Share of ALL sessions in the window (the table column sums to
    /// 100 over every row).
    pub pct: f64,
}
}

api_type! { with Default;
/// Scalar stats over all sessions in the window (#183).
pub struct SessionDurationStats {
    pub sessions: u64,
    pub median_minutes: f64,
    pub p95_minutes: f64,
    pub mean_minutes: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/session_duration` (#183).
pub struct SessionDurationResponse {
    /// Per-(tool, bucket) cells, in (bucket asc, tool asc) order.
    pub buckets: Vec<SessionDurationBucket>,
    pub stats: SessionDurationStats,
    pub filters_applied: Vec<String>,
}
}

// ── Lines-of-code efficiency (#178) ─────────────────────────────────────────

api_type! {
/// One (tool, model) row in the storage query behind
/// `GET /api/genai/loc_efficiency` (#178): added lines plus the token
/// sums the API prices.
pub struct LocEfficiencyStorageRow {
    /// Short tool label, same convention as the daily tool mix.
    pub tool: String,
    /// Bare model name; `(unknown)` when the source carries no model
    /// (opencode's LOC metric has none).
    pub model: String,
    /// Lines ADDED in the window (the counter's `type=added` label) —
    /// code produced, not deletions.
    pub lines_added: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
}
}

api_type! { with Default;
/// Response of the storage query behind `GET /api/genai/loc_efficiency`
/// (#178): one row per (tool, model) that has an LOC source, plus the
/// opencode per-model zero-line token rows the API sums into the
/// opencode efficiency row.
pub struct LocEfficiencyStorageResponse {
    pub rows: Vec<LocEfficiencyStorageRow>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One (tool, model) efficiency row (#178).
pub struct LocEfficiencyRow {
    pub tool: String,
    /// Bare model name; `(unknown)` when the source carries no model.
    pub model: String,
    /// Lines added in the window.
    pub total_lines: u64,
    /// Priced cost of the (tool, model) tokens in the window; `None`
    /// when the model is unpriced (never fabricated as zero).
    pub total_cost_usd: Option<f64>,
    /// `total_cost_usd / total_lines * 100`; `None` when unpriced or
    /// when no lines were added.
    pub cost_per_100_lines: Option<f64>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/loc_efficiency` (#178), sorted by
/// `cost_per_100_lines` ascending (cheapest first), unpriced rows last.
pub struct LocEfficiencyResponse {
    pub rows: Vec<LocEfficiencyRow>,
    pub filters_applied: Vec<String>,
}
}
