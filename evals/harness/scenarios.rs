//! Reference oracle harness driving recorded HTTP scenarios through the compiled guest component.

#![expect(clippy::print_stdout, reason = "prints oracle lines read by the eval runner")]

#[path = "../oracle/guest.rs"]
#[expect(dead_code, reason = "the fixture harness alone boots under `fixtures`")]
mod guest;
#[path = "../oracle/support.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::ready;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Result as AnyResult, anyhow};
use bytes::Bytes;
use http::{Request, Response};
use jiff::Timestamp;
use omnia::SourceSpec;
use omnia_test::host::{Backends, FixedIdentity, MatchedHttp, Sink, send};
use omnia_wasi_sql::{
    Connection as SqlConnection, Error as SqlError, Field, FutureResult, Limits, ResultSet, Row,
    SqlClient, Statement as SqlStatement, Value as SqlValue,
};
use rusqlite::functions::FunctionFlags;
use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{Connection, params_from_iter};
use serde_json::{Map, Value};

use self::support::{
    BASE_URL, boot, config_entries, flat, guest, http_method, json_response, last_logged,
    oracle_json, print_outcome, quoted, shortened, value_text,
};

const BRIEF_CHARS: usize = 80;

// Translates `$N` parameters, `expr::type` casts, and `ILIKE` for in-memory SQLite,
// recording failed statements; `None` models an unavailable store for degraded probes.
#[derive(Clone)]
struct Sqlite {
    conn: Option<Arc<Mutex<Connection>>>,
    errors: Arc<Mutex<Vec<String>>>,
}

struct Column {
    name: String,
    declared: Option<String>,
}

impl fmt::Debug for Sqlite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.conn.is_some() { "Sqlite" } else { "Sqlite(unavailable)" })
    }
}

impl Sqlite {
    fn open_seeded(schema: &str, tables: &Map<String, Value>) -> Self {
        let conn = Connection::open_in_memory().expect("an in-memory database");
        conn.create_scalar_function("now", 0, FunctionFlags::SQLITE_UTF8, |_| {
            Ok(Timestamp::now().to_string())
        })
        .expect("now()");
        if !schema.trim().is_empty() {
            conn.execute_batch(schema).expect("the schema applies");
        }
        for (table, rows) in tables {
            for row in rows.as_array().into_iter().flatten() {
                let Some(fields) = row.as_object() else { continue };
                let columns: Vec<&str> = fields.keys().map(String::as_str).collect();
                let slots: Vec<String> = (1..=columns.len()).map(|at| format!("?{at}")).collect();
                let sql = format!(
                    "INSERT INTO {table} ({}) VALUES ({})",
                    columns.join(", "),
                    slots.join(", ")
                );
                conn.execute(&sql, params_from_iter(fields.values().map(json_sql)))
                    .unwrap_or_else(|error| panic!("the seed of `{table}` inserts: {error}"));
            }
        }
        Self {
            conn: Some(Arc::new(Mutex::new(conn))),
            errors: Arc::default(),
        }
    }

    fn unavailable() -> Self {
        Self {
            conn: None,
            errors: Arc::default(),
        }
    }

