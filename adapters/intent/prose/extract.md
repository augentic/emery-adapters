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
| `requirement` | `statement` | One per distinct behavioural directive the brief states about the system, by the role each thing it names plays. |
| `criterion` | `criterion` | Only when the brief itself states an acceptance criterion. |
| `decision` | `decision` | Quote each directive that prescribes a technology, platform, or product or fixes an interface's shape (field name or type, wire or file format, encoding) verbatim. |
| `retire` | `statement` | One per directive that withdraws a behaviour — stop, drop, remove, no longer — its `id` the behaviour withdrawn, by role, and its `statement` the withdrawal as one present-tense sentence. |
| `contract` | `content`, `requirements` | Only where the brief spells out a definition whole and requires a replacement to honour it exactly: the definition copied verbatim into `content`, with the ids of the `requirement` claims it applies to. |

The verbatim `intent` claim preserves the operator's words for the reviewer. A behavioural directive left solely inside it never reaches reconciliation, which joins `requirement` claims alone ([reconciliation.md](reconciliation.md)), so every behavioural directive the brief states is also its own `requirement`.

A directive that prescribes a technology is the design's, not the specification's, as [claims.md](claims.md) has it: it is a `decision` with the operator's words verbatim, and the design lands it. One that bundles a behaviour with the technology — `publish each order event to Kafka` — is two claims: the behaviour a `requirement` stated by the role the technology plays (`Each order event is published to the outbound stream.`), and the prescription a `decision` verbatim. A `requirement` stands beside a `decision` only where the brief states the behaviour itself — what the service does for those it serves — and never for the directive's own content (where a store runs, what holds a counter, how routes are served): a directive whose whole content is the technology behind a behaviour the service already has — `serve the HTTP routes through Fastify`, `run the audit log's store on PostgreSQL` — is a `decision` alone. A `requirement` or `criterion` naming the technology — in its `id` or its body, however the brief spells it — comes back as a finding to restate.

Quote a directive that fixes an interface's shape as a `decision`. Add a `requirement` only if the directive also states a behaviour.

- **Shape alone:** `Name the currency field currencyCode.` is a `decision` alone.
- **Behaviour and shape:** keep the exact field names, types and formats in the `requirement` too. The technology rule above takes precedence: for `Publish each invoice as Protobuf.`, the `requirement` is `Each invoice is published.` Only the `decision` names Protobuf.
- **Outcome:** `Refuse an expired link with 410.` is a `requirement`. The status code alone calls for no `decision`.
- **Named feature:** a format that only names a behaviour the service already offers fixes no shape. `Drop the PDF invoice download.` is a `retire` and `The XML price feed stays as it is.` a `requirement`, each keeping the feature's name as the brief spells it, and neither is a `decision`.

A `contract` is rarer than a shape `decision`. A directive naming a field or a format stays a `decision`. A `contract` needs the definition itself in the brief, such as a schema or a table of codes, and the brief's word that a replacement must keep it exactly. Its `content` is copied from the brief character for character, and its `requirements` list the `requirement` ids this brief claims for the behaviour it governs, `[]` only for a definition the whole system keeps. [claims.md](claims.md) holds the rest of the rule.

A directive that withdraws a behaviour is a `retire`, as [Withdrawals](claims.md#withdrawals) has it — `stop sending the weekly digest`, `drop the guest checkout`, `the export is no longer run` — never a `requirement` stating the negative. It is a withdrawal only where the brief states one: a behaviour the brief is silent on is a gap, not a `retire`; a directive saying a behaviour stays as it is (`recording an audit entry for every request stays as it is`) is a `requirement` restating that behaviour, so the engine classes it `unchanged`, never a `retire`; and a directive that withdraws and restates one behaviour — replacing what it did with what it does now — is a `requirement` alone under that behaviour's id, since the engine reads a `retire` beside its own `requirement` as the restatement anyway. A `retire` is stated by role as a `requirement` is, and a withdrawal that also prescribes a technology — `stop mirroring orders to S3` — is two claims, the `retire` by role and a `decision` verbatim; a `retire` naming the technology comes back as a finding to restate.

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
    { "kind": "decision", "decision": "<one technology or shape directive, verbatim>" },
    { "kind": "retire", "id": "<dotted-kebab-id>", "statement": "<one withdrawal, present tense>" },
    { "kind": "contract", "id": "<dotted-kebab-id>", "content": "<the definition, verbatim>", "requirements": ["<requirement-id>"] }
  ]
}
```

Rules:

- Exactly one `kind: intent` claim, first, carrying the brief verbatim in `statement` — no summarising, no splitting, no grammatical cleanup. The reviewer must see exactly what the operator wrote.
- One `requirement` claim per distinct behavioural directive, in brief order. Quote the operator's wording as one present-tense sentence; do not merge directives or invent ones the brief does not state. The one substitution is a technology's name for its role (`the outbound stream` for `Kafka`, `the secret store` for `Key Vault`), with the technology carried in a `decision` beside it. A brief that is pure context with no directive yields the `intent` echo claim alone.
- One `decision` claim per directive that prescribes a technology or fixes an interface's shape, in brief order after the requirement it governs (or alone where the directive states no behaviour of its own), carrying the operator's words verbatim.
- One `retire` claim per directive that withdraws a behaviour, in brief order, its `statement` the withdrawal as one present-tense sentence under the same substitution, and no `requirement` for the behaviour withdrawn.
- A `contract` claim only where the brief requires a definition it spells out whole, after the requirements it applies to.
- Do not emit a `path:` on any claim but a `contract`, and on a `contract` only where the brief is the one file of a bound tree: there its `path` cites that file at the lines its `content` is copied from. An inline brief has no file, so no claim of it carries a `path`.

## Worked example

Input:

- Source name = `intent`
- Inline value = `Sessions must expire after 30 minutes of inactivity. Add a search filter to the user list. Each shipment includes its dispatch time in the dispatchedAt field as an ISO 8601 timestamp. Publish each order event to Kafka in Avro format. Stop sending the weekly digest email.`

Output:

```json
{
  "claims": [
    { "kind": "intent", "id": "intent", "statement": "Sessions must expire after 30 minutes of inactivity. Add a search filter to the user list. Each shipment includes its dispatch time in the dispatchedAt field as an ISO 8601 timestamp. Publish each order event to Kafka in Avro format. Stop sending the weekly digest email." },
    { "kind": "requirement", "id": "session.timeout", "statement": "Sessions must expire after 30 minutes of inactivity." },
    { "kind": "requirement", "id": "user-list.search-filter", "statement": "The user list offers a search filter." },
    { "kind": "requirement", "id": "shipments.dispatch-time", "statement": "Each shipment includes its dispatch time in the dispatchedAt field as an ISO 8601 timestamp." },
    { "kind": "decision", "decision": "Each shipment includes its dispatch time in the dispatchedAt field as an ISO 8601 timestamp." },
    { "kind": "requirement", "id": "orders.publish-events", "statement": "Each order event is published to the outbound stream." },
    { "kind": "decision", "decision": "Publish each order event to Kafka in Avro format." },
    { "kind": "retire", "id": "notifications.weekly-digest", "statement": "The weekly digest email is no longer sent." }
  ]
}
```

Both claims for the third directive keep `dispatchedAt` and its timestamp format. The fourth directive also yields two claims, but only the `decision` names Kafka and Avro. The `requirement` states the publishing behaviour by role. The fifth withdraws the digest, so it yields a `retire`, not a negative `requirement`.
