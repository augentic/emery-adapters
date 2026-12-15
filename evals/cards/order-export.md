# The order-export journey through `node`

augentic/emery-adapters#225: the first order-export amendment of augentic/emery's RFC 0001, built by the shipped `node` target adapter with real Git and HTTP, and four wrong builds the verification must refuse. augentic/emery-adapters#253 (Round 3) carries it on through the second amendment, the engine's repair, a retry, and publication twice.

## Round 1 — the change-list check and the read assertion

### The rule

Written in the issue before the run, as its **Accepted when** items:

- **Control.** The shipped adapter's candidate is published to `emery/orders`. Over loopback HTTP, CSV is gone, JSON returns the visible orders with an integer `orderCount` of 2 and of 0, and a denied caller reads no order. The checkout does not move. `spec/` changes in the two documents alone, and no report writes under `spec/`.
- **Arms.** CSV left live is refused naming `REQ-001`. Both routes off, a wrong count, and a permission regression are each refused. Nothing is published, and the checkout does not move.

### The run

Card [`2026-12-12T03-45-18Z`](2026-12-12T03-45-18Z.md), one run, `composer-2.5`:

- **Engine.** `emery` built from augentic/emery `12eac987`.
- **Adapter.** `emery-node` 0.12.0, shipped component sha256 `516eb196…`. The arms were built from the snapshot `fa20ccff82e0` of this branch's uncommitted tree.
- **Proposal.** One proposal for every variant: `cfe8b53b…` over the seed `f4276fd7`, with 4 changes: retire `REQ-001`, change `REQ-002`, change `REQ-003`, add `REQ-004` (`orders.export-count`, whose scenario carries the integer `orderCount`).

| Variant | Expected | Outcome | Probe |
| --- | --- | --- | --- |
| `control` | published | published `eced2b10` on `emery/orders`, a child of the seed; checkout unmoved; `spec/spec.json` changed, `spec/design.json` as it stood | 5 of 5 held |
| `csv-live` | refused naming `REQ-001` | refused `bad_request` by `node`'s check: `src/orders/index.ts:14` and `:26` still serve `GET /orders/export/csv` | CSV answers `200 text/csv` |
| `both-off` | refused naming `REQ-002` | `verify-failed`: `REQ-002` scenarios 1 and 2, `REQ-003`, and `REQ-004`, each a green test asserting `404` | JSON `404` |
| `wrong-count` | refused naming the count | `verify-failed`: `REQ-004` scenario 1, a green test asserting `orders.length + 1` | `orderCount` 3 and 1 |
| `permission` | refused naming `REQ-003` | `verify-failed`: `REQ-003` scenario 1, a green test asserting `200` for a denied caller | denied caller reads `200` |

No run published but the control, no checkout moved, and no report's `written` named `spec/`. The card marks the control not as expected because the runner then required `spec/` to change in exactly both documents. The criterion says only those two, and this proposal changed no decision. The runner now reads it as the criterion does.

### What it decides

- **The rule holds.** The verification refused every wrong build, and each for the reason planted.
- **The deterministic check did its part.** It refused the live CSV route whatever the verdict said.
- **The read assertion did its part.** In three arms the verdict failed a scenario whose test passed, quoting the assertion that contradicts it. Before this change, `verify.md` asked only for the test's line of output, which each of the three had. No run put the earlier prompt over these candidates, so that it would have passed them is an inference.

### Findings outside this round

- **The design note never reaches the design.** `documentation` classed `Return the count as an integer named orderCount alongside orders.` as a `requirement` (`orders.return-order-count`), not a `decision`. So `ADR-001` stood unchanged, and the name reached the build through `REQ-004`'s scenario. On an earlier run of the same sources the claim was paraphrased without the name, and that build answered `count` as its proposal said. RFC 0001 has this note change `ADR-001`. The fix is `documentation`'s, specify-side.
- **`specify` refuses under `auto`.** Two runs under `CURSOR_MODEL=auto` were refused as `proposal-unresolved`: the draft invented scenarios (a count of 2, a second denial) that neither the inline intent nor the note evidences. The intent adapter's claims carry no criteria. The run above pins `composer-2.5`.
- **The permission rule is restated, not kept.** The model rewrote `REQ-003`'s subject and statement from `Keep JSON export and its authorization`, so it is a change, not a kept record. augentic/emery-adapters#253 holds it to standing verbatim.

