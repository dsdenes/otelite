//! SQLite backend implementation

use crate::StorageConfig;
use otelite_core::storage::{Result, StorageError};
use parking_lot::Mutex;
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub mod pool;
pub mod purge;
pub mod queries;
pub mod reader;
pub mod scheduler;
pub mod schema;
pub mod stats;
pub mod writer;

/// Number of dedicated read connections in the pool. Sized so a full
/// dashboard refresh (up to ~10 parallel fetches) runs a few queries in
/// parallel without oversubscribing the host; each connection carries a
/// 256 MB page cache.
const READ_POOL_SIZE: usize = 4;

/// SQLite storage backend
pub struct SqliteBackend {
    config: StorageConfig,
    conn: Arc<Mutex<Option<Connection>>>,
    /// Dedicated read connections (file-backed databases only; in-memory
    /// databases share the primary connection).
    read_pool: std::sync::OnceLock<Arc<pool::ReadPool>>,
    purge_lock: Arc<purge::PurgeLock>,
    purge_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    stats_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    /// Set while the stats-maintenance task holds the write lock running
    /// `ANALYZE` (#256). The write path fails fast against it instead of
    /// waiting out the 10 s busy timeout and then 500ing the export —
    /// the exporter retries and the batch commits once ANALYZE releases
    /// the lock. All-or-nothing transactions make that retry safe (#254).
    maintenance_active: Arc<AtomicBool>,
}

impl SqliteBackend {
    /// Create a new SQLite backend with the given configuration
    pub fn new(config: StorageConfig) -> Self {
        Self {
            config,
            conn: Arc::new(Mutex::new(None)),
            read_pool: std::sync::OnceLock::new(),
            purge_lock: Arc::new(purge::PurgeLock::new()),
            purge_handle: Arc::new(Mutex::new(None)),
            stats_handle: Arc::new(Mutex::new(None)),
            maintenance_active: Arc::new(AtomicBool::new(false)),
        }
    }

    fn db_path(&self) -> PathBuf {
        if self
            .config
            .data_dir
            .to_string_lossy()
            .starts_with(":memory:")
        {
            self.config.data_dir.clone()
        } else {
            self.config.data_dir.join("otelite.db")
        }
    }

    /// Run a read-only query on a blocking thread.
    ///
    /// Uses a pooled read connection when available (file-backed DB),
    /// otherwise the primary connection. Either way the synchronous SQLite
    /// work happens off the async runtime, and on a pooled connection the
    /// query no longer serialises behind the writer.
    async fn read_query<F, T>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let pool = self.read_pool.get().cloned();
        let shared = Arc::clone(&self.conn);

        tokio::task::spawn_blocking(move || match pool {
            Some(pool) => {
                let guard = pool::ReadPool::checkout(&pool)?;
                f(&guard)
            },
            None => {
                let guard = shared.lock();
                let conn = guard.as_ref().ok_or_else(|| {
                    StorageError::QueryError("Database not initialized".to_string())
                })?;
                f(conn)
            },
        })
        .await
        .map_err(|e| StorageError::QueryError(format!("Read query worker failed: {e}")))?
    }
}

