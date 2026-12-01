use std::collections::BTreeSet;
use std::time::Duration;

use emery_sdk::{ClaimKind, Lexicon};

use super::{accepted_line, cited, completion, requirement, run_from, spec};
use crate::grade::identifier;
use crate::run::{Landing, ShellUse, Writes, cap_exhaustions, completions};

#[test]
fn run_outcomes() {
    let starved = run_from(
        Some(3),
        &(completion("survey-python", "ok") + &completion("evidence-python-0", "timeout")),
        None,
    );
    assert!(starved.starved());
    assert!(!starved.passed());
    let landed = run_from(Some(0), &completion("evidence-python-0", "ok"), None);
    assert!(!landed.starved());
    assert!(landed.passed());

    let refused = run_from(Some(4), &completion("survey-python", "error"), None);
    assert!(refused.stillborn());
    assert_eq!(refused.died_in(), Some("survey-python"));

    let after_claims = run_from(
        Some(4),
        &(completion("evidence-python-0", "ok")
            + &accepted_line("python", &requirement("orders.create", "app.py#L3-L9"))
            + &completion("grouping", "error")),
        None,
    );
    assert!(!after_claims.stillborn(), "a claim accepted is a run to grade");
    assert_eq!(after_claims.died_in(), Some("grouping"));

    let engine = run_from(Some(1), &completion("survey-python", "ok"), None);
    assert!(!engine.stillborn(), "only the backend's refusal is put again");

    let stderr = completion("survey-python", "ok")
        + &completion("evidence-python-0", "corrected")
        + &completion("spec-draft", "ok")
        + &completion("spec-draft", "exhausted")
        + &completion("design-draft", "abort")
        + &completion("slicing", "abort");
    let run = run_from(Some(1), &stderr, None);
    assert_eq!(run.died_in(), Some("spec-draft"), "the aborted siblings are not where it died");
}