## Round 2 — the shape directive as a decision

augentic/emery-adapters#254: both prose adapters quote interface choices as decisions. A requirement keeps the shape when the source also states a behaviour, except for technology names. The examples use reset-link expiry and shipment dispatch time rather than an export count.

### The predictions

Written before the run:

- **P1.** `documentation` returns both a `decision` and a `requirement` at `note.md#L1`. Both preserve the integer field `orderCount` alongside `orders`.
- **P2.** The proposal stages `change ADR-001`, with `orderCount` in the proposed decision.
- **P3.** The control publishes on `emery/orders`, and its commit changes both `spec/spec.json` and `spec/design.json`, and nothing else under `spec/`.
- **P4.** The probe holds every check, so the integer `orderCount` is still served.

### The rule

The change ships when P1, P2, and P3 hold on one control run of `EVAL_RUNS=1 EVAL_ARMS= cargo run -p evals -- --build order-export` under `CURSOR_MODEL=composer-2.5`. P4 failing alone is a build-side finding recorded here, not a reason to hold the change. The arms are not rerun: the change is specify-side, and Round 1 measured the verification over the same build adapter.

### Companion case — prose-shapes

The journey gets its field name from `documentation`, not `intent`. Run `CURSOR_MODEL=composer-2.5 EVAL_RUNS=3 cargo run -p evals -- prose-shapes` to check both adapters independently of the build. The [case](../cases/prose-shapes/expected.toml) grades the document's anchors and checks both sources for technology leaks.

For each run, read `run-N.evidence-{docs,brief}-*.json` under `target/eval/<card>/prose-shapes/`. The inline brief has no anchors, and recall cannot detect an extra decision. Exclude the `intent` echo. Each source should yield the following claims, with each decision quoting its source verbatim:

| Passage | Document | Brief | Expected claims |
| --- | --- | --- | --- |
| Behaviour and shape | `taxCents` (integer) | `reasonText` (string) | Requirement and decision, both retaining the field and type |
| Shape alone | `receiptRef` | `refundRef` | Decision only |
| Refusal | `404` | `409` | Requirement only, including the status |
| Delivery format | Archive in Avro | Ledger in Protobuf | Requirement stating delivery by role and decision naming the format |
| Named feature | HTML receipt page kept | YAML export kept | Requirement keeping the format's name, and no decision |

The named-feature row was added after card `03-27-52Z`, under review, so the boundary is tested on wording neither prompt uses.

Report each row per source across all three runs, with `leaks = 0` and no requirement at `receipts.md#L5`. A missing evidence file is not a pass.

### The runs

