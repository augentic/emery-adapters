# intent.extract

Emit one `Evidence` document from the operator's free-form brief. The engine reconciles it with every other bound source's Evidence into the specification — see [From sources to a spec](reconciliation.md).

## Inputs

- **Inline value** — the operator's brief, verbatim (no `$SOURCE_DIR` is lent), **or** a one-file tree whose single file's contents are the brief; the message names which and carries the string either way.
- **Source name** — the name the engine passed on the WIT bindings, which the specification cites the source by (typically `intent`).

Nothing outside the bound seam is reachable; extract works only from this value.

## Claim kinds

| Kind | Required body field | When to emit |
|---|---|---|
| `intent` | `statement` | Exactly one: the operator's whole brief, verbatim. `id` equals the source name. |
| `requirement` | `statement` | One per behaviour the brief adds, changes or keeps, by the role each thing it names plays. |
| `criterion` | `criterion` | Only when the brief itself states an acceptance criterion. |
| `decision` | `decision` | Quote each directive that prescribes a technology, platform, or product, fixes an interface's shape (field name or type, route, wire or file format, encoding), or replaces a design choice, verbatim. |
| `retire` | `statement` | One per directive that withdraws a behaviour — stop, drop, remove, no longer — its `id` the behaviour withdrawn, by role, and its `statement` the withdrawal as one present-tense sentence. A directive that names what it withdraws by its ID follows the **Named** rule below. |
| `contract` | `content`, `requirements` | Only where the brief spells out a definition whole and requires a replacement to honour it exactly: the definition copied verbatim into `content`, with the ids of the `requirement` claims it applies to. |

The verbatim `intent` claim preserves the operator's words for the reviewer. A directive left solely inside it never reaches [reconciliation](reconciliation.md). Emit the claims for it separately.

A directive that prescribes a technology is the design's, not the specification's, as [claims.md](claims.md) has it: it is a `decision` with the operator's words verbatim, and the design lands it. One that bundles a behaviour with the technology — `publish each order event to Kafka` — is two claims: the behaviour a `requirement` stated by the role the technology plays (`Each order event is published to the outbound stream.`), and the prescription a `decision` verbatim. A `requirement` stands beside a `decision` only where the brief states the behaviour itself — what the service does for those it serves — and never for the directive's own content (where a store runs, what holds a counter, how routes are served): a directive whose whole content is the technology behind a behaviour the service already has — `serve the HTTP routes through Fastify`, `run the audit log's store on PostgreSQL` — is a `decision` alone. A `requirement` or `criterion` naming the technology — in its `id` or its body, however the brief spells it — comes back as a finding to restate.

Quote a directive that fixes an interface's shape as a `decision`. Add a `requirement` only if the directive also states a behaviour.

- **Shape alone:** `Name the currency field currencyCode.` is a `decision` alone.
- **Behaviour and shape:** keep the exact field names, types and formats in the `requirement` too. The technology rule above takes precedence: for `Publish each invoice as Protobuf.`, the `requirement` is `Each invoice is published.` Only the `decision` names Protobuf.
- **Outcome:** `Refuse an expired link with 410.` is a `requirement`. The status code alone calls for no `decision`.
- **Named feature:** a format that only names a behaviour the service already offers fixes no shape. `Drop the PDF invoice download.` is a `retire` and `The XML price feed stays as it is.` a `requirement` marked `keep-only`, each keeping the feature's name as the brief spells it, and neither is a `decision`.

A `contract` is rarer than a shape `decision`. A directive naming a field or a format stays a `decision`. A `contract` needs the definition itself in the brief, such as a schema or a table of codes, and the brief's word that a replacement must keep it exactly. Its `content` is copied from the brief character for character, and its `requirements` list the `requirement` ids this brief claims for the behaviour it governs, `[]` only for a definition the whole system keeps. [claims.md](claims.md) holds the rest of the rule.

