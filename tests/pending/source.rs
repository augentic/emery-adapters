// A `def` under a subscribing decorator — a broker's `subscriber`, a
// socket's `on` — carries the message it is subscribed to as its trigger,
// anchored at the `def`; one under `on` for a connection event (`connect`)
// is no message, so its surface carries none, and a task's name is the
// function's, so a task carries none either.
#[tokio::test]
async fn py_message_contracts() {
    let project = scratch();
    modules(
        &project,
        &[
            ("pyproject.toml", "[project]\nname = \"events\"\n"),
            ("app/__init__.py", ""),
            (
                "app/main.py",
                "import socketio\nfrom celery import Celery\nfrom faststream.kafka import \
                 KafkaBroker\n\nfrom .cancel import on_cancel\n\nsio = socketio.Server()\n\
                 broker = KafkaBroker()\ncelery = Celery()\n\n\n@sio.on(\"connect\")\ndef \
                 connected(sid, environ):\n    return None\n\n\n@sio.on(\"chat\")\ndef chat(sid, \
                 data):\n    return on_cancel(data)\n\n\n@broker.subscriber(\"orders.cancel-\
                 requested\")\ndef cancel(body):\n    return on_cancel(body)\n\n\n\
                 @celery.task\ndef nightly():\n    return None\n",
            ),
            ("app/cancel.py", "def on_cancel(data):\n    return data\n"),
        ],
    );
    let survey = inventory(
        &[
            ("connected", "app/main.py#L12-L14", "connect"),
            ("chat", "app/main.py#L17-L19", "chat"),
            ("cancel consumer", "app/main.py#L22-L24", "cancel"),
            ("nightly task", "app/main.py#L27-L29", "nightly"),
        ],
        &[],
    );
    let answer = claim("orders.cancel");

    let model = PYTHON
        .contracts(
            &project,
            "POOL = \"o-1\"\n",
            &[
                ("chat", "message", "chat", "app/main.py#L17-L19"),
                ("orders", "message", "orders.cancel-requested", "app/main.py#L22-L24"),
            ],
            ScriptedModel::answering([&survey, &answer, &answer]),
        )
        .await;

    assert_eq!(model.seen().len(), 3, "the survey, one seam over the tree, one over the value");
}

// A class attribute assigned a table — a dict, list, tuple, or set of
// literals, names, and attribute paths — is spelled with it in the `type`
// claim, its lines re-indented under the class; one assigned a call, a
// dict holding one, or an empty dict stays spelled by its first line. A
// public module-level
// name assigned a table is a `type` claim of its own, the statement whole;
// an empty one, a scalar, and a private one are none.
#[tokio::test]
async fn py_type_tables() {
    let project = scratch();
    modules(
        &project,
        &[
            ("pyproject.toml", "[project]\nname = \"zones\"\n"),
            ("src/zones/__init__.py", "from .zones import Zones\n"),
            (
                "src/zones/zones.py",
                "import os\n\nfrom client import Client\n\nDEFAULT = 7\n\n\nclass Zones:\n    \
                 BY_REGION: dict[str, int] = {\n        \"EU\": 3,\n        \"US\": 1,\n        \
                 \"APAC\": DEFAULT,  # the rest\n    }\n    origins = (51.5, -0.12)\n    client = \
                 Client(\"zones\")\n    hosts = {\"primary\": os.environ.get(\"HOST\", \
                 \"localhost\")}\n    cache: dict[str, int] = {\n        # filled at first use\n    \
                 }\n\n    @staticmethod\n    def zone(region: str) -> int:\n        \
                 return Zones.BY_REGION.get(region, DEFAULT)\n\n\nCODES: dict[str, str] = {\n    \
                 \"EU\": \"eu-west\",\n    \"US\": \"us-east\",\n}\nREGISTRY: dict[str, int] = \
                 {}\n_LOCAL = [\"eu\", \"us\"]\n",
            ),
        ],
    );
    let survey =
        inventory(&[("Zones", "src/zones/zones.py#L8-L23", "zones")], &["src/zones/__init__.py"]);
    let answered = serde_json::json!({
        "claims": [
            { "kind": "requirement", "id": "zones.zone", "statement": "Answers a region's zone." }
        ]
    })
    .to_string();
    let model = ScriptedModel::answering([&survey, &answered]);

    let evidence = PYTHON.accepted(&workspace(&project), &model).await;
    model.assert_exhausted();

    assert_eq!(
        signature(&evidence, "Zones"),
        "class Zones:\n    BY_REGION: dict[str, int] = {\n        \"EU\": 3,\n        \"US\": \
         1,\n        \"APAC\": DEFAULT,  # the rest\n    }\n    origins = (51.5, -0.12)\n    \
         client = Client(\"zones\")\n    hosts = {\"primary\": os.environ.get(\"HOST\", \
         \"localhost\")}\n    cache: dict[str, int] = {…\n    def zone(region: str) -> int: ..."
    );
    assert_eq!(declared(&evidence), ["CODES", "Zones"]);
    assert_eq!(
        signature(&evidence, "CODES"),
        "CODES: dict[str, str] = {\n    \"EU\": \"eu-west\",\n    \"US\": \"us-east\",\n}"
    );
    assert_eq!(
        table_claim(&evidence, "CODES"),
        (Some("src/zones/zones.py#L26-L29"), Some("exported table"))
    );
}

// An `__all__` declared with an annotation — `__all__: list[str] = [..]` —
// lists the module's exports as the plain form does: a public class or
// function it leaves out is the module's own, so a package's star re-export
// of the module is listed without it and no `type` claim copies it; an
// inline value's annotated list cuts its declarations the same way.
#[tokio::test]
async fn py_annotated_all() {
    let project = scratch();
    modules(
        &project,
        &[
            ("pyproject.toml", "[project]\nname = \"money\"\n"),
            ("src/money/__init__.py", "from .money import *\n"),
            (
                "src/money/money.py",
                "from dataclasses import dataclass\nfrom enum import Enum\n\n__all__: list[str] = \
                 [\"Money\", \"parse\"]\n\n\nclass Currency(str, Enum):\n    GBP = \"GBP\"\n    \
                 EUR = \"EUR\"\n\n\n@dataclass\nclass Money:\n    amount: int\n    currency: \
                 Currency\n\n    def add(self, other: \"Money\") -> \"Money\":\n        return \
                 Money(self.amount + other.amount, self.currency)\n\n\nclass Ledger:\n    entries: \
                 list = []\n\n    def post(self, money: Money) -> None:\n        \
                 self.entries.append(money)\n\n\ndef parse(text: str) -> Money:\n    return \
                 Money(int(text), \"GBP\")\n\n\ndef audit(ledger: Ledger) -> int:\n    return \
                 len(ledger.entries)\n",
            ),
        ],
    );
    let survey = inventory(
        &[
            ("Money", "src/money/money.py#L12-L18", "money"),
            ("parse", "src/money/money.py#L28-L29", "parse"),
        ],
        &["src/money/__init__.py"],
    );
    let answer = claim("parse.text");

    let model = PYTHON
        .types(
            &project,
            "__all__: list[str] = [\"Inline\"]\n\n\nclass Inline:\n    id: str\n\n\nclass \
             Local:\n    n: int\n",
            "Inline",
            &["Money"],
            ScriptedModel::answering([&survey, &answer, &answer]),
        )
        .await;

    let seen = model.seen();
    let facts = &seen[0].messages[0];
    assert!(
        facts.contains(
            "- `src/money/__init__.py` re-exports from `src/money/money.py`, where each is \
             declared: `Money` (class) L12–L18, `parse` (function) L28–L29"
        ),
        "the listed names alone are re-exported: {facts}"
    );
    for own in ["`Ledger` (class)", "`audit` (function)"] {
        assert!(!facts.contains(own), "{own} is left off the list, so the module's own: {facts}");
    }
    assert_eq!(seen.len(), 3, "the survey, one seam over the tree, one over the value");
}

