api_type! { with Copy, Default, PartialEq;
/// Token usage for one agent harness, all five categories.
pub struct AgentTokenUsage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub reasoning: u64,
}
}

impl AgentTokenUsage {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write + self.reasoning
    }

    /// Add another usage into this one (same categories, all five).
    pub fn fold_tokens(&mut self, other: AgentTokenUsage) {
        self.accumulate(&other);
    }

    pub fn pricing_usage(&self) -> crate::pricing::TokenUsage {
        crate::pricing::TokenUsage {
            input: self.input,
            output: self.output + self.reasoning,
            cache_creation: self.cache_write,
            cache_read: self.cache_read,
        }
    }

    pub fn accumulate(&mut self, other: &AgentTokenUsage) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.reasoning += other.reasoning;
    }
}

api_type! {
/// One time bucket of an agent's `series` array.
pub struct AgentSeriesPoint {
    /// Bucket start (ns), aligned to `bucket_secs`.
    pub ts: i64,
    /// Total tokens (all categories) in the bucket.
    pub tokens: u64,
    /// Cost in the bucket; `None` when no model in the bucket has known
    /// pricing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}
}

api_type! {
/// Per-harness rollup: which agent, how many sessions, what it spent, what
/// it did. `agent` is the harness name ("opencode", "codex", "claude"), not
/// a sub-agent role.
pub struct AgentRollup {
    pub agent: String,
    /// Sessions started in the window.
    pub sessions: u64,
    /// Spend in USD. `None` when no model has known pricing (estimated
    /// agents) — never a fabricated zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// "actual" (the harness's own cost counter) or "estimated"
    /// (tokens x pricing table).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_source: Option<String>,
    pub tokens: AgentTokenUsage,
    pub tool_calls: u64,
    /// Failed/retried API requests where the harness reports them; `None`
    /// when the harness emits no retry telemetry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retries: Option<u64>,
    /// Per-bucket cost/tokens for the chart, ascending by `ts`.
    pub series: Vec<AgentSeriesPoint>,
}
}

api_type! {
/// Per-harness rollup response. `agents` is sorted by total cost (estimated
/// or actual) descending, ties by agent name.
pub struct AgentRollupResponse {
    pub agents: Vec<AgentRollup>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

/// Storage-layer per-agent rollup: token detail per model (the API layer
/// prices it) plus the harness cost counter where one exists. Not a wire
/// type — see [`AgentRollupResponse`].
#[derive(Debug, Clone)]
pub struct AgentRollupStorage {
    pub agent: String,
    pub sessions: u64,
    pub tool_calls: u64,
    pub retries: Option<u64>,
    /// The harness's own cost counter delta in the window (opencode only;
    /// `None` for harnesses without a cost metric — [`enrich`] falls back
    /// to tokens x pricing).
    pub counter_cost_usd: Option<f64>,
    /// Per-model token totals, for API-layer pricing.
    pub models: Vec<(String, AgentTokenUsage)>,
    /// Per-bucket per-model tokens; `ts` is the aligned bucket start.
    pub series: Vec<(i64, Vec<(String, AgentTokenUsage)>)>,
}

impl AgentRollupStorage {
    /// Price this rollup into a wire [`AgentRollup`]. opencode's cost is its
    /// own spend counter ("actual"); other harnesses are estimated from
    /// tokens x pricing (their cost counters under-report on the live data).
    /// Reasoning is billed at the output rate, same convention as the
    /// reasoning-share endpoint.
    pub fn enrich(self, pricing_db: &crate::pricing::PricingDatabase) -> AgentRollup {
        let mut tokens = AgentTokenUsage::default();
        let mut estimated: Option<f64> = None;
        for (model, model_tokens) in &self.models {
            tokens.accumulate(model_tokens);
            if let Some(cost) = pricing_db
                .compute_cost(Some(model.as_str()), model_tokens.pricing_usage(), None)
                .cost
            {
                estimated = Some(estimated.unwrap_or(0.0) + cost);
            }
        }

        let mut series: Vec<AgentSeriesPoint> = self
            .series
            .into_iter()
            .map(|(ts, per_model)| {
                let mut bucket_tokens = 0u64;
                let mut bucket_cost: Option<f64> = None;
                for (model, model_tokens) in per_model {
                    bucket_tokens += model_tokens.total();
                    if let Some(cost) = pricing_db
                        .compute_cost(Some(&model), model_tokens.pricing_usage(), None)
                        .cost
                    {
                        bucket_cost = Some(bucket_cost.unwrap_or(0.0) + cost);
                    }
                }
                AgentSeriesPoint {
                    ts,
                    tokens: bucket_tokens,
                    cost_usd: bucket_cost,
                }
            })
            .collect();
        series.sort_by_key(|p| p.ts);

        let (cost_usd, cost_source) = match self.counter_cost_usd {
            Some(actual) => (Some(actual), Some("actual".to_string())),
            None => (estimated, Some("estimated".to_string())),
        };

        AgentRollup {
            agent: self.agent,
            sessions: self.sessions,
            cost_usd,
            cost_source,
            tokens,
            tool_calls: self.tool_calls,
            retries: self.retries,
            series,
        }
    }
}

api_type! {
/// One entry of a project's `top_models`.
pub struct ProjectTopModel {
    pub model: String,
    /// Tokens × pricing; `None` when the model has no known pricing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    pub tokens: AgentTokenUsage,
}
}

api_type! {
/// Per-project rollup: which project, how many sessions, what it spent.
/// `project_id` is the opencode `project.id` label; codex and claude emit
/// no project label today, so their activity is grouped under the
/// sentinel `"unattributed"` (the limitation, not a gap in the query).
pub struct ProjectRollup {
    pub project_id: String,
    pub sessions: u64,
    /// Spend in USD; `None` when no cost can be established — never a
    /// fabricated zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// "actual" (the opencode cost counter covers the project),
    /// "estimated" (tokens × pricing), or "mixed" (the unattributed row:
    /// a counter for label-less opencode sessions plus priced codex/claude
    /// tokens).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_source: Option<String>,
    pub tokens: AgentTokenUsage,
    /// Up to 5 models, cost desc (unpriced models last, tokens desc).
    pub top_models: Vec<ProjectTopModel>,
}
}

api_type! {
/// Per-project rollup response, sorted by cost desc (unpriced last),
/// ties by `project_id`.
pub struct ProjectRollupResponse {
    pub projects: Vec<ProjectRollup>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

/// Storage-layer per-project rollup. Not a wire type — see
/// [`ProjectRollupResponse`].
#[derive(Debug, Clone)]
pub struct ProjectRollupStorage {
    pub project_id: String,
    pub sessions: u64,
    /// The opencode cost-counter delta for this project's sessions
    /// (`None` when the project has no counter cost).
    pub counter_cost_usd: Option<f64>,
    /// Per-model token totals, for API-layer pricing.
    pub models: Vec<(String, AgentTokenUsage)>,
    /// False (the common case): `counter_cost_usd` prices the same tokens
    /// as `models` — it is the authoritative cost. True (only the
    /// unattributed row): the counter covers label-less opencode sessions
    /// while `models` holds codex/claude tokens, so the two costs are
    /// disjoint and add up.
    pub counter_disjoint_from_tokens: bool,
}

impl ProjectRollupStorage {
    /// Price this rollup into a wire [`ProjectRollup`]. Same convention as
    /// [`AgentRollupStorage::enrich`]: reasoning is billed at the output
    /// rate.
    pub fn enrich(self, pricing_db: &crate::pricing::PricingDatabase) -> ProjectRollup {
        let mut tokens = AgentTokenUsage::default();
        let mut priced: Vec<(String, Option<f64>, AgentTokenUsage)> = Vec::new();
        for (model, model_tokens) in &self.models {
            tokens.accumulate(model_tokens);
            let cost = pricing_db
                .compute_cost(Some(model.as_str()), model_tokens.pricing_usage(), None)
                .cost;
            priced.push((model.clone(), cost, *model_tokens));
        }
        // Cost desc, unpriced last, then tokens desc.
        priced.sort_by(|a, b| {
            b.1.unwrap_or(0.0)
                .partial_cmp(&a.1.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.total().cmp(&a.2.total()))
        });
        let estimated: Option<f64> = priced
            .iter()
            .filter_map(|(_, c, _)| *c)
            .reduce(|s, c| s + c);
        let top_models = priced
            .into_iter()
            .take(5)
            .map(|(model, cost_usd, tokens)| ProjectTopModel {
                model,
                cost_usd,
                tokens,
            })
            .collect();

        let (cost_usd, cost_source) = if self.counter_disjoint_from_tokens {
            match (self.counter_cost_usd, estimated) {
                // A $0 counter is not a cost source of its own.
                (Some(c), Some(e)) => (
                    Some(c + e),
                    Some(if c > 0.0 { "mixed" } else { "estimated" }.to_string()),
                ),
                (Some(c), None) => (Some(c), Some("actual".to_string())),
                (None, Some(e)) => (Some(e), Some("estimated".to_string())),
                (None, None) => (None, Some("estimated".to_string())),
            }
        } else {
            match self.counter_cost_usd {
                Some(actual) => (Some(actual), Some("actual".to_string())),
                None => (estimated, Some("estimated".to_string())),
            }
        };

        ProjectRollup {
            project_id: self.project_id,
            sessions: self.sessions,
            cost_usd,
            cost_source,
            tokens,
            top_models,
        }
    }
}

api_type! { with Copy, Default, PartialEq;
/// Token usage split for one sub-agent role.
pub struct RoleTokenUsage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub reasoning: u64,
}
}

impl RoleTokenUsage {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write + self.reasoning
    }
}

api_type! {
/// Per-model token breakdown for one sub-agent role. Cost is enriched by the
/// API layer from the pricing table; `cost` is `None` when the model has no
/// known pricing (e.g. local models).
pub struct RoleModelBreakdown {
    pub model: String,
    pub tokens: RoleTokenUsage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_reason: Option<String>,
}
}

api_type! {
/// Cost and token attribution for one sub-agent role (the opencode `agent`
/// label). `share_pct` is the role's share of total tokens across all roles
/// (cost-based shares would be misleading while local models carry no price).
pub struct AgentRoleBreakdown {
    /// Role name; missing `agent` labels are reported as "unknown".
    pub role: String,
    pub tokens: RoleTokenUsage,
    /// Distinct sessions that used this role in the window.
    pub sessions: u64,
    /// Sum of per-model costs; `None` when no model in the role has pricing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_pct: Option<f64>,
    /// Top 5 models by total tokens.
    pub top_models: Vec<RoleModelBreakdown>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/agent_roles`.
pub struct AgentRolesResponse {
    /// Roles sorted by total tokens descending.
    pub roles: Vec<AgentRoleBreakdown>,
    /// Share of all tokens attributed to the "unknown" role (`None` when no
    /// rows have an `agent` label at all).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unknown_share_pct: Option<f64>,
    /// Agents whose telemetry this analysis covers. Claude Code and Codex do
    /// not emit a role label today, so this is currently `["opencode"]`.
    pub agents_covered: Vec<String>,
    /// Filter dimensions the endpoint actually applied (global filter bar,
    /// #135). Empty when the endpoint accepts but does not apply filters.
    pub filters_applied: Vec<String>,
}
}

api_type! {
/// One project in the cross-agent project rollup (#160).
pub struct ProjectRollupEntry {
    /// Basename of the `cwd` path for Codex turns; opaque `project.id` for opencode.
    pub project: String,
    /// Agents that contributed to this project.
    pub agents: Vec<String>,
    pub total_tokens: u64,
    pub requests: u64,
    /// Estimated cost; `None` when no model has known pricing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}
}

api_type! { with Default;
/// Response for `GET /api/genai/project_rollup` (#160).
pub struct AgentProjectRollupResponse {
    pub projects: Vec<ProjectRollupEntry>,
    pub filters_applied: Vec<String>,
}
}

#[cfg(test)]
mod agent_token_usage_tests {
    use super::*;

    #[test]
    fn pricing_usage_bills_reasoning_at_output_rate() {
        let usage = AgentTokenUsage {
            input: 10,
            output: 20,
            cache_read: 30,
            cache_write: 40,
            reasoning: 5,
        };
        let priced = usage.pricing_usage();
        assert_eq!(priced.input, 10);
        assert_eq!(priced.output, 25);
        assert_eq!(priced.cache_creation, 40);
        assert_eq!(priced.cache_read, 30);
    }

    #[test]
    fn accumulate_adds_every_category() {
        let mut total = AgentTokenUsage {
            input: 1,
            output: 2,
            cache_read: 3,
            cache_write: 4,
            reasoning: 5,
        };
        let other = AgentTokenUsage {
            input: 10,
            output: 20,
            cache_read: 30,
            cache_write: 40,
            reasoning: 50,
        };
        total.accumulate(&other);
        assert_eq!(
            total,
            AgentTokenUsage {
                input: 11,
                output: 22,
                cache_read: 33,
                cache_write: 44,
                reasoning: 55,
            }
        );
    }
}
