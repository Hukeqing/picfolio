use crate::common::response::KError;
use crate::db::DbPool;
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use rusqlite::{Error, Params, Row, types::ValueRef};
use std::time::Instant;

pub fn common_select<T>(
    db: DbPool,
    prepare_sql: &str,
    params: impl Params,
    func: impl FnOnce(&Row<'_>) -> Result<T, Error>,
) -> Result<T, KError> {
    let t0 = Instant::now();
    let conn = db
        .get()
        .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
    let get_cost = t0.elapsed();
    if get_cost.as_millis() >= 200 {
        log::info!("db.get() cost: {:?} (common_select)", get_cost);
    }
    let mut statement = conn
        .prepare(prepare_sql)
        .map_err(|e| format!("Error prepare sql: {}", e))?;
    let t1 = Instant::now();
    let result = statement
        .query_row(params, func)
        .map_err(|e| format!("Error querying: {}", e).into());
    let query_cost = t1.elapsed();
    if query_cost.as_millis() >= 200 {
        log::info!("db.query_row cost: {:?} (common_select)", query_cost);
    }
    result
}

pub fn parse_datetime(row: &Row, idx: usize) -> Result<DateTime<Utc>, rusqlite::Error> {
    match row.get_ref(idx)? {
        ValueRef::Integer(ts) => Ok(Utc.timestamp_opt(ts, 0).single().unwrap_or_else(Utc::now)),
        ValueRef::Real(ts) => {
            let sec = ts as i64;
            Ok(Utc.timestamp_opt(sec, 0).single().unwrap_or_else(Utc::now))
        }
        ValueRef::Text(text_bytes) => {
            let text = std::str::from_utf8(text_bytes).unwrap_or_default();
            match NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S") {
                Ok(naive) => Ok(Utc.from_utc_datetime(&naive)),
                Err(_) => Ok(Utc::now()),
            }
        }
        _ => Ok(Utc::now()),
    }
}

pub fn common_insert(db: DbPool, prepare_sql: &str, params: impl Params) -> Result<(), KError> {
    let t0 = Instant::now();
    let conn = db
        .get()
        .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
    let get_cost = t0.elapsed();
    if get_cost.as_millis() >= 200 {
        log::info!("db.get() cost: {:?} (common_insert)", get_cost);
    }
    let mut statement = conn
        .prepare(prepare_sql)
        .map_err(|e| format!("Error prepare sql: {}", e))?;
    let t1 = Instant::now();
    let result = statement
        .execute(params)
        .map_err(|e| format!("Error execute: {}", e).into())
        .map(|_| ());
    let exec_cost = t1.elapsed();
    if exec_cost.as_millis() >= 200 {
        log::info!("db.execute cost: {:?} (common_insert)", exec_cost);
    }
    result
}

