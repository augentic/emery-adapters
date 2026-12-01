//! The eval's reference oracle: every recorded scenario of the source
//! driven through this guest's compiled component over one fresh store apiece.
//! Written by the eval into the exported tree and removed with it.

#![expect(clippy::print_stdout, reason = "prints oracle lines read by the eval runner")]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::ready;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Result as AnyResult, anyhow};
use bytes::Bytes;
use http::{Method, Request, Response};
use jiff::Timestamp;
use omnia::wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use omnia::{
    Backends as RuntimeBackends, DeploymentBuilder, GuestEntry, LevelFilter, Manifest, Mode,
    Provides, Runtime, SourceSpec, Stdio,
};
use omnia_test::host::{Backends, FixedIdentity, MatchedHttp, Sink, precompiled, send};
use omnia_wasi_blobstore::WasiBlobStore;
use omnia_wasi_config::WasiConfig;
use omnia_wasi_docstore::WasiDocStore;
use omnia_wasi_http::WasiHttp;
use omnia_wasi_identity::WasiIdentity;
use omnia_wasi_keyvalue::WasiKeyValue;
use omnia_wasi_messaging::WasiMessaging;
use omnia_wasi_otel::WasiOtel;
use omnia_wasi_sql::{
    Connection as SqlConnection, Error as SqlError, Field, FutureResult, Row, SqlClient,
    Statement as SqlStatement, Value as SqlValue, WasiSql,
};
use omnia_wasi_vault::WasiVault;
use omnia_wasi_websocket::WasiWebSocket;
use rusqlite::functions::FunctionFlags;
use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{Connection, params_from_iter};
use serde_json::{Map, Value};

// Every upstream the scenarios seed answers under this base; the
// configuration names it as the endpoint of each.
const BASE_URL: &str = "http://api.test";
const CAPTURE_BYTES: usize = 4 << 20;
const ORACLE_JSON: &str = include_str!("../oracle/oracle.json");

// The longest a quoted body or event is kept at in a reason.
const QUOTED_CHARS: usize = 240;

// An in-memory database answering the guest's statements under the
// contract they were written against: `$N` bound by number, each column
// read as the type its declaration names, `expr::type` as a cast. Every
// failed statement is kept with its error, since a guest answering 500 says
// why there alone. `None` is a store that answers nothing, the degraded
// probe's.
#[derive(Clone)]
struct Sqlite {
    conn: Option<Arc<Mutex<Connection>>>,
    errors: Arc<Mutex<Vec<String>>>,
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
        self.conn
            .as_ref()
            .map(|conn| conn.lock().expect("connection"))
            .ok_or_else(|| SqlError::Unavailable("the table store is unavailable".to_owned()).into())
    }

    fn failed(&self, sql: &str, error: &rusqlite::Error) -> anyhow::Error {
        let text = format!("{error} in `{sql}`");
        self.errors.lock().expect("errors").push(text.clone());
        SqlError::Other(format!("sql: {text}")).into()
    }

    fn last_error(&self) -> Option<String> {
        self.errors.lock().expect("errors").last().cloned()
    }

    // A statement of the scenario's own, run as written: the rows it changed.
    fn change(&self, sql: &str) -> AnyResult<usize> {
        let conn = self.connection()?;
        conn.execute(sql, []).map_err(|error| anyhow!("{error} in `{sql}`"))
    }

    fn select_rows(&self, query: &str, params: &[SqlValue]) -> AnyResult<Vec<Row>> {
        let sql = translate(query);
        let conn = self.connection()?;
        let result: rusqlite::Result<Vec<Row>> = (|| {
            let mut statement = conn.prepare(&sql)?;
            let columns: Vec<(String, Option<String>)> = statement
                .columns()
                .map(|column| (column.name().to_owned(), column.decl_type().map(str::to_owned)))
                .collect();
            let mut rows = statement.query(params_from_iter(params.iter().map(to_sql)))?;
            let mut out: Vec<Row> = Vec::new();
            while let Some(row) = rows.next()? {
                let mut fields = Vec::with_capacity(columns.len());
                for (at, (name, declared)) in columns.iter().enumerate() {
                    fields.push(Field {
                        name: name.clone(),
                        value: typed(row.get_ref(at)?, declared.as_deref()),
                    });
                }
                out.push(Row { fields });
            }
            Ok(out)
        })();
        result.map_err(|error| self.failed(&sql, &error))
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
        conn.execute_batch("BEGIN")
            .map_err(|error| self.failed("BEGIN", &error))?;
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
        drop(conn);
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
    fn query(&self, sql: String, params: Vec<SqlValue>) -> FutureResult<Vec<Row>> {
        Box::pin(ready(self.select_rows(&sql, &params)))
    }

    fn execute(&self, sql: String, params: Vec<SqlValue>) -> FutureResult<u64> {
        Box::pin(ready(self.exec_rows(&sql, &params)))
    }

    fn batch(&self, statements: Vec<SqlStatement>) -> FutureResult<Vec<u64>> {
        Box::pin(ready(self.exec_batch(&statements)))
    }
}