// Two builds interleave and a verify follows: each completion's writes
// are the `responded` lines of its own turn, closed by its outcome
// line, a file written again is a rewrite, one at zero bytes is empty,
// one at under half its last size is shrinking, a refused call counted
// apart; a completion's shell use is its own calls, paired by subject,
// with the result bytes summed.
#[test]
#[expect(clippy::too_many_lines, reason = "Cursor and genai completion log shapes share one test")]
fn completion_logs() {
    let log = "\
2026-10-12T07:13:44.000000Z DEBUG complete{n=1 model=\"m\" format=schema label=\"build-SLICE-001\"}:send{round=1}: omnia_cursor::model::observe: tool call tool=shell subject=\"cargo clippy\"
2026-10-12T07:13:45.000000Z DEBUG emery_sdk::target::write: responded turn=SLICE-001 tool=\"write_files\" wrote=Some([\"crates/a/src/a.rs\"=1000, \"crates/a/Cargo.toml\"=200]) deleted=Some([]) error=None
2026-10-12T07:13:45.500000Z DEBUG emery_sdk::target::write: responded turn=SLICE-002 tool=\"write_files\" wrote=Some([\"crates/b/src/b.rs\"=1500, \"crates/b/Cargo.toml\"=200]) deleted=Some([]) error=None
2026-10-12T07:13:46.000000Z DEBUG emery_sdk::target::write: responded turn=SLICE-002 tool=\"write_files\" wrote=Some([\"crates/b/src/b.rs\"=900]) deleted=Some([]) error=None
2026-10-12T07:13:47.500000Z DEBUG complete{n=1 model=\"m\" format=schema label=\"build-SLICE-001\"}:send{round=1}: omnia_cursor::model::observe: tool call completed tool=shell subject=\"cargo clippy\" result_bytes=1024
2026-10-12T07:13:48.000000Z DEBUG emery_sdk::target::write: responded turn=SLICE-001 tool=\"write_files\" wrote=Some([\"crates/a/src/a.rs\"=400]) deleted=Some([]) error=None
2026-10-12T07:13:49.000000Z DEBUG emery_sdk::target::write: responded turn=SLICE-001 tool=\"write_files\" wrote=None deleted=None error=Some(\"write_files: `crates/a/src/a.rs` would shrink\")
2026-10-12T07:13:50.000000Z DEBUG emery_sdk::target::write: responded turn=SLICE-001 tool=\"edit_files\" edited=Some([\"src/lib.rs\"]) error=None
2026-10-12T07:13:51.000000Z DEBUG emery_sdk::target::write: responded turn=SLICE-002 tool=\"write_files\" wrote=Some([\"crates/b/src/b.rs\"=0]) deleted=Some([]) error=None
2026-10-12T07:13:52.000000Z DEBUG complete{n=2 model=\"m\" format=schema label=\"build-SLICE-002\"}:send{round=1}: omnia_cursor::model::observe: tool call tool=shell subject=\"cargo test\"
2026-10-12T07:13:53.000000Z  INFO complete{n=1 model=\"m\" format=schema label=\"build-SLICE-001\"}: omnia_cursor::model::observe: completion outcome=\"ok\" attempts=1 duration_ms=9000 input_tokens=5 cache_read_tokens=0 output_tokens=2 reasoning_tokens=0
2026-10-12T07:13:55.000000Z DEBUG complete{n=2 model=\"m\" format=schema label=\"build-SLICE-002\"}:send{round=1}: omnia_cursor::model::observe: tool call completed tool=shell subject=\"cargo test\" result_bytes=2048
2026-10-12T07:13:56.000000Z  INFO complete{n=2 model=\"m\" format=schema label=\"build-SLICE-002\"}: omnia_cursor::model::observe: completion outcome=\"ok\" attempts=1 duration_ms=10000 input_tokens=5 cache_read_tokens=0 output_tokens=2 reasoning_tokens=0
2026-10-12T07:13:57.000000Z DEBUG complete{n=3 model=\"m\" format=schema label=\"verify\"}:send{round=1}: omnia_cursor::model::observe: tool call tool=shell subject=\"cargo build\"
2026-10-12T07:13:58.000000Z DEBUG emery_sdk::target::write: responded turn=verify tool=\"write_files\" wrote=Some([\"crates/a/src/a.rs\"=0]) deleted=Some([]) error=None
2026-10-12T07:14:00.000000Z DEBUG complete{n=3 model=\"m\" format=schema label=\"verify\"}:send{round=1}: omnia_cursor::model::observe: tool call completed tool=shell subject=\"cargo build\" result_bytes=10
2026-10-12T07:14:01.000000Z  INFO complete{n=3 model=\"m\" format=schema label=\"verify\"}: omnia_cursor::model::observe: completion outcome=\"ok\" attempts=1 duration_ms=4000 input_tokens=5 cache_read_tokens=0 output_tokens=2 reasoning_tokens=0
";
    let cursor = completions(log);
    let labels: Vec<&str> = cursor.iter().map(|completion| completion.label.as_str()).collect();
    assert_eq!(labels, ["build-SLICE-001", "build-SLICE-002", "verify"]);
    assert_eq!(
        cursor[0].writes,
        Writes {
            calls: 2,
            rewrites: 1,
            empty: 0,
            shrinking: 1,
            edits: 1,
            refused: 1
        }
    );
    assert_eq!(
        cursor[0].writes.to_string(),
        "write_files 2 calls, 1 rewrites, 0 empty, 1 shrinking; edit_files 1 calls; 1 refused"
    );
    assert_eq!(
        cursor[0].shell,
        ShellUse {
            calls: 1,
            time: Duration::from_millis(3500),
            bytes: 1024
        }
    );
    assert_eq!(
        cursor[1].writes,
        Writes {
            calls: 3,
            rewrites: 2,
            empty: 1,
            shrinking: 1,
            edits: 0,
            refused: 0
        }
    );
    assert_eq!(
        cursor[1].shell,
        ShellUse {
            calls: 1,
            time: Duration::from_secs(3),
            bytes: 2048
        }
    );
    assert_eq!(
        cursor[2].writes,
        Writes {
            calls: 1,
            rewrites: 0,
            empty: 1,
            shrinking: 0,
            edits: 0,
            refused: 0
        },
        "a verify's sizes start afresh, so its first write of a path is no rewrite"
    );
    assert_eq!(
        cursor[2].shell,
        ShellUse {
            calls: 1,
            time: Duration::from_secs(3),
            bytes: 10
        }
    );

    let log = "\
        2026-10-19T10:00:00.000000Z DEBUG complete{n=1 model=\"openai::qwen3-coder\" format=schema label=\"build-SLICE-001\"}: omnia_genai::observe: completion started prompt_bytes=81234 tools=5
        2026-10-19T10:00:01.000000Z DEBUG complete{n=1 model=\"openai::qwen3-coder\" format=schema label=\"build-SLICE-001\"}: omnia_genai::tools: tool call tool=shell subject=\"cargo clippy -p orders --all-targets -- -D warnings && cargo test -p orders\"
        2026-10-19T10:00:02.000000Z DEBUG emery_sdk::target::write: responded turn=SLICE-001 tool=\"edit_files\" edited=Some([\"crates/orders/src/reading.rs\"]) error=None
        2026-10-19T10:01:31.000000Z DEBUG complete{n=1 model=\"openai::qwen3-coder\" format=schema label=\"build-SLICE-001\"}: omnia_genai::tools: tool call completed tool=shell subject=\"cargo clippy -p orders --all-targets -- -D warnings && cargo test -p orders\" result_bytes=4096 exit=\"0\" duration_ms=90000
        2026-10-19T10:01:32.000000Z DEBUG complete{n=1 model=\"openai::qwen3-coder\" format=schema label=\"build-SLICE-001\"}: omnia_genai::tools: tool call tool=read_doc subject=\"references/testing.md\"
        2026-10-19T10:01:33.000000Z DEBUG complete{n=1 model=\"openai::qwen3-coder\" format=schema label=\"build-SLICE-001\"}: omnia_genai::tools: tool call completed tool=read_doc subject=\"references/testing.md\" result_bytes=9000 duration_ms=3
        2026-10-19T10:02:00.000000Z  INFO complete{n=1 model=\"openai::qwen3-coder\" format=schema label=\"build-SLICE-001\"}: omnia_genai::observe: completion outcome=\"corrected\" attempts=2 duration_ms=120000 model_ms=25000 tool_ms=90003 check_ms=4997 input_tokens=90000 cache_read_tokens=0 cache_write_tokens=0 output_tokens=7000 reasoning_tokens=0 total_tokens=97000
        2026-10-19T10:03:00.000000Z  WARN complete{n=2 model=\"openai::qwen3-coder\" format=schema label=\"verify\"}: omnia_genai::observe: completion outcome=\"timeout\" attempts=0 duration_ms=600000 model_ms=600000 tool_ms=0 check_ms=0 input_tokens=0 cache_read_tokens=0 cache_write_tokens=0 output_tokens=0 reasoning_tokens=0
        ";
    let genai = completions(log);
    let labels: Vec<&str> = genai.iter().map(|completion| completion.label.as_str()).collect();
    assert_eq!(labels, ["build-SLICE-001", "verify"]);
    assert_eq!(genai[0].outcome, "corrected");
    assert_eq!(genai[0].duration, Duration::from_secs(120));
    assert_eq!(genai[0].tokens.input, 90000);
    assert_eq!(genai[0].tokens.output, 7000);
    assert_eq!(
        genai[0].shell,
        ShellUse {
            calls: 1,
            time: Duration::from_secs(90),
            bytes: 4096
        },
        "the shell alone is counted, never a guest tool"
    );
    assert_eq!(genai[0].writes.edits, 1);
    assert_eq!(genai[1].outcome, "timeout");
    assert_eq!(genai[1].shell, ShellUse::default());
}

#[test]
fn source_logs() {
    let surveyed = "TRACE python: surveyed source=python surfaces=[\
            {\"name\":\"GET /items\",\"entry\":\"app/items.py\",\"stem\":\"items\",\"ids\":[\"items.get\"],\"lines\":\"L10-L30\"},\
            {\"name\":\"start\",\"entry\":\"app/main.py\",\"stem\":\"start\",\"ids\":[\"start\"],\"lines\":\"L5\"}]\n";
    let claims = [
        requirement("items.get.whole", "app/items.py#L10-L30"),
        requirement("items.get.decorator", "app/items.py#L8-L11"),
        requirement("items.get.guard", "app/items.py#L14-L16"),
        requirement("items.get.last", "app/items.py#L30"),
        requirement("items.get.helper", "app/items.py#L40-L42"),
        requirement("start.boot", "app/main.py#L5"),
        requirement("start.config", "app/config.py#L1-L3"),
    ]
    .join(",");
    let run = run_from(Some(0), &(surveyed.to_owned() + &accepted_line("python", &claims)), None);
    assert_eq!(
        run.landing(),
        Some(Landing {
            head: 2,
            inside: 2,
            outside: 3
        }),
        "the bootstrap's span is set aside, so `start.boot` at its line is outside"
    );

    let unlined = run_from(Some(0), &accepted_line("python", &claims), None);
    assert_eq!(unlined.landing(), None, "no surface span logged, nothing to land against");

    let stderr = "TRACE typescript: surveyed source=code surfaces=[\
                    {\"name\":\"OrderService\",\"entry\":\"orders.ts\",\"stem\":\"order-service\",\"ids\":[],\"lines\":\"L35-L76\"}]\n\
                    INFO emery_sdk: placed by model source=code surfaces=1 unplaced=0\n\
                    INFO emery_sdk: surveyed by model source=docs surfaces=3 unreached=1\n"
                    .to_owned()
                    + &accepted_line("code", &requirement("order-service.place", "orders.ts#L40-L42"))
                    + &accepted_line("docs", &requirement("orders.place", "orders.md#L10-L16"))
                    + &accepted_line("docs", &requirement("orders.cancel", "orders.ts#L40-L42"));
    let run = run_from(Some(0), &stderr, None);
    assert_eq!(run.claims_of("code", ClaimKind::Requirement).count(), 1);
    assert_eq!(run.claims_of("docs", ClaimKind::Requirement).count(), 2);
    assert_eq!(run.stems_of("docs"), BTreeSet::from(["orders"]));
    assert_eq!(run.pairs_of("code"), BTreeSet::from([("orders.ts", "order-service")]));
    assert!(run.pairs_of("docs").is_empty());
    assert_eq!(run.unreached.get("code"), Some(&0));
    assert_eq!(
        run.unreached.get("docs"),
        Some(&1),
        "the SDK's count stands where the adapter logs none"
    );
    assert_eq!(
        run.landing(),
        Some(Landing {
            head: 0,
            inside: 1,
            outside: 2
        }),
        "the docs claim at `orders.ts` lands against no span of its own source"
    );
}

// The figure reads each body's spans, in backticks or bare, by shape
// alone, and leaves out the names the design owns a `data` type for; a
// `mechanism` type's name is the platform's as much as a decorator is.
#[test]
fn mechanism_figure() {
    let spec = spec(&serde_json::json!([
        { "id": "REQ-001", "body": ["Requests pass `AuthGuard('jwt')` and read `request.user.id`."],
          "sources": [cited("docs", "auth.guard", "auth.md#L10")] },
        { "id": "REQ-002", "body": ["`RolesGuard` reads `user.role` against the `Roles` metadata."],
          "sources": [cited("code", "roles.guard", "roles.ts#L5")] },
        { "id": "REQ-003", "body": ["Set `AUTH_JWT_SECRET` in `.env`;", "`POST /api/v1/auth/login` answers `201` with `refreshToken` and `tokenExpires`."],
          "sources": [cited("docs", "auth.login", "auth.md#L20")] },
        { "id": "REQ-004", "body": ["`@Exclude({ toPlainOnly: true })` hides `password`; `UserMapper.toDomain()` maps the row."],
          "sources": [cited("code", "users.mapper", "users.ts#L8"), cited("docs", "users.mapper", "users.md#L3")] },
        { "id": "REQ-005", "body": ["The `Session` entity, a `JWT`, `user.mapper.ts`, `S3`, the token(s), and `x-custom-lang`."],
          "sources": [cited("docs", "session", "session.md#L1")] },
        { "id": "REQ-006", "body": ["Local upload accepts one multipart field via FileInterceptor, keyed by a Nest randomStringGenerator value (e.g. file.awsDefaultS3Bucket) on TypeORM; see validate()."],
          "sources": [cited("code", "files.local", "files.ts#L20")] },
    ]));
    let design = serde_json::json!({ "sections": [{ "kind": "domain-model", "blocks": [
            { "type": { "key": "RolesGuard", "signature": "class RolesGuard {}", "role": "mechanism" } },
            { "type": { "key": "UserMapper (src/users/user.mapper.ts#L8-L72)", "signature": "class UserMapper {}", "role": "data" } },
            { "type": { "key": "Session", "signature": "interface Session {}" } },
        ] }] });
    let mut run = run_from(Some(0), "", Some(spec));
    run.design = Some(design);

    assert_eq!(
        run.design_types(),
        BTreeSet::from(["Session", "UserMapper"]),
        "a `mechanism` type is no part of the program's vocabulary; a block without a role \
             is read as data"
    );
    let stated = run.mechanism();
    let listed: Vec<(&str, Vec<&str>, Vec<&str>)> = stated
        .iter()
        .map(|stated| {
            (
                stated.id.as_str(),
                stated.sources.iter().map(String::as_str).collect(),
                stated.identifiers.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        vec![
            ("REQ-001", vec!["docs"], vec!["AuthGuard('jwt')"]),
            ("REQ-002", vec!["code"], vec!["RolesGuard"]),
            ("REQ-004", vec!["code", "docs"], vec!["@Exclude({ toPlainOnly: true })"]),
            ("REQ-006", vec!["code"], vec!["FileInterceptor", "TypeORM", "validate()"]),
        ],
        "the design's `UserMapper.toDomain()` left out and its mechanism `RolesGuard` \
             counted, with the program's own fields, keys, and functions left out"
    );
    assert_eq!((run.citing("docs"), run.citing("code")), (4, 3));
    for span in [
        "Authorization",
        "JWTs",
        "T",
        "sessionId (id)",
        "'true' | 'false'",
        "30d",
        "token(s)",
        "e.g.",
        "api.example.com",
    ] {
        assert_eq!(identifier(span), None, "{span}");
    }
    assert_eq!(identifier("I18nContext.current()"), Some("I18nContext"));
    assert_eq!(identifier("redis.ping()"), Some("redis"));
    assert_eq!(identifier("createApp(config)"), Some("createApp"));
    assert_eq!(identifier("@Injectable"), Some("Injectable"));
}

// The lexicon is the engine's: the fixed names and the packages the
// `call` claims spell, so a term of the run's own (`acme`) is a leak as
// a fixed name is, and a `call` naming one is where it belongs.
#[test]
fn technology_leaks() {
    let stderr = accepted_line(
            "code",
            &[
                r#"{"kind":"requirement","id":"start.credentials-before-clients","path":"src/start.ts#L8-L10","statement":"Broker credentials are obtained before the message clients are constructed."}"#,
                r#"{"kind":"requirement","id":"start.confluent-secret","path":"src/start.ts#L8-L10","statement":"Credentials are read from Key Vault before the clients start."}"#,
                r#"{"kind":"criterion","id":"start.vault-host","path":"src/config.ts#L6","criterion":"KEYVAULT_HOST names the vault host."}"#,
                r#"{"kind":"call","path":"src/orders.ts#L20","callee":"@acme/order-bus:Bus.publish"}"#,
                r#"{"kind":"requirement","id":"orders.publish","path":"src/orders.ts#L20","statement":"Each placed order is sent through the acme bus."}"#,
            ]
            .join(","),
        );
    let spec = serde_json::json!({
        "preamble": ["The service publishes order events to Kafka.", "Credentials rotate."],
        "requirements": [{
            "id": "REQ-001", "subject": "orders.publish", "body": ["Each placed order is published."],
            "sources": [cited("code", "orders.publish", "src/orders.ts#L20")],
            "scenarios": [{
                "name": "An order is published to Confluent",
                "given": ["the Azure credentials are held"],
                "when": "an order is placed",
                "then": "the event is on the outbound stream",
                "and": ["the storefront receives the id"]
            }]
        }]
    });
    let run = run_from(Some(0), &stderr, Some(spec));

    assert_eq!(run.lexicon(), Lexicon::with(["acme", "orderbus"]));
    assert_eq!(
        run.leaks(),
        [
            "code:`start.confluent-secret` id names `confluent`",
            "code:`start.confluent-secret` statement names `keyvault`",
            "code:`orders.publish` statement names `acme`",
            "code:`start.vault-host` criterion names `keyvault`",
            "preamble paragraph 1 names `kafka`",
            "`orders.publish` scenario `An order is published to Confluent` name names \
                 `confluent`",
            "`orders.publish` scenario `An order is published to Confluent` given names `azure`",
        ]
    );
    assert_eq!(run_from(Some(0), "", None).leaks(), Vec::<String>::new());
}

#[test]
fn cap_exhaustion() {
    let cap_rejected = "DEBUG judge{question=\"slicing\"}: emery_engine::brief: candidate \
                            rejected findings=[\"- the stem `orders` is cut into 5 slices \
                            (`orders-get` 2, `orders-amend` 5), yet `orders-get` (2 requirements) \
                            and `orders-amend` (5) fit one slice of 7 within the cap of 12\"]\n";
    let stem_rejected = "DEBUG judge{question=\"slicing\"}: emery_engine::brief: candidate \
                             rejected findings=[\"- requirements sharing the stem `orders` are \
                             split across `orders-a`, `orders-b`\"]\n";

    let exhausted_cap = cap_rejected.to_owned() + &completion("slicing", "exhausted");
    assert_eq!(cap_exhaustions(&exhausted_cap), 1);

    let corrected_cap = cap_rejected.to_owned() + &completion("slicing", "corrected");
    assert_eq!(cap_exhaustions(&corrected_cap), 0, "a corrected turn did not exhaust");

    let exhausted_stem = stem_rejected.to_owned() + &completion("slicing", "exhausted");
    assert_eq!(cap_exhaustions(&exhausted_stem), 0, "a stem split is no cap exhaustion");

    let envelope_cap = completion("slicing", "exhausted")
        + "{\n  \"error\": \"bad_request\",\n  \"message\": \"slicing failed: fit one slice \
               of 8 within the cap of 12\"\n}\n";
    assert_eq!(cap_exhaustions(&envelope_cap), 1);
}