// The turn lists what the modules spell as values of their own — an
// environment read with its default, or with whatever the code does to it,
// a named constant at module level or inside a function, a pattern, a
// mapping written out, listed by its head at its range when it runs over
// several lines, a class field — at its anchor, and the packages they
// import with the names bound to them; a construction, a reference to a
// value spelled elsewhere, and a function's working local are none.
#[tokio::test]
async fn py_boundaries() {
    let project = scratch();
    modules(&project, &PY_APP);
    modules(
        &project,
        &[
            (
                "app/config.py",
                "import os\nimport re\nfrom dataclasses import dataclass, field\n\nPORT = \
                 int(os.environ.get(\"PORT\", \"3000\"))\nMAX_LINES = 50\nSKU = \
                 re.compile(r\"^[A-Z]{2,4}-\\d{3,6}$\")\nAPI_TOKENS = [token for token in \
                 os.getenv(\"API_TOKENS\", \"\").split(\",\") if token]\nORDER = {\n    \"id\": \
                 \"string\",\n    \"lines\": \"number\",\n}\n\n\n@dataclass\nclass Limits:\n    \
                 page_size: int = int(os.environ.get(\"PAGE_SIZE\", \"20\"))\n    tags: list = \
                 field(default_factory=list)\n\n\ndef listen(app) -> None:\n    \
                 app.run(port=int(os.environ.get(\"PORT\", \"3000\")))\n\n\ndef settle(sleep) -> \
                 int:\n    FIVE_SEC_DELAY = 5 * 1000\n    attempts = 0\n    \
                 sleep(FIVE_SEC_DELAY)\n    return attempts\n\n\ndef accept(kind: str) -> str:\n    \
                 allowed_kinds = [\"image/jpeg\", \"image/png\"]\n    fallback = \
                 allowed_kinds[0]\n    return kind if kind in allowed_kinds else fallback\n",
            ),
            (
                "app/main.py",
                "from fastapi import FastAPI\n\nfrom .config import PORT\nfrom .routers import \
                 health, orders\n\napp = FastAPI()\nport = PORT\napp.include_router(orders.router, \
                 prefix=\"/api\")\napp.include_router(health.router)\n",
            ),
        ],
    );

    let model = PYTHON.mined(&project, &py_app_inventory(), 1).await;

    let turns = PYTHON.surveyed(&model, 1);
    for line in [
        "- `app/config.py#L5` — `PORT = int(os.environ.get(\"PORT\", \"3000\"))`",
        "- `app/config.py#L6` — `MAX_LINES = 50`",
        "- `app/config.py#L7` — `SKU = re.compile(r\"^[A-Z]{2,4}-\\d{3,6}$\")`",
        "- `app/config.py#L8` — `API_TOKENS = [token for token in os.getenv(\"API_TOKENS\", \
         \"\").split(\",\") if token]`",
        "- `app/config.py#L9-L12` — `ORDER = { \"id\": \"string\", \"lines\": \"number\", }`",
        "- `app/config.py#L17` — `Limits.page_size = int(os.environ.get(\"PAGE_SIZE\", \"20\"))`",
        "- `app/config.py#L22` — env `PORT` in `app.run(port=int(os.environ.get(\"PORT\", \
         \"3000\")))`",
        "- `app/config.py#L26` — `FIVE_SEC_DELAY = 5 * 1000`",
        "- `app/config.py#L33` — `allowed_kinds = [\"image/jpeg\", \"image/png\"]`",
        "- `fastapi` — `FastAPI`, `APIRouter` — in `app/main.py`, `app/routers/orders.py`, \
         `app/routers/health.py`",
    ] {
        assert!(turns[0].contains(line), "{line} is in the brief: {}", turns[0]);
    }
    for absent in [
        "`app = FastAPI()`",
        "`port = PORT`",
        "`attempts = 0`",
        "`fallback = allowed_kinds[0]`",
        "`Limits.tags",
    ] {
        assert!(!turns[0].contains(absent), "{absent} is no boundary: {}", turns[0]);
    }
    assert!(
        !turns[0].contains("env `API_TOKENS` in"),
        "a read a listed binding holds is not listed twice: {}",
        turns[0]
    );
}

// The turn lists the calls the modules make through a package, grouped by
// callee at their sites — a store's statement wherever the service makes
// it, through the connection the store module binds — and none of what is
// structure: the router's inclusion, the construction bound at module
// level, the connection made in a module-level declaration.
#[tokio::test]
async fn py_calls() {
    let project = scratch();
    modules(&project, &PY_APP);
    modules(
        &project,
        &[
            (
                "app/db.py",
                "import os\n\nimport psycopg\n\npool = psycopg.connect(os.environ[\"DATABASE_URL\"])\n\
                 \n\ndef replica() -> psycopg.Connection:\n    return \
                 psycopg.connect(os.environ[\"REPLICA_URL\"], autocommit=True)\n",
            ),
            (
                "app/services/orders.py",
                "from ..db import pool\n\n\nasync def create_order(body: dict) -> dict:\n    \
                 cursor = pool.execute(\"INSERT INTO orders (body) VALUES (%s) RETURNING id\", \
                 [body])\n    pool.commit()\n    return {\"id\": cursor.rowcount}\n\n\ndef \
                 find_order(order_id: str) -> dict:\n    rows = pool.execute(\"SELECT * FROM \
                 orders WHERE id = %s\", [order_id])\n    return {\"id\": rows}\n",
            ),
        ],
    );

    let model = PYTHON.mined(&project, &py_app_inventory(), 1).await;

    let turns = PYTHON.surveyed(&model, 1);
    for line in [
        "- `psycopg:pool.execute` in `app/services/orders.py` at L5, L11",
        "- `psycopg:pool.commit` in `app/services/orders.py` at L6",
        "- `psycopg:connect` in `app/db.py` at L9",
    ] {
        assert!(turns[0].contains(line), "{line}: the store's calls are listed: {}", turns[0]);
    }
    assert!(
        !turns[0].contains("`fastapi:") && !turns[0].contains("at L5, L9"),
        "inclusions, constructions, and declarations are no calls: {}",
        turns[0]
    );
}

// A FastAPI service whose one handler decides: a guard, a match, raises, an
// except, a timer, a loop, an assertion, and a conditional it returns, over
// a named constant and a store.
const PY_DECIDING: [(&str, &str); 4] = [
    ("app/__init__.py", ""),
    (
        "app/main.py",
        "from fastapi import FastAPI\n\nfrom .orders import create_order\n\napp = FastAPI()\n\
         app.add_api_route(\"/orders\", create_order, methods=[\"POST\"])\n",
    ),
    (
        "app/orders.py",
        "import asyncio\n\nfrom .db import pool\n\nRETRY_S = 0.5\n\n\nasync def \
         create_order(body: dict) -> str:\n    if not body.get(\"sku\"):\n        raise \
         ValueError(\"sku-required\")\n    match body.get(\"qty\"):\n        case 0:\n            \
         raise ValueError(\"empty\")\n        case _:\n            pass\n    try:\n        \
         pool.insert(body)\n    except KeyError:\n        await asyncio.sleep(RETRY_S)\n    while \
         body.get(\"retry\"):\n        body[\"retry\"] -= 1\n    assert pool is not None\n    \
         return \"bulk\" if body[\"qty\"] > 1 else \"single\"\n",
    ),
    ("app/db.py", "pool = \"o-1\"\n"),
];

// The survey answer over `PY_DECIDING`: the one route, at its registration.
fn py_deciding_inventory() -> String {
    inventory(&[("POST /orders", "app/main.py#L6", "orders")], &[])
}

// The points where the code decides — a guard, a match, a raise, an except,
// a timer, a loop, an assertion, a conditional — are listed at their lines
// with their text and the function they run in, so a requirement anchors
// where a behaviour starts.
#[tokio::test]
async fn py_decisions() {
    let project = scratch();
    modules(&project, &PY_DECIDING);

    let model = PYTHON.mined(&project, &py_deciding_inventory(), 1).await;

    let turns = PYTHON.surveyed(&model, 1);
    let sections: Vec<&str> = turns[0].split("\n\n").collect();
    let at = sections
        .iter()
        .position(|section| section.starts_with("Decision points"))
        .unwrap_or_else(|| panic!("the section is rendered: {}", turns[0]));
    let listed: Vec<&str> = sections[at + 1].lines().collect();
    assert_eq!(
        listed,
        [
            "- `app/orders.py#L9-L10` — `if not body.get(\"sku\")` in `create_order`",
            "- `app/orders.py#L10` — `raise ValueError(\"sku-required\")` in `create_order`",
            "- `app/orders.py#L11-L15` — `match body.get(\"qty\")` in `create_order`",
            "- `app/orders.py#L13` — `raise ValueError(\"empty\")` in `create_order`",
            "- `app/orders.py#L18-L19` — `except KeyError` in `create_order`",
            "- `app/orders.py#L19` — `asyncio.sleep(RETRY_S)` in `create_order`",
            "- `app/orders.py#L20-L21` — `while body.get(\"retry\")` in `create_order`",
            "- `app/orders.py#L22` — `assert pool is not None` in `create_order`",
            "- `app/orders.py#L23` — `\"bulk\" if body[\"qty\"] > 1 else …` in `create_order`",
        ],
        "each decision at its lines, and the bootstrap decides nothing"
    );
}

