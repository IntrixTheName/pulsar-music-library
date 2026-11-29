//! Running auto-playlist SQL safely.
//!
//! Safety is enforced by SQLite, not by inspecting the text:
//! - the query runs on a **read-only connection**;
//! - it must be **exactly one statement**, and SQLite must report it as
//!   read-only;
//! - an **authorizer** allows only `SELECT`, functions, recursive CTEs and
//!   reads of the public views (`track_info`, `tag_values`,
//!   `tag_definitions`); raw tables, `PRAGMA`, `ATTACH` and everything else
//!   are refused while the statement is prepared;
//! - the result must be **exactly one column named `track_id`**;
//! - a **time limit** interrupts long-running queries.
//!
//! Rows are returned as written: duplicates and `ORDER BY` are respected.
//!
//! Modules (v0.4, `library.query`) use the same sandbox through [`run_table`],
//! which returns any columns instead of one `track_id` column.

use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::ValueRef;
use rusqlite::{Batch, Connection, OpenFlags};

use crate::library::db::PUBLIC_VIEWS;

/// Longest a query may run.
pub const TIME_LIMIT: Duration = Duration::from_secs(10);
/// Most rows a query may return.
const MAX_ROWS: usize = 1_000_000;

fn authorize(ctx: AuthContext<'_>) -> Authorization {
    let public = |name: &str| PUBLIC_VIEWS.iter().any(|v| v.eq_ignore_ascii_case(name));
    match ctx.action {
        AuthAction::Select | AuthAction::Recursive => Authorization::Allow,
        AuthAction::Function { function_name } => {
            if function_name.eq_ignore_ascii_case("load_extension") {
                Authorization::Deny
            } else {
                Authorization::Allow
            }
        }
        // Reading a view reads its tables on the view's behalf (`accessor`).
        // An empty column name reads no data (SQLite reports it for a table
        // that is only counted, e.g. after flattening a view).
        AuthAction::Read { table_name, column_name } => {
            if public(table_name) || ctx.accessor.is_some_and(public) || column_name.is_empty() {
                Authorization::Allow
            } else {
                Authorization::Deny
            }
        }
        _ => Authorization::Deny,
    }
}

/// Open the library database read-only with the playlist safety hooks.
pub fn open_readonly(db_path: &Path) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("could not open the library database: {e}"))?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(|e| e.to_string())?;
    Ok(conn)
}

/// Run one auto-playlist query and return its track ids in order.
pub fn run(conn: &Connection, sql: &str, time_limit: Duration) -> Result<Vec<i64>, String> {
    sandboxed(conn, time_limit, || run_inner(conn, sql, time_limit))
}

/// Run `f` with the authorizer and time limit in place.
fn sandboxed<T>(conn: &Connection, time_limit: Duration, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    conn.authorizer(Some(authorize));
    let deadline = Instant::now() + time_limit;
    conn.progress_handler(10_000, Some(move || Instant::now() > deadline));
    let result = f();
    conn.progress_handler(0, None::<fn() -> bool>);
    conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    result
}

/// A query result for modules: column names and rows of JSON values
/// (integers, reals, text or null; blobs come back as null).
#[derive(Debug, Clone, serde::Serialize)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<serde_json::Value>>,
}

/// Run one read-only query over the public views (same rules as
/// auto-playlist SQL, any columns), with `?` parameters bound in order.
pub fn run_table(
    conn: &Connection,
    sql: &str,
    params: &[serde_json::Value],
    time_limit: Duration,
) -> Result<Table, String> {
    sandboxed(conn, time_limit, || table_inner(conn, sql, params, time_limit))
}

fn single_statement<'c>(conn: &'c Connection, sql: &str, time_limit: Duration) -> Result<rusqlite::Statement<'c>, String> {
    let mut batch = Batch::new(conn, sql);
    let stmt = match batch.next() {
        Ok(Some(stmt)) => stmt,
        Ok(None) => return Err("the query is empty".into()),
        Err(e) => return Err(friendly(e, time_limit)),
    };
    match batch.next() {
        Ok(None) => {}
        Ok(Some(_)) => return Err("write exactly one SQL statement".into()),
        Err(e) => return Err(format!("write exactly one SQL statement ({})", friendly(e, time_limit))),
    }
    if !stmt.readonly() {
        return Err("only SELECT queries are allowed".into());
    }
    Ok(stmt)
}

