# The omnia API

The signatures a part compiles against, as `omnia-sdk` and `omnia-test` spell them at `0.40.0`, the version the [layout](layout.md)'s root manifest pins. Read them here rather than probing the crates through the shell: every path, generic, and bound below is the pin's.

`omnia_sdk` exports `Context`, `Handler`, `Handlers`, `Metadata`, `Router`, `Error`, `ErrorBody`, `ErrorKind`, `Result`, `Settings`, the five error macros, and the host interface modules (`blobstore`, `config`, `docstore`, `http`, `identity`, `keyvalue`, `messaging`, `sql`, `websocket`). It does not re-export `axum`, `bytes`, `anyhow`, or `tracing` at its root (`omnia_sdk::http` is its own HTTP module, not the `http` crate); import `axum` and `serde` directly, and add `<crate>.workspace = true` to the stem's `[dependencies]` for `anyhow`, `bytes`, `http`, `jiff`, `quick-xml`, `serde_repr`, `thiserror`, `tracing`, `urlencoding`, or `uuid`.

## Routing — `Handlers::route`

One `.route(PATH, method(handler))` per route, chained on `Handlers::new()` in a part's `handlers()`, the method function axum's:

```rust
// axum::routing
pub fn get<H, T>(handler: H) -> MethodRouter
pub fn post<H, T>(handler: H) -> MethodRouter
pub fn put<H, T>(handler: H) -> MethodRouter
pub fn patch<H, T>(handler: H) -> MethodRouter
pub fn delete<H, T>(handler: H) -> MethodRouter
// `get(read).post(create)` serves two methods at one path

// omnia_sdk
impl Handlers {
    pub fn new() -> Self
    pub fn route(self, path: &str, method_router: MethodRouter) -> Self
        // panics where `path` overlaps an existing route for the same method
    pub fn merge(self, other: Self) -> Self
        // panics where the two serve one path under one method or one topic
    pub fn into_router(self) -> Router
}
impl<const N: usize> From<[Handlers; N]> for Handlers
    // the parts merged in order; `Handlers::from([])` is `Handlers::new()`
```