For [Withdrawals](claims.md#withdrawals) such as `stop sending the weekly digest` or `drop the guest checkout`, emit a `retire`, never a `requirement` stating the negative.

A withdrawal can name its record instead: a requirement, a decision, a contract, or one scenario of a requirement (`Withdraw REQ-017/SCN-004.`).

- **Named:** copy the directive into the `retire`'s `statement` verbatim, the verb and the ID exactly as the brief spells them, and do not restate it in the present tense. The one change is the usual one: a technology the directive's description of the behaviour names is stated by its role (`Withdraw REQ-017/SCN-004, the Kafka export.` becomes `Withdraw REQ-017/SCN-004, the outbound stream export.`), while a withdrawal of a decision keeps its words whole. Its `id` is still a claim id for the behaviour withdrawn (`orders.export-csv`), never the record's ID.
- **One record each:** a directive naming two records is two directives, so emit one `retire` per record.
- **Cited, not withdrawn:** a record or scenario the directive cites as its reason (`Withdraw ADR-009; see REQ-017/SCN-004.`) stays in that `statement` and is no second withdrawal.
- **Unnamed:** a withdrawal the brief names by its words alone (`Retire CSV order export.`) carries a domain claim `id` but no record address. Never supply a requirement, scenario, or decision ID the brief does not give, and never choose which scenario a behaviour's withdrawal removes.

A scenario withdrawal leaves its requirement standing with its other scenarios. Where the brief also states what that requirement now does (`An authorized operator can download their visible orders as JSON only.`), the revised behaviour is an ordinary `requirement` under its own id, never `keep-only`.

A directive replacing a design choice (`Replace ADR-006: the only order export route is GET /orders/export/json.`) is one `decision`, verbatim. It is no `retire` of that decision, no `requirement` stating what is no longer served, and no `contract`: the engine decides what it supersedes.

For [Keeps](claims.md#keeps), `Keep the JSON export and its authorization` marks two behaviours, one `requirement` each. If separate directives keep and withdraw the same behaviour, emit both the marked `requirement` and the `retire` under the same `id` so the engine can refuse the contradiction.

## `id` derivation

- The `intent` claim's `id` is the source name, keeping the document deterministic and idempotent — re-running the same `(name, value)` pair yields a byte-identical Evidence document.
- `requirement`, `criterion`, and `contract` ids follow [claims.md](claims.md), led by the domain concept the directive governs (`session.timeout`, `search.filter`), never by the technology it names (`orders.publish-events`, not `kafka.publish`). A directive about a concept the service already has stays under that concept's stem (`audit`, `orders`), never a respelling beside it (`audit-log`, `order-events`): when the brief overrides or restates something the docs, code, or standing specification also describe, converging on the same stem and id is what lets intent match and win the group.
- A `retire` id names the behaviour withdrawn under the same grammar (`notifications.weekly-digest`), in the subject's stem as the standing requirement or the other sources spell it, so the withdrawal matches the requirement it withdraws.
- A `decision` carries no `id`.

## Output contract

Return one JSON object matching the claims schema the request carries:

```json
{
  "claims": [
    { "kind": "intent", "id": "<source-name>", "statement": "<brief, verbatim>" },
    { "kind": "requirement", "id": "<dotted-kebab-id>", "statement": "<one directive, present tense>" },
    { "kind": "decision", "decision": "<one technology, shape or replacement directive, verbatim>" },
    { "kind": "retire", "id": "<dotted-kebab-id>", "statement": "<one withdrawal, present tense, or a named one as the Named rule says>" },
    { "kind": "requirement", "id": "<dotted-kebab-id>", "statement": "<the behaviour kept, present tense>", "keep-only": true },
    { "kind": "contract", "id": "<dotted-kebab-id>", "content": "<the definition, verbatim>", "requirements": ["<requirement-id>"] }
  ]
}
```

Rules:

- Exactly one `kind: intent` claim, first, carrying the brief verbatim in `statement` — no summarising, no splitting, no grammatical cleanup. The reviewer must see exactly what the operator wrote.
- One `requirement` claim per behaviour the brief adds, changes or keeps, in brief order. Quote the operator's wording as one present-tense sentence; do not merge directives or invent ones the brief does not state. The one substitution is a technology's name for its role (`the outbound stream` for `Kafka`, `the secret store` for `Key Vault`), with the technology carried in a `decision` beside it. A brief that is pure context with no directive yields the `intent` echo claim alone.
- One `decision` claim per directive that prescribes a technology, fixes an interface's shape or replaces a design choice, in brief order after the requirement it governs (or alone where the directive states no behaviour of its own), carrying the operator's words verbatim.
- One `retire` claim per withdrawal directive, in brief order, its `statement` the withdrawal as one present-tense sentence under the same substitution, or, where it names its record by ID, as the **Named** rule says.
- A `contract` claim only where the brief requires a definition it spells out whole, after the requirements it applies to.
- Do not emit a `path:` on any claim but a `contract`, and on a `contract` only where the brief is the one file of a bound tree: there its `path` cites that file at the lines its `content` is copied from. An inline brief has no file, so no claim of it carries a `path`.

## Worked example

Input:

- Source name = `intent`
- Inline value = `Sessions must expire after 30 minutes of inactivity. Add a search filter to the user list. Each shipment includes its dispatch time in the dispatchedAt field as an ISO 8601 timestamp. Publish each order event to Kafka in Avro format. Stop sending the weekly digest email. Keep the order history as it is. Withdraw REQ-017/SCN-004. Replace ADR-006: the only order export route is GET /orders/export/json.`

Output:

```json
{
  "claims": [
    { "kind": "intent", "id": "intent", "statement": "Sessions must expire after 30 minutes of inactivity. Add a search filter to the user list. Each shipment includes its dispatch time in the dispatchedAt field as an ISO 8601 timestamp. Publish each order event to Kafka in Avro format. Stop sending the weekly digest email. Keep the order history as it is. Withdraw REQ-017/SCN-004. Replace ADR-006: the only order export route is GET /orders/export/json." },
    { "kind": "requirement", "id": "session.timeout", "statement": "Sessions must expire after 30 minutes of inactivity." },
    { "kind": "requirement", "id": "user-list.search-filter", "statement": "The user list offers a search filter." },
    { "kind": "requirement", "id": "shipments.dispatch-time", "statement": "Each shipment includes its dispatch time in the dispatchedAt field as an ISO 8601 timestamp." },
    { "kind": "decision", "decision": "Each shipment includes its dispatch time in the dispatchedAt field as an ISO 8601 timestamp." },
    { "kind": "requirement", "id": "orders.publish-events", "statement": "Each order event is published to the outbound stream." },
    { "kind": "decision", "decision": "Publish each order event to Kafka in Avro format." },
    { "kind": "retire", "id": "notifications.weekly-digest", "statement": "The weekly digest email is no longer sent." },
    { "kind": "requirement", "id": "orders.history", "statement": "The order history stays as it is.", "keep-only": true },
    { "kind": "retire", "id": "orders.export-scenario", "statement": "Withdraw REQ-017/SCN-004." },
    { "kind": "decision", "decision": "Replace ADR-006: the only order export route is GET /orders/export/json." }
  ]
}
```

Both claims for the third directive keep `dispatchedAt` and its timestamp format. The fourth directive also yields two claims, but only the `decision` names Kafka and Avro. The `requirement` states the publishing behaviour by role. The fifth withdraws the digest, so it yields a `retire`, not a negative `requirement`. The sixth says only that the order history stays, so it is a `requirement` marked `keep-only`. The seventh names one scenario, so its `retire` keeps the directive verbatim under a claim id. The last replaces a route choice, so it is a `decision` alone, with no `retire` of `ADR-006`.