impl SqliteBackend {
    /// Open a dedicated connection for purge operations.
    ///
    /// A purge must never reuse the writer connection: a long purge
    /// would hold the single writer lock (stalling every ingest write
    /// behind the parking_lot mutex) while doing batched deletes. A
    /// dedicated connection with the standard busy timeout lets the
    /// purge coexist with live ingest and reads under WAL.
    fn open_purge_connection(db_path: &std::path::Path) -> Result<Connection> {
        let conn = Connection::open(db_path).map_err(|e| {
            StorageError::WriteError(format!("Failed to open purge connection: {e}"))
        })?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA busy_timeout=10000;",
        )
        .map_err(|e| {
            StorageError::WriteError(format!("Failed to configure purge connection: {e}"))
        })?;
        Ok(conn)
    }

    /// Fail fast while the stats-maintenance ANALYZE holds the write lock
    /// (#256). ANALYZE can hold it up to ~96 s on a large database, far
    /// past the 10 s busy timeout: without this gate a write landing in
    /// that window would wait 10 s and then error after contending for the
    /// lock. A clean, immediate rejection is safer — the all-or-nothing
    /// transaction means nothing committed, so the exporter's retry of the
    /// whole batch cannot duplicate rows, and it re-lands once ANALYZE
    /// releases the lock. (Blocking the export until ANALYZE finished
    /// instead is not viable: the gRPC request timeout is 30 s, shorter
    /// than ANALYZE's worst case, and logs/metrics are append-only with no
    /// retry dedup.)
    fn check_maintenance_gate(&self) -> Result<()> {
        if self.maintenance_active.load(Ordering::SeqCst) {
            Err(StorageError::WriteError(
                "write deferred: planner statistics refresh (ANALYZE) is holding the write lock; retry the export"
                    .to_string(),
            ))
        } else {
            Ok(())
        }
    }

    /// Run `op` on the writer connection inside a single transaction, on
    /// a blocking thread so a slow batch cannot stall the async runtime.
    /// All-or-nothing: any error rolls the whole transaction back.
    async fn write_in_transaction(
        &self,
        op: impl FnOnce(&Connection) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        // Fail fast while the stats-maintenance ANALYZE holds the write
        // lock (#256) — see check_maintenance_gate.
        self.check_maintenance_gate()?;

        let conn_opt = std::sync::Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut conn_guard = conn_opt.lock();
            let conn = conn_guard
                .as_mut()
                .ok_or_else(|| StorageError::WriteError("Database not initialized".to_string()))?;

            let tx = conn.transaction().map_err(|e| {
                StorageError::WriteError(format!("Failed to start write transaction: {}", e))
            })?;
            let result = op(&tx);
            match result {
                Ok(()) => tx.commit().map_err(|e| {
                    StorageError::WriteError(format!("Failed to commit write transaction: {}", e))
                }),
                Err(e) => {
                    let _ = tx.rollback();
                    Err(e)
                },
            }
        })
        .await
        .map_err(|e| StorageError::WriteError(format!("Write task failed to join: {}", e)))?
    }
}

#[cfg(test)]
mod tests {
    use super::scheduler::run_scheduled_purge;
    use super::*;
    use otelite_core::storage::{QueryParams, StorageBackend};
    use otelite_core::telemetry::{LogRecord, Span};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_sqlite_backend_creation() {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::default().with_data_dir(temp_dir.path().to_path_buf());

        let backend = SqliteBackend::new(config);
        assert!(backend.conn.lock().is_none());
    }

    #[tokio::test]
    async fn test_sqlite_backend_initialization() {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::default().with_data_dir(temp_dir.path().to_path_buf());

        let mut backend = SqliteBackend::new(config);
        let result = backend.initialize().await;
        assert!(result.is_ok());
        assert!(backend.conn.lock().is_some());
    }

    #[tokio::test]
    async fn test_stats_returns_counts() {
        use otelite_core::telemetry::log::SeverityLevel;
        use std::collections::HashMap;

        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::default().with_data_dir(temp_dir.path().to_path_buf());

        let mut backend = SqliteBackend::new(config);
        backend.initialize().await.unwrap();

        let log = LogRecord {
            timestamp: 1000,
            observed_timestamp: Some(1000),
            severity: SeverityLevel::Info,
            severity_text: Some("INFO".to_string()),
            body: "test log".to_string(),
            trace_id: None,
            span_id: None,
            attributes: HashMap::new(),
            resource: None,
        };
        backend.write_log(&log).await.unwrap();

        let stats = backend.stats().await.unwrap();

        assert_eq!(stats.log_count, 1);
        assert_eq!(stats.span_count, 0);
        assert_eq!(stats.metric_count, 0);
        assert!(stats.storage_size_bytes > 0);
    }