// The seam's anchors hold every `requirement` to where the code's behaviour
// starts or its result is decided — a decision, a `return`, a `def`'s head,
// a call through a package, a boundary, a surface's lines: one anchored at
// a line that only imports is the SDK's finding, a `criterion` there is
// not, the corrected answer is accepted, and the inline value is held to no
// anchor.
#[tokio::test]
async fn py_anchors() {
    let project = scratch();
    modules(&project, &PY_DECIDING);
    let guarded = serde_json::json!({
        "kind": "requirement", "id": "orders.sku-required",
        "statement": "An order without a sku is refused.", "path": "app/orders.py#L9-L10"
    });
    let returned = serde_json::json!({
        "kind": "requirement", "id": "orders.size",
        "statement": "An order of more than one unit is bulk.", "path": "app/orders.py#L23"
    });
    let routed = serde_json::json!({
        "kind": "requirement", "id": "start.route",
        "statement": "The app routes POST /orders to the handler.", "path": "app/main.py#L6"
    });
    let wired = serde_json::json!({
        "kind": "requirement", "id": "orders.pool",
        "statement": "Orders use the pool.", "path": "app/orders.py#L3"
    });
    let retry = serde_json::json!({
        "kind": "criterion", "id": "orders.retry-s",
        "criterion": "RETRY_S is half a second.", "path": "app/orders.py#L3"
    });
    let headed = serde_json::json!({
        "kind": "requirement", "id": "orders.create-order",
        "statement": "Creating an order validates the body, then answers its size.",
        "path": "app/orders.py#L8"
    });
    let strayed = serde_json::json!({
        "claims": [&guarded, &wired, &routed, &retry, &returned, &headed]
    })
    .to_string();
    let corrected =
        serde_json::json!({ "claims": [&guarded, &routed, &retry, &returned, &headed] })
            .to_string();
    let survey = py_deciding_inventory();
    let inline = answer();

    let model = PYTHON
        .run(&project, ScriptedModel::answering([&survey, &strayed, &corrected, &inline]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "the survey, two rounds for the one seam, one for the inline value");
    let exchanges = checked(&model);
    let correction = exchanges[0].outcome.as_ref().expect_err("the wired anchor is refused");
    assert!(
        correction.contains("claim 1: path `app/orders.py#L3`"),
        "the finding names the claim at the import: {correction}"
    );
    for held in ["claim 0:", "claim 2:", "claim 3:", "claim 4:", "claim 5:"] {
        assert!(!correction.contains(held), "{held} is at an anchor or not held: {correction}");
    }
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the corrected answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "the inline value is held to no anchor");
}

// A step a function takes into the tree is a `requirement`'s anchor however
// the code reaches the instance it steps on: a call awaited, made for its
// effect alone, or made for a result it binds on a local a tree class
// constructs, or on a parameter typed by one, as on `self` or a module
// import; the construction the local holds only wires, and is refused. A
// local a `with` binds is traced through its context expression as an
// assigned one is through its value, so a call on the cursor a pool's
// connection opened is a call through the pool's package.
#[tokio::test]
async fn py_steps() {
    let project = scratch();
    modules(
        &project,
        &[
            PY_DECIDING[0],
            PY_DECIDING[1],
            (
                "app/orders.py",
                "import os\n\nfrom psycopg_pool import ConnectionPool\n\nfrom .mailer import \
                 Mailer\nfrom .repository import OrdersRepository\n\npool = \
                 ConnectionPool(os.environ[\"DATABASE_URL\"])\n\n\nasync def create_order(body: \
                 dict) -> dict:\n    repo = OrdersRepository()\n    order_id = await \
                 repo.insert(body[\"sku\"])\n    repo.flush()\n    total = \
                 repo.total(order_id)\n    with pool.connection() as conn, conn.cursor() as \
                 cur:\n        cur.execute(\"INSERT INTO orders (id) VALUES (%s)\", \
                 [order_id])\n    await notify(Mailer(), order_id)\n    return {\"id\": order_id, \
                 \"total\": total}\n\n\nasync def notify(mailer: Mailer, order_id: str) -> \
                 None:\n    await mailer.send(order_id)\n",
            ),
            (
                "app/repository.py",
                "class OrdersRepository:\n    async def insert(self, sku: str) -> str:\n        \
                 return sku\n\n    def flush(self) -> None:\n        pass\n\n    def total(self, \
                 order_id: str) -> int:\n        return len(order_id)\n",
            ),
            (
                "app/mailer.py",
                "class Mailer:\n    async def send(self, order_id: str) -> None:\n        pass\n",
            ),
        ],
    );
    let inserted = serde_json::json!({
        "kind": "requirement", "id": "orders.insert",
        "statement": "An order is inserted by its sku.", "path": "app/orders.py#L13"
    });
    let flushed = serde_json::json!({
        "kind": "requirement", "id": "orders.flush",
        "statement": "The repository is flushed after the insert.", "path": "app/orders.py#L14"
    });
    let totalled = serde_json::json!({
        "kind": "requirement", "id": "orders.total",
        "statement": "The order's total is read from the repository.", "path": "app/orders.py#L15"
    });
    let executed = serde_json::json!({
        "kind": "requirement", "id": "orders.record",
        "statement": "The order is recorded in the store.", "path": "app/orders.py#L17"
    });
    let sent = serde_json::json!({
        "kind": "requirement", "id": "orders.notify",
        "statement": "The order's id is mailed.", "path": "app/orders.py#L23"
    });
    let constructed = serde_json::json!({
        "kind": "requirement", "id": "orders.repository",
        "statement": "Orders use a repository.", "path": "app/orders.py#L12"
    });
    let strayed = serde_json::json!({
        "claims": [&inserted, &constructed, &flushed, &totalled, &executed, &sent]
    })
    .to_string();
    let corrected =
        serde_json::json!({ "claims": [&inserted, &flushed, &totalled, &executed, &sent] })
            .to_string();
    let survey = py_deciding_inventory();
    let inline = answer();

    let model = PYTHON
        .run(&project, ScriptedModel::answering([&survey, &strayed, &corrected, &inline]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "the survey, two rounds for the one seam, one for the inline value");
    let turn = &seen[1].messages[0];
    assert!(
        turn.contains("- `psycopg_pool:ConnectionPool.execute` in `app/orders.py` at L17"),
        "the cursor's call is listed under the pool's package: {turn}"
    );
    let exchanges = checked(&model);
    let correction = exchanges[0].outcome.as_ref().expect_err("the construction is refused");
    assert!(
        correction.contains("claim 1: path `app/orders.py#L12`"),
        "the finding names the claim at the construction: {correction}"
    );
    for held in ["claim 0:", "claim 2:", "claim 3:", "claim 4:", "claim 5:"] {
        assert!(!correction.contains(held), "{held} is at a step into the tree: {correction}");
    }
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the corrected answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "the inline value is held to no anchor");
}

