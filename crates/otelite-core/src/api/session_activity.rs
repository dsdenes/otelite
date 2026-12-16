// ── Rare tool sessions (#176) ───────────────────────────────────────────────

api_type! {
/// Per-model token breakdown within one rare-tool session (#176).
pub struct RareToolSessionModel {
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
}
}

api_type! {
/// One session of a rare tool (#176) — pi, deepseek, or any
/// experimental harness outside the main-tool set with fewer than the
/// rarity threshold sessions in the window.
pub struct RareToolSession {
    /// Short tool label, same convention as the daily tool mix.
    pub tool: String,
    pub session_id: String,
    /// First LLM span start (ns since Unix epoch).
    pub start_time: i64,
    /// Last span end minus first span start, in milliseconds.
    pub duration_ms: u64,
    /// The model with the most tokens in the session (the "which
    /// model" summary); `(unknown)` when none carries tokens.
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    /// Priced session cost; `None` when no model is priced (partial
    /// sums are kept, never a fabricated zero).
    pub cost_usd: Option<f64>,
    /// Most common top-level span name — the task hint. Empty string
    /// when the session has no top-level spans.
    pub top_span_name: String,
    /// Per-model breakdown, total tokens descending (name asc on ties).
    pub models: Vec<RareToolSessionModel>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/rare_tool_sessions` (#176), newest
/// first.
pub struct RareToolSessionsResponse {
    pub rows: Vec<RareToolSession>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One (session, tool, model) row from the rare-tool storage query
/// (#176) — the raw grouping the pure builder folds into sessions.
pub struct RareToolSessionStorageRow {
    pub session_id: String,
    pub tool: String,
    pub model: String,
    /// First LLM span start in the window (ns).
    pub first_seen: i64,
    /// Last span end in the window (ns).
    pub last_seen: i64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
}
}

api_type! {
/// Top-level span-name frequency for one (session, tool) (#176) — the
/// source of the task hint.
pub struct RareToolSessionSpanName {
    pub session_id: String,
    pub tool: String,
    pub span_name: String,
    pub count: u64,
}
}

api_type! { with Default;
/// Response of the storage query behind
/// `GET /api/genai/rare_tool_sessions` (#176). Only spans whose tool
/// is outside the main-tool set are fetched.
pub struct RareToolSessionStorageResponse {
    pub rows: Vec<RareToolSessionStorageRow>,
    pub span_names: Vec<RareToolSessionSpanName>,
    pub filters_applied: Vec<String>,
}
}

// ── Human response latency (#171) ───────────────────────────────────────────

api_type! {
/// One inter-turn gap observation (#171): the wait between an
/// assistant turn ending and the next turn of the same session and
/// tool starting.
pub struct HumanLatencyGapRow {
    /// Short tool label, same convention as the daily tool mix.
    pub tool: String,
    /// Start of the span that follows the gap (ns since Unix epoch).
    pub at_ns: i64,
    pub gap_ms: f64,
}
}

api_type! { with Default;
/// Storage response for `GET /api/genai/human_response_latency`
/// (#171): raw gaps, already restricted to `0 < gap <= max_gap_secs`.
pub struct HumanLatencyStorageResponse {
    pub rows: Vec<HumanLatencyGapRow>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// Per-tool human-latency aggregate (#171).
pub struct HumanLatencyToolRow {
    pub tool: String,
    pub p50_ms: f64,
    pub p90_ms: f64,
    pub p95_ms: f64,
    /// Gaps counted.
    pub n: u64,
}
}

api_type! {
/// Per (tool, UTC hour) aggregate (#171).
pub struct HumanLatencyHourRow {
    /// 0-23.
    pub hour: u8,
    pub tool: String,
    pub p50_ms: f64,
    /// Gaps counted in this hour.
    pub n: u64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/human_response_latency` (#171).
/// Small gaps mean the flow state is intact; the hour view shows
/// which windows you work in per tool.
pub struct HumanResponseLatencyResponse {
    pub by_tool: Vec<HumanLatencyToolRow>,
    /// (hour asc, tool asc).
    pub by_hour: Vec<HumanLatencyHourRow>,
    pub filters_applied: Vec<String>,
}
}

// ── Session chains (#165) ────────────────────────────────────────────────────

api_type! {
/// One time burst (segment) of a session chain (#165): a contiguous run
/// of LLM spans whose consecutive gaps stay within the chain window.
pub struct SessionChainSegment {
    /// 1-based segment index in start-time order.
    pub index: u64,
    /// First span of the segment, ns since epoch.
    pub first_seen: i64,
    /// Last span of the segment, ns since epoch.
    pub last_seen: i64,
    /// LLM spans (turns) in this segment.
    pub turns: u64,
}
}

api_type! {
/// A session chain (#165): one work thread. A resumed session keeps its
/// stable session ID across the resumption (e.g. Claude Code's
/// `--continue`), so the chain's activity splits into segments at gaps
/// beyond the window — each segment is one uninterrupted burst.
pub struct SessionChain {
    /// The stable session ID — the chain's identity.
    pub chain_id: String,
    /// Tool of the session's first span (sessions are effectively
    /// single-tool).
    pub tool: String,
    pub segments: Vec<SessionChainSegment>,
    /// LLM spans across all segments.
    pub total_turns: u64,
    /// Total tokens (input + output + cache creation + cache read).
    pub total_tokens: u64,
    /// Total cost; `None` when no span in the chain could be priced
    /// (never a fabricated zero).
    pub total_cost_usd: Option<f64>,
    /// First span of the chain, ns since epoch.
    pub first_seen: i64,
    /// Last span of the chain, ns since epoch.
    pub last_seen: i64,
}
}

api_type! {
/// Per-span storage row feeding the session-chain build (#165).
pub struct SessionChainSpan {
    pub session_id: String,
    /// Short tool label, same convention as the daily tool mix.
    pub tool: String,
    /// Bare model name, same convention as the daily tool mix.
    pub model: String,
    /// Span start time, ns since epoch.
    pub start_time: i64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
}
}

api_type! { with Default;
/// Response of the storage query behind `GET /api/sessions/chains`
/// (#165): rows in (session_id asc, start_time asc) order — the order
/// the chain build requires.
pub struct SessionChainStorageResponse {
    pub rows: Vec<SessionChainSpan>,
    pub filters_applied: Vec<String>,
}
}

api_type! { with Default;
/// Response for `GET /api/sessions/chains` (#165): every session in the
/// window as a chain, in (total_tokens desc, chain_id asc) order.
pub struct SessionChainsResponse {
    pub chains: Vec<SessionChain>,
    pub filters_applied: Vec<String>,
}
}

// ── Tool switch overhead (#166) ──────────────────────────────────────────────

api_type! {
/// Per-span input to the tool-switch analysis (#166). `ttft_ms` is the
/// reconciled first-token latency (None when the span carries no TTFT
/// attribute the normaliser accepts).
pub struct ToolSwitchSpan {
    pub session_id: String,
    /// Short tool label, same convention as the daily tool mix.
    pub tool: String,
    /// Span start time, ns since epoch.
    pub start_time: i64,
    pub ttft_ms: Option<f64>,
}
}

api_type! { with Default;
/// Response of the storage query behind
/// `GET /api/genai/tool_switch_overhead` (#166): rows in
/// (session asc, start_time asc) order — the order the analysis
/// requires.
pub struct ToolSwitchStorageResponse {
    pub rows: Vec<ToolSwitchSpan>,
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One (from, to) tool transition aggregate (#166).
pub struct ToolSwitchTransition {
    pub from: String,
    pub to: String,
    /// Switches observed for this transition.
    pub count: u64,
    /// Mean gap (ms) between the last span of `from` and the first span
    /// of `to` at each switch.
    pub avg_gap_ms: f64,
    /// Mean (cold TTFT − warm TTFT of the destination tool) in ms over
    /// the switches that carry both measurements; `None` when no switch
    /// in this transition has a usable TTFT pair.
    pub avg_ttft_delta_ms: Option<f64>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/tool_switch_overhead` (#166).
pub struct ToolSwitchOverheadResponse {
    /// Tool boundaries detected (a boundary is a consecutive span pair in
    /// one session whose tools differ).
    pub switches: u64,
    /// Mean switch gap (ms); 0.0 when there are no switches.
    pub avg_gap_ms: f64,
    /// Mean TTFT of first-spans-after-switch (cold), ms; `None` when no
    /// cold span carries a TTFT measurement.
    pub avg_ttft_cold_ms: Option<f64>,
    /// Mean TTFT of same-tool continuation spans (warm), ms; `None`
    /// when no warm span carries a TTFT measurement.
    pub avg_ttft_warm_ms: Option<f64>,
    /// `avg_ttft_cold_ms / avg_ttft_warm_ms`; `None` when either side is
    /// unmeasured. > 1.0 means switches measurably slow the first token.
    pub overhead_ratio: Option<f64>,
    /// Per-transition aggregates, sorted by count desc then (from, to)
    /// asc for determinism.
    pub by_transition: Vec<ToolSwitchTransition>,
    pub filters_applied: Vec<String>,
}
}

// ── Time in tool (#172) ─────────────────────────────────────────────────────

api_type! {
/// Per-(tool, UTC calendar day) active-engagement row (#172).
///
/// Active engagement is the sum of inter-span gaps within a session,
/// where a gap counts in full only while it is at most the configured
/// ceiling — longer gaps are context switches, not thinking time, and
/// contribute zero. Each gap is attributed to the UTC day of the LATER
/// span (the day the gap closed).
pub struct TimeInToolRow {
    /// Short tool label, same convention as the daily tool mix.
    pub tool: String,
    /// UTC calendar day `YYYY-MM-DD` (same convention as daily tool mix).
    pub date: String,
    /// Active engagement minutes for this (tool, day).
    pub active_minutes: f64,
    /// Distinct sessions with at least one LLM span on this (tool, day).
    pub sessions: u64,
    /// `active_minutes / sessions` (0.0 when there are no sessions).
    pub avg_session_minutes: f64,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/time_in_tool` (#172) — same shape as
/// the daily tool mix, in minutes instead of datapoints.
pub struct TimeInToolResponse {
    /// Rows in (date asc, tool asc) order.
    pub rows: Vec<TimeInToolRow>,
    /// Distinct tools present, for the frontend legend.
    pub tools: Vec<String>,
    pub filters_applied: Vec<String>,
}
}