    fn connection(&self) -> AnyResult<MutexGuard<'_, Connection>> {
        self.conn.as_ref().map(|conn| conn.lock().expect("connection")).ok_or_else(|| {
            SqlError::Unavailable("the table store is unavailable".to_owned()).into()
        })
    }

    fn failed(&self, sql: &str, error: &rusqlite::Error) -> anyhow::Error {
        let text = format!("{error} in `{sql}`");
        self.errors.lock().expect("errors").push(text.clone());
        SqlError::Other(format!("sql: {text}")).into()
    }

    fn last_error(&self) -> Option<String> {
        self.errors.lock().expect("errors").last().cloned()
    }

    // Runs a scenario SQL step directly without Postgres-to-SQLite translation.
    fn change(&self, sql: &str) -> AnyResult<usize> {
        let conn = self.connection()?;
        conn.execute(sql, []).map_err(|error| anyhow!("{error} in `{sql}`"))
    }

    fn select_rows(
        &self, query: &str, params: &[SqlValue], limits: Limits,
    ) -> AnyResult<ResultSet> {
        let sql = translate(query);
        let conn = self.connection()?;
        let failed = |error| self.failed(&sql, &error);
        let mut statement = conn.prepare(&sql).map_err(failed)?;
        let columns: Vec<Column> = statement
            .columns()
            .map(|column| Column {
                name: column.name().to_owned(),
                declared: column.decl_type().map(str::to_owned),
            })
            .collect();
        let mut rows =
            statement.query(params_from_iter(params.iter().map(to_sql))).map_err(failed)?;
        let mut selected = Vec::new();
        let mut remaining = limits.max_bytes;
        while let Some(row) = rows.next().map_err(failed)? {
            let mut fields = Vec::with_capacity(columns.len());
            for (index, column) in columns.iter().enumerate() {
                fields.push(Field {
                    name: column.name.clone(),
                    value: typed(row.get_ref(index).map_err(failed)?, column.declared.as_deref()),
                });
            }
            let row = Row { fields };
            remaining = remaining.checked_sub(row.byte_size()).ok_or_else(|| {
                SqlError::Invalid(format!("query result exceeds {} bytes", limits.max_bytes))
            })?;
            selected.push(row);
        }
        Ok(ResultSet {
            columns: columns.into_iter().map(|column| column.name).collect(),
            rows: selected,
        })
    }

    fn exec_rows(&self, query: &str, params: &[SqlValue]) -> AnyResult<u64> {
        let sql = translate(query);
        let conn = self.connection()?;
        conn.execute(&sql, params_from_iter(params.iter().map(to_sql)))
            .map(|changed| u64::try_from(changed).unwrap_or(u64::MAX))
            .map_err(|error| self.failed(&sql, &error))
    }

    fn exec_batch(&self, statements: &[SqlStatement]) -> AnyResult<Vec<u64>> {
        let conn = self.connection()?;
        conn.execute_batch("BEGIN").map_err(|error| self.failed("BEGIN", &error))?;
        let mut counts = Vec::with_capacity(statements.len());
        for statement in statements {
            let sql = translate(&statement.sql);
            match conn.execute(&sql, params_from_iter(statement.params.iter().map(to_sql))) {
                Ok(changed) => counts.push(u64::try_from(changed).unwrap_or(u64::MAX)),
                Err(error) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    drop(conn);
                    return Err(self.failed(&sql, &error));
                }
            }
        }
        if let Err(error) = conn.execute_batch("COMMIT") {
            let _ = conn.execute_batch("ROLLBACK");
            drop(conn);
            return Err(self.failed("COMMIT", &error));
        }
        Ok(counts)
    }
}

impl SqlClient for Sqlite {
    fn open(&self, _name: String) -> FutureResult<Arc<dyn SqlConnection>> {
        let conn: Arc<dyn SqlConnection> = Arc::new(self.clone());
        Box::pin(ready(Ok(conn)))
    }
}

impl SqlConnection for Sqlite {
    fn query(&self, sql: String, params: Vec<SqlValue>, limits: Limits) -> FutureResult<ResultSet> {
        Box::pin(ready(self.select_rows(&sql, &params, limits)))
    }

    fn execute(&self, sql: String, params: Vec<SqlValue>) -> FutureResult<u64> {
        Box::pin(ready(self.exec_rows(&sql, &params)))
    }

    fn batch(&self, statements: Vec<SqlStatement>) -> FutureResult<Vec<u64>> {
        Box::pin(ready(self.exec_batch(&statements)))
    }
}

fn translate(sql: &str) -> String {
    let sql = numbered_params(sql);
    let sql = casts(&sql);
    rewrite_word(&sql, "ILIKE", "LIKE")
}

// Rewrites `$N` outside string literals as `?N` so SQLite binds by parameter number.
fn numbered_params(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut quoted = false;
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\'' {
            quoted = !quoted;
        } else if !quoted && ch == '$' && chars.peek().is_some_and(char::is_ascii_digit) {
            out.push('?');
            continue;
        }
        out.push(ch);
    }
    out
}

// Rewrites `operand::type` outside string literals as `CAST(operand AS type)`.
fn casts(sql: &str) -> String {
    let mut text = sql.to_owned();
    while let Some(at) = unquoted(&text, "::") {
        let type_end = type_end(&text, at + 2);
        let type_name = text[at + 2..type_end].trim().to_owned();
        let start = operand_start(&text, at);
        if type_name.is_empty() || start == at {
            break;
        }
        let operand = text[start..at].to_owned();
        text.replace_range(start..type_end, &format!("CAST({operand} AS {type_name})"));
    }
    text
}