    /// Regression test: a write must wait out a concurrent write lock
    /// (held by the purge path's own connection) instead of failing
    /// instantly with SQLITE_BUSY. Before the fix, the writer connection
    /// had no busy_timeout, so any overlap with a purge made the batch
    /// fail and the exporter retry it — storing duplicates.
    #[tokio::test]
    async fn test_write_waits_for_concurrent_write_lock() {
        use otelite_core::telemetry::log::SeverityLevel;
        use std::collections::HashMap;

        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::default().with_data_dir(temp_dir.path().to_path_buf());
        let mut backend = SqliteBackend::new(config);
        backend.initialize().await.unwrap();

        let db_path = temp_dir.path().join("otelite.db");
        let lock_held = Arc::new(AtomicBool::new(false));

        // A second writer (as the purge path opens) grabs the WAL write
        // lock, holds it for 500 ms, then releases it. Not awaited until
        // after the write, so the lock is held while the write runs.
        let holder = {
            let lock_held = Arc::clone(&lock_held);
            let db_path = db_path.clone();
            tokio::task::spawn_blocking(move || {
                let conn = Connection::open(&db_path).unwrap();
                // BEGIN IMMEDIATE takes the WAL write lock at start; the
                // dummy write makes it stick. Commit after 500 ms.
                conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
                // execute_batch, not execute: with rusqlite 0.41 an
                // execute() string with two statements fails — the INSERT
                // prepares against a schema where lock_probe does not
                // exist yet (observed as "no such table: lock_probe").
                conn.execute_batch(
                    "CREATE TABLE IF NOT EXISTS lock_probe (x INTEGER); INSERT INTO lock_probe VALUES (1);",
                )
                .unwrap();
                lock_held.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(500));
                conn.execute_batch("COMMIT;").unwrap();
            })
        };

        // Wait until the write lock is actually held.
        while !lock_held.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        let log = LogRecord {
            timestamp: 2000,
            observed_timestamp: Some(2000),
            severity: SeverityLevel::Info,
            severity_text: Some("INFO".to_string()),
            body: "written while a purge lock is held".to_string(),
            trace_id: None,
            span_id: None,
            attributes: HashMap::new(),
            resource: None,
        };

        let started = Instant::now();
        let result = backend.write_log(&log).await;
        let waited = started.elapsed();

        result.expect("write must wait out the concurrent lock, not fail with SQLITE_BUSY");
        assert!(
            waited >= Duration::from_millis(300),
            "write should have blocked on the lock (waited {waited:?})"
        );

        holder.await.unwrap();

        let count: i64 = {
            let conn = Connection::open(&db_path).unwrap();
            conn.query_row("SELECT COUNT(*) FROM logs", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count, 1, "the log must be stored exactly once");
    }

    fn test_span(id: u32) -> Span {
        use otelite_core::telemetry::trace::{SpanKind, SpanStatus, StatusCode};
        Span {
            trace_id: format!("trace{id:032x}"),
            span_id: format!("{id:016x}"),
            parent_span_id: None,
            name: format!("batch-span-{id}"),
            kind: SpanKind::Internal,
            start_time: 1_000_000 + id as i64,
            end_time: 2_000_000 + id as i64,
            attributes: std::collections::HashMap::new(),
            events: Vec::new(),
            status: SpanStatus {
                code: StatusCode::Ok,
                message: None,
            },
            resource: None,
        }
    }

    #[tokio::test]
    async fn test_write_span_batch_stores_all() {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::default().with_data_dir(temp_dir.path().to_path_buf());
        let mut backend = SqliteBackend::new(config);
        backend.initialize().await.unwrap();

        let batch: Vec<Span> = (0..5).map(test_span).collect();
        backend.write_span_batch(&batch).await.unwrap();

        let stats = backend.stats().await.unwrap();
        assert_eq!(stats.span_count, 5);

        // Empty batch is a no-op, not an error.
        backend.write_span_batch(&[]).await.unwrap();
    }

