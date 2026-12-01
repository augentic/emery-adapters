use super::{assert_parses, design_type, omnia_tree, scaffold_slice};
use crate::{File, OMNIA, ScriptedModel, Slice, slice, text, write_files};

const DERIVES: &str = "#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]\n";

const ZONE_SIGNATURE: &str = r"export interface DeliveryZone {
  from: string;
  to: string;
  zone: string;
  courier: string;
  minDays: number;
  rural: boolean;
}";

const ZONES_TABLE: &str = r#"export const ZONES: readonly DeliveryZone[] = [
  { from: "0110", to: "0139", zone: "northland-kerikeri", courier: "nzpost", minDays: 2, rural: false },
  { from: "0140", to: "0149", zone: "northland-warkworth", courier: "nzpost", minDays: 3, rural: true },
  { from: '0150', to: '0199', zone: 'o\'hara', courier: "nzpost", minDays: 3, rural: true },
];"#;

const ZONES_DATA: &str = r#"[
  {"from": "0110", "to": "0139", "zone": "northland-kerikeri", "courier": "nzpost", "minDays": 2, "rural": false},
  {"from": "0140", "to": "0149", "zone": "northland-warkworth", "courier": "nzpost", "minDays": 3, "rural": true},
  {"from": "0150", "to": "0199", "zone": "o'hara", "courier": "nzpost", "minDays": 3, "rural": true}
]
"#;

const ZONES_READER: &str = r#"/// The design type `orders.ZONES`, its rows the file `data/zones.json`.
///
/// ```text
/// export const ZONES: readonly DeliveryZone[] = [
/// ```
///
/// # Errors
///
/// A row of the file that `DeliveryZone` does not read.
pub fn zones() -> Result<Vec<DeliveryZone>> {
    serde_json::from_str(include_str!("../data/zones.json"))
        .map_err(|error| Error::server_error("data", error.to_string()))
}
"#;

fn typed_slice(types: &[(&str, &str)]) -> Slice {
    let mut slice = slice();
    slice.types = types.iter().map(|&(key, signature)| design_type(key, signature)).collect();
    slice
}

// Source enumerations across Rust, TypeScript, and Python lay as `pub enum` with wire renames and
// numeric-enum wire docs, while an object union stays the empty struct marker.
#[tokio::test]
async fn enums() {
    let project = omnia_tree().await;
    let slice = typed_slice(&[
        ("orders.OrderStatus", "pub enum OrderStatus {\n    Placed,\n    Paid,\n}"),
        ("orders.CustomerTier", "export type CustomerTier = 'standard' | 'gold';"),
        ("orders.Channel", "class Channel(str, Enum):\n    WEB = \"web\"\n    SHOP = \"shop\""),
        ("orders.Priority", "export enum Priority {\n  Low,\n  High,\n}"),
        (
            "orders.ChangeType",
            "export enum ChangeType {\n  ExitedFirstStation = 1,\n  NormalStep = 2,\n}",
        ),
        ("orders.OrderRef", "export type OrderRef = { id: string } | { code: string };"),
        ("orders.Order", "interface Order {\n  id: string;\n}"),
    ]);
    let brief = scaffold_slice(&project, &slice).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    for declared in [
        "pub enum OrderStatus {\n    /// The `Placed` variant.\n    Placed,\n    /// The `Paid` \
         variant.\n    Paid,\n}",
        "pub enum CustomerTier {\n    /// The `standard` variant.\n    #[serde(rename = \
         \"standard\")]\n    Standard,\n    /// The `gold` variant.\n    #[serde(rename = \
         \"gold\")]\n    Gold,\n}",
        "pub enum Channel {\n    /// The `web` variant.\n    #[serde(rename = \"web\")]\n    \
         Web,\n    /// The `shop` variant.\n    #[serde(rename = \"shop\")]\n    Shop,\n}",
        "pub enum Priority {\n    /// The `Low` variant.\n    Low,\n    /// The `High` \
         variant.\n    High,\n}",
        "pub enum ChangeType {\n    /// The `1` variant.\n    #[serde(rename = \"1\", alias = \
         \"ExitedFirstStation\")]\n    ExitedFirstStation,\n    /// The `2` variant.\n    \
         #[serde(rename = \"2\", alias = \"NormalStep\")]\n    NormalStep,\n}",
        "pub struct OrderRef {}",
        "pub struct Order {\n    /// The `id` field.\n    pub id: String,\n}",
    ] {
        let declaration = format!("{DERIVES}{declared}\n");
        assert!(part.contains(&declaration), "the part declares `{declared}`: {part}");
    }
    assert!(
        part.contains(
            "///   High,\n/// }\n/// ```\n///\n/// The source enumerates by number; the wire \
             carries each variant's name here.\n#[derive("
        ),
        "the numeric enumeration's doc says what the wire carries: {part}"
    );
    assert_eq!(part.matches(&format!("{DERIVES}pub enum ")).count(), 5, "{part}");
    assert_eq!(part.matches(&format!("{DERIVES}pub struct ")).count(), 2, "{part}");
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
    for cited in [
        "The design types `OrderStatus` (`orders.OrderStatus`), `CustomerTier` \
         (`orders.CustomerTier`), `Channel` (`orders.Channel`), `Priority` (`orders.Priority`), \
         `ChangeType` (`orders.ChangeType`), and `Order` (`orders.Order`) in \
         `crates/orders/src/reading.rs` are scaffolded as their signatures spell, each field and \
         variant documented and the wire's names kept through `serde(rename)`; they are \
         finished, so change a field only where a scenario's wire shape or the check requires it.",
        "1. `pub struct OrderRef {}` in `crates/orders/src/reading.rs`: the design type \
         `orders.OrderRef`, whose signature the scaffold could not lay, its key as quoted. \
         Replace it with the struct the signature in its doc spells",
    ] {
        assert!(brief.contains(cited), "the brief cites `{cited}`: {brief}");
    }
    assert!(!brief.contains("`pub enum OrderStatus {}`"), "a laid type is no marker: {brief}");
}