fn unquoted(sql: &str, needle: &str) -> Option<usize> {
    let mut quoted = false;
    for (at, ch) in sql.char_indices() {
        if ch == '\'' {
            quoted = !quoted;
        } else if !quoted && sql[at..].starts_with(needle) {
            return Some(at);
        }
    }
    None
}

const fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn type_end(sql: &str, from: usize) -> usize {
    let bytes = sql.as_bytes();
    let mut at = from;
    while at < bytes.len() && bytes[at] == b' ' {
        at += 1;
    }
    while at < bytes.len() && is_name(bytes[at]) {
        at += 1;
    }
    if at < bytes.len() && bytes[at] == b'(' {
        while at < bytes.len() && bytes[at] != b')' {
            at += 1;
        }
        at = (at + 1).min(bytes.len());
    }
    at
}

fn operand_start(sql: &str, end: usize) -> usize {
    let bytes = sql.as_bytes();
    let mut at = end;
    if at > 0 && bytes[at - 1] == b')' {
        let mut depth = 0usize;
        while at > 0 {
            at -= 1;
            match bytes[at] {
                b')' => depth += 1,
                b'(' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
        while at > 0 && is_name(bytes[at - 1]) {
            at -= 1;
        }
        return at;
    }
    if at > 0 && bytes[at - 1] == b'\'' {
        at -= 1;
        while at > 0 {
            at -= 1;
            if bytes[at] == b'\'' {
                break;
            }
        }
        return at;
    }
    while at > 0 && (is_name(bytes[at - 1]) || matches!(bytes[at - 1], b'.' | b'?' | b'$')) {
        at -= 1;
    }
    at
}

// Replaces whole-word matches of `from` (case-insensitively, outside string literals) with `to`.
fn rewrite_word(sql: &str, from: &str, to: &str) -> String {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut quoted = false;
    let mut at = 0;
    while at < sql.len() {
        let byte = bytes[at];
        if byte == b'\'' {
            quoted = !quoted;
        }
        let bounded = at + from.len() <= sql.len()
            && sql[at..at + from.len()].eq_ignore_ascii_case(from)
            && (at == 0 || !is_name(bytes[at - 1]))
            && bytes.get(at + from.len()).is_none_or(|next| !is_name(*next));
        if !quoted && bounded {
            out.push_str(to);
            at += from.len();
            continue;
        }
        out.push(byte as char);
        at += 1;
    }
    out
}

fn to_sql(value: &SqlValue) -> Sql {
    match value {
        SqlValue::Boolean(Some(flag)) => Sql::Integer(i64::from(*flag)),
        SqlValue::Int32(Some(int)) => Sql::Integer(i64::from(*int)),
        SqlValue::Int64(Some(int)) => Sql::Integer(*int),
        SqlValue::Uint32(Some(uint)) => Sql::Integer(i64::from(*uint)),
        SqlValue::Uint64(Some(uint)) => Sql::Integer(i64::try_from(*uint).unwrap_or(i64::MAX)),
        SqlValue::Float(Some(float)) => Sql::Real(f64::from(*float)),
        SqlValue::Double(Some(float)) => Sql::Real(*float),
        SqlValue::Str(Some(text))
        | SqlValue::Date(Some(text))
        | SqlValue::Time(Some(text))
        | SqlValue::Timestamp(Some(text)) => Sql::Text(text.clone()),
        SqlValue::Binary(Some(blob)) => Sql::Blob(blob.clone()),
        _ => Sql::Null,
    }
}

fn json_sql(value: &Value) -> Sql {
    match value {
        Value::Null => Sql::Null,
        Value::Bool(flag) => Sql::Integer(i64::from(*flag)),
        Value::Number(number) => number
            .as_i64()
            .map_or_else(|| Sql::Real(number.as_f64().unwrap_or_default()), Sql::Integer),
        Value::String(text) => Sql::Text(text.clone()),
        other => Sql::Text(other.to_string()),
    }
}

// Coerces SQLite's dynamic cell values to the column's declared SQL type when present.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "SQLite dynamic column values coerce between i64 and f64 when schema demands"
)]
fn typed(value: ValueRef<'_>, declared: Option<&str>) -> SqlValue {
    let declared = declared.map_or_default(str::to_ascii_uppercase);
    if declared.contains("BOOL") {
        return SqlValue::Boolean(match value {
            ValueRef::Integer(int) => Some(int != 0),
            ValueRef::Real(float) => Some(float != 0.0),
            ValueRef::Text(raw) => Some(matches!(
                decode_utf8(raw).to_ascii_lowercase().as_str(),
                "1" | "t" | "true" | "y" | "yes"
            )),
            _ => None,
        });
    }
    if declared.contains("INT") {
        return SqlValue::Int64(match value {
            ValueRef::Integer(int) => Some(int),
            ValueRef::Real(float) => Some(float as i64),
            ValueRef::Text(raw) => decode_utf8(raw).parse().ok(),
            _ => None,
        });
    }
    if ["DOUBLE", "REAL", "FLOAT", "NUMERIC", "DECIMAL"].iter().any(|kind| declared.contains(kind))
    {
        return SqlValue::Double(match value {
            ValueRef::Integer(int) => Some(int as f64),
            ValueRef::Real(float) => Some(float),
            ValueRef::Text(raw) => decode_utf8(raw).parse().ok(),
            _ => None,
        });
    }
    if declared.contains("TIMESTAMP") {
        return SqlValue::Timestamp(stored_text(value));
    }
    if declared.contains("DATE") {
        return SqlValue::Date(stored_text(value));
    }
    if declared.contains("TIME") {
        return SqlValue::Time(stored_text(value));
    }
    if !declared.is_empty() {
        return SqlValue::Str(stored_text(value));
    }
    match value {
        ValueRef::Null => SqlValue::Str(None),
        ValueRef::Integer(int) => SqlValue::Int64(Some(int)),
        ValueRef::Real(float) => SqlValue::Double(Some(float)),
        ValueRef::Text(raw) => SqlValue::Str(Some(decode_utf8(raw))),
        ValueRef::Blob(blob) => SqlValue::Binary(Some(blob.to_vec())),
    }
}