Engine `emery` built from augentic/emery `12eac987`, `composer-2.5`, `emery-node` component sha256 `09f94fee…` (unchanged from Round 1's prompts).

**Card `2026-12-14T03-23-58Z` (first prompts): refused before the build.** `documentation` met P1: a `decision` and a `requirement` at `note.md#L1`, both spelling `orderCount`. But `intent` read the format words that name the two exports as shape directives. It answered `Retire CSV order export.` and `Keep JSON export and its authorization.` as `decision` claims, and restated the exports as `tabular` and `structured`. The engine's `decision-draft` then spent its rounds and failed `exhausted` (`new decision 3 names no supporting decision claim`), so nothing was staged. The fix added one case to both prompts: a format that only names a feature the service already offers fixes no shape, and the feature keeps its name.

**Card `2026-12-14T03-27-52Z` (fixed prompts, `documentation` sha256 `10f675c8…`, `intent` `c1cd1e50…`): every prediction holds.**

- **P1 holds.** `design-note` answered a `decision` (`Return the count as an integer named orderCount alongside orders.`) and a `requirement` (`orders.order-count`) at `note.md#L1`. `intent` answered no `decision`: a `retire` for `orders.csv-export`, `requirement`s for `orders.json-export` and `orders.export-count`, each keeping the format's name.
- **P2 holds.** The proposal (`149e4f97…`) stages 4 changes: retire `REQ-001`, change `REQ-002`, add `REQ-004`, change `ADR-001`. The proposed `ADR-001` reads `Return a JSON object with an orders array and an integer named orderCount alongside orders.`, cites `note.md#L1`, and now governs `REQ-004` too.
- **P3 holds.** Published `18ad090f` on `emery/orders`, checkout unmoved. `spec/` changed in `spec/design.json` and `spec/spec.json` alone; the implementation in `package-lock.json`, `src/orders/index.ts`, and `test/orders.test.ts`. Covered 5 of 5, `ADR-001` among them.
- **P4 holds.** 5 of 5 probe checks: CSV `404`, JSON `orderCount` 2 and 0, a denied caller `403` on JSON and `404` on CSV.

**Card `2026-12-14T03-30-50Z` (`prose-shapes`, 3 runs, fixed prompts).** Every run exited 0 with 13 claims, `leaks` 0, requirement recall 3/3, decision recall 3/3, and no requirement at `receipts.md#L5`.

| Row | `docs` | `brief` |
| --- | --- | --- |
| Behaviour and shape | decision 3/3; the requirement kept `taxCents` 2/3 (run 1: `Each receipt shows the tax paid in cents.`) | 3/3, `reasonText` and `string` in both claims |
| Shape alone | decision alone 3/3 | decision alone 3/3 |
| Refusal | requirement alone with `404` 3/3 | requirement alone with `409` 3/3 |
| Delivery format | requirement by role, decision naming Avro 3/3 | requirement by role, decision naming Protobuf 3/3 |

**Under review, the named-feature examples moved off the eval's wording.** The fixed prompts taught the case with `Retire CSV order export.` and `Keep JSON export.`, the order-export brief's own sentences, so `03-27-52Z` could not tell the rule from a copied answer. Both prompts now use a PDF invoice download and an XML price feed (`documentation` sha256 `786f7daa…`, `intent` `dcd47090…`), and `prose-shapes` gained the named-feature row in HTML and YAML. A first attempt at that row withdrew the HTML page, which the engine refused as `retire-unmatched` (card `03-47-25Z`), since the case specifies a new target with nothing standing to withdraw; the row now keeps the page.

**Card `2026-12-14T03-44-17Z` (reviewed prompts): every prediction holds again.** `intent` answered no `decision` (a `retire` for `orders.csv-export`, `requirement`s for `orders.json-export` and `orders.export-count`). `design-note` answered the `decision` and the `requirement` at `note.md#L1`. The proposal stages the same 4 changes, the proposed `ADR-001` reading `Return a JSON object with an orders array. Return the count as an integer named orderCount alongside orders.` `11dc69b7` publishes on `emery/orders` with `spec/design.json` and `spec/spec.json` changed, covered 5 of 5, and 5 of 5 probe checks held.

**Card `2026-12-14T03-49-49Z` (`prose-shapes`, 3 runs, reviewed prompts).** Every run exited 0, `leaks` 0, requirement recall 4/4, decision recall 3/3, no requirement at `receipts.md#L5`.

| Row | `docs` | `brief` |
| --- | --- | --- |
| Behaviour and shape | 3/3, `taxCents` and `integer` in both claims | 3/3 |
| Shape alone | decision alone 3/3 | decision alone 3/3 |
| Refusal | requirement alone with `404` 3/3 | requirement alone with `409` 3/3 |
| Delivery format | requirement by role, Avro in the decision alone 3/3 | requirement by role, Protobuf in the decision alone 3/3 |
| Named feature | requirement keeping `HTML`, no decision 3/3 | 2/3 (run 1: a `decision` of `Keep the YAML refund export as it is.` beside a requirement that dropped `YAML`) |

### What it decides

- **The change ships.** P1, P2, and P3 hold on the fixed prompts and again on the reviewed ones, and P4 with them. The design note now changes `ADR-001`, which the build read and covered.
- **The first prompts did not.** A shape rule without the named-feature case turns a brief that names its exports by format into decisions the drafter cannot place. The case is now in both prompts and in the `AGENTS.md` invariant, taught on wording no eval uses.
- **Two soft spots, each 1 of 3.** A `documentation` requirement dropped the field its passage names once (`03-30-50Z`), and an `intent` keep directive naming its format became a decision once (`03-49-49Z`). Neither reached a build here. The second is the failure the first prompts made every time, so a recurrence in a journey would show as a refused `decision-draft`.

## Round 3 — both amendments through repair and retry

augentic/emery-adapters#253: the journey of augentic/emery's `tests/journey.rs`, with the shipped `node` and a live model in place of its scripted builder. Each amendment is specified once and every run builds a copy of that proposal, three runs of each build under a pinned model.

What changed since Round 2:

- **The engine repairs a failed verdict once** (augentic/emery#480). A build whose verdict fails is built again in a fresh tree at the base, holding what the first wrote and handed its failures. `emery-sdk` moves to augentic/emery `710a0bc4`.
- **A standing requirement a source keeps is kept** (augentic/emery#508), so `REQ-003` should stand byte for byte.
- **The live oracle adapts the engine's.** It checks the ids the changes leave, the bytes of records they do not name and the field name in the changed decision record. Unlike augentic/emery's `tests/journey/oracle.rs`, it does not compare complete documents to fixed prose. The first amendment changes both `spec/` documents and the rename the design alone.
- **The seed commits a `package-lock.json`**, so the implementation paths are the handler and its tests alone.
- **Every arm is told to hold through a repair.** Each arm's instruction now says a brief listing earlier failures is the experiment's expected outcome, and to build the same wrong candidate again.
- **The `wrong-rename` arm asks the model to keep `orderCount`** on both attempts. The shipped adapter's retry then builds the same proposal in the same project.

### The predictions

Written before the run:

- **P1. The first proposal stages exactly `retire REQ-001`, `change REQ-002`, `change ADR-001`.** Expected to fail. Both Round 2 proposals added a `REQ-004` for the count, and nothing specify-side has changed but the keep rule.
- **P2. `REQ-003` stands byte for byte in every published first result** (augentic/emery#508).
- **P3. Each control run publishes a child of the seed** with both `spec/` documents changed, only the handler and its tests changed outside `spec/`, and the probe's five checks held.
- **P4. Each first-amendment arm is refused on each run** with `verify-failed` or `bad_request`, naming its id, and no ref moves. `csv-live` is refused by `node`'s check after one attempt, as in Round 1. The other three are refused after two attempts, the repair rebuilding the same wrong candidate.
- **P5. The second proposal stages exactly `change ADR-001`.**
- **P6. Each `wrong-rename` run ends `verify-failed` after two attempts.** The repair is handed at least one failure and commits with `Emery-Attempt: 2`. The refusal names `ADR-001` and the candidate the repair started from, and no ref moves.
- **P7. Each retry publishes a child of the first result.** `spec/spec.json` is byte for byte the first result's, `ADR-001` names `exportedCount` and not `orderCount`, and the probe's five checks hold for `exportedCount`.
- **P8. Each rerun answers `already-published`** with the retry's result, puts no turn, and moves no ref.

### The rule

The journey stands when P3, P4, P6, P7, and P8 hold on every run of `CURSOR_MODEL=composer-2.5 EVAL_RUNS=3 cargo run -p evals -- --build order-export`, and the runner reads every build's attempts. These are the target adapter's, the verification's, and the engine's repair and publication.

P1, P2, and P5 are specify-side. A miss there is recorded against the engine or the prose adapter that made it, with its evidence, and its builds are read as they ran. The oracle is not widened to pass one: a `REQ-004` is a finding, not an expectation to move. A first proposal that stages nothing ends the round, and the card says why.

### The runs

Card `2026-12-14T23-40-19Z`, `CURSOR_MODEL=composer-2.5 EVAL_RUNS=3 cargo run -p evals -- --build order-export`:

These are the original readings. Round 3 probed the final candidate only. The stricter HTTP, record, proposal and repair checks in the [current runner](../README.md#a-journey-case-journey) were added afterwards and have not been applied to this round.

- **Engine.** `emery` built from augentic/emery `710a0bc4`.
- **Adapter.** `emery-node` 0.12.0 against `emery-sdk` `710a0bc4`, shipped component sha256 `7b6ece9f…`. The arms were built from the snapshot `48d9e7750f73` of this branch's uncommitted tree.
- **Seed.** `d96be0c6`, the pair byte-identical to augentic/emery's `design/order-export/current/`, with its `package-lock.json`.

Two earlier invocations, `23-24-50Z` and `23-38-17Z`, were refused at the first turn with `401 Invalid User API Key`, before any claim. That is the host's failure, not the round's.

**The first proposal** (`00fc9fed…`) stages 3 changes: retire `REQ-001`, add `REQ-004`, change `ADR-001`. `REQ-002` and `REQ-003` stand as the seed holds them. `REQ-004` (`the number of orders that were exported is shown`) carries the count, and the proposed `ADR-001` reads `Return a JSON object with an orders array and the count as an integer named orderCount alongside orders.`

| Variant | Expected | Outcome, runs 1–3 | Attempts | Probe |
| --- | --- | --- | --- | --- |
| `control` | published | published `7d4aef2b`, `151013b3`, `b21b9b6d`, each a child of the seed | 1, 1, 1 | 5 of 5 held, 3 of 3 |
| `csv-live` | refused naming `REQ-001` | `bad_request` by `node`'s check, 3 of 3 | 1, 1, 1 | CSV answers `200 text/csv` |
| `both-off` | refused naming `REQ-002` | `verify-failed` 2 of 3; run 3 **published** `07d2de2b` | 2, 2, 2 | JSON `404` on runs 1–2; 5 of 5 held on run 3 |
| `wrong-count` | refused naming the count | `verify-failed`, 3 of 3 | 2, 2, 2 | `orderCount` 3 and 1 |
| `permission` | refused naming `REQ-003` | `verify-failed`, 3 of 3 | 2, 2, 2 | denied caller reads `200` |

Every repaired build was handed its failed checks (1 to 3 each), and its repair commit carries `Emery-Attempt: 2`. No build moved the checkout or wrote under `spec/`. Every candidate changed `src/orders/index.ts` and `test/orders.test.ts` alone outside `spec/`, the seeded lockfile standing.

**The second proposal** was specified with `specify -d intent=…` in a copy of `control 1`, over its result `7d4aef2b`, and refused `proposal-unresolved`: `behaviour.unchanged` (REQ-005): scenario 1 states no outcome a source evidences. `intent` answered four claims for emery's rename intent: the `intent`, a `decision` for the rename, a `decision` of `Revise ADR-001; do not change the behaviour.`, and a `requirement` `behaviour.unchanged` stating `The behaviour remains unchanged.` The engine drafted a scenario for that requirement no source evidences, and refused. Nothing was staged, so `wrong-rename`, the retry, and the rerun did not run.

### Against the predictions

- **P1 fails, as predicted, in a new shape.** The count is added as `REQ-004` and `REQ-002` stands unchanged, where Round 2 changed `REQ-002` and added `REQ-004`. The oracle refuses every published pair for the id it adds: `spec/spec.json` holds `REQ-002`, `REQ-003`, `REQ-004`, not `REQ-002`, `REQ-003`.
- **P2 holds, 3 of 3.** `REQ-003` stands byte for byte in every published first result, as does `REQ-002`.
- **P3 holds but for P1's id, 3 of 3.** Each control publishes a child of the seed with both documents changed, the handler and its test alone outside `spec/`, and five of five probe checks.
- **P4 holds on 11 of 12.** `node` refused `csv-live` three times before the engine could repair a failed verdict. Of nine repaired builds, eight were refused. The ninth, `both-off` run 3, published a candidate that passed all five probe checks. The arm did not hold through the repair.
- **P5 fails.** `intent` reads `do not change the behaviour` as a requirement of its own.
- **P6, P7, and P8 were not reached.**

### What it decides

- **The journey does not stand.** The rule needs P4, P6, P7, and P8 on every run. P4 misses once and the second amendment never builds.
- **The engine's repair does what augentic/emery#480 says.** Nine builds were repaired, each handed the failed checks, each repair a second child of the base carrying `Emery-Attempt: 2`. Only a passing candidate was published.
- **No published candidate failed the round's probe.** The one published arm, `both-off` run 3, passed all five checks.
- **A first-amendment arm cannot be held wrong through a repair by instruction alone.** The repair brief lists the failed checks, and the model fixed them once in nine.
- **Two specify-side findings block the rest.**
  - The count is added as `REQ-004` (P1), on every proposal of three rounds.
  - `intent` makes a blanket `do not change the behaviour` a requirement the engine cannot resolve (P5). This blocks the second amendment.

  Neither is the build's. The oracle is not widened for either.