// TypeScript interfaces and classes map wire renames, optionals, `COUNTED` integers vs floats,
// `Record` maps, cross-slice `serde_json::Value` fields, and type parameters.
#[tokio::test]
async fn ts_types() {
    let project = omnia_tree().await;
    let mut slice = typed_slice(&[
        (
            "orders.Order",
            "export interface Order {\n  customerId: string;\n  lines: OrderLine[];\n  shipTo: \
             Address;\n  courierNote?: string;\n  subtotalCents: number;\n  weightKg: number;\n  \
             weightGrams: number;\n  meta: Record<string, unknown>;\n}",
        ),
        (
            "orders.OrderLine",
            "export class OrderLine {\n  @JsonProperty(\"codigoSku\")\n  @JsonType(String)\n  \
             public sku: string;\n  quantity: number;\n}",
        ),
        ("orders.Page", "export interface Page<T> {\n  items: T[];\n  total: number;\n}"),
    ]);
    slice.design = "# Design\n\nType: orders.Order\n```\n```\n\nType: orders.Address\n```\n```\n\n\
                    Type: orders.OrderLine\n```\n```\n\nType: orders.Page\n```\n```\n"
        .to_owned();
    let brief = scaffold_slice(&project, &slice).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    assert!(
        part.contains(
            "\n\nuse std::collections::BTreeMap;\n\nuse omnia_sdk::Result;\nuse serde::{Deserialize, \
             Serialize};\n\n"
        ),
        "the map's import leads the file in the standard library's group: {part}"
    );
    for declared in [
        "#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\npub struct Order {\n    /// \
         The `customerId` field.\n    #[serde(rename = \"customerId\")]\n    pub customer_id: \
         String,\n    /// The `lines` field.\n    pub lines: Vec<OrderLine>,\n    /// The `shipTo` \
         field.\n    /// Carries the design's `orders.Address`, declared by another slice, as a \
         value.\n    #[serde(rename = \"shipTo\")]\n    pub ship_to: serde_json::Value,\n    /// \
         The `courierNote` field.\n    #[serde(rename = \"courierNote\")]\n    pub courier_note: \
         Option<String>,\n    /// The `subtotalCents` field.\n    #[serde(rename = \
         \"subtotalCents\")]\n    pub subtotal_cents: i64,\n    /// The `weightKg` field.\n    \
         #[serde(rename = \"weightKg\")]\n    pub weight_kg: f64,\n    /// The `weightGrams` \
         field.\n    #[serde(rename = \"weightGrams\")]\n    pub weight_grams: i64,\n    /// The \
         `meta` field.\n    pub meta: BTreeMap<String, serde_json::Value>,\n}\n",
        "#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]\npub struct OrderLine {\n    \
         /// The `codigoSku` field.\n    #[serde(rename = \"codigoSku\")]\n    #[serde(default)]\n    \
         pub sku: String,\n    /// The `quantity` field.\n    pub \
         quantity: i64,\n}\n",
        "#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]\npub struct Page<T> {\n    \
         /// The `items` field.\n    pub items: Vec<T>,\n    /// The `total` field.\n    pub \
         total: i64,\n}\n",
    ] {
        assert!(part.contains(declared), "the part lays `{declared}`: {part}");
    }
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
    let cited = "The design types `Order` (`orders.Order`), `OrderLine` (`orders.OrderLine`), and `Page` \
         (`orders.Page`) in `crates/orders/src/reading.rs` are scaffolded as their signatures \
         spell, each field and variant documented and the wire's names kept through \
         `serde(rename)`; they are finished, so change a field only where a scenario's wire shape \
         or the check requires it.\n\
         The field `Order.ship_to` (`orders.Address`) is `serde_json::Value` because the type it \
         stands for is declared by another slice or by no design type: leave it as laid, and \
         read the value's fields where the behaviour needs them.\n\nMarkers, in fill order";
    assert!(brief.contains(cited), "the brief carries `{cited}`: {brief}");
    assert!(!brief.contains("whose signature the scaffold could not lay"), "{brief}");
    let design = "The design, cut to this slice:\n\n# Design\n\nType: orders.Order — laid in the \
                  tree by the adapter before this turn, as the scaffold section says.\n\nType: \
                  orders.Address\n```\n```\n\nType: orders.OrderLine — laid in the tree by the \
                  adapter before this turn, as the scaffold section says.\n\nType: orders.Page — \
                  laid in the tree by the adapter before this turn, as the scaffold section \
                  says.\n\nWhat the adapter scaffolded for this slice before this turn:";
    assert!(
        brief.contains(design),
        "the laid types are pointed at and the one a laid field carries stands: {brief}"
    );
}