fn stored_text(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Null => None,
        ValueRef::Integer(int) => Some(int.to_string()),
        ValueRef::Real(float) => Some(float.to_string()),
        ValueRef::Text(raw) => Some(decode_utf8(raw)),
        ValueRef::Blob(blob) => Some(decode_utf8(blob)),
    }
}

fn decode_utf8(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

struct Upstream {
    http: MatchedHttp,
    seeded: BTreeSet<SeededKey>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct SeededKey {
    method: String,
    url: String,
}

impl Upstream {
    fn requests_len(&self) -> usize {
        self.http.requests().len()
    }

    fn unseeded_since(&self, offset: usize) -> Option<String> {
        self.http
            .requests()
            .get(offset..)
            .into_iter()
            .flatten()
            .find(|request| {
                !self.seeded.contains(&SeededKey {
                    method: request.method.as_str().to_owned(),
                    url: request.uri.to_string(),
                })
            })
            .map(|request| {
                format!(
                    "fetched {} {}, which the scenario does not seed",
                    request.method, request.uri
                )
            })
    }
}

struct Settings {
    config: Vec<(String, String)>,
    header: String,
    token: String,
    guarded: String,
    schema: String,
    tables: Map<String, Value>,
    http: Map<String, Value>,
}

impl Settings {
    fn read(oracle: &Value) -> Self {
        Self {
            config: config_entries(oracle),
            header: oracle["auth"]["header"].as_str().unwrap_or("authorization").to_owned(),
            token: oracle["auth"]["token"].as_str().unwrap_or("").to_owned(),
            guarded: oracle["auth"]["guarded"].as_str().unwrap_or("/").to_owned(),
            schema: oracle["schema"].as_str().unwrap_or("").to_owned(),
            tables: oracle["tables"].as_object().cloned().unwrap_or_default(),
            http: oracle["http"].as_object().cloned().unwrap_or_default(),
        }
    }

    // Registers two-parameter queries in both orders; missing bodies default to the
    // path's seed on 2xx/3xx and `null` on 4xx/5xx.
    fn upstream(&self, entries: &Value) -> Upstream {
        let mut http = MatchedHttp::default();
        let mut seeded = BTreeSet::new();
        for entry in entries.as_array().into_iter().flatten() {
            let method = http_method(entry);
            let path = entry["path"].as_str().unwrap_or("/");
            let status = u16::try_from(entry["status"].as_u64().unwrap_or(200)).unwrap_or(500);
            let body = match entry.get("body") {
                Some(body) => body.to_string(),
                None if status >= 400 => Value::Null.to_string(),
                None => self.http.get(path).cloned().unwrap_or(Value::Null).to_string(),
            };
            let params: Vec<String> = entry["query"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| format!("{key}={}", value_text(value)))
                .collect();
            let mut queries = Vec::with_capacity(2);
            queries.push(params.join("&"));
            if params.len() == 2 {
                queries.push(format!("{}&{}", params[1], params[0]));
            }
            for query in queries {
                let url = if query.is_empty() {
                    format!("{BASE_URL}{path}")
                } else {
                    format!("{BASE_URL}{path}?{query}")
                };
                seeded.insert(SeededKey {
                    method: method.as_str().to_owned(),
                    url: url.clone(),
                });
                http = http.on(method.clone(), url, json_response(status, body.clone()));
            }
        }
        Upstream { http, seeded }
    }
}

#[tokio::test]
async fn query_contract() {
    let db = Sqlite::open_seeded("", &Map::new());
    let empty = db
        .query("SELECT 1 AS id, 'a' AS email WHERE false".into(), vec![], Limits::default())
        .await
        .expect("empty result");
    assert_eq!(empty.columns, ["id", "email"]);
    assert!(empty.rows.is_empty());

    let row = Row {
        fields: vec![Field {
            name: "id".into(),
            value: SqlValue::Int64(Some(1)),
        }],
    };
    let limits = Limits {
        max_bytes: row.byte_size(),
    };
    let one = db.query("SELECT 1 AS id".into(), vec![], limits).await.expect("exact fit");
    assert_eq!(one.rows, [row]);
    let error = db
        .query("SELECT 1 AS id UNION ALL SELECT 2".into(), vec![], limits)
        .await
        .expect_err("two rows exceed the limit");
    assert!(matches!(error.downcast_ref::<SqlError>(), Some(SqlError::Invalid(_))));
}

#[tokio::test]
async fn reference_scenarios() {
    run().await;
}

async fn run() {
    let guest = guest();
    let oracle = oracle_json();
    let settings = Settings::read(&oracle);
    println!("oracle-kind scenarios");
    for scenario in oracle["scenarios"].as_array().into_iter().flatten() {
        let name = scenario["name"].as_str().unwrap_or("?");
        let driven = drive(&guest, &settings, scenario).await;
        print_outcome(name, &driven.expected, &driven.reasons);
    }
}

struct Driven {
    expected: String,
    reasons: Vec<String>,
}

async fn drive(guest: &SourceSpec, settings: &Settings, scenario: &Value) -> Driven {
    let steps: Vec<&Value> = scenario["steps"].as_array().into_iter().flatten().collect();
    let last_status =
        steps.iter().rev().find_map(|step| step["expect"]["status"].as_u64()).unwrap_or_default();
    let expected = match steps.len() {
        1 => format!("1 step to {last_status}"),
        count => format!("{count} steps to {last_status}"),
    };
    let tables = if scenario["seed"]["tables"].as_str() == Some("unavailable") {
        Sqlite::unavailable()
    } else {
        Sqlite::open_seeded(&settings.schema, &settings.tables)
    };
    let upstream = settings.upstream(&scenario["seed"]["http"]);
    let sink = Sink::default();
    let backends = Backends::defaults()
        .await
        .config(settings.config.iter().cloned())
        .http(upstream.http.clone())
        .identity(FixedIdentity::new(&settings.token))
        .messaging(sink.clone())
        .websocket(sink)
        .sql(tables.clone());
    let booted = boot(guest::scenarios(guest.clone()), backends).await;
    let mut captures: BTreeMap<String, String> = BTreeMap::new();
    let mut reasons = Vec::new();
    let mut stderr_offset = 0usize;

    for (index, step) in steps.iter().enumerate() {
        let label = format!("step {} of {}", index + 1, steps.len());

        // scenario sql step
        if let Some(sql) = step["sql"].as_str() {
            let sql = substitute(sql, &captures);
            match tables.change(&sql) {
                Ok(0) => reasons.push(format!("{label}: `{sql}` changed no row")),
                Ok(_) => {}
                Err(error) => reasons.push(format!("{label}: {}", quoted(&error.to_string()))),
            }
            if reasons.is_empty() {
                continue;
            }
            break;
        }

        // http request step
        let request = match build_request(&step["request"], settings, &captures) {
            Ok(request) => request,
            Err(why) => {
                reasons.push(format!("{label}: {why}"));
                break;
            }
        };
        let http_offset = upstream.requests_len();
        stderr_offset = booted.stderr().len();
        let response = match send(&booted.runtime, request).await {
            Ok(response) => response,
            Err(error) => {
                reasons.push(format!("{label}: {}", quoted(&format!("trapped: {error:#}"))));
                break;
            }
        };
        let unseeded = upstream.unseeded_since(http_offset);
        check_step_response(
            &label,
            step,
            &response,
            unseeded.as_deref(),
            &mut captures,
            &mut reasons,
        );
        if !reasons.is_empty() {
            break;
        }
    }

    let stderr_bytes = booted.stderr();
    booted.shutdown();

    // store and guest diagnostics on failure
    if !reasons.is_empty() {
        if let Some(error) = tables.last_error() {
            reasons.push(format!("sql: {}", quoted(&error)));
        }
        let step_slice = stderr_bytes.get(stderr_offset..).unwrap_or(&stderr_bytes);
        if let Some(last) = last_logged(step_slice).or_else(|| last_logged(&stderr_bytes)) {
            reasons.push(format!("logged: {}", quoted(&last)));
        }
    }
    Driven { expected, reasons }
}

fn check_step_response(
    label: &str, step: &Value, response: &Response<Bytes>, unseeded: Option<&str>,
    captures: &mut BTreeMap<String, String>, reasons: &mut Vec<String>,
) {
    let status = response.status().as_u16();
    let text = decode_utf8(response.body());
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);

    // status
    let expect = &step["expect"];
    let wanted = expect["status"].as_u64().and_then(|status| u16::try_from(status).ok());
    if let Some(wanted) = wanted.filter(|wanted| *wanted != status) {
        if let Some(unseeded) = unseeded {
            reasons.push(format!("{label}: {}", quoted(unseeded)));
        } else {
            reasons.push(format!(
                "{label}: status {status}, {wanted} expected (answered {})",
                quoted(text.trim())
            ));
        }
        return;
    }
    if !expect["body"].is_null() && body.is_null() && !text.trim().is_empty() {
        reasons.push(format!("{label}: the body is no JSON (answered {})", quoted(text.trim())));
        return;
    }

    // captures
    for (name, path) in step["capture"].as_object().into_iter().flatten() {
        let path = path.as_str().unwrap_or("");
        match value_at(&body, path) {
            Some(found) => {
                captures.insert(name.clone(), value_text(found));
            }
            None => reasons.push(format!("{label}: `{path}` is absent from the body")),
        }
    }

    // headers and body
    let mut differences = Vec::new();
    for (header, want) in expect["headers"].as_object().into_iter().flatten() {
        let want = substitute(want.as_str().unwrap_or(""), captures);
        let have = response.headers().get(header.as_str()).and_then(|value| value.to_str().ok());
        if have != Some(want.as_str()) {
            differences.push(format!(
                "header `{header}` is {}, `{want}` expected",
                have.map_or_else(|| "absent".to_owned(), |have| format!("`{}`", flat(have)))
            ));
        }
    }
    if !expect["body"].is_null() {
        compare(&expect["body"], &body, "body", captures, &mut differences);
    }
    if !differences.is_empty() {
        reasons.push(format!("{label}: {}", differences.join(", ")));
    }
}

// Injects the default bearer token on paths under `settings.guarded` unless the step sets the header.
fn build_request(
    spec: &Value, settings: &Settings, captures: &BTreeMap<String, String>,
) -> Result<Request<Bytes>, String> {
    let method = spec["method"].as_str().unwrap_or("GET");
    let path = substitute(spec["path"].as_str().unwrap_or("/"), captures);
    let mut builder = Request::builder().method(method).uri(path.as_str());
    let mut authorised = false;
    for (name, value) in spec["headers"].as_object().into_iter().flatten() {
        if name.eq_ignore_ascii_case(&settings.header) {
            authorised = true;
        }
        if let Some(text) = value.as_str() {
            builder = builder.header(name.as_str(), substitute(text, captures));
        }
    }
    if path.starts_with(&settings.guarded) && !authorised {
        builder = builder.header(settings.header.as_str(), format!("Bearer {}", settings.token));
    }
    let body = &spec["body"];
    let request = if body.is_null() {
        builder.body(Bytes::new())
    } else {
        builder
            .header("content-type", "application/json")
            .body(Bytes::from(substitute_value(body, captures).to_string()))
    };
    request.map_err(|error| format!("the request is malformed: {error}"))
}

fn substitute(text: &str, captures: &BTreeMap<String, String>) -> String {
    let mut out = text.to_owned();
    for (name, value) in captures {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

fn substitute_value(value: &Value, captures: &BTreeMap<String, String>) -> Value {
    match value {
        Value::String(text) => Value::String(substitute(text, captures)),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| substitute_value(item, captures)).collect())
        }
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, field)| (key.clone(), substitute_value(field, captures)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn value_at<'a>(body: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = body;
    for segment in path.split('.').filter(|segment| !segment.is_empty()) {
        current = match segment.parse::<usize>() {
            Ok(index) => current.get(index)?,
            Err(_) => current.get(segment)?,
        };
    }
    Some(current)
}

// Checks listed object fields, exact array lengths, and `{uuid}` / `{timestamp}` / `{any}` placeholders.
fn compare(
    want: &Value, have: &Value, path: &str, captures: &BTreeMap<String, String>,
    differences: &mut Vec<String>,
) {
    match want {
        Value::Object(fields) => {
            let Some(object) = have.as_object() else {
                differences.push(format!("`{path}` is {}, an object expected", brief(have)));
                return;
            };
            for (key, want) in fields {
                match object.get(key) {
                    Some(have) => {
                        compare(want, have, &format!("{path}.{key}"), captures, differences);
                    }
                    None => differences.push(format!("`{path}.{key}` is absent")),
                }
            }
        }
        Value::Array(items) => {
            let Some(array) = have.as_array() else {
                differences.push(format!("`{path}` is {}, an array expected", brief(have)));
                return;
            };
            if array.len() != items.len() {
                differences.push(format!(
                    "`{path}` holds {} items, {} expected",
                    array.len(),
                    items.len()
                ));
                return;
            }
            for (index, (want, have)) in items.iter().zip(array).enumerate() {
                compare(want, have, &format!("{path}[{index}]"), captures, differences);
            }
        }
        Value::String(text) => {
            let agrees = match text.as_str() {
                "{uuid}" => have.as_str().is_some_and(is_uuid),
                "{timestamp}" => {
                    have.as_str().is_some_and(|text| text.parse::<Timestamp>().is_ok())
                }
                "{any}" => !have.is_null(),
                _ => have.as_str() == Some(substitute(text, captures).as_str()),
            };
            if !agrees {
                differences.push(format!(
                    "`{path}` is {}, `{}` expected",
                    brief(have),
                    substitute(text, captures)
                ));
            }
        }
        Value::Number(number) => {
            let agrees = match (have.as_f64(), number.as_f64()) {
                (Some(have), Some(want)) => (have - want).abs() < 1e-9,
                _ => false,
            };
            if !agrees {
                differences.push(format!("`{path}` is {}, {number} expected", brief(have)));
            }
        }
        Value::Bool(_) | Value::Null => {
            if want != have {
                differences.push(format!("`{path}` is {}, {want} expected", brief(have)));
            }
        }
    }
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(at, ch)| match at {
            8 | 13 | 18 | 23 => ch == '-',
            _ => ch.is_ascii_hexdigit(),
        })
}