// What a class declares is decided at its fields, whatever initialises them
// — a view's `permission_classes` names its guards — so a field is an
// anchor; a decorated `def` is anchored through its `def` line, not at its
// decorator alone; and a call for its effect on a local a member of the
// class made (`serializer = self.InputSerializer(..)`, then
// `serializer.is_valid(..)`) is a step into the tree, while the construction
// that made it only wires.
#[tokio::test]
async fn py_class_anchors() {
    let project = scratch();
    modules(
        &project,
        &[
            ("manage.py", "import sys\n\nif __name__ == \"__main__\":\n    sys.exit(0)\n"),
            ("app/__init__.py", ""),
            (
                "app/urls.py",
                "from django.urls import path\n\nfrom . import views\n\nurlpatterns = \
                 [\n    path(\"users/\", views.UserCreateApi.as_view()),\n]\n",
            ),
            (
                "app/views.py",
                "from django.db import transaction\nfrom rest_framework import \
                 serializers\nfrom rest_framework.permissions import IsAuthenticated\nfrom \
                 rest_framework.response import Response\nfrom rest_framework.views import \
                 APIView\n\nfrom .services import user_create\n\n\nclass ApiAuthMixin:\n    \
                 permission_classes = (IsAuthenticated,)\n\n\nclass UserCreateApi(ApiAuthMixin, \
                 APIView):\n    class InputSerializer(serializers.Serializer):\n        email = \
                 serializers.CharField()\n\n    def post(self, request):\n        serializer = \
                 self.InputSerializer(data=request.data)\n        \
                 serializer.is_valid(raise_exception=True)\n        user = \
                 user_create(**serializer.validated_data)\n        return Response({\"id\": \
                 user.id})\n\n\n@transaction.atomic\ndef user_rename(\n    user_id: int,\n    \
                 name: str,\n) -> None:\n    pass\n",
            ),
            ("app/services.py", "def user_create(**data):\n    return data\n"),
        ],
    );
    let guarded = serde_json::json!({
        "kind": "requirement", "id": "users.authenticated",
        "statement": "Creating a user requires an authenticated caller.",
        "path": "app/views.py#L11"
    });
    let validated = serde_json::json!({
        "kind": "requirement", "id": "users.create.body",
        "statement": "A body that fails the input serializer is refused.",
        "path": "app/views.py#L20"
    });
    let headed = serde_json::json!({
        "kind": "requirement", "id": "users.rename",
        "statement": "A rename runs in one transaction.", "path": "app/views.py#L26-L29"
    });
    let constructed = serde_json::json!({
        "kind": "requirement", "id": "users.create.serializer",
        "statement": "Creating a user builds the input serializer.", "path": "app/views.py#L19"
    });
    let strayed =
        serde_json::json!({ "claims": [&guarded, &constructed, &validated, &headed] }).to_string();
    let corrected = serde_json::json!({ "claims": [&guarded, &validated, &headed] }).to_string();
    let survey = inventory(&[("POST /users/", "app/urls.py#L6", "users")], &[]);
    let inline = answer();

    let model = PYTHON
        .run(&project, ScriptedModel::answering([&survey, &strayed, &corrected, &inline]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "the survey, two rounds for the one seam, one for the inline value");
    let exchanges = checked(&model);
    let correction = exchanges[0].outcome.as_ref().expect_err("the construction is refused");
    assert!(
        correction.contains("claim 1: path `app/views.py#L19`"),
        "the finding names the claim at the construction: {correction}"
    );
    for held in ["claim 0:", "claim 2:", "claim 3:"] {
        assert!(!correction.contains(held), "{held} is at a declared anchor: {correction}");
    }
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the corrected answer is accepted");
    assert_eq!(exchanges[2].outcome, Ok(String::new()), "the inline value is held to no anchor");
}

// The tree's own tests are read for what they state: each test by its
// docstring or its name read as words, under its class, a parametrized one
// over several values, each scenario under its feature, listed at its line
// in the seam whose modules the test imports — a feature through the step
// modules beside it, a test importing no module of the tree in every seam
// — and the test file itself follows the seam's modules, inlined or listed as
// they are; a skipped test states nothing.
#[tokio::test]
async fn py_stated_tests() {
    let project = scratch();
    modules(&project, &PY_APP);
    py_bulk(&project, "app/db.py", "pool = \"o-1\"\n");
    modules(
        &project,
        &[
            (
                "tests/test_orders.py",
                "import pytest\n\nfrom app.services.orders import create_order\n\n\ndef \
                 test_creates_an_order_from_the_body():\n    assert create_order\n\n\n\
                 @pytest.mark.skip\ndef test_rejects_an_empty_body():\n    pass\n\n\nclass \
                 TestMoney:\n    def test_adds(self):\n        \"\"\"Adds two amounts of one \
                 currency.\"\"\"\n        assert True\n\n\n@pytest.mark.parametrize(\"qty\", [1, \
                 2])\ndef test_accepts_quantities(qty):\n    assert qty\n",
            ),
            ("tests/test_health.py", "def test_answers_ok():\n    assert True\n"),
            (
                "features/orders.feature",
                "Feature: Orders\n  Scenario: An order is created\n    Given a body\n",
            ),
            (
                "features/steps/orders_steps.py",
                "from app.db import pool\n\n\ndef given_a_body():\n    return pool\n",
            ),
        ],
    );
    let survey = py_app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = PYTHON
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &neutral, &answer]))
        .await;

    let turns = PYTHON.surveyed(&model, 3);
    let orders = turn_for(&turns, "POST /api/orders");
    for stated in [
        "- `tests/test_orders.py#L6` — creates an order from the body",
        "- `tests/test_orders.py#L16` — Money › Adds two amounts of one currency.",
        "- `tests/test_orders.py#L21` — accepts quantities (over several values)",
        "- `features/orders.feature#L2` — Orders › An order is created",
        "- `tests/test_health.py#L1` — answers ok",
    ] {
        assert!(orders.contains(stated), "{stated} is stated: {orders}");
    }
    assert!(!orders.contains("rejects an empty body"), "a skipped test states nothing: {orders}");
    assert!(
        orders.contains("- `tests/test_orders.py`"),
        "listed after the store past the budget: {orders}"
    );
    assert!(!orders.contains("orders_steps.py"), "a step module states nothing: {orders}");
    let start = turn_for(&turns, "start");
    assert!(start.contains("- `tests/test_health.py#L1` — answers ok"), "{start}");
    assert!(
        !start.contains("tests/test_orders.py"),
        "the orders test imports no module of `start`: {start}"
    );
    assert!(!start.contains("orders.feature"), "{start}");
    inlined(start, &["app/main.py", "app/routers/orders.py", "tests/test_health.py"], &[]);
}

// An import under `if TYPE_CHECKING:` is a declaration's: the module it
// names is reached by no seam, counts as nothing the resolver could not
// follow, and the guard itself is no decision.
#[tokio::test]
async fn py_type_checking() {
    let project = scratch();
    modules(&project, &PY_APP);
    py_bulk(&project, "app/db.py", "pool = \"o-1\"\n");
    modules(
        &project,
        &[
            (
                "app/services/orders.py",
                "from __future__ import annotations\n\nfrom typing import TYPE_CHECKING\n\nfrom \
                 ..db import pool\n\nif TYPE_CHECKING:\n    from ..audit import \
                 Auditor\n\n\nasync def create_order(body: dict, auditor: Auditor | None = None) \
                 -> dict:\n    return {\"id\": pool, \"body\": body}\n\n\ndef find_order(order_id: \
                 str) -> dict:\n    return {\"id\": order_id, \"pool\": pool}\n",
            ),
            ("app/audit.py", "class Auditor:\n    pass\n"),
        ],
    );
    let survey = py_app_inventory();
    let neutral = decision();
    let extract = answer();

    let model = PYTHON
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &neutral, &extract]))
        .await;

    let turns = PYTHON.surveyed(&model, 3);
    let orders = turn_for(&turns, "POST /api/orders");
    inlined(orders, &["app/routers/orders.py", "app/services/orders.py"], &["app/audit.py"]);
    assert!(orders.contains("- `app/db.py`"), "the store is reached: {orders}");
    assert!(!orders.contains("could not follow"), "a typing import is followed nowhere: {orders}");
    assert!(!orders.contains("TYPE_CHECKING`"), "the guard decides nothing: {orders}");

    {
        let project = scratch();
        modules(
            &project,
            &[
                ("app/__init__.py", ""),
                (
                    "app/main.py",
                    "from fastapi import FastAPI\n\nfrom .routers import orders\n\napp = \
                         FastAPI()\napp.include_router(orders.router, prefix=\"/api\")\n",
                ),
                ("app/routers/__init__.py", ""),
                (
                    "app/routers/orders.py",
                    "from fastapi import APIRouter\n\nfrom ..store import pool\n\nrouter = \
                         APIRouter(prefix=\"/orders\")\n\n\n@router.get(\"/{order_id}\")\nasync def \
                         get(order_id: str) -> dict:\n    return {\"id\": order_id, \"pool\": pool}\n",
                ),
                ("app/audit.py", "class Auditor:\n    pass\n"),
            ],
        );
        py_bulk(
            &project,
            "app/store/__init__.py",
            "from typing import TYPE_CHECKING\n\nif TYPE_CHECKING:\n    from ..audit import *\n\npool \
                 = \"o-1\"\n",
        );
        let survey = inventory(
            &[("GET /api/orders/{order_id}", "app/routers/orders.py#L8-L10", "orders")],
            &[],
        );
        let neutral = decision();
        let extract = answer();

        let model = PYTHON
            .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &extract]))
            .await;

        let turns = PYTHON.surveyed(&model, 2);
        let orders = turn_for(&turns, "GET /api/orders/{order_id}");
        inlined(orders, &["app/routers/orders.py"], &["app/audit.py"]);
        assert!(orders.contains("- `app/store/__init__.py`"), "the store is reached: {orders}");
        assert!(
            !orders.contains("could not follow"),
            "a typing import is followed nowhere: {orders}"
        );
        let start = turn_for(&turns, "start");
        assert!(!start.contains("app/audit.py"), "nothing of `start` reaches it either: {start}");
    }
}

// A relative import whose module shares a typing module's name — `from
// .types import Status`, as `.enum`, `.abc`, or `.dataclasses` would — is the
// tree's own module, not the standard library's: the seam reaches it past
// the budget, and its declaration is a parser `type` claim.
#[tokio::test]
async fn py_relative_typing() {
    let project = scratch();
    modules(&project, &PY_APP);
    py_bulk(&project, "app/db.py", "pool = \"o-1\"\n");
    modules(
        &project,
        &[
            (
                "app/services/orders.py",
                "from ..db import pool\nfrom .types import Status\n\n\nasync def \
                 create_order(body: dict, status: Status = \"new\") -> dict:\n    return {\"id\": \
                 pool, \"body\": body, \"status\": status}\n\n\ndef find_order(order_id: str) -> \
                 dict:\n    return {\"id\": order_id, \"pool\": pool}\n",
            ),
            (
                "app/services/types.py",
                "from typing import Literal\n\nStatus = Literal[\"new\", \"paid\"]\n",
            ),
        ],
    );
    let survey = py_app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = PYTHON
        .types(
            &project,
            "class Inline:\n    id: str\n",
            "Inline",
            &["Status"],
            ScriptedModel::answering([&survey, &neutral, &neutral, &neutral, &answer]),
        )
        .await;

    let turns = PYTHON.surveyed(&model, 3);
    let orders = turn_for(&turns, "POST /api/orders");
    assert!(
        orders.contains(
            "; id `orders.post`; reaches `app/services/orders.py`, `app/db.py`, \
             `app/services/types.py`."
        ),
        "{orders}"
    );
    inlined(orders, &["app/routers/orders.py", "app/services/orders.py"], &[]);
    assert!(orders.contains("- `app/services/types.py`"), "the module is listed: {orders}");
    assert!(!orders.contains("could not follow"), "the import is followed: {orders}");
}

