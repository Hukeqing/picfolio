//! Database telemetry never prints SQL, bound values or database paths.
use rusqlite::{
    Connection, StatementStatus, Transaction, TransactionBehavior,
    trace::{TraceEvent, TraceEventCodes},
};
use std::{
    ops::Deref,
    panic::Location,
    time::{Duration, Instant},
};

const SLOW: Duration = Duration::from_millis(100);

#[derive(Debug)]
pub struct PoolTiming;

impl r2d2::HandleEvent for PoolTiming {
    fn handle_checkout(&self, event: r2d2::event::CheckoutEvent) {
        if event.duration() >= SLOW {
            log::warn!("db_pool_wait elapsed_ms={}", event.duration().as_millis());
        }
    }
    fn handle_timeout(&self, event: r2d2::event::TimeoutEvent) {
        log::warn!("db_pool_timeout timeout_ms={}", event.timeout().as_millis());
    }
}

pub(super) fn install(conn: &Connection) {
    conn.trace_v2(
        TraceEventCodes::SQLITE_TRACE_PROFILE,
        Some(|event| {
            if let TraceEvent::Profile(stmt, elapsed) = event
                && elapsed >= SLOW
            {
                let sql = stmt.sql();
                let (op, table) = classify(&sql);
                log::warn!(
                    "db_slow_sql op={op} table={table} elapsed_ms={} runs={} scan_steps={} sorts={} vm_steps={}",
                    elapsed.as_millis(),
                    stmt.get_status(StatementStatus::Run),
                    stmt.get_status(StatementStatus::FullscanStep),
                    stmt.get_status(StatementStatus::Sort),
                    stmt.get_status(StatementStatus::VmStep)
                );
            }
        }),
    );
}

// Allow-list only. Even unexpanded SQL may contain literal user data.
fn classify(sql: &str) -> (&'static str, &'static str) {
    let mut words = sql
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty());
    let first = words.next().unwrap_or_default();
    let op = [
        "SELECT", "UPDATE", "INSERT", "DELETE", "BEGIN", "COMMIT", "ROLLBACK", "WITH", "PRAGMA",
        "REPLACE",
    ]
    .into_iter()
    .find(|s| first.eq_ignore_ascii_case(s))
    .unwrap_or("other");
    let tables = [
        "items",
        "item_tags",
        "tags",
        "intakes",
        "jobs",
        "internal_events",
        "similarity_items",
        "item_similarity_pairs",
        "item_fingerprints",
        "channel_subscriptions",
        "message_channels",
        "channel_rooms",
        "users",
        "external_credentials",
    ];
    let table = words
        .find_map(|word| {
            tables
                .iter()
                .copied()
                .find(|t| word.eq_ignore_ascii_case(t))
        })
        .unwrap_or("other");
    (op, table)
}

struct WriteTimer {
    start: Instant,
    caller: &'static Location<'static>,
}

impl Drop for WriteTimer {
    fn drop(&mut self) {
        let elapsed = self.start.elapsed();
        if elapsed >= SLOW {
            log::warn!(
                "db_write_hold site={}:{} elapsed_ms={}",
                self.caller.file(),
                self.caller.line(),
                elapsed.as_millis()
            );
        }
    }
}

// Drop the transaction (including implicit rollback) before stopping the clock.
pub struct WriteTx<'a> {
    tx: Transaction<'a>,
    _timer: WriteTimer,
}

impl<'a> Deref for WriteTx<'a> {
    type Target = Transaction<'a>;
    fn deref(&self) -> &Self::Target {
        &self.tx
    }
}

impl<'a> WriteTx<'a> {
    #[track_caller]
    pub fn acquired(tx: Transaction<'a>) -> Self {
        Self {
            tx,
            _timer: WriteTimer {
                start: Instant::now(),
                caller: Location::caller(),
            },
        }
    }
    pub fn commit(self) -> rusqlite::Result<()> {
        self.tx.commit()
    }
}

#[track_caller]
pub fn immediate(conn: &mut Connection) -> rusqlite::Result<WriteTx<'_>> {
    let start = Instant::now();
    let result = conn.transaction_with_behavior(TransactionBehavior::Immediate);
    let elapsed = start.elapsed();
    if elapsed >= SLOW {
        let site = Location::caller();
        log::warn!(
            "db_write_wait site={}:{} acquired={} elapsed_ms={}",
            site.file(),
            site.line(),
            result.is_ok(),
            elapsed.as_millis()
        );
    }
    Ok(WriteTx::acquired(result?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_are_bounded_even_for_literal_sql() {
        assert_eq!(
            classify("update items SET name='private'"),
            ("UPDATE", "items")
        );
        assert_eq!(
            classify("SELECT 'secret' FROM private_table"),
            ("SELECT", "other")
        );
        assert_eq!(classify("BEGIN IMMEDIATE"), ("BEGIN", "other"));
    }
}
