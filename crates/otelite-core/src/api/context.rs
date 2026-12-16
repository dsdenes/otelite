api_type! {
/// Session header for the session context endpoint (issue #134).
pub struct SessionContextSession {
    pub id: String,
    /// Detected agent: claude | opencode | codex (None when unrecognised).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// opencode's `project.id` label; absent for claude/codex (they emit no
    /// project label).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// "full" | "partial": how much of this agent's span set carries
    /// session.id. opencode labels only llm/tool spans; codex labels only
    /// `mcp.tools.call` spans. claude labels its whole span set.
    pub span_coverage: String,
}
}

api_type! {
/// One span in the session context (issue #134).
pub struct SessionContextSpan {
    pub trace_id: String,
    pub span_id: String,
    pub name: String,
    pub start_time: i64,
    pub duration_ns: i64,
    /// `model` attribute when present (timeline labels).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}
}

api_type! {
/// One log in the session context (issue #134). Body is truncated to
/// 512 chars.
pub struct SessionContextLog {
    pub timestamp: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    pub body: String,
}
}

api_type! {
/// Aggregated metric series for one metric name in the session context
/// (issue #134) — counts and scalar stats, not raw points.
pub struct SessionContextMetric {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// OTel metric type: 0 gauge, 1 counter, 2 histogram (see MetricType).
    pub metric_type: u8,
    pub count: u64,
    /// Sum/min/max over scalar (gauge/counter) points; None when the
    /// series has no scalar values (e.g. histograms only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sum: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    pub first_ts: i64,
    pub last_ts: i64,
}
}

api_type! {
/// One merged span/log event on the session timeline (issue #134).
pub struct SessionContextTimelineEvent {
    pub ts: i64,
    /// "span" | "log".
    pub kind: String,
    /// e.g. "llm_request claude-opus-5[1m]" or "api_request WARN".
    pub label: String,
}
}

api_type! {
/// GET /api/sessions/:id/context — everything observed for one session on
/// one timeline (issue #134). Spans and logs are truncated to `limit` with
/// `*_total` counts (counting the queried scope: the time window, when one
/// is given, else the whole session); metrics are aggregated per name, not
/// raw-dumped.
pub struct SessionContextResponse {
    pub session: SessionContextSession,
    #[serde(default)]
    pub spans: Vec<SessionContextSpan>,
    pub spans_total: u64,
    #[serde(default)]
    pub logs: Vec<SessionContextLog>,
    pub logs_total: u64,
    #[serde(default)]
    pub metrics: Vec<SessionContextMetric>,
    /// Spans and logs merged, ascending by ts, capped at `limit`.
    #[serde(default)]
    pub timeline: Vec<SessionContextTimelineEvent>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}
