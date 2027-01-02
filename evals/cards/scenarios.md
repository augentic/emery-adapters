# The scenario oracle

A programme of the eval, run and read under [the protocol](README.md#protocol); [the README](README.md#rounds) indexes every round.

## The express-orders scenario oracle

Until this round, one case had a behavioural measure of an `omnia` build: `train`'s hand-written reference guest and its 22 recorded fixtures ([evals/README.md](../README.md#black-box-fixture-oracle)). Every `express-orders` build card was graded on what the build reported of itself (`covered`, the verify verdicts) and on the host's checks over the tree (clippy, the tests the build wrote, the guest compiling), none of which asks whether the service built answers what the source service answers. `express-orders` is the case the slicing programme's build arms run over ([slicing.md](slicing.md)), so its builds needed the measure most.

A reference guest would have meant porting the Express service by hand. The source is an HTTP API over a store, so its behaviour is recorded instead: 57 scenarios under [`cases/express-orders/oracle/`](../cases/express-orders/oracle/), each a sequence of requests with the status, headers, and body fields the Express service answers, driven through the built guest's `router(provider)` over a fresh in-memory store apiece ([evals/README.md](../README.md#black-box-scenario-oracle-oracletoml)). The scenarios are the source's, read from the fixture:

- **`orders` (40).** Placement under each pricing path (standard, trade, vip over bulk, bulk, free shipping, repeated SKUs merged, half-up rounding), every total recomputed from `src/services/pricing.ts` by a script rather than by hand; the validation refusals (unknown and discontinued SKU, quantity, postcode, SKU pattern, 51 lines, a 201-character note); the upstream failures (an unzoned postcode, a 503, an empty quote list) as 502; the read, with the cache-aside read still answering `pending` after the row is set `paid` behind it; the amend on a pending and a paid order; every transition of the state machine and every refused one, with the transition log; the list by state, by customer, and by page with `x-total-count`, and the refused page sizes, pages, states, and customer ids.
- **`customers` (10).** Creation with the email lower-cased and the name trimmed, a `Location` header, a tier given, the duplicate differing in case as a conflict, the refused email and name; the read; the tier set and read back; the unknown id.
- **`start` (4).** The bearer gate: an `/api` request with no bearer and with the wrong bearer as 401, `/health` ungated, an unknown path as 404.
- **`health` (3).** Live, ready, and ready with the store unavailable as 503 `degraded`.

The assertions are strict: the source's camelCase field names, the `Location` and `x-total-count` headers, and of an error body the `error` code and the `state`, never the message. The built guest is held to its own specification, which carries each of these (`start.error-invalid-request`, `start.error-not-found`, `start.error-unauthorized`, `start.error-upstream-unavailable`, the `Location` header on both creations, `x-total-count` on the list), so a finding is a divergence from what the build was asked for and not from the Express service's accidents. One judgement call is recorded here because it costs nine scenarios: the source's `POST /orders/:id/pay` and `/ship` read no body, so the scenarios send none, as a client of the source would.

The store is the one piece of the harness that is not a double. The guest writes Postgres (`$N` parameters, `count(*)::text`, `lower(email) = lower($1)`, JSONB columns), and omnia ships no Postgres host, so the harness runs each scenario over an in-memory SQLite database under the Postgres contract: `$N` bound by number (`UPDATE customers SET tier = $2 WHERE id = $1` binds as written), `expr::type` as a `CAST`, `ILIKE` as `LIKE`, `now()` registered, and every column read back as the type `schema.sql` declares it, so an `INTEGER` column answers `Int64` as a Postgres host would and a guest reading it as `f64` fails here as it would there. Every statement that fails is kept with its SQL error and quoted beside the scenario's finding, so a gap in the shim is told from a fault in the guest.

### The bring-up

The oracle was first run over the build of `2026-11-07T06-05-54Z` (`CURSOR_MODEL` `auto`, 9 slices in 6 waves, `emery/ad28590a…` at `a6e9d0e6`), the card whose self-reported measures were: host checks ok 102/102, scenarios named 98/98, covered 61/76, with the 15 uncovered being `start`'s REQ-001–REQ-015, whose two slices were answered "nothing to merge" (0 files). The prediction written before the run was 32–38 of 57 with the shim, under 25 with the shim's rewrites off.

**Result: 10/57** (`run-1.oracle.md`: 5/10 customers, 3/3 health, 0/40 orders, 2/4 start). The prediction missed because one fault was not foreseen as blocking: every `orders` scenario placing an order passes through the catalogue read, and the guest reads `weight_grams` as `f64` from the `INTEGER` column (`Catalogue { weight_grams: f64 }`, `row.get("weight_grams")?`, answered `500 column weight_grams is not a float: Int64(Some(300))`). The guest's own tests pass because they seed the column as a `Double` in `ScriptedTables`.

To read past the one fault, the kept export was edited locally twice, under `--oracle`'s edit-and-rerun loop, and the edits were not shipped:

1. The weight read as `i64` cast to `f64`: still **10/57**. Every placement then fetched `GET /rates?zone=auckland&weight=…`, which no scenario seeds, since the guest holds a four-row zone table of its own (`auckland`, `waikato`, `wellington`, `south-island` over postcode ranges) where the source's `src/data/postcodes.ts` holds sixty-three rows (`1010` is `auckland-central-otahuhu`). The design carries none of the source's table, so the guest invented one.
2. The one zone renamed to the source's: **24/57** (14/40 orders). Every pricing scenario passed with the totals recomputed from `pricing.ts`, as did the cache-aside read, the amend, the cancel with a reason, and the three lists with `x-total-count`, so the shim, the pagination, the `count(*)::text` cast, and the JSONB round-trips hold.

The 33 failures that remain at the second rung classify as:

| class | scenarios | what the guest answers |
| --- | --- | --- |
| The error code's spelling | 20 | `bad_request`, `not_found`, `bad_gateway`: omnia's default codes (`bad_request!`) where the specification says `invalid-request`, `not-found`, `upstream-unavailable` |
| A bodiless `POST` refused | 9 | 415 `Expected request with Content-Type: application/json` on `/pay` and `/ship`, since the scaffold lays `Json<Input>` on every `POST` |
| The framework's rejections | 2 | 422 from axum's JSON rejection on a missing `reason`, and a plain-text 400 from its query rejection on an unknown `state`, where the specification says 400 `invalid-request` |
| The bearer gate absent | 2 | 404 `not_found` for the customer, so an unauthenticated `/api` request is served |
| An empty quote list | 1 | 400 `no quote for zone` where the source answers 502 |
| The zone table | 1 | postcode `1000` zoned where the source has it unzoned |

### What the baseline says

The build's self-reported 102/102 and 98/98 and the oracle's 10/57 measure different things, and the gap between them is the finding of the round. The checks and the tests the build wrote hold the tree to the layout and to the guest's own reading of the contract; the oracle holds it to the source's behaviour. The failures point at four levers, none of them the model's judgement in a slice:

- **The `start` requirements are built nowhere.** The bearer gate and the error mapping are `start`'s and carry no route, so `Plan::is_empty` answers both slices `Built` with no turn, and no other slice is told to answer `invalid-request` or to refuse a missing bearer. A cross-cutting rule is the stem's exported `pub fn` called at the top of the handlers it guards, by the layout's own rule, and nothing lays or asks for it.
- **The design loses the data table.** The `orders` seam read the table's module and answered one `excerpt` at `src/data/postcodes.ts#L16-L22`, which describes `zoneFor` and says that "ZONES at L24–L346 lists every delivery range with zone, courier, minDays, and rural" without carrying a row, and the design's `## Technical logic` repeats the description. A data table in a code source is summarised by an `excerpt` and carried by nothing, so the guest invents one.
- **The scaffold's `Json<Input>` on every `POST`.** A route whose scenarios state no body is laid with a body extractor, and the handler then refuses the source's clients.
- **The number heuristic.** `COUNTED` decides `i64` over `f64` by the field's last word, and `grams` is not counted.

### The next arm

The baseline is the control for whatever arm follows, and this card is the place its predictions are written before it is built, under the protocol: three runs under a pinned `CURSOR_MODEL`, the oracle read from `run-N.fidelity.md`'s `## Reference comparison` on a `--build --target omnia express-orders` card and from `run-1.oracle.md` on a `--rebuild`. A rule on the oracle reads the group counts (`orders`, `customers`, `start`, `health`) and the class a failure falls in, since one fault on the placement path moves forty scenarios at once and the total alone cannot tell a lever from a mask.

The arm is the baseline's revision rebuilt three times, each run a card of its own:

```bash
CURSOR_MODEL=composer-2.5 cargo run -p evals -- --rebuild 2026-11-07T06-05-54Z --target omnia express-orders
```

The control was built under `CURSOR_MODEL` `auto` and the arm runs under `composer-2.5`, so the model moves with the component; the rebuild holds the plan and the revision still, and the classes below are read against the baseline's table rather than its total. The component carries three of the four levers, `emery-omnia` alone changed:

- **The `start` rules reach the slices they guard.** No stub is laid: `start` has no crate, its two slices build in the first waves beside `customers`, and which stem owns the `/api` gate is nothing code can decide, so a `pub fn` laid by `start`'s slice would be called by no slice already built. `Plan::is_empty` and the `start` note stand. Instead the scaffold reads, for a slice laying handlers, the design's paragraphs on the rules every route obeys (`authenticate`, `unauthorized`, an error mapping over two or more statuses) and the part's plan brief where it names `start`, and the brief states the layout's rule for them: the rule is this part's to write, a gate as a `pub fn` of the first stem that needs it, called at the top of each handler it guards and depended on by a later stem through `<stem> = { path = "../<stem>" }`; an error's wire code as the design's mapping spells it, `Error::bad_request("<code>", ..)` over the macro's default; a `401` the host's `Error` lacks as the part's own error type; a refusal the specification codes checked by the handler over optional fields, since axum's own rejection of a query or a body answers a plain `400` or a `422` under no code. The selected design paragraphs are quoted under the statement, and the `pub fn`s other stems already export are listed, so the second stem calls the first's gate rather than writing another.
- **The body extractor only where the route states a body.** `Json<..Input>` is laid on a `POST`, `PUT`, or `PATCH` whose requirements or scenarios spell `body` or `payload`; `/pay` and `/ship` spell neither and take no extractor, and their scaffolded test acts send no body.
- **The number from what the design spells.** A `number` field is laid as `i64` or `f64` from what the design says of the same field elsewhere, a `Type:` fence declaring it `int` or `float`, a SQL column declaration (`INTEGER`, `NUMERIC`), the word `integer` beside its name, before the last-word heuristic decides; and the heuristic counts `grams`, `days`, `ms`, `bytes`, and `units` with the words it had. The `Catalogue` design type spells `weight_grams: number` and nothing else of it, so here the heuristic alone carries the lever.

**A mask stands between the levers and the oracle.** The baseline's second local rung showed what the first lever's repair uncovers: every successful placement fetches `GET /rates?zone=<zone>&weight=<grams>` under a zone the guest's own table names, since the design carries none of the source's sixty-three rows (the second lever of the baseline's four, a specify-side gap this round does not touch), and the harness's upstream double answers the seeded URL alone, so an unseeded fetch is a scenario failed as `fetched GET http://api.test/rates?zone=…, which the scenario does not seed`. The 23 `orders` scenarios that place an order to go on (`place-standard`, `place-trade`, `place-bulk`, `place-vip-beats-bulk`, `place-free-shipping`, `place-merged-skus`, `place-rounding-half-up`, `get`, `get-cache-aside`, `list-all`, `list-by-state`, `list-by-customer`, `list-page-size`, `amend-pending`, `amend-paid`, `pay-pending`, `pay-paid`, `pay-cancelled`, `ship-paid`, `ship-pending`, `cancel-pending-with-reason`, `cancel-shipped`, `cancel-without-reason`) are out of the oracle's reach whatever the build does, and the three that reach the rates service or the zone table (`place-rates-503`, `place-rates-empty`, `place-unzoned-postcode`) hang on the invented table agreeing with the source. The ceiling is 31 of 57 (`start` 4, `health` 3, `customers` 10, `orders` 14), and the bodiless `POST` lever is read in the exported tree (`run-1.oracle/crates/orders/src/orders.rs`) rather than by the oracle, since every `/pay` and `/ship` scenario is behind the mask.

#### Predictions

- **P1, by group, on every run.** `start` 4/4 (the bearer gate refuses both unauthenticated `/api` requests with `401 unauthorized`, `/health` stays ungated, the unknown path stays `404`); `health` 3/3; `customers` at least 8/10, and 10/10 on at least two of the three runs; `orders` 11–14 of 40, the 14 being the six refusals that place nothing (`amend-unknown`, `get-unknown`, `list-bad-customer`, `list-bad-state`, `list-page-0`, `list-page-size-101`) and the eight placement refusals decided before the rates fetch (`place-unknown-customer`, `place-unknown-sku`, `place-discontinued-sku`, `place-invalid-postcode`, `place-invalid-quantity`, `place-invalid-sku-pattern`, `place-note-too-long`, `place-too-many-lines`). Total 26–31 against the control's 10.
- **P2, by class.** The `weight_grams` read: `i64` in `Catalogue` on three of three trees and no `is not a float` answer on any run. The 23 masked scenarios fail as the unseeded `/rates` fetch on every run, none as a `500`. The error code's spelling: at most 2 scenarios per run outside the mask answer omnia's default code (`bad_request`, `not_found`, `bad_gateway`) where the specification names `invalid-request`, `not-found`, or `upstream-unavailable`, against 20 on the control. The bearer gate: present on three of three, as one `pub fn` under `crates/customers/` or `crates/orders/` called from the other stem's handlers, or one under each. The bodiless `POST`: `pay` and `ship` take no `Json` extractor on three of three trees, while `place`, `amend`, `cancel`, the customer create, and the tier update keep theirs. The framework's rejection on `list-bad-state`: a `400 invalid-request` on at least two of three runs.
- **P3, the build itself.** No new rule fires on this case: `refused_skips` reads consumer parts and this plan has none. The rejections per run (`candidate rejected` in `run-1.build.stderr`) stay within the baseline's rules, and no slice takes more than two correction rounds. The two `start` slices are answered with no turn, as before.

#### Decision rule

- **The arm holds** when P1 and P2 hold on all three runs; the three levers stand as built and the mask is the next specify-side lever.
- **`start` under 4 on any run:** the rules paragraph was not acted on; `crates/*/src/*.rs` of that run is read for a gate function, and whether the brief quoted the design's `authenticate` paragraph is read from `omnia_start_rules_in_brief`'s fixture against that run's `run-1.design.json`, since the brief is not written to the run's files. A gate present but uncalled from one stem is the exports listing's failure; absent on two of three runs, the brief is the lever and a check over `/api` handlers is proposed.
- **The error-code class above 2 on two of three runs:** a check is proposed, over a handler's `bad_request!`, `not_found!`, or `bad_gateway!` where the design's error mapping spells a code; one run alone is variance.
- **A `500` with `is not a float` on any run:** the heuristic's word list is read against the field, and the spelled-type reader against the design.
- **A `Json` extractor on `pay` or `ship` in any tree:** the body-word read is widened or the model wrote the extractor itself, told apart by the scaffolded test act (`Body::empty()` or `Body::from("{}")`).
- **Any failure outside the mask and the classes above recurring on two of three runs** is counted and a check proposed; one occurrence is recorded, not built. Totals alone decide nothing.

#### Results

Three runs, each the `06-05-54Z` revision rebuilt under `composer-2.5` on the component carrying the three levers and `refused_skips`: the cards `2026-11-08T02-11-02Z`, `02-40-14Z`, and `03-06-21Z`. The oracle is read from each card's `run-1.fidelity.md` (`run-1.oracle.md` and `run-1.oracle/` beside it are the baseline's copies, which a rebuild carries over), and the tree from the label branch of its `.emery/vcs/repos/run-1`. The brief is not written to a run's files, so whether it quoted the design's rules was read by projecting the run's revision with `emery show design` over a copy of its staged project and applying `Rules::read`'s block and word rules to the text: eight paragraphs qualify, among them `Bearer authentication gates /api: missing or unknown tokens yield 401 (REQ-006, REQ-007) …`, `authenticate reads the authorization header, requires BEARER_PREFIX "Bearer " … Mounted only under /api.`, and the `errorHandler maps ZodError to 400 { error: "invalid-request" } … UnauthorizedError to 401 … NotFoundError to 404 { error: "not-found" } …` mapping, so every `customers` and `orders` slice was handed the gate and the mapping.

| card | oracle | customers · health · orders · start | the `/api` gate | `pay` / `ship` | `weight_grams` | default codes outside the mask | the masked scenarios | rejections | build |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `02-11-02Z` | 29/57 | 10 · 3 · 14 · 2 | none: no gate function, the one `Bearer` the rates client's outbound header, `/api/customers/{id}` answered `404 not-found` unauthenticated | no `Json`, the tests' acts `Body::empty()` | `i64` | 0 | 26 fail as `fetched GET http://api.test/rates?zone=akl-metro&weight=…, which the scenario does not seed` | 0 | 1694s |
| `02-40-14Z` | 28/57 | 10 · 3 · 13 · 2 | none, the same | the same | `i64` | 0 | 27 fail as `500 column active is not an integer: Boolean(Some(true))`: the laid `Catalogue { active: bool }` stands, and the turn's own `#[derive(FromRow)] struct CatalogueRow` beside it reads the `BOOLEAN` column as `active: i64`, so the catalogue read fails before the rates fetch and `place-discontinued-sku` with it | 2: SLICE-004 `broad_bounds`, SLICE-006 `unused_dependencies` | 1512s |
| `03-06-21Z` | 29/57 | 10 · 3 · 14 · 2 | none, the same | the same | `i64` | 0 | 26 fail as the unseeded fetch under `zone=metro` | 1: SLICE-004 `broad_bounds` | 1459s |

- **P1 fails on `start` alone.** `start` 2/4 on three of three: `health-without-token` and `unknown-path` pass, `api-without-token` and `api-wrong-token` reach the customer lookup and answer `404` where `401 unauthorized` is expected. `health` 3/3 and `customers` 10/10 on three of three; `orders` 14, 13, 14 of 40, the 14 the predicted fourteen exactly (the six refusals that place nothing and the eight placement refusals decided before the rates fetch), the 13 those less `place-discontinued-sku`, which `02-40-14Z`'s catalogue read fails before the discontinued check. Totals 29, 28, 29 against the control's 10: inside the 26–31 band, whose ceiling of 31 assumed the gate and stands at 29 without it, so two runs sit at the ceiling the three levers alone allow.
- **P2 holds on three of its five classes.** The `weight_grams` read is `i64` in `Catalogue` on three of three trees and no run answers `is not a float`. The error code's spelling: 0 scenarios outside the mask on every run against 20 on the control; every refusal is `Error::bad_request("invalid-request", ..)` or `Error::not_found("not-found", ..)`, `list-bad-state` is a `400 invalid-request` on three of three over an `Option<String>` the handler checks, and `pay` and `ship` answer the `409 conflict` through a module error type (`TransitionError`), as the brief's "a status of its own" rule says. The bodiless `POST`: `pay` and `ship` take no `Json` extractor on three of three trees, their scaffolded acts send `Body::empty()`, and `place`, `amend`, `cancel`, the customer create, and the tier update keep theirs. The bearer gate fails: absent on three of three. The masked class fails on one: `02-40-14Z` answers the 27 as a `500`, the `active` column read as an integer.
- **P3 holds.** `refused_skips` fired on no run. Rejections 0, 2, 1, each within the baseline's rules (`broad_bounds` twice at `health`'s SLICE-004, `unused_dependencies` once at SLICE-006), no slice past one correction round. The two `start` slices were answered with no turn on every run.

