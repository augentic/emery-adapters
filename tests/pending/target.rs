// A read of the store under a constant key whose miss is answered empty
// anywhere in the function that reads — a `None` arm answered as an empty
// map seven lines below it — is refused at the build with the answer named
// at its line and the read's beside it, while a read under a key built from
// the input, one whose miss fetches and stores the table, and a default on
// the hit's own arm, which decodes what the store held, pass. The slice's
// own turn writes the fetch into the read, and the accepted report names the
// module.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "empty_misses spellings are verified across consecutive build turns"
)]
async fn omnia_empty_miss() {
    let project = omnia_tree().await;
    let empty = "    let cached = StateStore::get(provider, RATES_KEY).await?;\n    let table = \
                 match cached {\n        Some(bytes) => {\n            let decoded: HashMap<String, \
                 u32> = serde_json::from_slice(&bytes).unwrap_or_default();\n            \
                 tracing::debug!(entries = decoded.len(), \"rates read from the store\");\n            \
                 decoded\n        }\n        None => HashMap::new(),\n    };\n    Ok(table)\n";
    let fetched = "    if let Some(bytes) = StateStore::get(provider, RATES_KEY).await? {\n        \
                   return Ok(serde_json::from_slice(&bytes).unwrap_or_default());\n    }\n    let \
                   bytes = fetch_rates(provider).await?;\n    StateStore::set(provider, RATES_KEY, \
                   &bytes, Some(3600)).await?;\n    decode(&bytes)\n";
    let module = |rates: &str| {
        format!(
            "//! Rates by region.\n\nuse std::collections::HashMap;\n\nuse omnia_sdk::{{HttpRequest, \
             StateStore}};\n\n/// The store key the rate table sits under.\npub const RATES_KEY: \
             &str = \"rates/table\";\n\n/// The rate table, fetched when the store holds none.\n///\n\
             /// # Errors\n///\n/// `bad_gateway` when the upstream refuses.\npub async fn rates<P: \
             HttpRequest + StateStore>(provider: &P) -> omnia_sdk::Result<HashMap<String, \
             u32>> {{\n{rates}}}\n\n/// The regions a customer chose, none when none yet.\n///\n/// \
             # Errors\n///\n/// `server_error` when the store refuses.\npub async fn chosen<P: \
             StateStore>(provider: &P, customer: &str) -> omnia_sdk::Result<Vec<String>> {{\n    \
             let key = format!(\"rates/chosen/{{customer}}\");\n    let Some(bytes) = \
             StateStore::get(provider, &key).await? else {{\n        return Ok(Vec::new());\n    \
             }};\n    Ok(serde_json::from_slice(&bytes).unwrap_or_default())\n}}\n\nasync fn \
             fetch_rates<P: HttpRequest>(_provider: &P) -> omnia_sdk::Result<Vec<u8>> {{\n    \
             Ok(Vec::new())\n}}\n\nfn decode(bytes: &[u8]) -> omnia_sdk::Result<HashMap<String, \
             u32>> {{\n    Ok(serde_json::from_slice(bytes).unwrap_or_default())\n}}\n"
        )
    };
    let first_tree = module(empty);
    let written = [("crates/rates/src/cache.rs", first_tree.as_str())];
    let report = r#"{"covered": [], "written": ["crates/rates/src/cache.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(0, [write_files(&written), declare_module("rates", "table", "cache")])
        .calling(1, [edit_files(&[("crates/rates/src/cache.rs", empty, fetched)])]);

    let slice = slice_for("rates-table", &["rates.table"]);
    let accepted =
        OMNIA.build_slice(&project, &model, &slice).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let fix = correction(&model);
    for line in [
        "a table read from the store under one key answers empty on a miss",
        "crates/rates/src/cache.rs:23: a miss answered as no entries (`None => HashMap::new()`) \
         after the read at line 16",
    ] {
        assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        fix.matches("crates/rates/src/cache.rs:").count(),
        1,
        "a read under a key built from the input, a default outside the reading function, and \
         one on the hit's own arm are no finding: {fix}"
    );
    assert!(
        text(&project, "crates/rates/src/cache.rs").contains("StateStore::set(provider, RATES_KEY"),
        "the miss fetches and stores the table"
    );
    assert!(
        accepted.written.iter().any(|path| path == "crates/rates/src/cache.rs"),
        "the module is reported: {:?}",
        accepted.written
    );

    {
        let project = omnia_tree().await;
        let empty = "    let cached = StateStore::get(provider, ZONES_KEY).await?;\n    let table = \
                     match cached {\n        Some(bytes) => {\n            let decoded: Vec<String> = \
                     serde_json::from_slice(&bytes)?;\n            tracing::debug!(entries = \
                     decoded.len(), \"zones read from the store\");\n            decoded\n        }\n        \
                     None => Vec::new(),\n    };\n    Ok(table)\n";
        let fetched = "    if let Some(bytes) = StateStore::get(provider, ZONES_KEY).await? {\n        \
                       return Ok(serde_json::from_slice(&bytes)?);\n    }\n    let bytes = \
                       fetch_zones(provider).await?;\n    StateStore::set(provider, ZONES_KEY, &bytes, \
                       Some(3600)).await?;\n    Ok(serde_json::from_slice(&bytes)?)\n";
        let module = |zones: &str| {
            format!(
                "//! Zones by region.\n\nuse omnia_sdk::{{HttpRequest, StateStore}};\n\n/// The store \
                 key the zone table sits under.\npub const ZONES_KEY: &str = \
                 \"zones/table\";\n\npub(crate) async fn zones<P: HttpRequest + StateStore>(provider: \
                 &P) -> omnia_sdk::Result<Vec<String>> {{\n{zones}}}\n\nasync fn fetch_zones<P: \
                 HttpRequest>(_provider: &P) -> omnia_sdk::Result<Vec<u8>> {{\n    Ok(Vec::new())\n}}\n"
            )
        };
        let first_tree = module(empty);
        let written = [("crates/zones/src/cache.rs", first_tree.as_str())];
        let report = r#"{"covered": [], "written": ["crates/zones/src/cache.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(0, [write_files(&written), declare_module("zones", "table", "cache")])
            .calling(1, [edit_files(&[("crates/zones/src/cache.rs", empty, fetched)])]);

        let slice = slice_for("zones-table", &["zones.table"]);
        let accepted = OMNIA
            .build_slice(&project, &model, &slice)
            .await
            .expect("the repaired tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        assert!(
            fix.contains(
                "crates/zones/src/cache.rs:16: a miss answered as no entries (`None => Vec::new()`) \
                 after the read at line 9"
            ),
            "the arm past the window is named: {fix}"
        );
        assert_eq!(
            fix.matches("crates/zones/src/cache.rs:").count(),
            1,
            "the fetch helper's own empty answer is no finding: {fix}"
        );
        assert!(
            accepted.written.iter().any(|path| path == "crates/zones/src/cache.rs"),
            "the module is reported: {:?}",
            accepted.written
        );
    }

    {
        let project = omnia_tree().await;
        let empty = "    let cached = StateStore::get(provider, ZONES_KEY).await?;\n    let zones = \
                     match cached {\n        Some(bytes) => serde_json::from_slice(&bytes)?,\n        \
                     None => Vec::new(),\n    };\n    Ok(zones)\n";
        let fetched = "    if let Some(bytes) = StateStore::get(provider, ZONES_KEY).await? {\n        \
                       return Ok(serde_json::from_slice(&bytes)?);\n    }\n    let bytes = \
                       fetch_zones(provider).await?;\n    StateStore::set(provider, ZONES_KEY, &bytes, \
                       Some(3600)).await?;\n    Ok(serde_json::from_slice(&bytes)?)\n";
        let module = |zones: &str| {
            format!(
                "//! Zones priced by the cached rates.\n\nuse omnia_sdk::{{HttpRequest, \
                 StateStore}};\n\n/// The store key the rate table sits under.\npub const RATES_KEY: \
                 &str = \"rates/table\";\n/// The store key the zone table sits under.\npub const \
                 ZONES_KEY: &str = \"zones/table\";\n\n/// The zones priced, once the rates are \
                 cached.\n///\n/// # Errors\n///\n/// `not_found` until the rates are cached.\npub \
                 async fn priced<P: HttpRequest + StateStore>(provider: &P) -> \
                 omnia_sdk::Result<Vec<String>> {{\n    let Some(rates) = StateStore::get(provider, \
                 RATES_KEY).await? else {{\n        return Err(omnia_sdk::not_found!(\"the rate table \
                 is not cached yet\"));\n    }};\n    let _ = rates;\n{zones}}}\n\nasync fn \
                 fetch_zones<P: HttpRequest>(_provider: &P) -> omnia_sdk::Result<Vec<u8>> {{\n    \
                 Ok(Vec::new())\n}}\n"
            )
        };
        let first_tree = module(empty);
        let written = [("crates/zones/src/cache.rs", first_tree.as_str())];
        let report = r#"{"covered": [], "written": ["crates/zones/src/cache.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(0, [write_files(&written), declare_module("zones", "table", "cache")])
            .calling(1, [edit_files(&[("crates/zones/src/cache.rs", empty, fetched)])]);

        let slice = slice_for("zones-table", &["zones.table"]);
        let accepted = OMNIA
            .build_slice(&project, &model, &slice)
            .await
            .expect("the repaired tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        assert!(
            fix.contains(
                "crates/zones/src/cache.rs:23: a miss answered as no entries (`None => Vec::new()`) \
                 after the read at line 20"
            ),
            "the second read's miss is named after the first read's `else`: {fix}"
        );
        assert_eq!(
            fix.matches("crates/zones/src/cache.rs:").count(),
            1,
            "the refusing `else` and the fetch helper's own empty answer are no finding: \
             {fix}"
        );
        assert!(
            accepted.written.iter().any(|path| path == "crates/zones/src/cache.rs"),
            "the module is reported: {:?}",
            accepted.written
        );
    }

    {
        let project = omnia_tree().await;
        let tail = "    if let Some(bytes) = StateStore::get(provider, FEES_KEY).await? {\n        return \
                    Ok(serde_json::from_slice(&bytes)?);\n    }\n    Ok(HashMap::new())\n";
        let fetched = "    if let Some(bytes) = StateStore::get(provider, FEES_KEY).await? {\n        \
                       return Ok(serde_json::from_slice(&bytes)?);\n    }\n    let bytes = \
                       fetch_fees(provider).await?;\n    StateStore::set(provider, FEES_KEY, &bytes, \
                       Some(3600)).await?;\n    Ok(serde_json::from_slice(&bytes)?)\n";
        let arm = "        Ok(None) | Err(_) => Ok(BTreeMap::new()),\n";
        let loaded = "        Ok(None) => {\n            let bytes = fetch_fees(provider).await?;\n            \
                      StateStore::set(provider, SURCHARGES_KEY, &bytes, Some(3600)).await?;\n            \
                      Ok(serde_json::from_slice(&bytes)?)\n        }\n        Err(error) => \
                      Err(error),\n";
        let module = |fees: &str, none: &str| {
            format!(
                "//! Fees by region.\n\nuse std::collections::{{BTreeMap, HashMap}};\n\nuse \
                 omnia_sdk::{{HttpRequest, StateStore}};\n\n/// The store key the fee table sits \
                 under.\npub const FEES_KEY: &str = \"fees/table\";\n\n/// The store key the surcharge \
                 table sits under.\npub const SURCHARGES_KEY: &str = \"fees/surcharges\";\n\n/// The fee \
                 table, fetched when the store holds none.\n///\n/// # Errors\n///\n/// `bad_gateway` \
                 when the upstream refuses.\npub async fn fees<P: HttpRequest + StateStore>(provider: \
                 &P) -> omnia_sdk::Result<HashMap<String, u32>> {{\n{fees}}}\n\n/// The surcharge \
                 table, fetched when the store holds none.\n///\n/// # Errors\n///\n/// `bad_gateway` \
                 when the upstream refuses.\npub async fn surcharges<P: HttpRequest + \
                 StateStore>(provider: &P) -> omnia_sdk::Result<BTreeMap<String, u32>> {{\n    match \
                 StateStore::get(provider, SURCHARGES_KEY).await {{\n        Ok(Some(bytes)) => \
                 Ok(serde_json::from_slice(&bytes)?),\n{none}    }}\n}}\n\nasync fn fetch_fees<P: \
                 HttpRequest>(_provider: &P) -> omnia_sdk::Result<Vec<u8>> {{\n    Ok(Vec::new())\n}}\n"
            )
        };
        let first_tree = module(tail, arm);
        let written = [("crates/fees/src/cache.rs", first_tree.as_str())];
        let report = r#"{"covered": [], "written": ["crates/fees/src/cache.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(0, [write_files(&written), declare_module("fees", "table", "cache")])
            .calling(
                1,
                [edit_files(&[
                    ("crates/fees/src/cache.rs", tail, fetched),
                    ("crates/fees/src/cache.rs", arm, loaded),
                ])],
            );

        let slice = slice_for("fees-table", &["fees.table"]);
        let accepted = OMNIA
            .build_slice(&project, &model, &slice)
            .await
            .expect("the repaired tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        for line in [
            "crates/fees/src/cache.rs:22: a miss answered as no entries (`Ok(HashMap::new())`) after \
             the read at line 19",
            "crates/fees/src/cache.rs:33: a miss answered as no entries (`Ok(None) | Err(_) => \
             Ok(BTreeMap::new())`) after the read at line 31",
        ] {
            assert!(fix.contains(line), "the correction carries `{line}`: {fix}");
        }
        assert_eq!(
            fix.matches("crates/fees/src/cache.rs:").count(),
            2,
            "the fetch helper's own empty tail is no finding: {fix}"
        );
        assert_eq!(
            text(&project, "crates/fees/src/cache.rs")
                .matches("StateStore::set(provider, ")
                .count(),
            2,
            "both misses fetch and store the table"
        );
        assert!(
            accepted.written.iter().any(|path| path == "crates/fees/src/cache.rs"),
            "the module is reported: {:?}",
            accepted.written
        );
    }

    {
        let project = omnia_tree().await;
        let empty = "    let cached = StateStore::get(\n        provider,\n        RATES_KEY,\n    )\n    \
                     .await?;\n    let table = match cached {\n        Some(bytes) => \
                     serde_json::from_slice(&bytes)?,\n        None => HashMap::new(),\n    };\n    \
                     Ok(table)\n";
        let fetched = "    if let Some(bytes) = StateStore::get(provider, RATES_KEY).await? {\n        \
                       return Ok(serde_json::from_slice(&bytes)?);\n    }\n    let bytes = \
                       fetch_rates(provider).await?;\n    StateStore::set(provider, RATES_KEY, \
                       &bytes, Some(3600)).await?;\n    Ok(serde_json::from_slice(&bytes)?)\n";
        let module = |rates: &str| {
            format!(
                "//! Rates by region.\n\nuse std::collections::HashMap;\n\nuse omnia_sdk::{{HttpRequest, \
                 StateStore}};\n\n/// The store key the rate table sits under.\npub const RATES_KEY: \
                 &str = \"rates/table\";\n\n/// The rate table, fetched when the store holds none.\n///\n\
                 /// # Errors\n///\n/// `bad_gateway` when the upstream refuses.\npub async fn rates<P: \
                 HttpRequest + StateStore>(provider: &P) -> omnia_sdk::Result<HashMap<String, \
                 u32>> {{\n{rates}}}\n\nasync fn fetch_rates<P: HttpRequest>(_provider: &P) -> \
                 omnia_sdk::Result<Vec<u8>> {{\n    Ok(Vec::new())\n}}\n"
            )
        };
        let first_tree = module(empty);
        let written = [("crates/rates/src/cache.rs", first_tree.as_str())];
        let report = r#"{"covered": [], "written": ["crates/rates/src/cache.rs"]}"#;
        let model = ScriptedModel::answering([report, report])
            .calling(0, [write_files(&written), declare_module("rates", "table", "cache")])
            .calling(1, [edit_files(&[("crates/rates/src/cache.rs", empty, fetched)])]);

        let slice = slice_for("rates-table", &["rates.table"]);
        OMNIA.build_slice(&project, &model, &slice).await.expect("the repaired tree is accepted");
        model.assert_exhausted();

        let fix = correction(&model);
        let expected = format!(
            "crates/rates/src/cache.rs:{}: a miss answered as no entries (`None => \
             HashMap::new()`) after the read at line {}",
            line_of(&first_tree, "None => HashMap::new()"),
            line_of(&first_tree, "StateStore::get(")
        );
        assert!(fix.contains(&expected), "the correction carries `{expected}`: {fix}");
        assert_eq!(
            fix.matches("crates/rates/src/cache.rs:").count(),
            1,
            "the fetch helper's own empty answer is no finding: {fix}"
        );
        assert!(
            text(&project, "crates/rates/src/cache.rs")
                .contains("StateStore::set(provider, RATES_KEY"),
            "the miss fetches and stores the table"
        );
    }
}

