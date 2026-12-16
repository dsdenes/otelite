//! Background purge and planner-statistics schedulers.

use super::{purge, stats, SqliteBackend};
use chrono::Timelike;
use otelite_core::storage::{Result, StorageError};
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

impl SqliteBackend {
    pub(super) fn start_purge_scheduler(&self, db_path: PathBuf) {
        let config = self.config.clone();
        let purge_lock = self.purge_lock.clone();

        let handle = tokio::spawn(async move {
            // Dedicated connection: purge never competes with the main conn mutex.
            let mut conn = match Connection::open(&db_path) {
                Ok(c) => c,
                Err(e) => {
                    tracing::error!("Purge scheduler: failed to open DB connection: {}", e);
                    return;
                },
            };
            if let Err(e) = conn.execute_batch(
                "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA busy_timeout=10000;",
            ) {
                tracing::warn!("Purge scheduler: failed to set WAL mode: {}", e);
            }

            loop {
                let now = chrono::Local::now();
                let next_purge = if now.hour() < 2 {
                    now.date_naive().and_hms_opt(2, 0, 0).unwrap()
                } else {
                    (now.date_naive() + chrono::Duration::days(1))
                        .and_hms_opt(2, 0, 0)
                        .unwrap()
                };
                let next_purge =
                    chrono::TimeZone::from_local_datetime(&chrono::Local, &next_purge).unwrap();
                let duration = (next_purge - now)
                    .to_std()
                    .unwrap_or(std::time::Duration::from_secs(86400));

                tokio::time::sleep(duration).await;

                let _guard = match purge_lock.try_lock() {
                    Ok(g) => g,
                    Err(e) => {
                        // A manual purge is in progress — skip this tick,
                        // the next one runs tomorrow.
                        tracing::debug!("Automatic purge skipped: {e}");
                        continue;
                    },
                };

                let cutoff =
                    chrono::Utc::now() - chrono::Duration::days(config.retention_days as i64);
                let cutoff_timestamp = cutoff.timestamp_nanos_opt().unwrap_or(0);

                // The batched deletes run on the blocking pool with the
                // dedicated connection moved in and back out (the
                // stats-maintenance pattern): a multi-gigabyte purge must
                // never do rusqlite work on an async worker, and a failure
                // must be logged, not swallowed (#256).
                let (result, c) = match tokio::task::spawn_blocking(move || {
                    let mut c = conn;
                    let result = run_scheduled_purge(&mut c, cutoff_timestamp);
                    if result.is_ok() {
                        // VACUUM requires exclusive access and cannot run
                        // while the main connection is open. Run a passive
                        // checkpoint instead to keep the WAL from growing
                        // unboundedly after bulk deletes.
                        if let Err(e) = purge::checkpoint(&mut c) {
                            tracing::warn!("Purge scheduler: WAL checkpoint failed: {}", e);
                        }
                    }
                    (result, c)
                })
                .await
                {
                    Ok(rc) => rc,
                    Err(e) => {
                        // The connection moved into the task and is gone with
                        // it — the scheduler cannot continue.
                        tracing::error!("Purge scheduler: purge task failed to join: {e}");
                        return;
                    },
                };

                match result {
                    Ok(record) => {
                        tracing::info!(
                            "Automatic purge completed: {} logs, {} spans, {} metrics deleted",
                            record.logs_deleted,
                            record.spans_deleted,
                            record.metrics_deleted
                        );
                    },
                    Err(e) => {
                        tracing::error!("Automatic purge failed: {e}");
                    },
                }
                conn = c;
            }
        });

        *self.purge_handle.lock() = Some(handle);
    }