pub fn common_select_all<T>(
    db: DbPool,
    prepare_sql: &str,
    params: impl Params,
    mut func: impl FnMut(&Row<'_>) -> Result<T, Error>,
) -> Result<Vec<T>, KError> {
    let t0 = Instant::now();
    let conn = db
        .get()
        .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
    let get_cost = t0.elapsed();
    if get_cost.as_millis() >= 200 {
        log::info!("db.get() cost: {:?} (common_select_all)", get_cost);
    }
    let mut statement = conn
        .prepare(prepare_sql)
        .map_err(|e| format!("Error prepare sql: {}", e))?;
    let t1 = Instant::now();
    let mut rows = statement
        .query(params)
        .map_err(|e| format!("Error querying: {}", e))?;
    let query_cost = t1.elapsed();
    if query_cost.as_millis() >= 200 {
        log::info!("db.query cost: {:?} (common_select_all)", query_cost);
    }

    let mut results = Vec::new();
    let t2 = Instant::now();
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Error iterating rows: {}", e))?
    {
        let item = func(row).map_err(|e| format!("Error mapping row: {}", e))?;
        results.push(item);
    }
    let iter_cost = t2.elapsed();
    if iter_cost.as_millis() >= 200 {
        log::info!("db.iter_rows cost: {:?} (common_select_all)", iter_cost);
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;
    use rusqlite::params;

    #[test]
    fn common_helpers_insert_select_and_map_ordered_rows() {
        let database = TestDatabase::new();
        common_insert(
            database.pool.clone(),
            "INSERT INTO config (key, value) VALUES (?1, ?2)",
            params!["helper-a", "one"],
        )
        .unwrap();
        common_insert(
            database.pool.clone(),
            "INSERT INTO config (key, value) VALUES (?1, ?2)",
            params!["helper-b", "two"],
        )
        .unwrap();

        let value: String = common_select(
            database.pool.clone(),
            "SELECT value FROM config WHERE key = ?1",
            params!["helper-a"],
            |row| row.get(0),
        )
        .unwrap();
        assert_eq!(value, "one");

        let values: Vec<String> = common_select_all(
            database.pool.clone(),
            "SELECT value FROM config WHERE key LIKE 'helper-%' ORDER BY key",
            [],
            |row| row.get(0),
        )
        .unwrap();
        assert_eq!(values, vec!["one", "two"]);
    }

    #[test]
    fn common_helpers_convert_sql_failures_to_internal_errors() {
        let database = TestDatabase::new();
        assert!(matches!(
            common_select::<i64>(
                database.pool.clone(),
                "SELECT missing_column FROM config",
                [],
                |row| row.get(0),
            ),
            Err(KError::InternalServerError(_))
        ));
        assert!(matches!(
            common_insert(
                database.pool.clone(),
                "INSERT INTO missing_table (value) VALUES (?1)",
                params![1],
            ),
            Err(KError::InternalServerError(_))
        ));
        assert!(matches!(
            common_select_all::<i64>(database.pool.clone(), "SELECT key FROM config", [], |row| {
                row.get(0)
            },),
            Err(KError::InternalServerError(_))
        ));
    }

    #[test]
    fn datetime_parser_accepts_integer_real_and_sqlite_text_values() {
        let database = TestDatabase::new();
        let conn = database.pool.get().unwrap();
        conn.execute("CREATE TABLE timestamp_fixtures (value)", [])
            .unwrap();
        conn.execute(
            "INSERT INTO timestamp_fixtures (value) VALUES (?1), (?2), (?3)",
            params![1_700_000_000i64, 1_700_000_001.75f64, "2023-11-14 22:13:22"],
        )
        .unwrap();
        drop(conn);

        let values = common_select_all(
            database.pool.clone(),
            "SELECT value FROM timestamp_fixtures ORDER BY rowid",
            [],
            |row| parse_datetime(row, 0),
        )
        .unwrap();
        assert_eq!(values[0].timestamp(), 1_700_000_000);
        assert_eq!(values[1].timestamp(), 1_700_000_001);
        assert_eq!(values[2].timestamp(), 1_700_000_002);
    }

    #[test]
    fn datetime_parser_falls_back_to_now_for_invalid_and_null_values() {
        let database = TestDatabase::new();
        let conn = database.pool.get().unwrap();
        conn.execute("CREATE TABLE invalid_timestamps (value)", [])
            .unwrap();
        conn.execute(
            "INSERT INTO invalid_timestamps (value) VALUES ('invalid'), (NULL)",
            [],
        )
        .unwrap();
        drop(conn);
        let before = Utc::now().timestamp();

        let values = common_select_all(
            database.pool.clone(),
            "SELECT value FROM invalid_timestamps ORDER BY rowid",
            [],
            |row| parse_datetime(row, 0),
        )
        .unwrap();
        let after = Utc::now().timestamp();
        assert!(
            values
                .iter()
                .all(|value| value.timestamp() >= before && value.timestamp() <= after)
        );
    }
}