// A stem is one word, so a crate the turn writes under the head of a
// hyphenated stem of the slice, `crates/order/` holding the rest as a part
// of `order-items`, is refused at the build with the directory named beside
// the stem's crate the adapter scaffolded, while `common`, the slice's own stems,
// and a crate the tree held before the turn pass, the head of another of
// the slice's stems among them. The slice's own turn empties the split
// crate and drops its lines from the root manifest, and the accepted report
// names what the tree holds.
#[tokio::test]
async fn omnia_split_stem() {
    let project = omnia_tree().await;
    let shipment_manifest = OMNIA_MANIFEST.replace("orders", "shipment");
    project.write("crates/shipment/Cargo.toml", &shipment_manifest);
    project.write("crates/shipment/src/lib.rs", "//! The `shipment` stem.\n");
    let slice = slice_for(
        "order-items",
        &["order-items.add.reject-unknown-sku", "shipment-notes.record.keep-latest"],
    );
    let module = "//! Order items.\n\n/// How many lines an order holds.\n#[must_use]\npub fn \
                  count(items: &[u32]) -> usize {\n    items.len()\n}\n";
    let order_manifest = OMNIA_MANIFEST.replace("orders", "order");
    let split = [
        ("crates/order/Cargo.toml", order_manifest.as_str()),
        ("crates/order/src/lib.rs", "//! The `order` stem.\n\npub mod items;\n"),
        ("crates/order/src/items.rs", module),
    ];
    let head_path = "order = { path = \"crates/order\" }\n";
    let stem_path = "order-items = { path = \"crates/order-items\" }\n";
    let first = r#"{"covered": [], "written": ["crates/order/Cargo.toml", "crates/order/src/lib.rs", "crates/order/src/items.rs", "Cargo.toml"]}"#;
    let repaired = r#"{"covered": [], "written": ["Cargo.toml"]}"#;
    let model = ScriptedModel::answering([first, repaired])
        .calling(
            0,
            [
                write_files(&split),
                edit_files(&[(
                    "Cargo.toml",
                    OMNIA_PATH_CRATE_ANCHOR,
                    &format!("{OMNIA_PATH_CRATE_ANCHOR}{head_path}"),
                )]),
            ],
        )
        .calling(
            1,
            [
                edit_files(&[("Cargo.toml", head_path, "")]),
                delete_files(&[
                    "crates/order/Cargo.toml",
                    "crates/order/src/lib.rs",
                    "crates/order/src/items.rs",
                ]),
            ],
        );

    let report =
        OMNIA.build_slice(&project, &model, &slice).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for line in [
        "a stem is one word and is never split at its hyphen",
        "`crates/order/` is written for `order`, the head of the stem `order-items`, whose crate \
         is `crates/order-items/` (package `order-items`, path `order_items`)",
    ] {
        assert!(correction.contains(line), "the correction carries `{line}`: {correction}");
    }
    for named in ["`crates/shipment/`", "`crates/common/`", "`crates/shipment-notes/`"] {
        assert!(!correction.contains(named), "{named} is no finding: {correction}");
    }
    assert_eq!(correction.matches("is written for").count(), 1, "one finding: {correction}");
    for scaffolded in
        ["crates/order-items/src/order_items.rs", "crates/shipment-notes/src/order_items.rs"]
    {
        assert!(
            project.read(scaffolded).is_some(),
            "the adapter scaffolded `{scaffolded}` for the slice's stem"
        );
    }
    assert!(project.read("crates/order/src/items.rs").is_none(), "the split crate is emptied");
    let manifest = text(&project, "Cargo.toml");
    assert!(manifest.contains(stem_path), "the root manifest names the stem: {manifest}");
    assert!(
        !manifest.contains(head_path),
        "the root manifest no longer names the head: {manifest}"
    );
    assert_eq!(report.written, ["Cargo.toml"], "a removed file is not reported");
}