    /// Background planner-statistics maintenance (issue #191): a dedicated
    /// connection (ANALYZE must not hold the main-connection mutex) that
    /// refreshes `sqlite_stat1` when it is stale — checked every 60 s, and
    /// performed only when [`stats::should_refresh_now`] holds: the
    /// database must be small (ANALYZE takes <1 s) and quiet (no
    /// ingest/purge in the last minute), OR large and inside the nightly
    /// 02:00–04:30 window after the 02:00 purge — no silence required for
    /// large databases (#264): since #256 the maintenance gate makes writes
    /// fail fast and retry while ANALYZE holds the write lock, so
    /// overlapping an active ingest inside the window is a brief
    /// retryable deferral, and demanding a 60-s silence was what kept
    /// always-active databases from ever refreshing.
    ///
    /// All SQLite work runs on the blocking pool (`spawn_blocking`), like
    /// [`Self::write_in_transaction`]: a rusqlite busy-handler wait must
    /// never block an async runtime worker — on a single-threaded runtime
    /// that starvation breaks concurrent write tests.
    pub(super) fn start_stats_maintenance(&self, db_path: PathBuf) {
        let maintenance_active = self.maintenance_active.clone();
        let handle = tokio::spawn(async move {
            let mut conn = match tokio::task::spawn_blocking(move || {
                let c = match Connection::open(&db_path) {
                    Ok(c) => c,
                    Err(e) => {
                        panic!("stats maintenance: failed to open DB connection: {e}");
                    },
                };
                if let Err(e) =
                    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=10000;")
                {
                    panic!("stats maintenance: failed to configure connection: {e}");
                }
                c
            })
            .await
            {
                Ok(c) => c,
                Err(_) => return,
            };

            // Edge-triggered "refresh deferred" flag (#264): log once per
            // stale period, not once per 60-s tick.
            let mut deferred_logged = false;

            loop {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;

                // The (idle) connection moves into the blocking task for the
                // check + optional refresh and back out — its lifetime spans
                // the whole loop. A fresh clone of the maintenance flag moves
                // in too; it is set for the duration of the ANALYZE so the
                // write path fails fast instead of contending for the lock
                // the refresh holds (#256).
                let maintenance = maintenance_active.clone();
                let (c, stale, refreshed) = match tokio::task::spawn_blocking(move || {
                    let mut c = conn;
                    let mut stale = false;
                    let mut refreshed = false;
                    match stats::should_refresh_now(&mut c) {
                        Ok(true) => {
                            stale = true;
                            maintenance.store(true, Ordering::SeqCst);
                            let refresh =
                                stats::maybe_refresh_planner_stats(&mut c, stats::STATS_MAX_AGE);
                            maintenance.store(false, Ordering::SeqCst);
                            match refresh {
                                Ok(true) => {
                                    refreshed = true;
                                    tracing::info!(
                                        "Planner statistics refreshed (ANALYZE, maintenance window)"
                                    );
                                },
                                Ok(false) => {},
                                Err(e) => {
                                    tracing::warn!("Stats maintenance: ANALYZE failed: {e}");
                                },
                            }
                        },
                        // Report staleness so the loop can log a deferred
                        // refresh (edge-triggered, #264) — the silent gate
                        // was half the bug: nothing observable happened
                        // while stats went stale indefinitely.
                        Ok(false) => {
                            stale = stats::stats_are_stale(&mut c, stats::STATS_MAX_AGE)
                                .unwrap_or(false);
                        },
                        Err(e) => {
                            tracing::warn!("Stats maintenance: refresh check failed: {e}");
                        },
                    }
                    (c, stale, refreshed)
                })
                .await
                {
                    Ok(t) => t,
                    Err(_) => return,
                };
                conn = c;
                if refreshed {
                    deferred_logged = false;
                } else if stale && !deferred_logged {
                    tracing::info!(
                        "Planner statistics are stale (older than 7 days) but the \
                         refresh is deferred: large databases refresh in the \
                         02:00-04:30 nightly window, small databases at the next \
                         quiet moment"
                    );
                    deferred_logged = true;
                } else if !stale {
                    deferred_logged = false;
                }
            }
        });

        *self.stats_handle.lock() = Some(handle);
    }
}

/// One automatic-purge pass: batched deletes of all three signals older
/// than `cutoff_timestamp`. Split from the scheduler loop so the pass is
/// testable without sleeping until 02:00 — and so the loop's only job is
/// scheduling plus logging the outcome (#256: purge failures used to be
/// swallowed by an `if let Ok` with no else).
pub(super) fn run_scheduled_purge(
    conn: &mut Connection,
    cutoff_timestamp: i64,
) -> Result<purge::PurgeRecord> {
    purge::purge_old_data(
        conn,
        cutoff_timestamp,
        10_000,
        &[
            crate::SignalType::Logs,
            crate::SignalType::Traces,
            crate::SignalType::Metrics,
        ],
        false,
    )
    .map_err(StorageError::from)
}