// The service imports a module the tree does not hold and loads another by
// a name spelling no package, so its seam cannot know what it reaches: the
// rest of the importing module's package follows the closure — nothing,
// since `app/services/` holds the service alone, so the entry is not listed
// — and the brief says what could not be followed and nothing of a list
// that does not run on. The bootstrap's seam, whose modules import nothing
// unresolved, is not widened. Within the budget every module is inlined
// already — the package `__init__.py` files no closure holds among them —
// so the brief says only what could not be followed there too.
#[tokio::test]
async fn py_unresolved() {
    const ORDERS: &str = "import importlib\n\nfrom ..db import pool\nfrom .generated import \
                          seed\n\n\nasync def create_order(body: dict) -> dict:\n    return \
                          {\"id\": pool, \"body\": body, \"seed\": seed}\n\n\ndef \
                          load_plugin(name: str):\n    return \
                          importlib.import_module(name)\n\n\ndef find_order(order_id: str) -> \
                          dict:\n    return {\"id\": order_id, \"pool\": pool}\n";
    const UNFOLLOWED: &str = "The caller could not follow every import: `.generated` from \
                              `app/services/orders.py` names no module of the tree; \
                              `app/services/orders.py` loads a module by a computed name at L12. \
                              What these name is in none of the lists above.";
    let project = scratch();
    modules(&project, &PY_APP);
    project.write("app/services/orders.py", ORDERS);
    py_bulk(&project, "app/db.py", "pool = \"o-1\"\n");
    let survey = py_app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = PYTHON
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &neutral, &answer]))
        .await;

    let turns = PYTHON.surveyed(&model, 3);
    let orders = turn_for(&turns, "POST /api/orders");
    inlined(orders, &["app/routers/orders.py", "app/services/orders.py"], &["app/main.py"]);
    assert!(orders.contains("- `app/db.py`\n"), "the store past the budget is listed: {orders}");
    assert!(
        orders.contains(&format!("{UNFOLLOWED}\n")),
        "the brief says what could not be followed and nothing of a list that does not run on: \
         {orders}"
    );
    assert!(!orders.contains("after the closure"), "the package holds nothing more: {orders}");
    let start = turn_for(&turns, "start");
    inlined(start, &["app/main.py", "app/routers/orders.py"], &["app/services/orders.py"]);
    assert!(!start.contains("could not follow"), "nothing of `start` is unresolved: {start}");

    // within the budget
    let project = scratch();
    modules(&project, &PY_APP);
    project.write("app/services/orders.py", ORDERS);

    let model = PYTHON.mined(&project, &py_app_inventory(), 1).await;

    let turns = PYTHON.surveyed(&model, 1);
    inlined(&turns[0], &["app/main.py", "app/routers/orders.py", "app/services/orders.py"], &[]);
    assert!(turns[0].contains(UNFOLLOWED), "{}", turns[0]);
    assert!(!turns[0].contains("after the closure"), "nothing was widened: {}", turns[0]);
}

// The survey over the committed `click-jobs` fixture — the tree the eval of
// that name runs over, answered as the eval expects it: within the budget,
// so one seam inlines every module; the bootstrap the manifest's console script
// names, four commands under the group, a schedule registered inside a
// function, and two tasks under a package's decorator. The code reads each
// anchor for what declares there — the command's literal, the task's dotted
// name by its first segment — and the seed script no surface reaches is
// inlined with the rest.
#[tokio::test]
async fn py_click_jobs() {
    let project = scratch();
    fixture(&project, "click-jobs");
    let survey = inventory(
        &[
            ("import command", "src/ledger/cli.py#L22-L30", "import"),
            ("reconcile command", "src/ledger/cli.py#L33-L53", "reconcile"),
            ("nightly command", "src/ledger/cli.py#L56-L59", "nightly"),
            ("serve command", "src/ledger/cli.py#L62-L80", "serve"),
            ("nightly schedule", "src/ledger/jobs/nightly.py#L35", "nightly"),
            ("invoices.remind task", "src/ledger/workers/invoices.py#L12-L34", "invoices"),
            ("invoices.void task", "src/ledger/workers/invoices.py#L37-L40", "invoices"),
        ],
        &["scripts/seed.py"],
    );
    let neutral = decision();
    let answer = answer();

    let model = PYTHON.run(&project, ScriptedModel::answering([&survey, &neutral, &answer])).await;

    let turns = PYTHON.surveyed(&model, 1);
    assert_eq!(
        surfaces(&turns[0]),
        [
            ("start", "src/ledger/cli.py", "start"),
            ("import command", "src/ledger/cli.py", "import"),
            ("reconcile command", "src/ledger/cli.py", "reconcile"),
            ("nightly command", "src/ledger/cli.py", "nightly"),
            ("serve command", "src/ledger/cli.py", "serve"),
            ("nightly schedule", "src/ledger/jobs/nightly.py", "nightly"),
            ("invoices.remind task", "src/ledger/workers/invoices.py", "invoices"),
            ("invoices.void task", "src/ledger/workers/invoices.py", "invoices"),
        ]
    );
    for note in [
        "the process bootstrap, run by the console script `ledger`, which calls `cli()`: ",
        "; id `start`; reaches `src/ledger/lib/db.py`, `src/ledger/config.py`, \
         `src/ledger/jobs/nightly.py`, `src/ledger/queues.py`, `src/ledger/services/importer.py`, \
         `src/ledger/services/reconcile.py`, `src/ledger/workers/invoices.py`, \
         `src/ledger/lib/csv.py`.",
        "def `import_command` L22–L30; under `@cli.command(\"import\")`; through `click`; id \
         `import`; reaches `src/ledger/services/importer.py`, `src/ledger/config.py`, \
         `src/ledger/jobs/nightly.py`, `src/ledger/lib/db.py`, `src/ledger/queues.py`, \
         `src/ledger/services/reconcile.py`, `src/ledger/lib/csv.py`, \
         `src/ledger/workers/invoices.py`.",
        "def `serve` L62–L80; under `@cli.command(\"serve\")`; through `click`; id `serve`;",
        "def `nightly_command` L56–L59; under `@cli.command(\"nightly\")`; through `click`; id \
         `nightly.nightly-command`;",
        "registered L35 in `schedule`; through `apscheduler`; id `nightly.add-job`; reaches \
         `src/ledger/config.py`, `src/ledger/lib/db.py`, `src/ledger/services/reconcile.py`, \
         `src/ledger/workers/invoices.py`, `src/ledger/queues.py`.",
        "def `send_reminder` L12–L34; under `@app.task(\"invoices.remind\")`; through `celery`; \
         id `invoices.remind`; reaches `src/ledger/queues.py`, `src/ledger/config.py`, \
         `src/ledger/lib/db.py`.",
        "def `void_invoice` L37–L40; under `@app.task(\"invoices.void\")`; through `celery`; id \
         `invoices.void`;",
    ] {
        assert!(turns[0].contains(note), "{note} is in the brief: {}", turns[0]);
    }
    inlined(
        &turns[0],
        &[
            "src/ledger/cli.py",
            "src/ledger/config.py",
            "src/ledger/jobs/nightly.py",
            "src/ledger/lib/db.py",
            "src/ledger/queues.py",
            "src/ledger/services/importer.py",
            "src/ledger/services/reconcile.py",
            "src/ledger/workers/invoices.py",
            "src/ledger/lib/csv.py",
            "scripts/seed.py",
        ],
        &["pyproject.toml"],
    );
    for stated in [
        "- `tests/test_csv.py#L8` — parses a well formed row",
        "- `tests/test_csv.py#L26` — rejects a zero or non numeric amount (over several values)",
        "- `tests/test_reconcile.py#L14` — SameMovement › An entry matches a movement on account \
         and date when the amounts are within the tolerance.",
    ] {
        assert!(turns[0].contains(stated), "{stated} is stated: {}", turns[0]);
    }
}