// SQL column types, typed signatures, and prose `integer` mentions decide `i64` vs `f64` before
// `COUNTED`, while a field spelled both ways falls back to its last word.
#[tokio::test]
async fn number_types() {
    let project = omnia_tree().await;
    let mut slice = typed_slice(&[(
        "orders.Order",
        "export interface Order {\n  weight: number;\n  total: number;\n  rate: number;\n  \
         discount: number;\n  tax: number;\n  depth: number;\n}",
    )]);
    slice.design = r"# Design

## Data

The `weight` is read in grams, as an integer; the `tax` is an integer too.

Type: orders.Order
```
```

Type: orders.Row
```rust
pub struct Row {
    pub rate: f64,
    pub discount: i64,
}
```

## Schema

```sql
CREATE TABLE orders (
  id BIGSERIAL PRIMARY KEY,
  weight INTEGER NOT NULL,
  total NUMERIC(10,2) NOT NULL,
  discount DECIMAL(5,2)
);
```
"
    .to_owned();
    scaffold_slice(&project, &slice).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    assert!(
        part.contains(
            "#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\npub struct Order {\n    \
             /// The `weight` field.\n    pub weight: i64,\n    /// The `total` field.\n    pub \
             total: f64,\n    /// The `rate` field.\n    pub rate: f64,\n    /// The `discount` \
             field.\n    pub discount: f64,\n    /// The `tax` field.\n    pub tax: i64,\n    \
             /// The `depth` field.\n    pub depth: f64,\n}\n"
        ),
        "the schema, the typed signature, and the prose decide each number: {part}"
    );
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
}