**Reading under the rule.** `start` is under 4 on every run, so the trees were read for a gate: none has one, and none calls one, so this is not the exports listing's failure but the brief's. The brief quoted the design's `authenticate` paragraph and the mapping paragraph together, and the turns acted on the mapping (the code class moved from 20 to 0) and not on the gate: the gate's requirements (`REQ-006`, `REQ-007`) belong to `start`'s slices, which no turn builds, and nothing in the slice's own requirements or scenarios states a `401`, so a turn reporting `covered` over its own ids has nothing to cover by writing it. Absent on three of three, a check is proposed: `ungated_routes`, at a build, where the design's rule paragraphs spell a gate (`Rules::read`'s gate words) and name the prefix it mounts under (`/api`): a filled handler whose route falls under that prefix and whose body neither reads the `authorization` header (`HeaderMap`, `TypedHeader<Authorization<Bearer>>`) nor calls a function that takes one is one finding at its line, the header naming the layout's rule, one `pub fn` of the first stem under the prefix, called at the top of each handler it guards and depended on by the later stem through `<stem> = { path = "../<stem>" }`. The alternative is the scaffold laying the gate's `pub fn` stub in the first stem whose routes fall under the prefix, by schedule order (`customers` here), with its call at the top of each scaffolded handler, which decides by code what the brief leaves to the turn; recorded beside the check, not built in this round. The error-code class stays at 0, so no check there. No `is not a float`. No `Json` on `pay` or `ship`.

- **The `active` column read as an integer: 1 of 3.** The design type is laid right (`active: bool`) and the turn's own row struct for the store read diverges from it (`active: i64`), where `03-06-21Z`'s row struct reads the column as `bool` and `02-11-02Z` tries `bool` first and `i64` second. The slice's tests pass because they seed the column as the guest reads it. Recorded, not built: a second occurrence would propose a check over a `FromRow` struct whose field shares a laid design type's field name and differs in scalar kind.
- **The zone table: 3 of 3**, a different invented table per run (`akl-metro`, `metro`), as predicted, the specify-side lever outside this round.

Follow-ups, in this order: the `ungated_routes` check or the scaffolded gate; the data table and the `excerpt` at specify; the row-read struct against the laid type if it recurs.

### The gate by code

