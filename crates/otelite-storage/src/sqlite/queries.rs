//! `StorageBackend` implementation for the SQLite backend.

use super::{pool, purge, reader, schema, writer, SqliteBackend, READ_POOL_SIZE};
use async_trait::async_trait;
use otelite_core::filters::GenAiFilters;
use otelite_core::storage::{
    PurgeAllStats, PurgeOptions, QueryParams, Result, StorageBackend, StorageError, StorageStats,
};
use otelite_core::telemetry::{LogRecord, Metric, Span};
use rusqlite::Connection;

macro_rules! forward_read {
    ($self:expr, $reader:path $(, $arg:expr)* $(,)?) => {
        ($self).read_query(move |conn| {
            $reader(conn $(, $arg)*).map_err(StorageError::from)
        })
        .await
    };
}

#[async_trait]
impl StorageBackend for SqliteBackend {
    async fn initialize(&mut self) -> Result<()> {
        let db_path = self.db_path();

        if !db_path.to_string_lossy().starts_with(":memory:") {
            std::fs::create_dir_all(&self.config.data_dir).map_err(|e| {
                StorageError::InitializationError(format!("Failed to create data directory: {}", e))
            })?;
        }

        let conn = Connection::open(&db_path).map_err(|e| {
            StorageError::InitializationError(format!("Failed to open database: {}", e))
        })?;

        // busy_timeout: the purge scheduler (below) and manual purges open
        // their own writer connections, so this connection can meet an
        // in-flight purge transaction. Without a busy timeout the write
        // would fail instantly with SQLITE_BUSY and the exporter would
        // retry the whole batch, storing duplicates. 10 s matches the
        // read pool's READ_BUSY_TIMEOUT_MS.
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA busy_timeout=10000;",
        )
        .map_err(|e| {
            StorageError::InitializationError(format!("Failed to configure SQLite: {}", e))
        })?;

        schema::initialize_schema(&conn).map_err(StorageError::from)?;

        *self.conn.lock() = Some(conn);

        if !db_path.to_string_lossy().starts_with(":memory:") {
            self.read_pool
                .set(pool::ReadPool::new(db_path.clone(), READ_POOL_SIZE))
                .ok();
            // Planner-statistics maintenance on its own connection: a
            // database that never ran ANALYZE makes the query planner
            // guess, which is 10-100× slower on large databases (#191).
            // Runs regardless of retention configuration, unlike the purge
            // scheduler below. Disabled for short-lived CLI invocations
            // (see StorageConfig::stats_maintenance_enabled).
            if self.config.stats_maintenance_enabled {
                self.start_stats_maintenance(db_path.clone());
            }
        }

        if self.config.purge_scheduler_enabled() {
            self.start_purge_scheduler(db_path);
        }