// Defaults are parsed past the first `=`: literal defaults emit `serde(default)` fns, non-literal
// comparisons become `Option<T>`, and function-typed fields are omitted.
#[tokio::test]
async fn type_defaults() {
    let project = omnia_tree().await;
    let slice = typed_slice(&[
        (
            "orders.Lookup",
            "export class Lookup {\n  separator: string = \"=\";\n  strict: boolean = \
             process.env.STRICT === \"1\";\n  onDone: () => void;\n  compare: (a: string, b: \
             string) => number = (a, b) => a.localeCompare(b);\n  total: number = 20;\n}",
        ),
        (
            "orders.Window",
            "class Window(BaseModel):\n    label: str = \"a=b\"\n    open: bool = MODE == \
             \"open\"\n    size: int = 10",
        ),
    ]);
    scaffold_slice(&project, &slice).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    for declared in [
        "pub struct Lookup {\n    /// The `separator` field.\n    #[serde(default = \
         \"default_separator\")]\n    pub separator: String,\n    /// The `strict` field.\n    pub \
         strict: Option<bool>,\n    /// The `total` field.\n    #[serde(default = \
         \"default_total\")]\n    pub total: i64,\n}\n\nfn default_separator() -> String {\n    \
         \"=\".to_owned()\n}\n\nconst fn default_total() -> i64 {\n    20\n}\n",
        "pub struct Window {\n    /// The `label` field.\n    #[serde(default = \
         \"default_label\")]\n    pub label: String,\n    /// The `open` field.\n    pub open: \
         Option<bool>,\n    /// The `size` field.\n    #[serde(default = \"default_size\")]\n    \
         pub size: i64,\n}\n\nfn default_label() -> String {\n    \"a=b\".to_owned()\n}\n\nconst \
         fn default_size() -> i64 {\n    10\n}\n",
    ] {
        let declaration = format!("{DERIVES}{declared}");
        assert!(part.contains(&declaration), "the part lays `{declared}`: {part}");
    }
    for dropped in ["pub on_done", "pub compare"] {
        assert!(!part.contains(dropped), "a function-typed field is no field: {part}");
    }
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
}

// Python models lay annotations, `None` optionals, `const fn` defaults, Pydantic field aliases,
// and collided enum variant names while omitting methods.
#[tokio::test]
async fn py_types() {
    let project = omnia_tree().await;
    let slice = typed_slice(&[
        (
            "orders.Order",
            "class Order(BaseModel):\n    customer_id: str\n    lines: list[Line]\n    note: str | \
             None = None\n    quantity: int = 1\n    status: Status = Status.Paid\n    def \
             total(self) -> int: ...",
        ),
        (
            "orders.Line",
            "class Line(BaseModel):\n    sku: str\n    quantity: int = Field(default=1, \
             alias=\"qty\")",
        ),
        ("orders.Page", "class Page(BaseModel, Generic[T, 'U> {}']):\n    items: list[T]"),
        (
            "orders.Status",
            "class Status(str, Enum):\n    PENDING = \"pending\"\n    PAID = \"paid\"\n    Paid = \
             \"settled\"",
        ),
    ]);
    scaffold_slice(&project, &slice).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    for declared in [
        "pub struct Order {\n    /// The `customer_id` field.\n    pub customer_id: String,\n    \
         /// The `lines` field.\n    pub lines: Vec<Line>,\n    /// The `note` field.\n    pub \
         note: Option<String>,\n    /// The `quantity` field.\n    #[serde(default = \
         \"default_quantity\")]\n    pub quantity: i64,\n    /// The `status` field.\n    \
         #[serde(default = \"default_status\")]\n    pub status: Status,\n}\n\nconst fn \
         default_quantity() -> i64 {\n    1\n}\n\nconst fn default_status() -> Status {\n    \
         Status::Paid2\n}\n",
        "pub struct Line {\n    /// The `sku` field.\n    pub sku: String,\n    /// The `qty` \
         field.\n    #[serde(default = \"default_qty\")]\n    pub qty: i64,\n}\n\nconst fn \
         default_qty() -> i64 {\n    1\n}\n",
        "pub struct Page<T> {\n    /// The `items` field.\n    pub items: Vec<T>,\n}\n",
        "pub enum Status {\n    /// The `pending` variant.\n    #[serde(rename = \"pending\")]\n    \
         Pending,\n    /// The `paid` variant.\n    #[serde(rename = \"paid\")]\n    Paid,\n    \
         /// The `settled` variant.\n    #[serde(rename = \"settled\")]\n    Paid2,\n}\n",
    ] {
        let declaration = format!("{DERIVES}{declared}");
        assert!(part.contains(&declaration), "the part lays `{declared}`: {part}");
    }
    assert!(!part.contains("pub total"), "a method is no field: {part}");
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
}