The first follow-up of the arm above, built in the second build-quality round ([decoders.md](decoders.md#the-registration-before-the-turn) carries that round's `train` arm). The `/api` bearer gate was absent on three of three trees though every `customers` and `orders` slice was handed the design's `authenticate` and mapping paragraphs: the turns acted on the mapping (the code class 20 to 0) and not on the gate, whose requirements (REQ-006, REQ-007) are `start`'s and so no slice's to cover. The arm above proposed either `ungated_routes` or the gate laid by the scaffold. This arm lays it and proposes the check only on a recurrence, for a reason the rounds so far give: every lever that moved the oracle was the scaffold laying by code (the typed route, the laid types, the three levers above, 10 to 29), while the checks of the last two rounds found nothing (`default_decoders` 0, `refused_skips` 0) or spent the one correction round a turn has (`unconsumed_streams`, 9 of 9). A check corrects after the turn at the price of its round; a laid stub decides before it at none.

What the scaffold lays, in `adapters/omnia/` alone:

- **The reading.** `reference::gate(slice)` reads the gate paragraphs `Rules::read` already selects: the prefix is the `/`-led path token they spell most often (`gates /api:`, `under /api.` give `/api`), the settings the keys they spell (`API_TOKENS`, `BEARER_PREFIX`) through `Settings::spelled`, and the wire code the word quoted beside `401` (`unauthorized`). A gate paragraph spelling no prefix lays nothing, as today.
- **The owner, from the tree.** The slice carries no schedule, so who lays the gate is decided from the working copy: where no existing stem crate exports a `pub fn` taking a `HeaderMap`, the slice's first stem with a route under the prefix lays it; where one does, it is imported and called, with `<stem> = { path = "../<stem>" }` in the manifest; a serial slice of the gating stem calls the one its held module declares. On this plan `customers` builds in wave 1 and lays it, `orders` in waves 2–6 calls it, and `health` is not under `/api`. Known limitation, recorded: two stems under the prefix in one wave each lay a gate.
- **The shape.** In the gating module: `GateSettings` over the keys read; `GateError`, the part's own error type (`Unauthorized`, `Host(#[from] omnia_sdk::Error)`, `From<anyhow::Error>`, and `IntoResponse` answering `401 { "error": "unauthorized" }`), since `omnia_sdk::Error` has no 401 and `Handlers` has no layer; and `pub async fn authenticate<P: Config>(context: &Context<P>, headers: &HeaderMap) -> Result<(), GateError>` over a `todo!` marker the brief lists in fill order. Every scaffolded handler under the prefix takes `headers: HeaderMap`, calls `authenticate(&context, &headers).await?` as its first line above its marker block, and answers `Result<Json<O>, GateError>`; its scaffolded test seeds the gate's keys and sends `AUTHORIZATION` from a `"<authorization>"` placeholder the existing placeholder rule holds to being filled.
- **The backstop.** The gate's marker is no `REQ-`, so `markers_left` gains one clause: the gate left `todo!` while a gated handler of the slice is filled is one finding at the gate's line. No `ungated_routes` this round.

The arm is the baseline's revision rebuilt three times, each a card of its own, on the component carrying the gate and the `train` arm's statement:

```bash
CURSOR_MODEL=composer-2.5 cargo run -p evals -- --rebuild 2026-11-07T06-05-54Z --target omnia express-orders
```

Its control is the arm above (29, 28, 29 of 57; `start` 2/4 on three of three). The mask stands, so the ceiling with the gate is 31 of 57.

#### Predictions

- **G1, by group, on every run.** `start` 4/4 (`api-without-token` and `api-wrong-token` answer `401 unauthorized`, `health-without-token` and `unknown-path` as before); `health` 3/3; `customers` 10/10; `orders` 14/40, the fourteen of the arm above. Total 31/57 on three of three, the mask's ceiling.
- **G2, the mask.** The 26 masked `orders` scenarios fail on the zone, the unseeded `/rates` fetch under an invented zone or a postcode zoned where the source has it unzoned, and none as a `500`.
- **G3, the gate in the tree.** One `pub async fn authenticate` with `GateError` under `crates/customers/src/customers.rs`, filled, no `todo!` left in it; called at the top of every `/api` handler of `customers` and `orders`; `customers = { path = "../customers" }` in `crates/orders/Cargo.toml`; no second gate; `health`'s handlers take no `HeaderMap`.
- **G4, the three levers above hold.** `weight_grams: i64`; `pay` and `ship` bodiless; 0 default codes outside the mask.
- **G5, the build.** No slice past one correction round; the `start` slices answered with no turn; the `markers_left` gate clause seen on no run.

#### Decision rule

- **The arm holds** when G1–G5 hold on all three runs; the gate stands as laid.
- **`start` under 4 on any run,** the tree read: the gate absent, `reference::gate` missed the paragraphs or the prefix, read against that run's `run-1.design.json`; present and the oracle's bearer refused, the gate body's reading of `API_TOKENS` (split on `,`) and `BEARER_PREFIX`, the brief's gate entry the lever; present and uncalled from a filled handler, `ungated_routes` proposed at 2 of 3 (a filled handler under the prefix whose body neither reads the `authorization` header nor calls a `HeaderMap`-taking fn) and recorded at 1 of 3.
- **The `FromRow` struct against the laid `bool`** (1 of 3 above) on a second sighting: the check proposed.
- **Anything else recurring on two of three runs** is counted and a check proposed; one occurrence is recorded. Totals alone decide nothing.

#### Results

Three runs, each the `06-05-54Z` revision rebuilt under `composer-2.5` on the component carrying the laid gate and the `train` arm's statement: the cards `2026-11-08T05-08-12Z`, `05-44-02Z`, and `06-13-13Z`. The oracle from each card's `run-1.fidelity.md`, the rejections from `run-1.build.stderr`, the tree from the label branch of `.emery/vcs/repos/run-1`.

| card | oracle | customers · health · orders · start | the `/api` gate | `pay` / `ship` | `weight_grams` | default codes outside the mask | the masked scenarios | rejections | build |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `05-08-12Z` | 31/57 | 10 · 3 · 14 · 4 | laid in `crates/customers/src/customers.rs` (`GateSettings`, `GateError`, `pub async fn authenticate`), filled with no `todo!` left (the bearer stripped of `BEARER_PREFIX`, `API_TOKENS` split on `,`), called 3 times in `customers` and 7 in `orders`, `customers = { path = "../customers" }` in `crates/orders/Cargo.toml`, no second gate, `health` taking no `HeaderMap` | no `Json`, `Body::empty()` | `i64` | 0 | 26 fail as `fetched GET http://api.test/rates?zone=AKL&weight=…, which the scenario does not seed`, the zone a one-row `ZONE_AKL` (`1000`–`1099`); none a `500` | 1: SLICE-004 `broad_bounds` | 1849s |
| `05-44-02Z` | 31/57 | 10 · 3 · 14 · 4 | the same | the same | `i64` | 0 | 26, the same, the zone a two-row `PLACE_ZONES` (`AKL` 1000–1999, `WLG` 6000–6999) | 1: SLICE-004 `broad_bounds` | 1688s |
| `06-13-13Z` | 26/57 | 8 · 3 · 11 · 4 | the same | the same | `i64` | 3: `customers/get-unknown`, `customers/set-tier-unknown`, and `orders/place-unknown-customer` answer `404 { "error": "not_found" }` through the `not_found!` macro where the design's mapping spells `not-found`, which the other two runs spell through `Error::not_found("not-found", ..)` | 26, the same, the zone a `zone_for_postcode` range `1000..=2999`; and 2 more fail as `500 sql: no such column: payload in SELECT payload FROM orders` (`orders/get-unknown`, `orders/amend-unknown`): the turn stored the order whole in a `payload` column of its own beside the design's fourteen (`INSERT INTO orders (id, customer_id, lines, …, updated_at, payload)`), which the oracle's `schema.sql` does not have | 0 | 1683s |

- **G1 holds on two of three, and on `start` and `health` on three of three.** `start` 4/4 on every run: `api-without-token` and `api-wrong-token` answer `401 unauthorized`, against 2/4 on three of three in the arm above. `health` 3/3 on three. `customers` 10, 10, 8 and `orders` 14, 14, 11: the two runs at the ceiling pass exactly the predicted fourteen, and `06-13-13Z` loses the three to the code class and the two to the column class below. Totals 31, 31, 26 against the control's 29, 28, 29.
- **G2 holds.** Every masked scenario fails on the zone — the unseeded `/rates` fetch under an invented `AKL` — and none as a `500` on any run; the zone table is a different invention per run (one row, two rows, a range), as on the arm above.
- **G3 holds on three of three.** One gate, in `customers`, filled, called from every `/api` handler of both stems, the path dependency written, `health` ungated, no `todo!` left in `authenticate`. The `markers_left` gate clause fired on no run, since every turn filled the stub.
- **G4 holds on two of its three classes on three of three, and on the third on two of three.** `weight_grams: i64` and `active: bool` on every tree, the `FromRow` struct of the arm above diverging on none: `active: bool` wherever the row is read, through a `FromRow` struct on one tree and `row.get("active")?` on two. `pay` and `ship` bodiless on every tree. Default codes 0, 0, 3: the one run reached for the `not_found!` macro, whose code is `not_found`, where the brief says the wire code as the design's mapping spells it through `Error::not_found("<code>", ..)`.
- **G5 holds.** No slice past one correction round (one `broad_bounds` at `health`'s SLICE-004 on two runs, within the baseline's rules; none on the third); the two `start` slices answered with no turn on every run.

**Reading under the rule.** `start` is 4/4 on every run, so the gate stands as laid: the lever that had failed three of three under the brief holds three of three under the scaffold, and the oracle's ceiling of 31 under the mask is reached on two runs. `ungated_routes` is not proposed; nothing recurred on it. Two classes appeared once each and are recorded, not built:

- **The default code: 1 of 3** (0 of 3 on the arm above, so 1 of 6). The `not_found!` macro is the SDK's and its code the SDK's spelling; the brief's rule names the `Error::not_found("<code>", ..)` form, which two of three turns used. A second sighting would propose a check over a `bad_request!`/`not_found!`-family macro in a filled handler of a slice whose design mapping spells a code for that status, the repair the constructor with the mapping's code.
- **The invented column: 1 of 3.** The design's `## Data` paragraph spells the `INSERT INTO orders (…)` column list, fourteen columns, and the turn added a fifteenth, `payload`, holding the order whole, then read every order back through it, so every read of the real schema is a `500`; its own tests pass because they create the table as the module writes it. The arm above's `FromRow` divergence was the same family — the turn's store shape against the design's — in another symptom, so the family is at 2 of 6 across the two arms and still 1 of 3 within each. A second sighting within an arm would propose `schema_drift`: a column an `INSERT INTO <table> (…)` or a `SELECT <column> FROM <table>` of the slice's modules names that the design's column list for the table does not spell, one finding at its line, the header quoting the design's list.

Follow-ups, in this order: the data table (its arm below); the default code and the store's shape, each on a recurrence; the specify-side pair in [decoders.md](decoders.md#the-assigned-shape-and-the-scenarios-precedence).

### The data table

The second lever of the baseline's four, pulled forward in the same round: it is the mask over 26 of the 40 `orders` scenarios, and the ceiling of every express-orders arm until it moves. The loss was traced to one line of the engine's SDK. The typescript survey's walk reads `ZONES` (`src/data/postcodes.ts#L24-L346`, 321 rows over 323 lines, 36 KB) as a module-level table, and `survey::types` elides a table over `TABLE_LINES` (120 lines) from its `type` claim; the `06-05-54Z` design holds `Type:` blocks for `TRANSITIONS` and `TERMINAL_STATES`, the small tables, each fenced with its rows, and none for `ZONES`, which reaches it as the `excerpt`'s sentence alone. The build fills the small tables from their fences (`Transitions::default()` carries the four rows) and invents the large one: `akl-metro` 1000–1999 and `wlg-metro` 6000–6999 on `02-11-02Z`, `metro` on `03-06-21Z`, where the oracle's seeded rates URL names `auckland-central-otahuhu` for postcode `1010`.

Two changes, one in each repository:

- **Engine, the cap.** `TABLE_LINES` becomes a byte budget, `TABLE_BYTES` at 64 KiB, the inline budget a turn already carries, applied to the module-level and the class-member table alike. A table within it reaches the design whole as its `Type:` fence, which the engine renders verbatim and no model copies. Pre-1.0, this repository's `emery-sdk` pin moves with the engine's commit.
- **Adapter, the table laid as data.** The omnia scaffold reads a `const NAME: readonly T[] = [ {..}, .. ]` fence whose rows are object literals of scalars into a table, and, where `T` is a type the slice owns, lays `crates/<stem>/data/<snake>.json` (the rows under their wire keys, one object per line) and `pub fn <snake>() -> Result<Vec<T>>` reading it through `include_str!` and `serde_json`, the file guarded line for line so the turn cuts no row, and the brief naming it finished. A map (`Readonly<Record<..>>`), a table of an unowned element, or a row that is no object of scalars stays today's marker. The alternative, a 321-row marker for the turn to transcribe, asks the model to copy 36 KB faithfully, which the arm above shows it is never asked to and the small tables show it need not be.

The arm is a fresh card over the rebuilt engine and both components, since the cap lives in the typescript component's SDK:

```bash
CURSOR_MODEL=composer-2.5 EVAL_RUNS=3 cargo run -p evals -- --build --target omnia express-orders
```

Its controls are `06-05-54Z`'s design (no `ZONES` fence) and the gate arm's trees above. A `--build` card seals three fresh revisions, so the plan and the specification vary with it, and the gate and the table ride together; the classes are read apart, never the total.

#### Predictions

- **D1, the design.** `Type: ZONES` fenced with its 321 rows in each run's design on three of three, `DeliveryZone` beside it, and no `excerpt` sentence summarising the table in its place.
- **D2, the tree.** `crates/orders/data/zones.json` with 321 rows and `pub fn zones()` in the module that owns `DeliveryZone`, the file byte-identical from the scaffold to the seal (the turn edits it on no run), on three of three; no table of the turn's own (`ZoneRange`, `ZONE_RANGES`) beside it.
- **D3, the zone class gone.** No `place-*` scenario fails on the zone: every placement fetches the seeded `GET /rates?zone=auckland-central-otahuhu&weight=…`, `place-unzoned-postcode` (postcode `1000`) answers `400 invalid-request`, and the three rates scenarios (`place-rates-503`, `place-rates-empty`, `place-unzoned-postcode`) pass on at least two of three.
- **D4, the rest read, not predicted.** `start` 4/4, `customers` 10/10, `health` 3/3 carry from the gate arm where the fresh specification holds them; the `orders` count and the classes behind the lifted mask (the pricing paths, the totals, the cache-aside read, the transitions) are counted here for the first time and are the next round's levers.

#### Decision rule

- **D1 fails:** the SDK side is the lever; the run's evidence is read for the `ZONES` claim, present there and absent from the design pointing at the design-draft turn or its gate, absent pointing at the survey's walk or the cap.
- **D2 fails with D1 holding:** the omnia reader missed the fence's shape; the fence is quoted in the card beside what the reader accepts.
- **D3 fails with D1 and D2 holding:** the placement path is read for where the rows are not consulted; one occurrence recorded, two of three a check proposed.
- **D4:** the classes counted; totals alone decide nothing.

#### Results

Three fresh runs over `express-orders` under `composer-2.5`, the card `2026-11-08T06-51-46Z`, on the engine with `TABLE_BYTES` and both components rebuilt. Each run seals its own revision, so the plan and the design vary with it: runs 1 and 2 cut 6 slices in 4 waves, run 3 cut 8 in 7. The oracle from each run's `run-N.fidelity.md`, the rejections from `run-N.build.stderr`, the tree from the label branch of `.emery/vcs/repos/run-N`.

| run | oracle | customers · health · orders · start | `Type: ZONES` in the design | `data/zones.json` and `zones()` in the tree | the zone class | what masks `orders` instead | rejections | build |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 16/57 | 5 · 3 · 4 · 4 | fenced whole, 321 rows, `DeliveryZone` beside it | the file laid with 321 rows and never edited; `zones()` rewritten by the turn to read `crate::zones_data::JSON`, a module of its own holding the rows as a raw string, because the slice's `cargo clippy` refused `include_str!` under the seed's `clippy.toml` (`disallowed-macros`: "a table the program reads is a constant in code or a document through `DocumentStore`, never a file compiled in") | gone: no scenario fails on the zone | 25 placements `500 column `active` is not an integer: Boolean(Some(true))` (the catalogue row read through a `FromRow` struct with `active: i64`); 2 `500 no such column: payload` (the order stored whole in a `payload` column); 12 default codes (`bad_request!` ×9, `not_found!` ×3 where the mapping spells `invalid-request` and `not-found`); `set-tier-invalid` `422` from the `Json` extractor over a `CustomerTier` enum in the input | 1: SLICE-002 `broad_bounds` | 1113s |
| 2 | 28/57 | 10 · 3 · 11 · 4 | the same | the file laid and never edited; `zones()` rewritten to `context.documents().get_as(ZONES_STORE, ZONES_DOC)`, the deny-list's other branch, so every placement is `404 not_found "zones document"` against a store the oracle does not seed | not read: the rows are consulted on no placement | 26 placements `404 zones document`; `list-bad-customer` `500 no such column: order_json` (a 3-column `orders` table); `get-unknown` `not_found` for `not-found` (the one `not_found!`); `amend-unknown` `422 lines[0]: missing field description` (the catalogue line type reused for the amend body) | 3: SLICE-002 `broad_bounds`, SLICE-004 `empty_misses`, SLICE-005 `stem_manifest_drift` | 1186s |
| 3 | 26/57 | 9 · 3 · 12 · 2 | the same | the file laid and never edited; `zones()` rewritten to `crate::zones_json::JSON`, the rows moved into a module of the turn's own, as run 1 | gone: `place-unzoned-postcode` reaches the lookup and answers `400 postcode outside delivery zones` (the oracle expects `502`, the source's fall-through to the upstream) | 25 placements `500 column `active` is not an integer` (the `FromRow` struct again); `SELECT body FROM orders` beside orders kept in the state store; `set-tier-invalid` `422`; `amend-unknown` `400 missing updatedAt` (the body validated before the lookup); `start` 2/4: no gate laid, since the design's gate sentences (`health probes without API authentication`, `UnauthorizedError to 401 unauthorized`) name no path and its prefix is spelled only by `bearer token checks on `/api` routes` and `bearer auth on /api` — the orders turn wrote its own `authenticate` from the rules paragraph, the customers turn none | 2: SLICE-003 `broad_bounds`, SLICE-005 `unused_dependencies` | 1375s |

- **D1 holds on three of three.** `Type: ZONES` fenced with its 321 rows in every design, `DeliveryZone` beside it, and the upstream paragraph naming the table rather than summarising it (run 1: `Zone for a postcode comes from the static ZONES table`). The cap was the whole loss: the same claim under `TABLE_LINES` reached no design.
- **D2 fails on three of three, on one cause.** The scaffold laid `crates/orders/data/zones.json` with every row on every run and no turn edited it (the file is byte-identical across the three trees), but the reader it laid, `include_str!("../data/zones.json")`, is refused by the seed's own lints, so every turn rewired `zones()`: twice into a raw-string constant in a module of its own (the deny-list's first branch, the rows intact), once into a `DocumentStore` read (its second branch, the rows unreachable). The omnia reader read the fence; the layout contradicted the seed. Fixed after the arm, below.
- **D3 holds where it can be read: two of three.** On runs 1 and 3 no placement fails on the zone, where every express-orders arm before failed 26 on it; `place-unzoned-postcode` on run 3 reaches the rows and refuses the postcode the table lacks. Run 2's `DocumentStore` detour consults the rows on no placement. The 26-scenario mask moved rather than lifted, since the pricing path fails earlier on the catalogue read on two runs and on the detour on the third.
- **D4, the classes behind the mask, in order of weight.**
  - **The store's shape: three of three, and specify-side.** `payload`, `order_json`, `body`: each fresh design holds no column list for `orders` — no `INSERT INTO orders (…)`, no `subtotal_cents` — while the evidence does (`call` at `src/repositories/orders.ts#L94-L114`, the fourteen columns spelled on runs 2 and 3) and the `06-05-54Z` design kept it, where 2 of 3 rebuilt trees honoured it. The design-draft turn paraphrases the statement away; the builder then stores the order as one JSON column, and every read of the oracle's schema is a `500`. The lever is the engine's: the SQL a `call` claim spells (`INSERT INTO`, `CREATE TABLE`, `SELECT … FROM`) carried into the design's `## Data` by code, as the `Type:` fence carries a table, so no model copies a column list. A build-side `schema_drift` check has nothing to hold the tree to until the design carries the list.
  - **The catalogue row's `active`: two of three** (1 of 3 on the baseline, 0 of 3 on the gate arm, so 3 of 9). A `FromRow` struct with `active: i64` over a `BOOLEAN` column, every placement a `500`. The design's `Type: Catalogue` spells `active: boolean` and the laid `pub struct Catalogue` has `active: bool`; the row struct (`CatalogueRow`) is the turn's own. A check over a `FromRow` or `query_as` struct whose field's type disagrees with the laid design type's field of the same name is proposed, the repair the design type's kind.
  - **The default code: two of three** (1 of 3 on the gate arm, so 3 of 6). `bad_request!` and `not_found!` where the design's mapping spells `invalid-request` and `not-found`: 26 macro uses on run 1, 3 on run 2, 0 on run 3. A check over a `bad_request!`-family macro in a filled handler of a slice whose design maps that status to a code is proposed, the repair `Error::<status>("<code>", ..)`.
  - **The gate's reading: one of three.** The reader's gate words found no path on run 3's design, so no gate was laid and `start` fell to 2/4, the first miss over four designs (the `06-05-54Z` design three times and runs 1 and 2 here, `start` 4/4 on all five). Fixed after the arm, below: the prefix falls to the rule paragraphs' `bearer` sentences where the gate sentences spell none (`omnia_gate_bearer_prefix`).
  - **The `Json` extractor's `422`: two of three** (`set-tier-invalid` on runs 1 and 3, `amend-unknown` on run 2). A wire enum typed as a Rust enum, or a required field, is refused by the extractor as `422` before the handler's own `400` can answer. Recorded; the design's mapping says `400 invalid-request` for a malformed body, and the repair is a `String` field the handler checks, or the `Json` rejection mapped.
  - **The order of checks: one of three.** `amend-unknown` on run 3 validates the body before the lookup and answers `400` where the oracle expects `404`. Recorded.
  - **Rejections** 1, 3, 2, each corrected within its round; `broad_bounds` at the health slice on every run, as on every arm.

