# The recording format

`emery:recording` reads behaviour recordings: JSON files that say, step by step, what a user did on one screen of a running app, the requests each step sent, and what the screen showed after it. behaviour-recorder writes them, and one can be written by hand. This page describes the fields the adapter reads. It ignores any other field, though the model may still see it, since a recording within the inline budget reaches the model whole.

Under the source's `path`, every `.json` file whose `schema` is `behaviour-recorder/behaviour@1` is one recording. `behaviour.json` is the usual name, one directory per screen. Hidden files and directories and `node_modules` are skipped, and so is JSON of any other kind. Another version of the schema is refused.

## Example

A screen that lists items, and adds one:

```json
{
  "schema": "behaviour-recorder/behaviour@1",
  "screen": "items",
  "scenarios": [
    {
      "ref": "s01",
      "title_masked": "Add an item",
      "steps": [
        {
          "action": { "kind": "open", "path": "/items" },
          "route": "/items",
          "controls": [
            { "role": "textbox", "name": "Name" },
            { "role": "button", "name": "Add item" }
          ],
          "tables": [{ "name": "Items", "headers": ["Name"], "row_count": 2 }],
          "calls": [
            { "method": "GET", "path": "/api/items", "status": 200, "shape": "GET /api/items 200" }
          ]
        },
        {
          "action": {
            "kind": "fill",
            "target": { "role": "textbox", "name": "Name" },
            "value": { "kind": "placeholder", "placeholder": "item_name" }
          },
          "route": "/items",
          "controls": [
            { "role": "textbox", "name": "Name" },
            { "role": "button", "name": "Add item" }
          ],
          "tables": [{ "name": "Items", "headers": ["Name"], "row_count": 2 }]
        },
        {
          "action": { "kind": "click", "target": { "role": "button", "name": "Add item" } },
          "route": "/items",
          "controls": [
            { "role": "textbox", "name": "Name" },
            { "role": "button", "name": "Add item" }
          ],
          "tables": [{ "name": "Items", "headers": ["Name"], "row_count": 3 }],
          "texts": ["Item added."],
          "calls": [
            {
              "method": "POST",
              "path": "/api/items",
              "status": 201,
              "request_body": {
                "root": "object",
                "fields": [{ "path": "/name", "type": "string" }]
              }
            }
          ]
        }
      ]
    }
  ],
  "shapes": [
    {
      "key": "GET /api/items 200",
      "method": "GET",
      "path": "/api/items",
      "status": 200,
      "root": "array",
      "fields": [
        { "path": "/*", "type": "object" },
        { "path": "/*/id", "type": "string" },
        { "path": "/*/name", "type": "string" }
      ],
      "samples": 1
    }
  ]
}
```

Claims cite a step by its lines in the file, so give each step lines of its own.

## Fields

A required field that is missing or of another type refuses the whole recording. A list left out reads as empty.

### The recording

| Field | Required | Meaning |
| --- | --- | --- |
| `schema` | yes | `behaviour-recorder/behaviour@1` |
| `screen` | yes | The screen's name. In kebab-case it leads the ids of its claims. |
| `scenarios` | | The passes over the screen. At least one step must send a request of its own, or the source is refused. |
| `shapes` | | The bodies the responses held, by field name and type. |
| `value_hashes` | | [Hashes](#values-and-hashes) of the values the responses, queries, tables, and fields held. |

### A scenario, `scenarios[]`

| Field | Required | Meaning |
| --- | --- | --- |
| `ref` | yes | A name that tells the scenario from the others. |
| `title_masked` | | What the scenario does, with no value of the run in it. |
| `adapter` | | What recorded it, such as `live`. |
| `steps` | | The steps, in order. |

### A step, `steps[]`

Each step holds the whole screen as it was after the action. The adapter works out what changed.

| Field | Required | Meaning |
| --- | --- | --- |
| `action` | yes | What the user did. |
| `route` | | The path of the page after the step. |
| `in_scope` | | `false` where the step ended on another screen. `true` when left out. |
| `controls` | | The controls and headings on screen. |
| `tables` | | The tables on screen. |
| `texts` | | Other text on screen. |
| `calls` | | The requests the step sent, in order. |

### An action, `action`

| Field | Required | Meaning |
| --- | --- | --- |
| `kind` | yes | `open`, `goto`, `reload`, and `navigate` load a page. `fill`, `type`, `select`, `check`, and `choose` put a value in a field. Any other word, such as `click`, is told as written. |
| `path` | | The path `open` or `goto` opened. |
| `target` | | The control acted on, by `role` and `name`, `label` or `field`, or a CSS `selector`. All are optional. `name_hash` is the exact [hash](#values-and-hashes) of a name that was masked. |
| `value` | | What was entered, never the value itself: `{ "kind": "placeholder", "placeholder": "item_name" }`, or a `kind` of `literal` with a `shape` (`Aaaa 99`) and a `hash`. |

### A control, `controls[]`, and a table, `tables[]`

| Field | Required | Meaning |
| --- | --- | --- |
| `role` | yes | The control's ARIA role, such as `button` or `heading`. |
| `name` | | Its accessible name. |
| `name_hash` | | The exact hash of a name that was masked. |
| `states` | | Its states, such as `disabled` or `checked`. |

| Field | Required | Meaning |
| --- | --- | --- |
| `name` | | The table's name. |
| `headers` | | Its column headers, in order. |
| `row_count` | | How many rows it shows. `0` when left out. |
| `columns` | | One entry per column told of further: its `header` (required) and `sorted`, `asc` or `desc`. |

### A request, `calls[]`

| Field | Required | Meaning |
| --- | --- | --- |
| `method` | yes | The method, in capitals. |
| `path` | yes | The path without its query. Write an id in it as `{id}`. |
| `status` | yes | The status answered, as a number. |
| `query` | | One entry per query parameter: its `key` (required) and `exact_hash`, the exact hash of its value, which tells a repeated request from a new one. |
| `shape` | | The `key` of the response body in `shapes`. |
| `request_body` | | The body sent: its `root` (required) and `fields`, as in a shape. |

### A response body, `shapes[]`

| Field | Required | Meaning |
| --- | --- | --- |
| `key` | yes | `<method> <path> <status>`, with any query keys after the path: `GET /api/items?page&sort 200`. |
| `method`, `path`, `status` | yes | The request it answered, as in `calls`. |
| `root` | yes | `array` or `object`. A body of any other root, such as `unknown`, states no type. |
| `fields` | | Each field's `path` (required), such as `/owner/name`, with `*` for the items of an array; its `type` (required), several joined as `null\|string`; and `required`, `true` when left out. |
| `samples` | | How many bodies were seen. `0` when left out. |

## Values and hashes

A recording leaves out most values a user typed or a response held. Where one stood, a text reads `{n}`, `{id}`, or `{value}`. A name can still be read in two places: in a path, such as `/users/taro`, where behaviour-recorder replaces only what looks like an id, and in the address of a link among `texts`.

Where the recording also holds the hash of a name in a path, the adapter reads that part of the path as `{value}`. The recording itself still shows the name, and the model may see it. A recording written by hand can leave every hash out and write `{value}` in the path itself.

The hashes have no salt, so a short or common value can be guessed from its own. behaviour-recorder keeps none of a password: it writes the placeholder `password`. Treat a recording of real data as that data all the same.

A hash is the first 16 hexadecimal digits of a SHA-256:

- `hash` and `value_hashes` are over `v1:` and the value trimmed, in lower case, with each run of white space as one space.
- `name_hash` and `exact_hash` are over `x1:` and the value as written.