// Unrecognized signatures stay empty struct markers, while an anchor-disambiguated key claims a
// numbered identifier (`Order2`) distinct from the first.
#[tokio::test]
async fn opaque_types() {
    let project = omnia_tree().await;
    let slice = typed_slice(&[
        ("orders.ListQuery", "export type ListQuery = z.infer<typeof listQuerySchema>;"),
        ("orders.OrderRef", "export type OrderRef = { id: string } | { code: string };"),
        (
            "orders.TRANSITIONS",
            "export const TRANSITIONS: Record<OrderState, OrderState[]> = {\n  placed: \
             ['paid'],\n  paid: [],\n};",
        ),
        ("orders.Order", "interface Order {\n  id: string;\n}"),
        (
            "Order (src/orders.ts#L3)",
            "export interface Order {\n  code: string;\n  child: Order;\n}",
        ),
    ]);
    let brief = scaffold_slice(&project, &slice).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    for declared in [
        "pub struct ListQuery {}\n",
        "pub struct OrderRef {}\n",
        "pub struct Transitions {}\n",
        "pub struct Order {\n    /// The `id` field.\n    pub id: String,\n}\n",
        "pub struct Order2 {\n    /// The `code` field.\n    pub code: String,\n    /// The `child` \
         field.\n    pub child: Order2,\n}\n",
    ] {
        let declaration = format!("{DERIVES}{declared}");
        assert!(part.contains(&declaration), "the part declares `{declared}`: {part}");
    }
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
    for cited in [
        "The design types `Order` (`orders.Order`) and `Order2` (`Order (src/orders.ts#L3)`) in \
         `crates/orders/src/reading.rs` are scaffolded as their signatures spell",
        "1. `pub struct ListQuery {}` in `crates/orders/src/reading.rs`: the design type \
         `orders.ListQuery`, whose signature the scaffold could not lay, its key as quoted. \
         Replace it with the struct the signature in its doc spells, every field documented; \
         drop `Eq` from its derives where a field is a float.",
        "2. `pub struct OrderRef {}` in `crates/orders/src/reading.rs`: the design type \
         `orders.OrderRef`, whose signature the scaffold could not lay, its key as quoted.",
        "3. `pub struct Transitions {}` in `crates/orders/src/reading.rs`: the design type \
         `orders.TRANSITIONS`, whose signature the scaffold could not lay, its key as quoted.",
    ] {
        assert!(brief.contains(cited), "the brief cites `{cited}`: {brief}");
    }
}

fn tabled_slice() -> Slice {
    typed_slice(&[
        ("orders.DeliveryZone", ZONE_SIGNATURE),
        ("orders.ZONES", ZONES_TABLE),
        (
            "orders.RATES",
            "export const RATES: readonly Rate[] = [\n  { code: \"std\", cents: 650 },\n];",
        ),
        (
            "orders.NESTED",
            "export const NESTED: readonly DeliveryZone[] = [\n  { from: \"0\", to: \"1\", zone: { \
             name: \"x\" } },\n];",
        ),
        ("orders.LIMITS", "export const LIMITS: Readonly<Record<string, number>> = { a: 1 };"),
    ])
}

// A constant array of flat object literals over a struct the slice lays writes `data/<snake>.json`
// and a `zones()` reader, while unowned elements, nested objects, and maps stay markers.
#[tokio::test]
async fn table_laid() {
    let project = omnia_tree().await;
    let brief = scaffold_slice(&project, &tabled_slice()).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    for carried in [
        "use omnia_sdk::{Error, Result};\n",
        "pub struct DeliveryZone {\n    /// The `from` field.\n    pub from: String,\n    /// The \
         `to` field.\n    pub to: String,\n    /// The `zone` field.\n    pub zone: String,\n    \
         /// The `courier` field.\n    pub courier: String,\n    /// The `minDays` field.\n    \
         #[serde(rename = \"minDays\")]\n    pub min_days: i64,\n    /// The `rural` field.\n    \
         pub rural: bool,\n}\n",
        ZONES_READER,
        "pub struct Rates {}\n",
        "pub struct Nested {}\n",
        "pub struct Limits {}\n",
    ] {
        assert!(part.contains(carried), "the part carries `{carried}`: {part}");
    }
    assert!(!part.contains("northland"), "no row stands in the part: {part}");
    assert_eq!(text(&project, "crates/orders/data/zones.json"), ZONES_DATA);
    assert!(project.read("crates/orders/data/rates.json").is_none(), "no file for a marker");
    assert!(project.read("crates/orders/src/zones_data.rs").is_none(), "no module holds the rows");
    let entry = text(&project, "crates/orders/src/lib.rs");
    assert!(
        entry.contains("pub mod reading;\n") && !entry.contains("zones"),
        "the entry declares the part alone: {entry}"
    );
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(ZONES_DATA).expect("the file parses as JSON");
    assert_eq!(rows.len(), 3, "every row is in the file: {rows:?}");

    for cited in [
        "- `crates/orders/data/zones.json`: scaffolded, every row of the design type \
         `orders.ZONES` as the wire spells it, one JSON array compiled in and read into `Vec<_>` \
         by `zones()` in `crates/orders/src/reading.rs`, which is finished. Read the rows \
         through it where the behaviour needs them, and never type a row again in code.\n",
        "- `crates/orders/src/lib.rs`: scaffolded, `pub mod reading;` in its list.",
        "The design types `DeliveryZone` (`orders.DeliveryZone`) in `crates/orders/src/reading.rs` \
         are scaffolded as their signatures spell",
        "1. `pub struct Rates {}` in `crates/orders/src/reading.rs`: the design type \
         `orders.RATES`, whose signature the scaffold could not lay",
        "2. `pub struct Nested {}` in `crates/orders/src/reading.rs`: the design type \
         `orders.NESTED`, whose signature the scaffold could not lay",
    ] {
        assert!(brief.contains(cited), "the brief cites `{cited}`: {brief}");
    }
    assert!(!brief.contains("`zones` (`orders.ZONES`)"), "the table is no struct: {brief}");
    assert!(
        brief.contains("From `references/handlers.md`, under \"A reference table\":\n\n")
            && brief.contains("The file is the rows' one home"),
        "the passage on a reference table is selected: {brief}"
    );
}