// The `fastapi-routers` bootstrap's closure in the order the survey inlines it:
// the entry, then what it imports breadth-first — the three routers it
// includes reached and stopped at, the shipping client one of them constructs
// at load followed into the postcode table, which is where the SDK's budget
// runs out, so the table is listed rather than inlined.
const FASTAPI_START: [&str; 9] = [
    "app/main.py",
    "app/settings.py",
    "app/cache.py",
    "app/routers/orders.py",
    "app/lib/errors.py",
    "app/routers/health.py",
    "app/routers/customers.py",
    "app/services/shipping.py",
    "app/data/postcodes.py",
];
const FASTAPI_START_INLINED: usize = 8;

// The `orders` router's closure, from its entry; the rates table is inlined
// after `pricing.py`, which names it, the table ends the inlined run, and the
// two models after it are listed with the tests.
const FASTAPI_ORDERS: [&str; 19] = [
    "app/routers/orders.py",
    "app/schemas/orders.py",
    "app/settings.py",
    "app/services/orders.py",
    "app/deps.py",
    "app/repositories/catalogue.py",
    "app/repositories/customers.py",
    "app/repositories/orders.py",
    "app/services/customers.py",
    "app/services/shipping.py",
    "app/cache.py",
    "app/lib/errors.py",
    "app/models/__init__.py",
    "app/services/pricing.py",
    "app/db.py",
    "app/schemas/customers.py",
    "app/data/postcodes.py",
    "app/models/customer.py",
    "app/models/order.py",
];
const FASTAPI_ORDERS_INLINED: usize = 16;

// The `customers` router's closure, from its entry.
const FASTAPI_CUSTOMERS: [&str; 12] = [
    "app/routers/customers.py",
    "app/schemas/customers.py",
    "app/services/customers.py",
    "app/deps.py",
    "app/repositories/customers.py",
    "app/cache.py",
    "app/lib/errors.py",
    "app/models/__init__.py",
    "app/settings.py",
    "app/db.py",
    "app/models/customer.py",
    "app/models/order.py",
];

// The `health` router's closure, from its entry.
const FASTAPI_HEALTH: [&str; 4] =
    ["app/routers/health.py", "app/cache.py", "app/db.py", "app/settings.py"];

// The surfaces the survey names in `fastapi-routers`, each at its decorated
// `def`, under the stem its router's prefix spells.
const FASTAPI_SURFACES: [(&str, &str, &str); 10] = [
    ("GET /api/v1/orders", "app/routers/orders.py#L40-L49", "orders"),
    ("POST /api/v1/orders", "app/routers/orders.py#L52-L56", "orders"),
    ("GET /api/v1/orders/{order_id}", "app/routers/orders.py#L59-L61", "orders"),
    ("PUT /api/v1/orders/{order_id}/lines", "app/routers/orders.py#L64-L66", "orders"),
    ("POST /api/v1/orders/{order_id}/transitions", "app/routers/orders.py#L69-L71", "orders"),
    ("POST /api/v1/customers", "app/routers/customers.py#L26-L30", "customers"),
    ("GET /api/v1/customers/{customer_id}", "app/routers/customers.py#L33-L35", "customers"),
    (
        "POST /api/v1/customers/{customer_id}/tier/{tier}",
        "app/routers/customers.py#L38-L40",
        "customers",
    ),
    ("GET /health", "app/routers/health.py#L10-L15", "health"),
    ("GET /health/ready", "app/routers/health.py#L18-L20", "health"),
];

// The surface lines a seam under `stem` is told, from the survey's answer.
fn fastapi_named(stem: &str) -> Vec<(&str, &str, &str)> {
    FASTAPI_SURFACES
        .iter()
        .filter(|(_, _, own)| *own == stem)
        .map(|(name, anchor, own)| {
            (*name, anchor.split_once('#').map_or(*anchor, |(p, _)| p), *own)
        })
        .collect()
}

// `; id <id>; reaches <closure past the entry>.` as a surface line ends.
fn reaches(id: &str, closure: &[&str]) -> String {
    let reached: Vec<String> = closure[1..].iter().map(|path| format!("`{path}`")).collect();
    format!("; id `{id}`; reaches {}.", reached.join(", "))
}

// The leading `inlined_count` files of a closure are inlined whole and the
// rest listed.
fn inlined_then_listed(turn: &str, closure: &[&str], inlined_count: usize, refused: &[&str]) {
    inlined(turn, &closure[..inlined_count], refused);
    for listed in &closure[inlined_count..] {
        assert!(turn.contains(&format!("- `{listed}`\n")), "`{listed}` is listed: {turn}");
        assert!(!turn.contains(&format!("### `{listed}`")), "`{listed}` is not inlined: {turn}");
    }
}

// A router's seam in `fastapi-routers`: its surfaces alone, the first's line
// whole — its `def`, its decorator, its package, and its closure — the ids
// the others are told apart by, and its closure inlined from its entry for as
// long as the budget holds, with nothing of the rest of the tree.
fn fastapi_router(
    turn: &str, stem: &str, first: &str, ids: &[&str], closure: &[&str], inlined_count: usize,
    refused: &[&str],
) {
    assert_eq!(surfaces(turn), fastapi_named(stem));
    let line = format!("{first}{}", reaches(ids[0], closure));
    assert!(turn.contains(&line), "{line} is in the brief: {turn}");
    for id in &ids[1..] {
        assert!(turn.contains(&format!("id `{id}`;")), "`{id}` is in the brief: {turn}");
    }
    inlined_then_listed(turn, closure, inlined_count, refused);
}

// The second committed fixture pin: a FastAPI service past the inline budget,
// cut one seam per stem — the bootstrap's closure stopping at every router's
// module and reaching what each constructs at load, each router's seam
// inlining the union of its surfaces' closures with the entry first, the
// `.json` the pricing module reads by a computed path named after them, and a
// table too large to inline ending the inlined run where it falls. Every
// route's stem is the code's, read from its router's prefix under the
// include's, and each is told apart by its verb and the path past the
// resource.
#[tokio::test]
async fn py_fastapi_routers() {
    let project = scratch();
    fixture(&project, "fastapi-routers");
    let survey = inventory(&FASTAPI_SURFACES, &[]);
    let neutral = decision();
    let answer = answer();

    let model = PYTHON
        .run(
            &project,
            ScriptedModel::answering([&survey, &neutral, &neutral, &neutral, &neutral, &answer]),
        )
        .await;

    let turns = PYTHON.surveyed(&model, 4);
    let start = turn_for(&turns, "start");
    assert_eq!(surfaces(start), [("start", "app/main.py", "start")]);
    assert!(
        start.contains(
            "the process bootstrap, run by the console script `shopapi`, which calls `serve()`: "
        ),
        "the bootstrap is the console script: {start}"
    );
    assert!(
        start.contains(&reaches("start", &FASTAPI_START)),
        "the bootstrap stops at each router and reaches what it constructs: {start}"
    );
    inlined_then_listed(
        start,
        &FASTAPI_START,
        FASTAPI_START_INLINED,
        &["app/services/orders.py", "app/repositories/", "app/schemas/", "pyproject.toml"],
    );

    let orders = turn_for(&turns, "GET /api/v1/orders");
    fastapi_router(
        orders,
        "orders",
        "def `list_orders` L40–L49; under `@router.get(\"\")`; through `fastapi`",
        &[
            "orders.get",
            "orders.post",
            "orders.get-order-id",
            "orders.put-order-id-lines",
            "orders.post-order-id-transitions",
        ],
        &FASTAPI_ORDERS,
        FASTAPI_ORDERS_INLINED,
        &["app/main.py", "app/routers/health.py", "app/routers/customers.py", "pyproject.toml"],
    );
    for note in [
        "def `get_order` L59–L61; under `@router.get(\"/{order_id}\")`; through `fastapi`; id \
         `orders.get-order-id`;",
        "- `app/data/rates.json` — named by `app/services/pricing.py`",
        "- `tests/test_orders.py#L48` — a cancellation needs a reason",
        "- `tests/test_pricing.py#L30` — totals sum the parts (over several values)",
    ] {
        assert!(orders.contains(note), "{note} is in the brief: {orders}");
    }
    let pricing = orders.find("### `app/services/pricing.py`").expect("the reader is inlined");
    let rates = orders.find("### `app/data/rates.json` (10 lines)").expect("the table is inlined");
    let after = orders.find("### `app/db.py`").expect("the module after the reader is inlined");
    assert!(pricing < rates && rates < after, "the table is inlined after its reader: {orders}");
    assert!(!orders.contains("- `app/data/rates.json`\n"), "the data file is inlined: {orders}");

    fastapi_router(
        turn_for(&turns, "POST /api/v1/customers"),
        "customers",
        "def `register` L26–L30; under `@router.post(\"\")`; through `fastapi`",
        &["customers.post", "customers.get-customer-id", "customers.post-customer-id-tier-tier"],
        &FASTAPI_CUSTOMERS,
        FASTAPI_CUSTOMERS.len(),
        &["app/main.py", "app/services/orders.py", "app/routers/orders.py", "app/data/"],
    );

    let health = turn_for(&turns, "GET /health");
    fastapi_router(
        health,
        "health",
        "def `live` L10–L15; under `@router.get(\"\")`; through `fastapi`",
        &["health.get", "health.get-ready"],
        &FASTAPI_HEALTH,
        FASTAPI_HEALTH.len(),
        &["app/main.py", "app/routers/orders.py", "app/services/", "tests/test_orders.py"],
    );
    // a test with no import into the tree is stated to every seam; one whose
    // imports resolve into a seam's files is stated there alone
    inlined(health, &["tests/test_api.py"], &[]);
}