// A statement as the guest wrote it for its production database, in the
// dialect the in-memory database runs.
fn translate(sql: &str) -> String {
    let sql = numbered_params(sql);
    let sql = casts(&sql);
    rewrite_word(&sql, "ILIKE", "LIKE")
}

// `$N` outside a string literal as `?N`, so a parameter binds by its number.
fn numbered_params(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut quoted = false;
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            quoted = !quoted;
        } else if !quoted && c == '$' && chars.peek().is_some_and(char::is_ascii_digit) {
            out.push('?');
            continue;
        }
        out.push(c);
    }
    out
}

// Every `operand::type` outside a string literal as `CAST(operand AS type)`,
// the operand a parenthesised group with the call before it, a literal, or
// a name, parameter, or column path.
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

// The byte at which `needle` first occurs in `sql` outside a string literal.
fn unquoted(sql: &str, needle: &str) -> Option<usize> {
    let mut quoted = false;
    for (at, c) in sql.char_indices() {
        if c == '\'' {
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

// Where the type name opening at `from` ends: its words, and a precision
// in parentheses.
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

// Where the operand ending at `end` starts.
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

// Every whole word `from`, in any case, outside a string literal, as `to`.
fn rewrite_word(sql: &str, from: &str, to: &str) -> String {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut quoted = false;
    let mut at = 0;
    while at < sql.len() {
        let c = bytes[at];
        if c == b'\'' {
            quoted = !quoted;
        }
        let bounded = at + from.len() <= sql.len()
            && sql[at..at + from.len()].eq_ignore_ascii_case(from)
            && (at == 0 || !is_name(bytes[at - 1]))
            && sql.as_bytes().get(at + from.len()).is_none_or(|next| !is_name(*next));
        if !quoted && bounded {
            out.push_str(to);
            at += from.len();
            continue;
        }
        out.push(c as char);
        at += 1;
    }
    out
}

fn to_sql(value: &SqlValue) -> Sql {
    match value {
        SqlValue::Boolean(Some(b)) => Sql::Integer(i64::from(*b)),
        SqlValue::Int32(Some(i)) => Sql::Integer(i64::from(*i)),
        SqlValue::Int64(Some(i)) => Sql::Integer(*i),
        SqlValue::Uint32(Some(u)) => Sql::Integer(i64::from(*u)),
        SqlValue::Uint64(Some(u)) => Sql::Integer(i64::try_from(*u).unwrap_or(i64::MAX)),
        SqlValue::Float(Some(f)) => Sql::Real(f64::from(*f)),
        SqlValue::Double(Some(f)) => Sql::Real(*f),
        SqlValue::Str(Some(s))
        | SqlValue::Date(Some(s))
        | SqlValue::Time(Some(s))
        | SqlValue::Timestamp(Some(s)) => Sql::Text(s.clone()),
        SqlValue::Binary(Some(b)) => Sql::Blob(b.clone()),
        _ => Sql::Null,
    }
}

fn json_sql(value: &Value) -> Sql {
    match value {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => n.as_i64().map_or_else(
            || Sql::Real(n.as_f64().unwrap_or_default()),
            Sql::Integer,
        ),
        Value::String(s) => Sql::Text(s.clone()),
        other => Sql::Text(other.to_string()),
    }
}

// A column's value as the type its declaration names; an expression,
// declared nothing, as the value is stored.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "SQLite dynamic column values coerce between i64 and f64 when schema demands"
)]
fn typed(value: ValueRef<'_>, declared: Option<&str>) -> SqlValue {
    let declared = declared.map_or_default(str::to_ascii_uppercase);
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    if declared.contains("BOOL") {
        return SqlValue::Boolean(match value {
            ValueRef::Integer(i) => Some(i != 0),
            ValueRef::Real(f) => Some(f != 0.0),
            ValueRef::Text(t) => Some(matches!(
                text(t).to_ascii_lowercase().as_str(),
                "1" | "t" | "true" | "y" | "yes"
            )),
            _ => None,
        });
    }
    if declared.contains("INT") {
        return SqlValue::Int64(match value {
            ValueRef::Integer(i) => Some(i),
            ValueRef::Real(f) => Some(f as i64),
            ValueRef::Text(t) => text(t).parse().ok(),
            _ => None,
        });
    }
    if ["DOUBLE", "REAL", "FLOAT", "NUMERIC", "DECIMAL"].iter().any(|kind| declared.contains(kind)) {
        return SqlValue::Double(match value {
            ValueRef::Integer(i) => Some(i as f64),
            ValueRef::Real(f) => Some(f),
            ValueRef::Text(t) => text(t).parse().ok(),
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
        ValueRef::Integer(i) => SqlValue::Int64(Some(i)),
        ValueRef::Real(f) => SqlValue::Double(Some(f)),
        ValueRef::Text(t) => SqlValue::Str(Some(text(t))),
        ValueRef::Blob(b) => SqlValue::Binary(Some(b.to_vec())),
    }
}

fn stored_text(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Null => None,
        ValueRef::Integer(i) => Some(i.to_string()),
        ValueRef::Real(f) => Some(f.to_string()),
        ValueRef::Text(t) => Some(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Some(String::from_utf8_lossy(b).into_owned()),
    }
}

fn last_logged(stderr: &[u8]) -> Option<String> {
    let text = strip_ansi(&String::from_utf8_lossy(stderr));
    let line = text.lines().map(str::trim).rfind(|line| !line.is_empty())?;
    let trimmed = line
        .find(" WARN ")
        .or_else(|| line.find(" ERROR "))
        .map_or(line, |at| line[at + 1..].trim_start());
    Some(trimmed.to_owned())
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            let _ = chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

// A text as a reason reads it: one line, within the quote length, with the
// separators the oracle's lines are split on spelled otherwise.
fn quoted(line: &str) -> String {
    shortened(&flat(line), QUOTED_CHARS)
}

fn flat(text: &str) -> String {
    text.replace('\n', " ").replace(" | ", " / ").replace("; ", ", ")
}

fn shortened(text: &str, chars: usize) -> String {
    let mut short: String = text.chars().take(chars).collect();
    if text.chars().count() > chars {
        short.push('…');
    }
    short
}

fn link_hosts<B>(deployment: &mut omnia::Deployment<B>) -> AnyResult<()>
where
    B: RuntimeBackends
        + Provides<WasiBlobStore>
        + Provides<WasiConfig>
        + Provides<WasiDocStore>
        + Provides<WasiHttp>
        + Provides<WasiIdentity>
        + Provides<WasiKeyValue>
        + Provides<WasiMessaging>
        + Provides<WasiOtel>
        + Provides<WasiSql>
        + Provides<WasiVault>
        + Provides<WasiWebSocket>,
{
    deployment.host::<WasiBlobStore>()?;
    deployment.host::<WasiConfig>()?;
    deployment.host::<WasiDocStore>()?;
    deployment.host::<WasiHttp>()?;
    deployment.host::<WasiIdentity>()?;
    deployment.host::<WasiKeyValue>()?;
    deployment.host::<WasiMessaging>()?;
    deployment.host::<WasiOtel>()?;
    deployment.host::<WasiSql>()?;
    deployment.host::<WasiVault>()?;
    deployment.host::<WasiWebSocket>()?;
    Ok(())
}

async fn boot<B>(guest: &SourceSpec, backends: B) -> (Runtime<B>, MemoryOutputPipe)
where
    B: RuntimeBackends
        + Provides<WasiBlobStore>
        + Provides<WasiConfig>
        + Provides<WasiDocStore>
        + Provides<WasiHttp>
        + Provides<WasiIdentity>
        + Provides<WasiKeyValue>
        + Provides<WasiMessaging>
        + Provides<WasiOtel>
        + Provides<WasiSql>
        + Provides<WasiVault>
        + Provides<WasiWebSocket>,
{
    let stdout = MemoryOutputPipe::new(CAPTURE_BYTES);
    let stderr = MemoryOutputPipe::new(CAPTURE_BYTES);
    let manifest = Manifest::default().guest(GuestEntry::new("guest", guest.clone()));
    let mut deployment = DeploymentBuilder::new()
        .manifest(manifest)
        .mode(Mode::Command)
        .level(LevelFilter::WARN)
        .stdio(Stdio::new(stdout, stderr.clone()))
        .build::<B>()
        .await
        .expect("deployment builds");
    link_hosts(&mut deployment).expect("hosts link");
    let runtime = deployment.assemble(backends).await.expect("runtime boots");
    (runtime, stderr)
}

// What every scenario runs over: the configuration, the bearer the guarded
// paths take, the store's schema and seeds, and each upstream path's
// default answer.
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
            config: oracle["config"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or("").to_owned()))
                .collect(),
            header: oracle["auth"]["header"].as_str().unwrap_or("authorization").to_owned(),
            token: oracle["auth"]["token"].as_str().unwrap_or("").to_owned(),
            guarded: oracle["auth"]["guarded"].as_str().unwrap_or("/").to_owned(),
            schema: oracle["schema"].as_str().unwrap_or("").to_owned(),
            tables: oracle["tables"].as_object().cloned().unwrap_or_default(),
            http: oracle["http"].as_object().cloned().unwrap_or_default(),
        }
    }

    // Every upstream answer the scenario seeds, at its path and query in the
    // order given and, for two parameters, the other; a body the entry
    // leaves out is the path's default, a status of 4xx or 5xx an error.
    fn upstream(&self, entries: &Value) -> (MatchedHttp, BTreeSet<(String, String)>) {
        let mut http = MatchedHttp::default();
        let mut seeded = BTreeSet::new();
        for entry in entries.as_array().into_iter().flatten() {
            let method = entry["method"].as_str().unwrap_or("GET");
            let method = Method::from_bytes(method.as_bytes()).unwrap_or(Method::GET);
            let path = entry["path"].as_str().unwrap_or("/");
            let status = u16::try_from(entry["status"].as_u64().unwrap_or(200)).unwrap_or(500);
            let body = match entry.get("body") {
                Some(body) => body.to_string(),
                None if status >= 400 => Value::Null.to_string(),
                None => self.http.get(path).cloned().unwrap_or(Value::Null).to_string(),
            };
            let params: Vec<(String, String)> = entry["query"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| {
                    let value = match value {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    (key.clone(), value)
                })
                .collect();
            let mut orders = vec![params.clone()];
            if params.len() == 2 {
                orders.push(vec![params[1].clone(), params[0].clone()]);
            }
            for order in orders {
                let query: Vec<String> =
                    order.iter().map(|(key, value)| format!("{key}={value}")).collect();
                let url = if query.is_empty() {
                    format!("{BASE_URL}{path}")
                } else {
                    format!("{BASE_URL}{path}?{}", query.join("&"))
                };
                seeded.insert((method.as_str().to_owned(), url.clone()));
                let response = Response::builder()
                    .status(status)
                    .header("content-type", "application/json")
                    .body(Bytes::from(body.clone()))
                    .expect("upstream response");
                http = http.on(method.clone(), url, response);
            }
        }
        (http, seeded)
    }
}

#[tokio::test]
async fn reference_scenarios() {
    run().await;
}

async fn run() {
    let wasm = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(option_env!("CARGO_TARGET_DIR").unwrap_or("target"))
        .join("wasm32-wasip3/debug/__CRATE__.wasm");
    let guest = precompiled(&wasm).expect("guest component precompiles");
    let oracle: Value = serde_json::from_str(ORACLE_JSON).expect("oracle.json parses");
    let settings = Settings::read(&oracle);
    println!("oracle-kind scenarios");
    for scenario in oracle["scenarios"].as_array().into_iter().flatten() {
        let name = scenario["name"].as_str().unwrap_or("?");
        let driven = drive(&guest, &settings, scenario).await;
        if driven.reasons.is_empty() {
            println!("oracle {name} | {} | pass", driven.expected);
        } else {
            println!("oracle {name} | {} | fail: {}", driven.expected, driven.reasons.join("; "));
        }
    }
}

// What one scenario driven through the guest showed.
struct Driven {
    expected: String,
    reasons: Vec<String>,
}

// One scenario through the guest, step by step over one runtime: the first
// step whose answer differs ends it, with the last failed statement and the
// last event the guest logged beside the difference.
async fn drive(guest: &SourceSpec, settings: &Settings, scenario: &Value) -> Driven {
    let steps: Vec<&Value> = scenario["steps"].as_array().into_iter().flatten().collect();
    let last_status = steps
        .iter()
        .rev()
        .find_map(|step| step["expect"]["status"].as_u64())
        .unwrap_or_default();
    let expected = match steps.len() {
        1 => format!("1 step to {last_status}"),
        count => format!("{count} steps to {last_status}"),
    };
    let tables = if scenario["seed"]["tables"].as_str() == Some("unavailable") {
        Sqlite::unavailable()
    } else {
        Sqlite::open_seeded(&settings.schema, &settings.tables)
    };
    let (http, seeded) = settings.upstream(&scenario["seed"]["http"]);
    let sink = Sink::default();
    let backends = Backends::defaults()
        .await
        .config(settings.config.iter().cloned())
        .http(http.clone())
        .identity(FixedIdentity::new(&settings.token))
        .messaging(sink.clone())
        .websocket(sink)
        .sql(tables.clone());
    let (runtime, stderr) = boot(guest, backends).await;
    let mut captures: BTreeMap<String, String> = BTreeMap::new();
    let mut reasons = Vec::new();
    let mut stderr_offset = 0usize;

    for (index, step) in steps.iter().enumerate() {
        let label = format!("step {} of {}", index + 1, steps.len());

        // a statement of the scenario's own, over the store behind the guest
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

        // the request through the runtime
        let request = match build_request(&step["request"], settings, &captures) {
            Ok(request) => request,
            Err(why) => {
                reasons.push(format!("{label}: {why}"));
                break;
            }
        };
        let http_offset = http.requests().len();
        stderr_offset = stderr.contents().len();
        let response = match send(&runtime, request).await {
            Ok(response) => response,
            Err(error) => {
                reasons.push(format!("{label}: {}", quoted(&format!("trapped: {error:#}"))));
                break;
            }
        };
        let unseeded = http
            .requests()
            .get(http_offset..)
            .into_iter()
            .flatten()
            .find(|req| !seeded.contains(&(req.method.as_str().to_owned(), req.uri.to_string())))
            .map(|req| format!("fetched {} {}, which the scenario does not seed", req.method, req.uri));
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

    let stderr_bytes = stderr.contents();
    runtime.shutdown();

    // what the store and the guest said as it failed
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
    label: &str,
    step: &Value,
    response: &http::Response<Bytes>,
    unseeded: Option<&str>,
    captures: &mut BTreeMap<String, String>,
    reasons: &mut Vec<String>,
) {
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).into_owned();
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);

    // the status first, since an error body answers nothing else asked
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

    // the captures, before the expectations name them
    for (name, path) in step["capture"].as_object().into_iter().flatten() {
        let path = path.as_str().unwrap_or("");
        match value_at(&body, path) {
            Some(Value::String(value)) => {
                captures.insert(name.clone(), value.clone());
            }
            Some(other) => {
                captures.insert(name.clone(), other.to_string());
            }
            None => reasons.push(format!("{label}: `{path}` is absent from the body")),
        }
    }

    // the headers and the body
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

// The step's request: its method, path, headers, and JSON body with every
// capture substituted, and the bearer on a guarded path the step leaves to
// the harness.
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

// `text` with every `{name}` a capture holds spelled as its value.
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

// The value at a dotted `path` of `body`, a numeric segment an index.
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

// Every way `have` differs from `want`: an object's listed fields each
// present and agreeing, an array of the same length agreeing item by item,
// a string equal once captures are spelled, or holding to its placeholder,
// a number equal in value, a boolean or null equal.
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
                    Some(have) => compare(want, have, &format!("{path}.{key}"), captures, differences),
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
        && text.char_indices().all(|(at, c)| match at {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

// A value as a reason quotes it: `absent` for null, else its JSON within
// a short length.
fn brief(value: &Value) -> String {
    if value.is_null() {
        return "absent".to_owned();
    }
    format!("`{}`", shortened(&flat(&value.to_string()), 80))
}

// The dialect translation held to the statements a port writes.
#[test]
fn translations() {
    assert_eq!(
        translate("SELECT count(*)::text AS total FROM orders WHERE state = $1 AND customer_id = $2"),
        "SELECT CAST(count(*) AS text) AS total FROM orders WHERE state = ?1 AND customer_id = ?2"
    );
    assert_eq!(translate("UPDATE customers SET tier = $2 WHERE id = $1"), "UPDATE customers SET tier = ?2 WHERE id = ?1");
    assert_eq!(translate("SELECT $1::uuid, 'a::b'"), "SELECT CAST(?1 AS uuid), 'a::b'");
    assert_eq!(translate("SELECT (a + b)::int, x::varchar(10)"), "SELECT CAST((a + b) AS int), CAST(x AS varchar(10))");
    assert_eq!(translate("SELECT 1 FROM c WHERE email ILIKE $1 AND note = 'ILIKE'"), "SELECT 1 FROM c WHERE email LIKE ?1 AND note = 'ILIKE'");
    assert_eq!(translate("SELECT id FROM orders LIMIT $3 OFFSET $4"), "SELECT id FROM orders LIMIT ?3 OFFSET ?4");
}