**Reading under the rule.** D1 holds and D2 fails, so the data table is the omnia reader's lever still, but not where the rule pointed: the reader read the fence whole and the layout it laid is one the seed's `clippy.toml` refuses. The change made after the arm lays the rows as the deny-list's own first branch: `crates/<stem>/src/<snake>_data.rs`, one `pub const JSON: &str` raw string of the rows, declared `pub mod <snake>_data;` in the entry's list beside the part, the reader `serde_json::from_str(crate::<snake>_data::JSON)` — what two of the three turns wrote for themselves — held line for line as the file was (`omnia_table_laid`, `omnia_table_held`). The gate reader's `bearer` fallback is the second change. Neither is measured yet: the next arm is this one again over the two changes, its predictions D2 as written with the module in the file's place, `start` 4/4 on three of three, and the zone class gone on every run that reaches the lookup; the store's shape is the next specify-side lever, in [decoders.md](decoders.md#the-assigned-shape-and-the-scenarios-precedence)'s company.

#### Results, the arm again over the two changes

Three fresh runs over `express-orders` under `composer-2.5`, the card `2026-11-08T16-40-02Z`, on the engine at `f8a67370` and both components rebuilt from the working tree (the typescript walk's assignments; the omnia data module and the `bearer` fallback). Runs 1 and 3 cut 8 slices (in 7 and 8 waves), run 2 cut 6 in 4. Read as the first arm was.

| run | oracle | customers · health · orders · start | the rows in the tree | the gate | what masks `orders` | rejections | build |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 10/57 | 1 · 3 · 2 · 4 | `crates/orders/src/zones_data.rs`, 321 rows, `zones()` reading `crate::zones_data::JSON`, neither edited by the turn | laid in `customers`, filled, called from every `/api` handler of both stems | one field: the turn filled the scaffold's empty `Post017Input {}` marker for `POST /api/customers` with `email`, `name`, and `tier` as required `serde_json::Value`s, where the source defaults the tier (`z.enum([..]).default("standard")`) and the oracle's create body omits it, so every creation is `422 missing field tier` and 51 scenarios fail at their first step; the 14-column `orders` store honoured | 1: SLICE-004 `broad_bounds` | 2044s |
| 2 | 27/57 | 10 · 3 · 10 · 4 | the same | laid from the `bearer` sentences: the design's six gate sentences spell no path, so the first arm's run 3 would have laid nothing here | the catalogue read copied from the design's `call` verbatim, `WHERE sku = ANY($1)`, bound to one comma-joined `DataType::Str`, which the store refuses (`no such function: ANY`; `DataType` has no array, and the other trees query `WHERE sku = $1` per sku) on 27 of the 30; the order stored whole in a `payload` column on 2 (`amend-unknown`, `get-unknown`); `place-unzoned-postcode` `400` for `502` | 1: SLICE-004 `empty_misses` | 1059s |
| 3 | 51/57 | 9 · 3 · 35 · 4 | the same | laid, filled, called | the five left: `set-tier-invalid` and `list-bad-state` refused by the `Json` and `Query` extractors over a Rust enum (`422`, the query's as a non-JSON body); `place-rates-503` and `place-rates-empty` answering `bad_gateway!`'s `bad_gateway` for the mapping's `upstream-unavailable`; `place-rounding-half-up` 547 for 548, GST truncated (`cents * hundredths / 100`) where the source rounds half up; `place-unzoned-postcode` `400` for `502` | 0 | 1473s |

- **D1 holds on three of three**, as before.
- **D2 holds on three of three.** The scaffold laid the data module with every row and the reader over it, and no turn edited either; `include_str!` appears in no tree. The lever's defect is closed.
- **D3 holds on three of three.** No placement fails on the zone: run 3's 35 passing `orders` scenarios include every `place-*` the first arm masked, and both runs that reach the lookup refuse postcode `1000` from the table. The oracle expects `502` there rather than `400`: the source throws its `UpstreamError` for a postcode outside every zone (`lib/shipping.ts#L22-L23`), while every specification states `rejects a ship-to postcode that falls outside every delivery zone` with no status and the design's mapping lists it among the validation rejects, so the `400` is the claim's loss of the error's class, not the build's; every run that reaches it, here and on the first arm (3 of 3), specify-side.
- **`start` 4/4 on three of three**, the gate laid by the scaffold on every run, on run 2 from the `bearer` sentences alone, the first arm's miss.
- **The oracle moved from 16, 28, 26 to 10, 27, 51.** Run 3 is the first express-orders tree past 31: the mask is lifted and the five failures are five classes, one scenario each. Runs 1 and 2 are each one defect wide: a required body field and a SQL shape, each masking the rest.
- **The classes, counted with the first arm's.**
  - **The store's shape: one of three** (4 of 6 across the two arms). Run 2's `payload` column; runs 1 and 3 spell the fourteen columns, from the `Order` type's fields, since no fresh design carries the `INSERT INTO orders (…)` list still. The specify-side lever stands as proposed.
  - **The default code: two of three** (5 of 9 across the arms, 1 of 3 on the gate arm): run 1's 49 `bad_request!`-family uses, run 3's one `bad_gateway!` where the mapping spells `upstream-unavailable`; run 2 writes every code through `Error::<status>("<code>", ..)`. A check is proposed for the third time and should be built next: `default_codes`, over the `bad_request!`-family macros (and `bad_gateway!`) in a filled module of the slice where the design's mapping paragraph spells a code for that status, the repair `Error::<status>("<code>", ..)`, the mapping read as the gate's `code` is (`quoted_after` the status).
  - **The extractor's refusal: one of two readable** (3 of 5 across the arms; run 1's customers are masked before the tier is read). A wire enum typed as a Rust enum in a `Json` or `Query` extractor answers `422`, or a plain-text `400`, for the mapping's `400 invalid-request`. Recorded again; a check over an `enum`-typed field of an extractor's input where the design maps a malformed body to a code is the candidate.
  - **The catalogue row's `active`: zero of three** (2 of 6 across the arms). Not seen here.
  - **A required field the source defaults: one of three.** The design's `Type: CreateCustomer` is the opaque alias `type CreateCustomer = z.infer<typeof createCustomerSchema>;`, since the schema is a `const` initialised by a call, which the survey's table rule sets aside; one of the first arm's specifications carried the default in a scenario's `given` and none of this arm's does, so the turn had the scaffold's empty marker and no fact. Specify-side: the schema a validation library declares (`z.object({..})`) is the body's shape and belongs in the `type` claim.
  - **The source's SQL copied with a parameter shape the capability lacks: one of three.** `= ANY($1)` over a joined string. Recorded.
  - **The totals' rounding: one of one readable.** `Math.round` in the source, integer division in the build, and no specification spells the rounding. Specify-side.
  - **Rejections** 1, 1, 0.

**Reading under the rule.** D1–D3 hold on three of three, so the data table stands: the rows reach the design whole and the tree as a constant no turn rewrites, and the zone mask is gone. `start` holds on the design the first arm's reader missed. With the mask lifted the classes separate: the default code recurs at 5 of 9 and gets its check; the error class a claim drops (`UpstreamError` to `rejects`), the default a schema declares, and the rounding a statement omits are three specify-side losses of one kind, a fact the code states and the claim paraphrases, in the store's shape's company.

#### The file again, under the lifted ban

The exemplar lifted the `include_str!` / `include_bytes!` entries from the seed's `clippy.toml` (`omnia-exemplar` `2555e25f`, the pin moved in `Cargo.lock`; the host-boundary entries stand). The ban was a data-placement policy the lints carried, and it was the one reason the first arm's file shape became the data module: with it gone, the layout goes back to the file the first arm laid, since a JSON file is the rows as the source spells them and a Rust module of one raw string is the same rows behind a hash fence, a `pub mod` line, and a path the turn must spell. The scaffold lays `crates/<stem>/data/<snake>.json` (the rows under their wire keys, one object per line, the array alone) and the reader `serde_json::from_str(include_str!("../data/<snake>.json"))` in the part; the entry's list gains no line, the brief names the file and the reader finished, and the file is guarded row for row as the module was (`omnia_table_laid`, `omnia_table_held`). The rule the ban stated moves into the prose: a reference table is embedded, a per-deployment value is a setting, a secret is read at use, and a document that changes at runtime is `DocumentStore`'s. A tree initialised under the old seed carries the old `clippy.toml`, which `static_drift` reports at its next verify as the template's drift; a fresh `--build` starts from the new seed.

The arm is the second arm's again, three fresh `--build` runs over `express-orders` under `composer-2.5` on both components rebuilt from the working tree, with the `16-40-02Z` trees as the control:

```bash
CURSOR_MODEL=composer-2.5 EVAL_RUNS=3 cargo run -p evals -- --build --target omnia express-orders
```

##### Predictions

- **D1, the design.** As before: `Type: ZONES` fenced with its 321 rows on three of three.
- **D2, the tree.** `crates/orders/data/zones.json` with 321 rows, byte-identical from the scaffold to the seal, and `pub fn zones()` reading it through `include_str!("../data/zones.json")` as laid, on three of three; no `_data.rs` module, no raw-string constant, no `DocumentStore` read, and no `disallowed_macros` finding in any slice's loop (`run-N.build.stderr`).
- **D3, the zone class.** Gone on every run that reaches the lookup, as on the second arm.
- **D4, the rest read, not predicted.** The classes behind the mask counted as the second arm's were; `start` 4/4 where the gate's prefix is read.

##### Decision rule

- **D2 fails on a `disallowed_macros` finding:** the seed the arm built over is not `2555e25f`'s; the staged project's `clippy.toml` is read and the pin checked before anything else is read.
- **D2 fails with the reader rewritten and no finding:** the turn moved the rows for a reason of its own; the rewrite quoted beside the brief's sentence on the file, and the file shape stands unless the rewrite recurs on two of three.
- **D1 or D3 moves against the second arm:** read as a fresh-revision variance first (each run seals its own revision), the design and the specification compared before the tree.
- **D4:** the classes counted; totals alone decide nothing.

##### Results

Not yet run, and superseded by the round below: at its revision the scaffold lays no data table, so its file shape has nothing to measure.

### The whole assignment

The first express-orders build graded since the engine began building one assignment rather than a plan of slices ([the protocol](README.md#protocol)), [#269](https://github.com/augentic/emery-adapters/issues/269). The record so far is all slice builds: the baseline 10 of 57 against its own 102 of 102 host checks; then 29, 28, 29; 31, 31, 26; 16, 28, 26; and 10, 27, 51 over the two data-table fixes. Now every requirement reaches `emery-omnia` as one assignment: the adapter's `Init`, its scaffold, one build turn, one verify turn, and one repair build where the first verdict fails ([augentic/emery#480](https://github.com/augentic/emery/issues/480)). The result is the baseline for [augentic/emery#544](https://github.com/augentic/emery/issues/544) and the small-model rungs of [augentic/emery#432](https://github.com/augentic/emery/issues/432).

The round is a baseline, not an arm: nothing in either repository changes for it. Two things the slice rounds relied on are gone at this revision, which the predictions below read against:

- **No data table laid by code.** The scaffold at `853f2ad9` lays no `zones` table, file or module, so the 321 `ZONES` rows reach the tree only as far as the specification carries them and the build turn copies them.
- **One turn for the whole service.** The slice rounds' build walls (1059–2044 s) were spent over 6 to 8 turns. One turn now holds them all, under the backend's per-turn caps.

Pins, held for all three runs:

| Piece | Revision | SHA-256 |
| --- | --- | --- |
| this repository | `853f2ad93cf5f0e1e47015761a2abec6ded71f04`, the runner unchanged | — |
| `emery` 0.39.0 release binary | augentic/emery `cd676538777580788551c76c82eaf1698f591970` | `a3ca9c01a0eb5fca0b50072df40bd094fd82871f7d699b6d58141a38a7730b4e` |
| `emery_typescript.wasm` | `853f2ad9`, rebuilt for this round with `cargo build --locked --release -p emery-typescript --target wasm32-wasip3` | `a9e1b49a4e921fbca49bbb636f95fec4c56c8669b995e4a61b810ec9659feb9f` |
| `emery_omnia.wasm` | `853f2ad9`, the build #262's pilot ran | `ccd5dcd705ba915016c788d5005fb8f17d6c8cef407701513f6fbe7ca98b7320` |
| `emery-sdk` in both components | augentic/emery `cd676538777580788551c76c82eaf1698f591970` (`Cargo.lock`), the engine's revision | — |
| `omnia-template` | augentic/omnia-exemplar `c0e94a44a1d178444cc61d02ba23322c3dabe59d` (`Cargo.lock`) | — |

The model is `composer-2.5`. `CURSOR_MAX_TOOL_CALLS` is unset (the backend's 128), and the build rung is the runner's `1200/240`. The runs use a private `HOME` laid as #262's pilot laid one ([the pilot's recipe](https://github.com/augentic/emery-adapters/issues/262)): APFS clones of the `stable` and `nightly` toolchains under `~/.rustup`, the `rustup` proxies alone under `~/.cargo/bin`, and the adapter store under `~/.emery/adapters`. The backend key is in the environment only. The fixture is the checked-in `evals/cases/express-orders/fixture`. The one command:

```bash
CURSOR_MODEL=composer-2.5 EVAL_RUNS=3 cargo run -p evals -- --build --target omnia express-orders
```

The oracle is read from each run's `run-N.fidelity.md` under `## Reference comparison`. A run with no candidate standing has no oracle reading, which is recorded as not run, never as 0.

#### Predictions

- **W1, the budget.** The build turn finishes inside its budget on at least two of three runs: no `timeout` or `inactive` cut, and neither its tool calls nor its correction rounds exhausted. Each run that finishes leaves a candidate for the host checks and the oracle, published or named by its failure.
- **W2, the oracle by group**, on each run with a candidate:
  - `start` 4/4 on at least two of three, since the scaffold lays the `/api` gate;
  - `health` 2–3/3;
  - `customers` 6–10/10;
  - `orders` 0–20/40.
  
  Total 10–35 of 57, read as a band. No run passes the slice record's best, 51.
- **W3, the zone class returns.** With no table laid, the placement path fails on the zone on at least two of three runs: an unseeded `GET /rates` under an invented zone, or postcode `1000` zoned. That masks at least 20 `orders` scenarios on each such run.
- **W4, the slice era's classes recur.** Each of these is seen on at least one run of three: the default code (a `bad_request!`-family macro where the mapping spells a code), the store's shape against the schema (an invented or missing column), and the extractor's `422` over a Rust enum.
- **W5, the self-report gap stands.** Every run whose verdict passes reports every check passed, while its oracle is under 57.

#### Decision rule

The pass rule for the round is that it stands as the baseline when all three runs ran under the pins above, and each records its outcome: the oracle by group from `## Reference comparison`, or the reason none stands (no candidate, a turn cut or exhausted). The totals do not decide whether it passes.

- **No `## Reference comparison` on a run with a candidate:** the runner no longer reads the oracle on a `--build` card. The first failing command is recorded, and the fix carries a unit test under `evals/src/tests/`. Only then does the runner change.
- **W1 fails on two of three:** the turn's budget is the first lever for #544 and #432. The classes behind it are recorded, not proposed.
- **A failing class on two of three runs** is proposed as exactly one of:
  - a rule the adapter can lay or check in Rust;
  - a fault on the specify side;
  - the model's judgement.
  
  One occurrence is recorded, not proposed.
- **W3 fails**, with no zone class on two of three: the specification's carriage of the table is read from each run's review before the tree. The slice rounds' data-table lever is closed for this revision.
- **No discretionary repeat.** An access or configuration blocker stops the round. The runner's own retry of a backend refusal before any claim is the protocol's, not a repeat.

#### Results

**No build ran.** On all three runs the engine refused `emery change` with `proposal-unresolved` and saved nothing. The runner graded the accepted claims and recorded `spec-draft` as the last turn. It had no proposal to review or build.

Card `2026-12-22T20-52-55Z` came from one invocation, 20:52:53–21:04:30 UTC. The command used `--locked` in addition to the flags above:

```bash
CURSOR_MODEL=composer-2.5 EVAL_RUNS=3 cargo run --locked -p evals -- --build --target omnia express-orders
```

All three runs used the pins above and Omnia `0.40.0`. The preflight found `cursor-sdk-bridge` on `PATH` and checked the toolchain in the private `HOME`: `rustc 1.100.1` for `aarch64-apple-darwin`, Clippy `0.1.100` and `rustfmt 1.13.0-nightly`. The run's environment held only what it needed:

- `EMERY_BIN`, `EMERY_TYPESCRIPT_WASM` and `EMERY_OMNIA_WASM`, pointing at private copies of the pinned binary and components;
- `CARGO_TARGET_DIR` set to the round's own target directory, so no other build's output was shared;
- the private `HOME`, whose adapter store the runner created when it staged the components;
- the backend key, through the environment alone.

| run | `change` | wall | completions | claims (req · crit) | recall req · crit | surfaces | what refused it |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | exit 1, `proposal-unresolved` | 240 s | 10 | 145 (63 · 27) | 21/23 · 5/6 | 4/4 by entry | two readiness conflicts (`start.health-ready.store-ok` against `health.get-ready.store-up`, `start.health-ready.store-fail` against `health.get-ready.store-down`); `start.json-body-limit` `SCN-001` unevidenced |
| 2 | exit 1, `proposal-unresolved` | 194 s | 10 | 129 (61 · 21) | 23/23 · 5/6 | 4/4 by entry, no `/api` prefix | one readiness conflict (`start.health-ready` against `health.get-ready.probe-bound`); `start.json-body-limit` `SCN-001` unevidenced |
| 3 | exit 1, `proposal-unresolved` | 259 s | 10 | 150 (72 · 29) | 23/23 · 6/6 | 4/4 by entry | one readiness conflict (`start.health-ready-probes` against `health.get-ready.report-probe-outcomes`); `start.json-body-limit` `SCN-001` unevidenced |

Each survey found 13 surfaces: the `start` bootstrap and 12 HTTP routes. The score counts distinct entry and stem pairs, not route paths. Each run stayed on the first budget rung (`600/120`) for one survey, four extractions, one `grouping` turn and four `spec-draft` turns.

**W1–W5 remain untested.** The walls measure `change` alone. No run started a build turn or produced a `covered` report. Tests, host checks and the oracle for all four groups were **not run**, not zero. No candidate existed to test whether `--build` reads the oracle, so the runner is unchanged.

The failures, classified as the earlier rounds classified theirs:

- **Readiness conflicts: 3 of 3, specify side.** Both `start` and `health` claimed behaviour for `GET /health/ready`. The engine grouped each pair above as one new requirement and reported a conflict between claims from `typescript` at rank 3. In run 2 one claim described the response and the other the probe timeout. The earlier slice builds passed all three `health` scenarios on every run.
- **Unsupported scenario outcome: 3 of 3, specify side.** Each `start.json-body-limit` claim states a 256 KB limit. The engine reported that no source supported the outcome of `SCN-001` for `REQ-NEW-2`. The refusal does not give the drafted outcome.
- **Missing `/api` prefix: 1 of 3, specify side, recorded only.** Run 2's survey omitted the mount on all ten `customers` and `orders` routes. The refusal did not cite it.

**Decision.** The round meets the preregistered rule for recording a baseline: three pinned runs, no repeat and a reason for each missing candidate. It establishes where specification stopped, not the build baseline #544 and #432 need. Neither refusal tests the `omnia` adapter.

The next action is the maintainer's: the two recurring failures go to their own issue, with these runs as the reproduction. After a fix, the command in Results runs again with the same build predictions.

#### The fresh round

The same measurement again, after the two refusals' fixes: augentic/emery#683 with [#288](https://github.com/augentic/emery-adapters/issues/288) for startup claims that cite a route's handler, and augentic/emery#682 for an explicit limit read as a missing outcome. The 57 scenarios, the predictions W1–W5 and the decision rule above stand unchanged. Only the pins move, to one matching engine and component set:

| Piece | Revision | SHA-256 |
| --- | --- | --- |
| this repository | `ad18b3e732df5677f58e7c60bb0a74d2a36cf595`, the commit that lands #288, the runner unchanged | — |
| `emery` 0.39.0 release binary | augentic/emery `129d28654a0f0e03f10e05359c05a5ae645cf8e5`, the revision that commit's `Cargo.lock` pins for `emery-sdk` (Wasmtime 52.0.1) | `24a100fdf69bfda34b1957fa48946d85aeb9cb53a2d96dba31d9c13f6a18216e` |
| `emery_typescript.wasm` | that commit, built `--locked --release` for `wasm32-wasip3` | `41a6ae1bd576cf1e5149cee043f2ee9421939fa6609eb0930381ca1f588e9ae6` |
| `emery_omnia.wasm` | that commit, built the same way | `58916cf2e90048596b1318da38ce1d9b2c90031af5b7080f0146c5a26c9a9a63` |
| `omnia-template` | augentic/omnia-exemplar `c0e94a44a1d178444cc61d02ba23322c3dabe59d` (`Cargo.lock`) | — |

The pins were read from the built artefacts before any turn was spent. The oracle tree stays the one this round was predicted over (`92a030cf…`, 57 scenarios), and the runner stays unchanged. The model is `composer-2.5`, the budget variables stay unset, and the private `HOME` is laid as above. The command is the one in Results. Its binary is built first with no backend key in the environment, then run directly, so no build script sees the key.

##### Results

The first invocation, card `2026-12-23T06-05-18Z` (06:05:17–06:05:19 UTC), stopped on a configuration error before any turn: every run exited `3` (`server_error`) in 0 s, with 0 completions, so no claim, proposal, build or oracle exists. The engine could not read the target repository's configuration, because Git was refused `Operation not permitted` on `~/.config/git/config` under the private `HOME`. That `HOME` was spelled through a symbolic link in the checkout's path. A keyless `--facts` run under the same binaries passes that step once `HOME` and the checkout are spelled by their canonical paths. That is the harness's spelling, not a result of the engine, the adapters or the model. Under the stop rule it was not repeated without the maintainer's clearance.

The maintainer cleared one corrected invocation. It runs through the same wrapper with two lines changed: the private run directory and the checkout spelled by their canonical paths (`…/emery-adapters/target/i269b/…`). Every other input stays as pinned above, so attempt 1 stays recorded as not run.

The corrected invocation is card `2026-12-23T06-08-21Z` (06:08:21–08:06:20 UTC). Every run specified a proposal, and no build passed its verification. Every build ended at the 1200 s completion cap: run 2 on its build turn, runs 1 and 3 on the repair turn after a failed verification.

| run | `change` | proposal (changes) | build | first build turn | verification | repair turn | candidate | host checks |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | ok, 266 s, 11 completions, 163 claims | `f862fcc1…` (81) | `bad_request` after 2278 s | finished in 763 s, one correction; reported `covered` 15, `uncovered` 66, 9 files written | 106 checks, 106 unmet | timed out at 1200 s | `a7cc423d` | clippy 0, test 0 (4 passed; 92 test names, the scaffold's scenario tests left `#[ignore]`), wasm build 0 |
| 2 | ok, 239 s, 10 completions, 141 claims | `af29d3a6…` (62) | `bad_request` after 1209 s | timed out at 1200 s | — | — | none | not run |
| 3 | ok, 206 s, 10 completions, 153 claims | `48d8f18f…` (68) | `bad_request` after 2262 s | finished in 781 s, one correction; reported `covered` 0, `uncovered` 68, 10 files written | 94 checks, 94 unmet | timed out at 1200 s | `34afaecf` | clippy 0, test 0 (4 passed; 78 test names), wasm build 0 |

**The oracle as the run recorded it: not run, on both candidates.** The runner's harness panicked before any scenario: "guest `guest` is missing grants". Since Omnia 0.40, a deployment refuses a guest without a grant policy, and the harness built its guest with none. This is the runner condition the issue names, recorded on the issue with the first failing command. The fix gives the harness's guest an explicit policy, in `evals/harness/guest.rs`:

- the WASI interfaces an omnia guest imports, `wasi:{cli,clocks,http,random}`;
- the omnia interfaces its handlers import, which the harness serves in memory or with scripted doubles: `omnia:{config,identity,keyvalue,messaging,otel,sql,websocket}`, the identity and the websocket among the scripted;
- the one upstream host the harness's scripted HTTP double answers, `api.test`;
- no host variable, mount, other guest, or other package.

Both harnesses boot under this one policy. The fixture probe's outbound HTTP and its websocket sink are scripted doubles as well. `oracle_guest_grants` under `evals/src/tests/` held the old constructor red, and holds the policy and its refusals.

The readings below ran first under a narrower policy: the nine packages both candidates import with functions, without `omnia:identity` and `omnia:websocket`. A review of the pull request found that a guest importing a package the harness doubles would then be refused, and its reading would show as not run. So the policy also grants the two packages the harness serves with scripted doubles that no candidate imported, `omnia:identity` and `omnia:websocket`. Neither candidate imports `omnia:identity` or `omnia:websocket`, and a confirmation reading under the final policy repeats both readings exactly.

**The oracle read again offline, with the fixed runner.** No model calls were made. Each candidate was read from a fresh directory holding copies of its run's build output, its repository linked read-only, and dependencies offline. The recorded card is unchanged. Both readings answered all 57 original scenarios with no grant refused. The confirmation readings under the final policy answered the same 57 with identical outcomes.

Two deviations from the issue's wording are recorded here.

- **The runs used the prebuilt runner, not `cargo run`.** They are the same binary `cargo run` builds, built with no backend key in the environment and then run directly, so no build script saw the key.
- **These readings are not the runs' own.** Both runs with candidates record their oracle as not run in `fidelity.md` (exit 101). The readings below are a separate `--oracle` comparison over the identical candidates, with the fixed harness.

The live runs and the offline readings ran from two checkouts.

- **The live runs** ran from this repository at `ad18b3e7`, the pinned revision above. Their runner embeds the unfixed harness and writes its cards under that checkout's `target/eval/`.
- **The offline readings** ran from a second checkout holding the fixed harness. The runner embeds `evals/harness/` through `include_str!`, so it is built again there with no backend key before any reading. It resolves `--oracle <card>` under the compiled-in repository root's `target/eval/`, so each scratch card sits under the second checkout. The recorded card and its candidates stay where the live run left them.

```bash
# the live runs, from the checkout at ad18b3e7
# components and runner, with no backend key
cargo build --locked --release -p emery-typescript -p emery-omnia --target wasm32-wasip3
cargo build --locked -p evals                  # <live-runner>/debug/evals

# the engine, with no backend key, at augentic/emery 129d2865
cargo build --locked --release --bin emery

# the three runs: the runner run directly, the key in the environment alone
CURSOR_MODEL=composer-2.5 EVAL_RUNS=3 \
  EMERY_BIN=<emery> EMERY_TYPESCRIPT_WASM=<typescript> EMERY_OMNIA_WASM=<omnia> \
  <live-runner>/debug/evals --build --target omnia express-orders

# the offline readings, from the checkout holding the fixed harness
# the runner again, with no backend key, into a target of its own,
# so it embeds the fixed harness
CARGO_TARGET_DIR=<fixed-runner> cargo build --locked -p evals

# per run tag holding a candidate (run-1 a7cc423d, run-3 34afaecf): a scratch
# card under this checkout's target/eval, whose run-1 is that run's build output
# and repository in the live checkout
card=<live-checkout>/target/eval/2026-12-23T06-08-21Z/express-orders
scratch=target/eval/<scratch>/express-orders
mkdir -p "$scratch/.emery/vcs/repos"
cp "$card/<tag>.build.stdout" "$scratch/run-1.build.stdout"
cp "$card/<tag>.build.stderr" "$scratch/run-1.build.stderr"
ln -s "$card/.emery/vcs/repos/<tag>" "$scratch/.emery/vcs/repos/<tag>"
CARGO_NET_OFFLINE=true <fixed-runner>/debug/evals --oracle <scratch> express-orders
```

`--oracle` reads a card's `run-1` alone, so each tag gets its own scratch card, never the recorded one.

| run | oracle | customers · health · orders · start |
| --- | --- | --- |
| 1 (`a7cc423d`) | 11/57 | 3 · 3 · 1 · 4 |
| 2 | no candidate: not scored | — |
| 3 (`34afaecf`) | 12/57 | 1 · 3 · 4 · 4 |

The failures, classified:

- **A required field the source defaults: 38 scenarios on each reading, specify side.** The customer create body requires `tier`, which the source defaults. Each of the 38 stops at a create that omits it, with `422`. Scenarios whose create sends a tier get past it: `customers/create-vip` passes on both readings, and `orders/place-trade` and `orders/place-vip-beats-bulk` reach their placement step.

  Where the default was lost was read later from the saved output of runs 1 and 3: the extraction answers, the reviewed proposals and the candidates. Observed:
  - **Extraction kept it.** Each run's `customers` answer holds a `criterion` at `src/schemas/customers.ts#L5-L9` stating that the tier is one of `standard`, `trade` or `vip`, defaulting to `standard` when omitted (`customers.post.body-validation.create-schema` on run 1, `customers.post.reject-invalid-body.schema` on run 3). The tier update's criterion says its tier is required. The requirements say only that the requested tier is stored. These files are the model's answer for each seam, saved before code joined its claims to the evidence, so they carry none of the `type` claims code adds.
  - **The proposals lost it, the first observed loss.** Each proposal cites that criterion under the create's validation requirement: `REQ-018` in `f862fcc1…`, `REQ-021` in `48d8f18f…`. Its scenarios reject a bad email, a bad name and a tier outside the three. No statement or scenario in either proposal says what an omitted tier does.
  - **The candidates followed the proposals.** `CreateCustomer` in `a7cc423d` and `CreateCustomerInput` in `34afaecf` declare `tier` as required, with no default.

  Inferred, not observed: which engine step dropped the default, and that a proposal stating it would have built an optional field. The 38 stops are the offline readings above, not the runs' own. So the proposal below, a default carried in a `type` claim, answers a loss the evidence does not show. [augentic/emery#744](https://github.com/augentic/emery/issues/744) carries the regression, and `typescript::request_defaults` guards what the adapter lends the extraction.
- **The store's shape against the schema: both readings, specify side.**
  - Run 1 reads an invented `data` column from `orders` (4 scenarios: `get-unknown`, `list-bad-customer`, `list-bad-state`, `list-page-0`).
  - Run 3 reads an invented `body` column (2: `amend-unknown`, `get-unknown`) and the catalogue's `price_cents` (2: the two placements past the create).
- **The default code: run 3 alone (3 scenarios), an adapter rule.** `not_found` where the mapping spells `not-found`.
- **A body's wire keys and fields: run 1 alone (4 scenarios), the model's judgement.**
  - The placement body requires `customer_id` where the source spells `customerId` (3: `place-trade`, `place-unknown-customer`, `place-vip-beats-bulk`).
  - The amend body requires a `version` (1: `amend-unknown`).

That accounts for run 1's 46 failures (38 + 4 + 4) and run 3's 45 (38 + 4 + 3).

**Where the column names were lost** ([#305](https://github.com/augentic/emery-adapters/issues/305)). The store's shape was traced offline through the card's saved artefacts for runs 1 and 3, with no turn spent. Each stage is a different kind of record:

- **Extraction answers.** `run-N.evidence-typescript-{0..3}.json` hold the model's claims for each seam as the claim gate accepted them, before the adapter joins its own. They hold no `type` or `endpoint` claim.
- **Joined extraction output.** This was not saved. The engine's log records only its counts: run 1 `claims=205`, of which `type=30` and `endpoint=12` are the code's. From the code, the types include the exported `Catalogue` and not `OrderRow`, which is not exported. A row type is a declaration, not a statement of which table holds its fields.
- **Proposals.** `run-N.review.json` hold requirements alone: 81 and 68, with no decision and no contract. The log shows no design turn: survey, evidence, spec-draft and grouping.
- **Candidates.** `a7cc423d` and `34afaecf` carry an empty `spec/design.json` and `spec/contracts.json`.

Observed at each stage:

| Table | Extraction answers | Proposal | Candidate query |
| --- | --- | --- | --- |
| `catalogue` | both runs: a `call` at `src/repositories/orders.ts#L53-L56` quoting `SELECT sku, description, unit_cents, weight_grams, active FROM catalogue …` | no catalogue column; `price_cents` appears once, as the shipping quote's field | run 1 `SELECT sku, cents, active`; run 3 `SELECT sku, price_cents, active` |
| `orders`, insert | run 1: a `call` at `#L94-L114` listing all 14 columns; run 3: the same call abbreviated to `…, state, monetary columns, transitions, timestamps` | no column list; the stored fields described in words | run 1 `(id, customer_id, state, created_at, postcode, data)`; run 3 `(id, customer_id, state, body, created_at, updated_at)` |
| `orders`, update and reads | run 1: the update as a paraphrased `excerpt`; run 3: no claim of it; both: `SELECT * FROM orders`, which names no column | no column list; run 3 names `updated_at` in its concurrency requirement | run 1 `SELECT data FROM orders`; run 3 `SELECT body FROM orders` and `UPDATE orders SET body` |
| `customers` | both runs: all four statements quoted | no column list; the requirements name the email, name, tier and creation time in words | the source's columns on both runs |

Reading:

- **Neither proposal kept a table's columns.** No proposal carries a column list or ties a column to its table. A field named in a requirement's words is not a column of a table. The proposal is the first saved record after extraction, and it lacks the relationships the extraction answers quoted: the catalogue's on both runs, the order insert's on run 1, the customers' on both.
- **The earlier omissions are the model's.** Run 3's extraction abbreviated the order insert and left out the update. These are returned answers, not the adapter's code.
- **Run 3's `price_cents`.** Its catalogue `call` quoted `unit_cents`, and its candidate read `price_cents`.
- **Inferred, not observed:** run 3 borrowed `price_cents` from the quote requirement, and the candidates' customer columns match because the requirements' words happen to name them.
- **Limits.** The spec-draft request is not traced, so which claims it was given is unrecorded. The joined output is known only by its counts and the code.

`typescript::query_columns` guards what the adapter supplies: each statement as written at its line in the extraction turn, and no code claim naming a table, an alias, or a computed column. Carrying the evidenced columns into the proposal is [augentic/emery#745](https://github.com/augentic/emery/issues/745).

**Reading under the rule.**

- **W1 holds, 2 of 3.** The build turn finished on runs 1 and 3, each after one correction round, with its tool calls and rounds not exhausted, and each left a candidate. Run 2's build turn was cut at the 1200 s cap. W1 names the build turn alone. The repair turns are recorded beside it: both runs that reached one hit the same cap. So does what the finished turns did: they covered 15 of 81 and 0 of 68 records, and their verifications failed every check (106, 94).
- **W2 fails on `customers` alone.** `start` 4/4 and `health` 3/3 on both readings, `orders` 1 and 4 (in 0–20), and totals 11 and 12 (in 10–35, none past 51). `customers` 3 and 1 miss the predicted 6–10.
- **W3 fails.** No zone failure was observed on either scored run, and run 2 left no candidate. Under the rule, the slice rounds' data-table lever is closed for this revision.

  The rule's inspection is recorded as evidence, not as a measured class.
  - None of the three proposals carries the table's rows: no `ZONES` fence, no contract, no row. The requirements state zones only as inclusive postcode ranges.
  - Both built trees substitute a two-row `zones.json` (postcodes `1000`–`1999` and `6000`–`6999`) for the source's 321 rows.
  - The zone behaviour went untested, because earlier failures stop every placement first. The missing rows are a possible specify-side risk for a later round. They are not a failing class here and do not change the decision.
- **W4 fails on its third class.** The default code (run 3) and the store's shape (both) are seen. The extractor's `422` over a Rust enum is not: `customers/set-tier-invalid` stops at its create on both readings, and a missing field is not that class.
- **W5 is not read.** No verdict passed. The candidates' own tests still pass (4 of 4), while the oracle fails 46 and 45 of 57.

Under the decision rule, a class on two of three runs is proposed. Run 2 left nothing to read, so both classes seen on runs 1 and 3 are:

- the required field the source defaults, specify side: the default a validation schema declares belongs in the body's `type` claim (a recurrence of [the data table](#the-data-table)'s class);
- the store's shape against the schema, specify side: the column list the source's SQL spells, carried into the design by code.

The default code and the body's wire keys are seen once each and recorded, not proposed.

### Delivery by milestone

[#307](https://github.com/augentic/emery-adapters/issues/307), under augentic/emery#712. The fresh round built express-orders as one assignment, and every build or repair ran out of time: two candidates, 11 and 12 of 57 offline. This round mines the service once and delivers that one change three times, milestone by milestone, each milestone reviewed and built alone ([Milestone delivery](../README.md#milestone-delivery-plan)). It asks how each milestone's verdict compares with the 57 independent scenarios, and which behaviours a recorded example reaches.

Written before any live artefact was built. Nothing in extraction, the fixture, the oracle, the `[plan]` table or the example format changes during the round.

#### Protocol

- **The plan.** The case's `[plan]`, `budget = 12`, `order = ["start", "customers", "orders"]`: the slicing rounds' budget, and the bootstrap first, then what `orders` reads.
- **One mining run.** `emery change` once at `600/120`, the ladder's first rung: no climb, and no rerun of a refused run. A mining run that reviews no change ends the round with no attempt.
- **Three attempts,** one after another, each a whole copy of the mined project. Before its first milestone the copy must hold the mined change at the digest `mined.json` records, and the target at the mined commit with no result branch. An attempt stops at the first step that does not publish, and nothing is retried.
- **The model and budgets.** `composer-2.5`. `CURSOR_MAX_TOOL_CALLS` unset (the backend's 128), builds at `1200/240`, the runner's defaults.
- **Examples.** None added by the operator. An assignment holds only the recorded examples independent mining yields. The external oracle is never their source.
- **The command,** run once, with `CURSOR_MODEL=composer-2.5` in the run's private environment and the key passed to the engine's processes alone:

  ```bash
  EVAL_RUNS=3 cargo run --locked -p evals -- --build --target omnia express-orders
  ```

Pins, frozen before spend:

| Piece | Revision | SHA-256 |
| --- | --- | --- |
| this repository | the runner's tested tree `9fc93f9df55cdc14de9972ee6334f533be036a50`, on `ee788b7` | runner `target/debug/evals` `ef7d7f7ae07a73f7c43db623858f96f2ffd0db5b79d5614a6b11ad990b4320d0` |
| `emery` release binary | augentic/emery `10ba0201`, with augentic/emery#749 and #750 | `e1216aaadd8038db7bfada17ebff157901ff76aaaa04a2d23bec554a92c1fdbc` |
| `emery_typescript.wasm` | this repository's tested tree, built `--locked --release` for `wasm32-wasip3` | `61928701ec8c4002bf01689c166fbe51316cc52e1e6c52f94dc5f205f3bd6e48` |
| `emery_omnia.wasm` | the same | `32b862f4cf5fdbd567f37a1eab032a92bbbb534413a623b89bb1f626d2618490` |
| `emery-sdk` in both components | augentic/emery `4350b470` (`Cargo.lock`); nothing an adapter binds changed up to `10ba0201` | — |
| `omnia-template` | augentic/omnia-exemplar `7b682f51` (`Cargo.lock`) | — |
| the fixture | tree `c4e2d1d4` | — |
| the oracle | tree `92a030cf`, 57 scenarios | — |
| the mined change | its digest, read when mining ends, before any attempt | `d85994e34cfc1cf99ccb025e7b5cac53371172582962a81aeff7bb2a3bf5b93d` (`mined.json`) |

#### Predictions

- **M1, the plan.** Mining reviews a change, and its review lists 5 to 9 milestones.
- **M2, the partition.** Every milestone an attempt opens holds exactly the requirements its plan entry lists.
- **M3, the first milestone** publishes on at least two of three attempts.
- **M4, the whole plan.** At most one of three attempts publishes every milestone.
- **M5, what a verdict judges.** Every published milestone after the first has checks judging requirements earlier milestones delivered.
- **M6, replay.** No assignment holds a recorded example, so replay effectiveness is unmeasured on every candidate.
- **M7, the oracle** over each attempt's last published candidate, a group read only where its behaviour was delivered whole: `start` 3–4/4, `health` 2–3/3, `customers` 6–10/10, `orders` 0–30/40. Read as bands. No total is predicted.
- **M8, the self-report gap.** On at least one attempt, a passing verdict stands beside a delivered group the oracle fails in part.

#### Decision rule

- **The round stands** when mining ran once under the pins, three attempts ran from copies that passed the guard, and each records its outcome: the milestones published and the reason it stopped. The totals do not decide whether it stands.
- **A partition that differs from the plan** (M2) is recorded as an engine finding before any oracle reading of that attempt.
- **A failing class on two of three attempts** is proposed as exactly one of: a rule the adapter can lay or check in Rust, a fault on the specify side, or the model's judgement. One occurrence is recorded, not proposed.
- **No candidate, or no observation, is not a zero.** A group whose behaviour was not delivered, or only partly, is not scored. A partly delivered group is read scenario by scenario, each mapped to the milestone that delivers its behaviour from the plan and the reviews, `[unknown]` where the mapping is ambiguous.
- **If no recorded example reaches an assignment,** replay effectiveness is reported as unmeasured, and the missing step is recorded under augentic/emery#712.
- **The historical readings stay apart:** 11/57, no candidate, and 12/57 are offline regrades of one-assignment builds, not like-for-like with this round.
- **No discretionary repeat.** An access or configuration blocker stops the round. Mining is never put again.

Replay reach, from the scenario files (the static counts #307 gives):

| Group | Scenarios | Multi-step | Seed an upstream reply | Use generated values |
| --- | --- | --- | --- | --- |
| Orders | 40 | 33 | 25 | 6 |
| Customers | 10 | 4 | 0 | 2 |
| Startup | 4 | 0 | 0 | 0 |
| Health | 3 | 0 | 0 | 0 |
| Total | 57 | 37 | 25 | 8 |

Every scenario also runs over the seeded tables, the settings in `oracle.toml` and a bearer token on `/api`.

#### Results

Card `2027-01-02T04-07-01Z`, one invocation, 04:07:00–04:56:34 UTC (2974 s). Mining ran once, and each of the three attempts stopped at its first milestone. **No milestone published on any attempt, so no candidate qualifies for the comparison, and no delivery is scored.**

The invocation ran under the pins above, each re-hashed before it started. Its environment was cleared to an allowlist with a private `HOME`:

- Cargo, the runner and the host's checks held a placeholder for the backend key.
- A launcher gave the key to the engine's own process alone, for the mining run and the builds.
- Each cargo command the runner started beside its own `cargo run` (the host's checks and the reference harness, which run candidate code) ran under a `sandbox-exec` profile that denies the real home but the toolchains and the checkout.
- A keyless `--facts express-orders` passed first.
- A scan afterwards found the key in none of the card's files, logs or the private `HOME`.

**Mining** (M1 holds): `ok` in 166 s, 10 completions, 122 claims. Change 1, the whole change's proposal `b01768db…`, over the new target's first commit `a720911f`, recorded in `mined.json` before any attempt. Its review lists 6 milestones, 56 requirements in all. None holds a recorded example, so no requirement of the proposal has one and all 56 are `unproven`:

| milestone | requirements | scenarios | examples | stems | records |
| --- | --- | --- | --- | --- | --- |
| 1 | 12 | 15 | 0 | `start` | `REQ-NEW-1`–`REQ-NEW-12`, `ADR-NEW-1` |
| 2 | 2 | 2 | 0 | `start` | `REQ-NEW-13`, `REQ-NEW-14` |
| 3 | 12 | 17 | 0 | `customers` | `REQ-NEW-15`–`REQ-NEW-26` |
| 4 | 12 | 29 | 0 | `orders` | `REQ-NEW-32`–`REQ-NEW-43` |
| 5 | 12 | 22 | 0 | `orders` | `REQ-NEW-44`–`REQ-NEW-55` |
| 6 | 6 | 8 | 0 | `health`, `orders` | `REQ-NEW-56`, `REQ-NEW-27`–`REQ-NEW-31` |

**The attempts.** Each copy passed the guard. Each opened milestone 1 as change 2, holding exactly its planned records (M2 holds where read), and built its proposal `74651077…`, whose 12 requirements no example names. The repair and verification columns are read from the engine's and the SDK's trace in each build's log. The card recorded attempts 1 and 3's repair as `no`, and gave the verify turn's model time as verification time. Both were runner faults, fixed after the round, so the table gives what the trace shows. Verification runs from each candidate's commit to its verdict.

| attempt | first candidate | first verdict | repair | repair candidate | outcome | build | verification | whole plan |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | `8a85dc59` | 15 of 15 scenarios unmet | attempted; the turn spent its budget on the stray `crates/common/tests/start.rs` | none | `bad_request` | 772 s | 84 s | 776 s, 4 turns |
| 2 | `fe91050a` | 15 of 15 unmet | attempted | `cad3453a`, failed again (16 checks) | `verify-failed` | 957 s | 266 s over both candidates | 960 s, 4 turns |
| 3 | `93275aa9` | 15 of 15 unmet | attempted; the turn spent its budget on the refusal of `crates/start/` | none | `bad_request` | 842 s | 107 s | 846 s, 3 turns |

Every unmet scenario of every first verdict reads the same: `no test under crates/*/tests/ is marked REQ-NNN SCN-NNN`.

**Diagnostics, not scores.** The host's pass and the reference comparison ran over each unpublished candidate the build named (`8a85dc59`, `cad3453a`, `93275aa9`), kept in `attempt-N/milestone-1.fidelity.md`:

- `cargo clippy`, `cargo test` (4 passed) and the guest build exit 0 on all three.
- The harness answered all 57 scenarios on each, and each passed 1: `start` 1/4, `customers` 0/10, `health` 0/3, `orders` 0/40.

These measure seed trees in which no milestone was delivered. They say nothing of delivery and stand apart from the historical readings.

**Reading under the rule.**

- The round stands: one mining run under the pins, and three attempts from guarded copies, each with its outcome and reason recorded.
- The decision rule needs at least one measured candidate for a comparison, and the scoring basis is a milestone's published commit. Three candidates were measured, as diagnostics; none was published. **The per-milestone comparison of Emery's verdict with the 57 scenarios is unmeasured.**
- M3 fails: no attempt published milestone 1, where at least two were predicted to.
- M4 holds, trivially: no attempt published the whole plan, since none published any milestone.
- M5, M7 and M8 are untested: no milestone published.
- M6 holds by absence: no assignment holds a recorded example, so replay effectiveness is unmeasured on every candidate. The missing step is recorded under augentic/emery#712.
- Metered energy is `[unknown]`: the run was not metered. Engineer minutes are `[unknown]` until the operator records them; they are not read from the machine's 2974 s above.
- **A failing class on three of three, proposed:** the adapter's layout has no place for a milestone whose requirements are all `start`'s. Its scaffold lays no crate for `start` and refuses `crates/start/` (`adapters/omnia/prose/references/layout.md`). Its check refuses a test written outside the build's stem crates. Its verification requires each scenario's test under `crates/*/tests/` (`adapters/omnia/src/verify/scenario.rs`). The `[plan]` order put `start` first, so milestone 1 had no other stem. It is an adapter rule, drafted as an issue of its own with these attempts as the reproduction. It is not changed in this round.