    /// Regression test: a failure partway through a batch must roll back
    /// the whole batch. Before the fix, each span committed individually,
    /// so a mid-batch error left a partial write behind and the
    /// exporter's retry duplicated it.
    #[tokio::test]
    async fn test_write_span_batch_is_atomic() {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::default().with_data_dir(temp_dir.path().to_path_buf());
        let mut backend = SqliteBackend::new(config);
        backend.initialize().await.unwrap();

        // Force the third insert in the batch to fail, via a trigger on
        // the writer connection.
        {
            let conn_guard = backend.conn.lock();
            let conn = conn_guard
                .as_ref()
                .expect("initialised backend has a connection");
            conn.execute(
                "CREATE TRIGGER fail_third_insert BEFORE INSERT ON spans
                 WHEN (SELECT COUNT(*) FROM spans) = 2
                 BEGIN SELECT RAISE(ABORT, 'forced mid-batch failure'); END",
                [],
            )
            .unwrap();
        }

        let batch: Vec<Span> = (0..3).map(test_span).collect();
        let err = backend
            .write_span_batch(&batch)
            .await
            .expect_err("the forced third insert must fail the batch");
        assert!(
            err.to_string().contains("forced mid-batch failure"),
            "unexpected error: {err}"
        );

        // All-or-nothing: the two inserts before the failure are gone.
        let count: i64 = {
            let conn_guard = backend.conn.lock();
            let conn = conn_guard
                .as_ref()
                .expect("initialised backend has a connection");
            conn.query_row("SELECT COUNT(*) FROM spans", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(
            count, 0,
            "a failed batch must leave no partial write behind"
        );
    }

    fn test_log(ts: i64) -> LogRecord {
        use otelite_core::telemetry::log::SeverityLevel;
        LogRecord {
            timestamp: ts,
            observed_timestamp: Some(ts),
            severity: SeverityLevel::Info,
            severity_text: Some("INFO".to_string()),
            body: "purge test log".to_string(),
            trace_id: None,
            span_id: None,
            attributes: std::collections::HashMap::new(),
            resource: None,
        }
    }

    /// Regression test: a purge must run on its own connection. While
    /// the writer connection is held by an in-flight write, a dry-run
    /// purge must still complete immediately — before the fix, purge()
    /// locked the writer connection for its whole duration, stalling
    /// every ingest write (and, for a real purge, every read too)
    /// until it finished.
    #[tokio::test]
    async fn test_purge_does_not_hold_writer_lock() {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::default().with_data_dir(temp_dir.path().to_path_buf());
        let mut backend = SqliteBackend::new(config);
        backend.initialize().await.unwrap();
        backend.write_log(&test_log(1000)).await.unwrap();

        // Hold the writer connection for 300 ms, as a long write would.
        let conn_opt = std::sync::Arc::clone(&backend.conn);
        let holder = tokio::task::spawn_blocking(move || {
            let _guard = conn_opt.lock();
            std::thread::sleep(std::time::Duration::from_millis(300));
        });

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let options = otelite_core::storage::PurgeOptions {
            older_than: Some(2000),
            signal_types: vec![crate::SignalType::Logs],
            dry_run: true,
        };
        let started = std::time::Instant::now();
        let purged = backend
            .purge(&options)
            .await
            .expect("dry-run purge must not need the writer connection");
        let took = started.elapsed();

        assert_eq!(purged, 1, "dry run must report the matching row");
        assert!(
            took < std::time::Duration::from_millis(150),
            "purge waited {took:?} on the writer lock; it must use its own connection"
        );

        holder.await.unwrap();
    }

    /// Regression test: a real purge must succeed while the read pool
    /// holds open connections. Before the fix the purge finished with
    /// VACUUM, which needs exclusive file access and failed with
    /// SQLITE_BUSY whenever a pooled read connection was still open —
    /// i.e. in every real deployment after the first dashboard query.
    #[tokio::test]
    async fn test_purge_succeeds_with_active_read_pool() {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::default().with_data_dir(temp_dir.path().to_path_buf());
        let mut backend = SqliteBackend::new(config);
        backend.initialize().await.unwrap();

        backend.write_log(&test_log(1000)).await.unwrap();
        backend.write_log(&test_log(5_000)).await.unwrap();

        // Keep a pooled read connection open (a dashboard query would).
        let params = QueryParams {
            start_time: None,
            end_time: None,
            limit: None,
            trace_id: None,
            span_id: None,
            min_severity: None,
            search_text: None,
            predicates: Vec::new(),
        };
        let _ = backend.query_logs(&params).await.expect("read must work");

        let options = otelite_core::storage::PurgeOptions {
            older_than: Some(2000),
            signal_types: vec![crate::SignalType::Logs],
            dry_run: false,
        };
        let purged = backend
            .purge(&options)
            .await
            .expect("purge must succeed while the read pool holds connections");
        assert_eq!(purged, 1);

        let stats = backend.stats().await.unwrap();
        assert_eq!(stats.log_count, 1, "only the new log may remain");
    }

    // ── #256 hardening ──────────────────────────────────────────────────

    /// The scheduled purge pass must surface failures instead of
    /// swallowing them (the old `if let Ok` had no else arm, so a broken
    /// 02:00 purge left no trace in the log).
    #[test]
    fn test_run_scheduled_purge_success_and_failure() {
        // Success: a schema-initialised in-memory DB with one old row.
        let mut conn = Connection::open_in_memory().unwrap();
        crate::sqlite::schema::initialize_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO logs (timestamp, severity_number, body) VALUES (?, ?, ?)",
            rusqlite::params![1, 3, "old log"],
        )
        .unwrap();

        let cutoff = (chrono::Utc::now() - chrono::Duration::hours(1))
            .timestamp_nanos_opt()
            .unwrap();
        let record = run_scheduled_purge(&mut conn, cutoff).expect("purge pass must succeed");
        assert_eq!(record.logs_deleted, 1);
        assert_eq!(record.spans_deleted, 0);
        assert_eq!(record.metrics_deleted, 0);

        // Failure: a connection without the schema must come back as an
        // Err the scheduler can log — not a silent no-op.
        let mut bare = Connection::open_in_memory().unwrap();
        let err = run_scheduled_purge(&mut bare, cutoff)
            .expect_err("purge over a schema-less DB must fail");
        assert!(
            err.to_string().contains("no such table"),
            "failure must carry the SQLite error, got: {err}"
        );
    }

    /// While the stats-maintenance flag is set (ANALYZE holding the write
    /// lock), writes must fail fast with a retry-oriented error instead of
    /// sitting out the 10 s busy timeout; once cleared, the same write
    /// succeeds (#256).
    #[tokio::test]
    async fn test_write_deferred_during_maintenance() {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::default().with_data_dir(temp_dir.path().to_path_buf());
        let mut backend = SqliteBackend::new(config);
        backend.initialize().await.unwrap();

        let flag = backend.maintenance_active.clone();
        flag.store(true, std::sync::atomic::Ordering::SeqCst);

        let start = std::time::Instant::now();
        let err = backend
            .write_log(&test_log(1_000))
            .await
            .expect_err("write must be deferred while ANALYZE is in flight");
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(1),
            "deferral must fail fast, not wait out the busy timeout (took {elapsed:?})"
        );
        assert!(
            err.to_string().contains("ANALYZE"),
            "error must tell the exporter this is retryable maintenance, got: {err}"
        );

        flag.store(false, std::sync::atomic::Ordering::SeqCst);
        backend
            .write_log(&test_log(2_000))
            .await
            .expect("write must succeed once maintenance is done");
    }
}