// A held data file is preserved untouched, and a scaffolded data file keeps every row line against
// whole-file writes.
#[tokio::test]
async fn table_held() {
    let project = omnia_tree().await;
    project.write("crates/orders/data/zones.json", "[]\n");
    let brief = scaffold_slice(&project, &tabled_slice()).await;

    assert_eq!(text(&project, "crates/orders/data/zones.json"), "[]\n", "the held file stands");
    assert!(
        brief.contains("- `crates/orders/data/zones.json`: held, every row of the design type"),
        "the brief names the file held: {brief}"
    );

    // a whole write dropping a row is refused, and one keeping every row passes
    let project = omnia_tree().await;
    let cut = "[\n  {\"from\": \"0110\", \"to\": \"0139\"}\n]\n";
    let report = r#"{"covered": [], "written": ["crates/orders/data/zones.json"]}"#;
    let model = ScriptedModel::answering([report]).calling(
        0,
        [
            write_files([File::new("crates/orders/data/zones.json", cut)]),
            write_files([File::new("crates/orders/data/zones.json", ZONES_DATA)]),
        ],
    );

    OMNIA.build_slice(&project, &model, &tabled_slice()).await.expect("the kept rows pass");
    model.assert_exhausted();

    assert_eq!(text(&project, "crates/orders/data/zones.json"), ZONES_DATA);
    let writes: Vec<_> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "write_files")
        .map(|exchange| exchange.outcome)
        .collect();
    let [Err(refused), Ok(_)] = writes.as_slice() else {
        panic!("the cut is refused and the whole passes: {writes:?}");
    };
    assert!(
        refused.contains(
            "`crates/orders/data/zones.json` was scaffolded before this turn and this content \
             drops what the skeleton holds: `{\"from\": \"0110\", \"to\": \"0139\", \"zone\": \
             \"northland-kerikeri\", \"courier\": \"nzpost\", \"minDays\": 2, \"rural\": false},`"
        ),
        "the refusal names the rows dropped: {refused}"
    );
}

