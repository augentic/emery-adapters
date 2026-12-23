# `recording.extract`

Emit one `Evidence` document from a recorded pass over one screen of a running app. Each scenario of the recording is a user walking the screen step by step, with the requests each step sent and what the screen showed after it. The engine reconciles the Evidence with every other bound source's into the specification, as [From sources to a spec](reconciliation.md) describes.

## Inputs

- **Seam brief** — leads the turn and is written from the recording by code:
  - the stem the ids lead with, the screen's name in kebab-case;
  - the controls on screen at every step of every scenario, listed once: the shell around the screen, such as its navigation and header;
  - each scenario the seam covers as numbered steps. A step names the action, the requests it sent with the status each answered, and what the screen showed: everything for a scenario's first step, only what changed for every later one;
  - a step that sent a request of its own on the screen carries its anchor, the lines of the recording that hold it;
  - a step that leaves the screen's scope keeps the requests it sent of its own, and lists apart those that load the page it reached;
  - a background request repeats whatever the step did, such as a session check, a token refresh, or polling, and is listed apart from the step's own;
  - the response bodies the adapter states `type` claims for, by field name.
- **The recording** — the `behaviour.json` the recorder wrote (schema `behaviour-recorder/behaviour@1`), inlined after the brief while it fits. Read it for what the brief leaves out, such as a table's column kinds. An inline recording has no file.

The recorder keeps names, field names, shapes, and counts, never the values a user typed or the screen showed. A typed value is a placeholder (`{{item_name}}`) or a shape (`Aaaa 99`). A text it masked reads `{n}`, `{id}`, or `{value}` where the value stood, and so does a path segment holding the user's own value, such as their name. A date or time the screen showed reads `{date}` or `{time}`: it is the moment the recording ran, never part of the behaviour. No Given, requirement, or criterion states a date, a time, or another value of the run; one that matters is told as `a date` or `a time`.

## Claim kinds

| Kind | Required body field | When to emit |
|---|---|---|
| `requirement` | `statement` | One per operation the screen performs for its user: a user action within the screen's scope that sent a request. |
| `criterion` | `criterion` | One per outcome the recording shows for that operation, as one Given/When/Then sentence. |

Emit no other kind. The adapter states the rest from the same recording, so the answer carries none of it: an `endpoint` claim for every request the screen sent, a `type` claim for every response body it received, and a `contract` for every request an operation sent of its own, holding its method, path, every status it answered, the fields of the body it sent, and the fields of the body received, applying to that operation's requirement. A background request is no operation's, so no contract carries it. A recording shows what the screen did, never why, so it holds no `decision` or `retire`.

## Operations

- An operation is a step on the screen that sent a request of its own, together with the steps before it in its scenario that sent none. A step that fills a field or opens a menu is part of the next operation's When, never an operation of its own.
- Opening the screen is an operation where its request loads what the screen shows.
- Signing in is one operation however many steps it takes: the steps entering the credentials and the step submitting them are one requirement, even where submitting leaves the screen's scope.
- What the screen already held when a scenario started, such as rows left by earlier passes, is where the scenario starts, never an operation. Claim no requirement for it and no criterion about what it holds.
- Name the operation in the screen's own words, as a short verb phrase from the control the user pressed (a button `Add item` gives `Add an item`) or, for opening the screen, from the screen's heading. A control the recording names by selector alone is named by the text that appeared after the step (`Item removed.` gives `Remove an item`).
- One operation recorded in several scenarios is one `requirement`. Each distinct outcome is one `criterion` under it: `Add an item` answered 201 in one scenario and 500 in another is one requirement with two criteria. An outcome recorded twice alike is one criterion.
- A step marked as leaving the screen's scope ends what the user did on the screen. Where it sent a request of its own it carries an anchor and belongs to the operation it submits. What loads the page it reached is that page's.
- A step marked outside the screen's scope belongs to another screen. Claim nothing of it, not even where it sent a request.
- A background request is no operation, and the step it came with is an operation only for a request of its own.
- The shell listed as on screen at every step is part of the screen: name it in the criterion of opening the screen, and in no other claim unless a step acts on it.