        Ok(())
    }

    async fn write_log(&self, log: &LogRecord) -> Result<()> {
        self.check_maintenance_gate()?;
        let conn_guard = self.conn.lock();
        let conn = conn_guard
            .as_ref()
            .ok_or_else(|| StorageError::WriteError("Database not initialized".to_string()))?;

        writer::write_log(conn, log).map_err(StorageError::from)
    }

    async fn write_span(&self, span: &Span) -> Result<()> {
        self.check_maintenance_gate()?;
        let conn_guard = self.conn.lock();
        let conn = conn_guard
            .as_ref()
            .ok_or_else(|| StorageError::WriteError("Database not initialized".to_string()))?;

        writer::write_span(conn, span).map_err(StorageError::from)
    }

    async fn write_metric(&self, metric: &Metric) -> Result<()> {
        self.check_maintenance_gate()?;
        let conn_guard = self.conn.lock();
        let conn = conn_guard
            .as_ref()
            .ok_or_else(|| StorageError::WriteError("Database not initialized".to_string()))?;

        writer::write_metric(conn, metric).map_err(StorageError::from)
    }

    async fn write_log_batch(&self, logs: &[LogRecord]) -> Result<()> {
        if logs.is_empty() {
            return Ok(());
        }
        let logs = logs.to_vec();
        self.write_in_transaction(move |conn| {
            for log in &logs {
                writer::write_log(conn, log)?;
            }
            Ok(())
        })
        .await
    }

    async fn write_span_batch(&self, spans: &[Span]) -> Result<()> {
        if spans.is_empty() {
            return Ok(());
        }
        let spans = spans.to_vec();
        self.write_in_transaction(move |conn| {
            for span in &spans {
                writer::write_span(conn, span)?;
            }
            Ok(())
        })
        .await
    }

    async fn write_metric_batch(&self, metrics: &[Metric]) -> Result<()> {
        if metrics.is_empty() {
            return Ok(());
        }
        let metrics = metrics.to_vec();
        self.write_in_transaction(move |conn| {
            for metric in &metrics {
                writer::write_metric(conn, metric)?;
            }
            Ok(())
        })
        .await
    }

    async fn query_logs(&self, params: &QueryParams) -> Result<Vec<LogRecord>> {
        let params = params.clone();
        forward_read!(self, reader::query_logs, &params)
    }

    async fn query_spans(&self, params: &QueryParams) -> Result<Vec<Span>> {
        let params = params.clone();
        forward_read!(self, reader::query_spans, &params)
    }

    async fn query_spans_for_trace_list(
        &self,
        params: &QueryParams,
        trace_limit: usize,
    ) -> Result<Vec<Span>> {
        let params = params.clone();
        forward_read!(
            self,
            reader::query_spans_for_trace_list,
            &params,
            trace_limit
        )
    }

    async fn query_trace_summaries(
        &self,
        params: &QueryParams,
        trace_limit: usize,
    ) -> Result<Vec<otelite_core::api::TraceEntry>> {
        let params = params.clone();
        forward_read!(self, reader::query_trace_summaries, &params, trace_limit)
    }

    async fn query_metrics(&self, params: &QueryParams) -> Result<Vec<Metric>> {
        let params = params.clone();
        forward_read!(self, reader::query_metrics, &params)
    }

    async fn query_latest_metrics(&self, params: &QueryParams) -> Result<Vec<Metric>> {
        let params = params.clone();
        forward_read!(self, reader::query_latest_metrics, &params)
    }

    async fn query_distinct_metric_names(&self) -> Result<Vec<String>> {
        forward_read!(self, reader::query_distinct_metric_names)
    }

    async fn stats(&self) -> Result<StorageStats> {
        forward_read!(self, reader::get_stats)
    }

    async fn purge(&self, options: &PurgeOptions) -> Result<u64> {
        let _guard = self.purge_lock.try_lock().map_err(StorageError::from)?;

        // Non-blocking check: if a write is in flight the database is
        // initialised by definition. If it is not initialised at all,
        // the purge will fail with a clear "no such table" error from
        // SQLite.
        if let Some(conn_guard) = self.conn.try_lock() {
            if conn_guard.is_none() {
                return Err(StorageError::WriteError(
                    "Database not initialized".to_string(),
                ));
            }
        }

        let db_path = self.db_path();
        let cutoff_timestamp = if let Some(older_than) = options.older_than {
            older_than
        } else {
            let cutoff =
                chrono::Utc::now() - chrono::Duration::days(self.config.retention_days as i64);
            cutoff.timestamp_nanos_opt().unwrap_or(0)
        };
        let signal_types = options.signal_types.clone();
        let dry_run = options.dry_run;

        // Batched deletes and the checkpoint are synchronous SQLite
        // work: run them on a blocking thread (so a long purge cannot
        // stall the async runtime) on the dedicated purge connection
        // (so ingest writes keep flowing during the purge).
        let result = tokio::task::spawn_blocking(move || {
            let mut conn = Self::open_purge_connection(&db_path)?;
            let record =
                purge::purge_old_data(&mut conn, cutoff_timestamp, 10000, &signal_types, dry_run)?;
            if !dry_run {
                purge::checkpoint(&mut conn)?;
            }
            Ok::<_, StorageError>(record)
        })
        .await
        .map_err(|e| StorageError::WriteError(format!("Purge task failed to join: {e}")))?;

        let record = result?;
        let total_deleted = record.logs_deleted + record.spans_deleted + record.metrics_deleted;
        Ok(total_deleted as u64)
    }

    async fn purge_all(&self) -> Result<PurgeAllStats> {
        let _guard = self.purge_lock.try_lock().map_err(StorageError::from)?;

        // Non-blocking check (see purge()); a busy writer means the
        // database is initialised.
        if let Some(conn_guard) = self.conn.try_lock() {
            if conn_guard.is_none() {
                return Err(StorageError::WriteError(
                    "Database not initialized".to_string(),
                ));
            }
        }

        let db_path = self.db_path();

        let result =
            tokio::task::spawn_blocking(move || {
                let mut conn = Self::open_purge_connection(&db_path)?;

                let tx = conn.transaction().map_err(|e| {
                    StorageError::WriteError(format!("Failed to start transaction: {}", e))
                })?;

                let logs_deleted = tx.execute("DELETE FROM logs", []).map_err(|e| {
                    StorageError::WriteError(format!("Failed to delete logs: {}", e))
                })? as u64;
                let spans_deleted = tx.execute("DELETE FROM spans", []).map_err(|e| {
                    StorageError::WriteError(format!("Failed to delete spans: {}", e))
                })? as u64;
                let metrics_deleted = tx.execute("DELETE FROM metrics", []).map_err(|e| {
                    StorageError::WriteError(format!("Failed to delete metrics: {}", e))
                })? as u64;

                tx.commit().map_err(|e| {
                    StorageError::WriteError(format!("Failed to commit transaction: {}", e))
                })?;

                purge::checkpoint(&mut conn)?;

                Ok::<_, StorageError>(PurgeAllStats {
                    logs_deleted,
                    spans_deleted,
                    metrics_deleted,
                })
            })
            .await
            .map_err(|e| StorageError::WriteError(format!("Purge task failed to join: {e}")))?;

        result
    }

    async fn distinct_resource_keys(&self, signal: &str) -> Result<Vec<String>> {
        let signal = signal.to_string();
        forward_read!(self, reader::distinct_resource_keys, &signal)
    }

    async fn query_token_usage(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<(
        otelite_core::api::TokenUsageSummary,
        Vec<otelite_core::api::ModelUsage>,
        Vec<otelite_core::api::SystemUsage>,
    )> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_token_usage,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_cost_series(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        bucket_ns: i64,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::CostSeriesPoint>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_cost_series,
            start_time,
            end_time,
            bucket_ns,
            &filters
        )
    }

    async fn query_top_spans(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        limit: usize,
        sort_by: otelite_core::api::TopSpanSort,
        truncated_only: bool,
    ) -> Result<Vec<otelite_core::api::TopSpan>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_top_spans,
            start_time,
            end_time,
            &filters,
            limit,
            sort_by,
            truncated_only
        )
    }

    async fn query_top_sessions(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        limit: usize,
    ) -> Result<Vec<otelite_core::api::SessionCostRow>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_top_sessions,
            start_time,
            end_time,
            &filters,
            limit
        )
    }

    async fn query_context_composition(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::ContextCompositionSession>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_context_composition,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_codex_subagents(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::CodexSubagentResponse> {
        forward_read!(self, reader::query_codex_subagents, start_time, end_time)
    }

    async fn query_top_conversations(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        limit: usize,
    ) -> Result<Vec<otelite_core::api::ConversationCostRow>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_top_conversations,
            start_time,
            end_time,
            &filters,
            limit
        )
    }

    async fn query_finish_reasons(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::FinishReasonCount>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_finish_reasons,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_latency_stats(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::LatencyStats>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_latency_stats,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_latency_percentiles(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        bucket_secs: u64,
        metrics: &[&str],
        timezone: Option<&str>,
    ) -> Result<otelite_core::api::LatencyPercentilesResponse> {
        let filters = filters.clone();
        let metrics: Vec<String> = metrics.iter().map(|m| m.to_string()).collect();
        let timezone = timezone.map(str::to_string);
        self.read_query(move |conn| {
            let refs: Vec<&str> = metrics.iter().map(String::as_str).collect();
            let tz = timezone.as_deref();
            reader::query_latency_percentiles(
                conn,
                start_time,
                end_time,
                bucket_secs,
                &refs,
                &filters,
                tz,
            )
            .map_err(StorageError::from)
        })
        .await
    }

    async fn query_distribution(
        &self,
        metric: &str,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        buckets: usize,
        scale: &str,
    ) -> Result<otelite_core::api::DistributionResponse> {
        let filters = filters.clone();
        let metric = metric.to_string();
        let scale = scale.to_string();
        forward_read!(
            self,
            reader::query_distribution,
            &metric,
            start_time,
            end_time,
            buckets,
            &scale,
            &filters
        )
    }

    async fn query_session_context(
        &self,
        session_id: &str,
        start_time: Option<i64>,
        end_time: Option<i64>,
        limit: u64,
    ) -> Result<Option<otelite_core::api::SessionContextResponse>> {
        let session_id = session_id.to_string();
        forward_read!(
            self,
            reader::query_session_context,
            &session_id,
            start_time,
            end_time,
            limit
        )
    }

    async fn query_genai_capabilities(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<otelite_core::api::GenAiCapabilityResponse> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_genai_capabilities,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_error_rate(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::ErrorRateByModel>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_error_rate,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_model_performance(
        &self,
        query: &otelite_core::api::ModelPerformanceQuery,
    ) -> Result<otelite_core::api::ModelPerformanceResponse> {
        let query = query.clone();
        forward_read!(self, reader::query_model_performance, &query)
    }

    async fn query_tool_usage(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        limit: usize,
    ) -> Result<Vec<otelite_core::api::ToolUsage>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_tool_usage,
            start_time,
            end_time,
            &filters,
            limit
        )
    }

    async fn query_retry_stats(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<otelite_core::api::RetryStats> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_retry_stats,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_recent_retries(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        limit: usize,
    ) -> Result<Vec<otelite_core::api::RetryIncident>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_recent_retries,
            start_time,
            end_time,
            &filters,
            limit
        )
    }

    async fn query_retrieval_stats(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        top_queries_limit: usize,
    ) -> Result<otelite_core::api::RetrievalStats> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_retrieval_stats,
            start_time,
            end_time,
            &filters,
            top_queries_limit
        )
    }

    async fn query_truncation_rate(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::TruncationRateByModel>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_truncation_rate,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_cache_hit_rate(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::CacheHitRateByModel>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_cache_hit_rate,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_agent_roles(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::AgentRolesResponse> {
        forward_read!(self, reader::query_agent_roles, start_time, end_time)
    }

    async fn query_provider_mix(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::ProviderMixResponse> {
        forward_read!(self, reader::query_provider_mix, start_time, end_time)
    }

    async fn query_cache_economics(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        bucket_ns: i64,
    ) -> Result<otelite_core::api::CacheEconomicsResponse> {
        forward_read!(
            self,
            reader::query_cache_economics,
            start_time,
            end_time,
            bucket_ns
        )
    }

    async fn query_reasoning_share(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::ReasoningShareResponse> {
        forward_read!(self, reader::query_reasoning_share, start_time, end_time)
    }

    async fn query_agent_rollup(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        bucket_secs: u64,
    ) -> Result<Vec<otelite_core::api::AgentRollupStorage>> {
        forward_read!(
            self,
            reader::query_agent_rollup,
            start_time,
            end_time,
            bucket_secs
        )
    }

    async fn query_project_rollup(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<Vec<otelite_core::api::ProjectRollupStorage>> {
        forward_read!(self, reader::query_project_rollup, start_time, end_time)
    }

    async fn query_session_costs(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<Vec<otelite_core::api::SessionCostStorage>> {
        forward_read!(self, reader::query_session_costs, start_time, end_time)
    }

    async fn query_request_param_profile(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<otelite_core::api::RequestParamProfile> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_request_param_profile,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_conversation_depth(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<otelite_core::api::ConversationDepthStats> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_conversation_depth,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_latency_series(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        bucket_secs: u64,
        filters: &GenAiFilters,
        all_spans: bool,
        timezone: Option<&str>,
    ) -> Result<Vec<otelite_core::api::LatencySeriesPoint>> {
        let filters = filters.clone();
        let tz = timezone.map(str::to_string);
        forward_read!(
            self,
            reader::query_latency_series,
            start_time,
            end_time,
            bucket_secs,
            &filters,
            all_spans,
            tz.as_deref()
        )
    }

    async fn query_calls_series(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        bucket_secs: u64,
        all_spans: bool,
    ) -> Result<Vec<otelite_core::api::CallsSeriesPoint>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_calls_series,
            start_time,
            end_time,
            &filters,
            bucket_secs,
            all_spans
        )
    }

    async fn query_latency_by_context(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::LatencyByContextBin>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_latency_by_context,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_error_types(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::ErrorTypeBreakdown>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_error_types,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_model_drift(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::ModelDriftPair>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_model_drift,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_tool_approvals(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<otelite_core::api::ToolApprovalStats> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_tool_approvals,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_stop_reasons(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::StopReasonCount>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_stop_reasons,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_context_type_split(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::ContextTypeSplit>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_context_type_split,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_tool_errors(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
        limit: usize,
    ) -> Result<Vec<otelite_core::api::ToolErrorEntry>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_tool_errors,
            start_time,
            end_time,
            &filters,
            limit
        )
    }

    async fn query_hour_of_day(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        filters: &GenAiFilters,
    ) -> Result<Vec<otelite_core::api::HourOfDayBucket>> {
        let filters = filters.clone();
        forward_read!(
            self,
            reader::query_hour_of_day,
            start_time,
            end_time,
            &filters
        )
    }

    async fn query_effort_breakdown(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::EffortBreakdownResponse> {
        forward_read!(self, reader::query_effort_breakdown, start_time, end_time)
    }

    async fn query_efficiency_stats(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::EfficiencyStats> {
        forward_read!(self, reader::query_efficiency_stats, start_time, end_time)
    }

    async fn query_codex_ttft(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::CodexTtftResponse> {
        forward_read!(self, reader::query_codex_ttft, start_time, end_time)
    }

    async fn query_agent_project_rollup(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::AgentProjectRollupResponse> {
        forward_read!(
            self,
            reader::query_agent_project_rollup,
            start_time,
            end_time
        )
    }

    async fn query_mcp_health(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::McpHealthResponse> {
        forward_read!(self, reader::query_mcp_health, start_time, end_time)
    }

    async fn query_guardian_stats(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::GuardianStatsResponse> {
        forward_read!(self, reader::query_guardian_stats, start_time, end_time)
    }

    async fn query_multi_agent_stats(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::MultiAgentStatsResponse> {
        forward_read!(self, reader::query_multi_agent_stats, start_time, end_time)
    }

    async fn query_codex_turn_breakdown(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::CodexTurnBreakdownResponse> {
        forward_read!(
            self,
            reader::query_codex_turn_breakdown,
            start_time,
            end_time
        )
    }

    async fn query_codex_idle_ratio_series(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::CodexIdleRatioResponse> {
        forward_read!(
            self,
            reader::query_codex_idle_ratio_series,
            start_time,
            end_time
        )
    }

    async fn query_session_model_breakdown(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::SessionModelBreakdown> {
        forward_read!(
            self,
            reader::query_session_model_breakdown,
            start_time,
            end_time
        )
    }

    async fn query_speed_distribution(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::SpeedDistribution> {
        forward_read!(self, reader::query_speed_distribution, start_time, end_time)
    }

    async fn query_cross_tool_ttft(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::CrossToolTtftResponse> {
        forward_read!(self, reader::query_cross_tool_ttft, start_time, end_time)
    }

    async fn query_hook_overhead(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::HookOverheadResponse> {
        forward_read!(self, reader::query_hook_overhead, start_time, end_time)
    }

    async fn query_tool_failure_rates(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::ToolFailureRatesResponse> {
        forward_read!(self, reader::query_tool_failure_rates, start_time, end_time)
    }

    async fn query_daily_tool_mix(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::DailyToolMixResponse> {
        forward_read!(self, reader::query_daily_tool_mix, start_time, end_time)
    }

    async fn query_productivity_summary(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::ProductivityResponse> {
        forward_read!(
            self,
            reader::query_productivity_summary,
            start_time,
            end_time
        )
    }

    async fn query_cost_by_project_model_tool(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::CostByProjectResponse> {
        forward_read!(
            self,
            reader::query_cost_by_project_model_tool,
            start_time,
            end_time
        )
    }

    async fn query_session_depth_storage(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::SessionDepthStorageResponse> {
        forward_read!(
            self,
            reader::query_session_depth_storage,
            start_time,
            end_time
        )
    }

    async fn query_time_in_tool(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        max_gap_ns: i64,
    ) -> Result<otelite_core::api::TimeInToolResponse> {
        forward_read!(
            self,
            reader::query_time_in_tool,
            start_time,
            end_time,
            max_gap_ns
        )
    }

    async fn query_bob_hook_overhead(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::HookOverheadResponse> {
        forward_read!(self, reader::query_bob_hook_overhead, start_time, end_time)
    }

    async fn query_session_durations(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::SessionDurationStorageResponse> {
        forward_read!(self, reader::query_session_durations, start_time, end_time)
    }

    async fn query_loc_efficiency(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::LocEfficiencyStorageResponse> {
        forward_read!(self, reader::query_loc_efficiency, start_time, end_time)
    }

    async fn query_rare_tool_sessions(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::RareToolSessionStorageResponse> {
        forward_read!(self, reader::query_rare_tool_sessions, start_time, end_time)
    }

    async fn query_human_response_latency(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        max_gap_secs: u64,
    ) -> Result<otelite_core::api::HumanLatencyStorageResponse> {
        forward_read!(
            self,
            reader::query_human_response_latency,
            start_time,
            end_time,
            max_gap_secs
        )
    }

    async fn query_tool_switch_storage(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::ToolSwitchStorageResponse> {
        forward_read!(
            self,
            reader::query_tool_switch_storage,
            start_time,
            end_time
        )
    }

    async fn query_session_chain_storage(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::SessionChainStorageResponse> {
        forward_read!(
            self,
            reader::query_session_chain_storage,
            start_time,
            end_time
        )
    }

    async fn query_skill_activity(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::SkillActivityResponse> {
        forward_read!(self, reader::query_skill_activity, start_time, end_time)
    }

    async fn query_session_quality_map(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<std::collections::HashMap<String, otelite_core::api::SessionQuality>> {
        forward_read!(
            self,
            reader::query_session_quality_map,
            start_time,
            end_time
        )
    }

    async fn query_session_quality_summary(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::SessionQualitySummary> {
        forward_read!(
            self,
            reader::query_session_quality_summary,
            start_time,
            end_time
        )
    }

    async fn query_recent_errors(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
        tool: Option<String>,
        limit: Option<usize>,
    ) -> Result<otelite_core::api::RecentErrorsResponse> {
        forward_read!(
            self,
            reader::query_recent_errors,
            start_time,
            end_time,
            tool.as_deref(),
            limit
        )
    }

    async fn query_skill_outcomes(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::SkillOutcomesResponse> {
        forward_read!(self, reader::query_skill_outcomes, start_time, end_time)
    }

    async fn query_model_selection_heatmap(
        &self,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<otelite_core::api::ModelSelectionHeatmapResponse> {
        forward_read!(
            self,
            reader::query_model_selection_heatmap,
            start_time,
            end_time
        )
    }

    async fn close(&mut self) -> Result<()> {
        if let Some(handle) = self.purge_handle.lock().take() {
            handle.abort();
        }
        if let Some(handle) = self.stats_handle.lock().take() {
            handle.abort();
        }

        if let Some(pool) = self.read_pool.take() {
            pool.close_all();
        }

        let mut conn_guard = self.conn.lock();
        if let Some(conn) = conn_guard.take() {
            conn.close()
                .map_err(|(_, e)| StorageError::DatabaseError(e.to_string()))?;
        }
        Ok(())
    }
}