// Rust signatures carry doc comments, `serde(rename)`, generics, `Option`/`Vec`/`BTreeMap`, `i64`
// widening, float `Eq` removal, and unit enums, while payload enums stay markers.
#[tokio::test]
async fn rust_types() {
    let project = omnia_tree().await;
    let slice = typed_slice(&[
        (
            "orders.Order",
            "/// An order.\n#[derive(Debug, Serialize, Deserialize)]\npub struct Order {\n    /// \
             Who placed it.\n    #[serde(rename = \"customerId\")]\n    pub customer_id: String,\n    \
             pub lines: Vec<OrderLine>,\n    pub note: Option<String>,\n    pub meta: \
             BTreeMap<String, i64>,\n    pub weight_kg: f64,\n}",
        ),
        (
            "orders.OrderLine",
            "pub struct OrderLine {\n    pub sku: String,\n    pub quantity: u32,\n}",
        ),
        ("orders.Page", "pub struct Page<T> {\n    pub items: Vec<T>,\n    pub total: usize,\n}"),
        (
            "orders.Status",
            "pub enum Status {\n    /// Awaiting payment.\n    #[serde(rename = \"pending\")]\n    \
             Pending,\n    Paid,\n}",
        ),
        (
            "orders.Event",
            "pub enum Event {\n    Placed(Order),\n    Cancelled { reason: String },\n}",
        ),
    ]);
    let brief = scaffold_slice(&project, &slice).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    assert!(part.contains("\nuse std::collections::BTreeMap;\n"), "the map is imported: {part}");
    for declared in [
        "#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\npub struct Order {\n    /// \
         Who placed it.\n    #[serde(rename = \"customerId\")]\n    pub customer_id: String,\n    \
         /// The `lines` field.\n    pub lines: Vec<OrderLine>,\n    /// The `note` field.\n    \
         pub note: Option<String>,\n    /// The `meta` field.\n    pub meta: BTreeMap<String, \
         i64>,\n    /// The `weight_kg` field.\n    pub weight_kg: f64,\n}\n",
        "#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]\npub struct OrderLine {\n    \
         /// The `sku` field.\n    pub sku: String,\n    /// The `quantity` field.\n    pub \
         quantity: i64,\n}\n",
        "#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]\npub struct Page<T> {\n    \
         /// The `items` field.\n    pub items: Vec<T>,\n    /// The `total` field.\n    pub \
         total: i64,\n}\n",
        "#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]\npub enum Status {\n    \
         /// Awaiting payment.\n    #[serde(rename = \"pending\")]\n    Pending,\n    /// The \
         `Paid` variant.\n    Paid,\n}\n",
        "#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]\npub enum Event {}\n",
    ] {
        assert!(part.contains(declared), "the part lays `{declared}`: {part}");
    }
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
    let cited = "`pub enum Event {}` in `crates/orders/src/reading.rs`: the design type `orders.Event`, \
                 whose signature the scaffold could not lay, its key as quoted.";
    assert!(brief.contains(cited), "the brief cites `{cited}`: {brief}");
}

// CRLF signatures normalize to LF in both the laid declaration and its fenced doc block.
#[tokio::test]
async fn crlf_types() {
    let project = omnia_tree().await;
    let slice = typed_slice(&[
        ("orders.Order", "export interface Order {\r\n  id: string;\r\n  note?: string;\r\n}"),
        ("orders.Line", "/// A line.\r\npub struct Line {\r\n    pub sku: String,\r\n}"),
    ]);
    scaffold_slice(&project, &slice).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    assert!(!part.contains('\r'), "no carriage return reaches the part: {part:?}");
    for declared in [
        "/// ```text\n/// export interface Order {\n///   id: string;\n///   note?: string;\n/// \
         }\n/// ```\n",
        "pub struct Order {\n    /// The `id` field.\n    pub id: String,\n    /// The `note` \
         field.\n    pub note: Option<String>,\n}\n",
        "pub struct Line {\n    /// The `sku` field.\n    pub sku: String,\n}\n",
    ] {
        let declaration = if declared.starts_with("pub ") {
            format!("{DERIVES}{declared}")
        } else {
            declared.to_owned()
        };
        assert!(part.contains(&declaration), "the part lays `{declared}`: {part}");
    }
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
}

// A `#` comment outdented left of the class body attaches as the doc of the field beneath it
// without lowering the body's indent.
#[tokio::test]
async fn py_comment_doc() {
    let project = omnia_tree().await;
    let slice = typed_slice(&[(
        "orders.Order",
        "class Order(BaseModel):\n# what the wire carries\n    customer_id: str\n    quantity: \
         int = 1",
    )]);
    scaffold_slice(&project, &slice).await;

    let part = text(&project, "crates/orders/src/reading.rs");
    let declared = "#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]\npub struct Order \
                    {\n    /// what the wire carries.\n    pub customer_id: String,\n    /// The \
                    `quantity` field.\n    #[serde(default = \"default_quantity\")]\n    pub \
                    quantity: i64,\n}\n\nconst fn default_quantity() -> i64 {\n    1\n}\n";
    assert!(part.contains(declared), "the part lays every field: {part}");
    assert_parses(&project, &["crates/orders/src/reading.rs"]);
}