fn brief(value: &Value) -> String {
    if value.is_null() {
        return "absent".to_owned();
    }
    format!("`{}`", shortened(&flat(&value.to_string()), BRIEF_CHARS))
}

#[test]
fn translations() {
    assert_eq!(
        translate(
            "SELECT count(*)::text AS total FROM orders WHERE state = $1 AND customer_id = $2"
        ),
        "SELECT CAST(count(*) AS text) AS total FROM orders WHERE state = ?1 AND customer_id = ?2"
    );
    assert_eq!(
        translate("UPDATE customers SET tier = $2 WHERE id = $1"),
        "UPDATE customers SET tier = ?2 WHERE id = ?1"
    );
    assert_eq!(translate("SELECT $1::uuid, 'a::b'"), "SELECT CAST(?1 AS uuid), 'a::b'");
    assert_eq!(
        translate("SELECT (a + b)::int, x::varchar(10)"),
        "SELECT CAST((a + b) AS int), CAST(x AS varchar(10))"
    );
    assert_eq!(
        translate("SELECT 1 FROM c WHERE email ILIKE $1 AND note = 'ILIKE'"),
        "SELECT 1 FROM c WHERE email LIKE ?1 AND note = 'ILIKE'"
    );
    assert_eq!(
        translate("SELECT id FROM orders LIMIT $3 OFFSET $4"),
        "SELECT id FROM orders LIMIT ?3 OFFSET ?4"
    );
}