// A module loaded by a literal dotted name is followed into the closure as
// an import is; one loaded by a computed name, or found by walking a
// package, cannot be, so the seam is widened to the package the load
// spells — the f-string's dotted lead, the package whose `__path__` is
// walked — and the brief names that package where the load is spelled,
// every import of it followed; a module beside the loader is not inlined for
// a load spelling another package.
#[tokio::test]
async fn py_dynamic() {
    let project = scratch();
    modules(&project, &PY_APP);
    modules(
        &project,
        &[
            (
                "app/services/orders.py",
                "import importlib\nimport pkgutil\n\nfrom ..db import pool\nfrom .. import \
                 plugins\n\nrural = importlib.import_module(\"app.plugins.rural\")\n\n\ndef \
                 load_all() -> list:\n    found = pkgutil.iter_modules(plugins.__path__)\n    \
                 return [importlib.import_module(f\"app.plugins.{m.name}\") for m in \
                 found]\n\n\nasync def create_order(body: dict) -> dict:\n    return {\"id\": \
                 pool, \"body\": body, \"zone\": rural.ZONE}\n\n\ndef find_order(order_id: str) \
                 -> dict:\n    return {\"id\": order_id, \"pool\": pool}\n",
            ),
            ("app/plugins/__init__.py", ""),
            ("app/plugins/rural.py", "ZONE = 650\n"),
            ("app/plugins/urban.py", "ZONE = 0\n"),
        ],
    );
    py_bulk(&project, "app/db.py", "pool = \"o-1\"\n");
    let survey = py_app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = PYTHON
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &neutral, &answer]))
        .await;

    let turns = PYTHON.surveyed(&model, 3);
    let orders = turn_for(&turns, "POST /api/orders");
    assert!(
        orders.contains(
            "; id `orders.post`; reaches `app/services/orders.py`, `app/db.py`, \
             `app/plugins/__init__.py`, `app/plugins/rural.py`."
        ),
        "the literal load is followed: {orders}"
    );
    let rural = orders.find("- `app/plugins/rural.py`\n").expect("the closure is listed");
    let urban = orders.find("- `app/plugins/urban.py`\n").expect("the rest of the package follows");
    assert!(rural < urban, "the rest of the package is listed after the closure: {orders}");
    assert!(
        !orders.contains("- `app/main.py`\n"),
        "a module beside the loader is not inlined for a load spelling another package: {orders}"
    );
    assert!(
        orders.contains(
            "The caller could not follow every import: `app/services/orders.py` loads a module of \
             `app/plugins` by a computed name at L11, L12. What these name is in none of the \
             lists above. The modules after the closure are the rest of `app/plugins`, placed so \
             what these name is still within reach; read them for that alone."
        ),
        "the brief names the package the loads spell: {orders}"
    );
    assert!(!orders.contains("names no module"), "every import was followed: {orders}");
    let start = turn_for(&turns, "start");
    assert!(!start.contains("could not follow"), "nothing of `start` is dynamic: {start}");
}

// A production module importing a test helper the keep set aside is
// followed to a module the survey skips, not to nothing: the seam is not
// widened for it, the brief says nothing could not be followed, and the
// helper is inlined among neither the modules nor the stated tests.
#[tokio::test]
async fn py_skipped_import() {
    let project = scratch();
    modules(&project, &PY_APP);
    project.write(
        "app/services/orders.py",
        "from tests.factories import order_body\n\nfrom ..db import pool\n\n\nasync def \
         create_order(body: dict) -> dict:\n    return {\"id\": pool, \"body\": body or \
         order_body()}\n\n\ndef find_order(order_id: str) -> dict:\n    return {\"id\": order_id, \
         \"pool\": pool}\n",
    );
    project.write("tests/__init__.py", "");
    project.write("tests/factories.py", "def order_body() -> dict:\n    return {\"sku\": \"a\"}\n");
    py_bulk(&project, "app/db.py", "pool = \"o-1\"\n");
    let survey = py_app_inventory();
    let neutral = decision();
    let answer = answer();

    let model = PYTHON
        .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &neutral, &answer]))
        .await;

    let turns = PYTHON.surveyed(&model, 3);
    let orders = turn_for(&turns, "POST /api/orders");
    inlined(orders, &["app/routers/orders.py", "app/services/orders.py"], &["app/main.py"]);
    assert!(orders.contains("- `app/db.py`\n"), "the store past the budget is listed: {orders}");
    assert!(
        !orders.contains("could not follow"),
        "the helper is skipped, not unresolved: {orders}"
    );
    assert!(
        !orders.contains("tests/factories.py"),
        "a skipped helper is inlined nowhere: {orders}"
    );
}

// A `.json` a module names by path is a data file of the seam: named in the
// brief with the module reading it, inlined directly after that module when
// it is small and after every module when it is large, and a file a
// `criterion` may cite a value in — while a `requirement` there is at no
// anchor and comes back.
#[tokio::test]
async fn py_data() {
    let project = scratch();
    modules(&project, &PY_APP);
    project.write(
        "app/services/orders.py",
        "import json\nfrom pathlib import Path\n\nfrom ..db import pool\n\nZONES = \
         json.loads(Path(\"app/data/zones.json\").read_text())\nTARIFFS = \
         json.loads(Path(\"app/data/tariffs.json\").read_text())\n\n\nasync def \
         create_order(body: dict) -> dict:\n    return {\"id\": pool, \"body\": body, \"zone\": \
         ZONES[\"rural\"], \"tariff\": TARIFFS[\"0\"]}\n\n\ndef find_order(order_id: str) -> \
         dict:\n    return {\"id\": order_id, \"pool\": pool}\n",
    );
    project.write("app/data/zones.json", "{\n  \"rural\": 650,\n  \"urban\": 0\n}\n");
    // a generated table past the 8 KB a data file is inlined beside its module within
    let tariffs: Vec<String> = (0..800).map(|i| format!("  \"{i}\": {}", i * 7)).collect();
    project.write("app/data/tariffs.json", format!("{{\n{}\n}}\n", tariffs.join(",\n")));
    let cited = serde_json::json!({
        "kind": "criterion", "id": "orders.rural-surcharge",
        "criterion": "The rural surcharge is 650 cents.", "path": "app/data/zones.json#L2"
    });
    let anchored = serde_json::json!({
        "kind": "requirement", "id": "orders.rural",
        "statement": "A rural order carries the surcharge.", "path": "app/data/zones.json#L2"
    });
    let strayed = serde_json::json!({ "claims": [&cited, &anchored] }).to_string();
    let corrected = serde_json::json!({ "claims": [&cited] }).to_string();
    let survey = py_app_inventory();
    let inline = answer();

    let model = PYTHON
        .run(&project, ScriptedModel::answering([&survey, &strayed, &corrected, &inline]))
        .await;

    let seen = model.seen();
    assert_eq!(seen.len(), 4, "the survey, two rounds for the one seam, one for the inline value");
    let turn = &seen[1].messages[0];
    assert!(
        turn.contains(
            "Data files these modules name by path, each with the modules reading it, placed \
             after the first module naming it — a large one after every module:\n\n- \
             `app/data/zones.json` — named by `app/services/orders.py`\n- `app/data/tariffs.json` \
             — named by `app/services/orders.py`"
        ),
        "the data files are named with their reader: {turn}"
    );
    inlined(
        turn,
        &["app/main.py", "app/services/orders.py", "app/data/zones.json", "app/data/tariffs.json"],
        &[],
    );
    let at = |heading: &str| turn.find(&format!("### `{heading}`")).expect(heading);
    let reader = at("app/services/orders.py");
    let last_module = at("app/routers/__init__.py");
    let small = at("app/data/zones.json");
    let large = at("app/data/tariffs.json");
    assert!(
        reader < small && small < last_module,
        "the small data file is inlined directly after the module naming it: {turn}"
    );
    assert!(last_module < large, "the large data file is inlined after every module: {turn}");
    assert!(turn.contains("2|  \"rural\": 650,"), "numbered: {turn}");
    let exchanges = checked(&model);
    let correction = exchanges[0].outcome.as_ref().expect_err("a requirement in data is refused");
    assert!(
        correction.contains("claim 1: path `app/data/zones.json#L2`")
            && !correction.contains("claim 0:"),
        "the criterion is held to no anchor, the requirement to the modules': {correction}"
    );
    assert_eq!(exchanges[1].outcome, Ok(String::new()), "the criterion in data is accepted");
}