fn table_inner(conn: &Connection, sql: &str, params: &[serde_json::Value], time_limit: Duration) -> Result<Table, String> {
    use rusqlite::types::Value as SqlValue;
    use serde_json::Value as Json;
    let mut stmt = single_statement(conn, sql, time_limit)?;
    let columns: Vec<String> = stmt.column_names().into_iter().map(String::from).collect();
    let expected = stmt.parameter_count();
    if params.len() != expected {
        return Err(format!("the query has {expected} parameter(s) but {} value(s) were given", params.len()));
    }
    let bound: Vec<SqlValue> = params
        .iter()
        .map(|p| match p {
            Json::Null => Ok(SqlValue::Null),
            Json::Bool(b) => Ok(SqlValue::Integer(*b as i64)),
            Json::Number(n) => Ok(n.as_i64().map(SqlValue::Integer).unwrap_or_else(|| SqlValue::Real(n.as_f64().unwrap_or(0.0)))),
            Json::String(s) => Ok(SqlValue::Text(s.clone())),
            _ => Err("parameters must be numbers, text, booleans or null".to_string()),
        })
        .collect::<Result<_, _>>()?;
    let mut rows = stmt
        .query(rusqlite::params_from_iter(bound.iter()))
        .map_err(|e| friendly(e, time_limit))?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(|e| friendly(e, time_limit))? {
        let mut values = Vec::with_capacity(columns.len());
        for i in 0..columns.len() {
            values.push(match row.get_ref(i).map_err(|e| e.to_string())? {
                ValueRef::Null | ValueRef::Blob(_) => Json::Null,
                ValueRef::Integer(n) => Json::from(n),
                ValueRef::Real(f) => serde_json::Number::from_f64(f).map(Json::Number).unwrap_or(Json::Null),
                ValueRef::Text(t) => Json::String(String::from_utf8_lossy(t).into_owned()),
            });
        }
        out.push(values);
        if out.len() > MAX_ROWS {
            return Err(format!("the query returned more than {MAX_ROWS} rows"));
        }
    }
    Ok(Table { columns, rows: out })
}

fn friendly(e: rusqlite::Error, time_limit: Duration) -> String {
    let text = e.to_string();
    if text.contains("not authorized") || text.contains("prohibited") {
        "not allowed: queries may only read the views track_info, tag_values and tag_definitions".into()
    } else if text.contains("interrupted") {
        format!("the query took longer than {} seconds and was stopped", time_limit.as_secs())
    } else if text.contains("readonly") || text.contains("read-only") {
        "the query tried to change the database; only SELECT queries are allowed".into()
    } else {
        text
    }
}

