# `documentation.extract`

Mine the seam this call is given — the whole bound documentation tree, or the documents the message lists beneath `$SOURCE_DIR` — and return one `Evidence` document of structured claims. A large tree is mined in several calls — one per directory, or one per stem where a survey has named the tree's subjects; the caller joins the answers into the source's one document, so each call covers its seam completely and nothing else. The engine deterministically reconciles the result with every other bound source's into the specification — see [From sources to a spec](reconciliation.md).

## Inputs

- `$SOURCE_DIR` — read-only view of the bound documentation tree, whole, whichever part of it this call mines. Absent when the source is an inline `value` (the seam is then in the message).
- **The documents to mine** — when the message lists them, those documents and no others, each named relative to `$SOURCE_DIR`; otherwise every document under `$SOURCE_DIR`.
- **The subjects** — when the message lists them: each subject a survey named in the documents, with the lines it spans, its stem, and the id its `requirement`, `criterion`, and `retire` claims lead with. Mine the spans listed and nothing outside them; a document the message says the survey placed under no subject is context, never a `path`. When the message names other stems as other calls', claim nothing under them.
- **Source name** — the name the engine passed on the WIT bindings, which the specification cites the source by.

Nothing outside `$SOURCE_DIR` is reachable. Extract mines its seam completely in one pass: every listed document, top to bottom.

## Claim kinds

Closed for this adapter:

| Kind | Required body field | When to emit |
|---|---|---|
| `requirement` | `statement` | A behavioural claim the docs state about the system, in the present tense: the behaviour and the conditions under which it succeeds or is refused, as the passage states them, each thing the system reaches named by its role. |
| `criterion` | `criterion` | An acceptance criterion the docs list (often under "Acceptance:" or a bullet list under a requirement). |
| `decision` | `decision` | Quote each design or product decision, technology prescription, choice of interface shape (field name or type, route, wire or file format, encoding), or replacement of a design choice verbatim. |
| `retire` | `statement` | A passage that withdraws a behaviour — deprecates, removes, or states it no longer applies — its `id` the behaviour withdrawn, by role, and its `statement` the withdrawal as the passage states it. |
| `contract` | `content`, `requirements` | A definition the docs spell out whole and require a replacement to honour exactly — a schema, a message's fields, a table of codes — copied verbatim into `content`, with the ids of the `requirement` claims it applies to. |
| `excerpt` | `excerpt` (free-form) | A bounded prose passage worth carrying into synthesis verbatim when no finer-grained claim fits. |

Other claim kinds are out of scope for this adapter. Ids, `path` anchors, and the gate follow [claims.md](claims.md); derive each id from the docs' own noun phrases (`password-reset.expiry`).

A passage's kind is what the passage is, and one passage can be two. A decision record — a `## Decision` paragraph, a `Decision:` line — is a `decision`, and each rule it decides, stated there or under its consequences, is a `requirement` under the record's stem as well: a record yields both, and neither stands in for the other. A bullet list beneath a rule, the items a sentence introduces with a colon, and an acceptance list under a story are `criterion`s under that rule's id, never requirements of their own.

