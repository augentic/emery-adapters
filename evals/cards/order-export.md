# The order-export journey through `node`

augentic/emery-adapters#225: the first order-export amendment of augentic/emery's RFC 0001, built by the shipped `node` target adapter with real Git and HTTP, and four wrong builds the verification must refuse. Its result is the starting point of augentic/emery-adapters#253, which carries the second amendment, the retry, and publication twice.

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