fn run_inner(conn: &Connection, sql: &str, time_limit: Duration) -> Result<Vec<i64>, String> {
    let mut stmt = single_statement(conn, sql, time_limit)?;
    let columns = stmt.column_names();
    if columns.len() != 1 || !columns[0].eq_ignore_ascii_case("track_id") {
        return Err(format!(
            "the query must return exactly one column named track_id (it returns: {})",
            columns.join(", ")
        ));
    }

    let mut rows = stmt.query([]).map_err(|e| friendly(e, time_limit))?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next().map_err(|e| friendly(e, time_limit))? {
        match row.get_ref(0).map_err(|e| e.to_string())? {
            ValueRef::Integer(id) => ids.push(id),
            ValueRef::Null => {}
            other => {
                return Err(format!(
                    "track_id must be an integer, got a {} value",
                    other.data_type()
                ))
            }
        }
        if ids.len() > MAX_ROWS {
            return Err(format!("the query returned more than {MAX_ROWS} rows"));
        }
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::db::Db;
    use crate::playlists::auto::{generate_sql, AutoPlaylist, MatchMode, Rule, RuleOp, SortSpec};

    struct TestDb(std::path::PathBuf);

    impl TestDb {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("pulsar-sql-{name}-{}.db", std::process::id()));
            let _ = std::fs::remove_file(&path);
            let db = Db::new(path.clone());
            db.initialize().unwrap();
            let conn = db.open().unwrap();
            conn.execute_batch(
                "INSERT INTO tracks (id, path, format, bitrate, duration_ms, date_added) VALUES
                    (1, '/m/a.mp3', 'mp3', 320, 200000, 0),
                    (2, '/m/b.flac', 'flac', 900, 400000, 0),
                    (3, '/m/c.mp3', 'mp3', 128, 100000, 0);
                 INSERT INTO track_tags (track_id, tag, idx, val) VALUES
                    (1, 'TPE1', 0, 'Alpha'), (1, 'TPE1', 1, 'Beta'), (1, 'TCON', 0, 'Rock'),  (1, 'TDRC', 0, '1999'),
                    (2, 'TPE1', 0, 'Beta'),  (2, 'TCON', 0, 'Jazz'), (2, 'TDRC', 0, '2004-05-01'),
                    (3, 'TPE1', 0, 'Gamma'), (3, 'TCON', 0, 'Hard Rock');",
            )
            .unwrap();
            Self(path)
        }

        fn run(&self, sql: &str) -> Result<Vec<i64>, String> {
            run(&open_readonly(&self.0).unwrap(), sql, TIME_LIMIT)
        }

        fn rules(&self, match_mode: MatchMode, rules: Vec<Rule>, sort: SortSpec) -> Vec<i64> {
            let def = AutoPlaylist { match_mode, rules, sort, ..Default::default() };
            let sql = generate_sql(&def, None).unwrap();
            self.run(&sql).unwrap_or_else(|e| panic!("{e}\n{sql}"))
        }
    }

    impl Drop for TestDb {
        fn drop(&mut self) {
            for suffix in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
            }
        }
    }

    fn rule(field: &str, op: RuleOp, value: &str) -> Rule {
        Rule { field: field.into(), op, value: value.into() }
    }

    #[test]
    fn tables_return_any_columns_with_parameters() {
        let db = TestDb::new("table");
        let conn = open_readonly(&db.0).unwrap();
        let t = run_table(
            &conn,
            "SELECT track_id, value, bitrate / 1.5 AS b FROM tag_values JOIN track_info USING (track_id)
             WHERE tag_name = ? AND track_id > ? ORDER BY track_id",
            &[serde_json::json!("Genre"), serde_json::json!(1)],
            TIME_LIMIT,
        )
        .unwrap();
        assert_eq!(t.columns, vec!["track_id", "value", "b"]);
        assert_eq!(t.rows, vec![
            vec![serde_json::json!(2), serde_json::json!("Jazz"), serde_json::json!(600.0)],
            vec![serde_json::json!(3), serde_json::json!("Hard Rock"), serde_json::json!(128.0 / 1.5)],
        ]);
        assert!(run_table(&conn, "SELECT * FROM tracks", &[], TIME_LIMIT).is_err());
        assert!(run_table(&conn, "DELETE FROM track_tags", &[], TIME_LIMIT).is_err());
        assert!(run_table(&conn, "SELECT ?", &[], TIME_LIMIT).unwrap_err().contains("parameter"));
    }

    #[test]
    fn views_are_readable_and_results_keep_order_and_duplicates() {
        let db = TestDb::new("views");
        assert_eq!(
            db.run("SELECT track_id FROM tag_values WHERE tag_name = 'Artist' ORDER BY value, track_id").unwrap(),
            vec![1, 1, 2, 3]
        );
        assert_eq!(db.run("SELECT track_id FROM track_info ORDER BY track_id DESC;").unwrap(), vec![3, 2, 1]);
        assert_eq!(
            db.run("WITH x AS (SELECT track_id FROM track_info) SELECT track_id FROM x WHERE track_id < 3").unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn unsafe_queries_are_refused() {
        let db = TestDb::new("unsafe");
        for sql in [
            "SELECT id AS track_id FROM tracks",
            "SELECT track_id FROM track_tags",
            "DELETE FROM tracks",
            "SELECT track_id FROM track_info; DELETE FROM tracks",
            "SELECT track_id FROM track_info; SELECT track_id FROM track_info",
            "PRAGMA table_info(tracks)",
            "ATTACH DATABASE 'x.db' AS x",
            "SELECT track_id, path FROM track_info",
            "SELECT path FROM track_info",
            "SELECT path AS track_id FROM track_info",
            "SELECT name AS track_id FROM sqlite_master",
            "",
        ] {
            assert!(db.run(sql).is_err(), "should refuse: {sql}");
        }
        // Still intact.
        assert_eq!(db.run("SELECT track_id FROM track_info").unwrap().len(), 3);
    }

    #[test]
    fn long_queries_are_stopped() {
        let db = TestDb::new("slow");
        let conn = open_readonly(&db.0).unwrap();
        let err = run(
            &conn,
            "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n) SELECT x AS track_id FROM n WHERE x < 0",
            Duration::from_millis(200),
        )
        .unwrap_err();
        assert!(err.contains("longer than"), "{err}");
    }

    #[test]
    fn simple_rules() {
        let db = TestDb::new("rules");
        let none = SortSpec::default();
        let mut ids = db.rules(MatchMode::All, vec![rule("Genre", RuleOp::Contains, "rock")], none.clone());
        ids.sort();
        assert_eq!(ids, vec![1, 3]);
        // Multi-value: "is not Beta" excludes both tracks that have Beta.
        assert_eq!(db.rules(MatchMode::All, vec![rule("Artist", RuleOp::IsNot, "beta")], none.clone()), vec![3]);
        // Numeric comparison of a date-like Year.
        let mut ids = db.rules(MatchMode::All, vec![rule("Year", RuleOp::GreaterThan, "2000")], none.clone());
        ids.sort();
        assert_eq!(ids, vec![2]);
        assert_eq!(db.rules(MatchMode::All, vec![rule("Year", RuleOp::IsEmpty, "")], none.clone()), vec![3]);
        let mut any = db.rules(
            MatchMode::Any,
            vec![rule("<Format>", RuleOp::Is, "FLAC"), rule("<Time>", RuleOp::LessThan, "2:00")],
            none.clone(),
        );
        any.sort();
        assert_eq!(any, vec![2, 3]);
        assert_eq!(
            db.rules(MatchMode::All, vec![rule("<File Name>", RuleOp::StartsWith, "c.")], none),
            vec![3]
        );
        // Sorting by a tag, descending; no duplicates despite two artists.
        let sorted = db.rules(
            MatchMode::All,
            vec![],
            SortSpec { field: "Artist".into(), dir: crate::config::SortDir::Desc },
        );
        assert_eq!(sorted, vec![3, 2, 1]);
        let by_year = db.rules(MatchMode::All, vec![], SortSpec { field: "Year".into(), dir: Default::default() });
        assert_eq!(by_year, vec![1, 2, 3], "numeric order, empty last");
    }
}