// A stem whose entry exposes a `handlers()` that no entry of the root's
// array lists compiles clean and serves nothing, so the verdict is refused
// with the entry named at the line of each unlisted `handlers()`, whatever
// the checks answered, a hyphenated stem read as the path it spells and a
// `pub(crate)` fold, or a stem exposing none, being the compiler's. The
// entry added is the repair.
#[tokio::test]
async fn omnia_stem_unmerged() {
    let project = omnia_tree().await;
    project.write("crates/orders/src/lib.rs", OMNIA_ENTRY);
    project.write("crates/orders/src/reading.rs", OMNIA_PART);
    project.write(
        "crates/order-items/src/lib.rs",
        "//! The `order-items` stem.\n\npub mod adding;\n\n/// The stem's handlers.\npub fn \
         handlers<P: omnia_sdk::Capabilities>() -> omnia_sdk::api::Handlers<P> {\n    \
         omnia_sdk::api::Handlers::from([adding::handlers()])\n}\n",
    );
    project.write(
        "crates/billing/src/lib.rs",
        "//! The `billing` stem.\n\nmod charging;\n\npub(crate) fn handlers<P: \
         omnia_sdk::Capabilities>() -> omnia_sdk::api::Handlers<P> {\n    \
         omnia_sdk::api::Handlers::from([charging::handlers()])\n}\n",
    );
    project.write(
        "crates/auth/src/lib.rs",
        "//! The `auth` stem: the rule every guarded handler calls first.\n\n/// Admit a \
         bearer.\n///\n/// # Errors\n///\n/// `unauthorized` for a bearer the deployment does \
         not know.\npub fn authorise(bearer: &str) -> omnia_sdk::Result<()> {\n    todo!()\n}\n",
    );
    project.write(
        "src/lib.rs",
        omnia_seed("src/lib.rs").replace(
            OMNIA_ROOT_ANCHOR,
            "    Handlers::from([order_items::handlers()]).with_state(Client::new(provider))\n",
        ),
    );
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files(&[(
            "src/lib.rs",
            "Handlers::from([order_items::handlers()])",
            "Handlers::from([order_items::handlers(), orders::handlers()])",
        )])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the merged tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    let handlers_at = line_of(OMNIA_ENTRY, "pub fn handlers");
    for line in [
        "a stem's `handlers()` is reached through the root list alone".to_owned(),
        format!(
            "crates/orders/src/lib.rs:{handlers_at}: `orders::handlers()` is listed by no entry \
             of `src/lib.rs`"
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["order_items", "billing", "auth"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    assert!(
        text(&project, "src/lib.rs").contains("orders::handlers()"),
        "the root's array holds the entry the repair added"
    );
}

// A module under a stem's `src/` its entry declares by no `mod` line is
// compiled by nothing, and a handler, a type, or an inline module in an
// entry that composes parts is a part folded into it, as a verify's shell
// leaves a tree when it moves a file, so the verdict is refused with each
// named at its line, whatever the checks answered, while the parts the
// entry declares, its `use` lines and two folds, a plain library entry
// exposing neither fold, and `common`'s own entry pass. Declaring the module
// and putting the items back in a part is the repair.
#[tokio::test]
async fn omnia_undeclared_part() {
    let project = omnia_tree().await;
    let folded = "\n/// A quote for an order.\n#[derive(serde::Serialize)]\npub struct Quote {\n    \
                  /// The total in cents.\n    pub total_cents: i64,\n}\n\npub(crate) async fn \
                  price<P: Capabilities>(\n    input: pricing::PriceInput, context: \
                  Context<P>,\n) -> omnia_sdk::Result<Quote> {\n    let _ = (&input, \
                  &context);\n    todo!()\n}\n\nmod helpers {\n    pub(crate) fn cents(total: \
                  f64) -> i64 {\n        (total * 100.0) as i64\n    }\n}\n";
    let entry = format!(
        "{}{folded}",
        OMNIA_ENTRY.replace(
            "use omnia_sdk::api::Handlers;\n",
            "use omnia_sdk::api::{Context, Handlers};\n"
        )
    );
    project.write("crates/orders/src/lib.rs", &entry);
    project.write("crates/orders/src/reading.rs", OMNIA_PART);
    project.write(
        "crates/orders/src/pricing.rs",
        "//! Prices an order.\n\n/// The input of a price.\n#[derive(serde::Deserialize)]\npub \
         struct PriceInput {\n    /// The order's id.\n    pub id: String,\n}\n",
    );
    project.write(
        "crates/auth/src/lib.rs",
        "//! The `auth` stem: the rule every guarded handler calls first.\n\n/// Admit a \
         bearer.\n///\n/// # Errors\n///\n/// `unauthorized` for a bearer the deployment does \
         not know.\npub fn authorise(bearer: &str) -> omnia_sdk::Result<()> {\n    todo!()\n}\n",
    );
    project.write("src/lib.rs", omnia_root_with_orders());
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files(&[
            ("crates/orders/src/lib.rs", folded, ""),
            (
                "crates/orders/src/lib.rs",
                "pub mod reading;\n",
                "pub mod pricing;\npub mod reading;\n",
            ),
            ("crates/orders/src/lib.rs", "{Context, Handlers}", "Handlers"),
        ])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    for line in [
        "a stem's entry declares its parts and holds nothing of its own".to_owned(),
        "crates/orders/src/pricing.rs: declared by no `pub mod pricing;` line of \
         `crates/orders/src/lib.rs`"
            .to_owned(),
        format!(
            "crates/orders/src/lib.rs:{}: `struct Quote` stands in the entry, which composes its \
             parts and holds nothing of its own",
            line_of(&entry, "pub struct Quote")
        ),
        format!(
            "crates/orders/src/lib.rs:{}: `fn price` stands in the entry",
            line_of(&entry, "pub(crate) async fn price")
        ),
        format!(
            "crates/orders/src/lib.rs:{}: `mod helpers` stands in the entry",
            line_of(&entry, "mod helpers {")
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["reading.rs:", "`fn handlers`", "`use", "auth", "common/src/lib.rs"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    let repaired = text(&project, "crates/orders/src/lib.rs");
    assert!(
        repaired.contains("pub mod pricing;\npub mod reading;\n") && !repaired.contains("Quote"),
        "the entry declares the part and holds nothing of its own: {repaired}"
    );
}

// A topic of the shared table no module outside `common` names is published
// and consumed by nothing, so the verdict is refused with the constant named
// at its line, a mention in a comment counting for nothing, while a topic a
// part names passes. Removing the constant is the repair.
#[tokio::test]
async fn omnia_topic_unnamed() {
    let project = omnia_tree().await;
    let returned = "\n/// An order was returned.\npub const ORDER_RETURNED: &str = \
                    \"order-returned\";\n";
    let table = format!("{}{OMNIA_TABLE_LINE}{returned}", omnia_seed("crates/common/src/topic.rs"));
    project.write("crates/common/src/topic.rs", &table);
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write(
        "crates/orders/src/reading.rs",
        format!("{OMNIA_PART}\n// A return lands on `topic::ORDER_RETURNED` once stated.\n"),
    );
    let model = ScriptedModel::answering([PASSED, PASSED])
        .calling(1, [edit_files(&[("crates/common/src/topic.rs", returned, "")])]);

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    let returned_at = line_of(&table, "pub const ORDER_RETURNED");
    for line in [
        "a topic of the shared table is named by no module".to_owned(),
        format!(
            "crates/common/src/topic.rs:{returned_at}: topic `ORDER_RETURNED` is named by no module"
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    assert!(!correction.contains("ORDER_PLACED"), "`ORDER_PLACED` is no finding: {correction}");
    let table = text(&project, "crates/common/src/topic.rs");
    assert!(table.contains("ORDER_PLACED") && !table.contains("ORDER_RETURNED"), "{table}");
}

// A crate a stem's manifest names that no module or test of the stem spells
// is compiled for nothing, so the verdict is refused with the dependency
// named at its line, while a crate a module uses, one a test alone uses, and
// one of the layout's fixed lines pass, and a mention in a comment counts for
// nothing. Removing the line is the repair.
#[tokio::test]
async fn omnia_unused_dep() {
    let project = omnia_tree().await;
    let unused = "uuid.workspace = true\n";
    let manifest = format!(
        "{OMNIA_MANIFEST}chrono.workspace = true\nquick-xml = {{ version = \"0.37\", features = \
         [\"serialize\"] }}\nhttp.workspace = true\n{unused}"
    );
    project.write("crates/orders/Cargo.toml", &manifest);
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write(
        "crates/orders/src/reading.rs",
        "//! Reads orders.\n\n/// When an order was read.\n#[must_use]\npub fn read_at() -> \
         chrono::DateTime<chrono::Utc> {\n    chrono::Utc::now()\n}\n\n/// An order read from \
         its wire form.\n///\n/// # Errors\n///\n/// `bad_request` for a payload that does not \
         parse.\npub fn parse(payload: &[u8]) -> omnia_sdk::Result<Order> {\n    \
         quick_xml::de::from_reader(payload).map_err(|error| omnia_sdk::bad_request!(\"order: \
         {error}\"))\n}\n\n// An id is the caller's, never a `uuid` minted here.\n/// An \
         order.\n#[derive(serde::Deserialize)]\npub struct Order {\n    /// Its id.\n    pub id: \
         String,\n}\n",
    );
    project.write(
        "crates/orders/tests/reading.rs",
        "//! The `orders` stem's reading.\n\n#[tokio::test]\nasync fn an_order_is_read() {\n    \
         let request = http::Request::builder().body(()).expect(\"a request\");\n    \
         drop(request);\n}\n",
    );
    let model = ScriptedModel::answering([PASSED, PASSED])
        .calling(1, [edit_files(&[("crates/orders/Cargo.toml", unused, "")])]);

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let fix = correction(&model);
    let unused_at = line_of(&manifest, "uuid.workspace");
    for line in [
        "a stem's manifest names the crates its files use and nothing more".to_owned(),
        format!(
            "crates/orders/Cargo.toml:{unused_at}: dependency `uuid` is used by no file of \
             `crates/orders/`"
        ),
    ] {
        assert!(fix.contains(&line), "the correction carries `{line}`: {fix}");
    }
    for absent in ["chrono", "quick-xml", "http", "serde_json"] {
        assert!(!fix.contains(absent), "`{absent}` is no finding: {fix}");
    }
    let manifest = text(&project, "crates/orders/Cargo.toml");
    assert!(manifest.contains("chrono") && !manifest.contains("uuid"), "{manifest}");

    {
        let project = omnia_tree().await;
        let unused = "uuid.workspace = true\n";
        let manifest = format!("{OMNIA_MANIFEST}chrono.workspace = true\n{unused}");
        project.write("crates/orders/Cargo.toml", &manifest);
        project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
        project.write(
            "crates/orders/src/reading.rs",
            "//! Reads orders.\n\n/// The id's wire form.\n#[must_use]\npub fn id_format() -> &'static \
             str {\n    \"uuid\"\n}\n\n/// Logs when an order was read.\npub fn read_at() {\n    \
             tracing::info!(at = %chrono::Utc::now(), \"order read, its id a uuid::Uuid\");\n}\n",
        );
        let model = ScriptedModel::answering([PASSED, PASSED])
            .calling(1, [edit_files(&[("crates/orders/Cargo.toml", unused, "")])]);

        let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
        model.assert_exhausted();

        assert!(verdict.passed);
        let fix = correction(&model);
        let unused_at = line_of(&manifest, "uuid.workspace");
        assert!(
            fix.contains(&format!(
                "crates/orders/Cargo.toml:{unused_at}: dependency `uuid` is used by no file of \
                 `crates/orders/`"
            )),
            "a crate spelled only in a string literal is a finding: {fix}"
        );
        assert!(!fix.contains("chrono"), "a path in a macro's arguments is a use: {fix}");
        assert!(!text(&project, "crates/orders/Cargo.toml").contains("uuid"));
    }
}

// A part that publishes in a stem whose entry registers no part, and whose
// crate no other stem calls, is never run, so the verdict is refused with
// the part named at its first `Publish` in code, a mention in its doc
// counting for nothing, while a publishing stem whose entry registers a
// part and one another stem's module reaches pass. The repair writes the
// trigger: the topic's constant, the `.topic(..)` in the part's
// `handlers()`, and the part's entry in the stem's array.
#[tokio::test]
async fn omnia_pub_unreached() {
    let project = omnia_tree().await;
    let charged =
        "\n/// A charge was taken.\npub const BILLING_CHARGED: &str = \"billing-charged\";\n";
    project.write(
        "crates/common/src/topic.rs",
        format!("{}{charged}", omnia_seed("crates/common/src/topic.rs")),
    );
    let entry = OMNIA_ENTRY
        .replace("pub mod reading;", "pub mod publishing;")
        .replace("Handlers::from([reading::handlers()])", "Handlers::from([])");
    let handler = "pub(crate) async fn on_placed<P: Config + Publish>(\n    context: Context<P>, \
                   input: Order,\n) -> Result<()> {\n    todo!()\n}\n";
    let part = format!(
        "//! Publishes placed orders.\n\nuse common::topic;\nuse omnia_sdk::api::{{Context, \
         Handlers}};\nuse omnia_sdk::{{Capabilities, Config, Publish, Result}};\n\n/// An order \
         as the wire carries it.\n#[derive(serde::Deserialize)]\npub struct Order {{\n    /// \
         Its id.\n    pub id: String,\n}}\n\n{handler}"
    );
    project.write("crates/orders/src/lib.rs", &entry);
    project.write("crates/orders/src/publishing.rs", &part);
    reached_publishers(&project);
    let registration = "pub(crate) fn handlers<P: Capabilities>() -> Handlers<P> {\n    \
                        Handlers::new().topic(topic::ORDER_PLACED, on_placed)\n}\n\n";
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files(&[
            ("crates/common/src/topic.rs", charged, &format!("{charged}{OMNIA_TABLE_LINE}")),
            ("crates/orders/src/publishing.rs", handler, &format!("{registration}{handler}")),
            (
                "crates/orders/src/lib.rs",
                "Handlers::from([])",
                "Handlers::from([publishing::handlers()])",
            ),
        ])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    let publish_at = line_of(&part, "use omnia_sdk::{Capabilities, Config, Publish, Result};");
    for line in [
        "the host runs a stem through its `handlers()` alone".to_owned(),
        format!(
            "crates/orders/src/publishing.rs:{publish_at}: `Publish` in a stem no route or topic \
             reaches"
        ),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["billing", "audit"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    assert!(
        text(&project, "crates/orders/src/lib.rs").contains("publishing::handlers()"),
        "the entry's array holds the part the repair added"
    );
    assert!(
        text(&project, "crates/orders/src/publishing.rs").contains("topic::ORDER_PLACED"),
        "the part consumes the topic the repair wrote"
    );
}

// Two publishing stems the check credits as reached: `billing`, whose entry
// registers the part that publishes and which the root list names, and
// `audit`, which no entry registers and `billing`'s handler calls.
fn reached_publishers(project: &Scratch) {
    project.write(
        "crates/billing/src/lib.rs",
        OMNIA_ENTRY.replace("reading", "charging").replace("orders", "billing"),
    );
    project.write(
        "crates/billing/src/charging.rs",
        "//! Takes charges.\n\nuse audit::recording::record;\nuse common::topic;\nuse \
         omnia_sdk::api::{Context, Handlers};\nuse omnia_sdk::{Capabilities, Publish, \
         Result};\n\npub(crate) fn handlers<P: Capabilities>() -> Handlers<P> {\n    \
         Handlers::new().topic(topic::BILLING_CHARGED, on_charged)\n}\n\npub(crate) async fn \
         on_charged<P: Publish>(context: Context<P>, input: String) -> Result<()> {\n    \
         record(context.provider(), &input).await\n}\n",
    );
    project.write("crates/audit/src/lib.rs", "//! # audit\n\npub mod recording;\n");
    project.write(
        "crates/audit/src/recording.rs",
        "//! Records what the stems did.\n\nuse omnia_sdk::Publish;\n\n/// Record one \
         action.\n///\n/// # Errors\n///\n/// `bad_gateway` when the stream refuses.\npub async \
         fn record<P: Publish>(provider: &P, action: &str) -> omnia_sdk::Result<()> {\n    \
         todo!()\n}\n",
    );
    project.write(
        "src/lib.rs",
        omnia_seed("src/lib.rs").replace(
            OMNIA_ROOT_ANCHOR,
            "    Handlers::from([orders::handlers(), billing::handlers()])\n        \
             .with_state(Client::new(provider))\n",
        ),
    );
}

// A refusal answered `Ok(())` — in a `let Ok(..) = .. else` block, an
// `Err(..) =>` arm, or an `is_err()` branch — is a delivery or a call lost
// as processed, so the verdict is refused with each answer named at its
// line, while a `let Some(..) = .. else` answering an empty list and an
// `Err(..)` arm returning the error pass. Returning the error is the
// repair.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "swallowed_rejections arms are repaired in consecutive verify turns"
)]
async fn omnia_swallowed_err() {
    let project = omnia_tree().await;
    let invalid = "        tracing::warn!(\"invalid order\");\n        return Ok(());\n";
    let unstored = "    if remember(provider, &order).await.is_err() {\n        return \
                    Ok(());\n    }\n";
    let unsent = "        Err(_) => Ok(()),\n";
    let module = format!(
        "//! Reads orders.\n\nuse omnia_sdk::api::Context;\nuse omnia_sdk::{{HttpRequest, \
         StateStore, bad_request}};\n\n/// An order as the wire carries \
         it.\n#[derive(serde::Deserialize)]\npub struct Order {{\n    /// Its id.\n    pub id: \
         String,\n}}\n\npub(crate) async fn on_placed<P: HttpRequest + StateStore>(\n    input: \
         Order, context: Context<P>,\n) -> omnia_sdk::Result<()> {{\n    let provider = \
         context.provider();\n    let Ok(order) = validate(&input) else {{\n{invalid}    \
         }};\n{unstored}    match notify(provider, &order).await {{\n        Ok(()) => \
         Ok(()),\n{unsent}    }}\n}}\n\npub(crate) async fn lines<P: StateStore>(provider: &P, \
         id: &str) -> omnia_sdk::Result<Vec<String>> {{\n    let Some(bytes) = \
         StateStore::get(provider, &format!(\"orders/{{id}}/lines\")).await? else {{\n        \
         return Ok(vec![]);\n    }};\n    match serde_json::from_slice(&bytes) {{\n        \
         Ok(lines) => Ok(lines),\n        Err(error) => return Err(bad_request!(\"lines: \
         {{error}}\")),\n    }}\n}}\n"
    );
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write("crates/orders/src/reading.rs", &module);
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files(&[
            (
                "crates/orders/src/reading.rs",
                invalid,
                "        return Err(bad_request!(\"invalid order\"));\n",
            ),
            ("crates/orders/src/reading.rs", unstored, "    remember(provider, &order).await?;\n"),
            ("crates/orders/src/reading.rs", unsent, "        Err(error) => Err(error),\n"),
        ])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let fix = correction(&model);
    let let_else_at = line_of(&module, "let Ok(order)");
    let is_err_at = line_of(&module, ".is_err() {");
    for line in [
        "a delivery or a call the code refused is answered `Ok(())`, as processed".to_owned(),
        format!(
            "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `let Ok(..) = .. \
             else` block at line {let_else_at} caught",
            line_of(&module, "tracing::warn!") + 1
        ),
        format!(
            "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `is_err()` branch \
             at line {is_err_at} caught",
            is_err_at + 1
        ),
        format!(
            "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `Err(..) =>` arm \
             caught",
            line_of(&module, "Err(_) => Ok(())")
        ),
    ] {
        assert!(fix.contains(&line), "the correction carries `{line}`: {fix}");
    }
    assert_eq!(
        fix.matches("crates/orders/src/reading.rs:").count(),
        3,
        "an empty list answered where the store holds none and an arm returning its error are \
         no finding: {fix}"
    );
    let repaired = text(&project, "crates/orders/src/reading.rs");
    assert!(
        repaired.contains("Err(bad_request!(\"invalid order\"))")
            && repaired.contains("Err(error) => Err(error)")
            && !repaired.contains("Err(_) => Ok(())"),
        "{repaired}"
    );

    {
        let project = omnia_tree().await;
        let invalid = "    let Ok(order) = validate(&input) else { return Ok(()) };\n";
        let unstored = "    if remember(provider, &order).await.is_err() { return Ok(()); }\n";
        let unsent = "    if let Err(error) = notify(provider, &order).await { \
                      tracing::warn!(%error); return Ok(()); }\n";
        let module = format!(
            "//! Reads orders.\n\nuse omnia_sdk::api::Context;\nuse omnia_sdk::{{HttpRequest, \
             StateStore, bad_request}};\n\n/// An order as the wire carries \
             it.\n#[derive(serde::Deserialize)]\npub struct Order {{\n    /// Its id.\n    pub id: \
             String,\n}}\n\npub(crate) async fn on_placed<P: HttpRequest + StateStore>(\n    input: \
             Order, context: Context<P>,\n) -> omnia_sdk::Result<()> {{\n    let provider = \
             context.provider();\n{invalid}{unstored}{unsent}    let Ok(()) = audit(provider, \
             &order).await else {{ return Err(bad_request!(\"unaudited\")) }};\n    Ok(())\n}}\n"
        );
        project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
        project.write("crates/orders/src/reading.rs", &module);
        let model = ScriptedModel::answering([PASSED, PASSED]).calling(
            1,
            [edit_files(&[
                ("crates/orders/src/reading.rs", invalid, "    let order = validate(&input)?;\n"),
                (
                    "crates/orders/src/reading.rs",
                    unstored,
                    "    remember(provider, &order).await?;\n",
                ),
                ("crates/orders/src/reading.rs", unsent, "    notify(provider, &order).await?;\n"),
            ])],
        );

        let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
        model.assert_exhausted();

        assert!(verdict.passed);
        let fix = correction(&model);
        for line in [
            "a delivery or a call the code refused is answered `Ok(())`, as processed".to_owned(),
            format!(
                "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `let Ok(..) = .. \
                 else` block caught",
                line_of(&module, "let Ok(order)")
            ),
            format!(
                "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `is_err()` branch \
                 caught",
                line_of(&module, ".is_err() {")
            ),
            format!(
                "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `if let Err(..)` \
                 branch caught",
                line_of(&module, "if let Err(error)")
            ),
        ] {
            assert!(fix.contains(&line), "the correction carries `{line}`: {fix}");
        }
        assert_eq!(
            fix.matches("crates/orders/src/reading.rs:").count(),
            3,
            "a one-line `let Ok(()) = .. else` returning the error and the handler's own tail are \
             no finding: {fix}"
        );
        let repaired = text(&project, "crates/orders/src/reading.rs");
        assert!(
            repaired.contains("let order = validate(&input)?;")
                && repaired.contains("notify(provider, &order).await?;")
                && !repaired.contains("return Ok(())"),
            "{repaired}"
        );
    }

    {
        let project = omnia_tree().await;
        let invalid = "    let Ok(order) = validate(&input)\n        .await\n    else {\n        return \
                       Ok(());\n    };\n";
        let module = format!(
            "//! Reads orders.\n\nuse omnia_sdk::api::Context;\nuse omnia_sdk::{{HttpRequest, \
             StateStore}};\n\n/// An order as the wire carries it.\n#[derive(serde::Deserialize)]\npub \
             struct Order {{\n    /// Its id.\n    pub id: String,\n}}\n\npub(crate) async fn \
             on_placed<P: HttpRequest + StateStore>(\n    input: Order, context: Context<P>,\n) -> \
             omnia_sdk::Result<()> {{\n    let provider = context.provider();\n{invalid}    \
             remember(provider, &order).await?;\n    Ok(())\n}}\n"
        );
        project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
        project.write("crates/orders/src/reading.rs", &module);
        let model = ScriptedModel::answering([PASSED, PASSED]).calling(
            1,
            [edit_files(&[(
                "crates/orders/src/reading.rs",
                invalid,
                "    let order = validate(&input).await?;\n",
            )])],
        );

        let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
        model.assert_exhausted();

        assert!(verdict.passed);
        let fix = correction(&model);
        let expected = format!(
            "crates/orders/src/reading.rs:{}: `Ok(())` answers the refusal the `let Ok(..) = .. \
             else` block at line {} caught",
            line_of(&module, "return Ok(())"),
            line_of(&module, "let Ok(order)")
        );
        assert!(fix.contains(&expected), "the correction carries `{expected}`: {fix}");
        assert_eq!(
            fix.matches("crates/orders/src/reading.rs:").count(),
            1,
            "the handler's own tail is no finding: {fix}"
        );
        assert!(
            text(&project, "crates/orders/src/reading.rs").contains("validate(&input).await?;"),
            "the error is propagated"
        );
    }
}

// A setting whose name spells `FORMAT` reads a parser's syntax from the
// deployment, so the verdict is refused with the setting named at its
// line, while the settings beside it and a format constant holding the
// syntax itself pass. Holding the syntax in the constant is the repair.
#[tokio::test]
async fn omnia_format_setting() {
    let project = omnia_tree().await;
    let setting = "pub(crate) const DATE_FORMAT: &str = \"DATE_FORMAT\";\n";
    let module = format!(
        "//! Reads orders.\n\npub(crate) const STATIONS: &str = \"STATIONS\";\npub(crate) const \
         BLOCK_MGT_URL: &str = \"BLOCK_MGT_URL\";\npub(crate) const TIMEZONE: &str = \
         \"TIMEZONE\";\n{setting}pub(crate) const ISSUE_FORMAT: &str = \"%d/%m/%Y\";\n"
    );
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write("crates/orders/src/reading.rs", &module);
    let model = ScriptedModel::answering([PASSED, PASSED]).calling(
        1,
        [edit_files(&[(
            "crates/orders/src/reading.rs",
            setting,
            "pub(crate) const DATE_FORMAT: &str = \"%d/%m/%Y\";\n",
        )])],
    );

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let correction = correction(&model);
    let setting_at = line_of(&module, "DATE_FORMAT");
    for line in [
        "a format is the parser's syntax and never a deployment value".to_owned(),
        format!("crates/orders/src/reading.rs:{setting_at}: setting `DATE_FORMAT` names a format"),
    ] {
        assert!(correction.contains(&line), "the correction carries `{line}`: {correction}");
    }
    for absent in ["STATIONS", "BLOCK_MGT_URL", "TIMEZONE", "ISSUE_FORMAT"] {
        assert!(!correction.contains(absent), "`{absent}` is no finding: {correction}");
    }
    let repaired = text(&project, "crates/orders/src/reading.rs");
    assert!(
        repaired.contains("\"%d/%m/%Y\"") && !repaired.contains("\"DATE_FORMAT\""),
        "{repaired}"
    );
}

// A module that does not parse is refused with its path and the line the
// parser stopped at, read by no other rule, since the compiler refuses it
// too; repairing its syntax is the repair, and the repaired tree is
// accepted.
#[tokio::test]
async fn omnia_module_unparsed() {
    let project = omnia_tree().await;
    let unterminated = "    let key = format!(\"orders/{id}\")\n";
    let module = format!(
        "//! Reads orders.\n\n/// The key of an order.\n#[must_use]\npub fn key(id: &str) -> \
         String {{\n{unterminated}    key\n}}\n\npub fn run() {{}}\n"
    );
    project.write("crates/orders/src/lib.rs", "//! The `orders` stem.\n\npub mod reading;\n");
    project.write("crates/orders/src/reading.rs", &module);
    let model = ScriptedModel::answering([PASSED, PASSED, PASSED])
        .calling(
            1,
            [edit_files(&[(
                "crates/orders/src/reading.rs",
                unterminated,
                "    let key = format!(\"orders/{id}\");\n",
            )])],
        )
        .calling(2, [edit_files(&[("crates/orders/src/reading.rs", "\npub fn run() {}\n", "")])]);

    let verdict = OMNIA.verify(&project, &model).await.expect("the repaired tree is accepted");
    model.assert_exhausted();

    assert!(verdict.passed);
    let corrections: Vec<String> = model
        .exchanges()
        .into_iter()
        .filter(|exchange| exchange.tool == "check")
        .filter_map(|exchange| exchange.outcome.err())
        .collect();
    let [unparsed, lifecycle] = corrections.as_slice() else {
        panic!("two checks are refused: {corrections:?}");
    };
    for line in [
        "a module that does not parse is read by no check and refused by the compiler; repair \
         its syntax through `edit_files`:"
            .to_owned(),
        format!("crates/orders/src/reading.rs:{}: ", line_of(&module, "    key")),
    ] {
        assert!(unparsed.contains(&line), "the correction carries `{line}`: {unparsed}");
    }
    assert!(
        !unparsed.contains("a run of its own"),
        "a module that does not parse is read by no other rule: {unparsed}"
    );
    assert!(
        lifecycle.contains(&format!(
            "crates/orders/src/reading.rs:{}: a run of its own (`fn run`)",
            line_of(&module, "pub fn run")
        )),
        "the repaired module is read by every rule: {lifecycle}"
    );
    assert!(
        text(&project, "crates/orders/src/reading.rs").contains("format!(\"orders/{id}\");"),
        "the syntax is repaired"
    );
}

fn line_of(text: &str, needle: &str) -> usize {
    text.lines()
        .position(|line| line.contains(needle))
        .map_or_else(|| panic!("`{needle}` is a line of:\n{text}"), |index| index + 1)
}

// A later serial slice of a part (`index > 1`) extends the held module and
// test file in place: its new path constants, handlers, functions, and
// ignored scenario tests are appended byte for byte after what the first
// slice's turn left, its new route is chained onto `handlers()`, the guard
// holds the appended items and markers, and the brief names the module and
// test file as `held, extended`.
#[tokio::test]
async fn omnia_serial_extend() {
    let project = omnia_tree().await;
    let mut first = omnia_slice();
    first.count = 2;
    let first_report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
    let first_model = ScriptedModel::answering([first_report]).calling(
        0,
        [edit_files(&[
            ("crates/orders/src/reading.rs", OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
            ("crates/orders/src/reading.rs", OMNIA_BOUND, OMNIA_BOUND_NARROWED),
            ("crates/orders/src/reading.rs", OMNIA_SDK_USE, OMNIA_SDK_USE_NARROWED),
            ("crates/orders/tests/reading.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
        ])],
    );
    OMNIA.build_slice(&project, &first_model, &first).await.expect("first slice builds");
    first_model.assert_exhausted();
    let held_module = text(&project, "crates/orders/src/reading.rs");
    let held_tests = text(&project, "crates/orders/tests/reading.rs");
    let before = files_under(project.path());

    let mut second = slice_for("orders-reading", &["orders.list", "orders.count"]);
    second.id = "SLICE-002".to_owned();
    second.index = 2;
    second.count = 2;
    second.requirements[0].id = "REQ-002".to_owned();
    second.requirements[0].statement = vec!["Lists every order.".to_owned()];
    second.requirements[0].trigger = Some(routed("GET", "/orders"));
    second.requirements[0].scenarios = vec![Scenario {
        name: "Every order is listed".to_owned(),
        given: vec!["an order 42".to_owned()],
        when: "GET /orders is called".to_owned(),
        then: "the orders are answered".to_owned(),
        and: Vec::new(),
    }];
    second.requirements[1].id = "REQ-003".to_owned();
    second.requirements[1].statement = vec!["Counts the orders.".to_owned()];
    let second_model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &second_model, &second).await.expect("second slice scaffolds");
    second_model.assert_exhausted();

    assert_eq!(files_under(project.path()), before, "no numbered module or extra file is written");
    let expected_module = format!(
        "{}\n\npub(crate) const ORDERS: &str = \"/orders\";\n\n/// The output of `GET \
         /orders`.\n#[derive(Debug, Serialize)]\npub struct ListOutput {{}}\n\n// REQ-002 \
         orders.list: Lists every order.\npub(crate) async fn list<P>(context: Context<P>) -> \
         Result<Json<ListOutput>>\nwhere\n    P: Capabilities,\n{{\n    let _ = &context;\n    \
         todo!(\"REQ-002 orders.list: the handler\")\n}}\n\n// REQ-003 orders.count: Counts the \
         orders.\n/// The behaviour `orders.count` states.\n///\n/// # Errors\n///\n/// As the \
         requirement states.\npub fn count() -> Result<()> {{\n    todo!(\"REQ-003 orders.count: \
         the behaviour\")\n}}\n",
        held_module
            .replace(
                "Handlers::new().route(ORDERS_ID, get(read))",
                "Handlers::new().route(ORDERS_ID, get(read)).route(ORDERS, get(list))"
            )
            .trim_end()
    );
    assert_eq!(
        text(&project, "crates/orders/src/reading.rs"),
        expected_module,
        "the held module is extended byte for byte with the second slice's route, handler, and \
         function"
    );
    let expected_tests = format!(
        "{}\n\n// REQ-002 orders.list: Every order is listed\n//   Given an order 42\n//   When GET \
         /orders is called\n//   Then the orders are answered\n#[tokio::test]\n#[ignore = \
         \"REQ-002 Every order is listed: unfilled\"]\nasync fn every_order_is_listed() {{\n    \
         let request = Request::get(\"/orders\").body(Body::empty()).expect(\"request\");\n    \
         let (status, body) = call(&provider(), request).await;\n    let _ = (&status, &body);\n    \
         todo!(\"REQ-002 Every order is listed: arrange, act, assert\")\n}}\n",
        held_tests.trim_end()
    );
    assert_eq!(
        text(&project, "crates/orders/tests/reading.rs"),
        expected_tests,
        "the held test file is extended byte for byte with the second slice's ignored test"
    );
    assert_parses(&project, &["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]);
    let brief = &second_model.seen()[0].messages[0];
    for carried in [
        "- `crates/orders/src/reading.rs`: held, extended. Extended with this slice's markers, \
         listed below; fill them through `edit_files` and keep what the earlier slice wrote.",
        "- `crates/orders/tests/reading.rs`: held, extended with one ignored test per scenario of \
         this slice. Fill each new test through `edit_files`, replacing the block listed below, \
         and keep the earlier tests passing.",
        "1. The handler `list` of `GET /orders` in `crates/orders/src/reading.rs`, key `REQ-002 \
         orders.list: the handler`",
        "2. The function `count` in `crates/orders/src/reading.rs`, key `REQ-003 orders.count: \
         the behaviour`",
        "3. The test `every_order_is_listed` in `crates/orders/tests/reading.rs`, key `REQ-002 \
         Every order is listed: arrange, act, assert`",
    ] {
        assert!(brief.contains(carried), "the brief carries `{carried}`: {brief}");
    }
}

// When a later serial slice of a part adds a route or a topic to a held
// module, each new registration is chained onto the held `handlers()`
// function (or scaffolded fresh when the first slice had only functions),
// and when a held `handlers()` chain was rewritten into a shape `syn`
// cannot anchor, the brief names the unanchored registration for the turn
// to wire.
#[tokio::test]
async fn omnia_serial_routes() {
    let project = omnia_tree().await;
    let mut first = slice_for("orders-reading", &["orders.validate"]);
    first.count = 3;
    let first_model = ScriptedModel::answering([
        r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs"]}"#,
    ])
    .calling(
        0,
        [edit_files(&[(
            "crates/orders/src/reading.rs",
            "REQ-001 orders.validate: the behaviour",
            "pub fn validate() -> Result<()> {\n    Ok(())\n}",
        )])],
    );
    OMNIA.build_slice(&project, &first_model, &first).await.expect("first slice of functions");
    first_model.assert_exhausted();

    let mut second = omnia_slice();
    second.id = "SLICE-002".to_owned();
    second.index = 2;
    second.count = 3;
    second.requirements[0].id = "REQ-002".to_owned();
    second.types = Vec::new();
    let second_model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA
        .build_slice(&project, &second_model, &second)
        .await
        .expect("second slice adds handlers()");
    second_model.assert_exhausted();

    let module = text(&project, "crates/orders/src/reading.rs");
    assert!(
        module.contains(
            "pub(crate) fn handlers<P: Capabilities>() -> Handlers<P> {\n    \
             Handlers::new().route(ORDERS_ID, get(read))\n}\n"
        ),
        "a held module with no `handlers()` yet gains `handlers()` on the first routed slice: \
         {module}"
    );
    assert!(
        text(&project, "crates/orders/src/lib.rs")
            .contains("Handlers::from([reading::handlers()])"),
        "the stem's entry gains `reading::handlers()` when the part gains its first route"
    );
    assert_parses(&project, &["crates/orders/src/lib.rs", "crates/orders/src/reading.rs"]);

    // rewrite `handlers()` to bind a local value so `chain_end` finds no tail chain
    let custom_routes = module.replace(
        "    Handlers::new().route(ORDERS_ID, get(read))\n",
        "    let handlers = Handlers::new().route(ORDERS_ID, get(read));\n    handlers\n",
    );
    project.write("crates/orders/src/reading.rs", &custom_routes);

    let mut third = omnia_slice();
    third.id = "SLICE-003".to_owned();
    third.index = 3;
    third.count = 3;
    third.requirements[0].id = "REQ-003".to_owned();
    third.requirements[0].subject = "orders.remove".to_owned();
    third.requirements[0].trigger = Some(routed("DELETE", "/orders/{id}"));
    third.requirements[0].scenarios.clear();
    third.types = Vec::new();
    let third_model = ScriptedModel::answering([
        r#"{"covered": [], "written": ["crates/orders/src/reading.rs"]}"#,
    ])
    .calling(
        0,
        [edit_files(&[(
            "crates/orders/src/reading.rs",
            "    let handlers = Handlers::new().route(ORDERS_ID, get(read));\n    handlers\n",
            "    Handlers::new().route(ORDERS_ID, get(read)).route(ORDERS_ID, delete(remove))\n",
        )])],
    );
    OMNIA
        .build_slice(&project, &third_model, &third)
        .await
        .expect("third slice with unanchored chain");
    third_model.assert_exhausted();

    let brief = &third_model.seen()[0].messages[0];
    let unanchored = "- `.route(ORDERS_ID, delete(remove))` in `handlers()` of \
                      `crates/orders/src/reading.rs` holds no chain anchor, so the registration \
                      was not added: register the handler in the router chain through \
                      `edit_files`.";
    assert!(brief.contains(unanchored), "the brief names the unanchored registration: {brief}");
}

// A part's owned design types travel with its first slice alone: the first
// slice lays `Order` into the module and points the design's `Type:` block at
// the scaffold section, while the second slice (`types` empty) leaves `Order`
// standing in the held module without re-laying it.
#[tokio::test]
async fn omnia_serial_types() {
    let project = omnia_tree().await;
    let mut first = omnia_slice();
    first.count = 2;
    first.design =
        "# Design\n\nType: orders.Order\n```ts\ninterface Order {\n  id: string;\n}\n```\n"
            .to_owned();
    let first_model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA.build_slice(&project, &first_model, &first).await.expect("first slice lays types");
    first_model.assert_exhausted();

    let first_brief = &first_model.seen()[0].messages[0];
    assert!(
        first_brief.contains(
            "Type: orders.Order — laid in the tree by the adapter before this turn, as the \
             scaffold section says."
        ),
        "the first slice's brief replaces the laid type block with a pointer: {first_brief}"
    );

    let mut second = omnia_slice();
    second.id = "SLICE-002".to_owned();
    second.index = 2;
    second.count = 2;
    second.requirements[0].id = "REQ-002".to_owned();
    second.requirements[0].subject = "orders.archive".to_owned();
    second.requirements[0].statement = vec!["Archives an Order by its id.".to_owned()];
    second.requirements[0].trigger = Some(routed("POST", "/orders/{id}/archive"));
    second.types = Vec::new();
    second.design = first.design.clone();
    let second_model = ScriptedModel::answering([r#"{"covered": [], "written": []}"#]);
    OMNIA
        .build_slice(&project, &second_model, &second)
        .await
        .expect("second slice carries no owned types");
    second_model.assert_exhausted();

    let module = text(&project, "crates/orders/src/reading.rs");
    assert_eq!(
        module.matches("pub struct Order {").count(),
        1,
        "`Order` is laid once by the first slice and kept on the second: {module}"
    );
    let second_brief = &second_model.seen()[0].messages[0];
    assert!(
        !second_brief.contains("The design types `Order`"),
        "the second slice lays no design types of its own: {second_brief}"
    );
    assert!(
        second_brief.contains("Type: orders.Order\n```ts\ninterface Order"),
        "the second slice's design cut keeps `Order` as a referenced type: {second_brief}"
    );
}

// A `pub(crate) async fn` handler in a slice's part that `handlers()` does
// not register is refused by `check_build` with the handler's line named;
// registering the handler in `handlers()` repairs the tree.
#[tokio::test]
async fn omnia_unwired_handler() {
    let project = omnia_tree().await;
    let slice = omnia_slice();
    let unchained = "    Handlers::new()\n";
    let chained = "    Handlers::new().route(ORDERS_ID, get(read))\n";
    let report = r#"{"covered": ["REQ-001"], "written": ["crates/orders/src/reading.rs", "crates/orders/tests/reading.rs"]}"#;
    let model = ScriptedModel::answering([report, report])
        .calling(
            0,
            [edit_files(&[
                ("crates/orders/src/reading.rs", OMNIA_HANDLER_MARKER, OMNIA_HANDLER_FILLED),
                ("crates/orders/src/reading.rs", OMNIA_BOUND, OMNIA_BOUND_NARROWED),
                ("crates/orders/src/reading.rs", OMNIA_SDK_USE, OMNIA_SDK_USE_NARROWED),
                ("crates/orders/src/reading.rs", chained, unchained),
                ("crates/orders/tests/reading.rs", OMNIA_TEST_MARKER, OMNIA_TEST_FILLED),
            ])],
        )
        .calling(1, [edit_files(&[("crates/orders/src/reading.rs", unchained, chained)])]);

    let accepted =
        OMNIA.build_slice(&project, &model, &slice).await.expect("the registered handler passes");
    model.assert_exhausted();

    assert_eq!(accepted.covered, ["REQ-001"]);
    let correction = correction(&model);
    let expected = format!(
        "crates/orders/src/reading.rs:{}: handler `read` is registered by no call of `handlers()`",
        line_of(OMNIA_MODULE, "pub(crate) async fn read")
    );
    assert!(
        correction.contains("every `pub(crate) async fn` handler in a part is registered")
            && correction.contains(&expected),
        "the correction names the unregistered handler at its line: {correction}"
    );
}