For [Withdrawals](claims.md#withdrawals) such as a `Deprecated:` line or a changelog's `Removed` entry, emit a `retire` under the subject's stem, never a `requirement` stating the negative. Its `id` names the behaviour withdrawn as the standing requirement or the other sources spell it, so the withdrawal matches the requirement it withdraws.

A passage can name the record it withdraws instead: a requirement, a decision, a contract, or one scenario of a requirement (`Withdraw REQ-017/SCN-004.`).

- **Named:** copy the passage into the `retire`'s `statement` verbatim, the verb and the ID exactly as the docs spell them. The one change is the usual one: a technology the passage's description of the behaviour names is stated by its role (`Withdraw REQ-017/SCN-004, the Kafka export.` becomes `Withdraw REQ-017/SCN-004, the outbound stream export.`), while a withdrawal of a decision keeps its words whole. Its `id` is still a claim id under the subject's stem (`orders.export-csv`), never the record's ID.
- **One record each:** a passage naming two records is two withdrawals, so emit one `retire` per record.
- **Cited, not withdrawn:** a record or scenario the passage cites as its reason (`Withdraw ADR-009; see REQ-017/SCN-004.`) stays in that `statement` and is no second withdrawal. A record a page mentions without withdrawing it is no withdrawal at all.
- **Unnamed:** a withdrawal the docs name by its words alone carries a domain claim `id` but no record address. Never supply a requirement, scenario, or decision ID the docs do not give, and never choose which scenario a behaviour's withdrawal removes.

A scenario withdrawal leaves its requirement standing with its other scenarios. Where the docs also state what that requirement now does, the revised behaviour is an ordinary `requirement` under its own id, never `keep-only`.

A passage replacing a design choice (`Replace ADR-006: the only order export route is GET /orders/export/json.`) is one `decision`, verbatim. It is no `retire` of that decision, no `requirement` stating what is no longer served, and no `contract`: the engine decides what it supersedes.

For [Keeps](claims.md#keeps), mark each behaviour the passage says stays as it is. If separate passages keep and withdraw the same behaviour, emit both the marked `requirement` and the `retire` under the same `id` so the engine can refuse the contradiction.

The technology is the design's, as [claims.md](claims.md) has it. A passage that prescribes one — a decision record choosing the broker, a page saying the secrets live in one vault, a line naming the framework — is a `decision` alone, verbatim, and no `requirement`: it states what was chosen, not what the system does. A rule that mentions a technology in passing — `reset tokens are kept in Redis and expire with the link` — is a `requirement` by the role the technology plays (`the cache`), and the mention a `decision` verbatim at the same line, so the specification keeps the rule and the design the product. A `requirement` or `criterion` naming a technology — in its `id` or its body, however the docs spell it — comes back as a finding to restate.

Quote a passage that fixes an interface's shape as a `decision`, even outside a decision record. Add a `requirement` only if the passage also states a behaviour.

- **Shape alone:** `The currency field is named currencyCode.` is a `decision` alone.
- **Behaviour and shape:** keep the exact field names, types and formats in the `requirement` too. The technology rule above takes precedence: for `Each invoice is published as Protobuf.`, the `requirement` is `Each invoice is published.` Only the `decision` names Protobuf.
- **Outcome:** `An expired link is refused with 410.` is a `requirement`. The status code alone calls for no `decision`.
- **Named feature:** a format that only names a behaviour the service already offers fixes no shape. `The PDF invoice download is withdrawn.` is a `retire` and `The XML price feed stays as it is.` a `requirement` marked `keep-only`, each keeping the feature's name as the docs spell it, and neither is a `decision`.

A `contract` is rarer than a shape `decision`: emit one only where the docs give the definition itself, such as a fenced schema or a table, and say a replacement must keep it exactly. Over the tree, its `path` cites the lines `content` is copied from, character for character. An inline value has no file, so there it carries no `path` and `content` is copied from the value itself. Its `requirements` list the `requirement` ids this seam claims for the behaviour it governs, `[]` only for a definition the whole system keeps. A sentence naming a field or a format stays a `decision`, and a definition the docs only describe is no `contract` at all. [claims.md](claims.md) holds the rest of the rule.

A requirement's statement is the rule whole. A sentence that qualifies the one before it — which cases succeed, which are refused, a value or a threshold — is part of that requirement's statement, however many sentences the paragraph spends on it: never a second requirement under the same stem, and never a criterion, which is what the docs list beneath the rule, not what they state in its own paragraph. Cut the statement at its first sentence and the condition that tells this source from another is lost to reconciliation, which compares statements alone.

Lead every id with the domain noun of the subject this seam documents (`password-reset.…`, `orders.…`), never with a file or directory name; where the message gives a subject the id its claims lead with (`returns.late-returns`), lead with that, and put what tells the claim apart after it (`returns.late-returns.grace-period`). Other parts of the same tree are mined by other calls and joined with this one; two calls that name one requirement with reworded statements manufacture a conflict, so scope ids to the subject at hand and state each requirement once, where the docs state it.

## Anchors

A claim anchors at the lines that state it, never at a heading, which introduces a subject and states nothing. A `requirement` anchors at the paragraph, list item, table row, step, or quotation that states the rule; cite the span of the statement, `#L10-L13` for a paragraph of four lines, `#L15` for one item. A `criterion` anchors at the item that lists it, a `decision` where the document records it, a `retire` at the passage that withdraws, a `contract` at the lines its definition is copied from, and the anchor rule changes no claim's kind: the kinds above decide that. A rule a heading announces and a paragraph beneath it states anchors at the paragraph.

## Output

Return one JSON object matching the claims schema the request carries:

```json
{
  "claims": [
    { "kind": "requirement", "id": "<dotted-kebab-id>", "path": "<relative-path>#L<n>", "statement": "..." },
    { "kind": "criterion", "id": "<requirement-id>.<suffix>", "path": "<relative-path>#L<n>", "criterion": "..." },
    { "kind": "decision", "path": "<relative-path>#L<n>", "decision": "..." },
    { "kind": "retire", "id": "<dotted-kebab-id>", "path": "<relative-path>#L<n>", "statement": "..." },
    { "kind": "requirement", "id": "<dotted-kebab-id>", "path": "<relative-path>#L<n>", "statement": "<the behaviour kept>", "keep-only": true },
    { "kind": "contract", "id": "<dotted-kebab-id>", "path": "<relative-path>#L<start>-L<end>", "content": "<the definition, verbatim>", "requirements": ["<requirement-id>"] },
    { "kind": "excerpt", "path": "<relative-path>#L<start>-L<end>", "excerpt": "<the passage, verbatim>" }
  ]
}
```

## Worked example

Input (`password-reset.md` in `$SOURCE_DIR`):

```markdown
# Password reset

The account service should let a registered user request a password reset link by email.

Acceptance:
- Unknown email addresses receive the same outward response as known users.
- Reset links expire after 30 minutes.

A user resets the password by following the link. Following an unexpired
link sets the new password and signs the user in; following an expired
link is refused with an answer that says the link has expired.

Reset tokens are kept in Redis and expire with the link.

Decision: use the existing transactional email provider rather than introducing a new notification service.

Deprecated: security questions are no longer offered as a way to reset a password.

A reset request is answered with an object whose expiresInMinutes field holds the minutes before the link expires.

Withdraw REQ-004/SCN-002, the reset by text message.

Replace ADR-003: the only reset route is POST /password-reset.
```

Output:

```json
{
  "claims": [
    { "kind": "requirement", "id": "password-reset.request", "path": "password-reset.md#L3", "statement": "The account service should let a registered user request a password reset link by email." },
    { "kind": "criterion", "id": "password-reset.request.response-privacy", "path": "password-reset.md#L6", "criterion": "Unknown email addresses receive the same outward response as known users." },
    { "kind": "criterion", "id": "password-reset.request.expiry", "path": "password-reset.md#L7", "criterion": "Reset links expire after 30 minutes." },
    { "kind": "requirement", "id": "password-reset.complete", "path": "password-reset.md#L9-L11", "statement": "A user resets the password by following the link. Following an unexpired link sets the new password and signs the user in; following an expired link is refused with an answer that says the link has expired." },
    { "kind": "requirement", "id": "password-reset.token-store", "path": "password-reset.md#L13", "statement": "Reset tokens are kept in the cache and expire with the link." },
    { "kind": "decision", "path": "password-reset.md#L13", "decision": "Reset tokens are kept in Redis and expire with the link." },
    { "kind": "decision", "path": "password-reset.md#L15", "decision": "Use the existing transactional email provider rather than introducing a new notification service." },
    { "kind": "retire", "id": "password-reset.security-questions", "path": "password-reset.md#L17", "statement": "Security questions are no longer offered as a way to reset a password." },
    { "kind": "requirement", "id": "password-reset.expiry-notice", "path": "password-reset.md#L19", "statement": "A reset request is answered with an object whose expiresInMinutes field holds the minutes before the link expires." },
    { "kind": "decision", "path": "password-reset.md#L19", "decision": "A reset request is answered with an object whose expiresInMinutes field holds the minutes before the link expires." },
    { "kind": "retire", "id": "password-reset.text-message", "path": "password-reset.md#L21", "statement": "Withdraw REQ-004/SCN-002, the reset by text message." },
    { "kind": "decision", "path": "password-reset.md#L23", "decision": "Replace ADR-003: the only reset route is POST /password-reset." }
  ]
}
```

The second paragraph is one requirement: its second sentence states the conditions of the first, so the statement runs to the end of the paragraph and the expired-link refusal is no criterion. The third names the store's product in passing, so it is two claims at one line: the rule, a `requirement` by the role the product plays, and the product, a `decision` verbatim. The `Deprecated:` line withdraws a reset path, so it is a `retire` under the subject's stem naming that path, and no `requirement` states that the questions are not offered. The next line tells the requester when the link expires and names the field that carries it. Both claims keep `expiresInMinutes`. The withdrawal after it names one scenario, so its `retire` keeps the line verbatim, address and all, under a claim id naming what it covers. The last line replaces a route choice, so it is a `decision` alone, with no `retire` of `ADR-003`.

## Determinism

- Emit claims in source order (document by document in lexicographic path order, top of document to bottom). Stable order keeps re-runs byte-stable; the caller keeps the order across the calls it joins.
- Quote statements / criteria / decisions verbatim from the docs where possible. Light grammatical normalisation (capitalisation, terminal punctuation) is allowed, and so is the one substitution of a technology's name for its role in a `statement` or a `criterion`; rephrasing is not — the `statement` value is what reconciliation compares across sources, so paraphrase drift manufactures false conflicts.

## Guardrails

- `$SOURCE_DIR` is read-only; never attempt to read or write outside it.
- When the message lists the documents to mine, mine those and no others: a document beside them belongs to another call, and mining it twice manufactures conflicts.
- Skip the [skip roots](claims.md#skip-roots) every adapter shares wherever they appear in the tree.
- Never emit claim kinds outside `{requirement, criterion, decision, retire, contract, excerpt}` from this adapter. The kinds `type` and `call` belong to code source adapters.