## Criteria

Write each criterion as one sentence of three parts, stating what the user sees and never the request behind it:

- **Given** what the screen showed before the operation's first step: the tables with their headers, and the controls and texts the operation reads. Rows already there are named by their count alone (`the table "Items" shows 2 rows`), as the state the operation starts from. For the step that opens the screen, the screen is not yet open.
- **When** the user's steps in order, each by the control it acted on, by role and name as the brief gives them. A typed value is "a value" or "a name", never the placeholder.
- **Then** the visible change the step showed: a table gaining or losing rows, stated as the change (`one row more`), a text appearing or going, a control appearing or changing state. Opening the screen shows its tables by their headers and every control, heading, and text on it, the shell's navigation, links, fields, and buttons among them, never how many rows were there or what they say. Where the step shows no change, say the screen shows no change.

A criterion is behaviour, so it never names a method, a path, or a status. The exact request is the adapter's `contract`, which applies to the operation's requirement.

State only what the brief or the recording holds. Name data by its role and count, never by value, and quote a masked text as it was recorded.

## Ids and anchors

- Ids follow [the `id` grammar](claims.md#id-grammar). A requirement's id is the stem the brief names, then the operation in kebab-case: `items.add-item`.
- A criterion's id extends its requirement's with one segment for the outcome. Take it from the scenario's title where the title names an outcome beyond the operation (`Add an item when saving fails` gives `items.add-item.saving-fails`). Otherwise name what the user sees happen, in a word or two (`items.add-item.added`).
- Each claim's `path` is an anchor the brief gives, in the grammar of [`path` anchors](claims.md#path-anchors). A requirement cites the first step that sent its request. A criterion cites the step whose outcome it states. The adapter counts each later step of the scenario that sent a request of its own toward the operation cited before it, up to the next step another claim cites, and applies the `contract` of each request that operation sent to its requirement. On an inline recording no claim carries a `path`.

## Guardrails

- Claim only what the recording shows. Never invent a field, a value, a rule, a message, a validation, or an outcome that no step records. A behaviour the recording does not show stays out of the answer.
- Never pad. One operation is one requirement, and an outcome recorded once is one criterion.
- A `requirement` states what the screen does for its user, in the screen's words, as [Behaviour, not technology](claims.md#behaviour-not-technology) has it. The method, path, and status belong in the adapter's `contract` for the request, never in a statement or a criterion.

## Output

Return one JSON object matching the claims schema the request carries:

```text
{
  "claims": [
    { "kind": "requirement", "id": "<stem>.<operation>", "statement": "<what the screen does, present tense>", "path": "<anchor>" },
    { "kind": "criterion", "id": "<stem>.<operation>.<outcome>", "criterion": "Given …, when …, then …", "path": "<anchor>" }
  ]
}
```

Order the claims by the scenario and step that first recorded each operation, each requirement followed by its criteria.

## Worked example

Input, the brief of the seam over the recording `items/behaviour.json` (abridged):

```text
The recording `items/behaviour.json` of the screen `items`.

Ids lead with `items`, the screen's stem.

On screen at every step of every scenario: navigation "Main"; link "Home"; link "Items"; link "Settings"; button "Account".

Scenario `b1/s01`: Add an item (recorded by behaviour-toolkit)
1. open `/items` — anchor `items/behaviour.json#L25-L155`
   requests: `GET /api/items` answered 200
   shows: table "Items" (Name | Status | Due | ), 2 rows; heading "Items"; textbox "Name"; button "Add item"; button ""; text "Items in your workspace."
2. fill textbox "Name" with the value `{{item_name}}`
   no request
   no visible change
3. click button "Add item" — anchor `items/behaviour.json#L282-L416`
   requests: `POST /api/items` answered 201
   table "Items": 2 → 3 rows
   appeared: text "Item added."

Scenario `b1/s02`: Add an item when saving fails (recorded by behaviour-toolkit)
1. open `/items` — anchor `items/behaviour.json#L425-L555`
   …
3. click button "Add item" — anchor `items/behaviour.json#L682-L816`
   requests: `POST /api/items` answered 500
   appeared: text "The item could not be saved."

Scenario `b2/s01`: Remove an item (recorded by live)
1. open `/items` — anchor `items/behaviour.json#L825-L962`
   …
2. click the element at `tbody tr:first-child button.remove` — anchor `items/behaviour.json#L963-L1101`
   requests: `DELETE /api/items/{id}` answered 204
   table "Items": 2 → 1 rows
   appeared: text "Item removed."
3. click link "Settings" (leaves the screen's scope)
   now at `/settings`
   no request of its own
   loads the page it reached: `GET /api/settings` answered 200
   …
```

Output:

```json
{
  "claims": [
    {
      "kind": "requirement",
      "id": "items.list-items",
      "statement": "Opening the screen lists the items in the workspace.",
      "path": "items/behaviour.json#L25-L155"
    },
    {
      "kind": "criterion",
      "id": "items.list-items.listed",
      "criterion": "Given the screen is not yet open, when the user opens `/items`, then the screen shows the navigation \"Main\" with the links \"Home\", \"Items\", and \"Settings\", a button \"Account\", the heading \"Items\", the table \"Items\" with the headers Name, Status, and Due, a textbox \"Name\", a button \"Add item\", and the text \"Items in your workspace.\"",
      "path": "items/behaviour.json#L25-L155"
    },
    {
      "kind": "requirement",
      "id": "items.add-item",
      "statement": "A user adds an item by entering its name.",
      "path": "items/behaviour.json#L282-L416"
    },
    {
      "kind": "criterion",
      "id": "items.add-item.added",
      "criterion": "Given the table \"Items\" shows 2 rows, when the user fills the textbox \"Name\" with a name and clicks the button \"Add item\", then the table shows one row more and the text \"Item added.\" appears.",
      "path": "items/behaviour.json#L282-L416"
    },
    {
      "kind": "criterion",
      "id": "items.add-item.saving-fails",
      "criterion": "Given the table \"Items\" shows 2 rows, when the user fills the textbox \"Name\" with a name and clicks the button \"Add item\", then the table still shows 2 rows and the text \"The item could not be saved.\" appears.",
      "path": "items/behaviour.json#L682-L816"
    },
    {
      "kind": "requirement",
      "id": "items.remove-item",
      "statement": "A user removes an item from the table.",
      "path": "items/behaviour.json#L963-L1101"
    },
    {
      "kind": "criterion",
      "id": "items.remove-item.removed",
      "criterion": "Given the table \"Items\" shows 2 rows, when the user clicks the unnamed button in its first row, then the table shows one row fewer and the text \"Item removed.\" appears.",
      "path": "items/behaviour.json#L963-L1101"
    }
  ]
}
```

- Opening the screen recorded the same outcome in all three scenarios, so it is one criterion. Its rows were there before the scenarios started, so no claim says how many it showed.
- Step 2 of `b1/s01` sent no request, so it is part of the When of `items.add-item`.
- Step 3 of `b2/s01` leaves the screen's scope and sent no request of its own, so `GET /api/settings`, which loads the settings screen, yields nothing.
- The shell (the navigation, the links, and the account button) is named in the criterion of opening the screen alone, since no step acts on it.
- No claim is `endpoint`, `type`, or `contract`, and no criterion names a request. The adapter states a contract for each of `GET /api/items`, `POST /api/items` with its 201 and 500, and `DELETE /api/items/{id}`, applying to `items.list-items`, `items.add-item`, and `items.remove-item`, whose claims cite the steps that sent them.