// A string spelling a data file's name — `config.toml` — names the file and
// not the `config` module beside it: the file is the seam's data, named by
// the module reading it, and that module reaches nothing through the string.
#[tokio::test]
async fn py_data_stem() {
    let project = scratch();
    modules(&project, &PY_APP);
    project.write(
        "app/services/orders.py",
        "import tomllib\nfrom pathlib import Path\n\nfrom ..db import pool\n\nLIMITS = \
         tomllib.loads(Path(\"config.toml\").read_text())\n\n\nasync def create_order(body: \
         dict) -> dict:\n    return {\"id\": pool, \"body\": body, \"limit\": \
         LIMITS[\"lines\"]}\n\n\ndef find_order(order_id: str) -> dict:\n    return {\"id\": \
         order_id, \"pool\": pool}\n",
    );
    project.write("config.py", "LINES = 10\n");
    project.write("config.toml", "lines = 10\n");

    let model = PYTHON.mined(&project, &py_app_inventory(), 1).await;

    let turns = PYTHON.surveyed(&model, 1);
    assert!(
        turns[0].contains("- `config.toml` — named by `app/services/orders.py`"),
        "the data file is named with its reader: {}",
        turns[0]
    );
    assert!(
        turns[0].contains(
            ": def `create` L8–L10; under `@router.post(\"\")`; through `fastapi`; id \
             `orders.post`; reaches `app/services/orders.py`, `app/db.py`."
        ),
        "the module of the file's stem is reached through no string: {}",
        turns[0]
    );
    inlined(&turns[0], &["app/services/orders.py", "config.py", "config.toml"], &[]);
}

// Tests, stubs, fixture and build configuration, migrations, caches,
// environments, build output, documentation, and dot entries are not
// modules: what they register is no surface, and — a test stating nothing
// included — they are neither inlined nor listed; `manage.py` is a module,
// and the bootstrap. The packaging `setup.py` is the root's alone: one
// beneath a package is a module like any other.
#[tokio::test]
async fn py_non_production() {
    const REFUSED: [&str; 11] = [
        "tests/test_orders.py",
        "app/orders_test.py",
        "app/types.pyi",
        "conftest.py",
        "app/migrations/0001_initial.py",
        "app/__pycache__/orders.cpython-312.py",
        "venv/lib/site-packages/flask/__init__.py",
        "build/lib/app.py",
        "docs/conf.py",
        ".git/HEAD",
        "README.md",
    ];
    let project = scratch();
    modules(&project, &PY_APP);
    for file in REFUSED.iter().chain(&["setup.py"]) {
        project.write(
            file,
            "from flask import Flask\n\napp = Flask(__name__)\n\n\n@app.get(\"/refused\")\ndef \
             refused() -> dict:\n    return {}\n",
        );
    }
    project.write(
        "manage.py",
        "from app.main import app\n\nif __name__ == \"__main__\":\n    app.run()\n",
    );
    project.write("app/setup.py", "ENV = \"production\"\n");

    let model = PYTHON.mined(&project, &py_app_inventory(), 1).await;

    let turns = PYTHON.surveyed(&model, 1);
    let surfaces = surfaces(&turns[0]);
    assert_eq!(surfaces.len(), 4, "the app's four surfaces alone: {}", turns[0]);
    assert_eq!(surfaces[0], ("start", "manage.py", "start"), "{}", turns[0]);
    assert!(!turns[0].contains("/refused"), "nothing refused registers: {}", turns[0]);
    inlined(&turns[0], &["manage.py", "app/main.py", "app/setup.py"], &REFUSED);
    assert!(!turns[0].contains("### `setup.py` ("), "the root's `setup.py` is not a module");
}

// A tree of one production module cuts no finer than itself: one extract
// over the module, listed when it is past the budget, the export the survey
// names its surface.
#[tokio::test]
async fn py_one_module() {
    const REFUSED: [&str; 6] = [
        "tests/test_orders.py",
        "src/orders.pyi",
        "build/lib/orders.py",
        "venv/lib/site-packages/flask/__init__.py",
        ".git/HEAD",
        "README.md",
    ];
    let project = scratch();
    tree(&project, &REFUSED);
    py_bulk(
        &project,
        "src/orders.py",
        "class OrderService:\n    def create(self, body: dict) -> dict:\n        return {\"body\": \
         body}\n",
    );
    let survey = inventory(&[("OrderService", "src/orders.py#L1-L3", "order-service")], &[]);
    let answer = claim("order-service.create");

    let model = PYTHON.run(&project, ScriptedModel::answering([&survey, &answer, &answer])).await;

    let turns = PYTHON.surveyed(&model, 1);
    assert_eq!(surfaces(&turns[0]), [("OrderService", "src/orders.py", "order-service")]);
    assert!(
        turns[0].contains("ids `order-service`, `order-service.create`;"),
        "the class carries its method: {}",
        turns[0]
    );
    assert!(turns[0].contains("- `src/orders.py`"), "the one module is listed: {}", turns[0]);
    for file in REFUSED {
        assert!(!turns[0].contains(file), "`{file}` is no module: {}", turns[0]);
    }
}

// A tree the survey names no surface in — no bootstrap, no registration, no
// decorator, and no entry export it counts — is cut mechanically, never
// refused: within the budget, one extract over every module, told no
// surface was found and held to the one stem the manifest's package name
// gives.
#[tokio::test]
async fn py_no_surface() {
    let project = scratch();
    modules(
        &project,
        &[
            ("pyproject.toml", "[project]\nname = \"acme-shared-helpers\"\n"),
            ("src/helpers/__init__.py", ""),
            ("src/helpers/db.py", "pool = 1\n"),
            (
                "src/helpers/config.py",
                "from typing import Literal\n\nretries = 3\nMode = Literal[\"fast\"]\n",
            ),
        ],
    );
    let survey =
        inventory(&[], &["src/helpers/__init__.py", "src/helpers/config.py", "src/helpers/db.py"]);
    let claimed = claim("acme-shared-helpers.pool");

    let model = PYTHON.run(&project, ScriptedModel::answering([&survey, &claimed, &claimed])).await;

    let turns = PYTHON.surveyed(&model, 1);
    assert!(surfaces(&turns[0]).is_empty(), "no surface is named: {}", turns[0]);
    assert!(turns[0].contains("No surface was found"), "{}", turns[0]);
    assert!(turns[0].contains("the one stem `acme-shared-helpers`"), "{}", turns[0]);
    inlined(&turns[0], &["src/helpers/config.py", "src/helpers/db.py"], &[]);

    // past the budget
    {
        let project = scratch();
        modules(
            &project,
            &[
                ("src/helpers/__init__.py", ""),
                ("src/helpers/version.py", "VERSION = \"1\"\n"),
                ("src/helpers/lib/config.py", "RETRIES = 3\n"),
                ("src/helpers/util/format.py", "SEPARATOR = \", \"\n"),
            ],
        );
        py_bulk(&project, "src/helpers/lib/db.py", "pool = 1\n");
        let survey = inventory(
            &[],
            &[
                "src/helpers/__init__.py",
                "src/helpers/version.py",
                "src/helpers/lib/config.py",
                "src/helpers/lib/db.py",
                "src/helpers/util/format.py",
            ],
        );
        let neutral = decision();
        let extract = answer();

        let model = PYTHON
            .run(&project, ScriptedModel::answering([&survey, &neutral, &neutral, &extract]))
            .await;

        let turns = PYTHON.surveyed(&model, 2);
        let seam = |stem: &str| {
            let naming: Vec<&String> =
                turns.iter().filter(|turn| turn.contains(&format!("the stem `{stem}`"))).collect();
            assert_eq!(naming.len(), 1, "`{stem}` is one seam's alone, got {naming:?}");
            naming[0]
        };
        let lib = seam("lib");
        assert!(lib.contains("`src/helpers/lib/`, with the root's own modules"), "{lib}");
        inlined(
            lib,
            &["src/helpers/version.py", "src/helpers/lib/config.py"],
            &["src/helpers/util/format.py"],
        );
        assert!(
            lib.contains("- `src/helpers/lib/db.py`"),
            "the store past the budget is listed: {lib}"
        );
        let util = seam("util");
        inlined(
            util,
            &["src/helpers/util/format.py"],
            &["src/helpers/version.py", "src/helpers/lib/config.py", "src/helpers/lib/db.py"],
        );
    }
}

// A tree with no Python module is refused before any turn is spent.
#[tokio::test]
async fn py_no_module() {
    let project = scratch();
    tree(&project, &["README.md", "src/orders.pyi", "tests/test_orders.py"]);

    let model = PYTHON.refused(&project, None, ScriptedModel::default()).await;
    assert!(model.seen().is_empty(), "no turn is spent on a tree with no module");
}