- A handler is a plain axum handler with no provider generic: `pub(crate) async fn read(Path(id): Path<String>) -> Result<Json<ReadOutput>>`. When a handler reads invocation metadata (`request_id`, `correlation_id`, `causation_id`, `tenant`, `deadline`), it takes `Context` (or `Metadata`) among its parts extractors: `pub(crate) async fn read(context: Context, Path(id): Path<String>) -> Result<Json<ReadOutput>>`.
- Its extractors are axum's, in axum's order: request-parts extractors first (`Context`, `HeaderMap`, `Path<T>` such as `Path(id): Path<String>` or `Path((id, line)): Path<(String, u32)>` so a malformed segment is axum's `400`, `Query<T>`), and at most one body extractor last (`Json<T>` for a JSON body, `Bytes` for raw bytes, or none for a bodiless route).
- Its `Ok` is what axum answers: `Json<O>` is `200` with the JSON body, `(StatusCode, Json<O>)` the status named, `StatusCode` alone an empty body. Its `Err` is anything `IntoResponse`, which [`omnia_sdk::Error`](#errors--omnia_sdkerror) is; `axum::http` re-exports `StatusCode`, `HeaderMap`, `HeaderValue`, `Method`, `Request`, `Response`, `Uri`, and `header`.
- Paths are axum's: `/orders/{id}` binds `id`, `/files/{*path}` the rest.

The stem's entry folds its parts' `handlers()` with `Handlers::from([..])`, and `guest.rs` and the root's `src/lib.rs` close the fold with `.into_router()` and pass `router` to `omnia_sdk::http::export!(router)` and `omnia_sdk::messaging::export!(router)`.

## Messaging — `Handlers::topic`

One `.topic(topic::NAME, handler)` per topic a part consumes, on the same `Handlers`, the constant the shared table's:

```rust
// omnia_sdk
impl Handlers {
    pub fn topic<F, I, M>(self, topic: impl Into<String>, handler: F) -> Self
    where
        F: Handler<I, M>,
        I: DeserializeOwned + Send + 'static,
        M: 'static,
        // the payload decoded as JSON into `I`; panics on an empty topic or one already registered
    pub fn topic_with<F, I, M, D>(self, topic: impl Into<String>, handler: F, decode: D) -> Self
    where
        F: Handler<I, M>,
        I: Send + 'static,
        M: 'static,
        D: Fn(&Delivery) -> omnia_sdk::Result<I> + Send + Sync + 'static,
        // a decoder's Err fails the delivery as BadRequest with code "undecodable"
    pub fn request<F, I, M>(self, topic: impl Into<String>, handler: F) -> Self
    where
        F: Handler<I, M>,
        F::Output: Serialize,
        I: DeserializeOwned + Send + 'static,
        M: 'static,
    pub fn request_with<F, I, M, D>(self, topic: impl Into<String>, handler: F, decode: D) -> Self
    where
        F: Handler<I, M, Output = Message>,
        I: Send + 'static,
        M: 'static,
        D: Fn(&Delivery) -> omnia_sdk::Result<I> + Send + Sync + 'static,
}
impl Router {
    pub async fn handle(&self, delivery: Delivery) -> omnia_sdk::Result<Option<Message>>
    pub fn topics(&self) -> impl Iterator<Item = &str>
}

// omnia_sdk::messaging
#[non_exhaustive]
pub struct Delivery {
    pub topic: Option<String>,
    pub payload: Bytes,
    pub key: Option<String>,
    pub content_type: Option<String>,
    pub metadata: Vec<(String, String)>,
    pub reply_to: Option<String>,
    pub position: Option<String>,
    pub attempt: Option<u32>,
    pub published_at: Option<SystemTime>,
    pub deadline: Option<SystemTime>,
}
impl Delivery {
    pub fn new(topic: impl Into<String>, payload: &[u8]) -> Self
    pub fn with_key(self, key: impl Into<String>) -> Self
    pub fn with_content_type(self, content_type: impl Into<String>) -> Self
    pub fn with_metadata(self, name: impl Into<String>, value: impl Into<String>) -> Self
    pub fn with_reply_to(self, reply_to: impl Into<String>) -> Self
    pub fn with_position(self, position: impl Into<String>) -> Self
    pub const fn with_attempt(self, attempt: u32) -> Self
    pub const fn with_published_at(self, published_at: SystemTime) -> Self
    pub const fn with_deadline(self, deadline: SystemTime) -> Self
}
impl Default for Delivery
```

- A consumer takes the decoded payload directly (`pub(crate) async fn on_placed(input: Placed) -> Result<()>`), or `Context` before it (`pub(crate) async fn on_placed(context: Context, input: Placed) -> Result<()>`) when it reads delivery metadata (`request-id`, `correlation-id`, `causation-id`, `tenant`, `deadline`).
- On `omnia:messaging`, `Ok(())` acknowledges the delivery; `ErrorKind::BadRequest` (including a decoder's `Err`, coded `"undecodable"`) or `ErrorKind::Conflict` rejects it (`HandleError::Rejected(reason)` on the host, never redelivered); `NotFound`, `ServerError`, or `BadGateway` releases it for redelivery (`HandleError::Released { .. }`).
- A payload that is not JSON is decoded by `fn decode(delivery: &Delivery) -> omnia_sdk::Result<Input>` under `.topic_with(topic::NAME, handler, decode)`. `delivery.payload` is `bytes::Bytes` (no `.as_slice()`), so slice it as `&delivery.payload[..]` (for XML, `quick_xml::de::from_reader(&delivery.payload[..]).map_err(|e| bad_request!("malformed XML: {e}"))`).

## The handler — `omnia_sdk`

```rust
pub struct Context {
    pub metadata: Metadata,
}
impl Context {
    pub const fn new(metadata: Metadata) -> Self
}
impl Default for Context
impl<S: Send + Sync> FromRequestParts<S> for Context
impl<S: Send + Sync> FromRequestParts<S> for Metadata
#[non_exhaustive]
pub struct Metadata {
    pub request_id: Option<String>,
    pub correlation_id: Option<String>,
    pub causation_id: Option<String>,
    pub tenant: Option<String>,
    pub deadline: Option<SystemTime>,
}
impl Metadata {
    pub fn minted(request_id: String) -> Self
    pub fn from_headers(headers: &HeaderMap) -> Self
        // reads `x-request-id`, `x-correlation-id`, `x-causation-id`, `x-tenant`, `x-deadline`
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self
}
impl Default for Metadata

pub trait Handler<I, M>: Clone + Send + Sync + 'static {
    type Output: Send;
    type Error: std::error::Error + Send + Sync + 'static;
    fn call(self, context: Context, input: I)
        -> impl Future<Output = Result<Self::Output, Self::Error>> + Send;
}
// blanket impls: both `async fn(I) -> Result<O, E>` (`M = (I,)`) and
// `async fn(Context, I) -> Result<O, E>` (`M = (Context, I)`) implement `Handler<I, M>`

pub struct Router { .. }
impl Router {
    pub fn layer<L>(self, layer: L) -> Self
    pub fn topics(&self) -> impl Iterator<Item = &str>
    pub async fn handle(&self, delivery: Delivery) -> omnia_sdk::Result<Option<Message>>
}
impl Clone for Router
impl From<Handlers> for axum::Router
impl From<Router> for axum::Router
impl<B> tower::Service<http::Request<B>> for Router
```

`Context` carries invocation metadata alone; handlers reach host capabilities through `omnia_sdk`'s interface modules directly. Off `wasm32`, those WASI imports panic with `unreachable!`, so a test drives a handler or consumer through the stem's precompiled component rather than calling it natively, as [testing](testing.md) spells it.

## Errors — `omnia_sdk::Error`

```rust
pub type Result<T, E = Error> = std::result::Result<T, E>;

pub struct Error { .. }   // Clone, Debug, PartialEq, Eq, std::error::Error

#[non_exhaustive]
pub enum ErrorKind {
    BadRequest,    // 400, exit 1
    NotFound,      // 404, exit 2
    Conflict,      // 409, exit 5
    ServerError,   // 500, exit 3
    BadGateway,    // 502, exit 4
}
impl ErrorKind {
    pub const fn status(self) -> StatusCode
    pub const fn exit_code(self) -> u8
}
impl Error {
    pub fn new(kind: ErrorKind, code: impl Into<String>, description: impl Into<String>) -> Self
    pub fn bad_request(code: impl Into<String>, description: impl Into<String>) -> Self
    pub fn not_found(code: impl Into<String>, description: impl Into<String>) -> Self
    pub fn conflict(code: impl Into<String>, description: impl Into<String>) -> Self
    pub fn server_error(code: impl Into<String>, description: impl Into<String>) -> Self
    pub fn bad_gateway(code: impl Into<String>, description: impl Into<String>) -> Self
    pub const fn kind(&self) -> ErrorKind
    pub const fn status(&self) -> StatusCode
    pub const fn exit_code(&self) -> u8
    pub const fn code(&self) -> &str
    pub const fn description(&self) -> &str
    pub fn with_detail(self, detail: serde_json::Value) -> Self
    pub const fn detail(&self) -> Option<&serde_json::Value>
}
pub struct ErrorBody {
    pub error: String,
    pub message: String,
    pub detail: Option<serde_json::Value>,   // omitted unless attached with `with_detail`
}
impl From<&Error> for ErrorBody
impl IntoResponse for Error             // (self.status(), Json(ErrorBody::from(&self)))
impl From<anyhow::Error> for Error      // first domain Error in chain sets kind and code, else server_error
impl From<serde_json::Error> for Error  // BadRequest, code "bad_request"
impl From<http::Error> for Error        // ServerError, code "invalid"

// each takes a format string and arguments, or one expression spelled with `to_string`
bad_request!("..")    // 400, code "bad_request"
not_found!("..")      // 404, code "not_found"
conflict!("..")       // 409, code "conflict"
server_error!("..")   // 500, code "server_error"
bad_gateway!("..")    // 502, code "bad_gateway"
```

- `Error` is an opaque struct (never pattern-matched; inspect `error.kind()`, `error.code()`, `error.description()`, `error.status()`, and keep a `_` arm when matching `ErrorKind`).
- The `code` is the wire `error` discriminant in `{"error": <code>, "message": <description>}`: where the specification names a reason code, construct it with `Error::bad_request("segment_unknown", ..)` (or `not_found`, `conflict`, `server_error`, `bad_gateway`); the macros use the default code of that kind. Notice `409 Conflict` is built in (`Error::conflict` / `conflict!`).
- Every `omnia_sdk` interface function returns `omnia_sdk::Result<T>` (`not-found`, `denied`, `invalid`, `unsupported`, and `other` map to `ServerError`; `unavailable` maps to `BadGateway`), so `?` propagates directly in a `Result<_>` handler or into `Host(#[from] omnia_sdk::Error)` on a custom error enum.
- Use `with_detail` for a client-visible JSON `detail` field. For a status outside `400` / `404` / `409` / `500` / `502` or other top-level fields, use the part's own error enum implementing `IntoResponse` with a `Host(#[from] omnia_sdk::Error)` variant, as [handlers](handlers.md) shows under "A status of its own".

## Host interfaces — `omnia_sdk`

Every host interface is a module under `omnia_sdk` whose async functions and resource methods return `omnia_sdk::Result<T>`:

```rust
pub mod config {
    pub async fn get(key: &str) -> Result<Option<String>>
    pub async fn require<T: FromStr>(key: &str) -> Result<T> where T::Err: Display
        // ServerError "not-found" when unset, "invalid" when unparseable
    pub async fn parse<T: FromStr>(key: &str) -> Result<Option<T>> where T::Err: Display
}

pub mod keyvalue {
    pub const DEFAULT: &str = "default";
    pub async fn default() -> Result<Bucket>
    pub async fn open(name: &str) -> Result<Bucket>
    // portable key: `.`-joined non-empty segments of ASCII letters, digits, `_`, `-`, <= 255 bytes; zero TTL is invalid
    impl Bucket {
        pub async fn read(&self, key: &str) -> Result<Option<Vec<u8>>>
        pub async fn write(&self, key: &str, value: &[u8], ttl: Option<Duration>) -> Result<()>
        pub async fn remove(&self, key: &str) -> Result<()>
        pub async fn contains(&self, key: &str) -> Result<bool>
        pub async fn add(&self, key: &str, delta: i64, ttl: Option<Duration>) -> Result<i64>
        pub async fn keys(&self, prefix: &str, after: Option<&str>, limit: Option<u32>) -> Result<Page>
        pub async fn get_json<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>>
        pub async fn set_json<T: Serialize + Sync + ?Sized>(&self, key: &str, value: &T, ttl: Option<Duration>) -> Result<()>
        pub async fn get_json_entry<T: DeserializeOwned>(&self, key: &str) -> Result<Option<(T, Revision)>>
        pub async fn set_json_if<T: Serialize + Sync + ?Sized>(
            &self, key: &str, value: &T, ttl: Option<Duration>, when: Precondition,
        ) -> Result<std::result::Result<Revision, Conflict>>
        pub async fn update_json<T, F>(&self, key: &str, ttl: Option<Duration>, update: F) -> Result<T>
        where T: Serialize + DeserializeOwned, F: FnMut(Option<T>) -> Result<T>
        pub async fn compare_and_swap(
            &self, key: &str, current: Option<Revision>, new: &[u8], ttl: Option<Duration>,
        ) -> Result<std::result::Result<Revision, Conflict>>
    }
    pub struct Page { pub keys: Vec<String>, pub next: Option<String> }
    pub type Revision = String;
    pub struct Entry { pub value: Vec<u8>, pub revision: Revision }
    pub struct Conflict { pub current: Option<Entry> }
    pub enum Precondition { Absent, Matches(Revision) }
    pub enum Lifetime { Forever, TtlMs(u64), Keep, KeepOrTtlMs(u64) }
}

pub mod blobstore {
    pub async fn open(name: &str) -> Result<Container>
    pub async fn exists(name: &str) -> Result<bool>
    pub async fn create(name: &str) -> Result<Container>
    impl Container {
        pub async fn read(&self, name: &str) -> Result<Option<Bytes>>
        pub async fn read_range(&self, name: &str, range: Range<u64>) -> Result<Option<Bytes>>
        pub async fn write(&self, name: &str, data: &[u8]) -> Result<()>
        pub async fn write_with(&self, name: &str, data: &[u8], attributes: &Attributes) -> Result<()>
        pub async fn metadata(&self, name: &str) -> Result<Option<ObjectMetadata>>
        pub async fn contains(&self, name: &str) -> Result<bool>
        pub async fn remove(&self, name: &str) -> Result<()>
    }
    pub struct ObjectMetadata {
        pub name: String, pub size: u64, pub modified_at: Timestamp,
        pub etag: String, pub version: Option<String>, pub attributes: Attributes,
    }
    pub struct Attributes {
        pub content_type: Option<String>, pub content_encoding: Option<String>,
        pub content_language: Option<String>, pub content_disposition: Option<String>,
        pub cache_control: Option<String>, pub metadata: Vec<(String, String)>,
    }
}

pub mod docstore {
    pub async fn open(name: &str) -> Result<Collection>
    impl Collection {
        pub async fn get_json<T: DeserializeOwned>(&self, id: &str) -> Result<Option<T>>
        pub async fn read(&self, id: &str) -> Result<Option<Document>>
        pub async fn contains(&self, id: &str) -> Result<bool>
        pub async fn insert<T: Serialize + Sync + ?Sized>(&self, id: &str, value: &T) -> Result<std::result::Result<(), Exists>>
        pub async fn upsert<T: Serialize + Sync + ?Sized>(&self, id: &str, value: &T) -> Result<()>
        pub async fn remove(&self, id: &str) -> Result<bool>
        pub async fn find(&self, query: &Query) -> Result<Page>
        pub async fn find_all(&self, query: &Query) -> Result<Vec<Document>>
    }
    pub struct Document { pub id: String, pub data: String, pub revision: String }
    impl Document { pub fn decode<T: DeserializeOwned>(&self) -> Result<T> }
    pub struct Page { pub documents: Vec<Document>, pub next: Option<String> }
    pub struct Exists;
    pub struct Query { .. }
    impl Query { pub fn new() -> Self; pub fn builder() -> QueryBuilder }
    impl QueryBuilder {
        pub fn filter(self, filter: Filter) -> Self
        pub fn maybe_filter(self, filter: Option<Filter>) -> Self
        pub fn order_by(self, field: SortField) -> Self
        pub fn limit(self, limit: u32) -> Self
        pub fn after(self, cursor: impl Into<String>) -> Self
        pub fn build(self) -> Query
    }
    impl SortField {
        pub fn asc(field: impl Into<String>) -> Self
        pub fn desc(field: impl Into<String>) -> Self
    }
    impl Filter {
        pub fn eq(field: impl Into<String>, value: impl Into<ScalarValue>) -> Self
        pub fn ne(field: impl Into<String>, value: impl Into<ScalarValue>) -> Self
        pub fn gt(field: impl Into<String>, value: impl Into<ScalarValue>) -> Self
        pub fn gte(field: impl Into<String>, value: impl Into<ScalarValue>) -> Self
        pub fn lt(field: impl Into<String>, value: impl Into<ScalarValue>) -> Self
        pub fn lte(field: impl Into<String>, value: impl Into<ScalarValue>) -> Self
        pub fn in_list<I, V>(field: impl Into<String>, values: I) -> Self where I: IntoIterator<Item = V>, V: Into<ScalarValue>
        pub fn is_null(field: impl Into<String>) -> Self
        pub fn is_not_null(field: impl Into<String>) -> Self
        pub fn contains(field: impl Into<String>, substring: impl Into<String>) -> Self
        pub fn starts_with(field: impl Into<String>, prefix: impl Into<String>) -> Self
        pub fn ends_with(field: impl Into<String>, suffix: impl Into<String>) -> Self
        pub fn and(self, other: Self) -> Self
        pub fn or(self, other: Self) -> Self
        pub fn negate(self) -> Self
    }
    pub enum ScalarValue { Null, Bool(bool), Int64(i64), Float64(f64), Str(String), Timestamp(Timestamp) }
}

pub mod sql {
    pub const DEFAULT: &str = "default";
    pub async fn default() -> Result<Database>
    pub async fn open(name: &str) -> Result<Database>
    // `sql::params![a, b]` builds `Vec<Value>`; SQL placeholders are `$1, $2, ..`
    impl Database {
        pub async fn query_as<T: FromRow>(&self, sql: &str, params: &[Value]) -> Result<Vec<T>>
        pub async fn query_opt<T: FromRow>(&self, sql: &str, params: &[Value]) -> Result<Option<T>>
        pub async fn exec(&self, sql: &str, params: &[Value]) -> Result<u64>
        pub async fn transaction<T, F>(&self, body: F) -> Result<T>
        where F: AsyncFnOnce(&Transaction) -> Result<T>
        pub async fn begin(&self) -> Result<Transaction>
    }
    impl Transaction {
        pub async fn query_as<T: FromRow>(&self, sql: &str, params: &[Value]) -> Result<Vec<T>>
        pub async fn query_opt<T: FromRow>(&self, sql: &str, params: &[Value]) -> Result<Option<T>>
        pub async fn exec(&self, sql: &str, params: &[Value]) -> Result<u64>
        pub async fn commit(self) -> Result<()>
        pub async fn rollback(self) -> Result<()>
    }
    pub trait FromRow: Sized { fn from_row(row: &Row) -> Result<Self>; }
    #[derive(FromRow)]   // omnia_sdk::sql::FromRow; `Row`, `(A,)`, `(A, B)`, .. up to 12 elements also implement `FromRow`
    pub struct Row { pub fields: Vec<Field> }
    impl Row {
        pub fn get<'a, T: FromColumn<'a>>(&'a self, column: &str) -> Result<T>
            // T: bool, i32, i64, u32, u64, f32, f64, String, &'a str, Vec<u8>, Bytes, or Option<T>
    }
    pub struct Field { pub name: String, pub value: Value }
    pub enum Value {
        Null, Boolean(bool), Int32(i32), Int64(i64), Float32(f32), Float64(f64),
        Text(String), Binary(Bytes), Date(String), Time(String), Timestamp(String), TimestampTz(String),
    }
}

pub mod http {
    pub fn get(uri: impl AsRef<str>) -> RequestBuilder
    pub fn post(uri: impl AsRef<str>) -> RequestBuilder
    pub fn put(uri: impl AsRef<str>) -> RequestBuilder
    pub fn patch(uri: impl AsRef<str>) -> RequestBuilder
    pub fn delete(uri: impl AsRef<str>) -> RequestBuilder
    pub async fn fetch(request: http::Request<Bytes>) -> Result<http::Response<Bytes>>
    pub async fn fetch_json<O: DeserializeOwned>(request: http::Request<Bytes>) -> Result<O>
        // a non-2xx status or an unreadable JSON body is BadGateway ("bad_gateway")
    impl RequestBuilder {
        pub fn header<K, V>(self, key: K, value: V) -> Self
        where http::HeaderName: TryFrom<K>, http::HeaderValue: TryFrom<V>
        pub fn bearer(self, token: impl Display) -> Self
        pub fn json<T: Serialize + ?Sized>(self, body: &T) -> Result<Self>
        pub fn body(self, bytes: impl Into<Bytes>) -> Self
        pub fn timeout(self, duration: Duration) -> Self
        pub fn build(self) -> Result<http::Request<Bytes>>
        pub async fn fetch(self) -> Result<http::Response<Bytes>>
        pub async fn fetch_json<O: DeserializeOwned>(self) -> Result<O>
    }
    pub mod cache {
        impl HttpCache {
            pub const fn new(bucket: keyvalue::Bucket) -> Self
            pub async fn fetch(&self, request: http::Request<Bytes>) -> Result<http::Response<Bytes>>
            pub async fn fetch_json<O: DeserializeOwned>(&self, request: http::Request<Bytes>) -> Result<O>
        }
    }
}

pub mod identity {
    pub const DEFAULT: &str = "default";
    pub async fn default() -> Result<Identity>
    pub async fn open(name: &str) -> Result<Identity>
    impl Identity {
        pub async fn access_token(&self) -> Result<String>   // default scopes
        pub async fn token(&self, scopes: &[&str]) -> Result<AccessToken>
    }
    pub struct AccessToken { pub token: String, pub expires_at: SystemTime }
    impl AccessToken { pub fn expires_in(&self) -> Duration }
}

pub mod messaging {
    pub const DEFAULT: &str = "default";
    pub async fn default() -> Result<Client>
    pub async fn connect(name: &str) -> Result<Client>
    impl Client {
        pub async fn send(&self, topic: &str, message: Message) -> Result<()>
        pub async fn request(&self, topic: &str, message: Message, timeout: Option<Duration>) -> Result<Message>
        pub async fn reply(&self, reply_to: &str, message: Message) -> Result<()>
    }
    pub struct Message {
        pub data: Vec<u8>, pub content_type: Option<String>,
        pub key: Option<String>, pub metadata: Vec<(String, String)>,
    }
    impl Message {
        pub fn new(data: impl Into<Vec<u8>>) -> Self
        pub fn json<T: Serialize + ?Sized>(value: &T) -> Result<Self>
        pub fn with_key(self, key: impl Into<String>) -> Self
        pub fn with_content_type(self, content_type: impl Into<String>) -> Self
        pub fn with_metadata(self, name: impl Into<String>, value: impl Into<String>) -> Self
    }
}

pub mod websocket {
    pub const DEFAULT: &str = "default";
    pub async fn default() -> Result<Client>
    pub async fn connect(name: &str) -> Result<Client>
    impl Client {
        pub async fn send(&self, connections: &[&str], message: Message) -> Result<()>
        pub async fn broadcast(&self, message: Message, except: &[&str]) -> Result<()>
        pub async fn close(&self, connection: &str, frame: Option<CloseFrame>) -> Result<()>
        pub async fn exists(&self, connection: &str) -> Result<bool>
    }
    pub enum Message { Text(String), Binary(Vec<u8>) }
    pub struct CloseFrame { pub code: u16, pub reason: String }
}
```

- Notice `messaging::Client::send` takes `Message` by value (`messaging::default().await?.send(topic::NAME, Message::json(&payload)?).await?`).
- Conditional writes on `keyvalue::Bucket` (`set_json_if`, `compare_and_swap`) return `Result<std::result::Result<Revision, Conflict>>`, and `docstore::Collection::insert` returns `Result<std::result::Result<(), Exists>>`, separating a store failure (`Err`) from a lost precondition (`Ok(Err(..))`).
- Deployment secrets and upstream credentials are read from `config` (`Settings` or `config::require`) or `identity` (`identity::default().await?.access_token().await?` / `identity::open(name)`): the guest template links no `vault` host.

## Settings — `omnia_sdk::Settings`

A part that reads configuration declares one struct deriving `Settings`, private fields, one per key, and loads it where a body needs one:

```rust
// The settings the part reads: `ORDERS_LIMIT`, `ORDERS_TIMEOUT_MS`.
#[derive(Debug, Settings)]
#[setting(prefix = "ORDERS_")]
pub(crate) struct PlacingSettings {
    limit: usize,
    timeout_ms: Option<u64>,
}

// what the derive emits
impl PlacingSettings {
    pub const KEYS: &'static [&'static str];   // ["ORDERS_LIMIT", "ORDERS_TIMEOUT_MS"]
    pub async fn load() -> omnia_sdk::Result<Self>
        // `T` through `config::require::<T>`, `Option<T>` through `config::parse::<T>`
}
```

- A field's key is its name upper-cased behind the struct's `#[setting(prefix = "..")]`, or the literal in its own `#[setting(key = "..")]`; a field is typed as its value parses (`usize`, `u64`, `String`).
- `let settings = PlacingSettings::load().await?;` takes no argument: a missing required key is `ServerError` `"not-found"`, an unparseable value `"invalid"`, and an unset `Option<T>` field `Ok(None)`.
- An ad-hoc optional key no struct carries is `omnia_sdk::config::get("KEY").await?` or `omnia_sdk::config::parse::<T>("KEY").await?`.

## The host harness — `omnia_test::host`

Each stem's `tests/support/mod.rs` boots the precompiled stem component over `Backends`, and scenarios drive it with `send` and `deliver`:

```rust
// omnia_test::build (in crates/<stem>/build.rs)
omnia_test::build::Components::in_workspace("../..")
    .package("orders")
    .examples(["orders-guest"])
    .track(["Cargo.lock"])
    .build()
    .write_gen("gen.rs");

pub fn precompiled(wasm: impl AsRef<Path>) -> anyhow::Result<SourceSpec>
impl Deployment {
    pub fn new() -> Self
    pub fn guest(self, name: impl Into<String>, spec: SourceSpec) -> Self
    pub async fn boot<B>(
        self, backends: B, link: impl FnOnce(&mut DeploymentBuilder<B>) -> anyhow::Result<()>,
    ) -> anyhow::Result<omnia::Runtime<B>>
}
// `runtime.shutdown();` closes the deployment once assertions begin

pub const STATE_BUCKET: &str = "default";
pub struct Backends<..> {
    pub blobstore: B, pub config: ConfigDefault, pub docstore: D, pub http: H,
    pub identity: I, pub keyvalue: K, pub messaging: G, pub otel: O,
    pub sql: S, pub websocket: W, ..
}
impl Backends {
    pub async fn defaults() -> Self   // deterministic in-memory defaults; Clone shares state across handles
}
impl<..> Backends<..> {
    pub fn config<K: Into<String>, V: Into<String>>(self, vars: impl IntoIterator<Item = (K, V)>) -> Self
    pub fn http<N: HttpBorrow + Clone + Sync + 'static>(self, http: N) -> Backends<..>
    pub fn identity<N: IdentityClient + Clone>(self, identity: N) -> Backends<..>
    pub fn messaging<N: MessagingClient + Clone>(self, messaging: N) -> Backends<..>
    pub fn websocket<N: WebSocketClient + Clone>(self, websocket: N) -> Backends<..>
    pub fn sql<N: SqlClient + Clone>(self, sql: N) -> Backends<..>
    pub fn keyvalue<N: KeyValueClient + Clone>(self, keyvalue: N) -> Backends<..>
    pub fn blobstore<N: BlobStoreClient + Clone>(self, blobstore: N) -> Backends<..>
    pub fn docstore<N: DocStoreClient + Clone>(self, docstore: N) -> Backends<..>
    pub async fn state(&self, key: &str) -> Option<Vec<u8>>
    pub async fn object(&self, container: &str, name: &str) -> Option<Vec<u8>>
}

// omnia_wasi_keyvalue: seeding `STATE_BUCKET` before a call
use omnia_wasi_keyvalue::{KeyValueClient as _, Lifetime};
let bucket = backends.keyvalue.open_bucket(STATE_BUCKET.to_owned()).await.expect("bucket");
bucket.set(key.into(), bytes, Lifetime::Replace(None), None).await.expect("stored").expect("unconditional");

// omnia_wasi_blobstore: seeding a container and object before a call
use omnia_wasi_blobstore::BlobStoreClient as _;
let container = backends.blobstore.create_container("reports".to_owned()).await.expect("container");
container.write_data("2026-07.json".to_owned(), Bytes::from_static(b"{}")).await.expect("written");

// omnia_wasi_docstore: declaring named collections and seeding or reading documents
use omnia::Connect as _;
use omnia_wasi_docstore::{ConnectOptions, DocStoreClient as _, DocStoreDefault, Document};
let docs = DocStoreDefault::connect_with(ConnectOptions { collections: vec!["notes".to_owned()] }).await.expect("docs");
docs.put("notes".to_owned(), Document { id: "n1".to_owned(), data: br#"{"ok":true}"#.to_vec() }).await.expect("put");
let stored: Option<Document> = docs.get("notes".to_owned(), "n1".to_owned()).await.expect("get");

impl MatchedHttp {   // Default: unmatched requests return `502 Bad Gateway` naming the method and URL
    pub fn on(self, method: http::Method, url: impl Into<String>, response: http::Response<Bytes>) -> Self
    pub fn on_matching(
        self, method: http::Method, url: impl Into<String>,
        body: impl Fn(&[u8]) -> bool + Send + Sync + 'static, response: http::Response<Bytes>,
    ) -> Self
    pub fn requests(&self) -> Vec<Recorded>
}
pub struct Recorded { pub method: http::Method, pub uri: http::Uri, pub headers: HeaderMap, pub body: Bytes }
impl Recorded { pub fn text(&self) -> String }

impl FixedIdentity {   // Default: empty token; `FixedIdentity::new("tok")` answers `"tok"` for `"default"` and `"tok:<name>"` for `<name>`
    pub fn new(token: impl Into<String>) -> Self
    pub fn asked(&self) -> Vec<Asked>
}
pub struct Asked { pub identity: String, pub scopes: Vec<String> }

impl Sink {   // Default: records every `omnia:messaging` send and `omnia:websocket` send or broadcast
    pub fn sent(&self) -> Vec<omnia_wasi_messaging::Message>
    pub fn broadcasts(&self) -> Vec<Broadcasted>
}
// omnia_wasi_messaging::Message { pub topic: String, pub payload: Vec<u8>, pub metadata: Option<Metadata>, .. }
// message key and content-type ride `msg.metadata.as_ref().and_then(|m| m.get("key"))` and `"content-type"`
pub struct Broadcasted { pub data: Vec<u8>, pub sockets: Option<Vec<String>>, pub except: Vec<String> }

impl ScriptedTables {   // Default: unmatched statements fail with `sql::Error::Invalid`; `Backends::defaults()` without `.sql(..)` runs private `:memory:` SQLite
    pub fn on_query(self, matches: impl Fn(&str, &[sql::Value]) -> bool + Send + Sync + 'static, result: sql::ResultSet) -> Self
    pub fn on_exec(self, matches: impl Fn(&str, &[sql::Value]) -> bool + Send + Sync + 'static, affected: u64) -> Self
    pub fn failing_on(self, matches: impl Fn(&str, &[sql::Value]) -> bool + Send + Sync + 'static, error: sql::Error) -> Self
    pub fn statements(&self) -> Vec<Executed>
    pub fn transactions(&self) -> Vec<Transacted>
}
pub struct Executed { pub binding: String, pub sql: String, pub params: Vec<sql::Value> }
pub struct Transacted { pub binding: String, pub statements: Vec<Executed>, pub ended: Option<Ended> }
pub enum Ended { Committed, RolledBack }
// omnia_test::host::sql::{ResultSet, Row, Field, Value, Error}
pub struct ResultSet { pub columns: Vec<String>, pub rows: Vec<Row> }
// Each row has one field per column in select order. Host `sql::Value` wraps options:
// Value::{Int32(Option<i32>), Int64(Option<i64>), Uint32(Option<u32>), Uint64(Option<u64>),
//         Float(Option<f32>), Double(Option<f64>), Str(Option<String>), Boolean(Option<bool>),
//         Date(Option<String>), Time(Option<String>), Timestamp(Option<String>), Binary(Option<Vec<u8>>)}

pub async fn send<B: omnia::Provides<omnia_wasi_http::WasiHttp>>(
    runtime: &omnia::Runtime<B>, request: http::Request<Bytes>,
) -> anyhow::Result<http::Response<Bytes>>

pub async fn deliver<B: omnia::Provides<omnia_wasi_messaging::WasiMessaging>>(
    runtime: &omnia::Runtime<B>, topic: &str, payload: impl Into<Vec<u8>>,
) -> Result<(), HandleError>
pub enum HandleError {
    Unavailable(String),
    Rejected(String),
    Released { reason: String, delay: Option<Duration> },
    Trapped(String),
    TimedOut(Duration),
}
```

`Backends` and its recording doubles (`MatchedHttp`, `FixedIdentity`, `Sink`, `ScriptedTables`, `DocStoreDefault`) share state across clones: clone them into `support::boot(backends.clone()).await`, run `send` or `deliver`, call `runtime.shutdown()`, and assert on the original handles, as [testing](testing.md) spells out.
